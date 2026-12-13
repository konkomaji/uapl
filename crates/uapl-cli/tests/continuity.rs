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
#[test]
fn selected_history_is_separate_and_tamper_checked() {
    roundtrip("codex", "codex");
}
#[test]
fn antigravity_history_and_install() {
    roundtrip("antigravity", "agy");
}
fn roundtrip(target: &str, program: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::create_dir(r.join("p")).unwrap();
    fs::write(r.join("p/CLAUDE.md"), "Keep this guidance").unwrap();
    let body = "Chosen branch context. ".repeat(30);
    let rows = [
        ("s", "root", None, "user", "Start"),
        ("s", "left", Some("root"), "assistant", "Sibling"),
        ("s", "tool", Some("root"), "tool", "Tool output"),
        ("s", "hidden", Some("tool"), "user", "password omitted"),
        ("s", "right", Some("hidden"), "assistant", body.as_str()),
        ("other", "root", None, "user", "Different session"),
    ];
    let data=rows.iter().map(|(session,id,parent,role,content)|serde_json::json!({"sessionId":session,"uuid":id,"parentUuid":parent,"type":role,"message":{"content":content}}).to_string()).collect::<Vec<_>>().join("\n");
    fs::write(r.join("a.jsonl"), data).unwrap();
    cli(r, &["init"], 0);
    let id = cli(
        r,
        &[
            "import",
            "--file",
            "a.jsonl",
            "--source",
            "claude-code",
            "--account",
            "a",
            "--allow-raw",
        ],
        0,
    )["capture"]["source_id"]
        .to_string();
    cli(r, &["index", "--account", "a", "--source-id", &id], 3);
    cli(r, &["branches", "--account", "b", "--source-id", &id], 5);
    let list = cli(r, &["branches", "--account", "a", "--source-id", &id], 3);
    assert_eq!(list["endpoints"], 3);
    assert_eq!(list["selection_counts"]["conversation_turns"], 5);
    assert_eq!(list["selection_counts"]["other_records"], 1);
    assert_eq!(list["selection_counts"]["withheld"], 1);
    assert_eq!(list["selection_counts"]["eligible"], 4);
    assert_eq!(list["items"][1]["tip"], 5);
    assert!(!list.to_string().contains("Sibling"));
    let flags = &[
        "--project",
        "p",
        "--destination",
        "dest",
        "--target",
        target,
        "--account",
        "a",
        "--source-id",
        &id,
        "--entry",
        "0",
        "--conversation",
        "0",
    ][..];
    let plan = &["migrate", "plan", "--dry-run"][..];
    cli(r, &[plan, flags].concat(), 5);
    cli(r, &[plan, flags, &["--tip", "4"]].concat(), 5);
    let extra = &["--tip", "5", "--include-handoff"][..];
    let report = cli(r, &[plan, flags, extra].concat(), 3);
    assert!(!report.to_string().contains("Chosen"));
    assert_eq!(
        report["coverage"]["selection_counts"],
        list["selection_counts"]
    );
    assert_eq!(report["coverage"]["omitted_ancestors"], 2);
    let h = report["plan"].as_str().unwrap();
    cli(
        r,
        &[
            &["migrate", "stage", "--allow-plaintext", "--plan", h][..],
            flags,
            extra,
        ]
        .concat(),
        0,
    );
    cli(r, &["migrate", "validate", "--plan", h], 0);
    cli(r, &["migrate", "export", "--plan", h, "--approve"], 0);
    cli(
        r,
        &[
            "migrate",
            "install",
            "--destination",
            "dest",
            "--plan",
            h,
            "--approve",
        ],
        0,
    );
    let path = r.join("dest/UAPL_CONTEXT.json");
    let data = fs::read_to_string(&path).unwrap();
    for word in ["Tool output", "Sibling", "password", "Different session"] {
        assert!(!data.contains(word));
    }
    let v: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(v["messages"].as_array().unwrap().len(), 2);
    assert_eq!(v["messages"][0]["text"], "Start");
    assert_eq!(v["messages"][1]["text"], body);
    assert_eq!(
        fs::read_to_string(r.join("dest/AGENTS.md")).unwrap(),
        "Keep this guidance"
    );
    let check = [
        "migrate",
        "check-install",
        "--plan",
        h,
        "--destination",
        "dest",
    ];
    let clean = cli(r, &check, 0);
    assert_eq!(clean["exact_tree"], true);
    assert_eq!(clean["target"], target);
    assert_eq!(clean["launch"]["program"], program);
    assert_eq!(clean["executed"], false);
    assert!(!r.join("dest/.codex/config.toml").exists());
    assert!(
        clean["suggested_prompt"]
            .as_str()
            .unwrap()
            .contains("UAPL_CONTEXT.json")
    );
    assert!(!clean.to_string().contains("Chosen"));
    fs::write(&path, data.replace("Chosen", "Edited")).unwrap();
    let changed = cli(r, &check, 3);
    assert!(changed["suggested_prompt"].is_null());
    assert!(changed["launch"].is_null());
    assert_eq!(changed["files"][1]["result"], "changed");
    assert!(!changed.to_string().contains("Edited"));
    fs::write(&path, "edited").unwrap();
    cli(
        r,
        &[
            "migrate",
            "uninstall",
            "--destination",
            "dest",
            "--plan",
            h,
            "--approve",
        ],
        6,
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "edited");
}

#[test]
fn every_endpoint_can_be_listed_without_printing_text() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    cli(r, &["init"], 0);
    let rows=(1..=101).map(|i|serde_json::json!({"type":"user","sessionId":"s","uuid":i.to_string(),"parentUuid":null,"message":{"content":"Not displayed"}}).to_string()).collect::<Vec<_>>();
    fs::write(r.join("a.jsonl"), rows.join("\n")).unwrap();
    let id = cli(
        r,
        &[
            "import",
            "--account",
            "demo",
            "--source",
            "claude-code",
            "--file",
            "a.jsonl",
            "--allow-raw",
        ],
        0,
    )["capture"]["source_id"]
        .to_string();
    cli(r, &["index", "--account", "demo", "--source-id", &id], 0);
    let page = |offset: &str| {
        cli(
            r,
            &[
                "branches",
                "--account",
                "demo",
                "--source-id",
                &id,
                "--offset",
                offset,
            ],
            3,
        )
    };
    let first = page("0");
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["next_offset"], 100);
    let last = page("100");
    assert_eq!(last["items"][0]["tip"], 101);
    assert!(last["next_offset"].is_null());
    assert_eq!(last["truncated"], false);
    assert!(!last.to_string().contains("Not displayed"));
    assert_eq!(
        page(&usize::MAX.to_string())["items"],
        serde_json::json!([])
    );
}
