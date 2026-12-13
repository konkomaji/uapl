//! Strict ZIP32 validation. No filesystem extraction or recursive decoding.
use anyhow::{Context, Result, ensure};
use flate2::{Decompress, FlushDecompress, Status};
use serde_json::{Value, json};
use std::collections::HashSet;
use zeroize::Zeroizing;

fn field(b: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    b.get(at..at + n).context("truncated ZIP field")
}
fn short(b: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(field(b, at, 2)?.try_into()?) as usize)
}
fn long(b: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(field(b, at, 4)?.try_into()?) as usize)
}
fn safe_name(name: &str) -> bool {
    let path = name.strip_suffix('/').unwrap_or(name);
    !path.is_empty()
        && path.len() <= 1024
        && path.split('/').count() <= 32
        && path.split('/').all(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_uppercase();
            !part.is_empty()
                && !part.ends_with([' ', '.'])
                && !part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
                && !part.chars().any(char::is_control)
                && !matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                && !["COM", "LPT"].iter().any(|p| {
                    stem.strip_prefix(p)
                        .is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric))
                })
                && !matches!(
                    part.to_ascii_lowercase().as_str(),
                    "credentials"
                        | "credentials.json"
                        | ".credentials.json"
                        | ".env"
                        | "cookies"
                        | "id_rsa"
                        | "id_ed25519"
                )
                && !part.to_ascii_lowercase().ends_with(".key")
                && !part.to_ascii_lowercase().ends_with(".pem")
        })
}

fn extra(mut b: &[u8]) -> Result<()> {
    while !b.is_empty() {
        ensure!(
            matches!(short(b, 0)?, 0x5455 | 0x7875 | 0x000a),
            "unsupported ZIP extra field"
        );
        b = b.get(4 + short(b, 2)?..).context("truncated extra field")?;
    }
    Ok(())
}

pub fn inspect(b: &[u8]) -> Result<Value> {
    visit(b, |_, _, _| Ok(()))
}
/// Callers must discard all derived data if validation later fails.
pub fn visit(b: &[u8], mut consume: impl FnMut(usize, &str, &[u8]) -> Result<()>) -> Result<Value> {
    ensure!(
        b.len() <= super::MAX_SOURCE && b.len() >= 22,
        "invalid ZIP size"
    );
    let end = &b[b.len() - 22..];
    ensure!(
        end.starts_with(b"PK\x05\x06") && long(end, 4)? == 0 && short(end, 20)? == 0,
        "expected single-disk ZIP32 without archive comment"
    );
    let count = short(end, 10)?;
    ensure!(
        (1..=4096).contains(&count) && short(end, 8)? == count,
        "invalid ZIP entry count"
    );
    let central = long(end, 16)?;
    ensure!(
        central + long(end, 12)? == b.len() - 22,
        "invalid central directory"
    );
    let mut cursor = central;
    let mut offset = 0;
    let mut total = 0;
    let mut names = HashSet::new();
    let mut files = 0;
    let mut json_files = 0;
    for i in 0..count {
        let result = (|| -> Result<()> {
            let h = field(b, cursor, 46)?;
            ensure!(
                h.starts_with(b"PK\x01\x02") && short(h, 34)? == 0 && long(h, 42)? == offset,
                "unexpected entry layout"
            );
            let flags = short(h, 8)?;
            let method = short(h, 10)?;
            ensure!(
                flags & !0x80e == 0 && matches!(method, 0 | 8),
                "encrypted or unsupported ZIP method"
            );
            let attr = long(h, 38)?;
            let mode = (attr >> 16) & 0xf000;
            ensure!(
                matches!(mode, 0 | 0x4000 | 0x8000) && attr & 0x400 == 0,
                "link or special entry"
            );
            let crc = long(h, 16)?;
            let packed = long(h, 20)?;
            let size = long(h, 24)?;
            total += size;
            ensure!(
                size <= 32 * 1024 * 1024
                    && total <= 256 * 1024 * 1024
                    && size <= packed.saturating_mul(200),
                "expansion limit exceeded"
            );
            let n = short(h, 28)?;
            let x = short(h, 30)?;
            let name = std::str::from_utf8(field(b, cursor + 46, n)?)?;
            ensure!(safe_name(name), "unsafe or excluded entry name");
            let key = name.trim_end_matches('/').to_lowercase();
            ensure!(names.insert(key.clone()), "duplicate entry");
            extra(field(b, cursor + 46 + n, x)?)?;
            cursor += 46 + n + x + short(h, 32)?;
            let local = field(b, offset, 30)?;
            ensure!(
                local.starts_with(b"PK\x03\x04")
                    && local[4..14] == h[6..16]
                    && short(local, 26)? == n
                    && field(b, offset + 30, n)? == name.as_bytes(),
                "local header mismatch"
            );
            let lx = short(local, 28)?;
            extra(field(b, offset + 30 + n, lx)?)?;
            offset += 30 + n + lx;
            let data = field(b, offset, packed)?;
            offset += packed;
            if flags & 8 == 0 {
                ensure!(local[14..26] == h[16..28], "local sizes or CRC mismatch");
            } else {
                ensure!(
                    local[14..26] == [0; 12]
                        && field(b, offset, 4)? == b"PK\x07\x08"
                        && field(b, offset + 4, 12)? == &h[16..28],
                    "invalid data descriptor"
                );
                offset += 16;
            }
            ensure!(offset <= central, "overlapping ZIP regions");
            let mut buf = Zeroizing::new(Vec::new());
            let raw = if method == 0 {
                ensure!(packed == size, "invalid stored length");
                data
            } else {
                buf.resize(size + 1, 0);
                let mut decoder = Decompress::new(false);
                let status = decoder.decompress(data, &mut buf, FlushDecompress::Finish)?;
                ensure!(
                    status == Status::StreamEnd
                        && decoder.total_in() == packed as u64
                        && decoder.total_out() == size as u64,
                    "deflate length mismatch"
                );
                &buf[..size]
            };
            ensure!(crc32fast::hash(raw) as usize == crc, "CRC mismatch");
            if name.ends_with('/') {
                ensure!(size == 0 && mode != 0x8000, "invalid directory");
            } else {
                ensure!(mode != 0x4000 && attr & 16 == 0, "invalid file type");
                ensure!(
                    !key.ends_with(".zip")
                        && !raw.starts_with(b"PK\x03\x04")
                        && !raw.starts_with(b"PK\x05\x06"),
                    "nested ZIP blocked"
                );
                consume(i + 1, &key, raw)?;
                files += 1;
                if key.ends_with(".json") || key.ends_with(".jsonl") {
                    json_files += 1
                }
            }
            Ok(())
        })();
        if let Err(err) = result {
            anyhow::bail!("entry {}: {}", i + 1, err)
        }
    }
    ensure!(
        cursor == b.len() - 22 && offset == central && files > 0,
        "inconsistent ZIP directory or no files"
    );
    Ok(json!({"entries":count,"files":files,"json_or_jsonl":json_files,"expanded_bytes":total}))
}
