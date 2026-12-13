use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn call(dir: &Path, args: &[&str], exit: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_uapl"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn restart_after_pause() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::create_dir(root.join("source")).unwrap();
    fs::create_dir(root.join("wrong")).unwrap();
    fs::write(root.join("source/CLAUDE.md"), "sample").unwrap();
    call(root, &["init", "--vault", "v"], 0);
    call(root, &["init", "--vault", "v"], 5);
    let pause = call(
        root,
        &["scan", "--root", "source", "--vault", "v", "--limit", "1"],
        3,
    );
    let id = pause["scan_id"].as_str().unwrap();
    assert_eq!(
        call(root, &["pending", "--vault", "v"], 0)["scan_ids"],
        json!([id])
    );
    call(
        root,
        &["scan", "--root", "wrong", "--vault", "v", "--resume", id],
        5,
    );
    call(root, &["scan", "--root", ".", "--vault", "v"], 5);
    fs::write(root.join("source/.mcp.json"), "{}").unwrap();
    let args = ["scan", "--root", "source", "--vault", "v", "--resume", id];
    let done = call(root, &args, 0);
    assert_eq!(done["saved"], 1);
    assert_eq!(done["reused"], 1);
    assert_eq!(done["counts"]["candidates"], 2);
    call(root, &args, 5);
    assert_eq!(
        call(root, &["verify", "--vault", "v"], 0)["verified_objects"],
        0
    );
}
#[test]
fn private_manifest() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let args = ["check-export", "--manifest", "test.json"];
    for (name, exit) in [("../bad.zip", 5), ("C:bad.zip", 5), ("one.zip", 3)] {
        let v = json!({"total_files":1,"data_files":[{"filename":name,"category":"secret","export_url":"secret"}]});
        fs::write(r.join("test.json"), v.to_string()).unwrap();
        let result = call(r, &args, exit);
        assert!(!result.to_string().contains("secret"));
    }
    fs::write(r.join("one.zip"), "fake").unwrap();
    let result = call(r, &args, 0);
    assert_eq!(result["present_unverified"], 1);
    assert_eq!(result["entries"][0]["category"], "other");
}
