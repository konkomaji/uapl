use serde_json::Value;
use std::{fs, path::Path, process::Command};
fn cli(root: &Path, args: &[&str], code: i32) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(code), "{args:?} {r:?}");
    serde_json::from_slice(&r.stdout).unwrap()
}
fn init(r: &Path) -> String {
    fs::create_dir_all(r.join("p/.claude/skills/demo")).unwrap();
    fs::write(r.join("p/CLAUDE.md"), "Synthetic task").unwrap();
    fs::write(r.join("p/.claude/skills/demo/SKILL.md"), "Example only").unwrap();
    fs::write(r.join("p/.claude/settings.json"), "do not transfer").unwrap();
    fs::write(r.join("p/.claude/skills/demo/run.ps1"), "do not execute").unwrap();
    fs::write(
        r.join("demo.zip"),
        include_bytes!("../../../fixtures/conversations.zip"),
    )
    .unwrap();
    cli(r, &["init", "--vault", "v"], 0);
    let id = cli(
        r,
        &[
            "import",
            "--vault",
            "v",
            "--source",
            "anthropic-export",
            "--file",
            "demo.zip",
            "--account",
            "a",
            "--allow-raw",
        ],
        0,
    )["capture"]["source_id"]
        .to_string();
    cli(
        r,
        &[
            "index",
            "--vault",
            "v",
            "--source-id",
            &id,
            "--account",
            "a",
        ],
        0,
    );
    id
}
fn step(r: &Path, id: &str, extra: &[&str], code: i32) -> Value {
    let mut args = vec![
        "migrate",
        extra[0],
        "--vault",
        "v",
        "--project",
        "p",
        "--account",
        "a",
        "--source-id",
        id,
        "--entry",
        "1",
        "--conversation",
        "1",
        "--target",
        "freehand",
    ];
    args.extend_from_slice(&extra[1..]);
    cli(r, &args, code)
}
#[test]
fn portable_only_and_rollback() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let id = init(r);
    let audit = cli(r, &["audit", "--vault", "v", "--account", "a"], 0);
    assert_eq!(audit["sources"][0]["integrity"], "verified");
    let plan = step(r, &id, &["plan", "--dry-run"], 3);
    assert_eq!(plan["coverage"]["documents"], 2);
    let hash = plan["plan"].as_str().unwrap();
    let stage = || step(r, &id, &["stage", "--plan", hash, "--allow-plaintext"], 0);
    assert_eq!(stage()["file"], stage()["file"]);
    let package = fs::read_to_string(r.join("v/staging").join(hash).join("review.json")).unwrap();
    assert!(package.contains("Orbit design"));
    assert!(!package.contains("do not transfer") && !package.contains("do not execute"));
    cli(
        r,
        &["migrate", "validate", "--vault", "v", "--plan", hash],
        0,
    );
    let publish = || {
        cli(
            r,
            &[
                "migrate",
                "export",
                "--vault",
                "v",
                "--plan",
                hash,
                "--approve",
            ],
            0,
        )
    };
    assert_eq!(publish()["file"], publish()["file"]);
    let rollback = || {
        cli(
            r,
            &["migrate", "rollback", "--vault", "v", "--plan", hash],
            0,
        )
    };
    assert_eq!(rollback()["file"], rollback()["file"]);
    assert!(!r.join("v/exports").join(hash).exists());
    assert_eq!(
        fs::read_to_string(r.join("v/backups").join(hash).join("review.json")).unwrap(),
        package
    );
    assert_eq!(
        fs::read_to_string(r.join("p/CLAUDE.md")).unwrap(),
        "Synthetic task"
    );
}
#[test]
fn refuse_changed_plan_and_edited_export() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let id = init(r);
    let plan = step(r, &id, &["plan", "--dry-run"], 3);
    let h = plan["plan"].as_str().unwrap();
    fs::write(r.join("p/CLAUDE.md"), "changed").unwrap();
    step(r, &id, &["stage", "--plan", h, "--allow-plaintext"], 4);
    fs::write(r.join("p/CLAUDE.md"), "Synthetic task").unwrap();
    step(r, &id, &["stage", "--plan", h, "--allow-plaintext"], 0);
    cli(
        r,
        &[
            "migrate",
            "export",
            "--vault",
            "v",
            "--plan",
            h,
            "--approve",
        ],
        0,
    );
    let path = r.join("v/exports").join(h).join("review.json");
    fs::write(&path, "user edits").unwrap();
    cli(r, &["migrate", "rollback", "--vault", "v", "--plan", h], 6);
    assert_eq!(fs::read_to_string(path).unwrap(), "user edits");
}
#[test]
fn reject_mixed_session_excerpts() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    init(r);
    fs::write(
        r.join("sessions.jsonl"),
        r#"{"sessionId":"one","type":"user","message":{"content":"Alpha"}}
{"sessionId":"two","type":"user","message":{"content":"Beta"}}"#,
    )
    .unwrap();
    let id = cli(
        r,
        &[
            "import",
            "--vault",
            "v",
            "--source",
            "claude-code",
            "--file",
            "sessions.jsonl",
            "--account",
            "a",
            "--allow-raw",
        ],
        0,
    )["capture"]["source_id"]
        .to_string();
    cli(
        r,
        &[
            "index",
            "--vault",
            "v",
            "--source-id",
            &id,
            "--account",
            "a",
        ],
        0,
    );
    cli(
        r,
        &[
            "migrate",
            "plan",
            "--vault",
            "v",
            "--project",
            "p",
            "--target",
            "freehand",
            "--account",
            "a",
            "--source-id",
            &id,
            "--entry",
            "0",
            "--conversation",
            "0",
            "--dry-run",
        ],
        5,
    );
}
#[test]
fn codex_project_isolated_and_verified() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let id = init(r);
    fs::write(
        r.join("p/.claude/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Explain this project.\n---\nDescribe the files.",
    )
    .unwrap();
    let common = [
        "--vault",
        "v",
        "--project",
        "p",
        "--account",
        "a",
        "--source-id",
        &id,
        "--entry",
        "1",
        "--conversation",
        "1",
        "--target",
        "codex",
    ];
    let plan = cli(
        r,
        &[&["migrate", "plan", "--dry-run"][..], &common].concat(),
        3,
    );
    assert_eq!(plan["coverage"]["mapped"].as_array().unwrap().len(), 2);
    let hash = plan["plan"].as_str().unwrap();
    cli(
        r,
        &[
            &["migrate", "stage", "--plan", hash, "--allow-plaintext"][..],
            &common,
        ]
        .concat(),
        0,
    );
    let dir = r.join("v/staging").join(hash);
    assert_eq!(
        fs::read_to_string(dir.join("AGENTS.md")).unwrap(),
        "Synthetic task"
    );
    assert!(dir.join(".agents/skills/demo/SKILL.md").is_file());
    assert!(!dir.join(".agents/skills/demo/run.ps1").exists());
    assert!(!r.join("p/AGENTS.md").exists());
    cli(
        r,
        &["migrate", "validate", "--plan", hash, "--vault", "v"],
        0,
    );
    fs::write(dir.join("AGENTS.md"), "user edit").unwrap();
    cli(
        r,
        &[
            "migrate",
            "export",
            "--vault",
            "v",
            "--plan",
            hash,
            "--approve",
        ],
        6,
    );
    assert!(!r.join("v/exports").join(hash).exists());
}
#[test]
fn claude_code_to_codex() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::write(
        r.join("session.jsonl"),
        include_bytes!("../../../fixtures/project/.claude/projects/demo/session.jsonl"),
    )
    .unwrap();
    cli(r, &["init", "--vault", "v"], 0);
    let id = cli(
        r,
        &[
            "import",
            "--source",
            "claude-code",
            "--account",
            "demo",
            "--file",
            "session.jsonl",
            "--allow-raw",
            "--vault",
            "v",
        ],
        0,
    )["capture"]["source_id"]
        .to_string();
    cli(
        r,
        &[
            "index",
            "--vault",
            "v",
            "--source-id",
            &id,
            "--account",
            "demo",
        ],
        0,
    );
    let project = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/project")
        .canonicalize()
        .unwrap();
    let project = project.to_str().unwrap().trim_start_matches(r"\\?\");
    let select = [
        "--vault",
        "v",
        "--project",
        project,
        "--target",
        "codex",
        "--account",
        "demo",
        "--source-id",
        &id,
        "--entry",
        "0",
        "--conversation",
        "0",
    ];
    let report = cli(
        r,
        &[&["migrate", "plan", "--dry-run"][..], &select].concat(),
        3,
    );
    let h = report["plan"].as_str().unwrap();
    cli(
        r,
        &[
            &["migrate", "stage", "--plan", h, "--allow-plaintext"][..],
            &select,
        ]
        .concat(),
        0,
    );
    cli(r, &["migrate", "validate", "--plan", h, "--vault", "v"], 0);
    cli(
        r,
        &[
            "migrate",
            "export",
            "--plan",
            h,
            "--vault",
            "v",
            "--approve",
        ],
        0,
    );
    let bundle = r.join("v/exports").join(h);
    assert_eq!(
        fs::read(bundle.join("AGENTS.md")).unwrap(),
        fs::read(Path::new(project).join("CLAUDE.md")).unwrap()
    );
    assert!(bundle.join(".agents/skills/example/SKILL.md").is_file());
    let review = fs::read_to_string(bundle.join("review.json")).unwrap();
    assert!(review.contains("Synthetic test"));
    assert!(
        !fs::read_to_string(bundle.join("AGENTS.md"))
            .unwrap()
            .contains("Synthetic test")
    );
    cli(r, &["migrate", "rollback", "--plan", h, "--vault", "v"], 0);
    assert!(!bundle.exists());
}
