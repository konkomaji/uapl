use serde_json::Value;
use std::{fs, path::Path, process::Command};
fn cli(root: &Path, args: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .current_dir(root)
        .args(args)
        .args(["--vault", "vault", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
fn setup() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::create_dir_all(r.join("source/.claude/skills/example")).unwrap();
    fs::create_dir_all(r.join("source/app/api")).unwrap();
    fs::write(r.join("source/CLAUDE.md"), "Root guidance").unwrap();
    fs::write(r.join("source/app/api/CLAUDE.md"), "Scoped guidance").unwrap();
    fs::write(
        r.join("source/.claude/skills/example/SKILL.md"),
        include_bytes!("../../../fixtures/project/.claude/skills/example/SKILL.md"),
    )
    .unwrap();
    cli(r, &["init"], 0);
    tmp
}
const FLAGS: [&str; 7] = [
    "--project",
    "source",
    "--instructions-only",
    "--target",
    "codex",
    "--destination",
    "new-project",
];
fn plan(r: &Path) -> Value {
    cli(
        r,
        &[&["migrate", "plan", "--dry-run"][..], &FLAGS].concat(),
        3,
    )
}
fn export(r: &Path, h: &str) {
    cli(
        r,
        &[
            &["migrate", "stage", "--allow-plaintext", "--plan", h][..],
            &FLAGS,
        ]
        .concat(),
        0,
    );
    cli(r, &["migrate", "validate", "--plan", h], 0);
    cli(r, &["migrate", "export", "--plan", h, "--approve"], 0);
}
fn apply(r: &Path, op: &str, h: &str, dest: &str, exit: i32) {
    cli(
        r,
        &[
            "migrate",
            op,
            "--plan",
            h,
            "--destination",
            dest,
            "--approve",
        ],
        exit,
    );
}
#[test]
fn instructions_only_install_and_recovery() {
    let tmp = setup();
    let r = tmp.path();
    fs::write(r.join("source/.mcp.json"),r#"{"mcpServers":{"private-label":{"command":"never-run","env":{"KEY":"never-transfer"}}}}"#).unwrap();
    let p = plan(r);
    let h = p["plan"].as_str().unwrap();
    assert_eq!(p["coverage"]["compatibility"]["mcp_servers_omitted"], 1);
    assert_eq!(p["coverage"]["mapped"].as_array().unwrap().len(), 3);
    export(r, h);
    let review = fs::read_to_string(r.join("vault/exports").join(h).join("review.json")).unwrap();
    for word in ["never-run", "never-transfer", "private-label"] {
        assert!(!review.contains(word));
    }
    apply(r, "install", h, "wrong", 4);
    apply(r, "install", h, "new-project", 0);
    let dest = r.join("new-project");
    assert_eq!(
        fs::read_to_string(dest.join("AGENTS.md")).unwrap(),
        "Root guidance"
    );
    assert_eq!(
        fs::read_to_string(dest.join("app/api/AGENTS.md")).unwrap(),
        "Scoped guidance"
    );
    assert!(dest.join(".agents/skills/example/SKILL.md").is_file());
    assert!(!dest.join("review.json").exists());
    assert!(!dest.join(".mcp.json").exists());
    // Simulate interruption after the directory was published.
    fs::remove_file(r.join(format!("vault/journal/{h}.installed"))).unwrap();
    apply(r, "install", h, "new-project", 0);
    fs::write(dest.join("extra.txt"), "new").unwrap();
    apply(r, "uninstall", h, "new-project", 6);
    assert_eq!(fs::read_to_string(dest.join("extra.txt")).unwrap(), "new");
    fs::remove_file(dest.join("extra.txt")).unwrap();
    cli(r, &["migrate", "rollback", "--plan", h], 0);
    apply(r, "uninstall", h, "new-project", 0);
    apply(r, "uninstall", h, "new-project", 0);
    assert!(!dest.exists());
    assert!(
        r.join(format!("vault/backups/project-{h}/AGENTS.md"))
            .exists()
    );
}
#[test]
fn instructions_cannot_replace_user_folder() {
    let tmp = setup();
    let r = tmp.path();
    let p = plan(r);
    let h = p["plan"].as_str().unwrap();
    export(r, h);
    fs::create_dir(r.join("new-project")).unwrap();
    fs::write(r.join("new-project/AGENTS.md"), "keep this").unwrap();
    apply(r, "install", h, "new-project", 6);
    assert_eq!(
        fs::read_to_string(r.join("new-project/AGENTS.md")).unwrap(),
        "keep this"
    );
}
#[test]
fn policy_and_invalid_settings_prevent_install() {
    let tmp = setup();
    let r = tmp.path();
    for (value, reason) in [
        (r#"{"hooks":{"PreToolUse":[]}}"#, "unmapped_hooks"),
        (
            r#"{"permissions":{"deny":["Write"]}}"#,
            "unmapped_permissions",
        ),
        ("broken", "unreadable_configuration"),
    ] {
        fs::write(r.join("source/.claude/settings.json"), value).unwrap();
        let p = plan(r);
        let h = p["plan"].as_str().unwrap();
        assert_eq!(
            p["coverage"]["compatibility"]["install_blockers"][0],
            reason
        );
        export(r, h);
        apply(r, "install", h, "new-project", 4);
        assert!(!r.join("new-project").exists());
    }
}
#[test]
fn cumulative_instruction_budget() {
    let tmp = setup();
    let r = tmp.path();
    let text = "Normal words. ".repeat(1500);
    for name in ["source/CLAUDE.md", "source/app/api/CLAUDE.md"] {
        fs::write(r.join(name), &text).unwrap();
    }
    assert_eq!(
        plan(r)["coverage"]["compatibility"]["install_blockers"][0],
        "instruction_chain_over_budget"
    );
}

fn mcp_step(r: &Path, flags: &[&str], status: i32) -> Value {
    cli(
        r,
        &[
            &["migrate", flags[0], "--include-mcp"][..],
            &FLAGS,
            &flags[1..],
        ]
        .concat(),
        status,
    )
}
#[test]
fn disabled_mcp_install_and_rollback() {
    let tmp = setup();
    let r = tmp.path();
    fs::write(r.join("source/.mcp.json"),r#"{"mcpServers":{
 "private-server":{"command":"npx","args":["-y","@modelcontextprotocol/server-memory"]},
 "remote":{"type":"http","url":"https://mcp.linear.app/mcp"},
 "private-auth":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"hidden-value"}},
 "local":{"command":"never-run"},
 "private-url":{"type":"http","url":"https://example.org/private"}
 }}"#).unwrap();
    let plain = plan(r);
    assert_eq!(plain["coverage"]["compatibility"]["mcp_disabled"], 0);
    let p = mcp_step(r, &["plan", "--dry-run"], 3);
    assert_ne!(plain["plan"], p["plan"]);
    let h = p["plan"].as_str().unwrap();
    let report = &p["coverage"]["compatibility"];
    assert_eq!(report["mcp_disabled"], 2);
    assert_eq!(report["mcp_servers_omitted"], 3);
    assert_eq!(report["mcp_activated"], 0);
    mcp_step(r, &["stage", "--allow-plaintext", "--plan", h], 0);
    cli(r, &["migrate", "validate", "--plan", h], 0);
    cli(r, &["migrate", "export", "--plan", h, "--approve"], 0);
    let review = fs::read_to_string(r.join(format!("vault/exports/{h}/review.json"))).unwrap();
    for s in [
        "private-server",
        "private-auth",
        "hidden-value",
        "never-run",
        "example.org",
        "-y\"",
    ] {
        assert!(!review.contains(s));
    }
    apply(r, "install", h, "new-project", 0);
    let config = r.join("new-project/.codex/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    assert_eq!(text.matches("enabled = false").count(), 2);
    assert!(!text.contains("-y"));
    fs::write(&config, text.replace("false", "true")).unwrap();
    apply(r, "uninstall", h, "new-project", 6);
    fs::write(config, text).unwrap();
    apply(r, "uninstall", h, "new-project", 0);
}
#[test]
fn hook_mapping_is_inert_and_changes_invalidate_the_plan() {
    let tmp = setup();
    let r = tmp.path();
    let path = r.join("source/.claude/settings.json");
    let body = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"private-command"}]}],"UnknownEvent":[{"matcher":"private-pattern","hooks":[{"type":"prompt","prompt":"private-instruction"}]}]}}"#;
    fs::write(&path, body).unwrap();
    let report = plan(r);
    let h = report["plan"].as_str().unwrap();
    let hooks = &report["coverage"]["compatibility"]["integrations"]["hooks"];
    assert_eq!(hooks[0]["codex_event_candidate"], "PreToolUse");
    assert!(hooks[1]["codex_event_candidate"].is_null());
    assert!(!report.to_string().contains("private-"));
    fs::write(&path, body.replace("private-command", "changed-command")).unwrap();
    cli(
        r,
        &[
            &["migrate", "stage", "--allow-plaintext", "--plan", h][..],
            &FLAGS,
        ]
        .concat(),
        4,
    );
    let next = plan(r);
    let h = next["plan"].as_str().unwrap();
    export(r, h);
    apply(r, "install", h, "new-project", 4);
    assert!(!r.join("new-project").exists());
}
#[test]
fn nested_servers_are_not_promoted() {
    let tmp = setup();
    let r = tmp.path();
    fs::write(
        r.join("source/app/.mcp.json"),
        r#"{"mcpServers":{"m":{"type":"http","url":"https://mcp.linear.app/mcp"}}}"#,
    )
    .unwrap();
    let p = mcp_step(r, &["plan", "--dry-run"], 3);
    assert_eq!(
        p["coverage"]["compatibility"]["integrations"]["mcp"]["non_root_scope"],
        1
    );
    assert_eq!(p["coverage"]["compatibility"]["mcp_disabled"], 0);
}

#[test]
fn integration_budget_blocks_partial_install() {
    let tmp = setup();
    let r = tmp.path();
    let servers = (0..257)
        .map(|n| {
            (
                format!("server{n}"),
                serde_json::json!({"type":"http","url":"https://mcp.linear.app/mcp"}),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    fs::write(
        r.join("source/.mcp.json"),
        serde_json::json!({"mcpServers":servers}).to_string(),
    )
    .unwrap();
    let p = mcp_step(r, &["plan", "--dry-run"], 3);
    let c = &p["coverage"]["compatibility"];
    assert_eq!(c["install_blockers"][0], "integration_budget_exceeded");
    assert_eq!(c["mcp_disabled"], 0);
    assert_eq!(c["integrations"]["truncated"], true);
    let h = p["plan"].as_str().unwrap();
    mcp_step(r, &["stage", "--allow-plaintext", "--plan", h], 0);
    assert!(
        !r.join(format!("vault/staging/{h}/.codex/config.toml"))
            .exists()
    );
    cli(r, &["migrate", "export", "--plan", h, "--approve"], 0);
    apply(r, "install", h, "new-project", 4);
}

#[test]
fn inspection_handles_missing_and_unmanaged_files_without_repair() {
    let tmp = setup();
    let r = tmp.path();
    let p = plan(r);
    let h = p["plan"].as_str().unwrap();
    export(r, h);
    let check = [
        "migrate",
        "check-install",
        "--plan",
        h,
        "--destination",
        "new-project",
    ];
    cli(r, &check, 6);
    assert!(!r.join("new-project").exists());
    apply(r, "install", h, "new-project", 0);
    let clean = cli(r, &check, 0);
    assert_eq!(clean["matched"], 3);
    assert!(clean["suggested_prompt"].is_null());
    cli(
        r,
        &[
            "migrate",
            "check-install",
            "--plan",
            h,
            "--destination",
            "other",
        ],
        4,
    );
    let dest = r.join("new-project");
    fs::write(dest.join("local.txt"), "private material").unwrap();
    let extra = cli(r, &check, 3);
    assert_eq!(extra["matched"], 3);
    assert_eq!(extra["exact_tree"], false);
    assert!(!extra.to_string().contains("local.txt"));
    fs::remove_file(dest.join("AGENTS.md")).unwrap();
    let missing = cli(r, &check, 3);
    assert_eq!(missing["matched"], 2);
    assert!(
        missing["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["result"] == "missing")
    );
    assert!(!dest.join("AGENTS.md").exists());
    fs::write(dest.join(".uapl-receipt"), "edited").unwrap();
    cli(r, &check, 6);
    assert_eq!(
        fs::read_to_string(dest.join("local.txt")).unwrap(),
        "private material"
    );
}

#[test]
fn antigravity_scopes_skills_and_undo() {
    let tmp = setup();
    let r = tmp.path();
    let mut flags = FLAGS;
    flags[4] = "antigravity";
    let plan = &["migrate", "plan", "--dry-run"][..];
    cli(r, &[plan, &flags, &["--include-mcp"]].concat(), 4);
    let p = cli(r, &[plan, &flags].concat(), 3);
    let h = p["plan"].as_str().unwrap();
    cli(
        r,
        &[
            &["migrate", "stage", "--allow-plaintext", "--plan", h][..],
            &FLAGS,
        ]
        .concat(),
        4,
    );
    cli(
        r,
        &[
            &["migrate", "stage", "--allow-plaintext", "--plan", h][..],
            &flags,
        ]
        .concat(),
        0,
    );
    cli(r, &["migrate", "validate", "--plan", h], 0);
    cli(r, &["migrate", "export", "--plan", h, "--approve"], 0);
    apply(r, "install", h, "new-project", 0);
    assert_eq!(
        fs::read_to_string(r.join("new-project/app/api/AGENTS.md")).unwrap(),
        "Scoped guidance"
    );
    assert!(
        r.join("new-project/.agents/skills/example/SKILL.md")
            .is_file()
    );
    apply(r, "uninstall", h, "new-project", 0);
    assert!(!r.join("new-project").exists());
}
