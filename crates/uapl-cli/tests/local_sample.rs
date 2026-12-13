//! Opt-in parser check. No transcript is written or printed.
use std::path::PathBuf;
use uapl_import::{snapshot, transcript::History};
#[test]
#[ignore = "requires an explicitly selected local Claude Code JSONL"]
fn local_branch_in_memory() {
    let path = PathBuf::from(std::env::var_os("UAPL_SAMPLE").expect("set UAPL_SAMPLE"));
    let raw = snapshot(&path, "jsonl").expect("cannot read selected file");
    let history = History::read("jsonl", &raw, "local-test", 0, 0).expect("no eligible history");
    let (list, partial) = history.branches();
    println!("counts={}", list["selection_counts"]);
    let tip = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["selectable"] == true)
        .and_then(|v| v["tip"].as_u64())
        .expect("no selectable tip");
    let context = history.context(Some(tip as usize), true).unwrap();
    let rows = context["messages"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.len() <= 100);
    assert_eq!(rows.last().unwrap()["sequence"], tip);
    assert!(
        rows.iter()
            .all(|m| matches!(m["role"].as_str(), Some("user" | "assistant"))
                && !uapl_ir::sensitive(m["text"].as_str().unwrap()))
    );
    println!(
        "endpoints={} selected_messages={} partial={partial}",
        list["endpoints"],
        rows.len()
    );
}
