#![forbid(unsafe_code)]
use anyhow::{Result, ensure};
use std::{fs, io::Read, os::windows::fs::OpenOptionsExt, path::Path};
use zeroize::Zeroizing;

pub const MAX_SOURCE: usize = 64 * 1024 * 1024;
/// Hold a read-only handle that denies other writers and deletion during capture.
pub fn snapshot(path: &Path, extension: &str) -> Result<Zeroizing<Vec<u8>>> {
    uapl_discovery::checked_root(
        path.parent()
            .ok_or_else(|| anyhow::anyhow!("missing parent"))?,
    )?;
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension)),
        "wrong source extension"
    );
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !uapl_discovery::blocked(&meta),
        "source blocked"
    );
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        m.is_file() && !uapl_discovery::blocked(&m) && m.len() <= MAX_SOURCE as u64,
        "blocked or over 64 MiB"
    );
    let mut bytes = Zeroizing::new(Vec::with_capacity(m.len() as usize));
    (&file).take(m.len() + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == m.len() && m.modified()? == file.metadata()?.modified()?,
        "source changed during capture"
    );
    Ok(bytes)
}
pub mod zip;

pub mod transcript;
