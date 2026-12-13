use serde_json::Value;
use std::{fs, path::Path, process::Command};
fn scan(root: &Path, code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .args(["discover", "--dry-run", "--json", "--root"])
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn scoped_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::create_dir_all(r.join(".claude/skills/example")).unwrap();
    fs::write(r.join(".claude/skills/example/SKILL.md"), "private").unwrap();
    fs::write(r.join("unrelated.jsonl"), "private").unwrap();
    fs::write(r.join("CLAUDE.md"), "abc").unwrap();
    let v = scan(r, 0);
    assert_eq!(v["counts"]["candidates"], 2);
    assert_eq!(v["counts"]["bytes"], 10);
    assert_eq!(v["counts"]["unrelated"], 1);
    assert!(!v.to_string().contains("example"));
    assert!(!v.to_string().contains("private"));
    fs::write(r.join(".claude/.credentials.json"), "secret").unwrap();
    let v = scan(r, 3);
    assert_eq!(v["counts"]["excluded"], 1);
    assert_eq!(v["counts"]["candidates"], 2);
    assert_eq!(fs::read_to_string(r.join("CLAUDE.md")).unwrap(), "abc");
}
#[test]
fn unavailable() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(scan(&tmp.path().join("missing"), 3)["counts"]["errors"], 1);
}
#[test]
fn explicit_dry_run() {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .args(["discover", "--root", "."])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
#[test]
fn temporary_vault() {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .args(["self-test", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["verified_objects"], 3);
}
