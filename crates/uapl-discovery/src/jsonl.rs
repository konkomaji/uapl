use super::*;
use std::io::{BufRead, BufReader, Read};

const MAX: usize = 1024 * 1024;
pub fn check(path: &Path) -> io::Result<(Value, bool)> {
    checked_root(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let before = fs::symlink_metadata(path)?;
    if blocked(&before) || !before.is_file() || path.extension().is_none_or(|s| s != "jsonl") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = fs::File::open(path)?;
    let (mut report, partial) = inspect(BufReader::new((&file).take(before.len())))?;
    let after = file.metadata()?;
    let changed = before.len() != after.len()
        || before.modified()? != after.modified()?
        || report["bytes"] != before.len();
    report["unstable"] = json!(changed);
    Ok((report, partial || changed))
}

pub fn inspect(mut input: impl BufRead) -> io::Result<(Value, bool)> {
    let mut line = Vec::new();
    let (mut lines, mut bytes, mut invalid, mut large, mut objects) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut errors = vec![];
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take((MAX + 2) as u64)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let start = bytes;
        bytes += n as u64;
        lines += 1;
        if line.last() == Some(&b'\n') {
            line.pop();
        } else if n == MAX + 2 {
            bytes += input.skip_until(b'\n')? as u64;
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let reason = if line.len() > MAX {
            large += 1;
            "oversize"
        } else if serde_json::from_slice::<Value>(&line).is_ok_and(|v| v.is_object()) {
            objects += 1;
            continue;
        } else {
            invalid += 1;
            "invalid_or_non_object"
        };
        if errors.len() < 100 {
            errors.push(json!({"line":lines,"byte_offset":start,"reason":reason}));
        }
    }
    Ok((
        json!({"phase":"check-jsonl","lines":lines,"bytes":bytes,"objects":objects,"invalid":invalid,"oversize":large,"errors":errors,"truncated_errors":large+invalid>100}),
        invalid + large > 0 || lines == 0,
    ))
}
#[test]
fn bounded_and_recovers() {
    let mut bytes = b"{}\r\nsecret\n".to_vec();
    bytes.extend(vec![b'a'; MAX + 40]);
    bytes.extend(b"\n{\"type\":\"user\"}");
    let (v, partial) = inspect(bytes.as_slice()).unwrap();
    assert!(partial);
    assert_eq!(v["bytes"], bytes.len());
    assert_eq!(v["objects"], 2);
    assert_eq!(v["oversize"], 1);
    assert_eq!(v["invalid"], 1);
    assert_eq!(v["errors"][1]["byte_offset"], 11);
    assert!(!v.to_string().contains("secret"));
}
#[test]
fn issue_sample_is_bounded() {
    let (v, partial) = inspect(&b"[]\n".repeat(200)[..]).unwrap();
    assert!(partial);
    assert_eq!(v["invalid"], 200);
    assert_eq!(v["errors"].as_array().unwrap().len(), 100);
}
