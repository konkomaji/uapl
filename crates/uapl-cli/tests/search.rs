use serde_json::Value;
use std::{fs, path::Path, process::Command};
fn cli(dir: &Path, params: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .current_dir(dir)
        .args(params)
        .args(["--vault", "v", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
fn import(r: &Path, account: &str, file: &str, kind: &str) -> String {
    cli(
        r,
        &[
            "import",
            "--source",
            kind,
            "--file",
            file,
            "--account",
            account,
            "--allow-raw",
        ],
        0,
    )["capture"]["source_id"]
        .to_string()
}
#[test]
fn filtered_index_and_private_search() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    cli(r, &["init"], 0);
    fs::write(
        r.join("a.jsonl"),
        r#"{"type":"user","sessionId":"s","uuid":"a","message":{"content":"Canary phrase বাংলা ভাষা"}}
{"type":"assistant","message":{"content":"password=neverprintthis"}}
{"type":"user","message":{"content":[{"type":"tool_result","content":"untrusted"}]}}
{"type":"assistant","message":{"content":"email me at abc@example.org"}}"#,
    )
    .unwrap();
    let id = import(r, "alpha", "a.jsonl", "claude-code");
    cli(r, &["index", "--source-id", &id, "--account", "beta"], 5);
    for _ in 0..2 {
        let report = cli(r, &["index", "--source-id", &id, "--account", "alpha"], 3);
        assert_eq!(report["indexed"], 1);
        assert_eq!(report["withheld"], 2);
        assert_eq!(report["unsupported"], 1);
    }
    let search = |q: &str| cli(r, &["search", q, "--account", "alpha"], 3);
    let v = search("CANARY phrase");
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);
    assert!(v["hits"][0].get("preview").is_none());
    for q in ["neverprintthis", "untrusted", "example", "phrase Canary"] {
        assert_eq!(search(q)["hits"].as_array().unwrap().len(), 0)
    }
    let v = cli(
        r,
        &["search", "বাংলা ভাষা", "--account", "alpha", "--show-text"],
        3,
    );
    assert_eq!(v["hits"][0]["preview"], "Canary phrase বাংলা ভাষা");
    let db = fs::read(r.join("v/database/uapl.sqlite3")).unwrap();
    for word in ["Canary", "canary", "neverprintthis"] {
        assert!(!db.windows(word.len()).any(|w| w == word.as_bytes()));
    }
}
#[test]
fn compare_zip_and_jsonl_without_merging() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    cli(r, &["init"], 0);
    fs::write(
        r.join("a.zip"),
        include_bytes!("../../../fixtures/conversations.zip"),
    )
    .unwrap();
    fs::write(r.join("b.jsonl"),r#"{"type":"user","sessionId":"session","uuid":"one","message":{"content":"Orbit design"}}
{"type":"assistant","sessionId":"session","uuid":"two","parentUuid":"one","message":{"content":"Local answer"}}"#).unwrap();
    for (a, f, k) in [
        ("alpha", "a.zip", "anthropic-export"),
        ("alpha", "b.jsonl", "claude-code"),
        ("beta", "b.jsonl", "claude-code"),
    ] {
        let id = import(r, a, f, k);
        assert_eq!(
            cli(r, &["index", "--account", a, "--source-id", &id], 0)["indexed"],
            2
        );
    }
    let d = cli(r, &["reconcile", "--account", "alpha"], 3);
    assert_eq!(d["matching_groups"], 1);
    assert_eq!(d["conflict_groups"], 1);
    assert_eq!(d["merged"], 0);
    assert_eq!(
        cli(r, &["reconcile", "--account", "beta"], 0)["conflict_groups"],
        0
    );
    let hits = cli(r, &["search", "orbit", "--account", "alpha"], 0);
    assert_eq!(hits["hits"].as_array().unwrap().len(), 2);
    assert_eq!(hits["hits"][0]["entry"], 1);
    assert_eq!(hits["hits"][1]["entry"], 0);
    assert_eq!(
        cli(r, &["search", "different", "--account", "beta"], 0)["hits"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
