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
