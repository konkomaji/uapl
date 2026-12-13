use uapl_import::zip::inspect;
const ZIP: &[u8] = include_bytes!("../../../fixtures/synthetic.zip");
fn center(b: &[u8]) -> usize {
    b.windows(4).position(|x| x == b"PK\x01\x02").unwrap()
}
#[test]
fn valid_stored_and_compressed() {
    let result = inspect(ZIP).unwrap();
    assert_eq!(result["files"], 2);
    assert_eq!(result["json_or_jsonl"], 1);
    assert!(!result.to_string().contains("private"));
}
#[test]
fn all_truncations_and_mutations_are_bounded() {
    for i in 0..ZIP.len() {
        assert!(inspect(&ZIP[..i]).is_err());
        let mut b = ZIP.to_vec();
        b[i] ^= 255;
        let _ = inspect(&b);
    }
}
#[test]
fn unsafe_names() {
    for name in [
        "../a.json",
        "C:/a.json",
        "/abs.json",
        "CON.xxxxx",
        "testa.zip",
        "a\\\\a.json",
        "foo/./abc",
        "foo/a.key",
    ] {
        let mut b = ZIP.to_vec();
        assert_eq!(name.len(), 9);
        let c = center(&b);
        for pos in [30, c + 46] {
            b[pos..pos + 9].copy_from_slice(name.as_bytes())
        }
        assert!(inspect(&b).is_err(), "{name}");
    }
}
#[test]
fn reject_link_corruption_flags_and_expansion() {
    let c = center(ZIP);
    for pos in [c + 41, 39, c + 16, c + 42, 6, c + 8, c + 24, 30] {
        let mut b = ZIP.to_vec();
        b[pos] ^= 0xff;
        assert!(inspect(&b).is_err(), "byte {pos}");
    }
    let mut b = ZIP.to_vec();
    b[c + 41] = 0xa0;
    assert!(inspect(&b).is_err());
    let mut b = ZIP.to_vec();
    b[c + 24..c + 28].copy_from_slice(&1_000_000u32.to_le_bytes());
    assert!(inspect(&b).unwrap_err().to_string().contains("expansion"));
}
