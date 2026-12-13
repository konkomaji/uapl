use serde_json::Value;
use std::{fs, path::Path, process::Command};
fn run(dir: &Path, args: &[&str], exit: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!v.to_string().contains("private-example"));
    v
}
#[test]
fn archive_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let raw = include_bytes!("../../../fixtures/synthetic.zip");
    run(r, &["init", "--vault", "vault"], 0);
    let import = |account: &str, exit| {
        run(
            r,
            &[
                "import",
                "--vault",
                "vault",
                "--account",
                account,
                "--file",
                "src.zip",
                "--source",
                "anthropic-export",
                "--allow-raw",
            ],
            exit,
        )
    };
    fs::write(r.join("src.zip"), &raw[..40]).unwrap();
    import("a", 4);
    let list = || run(r, &["captures", "--account", "a", "--vault", "vault"], 0);
    assert_eq!(list()["items"].as_array().unwrap().len(), 0);
    fs::write(r.join("src.zip"), raw).unwrap();
    let first = import("a", 0);
    assert_eq!(first["capture"]["duplicate"], false);
    assert_eq!(import("a", 0)["capture"]["duplicate"], true);
    assert_ne!(
        import("b", 0)["capture"]["source_id"],
        first["capture"]["source_id"]
    );
    assert_eq!(list()["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        run(r, &["verify", "--vault", "vault"], 0)["verified_objects"],
        1
    );
    let id = first["capture"]["source_id"].to_string();
    let restore = |account: &str, exit| {
        run(
            r,
            &[
                "restore",
                "--account",
                account,
                "--vault",
                "vault",
                "--source-id",
                &id,
                "--output",
                "out.zip",
                "--allow-plaintext",
            ],
            exit,
        )
    };
    restore("b", 5);
    assert!(!r.join("out.zip").exists());
    restore("a", 0);
    restore("a", 5);
    assert_eq!(fs::read(r.join("out.zip")).unwrap(), raw);
    assert_eq!(fs::read(r.join("src.zip")).unwrap(), raw);
}
#[test]
fn partial_transcript_is_lossless() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let raw = b"{\"x\":\"private-example\"}\r\nbad\n{}";
    fs::write(r.join("src.jsonl"), raw).unwrap();
    run(r, &["init", "--vault", "vault"], 0);
    let v = run(
        r,
        &[
            "import",
            "--vault",
            "vault",
            "--source",
            "claude-code",
            "--account",
            "a",
            "--allow-raw",
            "--file",
            "src.jsonl",
        ],
        3,
    );
    assert_eq!(v["structure"]["invalid"], 1);
    let id = v["capture"]["source_id"].to_string();
    run(
        r,
        &[
            "restore",
            "--account",
            "a",
            "--vault",
            "vault",
            "--source-id",
            &id,
            "--output",
            "out.jsonl",
            "--allow-plaintext",
        ],
        0,
    );
    assert_eq!(fs::read(r.join("out.jsonl")).unwrap(), raw);
}
