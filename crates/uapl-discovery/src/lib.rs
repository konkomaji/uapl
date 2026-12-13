#![deny(unsafe_code)]
pub mod jsonl;
pub mod manifest;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
};

#[allow(unsafe_code)]
mod drives {
    use super::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    pub fn kind(letter: u8) -> u32 {
        let name = [letter as u16, 58, 92, 0];
        // SAFETY: name is a terminated UTF-16 drive path valid through the call.
        unsafe { GetDriveTypeW(name.as_ptr()) }
    }
    pub fn volumes() -> io::Result<Vec<Value>> {
        // SAFETY: no arguments or caller buffers.
        let mask = unsafe { GetLogicalDrives() };
        if mask == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut result = vec![];
        for n in 0..26 {
            if mask & (1 << n) == 0 {
                continue;
            }
            let letter = b'A' + n;
            let root = format!("{}:\\", letter as char);
            let ty = kind(letter);
            let mut row = json!({"root":root,"type":match ty{2=>"removable",3=>"fixed",4=>"network",5=>"optical",6=>"ram",_=>"unknown"},"status":"skipped"});
            if ty == 3 {
                let name = [letter as u16, 58, 92, 0];
                let mut free = 0u64;
                let mut fsname = [0u16; 64];
                let null = std::ptr::null_mut();
                // SAFETY: all output pointers are optional or refer to live, sized buffers.
                let ok = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, null, null) };
                let info = unsafe {
                    GetVolumeInformationW(
                        name.as_ptr(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        fsname.as_mut_ptr(),
                        64,
                    )
                };
                if ok != 0 {
                    row["available_bytes"] = json!(free)
                }
                if info != 0 {
                    row["filesystem"] = json!(String::from_utf16_lossy(
                        fsname.split(|x| *x == 0).next().unwrap()
                    ))
                }
                row["status"] = json!(if ok != 0 && info != 0 && fs::read_dir(&root).is_ok() {
                    "accessible"
                } else {
                    "incomplete"
                });
            }
            result.push(row);
        }
        Ok(result)
    }
}
pub use drives::volumes;

#[derive(Default, Serialize)]
pub struct Counts {
    pub candidates: u64,
    pub bytes: u64,
    pub excluded: u64,
    pub errors: u64,
    pub directories: u64,
    pub unrelated: u64,
}

pub fn blocked(m: &fs::Metadata) -> bool {
    // Reparse, offline, recall-on-open, recall-on-data-access.
    m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
}
pub fn checked_root(path: &Path) -> io::Result<()> {
    let Some(Component::Prefix(p)) = path.components().next() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let Prefix::Disk(letter) = p.kind() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    if !path.is_absolute()
        || drives::kind(letter) != 3
        || path.components().any(|x| x == Component::ParentDir)
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let m = fs::symlink_metadata(parent)?;
        if blocked(&m) || !m.is_dir() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

fn classify(name: &str, scope: Option<&'static str>, dir: bool) -> Option<&'static str> {
    match (name, dir) {
        (".claude", true) => Some("claude"),
        (".claude-plugin", true) => Some("plugins"),
        ("claude.md" | "claude.local.md", false) => Some("instructions"),
        (".mcp.json", false) => Some("mcp"),
        (".claude.json", false) => Some("configuration"),
        ("claude.exe", false) => Some("installation"),
        _ if scope.is_none() => None,
        ("projects" | "sessions", true) => Some("sessions"),
        ("skills", true) => Some("skills"),
        ("commands", true) => Some("commands"),
        ("plugins", true) => Some("plugins"),
        ("agents", true) => Some("agents"),
        ("rules", true) => Some("rules"),
        ("hooks", true) => Some("hooks"),
        ("settings.json" | "settings.local.json", false) => Some("settings"),
        (_, false) if name.ends_with(".jsonl") => Some("jsonl"),
        _ if scope == Some("claude") => Some("unknown"),
        _ => scope,
    }
}

pub fn discover(root: &Path, config: bool, mut emit: impl FnMut(&Path, &str, u64)) -> Counts {
    walk(root, config, |p, k, n| {
        emit(p, k, n);
        true
    })
    .0
}
pub fn walk(
    root: &Path,
    config: bool,
    mut emit: impl FnMut(&Path, &str, u64) -> bool,
) -> (Counts, bool) {
    let mut c = Counts::default();
    if checked_root(root).is_err() {
        if !emit(root, "root_unavailable_or_blocked", 0) {
            return (c, true);
        }
        c.errors += 1;
        return (c, false);
    }
    let mut stack = vec![(root.to_owned(), config.then_some("claude"), 0)];
    while let Some((dir, scope, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            if !emit(&dir, "inaccessible", 0) {
                return (c, true);
            }
            c.errors += 1;
            continue;
        };
        c.directories += 1;
        for entry in entries {
            let Ok(e) = entry else {
                if !emit(&dir, "entry_error", 0) {
                    return (c, true);
                }
                c.errors += 1;
                continue;
            };
            let path = e.path();
            let Ok(meta) = e.metadata() else {
                if !emit(&path, "metadata_error", 0) {
                    return (c, true);
                }
                c.errors += 1;
                continue;
            };
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if blocked(&meta)
                || matches!(
                    name.as_str(),
                    ".git"
                        | "node_modules"
                        | ".ssh"
                        | ".aws"
                        | "credentials"
                        | "cookies"
                        | "target"
                )
                || name.starts_with(".env")
                || name.contains("credential")
                || name.ends_with(".pem")
                || name.ends_with(".key")
            {
                if !emit(&path, "excluded", 0) {
                    return (c, true);
                }
                c.excluded += 1;
                continue;
            }
            let kind = classify(&name, scope, meta.is_dir());
            if meta.is_dir() {
                if depth >= 64 || stack.len() >= 8192 {
                    if !emit(&path, "traversal_limit", 0) {
                        return (c, true);
                    }
                    c.errors += 1;
                    continue;
                }
                if let Some(k) = kind
                    && !emit(&path, k, 0)
                {
                    return (c, true);
                }
                stack.push((path, kind, depth + 1));
            } else if let Some(k) = kind {
                if !emit(&path, k, meta.len()) {
                    return (c, true);
                }
                c.candidates += 1;
                c.bytes += meta.len();
            } else {
                c.unrelated += 1
            }
        }
    }
    (c, false)
}
