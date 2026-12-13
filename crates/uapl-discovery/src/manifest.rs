use super::*;
use std::{collections::HashSet, io::Read};

pub fn inspect(path: &Path) -> io::Result<(Value, bool)> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    checked_root(parent)?;
    let m = fs::symlink_metadata(path)?;
    if blocked(&m) || !m.is_file() || path.extension().is_none_or(|s| s != "json") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(1048577)
        .read_to_end(&mut bytes)?;
    let bad = io::ErrorKind::InvalidData;
    if bytes.len() > 1048576 {
        return Err(bad.into());
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| bad)?;
    let files = v["data_files"].as_array().ok_or(bad)?;
    if files.is_empty()
        || files.len() > 4096
        || v["total_files"].as_u64() != Some(files.len() as u64)
    {
        return Err(bad.into());
    }
    let mut names = HashSet::new();
    let mut entries = vec![];
    let mut missing = 0;
    for (i, f) in files.iter().enumerate() {
        let name = f["filename"].as_str().ok_or(bad)?;
        if name.len() > 255
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
            || !name.to_ascii_lowercase().ends_with(".zip")
            || !names.insert(name.to_ascii_lowercase())
        {
            return Err(bad.into());
        }
        let category = f["category"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "projects"
                        | "light_metadata"
                        | "memories"
                        | "frames"
                        | "reflections"
                        | "conversations"
                )
            })
            .unwrap_or("other");
        entries.push(json!({"index":i,"category":category,"status":"missing"}));
    }
    // Compare names from the directory listing. Never open a path supplied by a manifest.
    for e in fs::read_dir(parent)? {
        let e = e?;
        let Some(name) = e.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !names.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        if let Some(i) = files.iter().position(|f| f["filename"] == name) {
            let m = e.metadata()?;
            entries[i]["status"] = json!(if blocked(&m) || !m.is_file() || m.len() == 0 {
                "blocked_or_empty"
            } else {
                "present_unverified"
            });
        }
    }
    let mut present = 0;
    for row in &entries {
        if row["status"] == "missing" {
            missing += 1
        }
        if row["status"] == "present_unverified" {
            present += 1
        }
    }
    Ok((
        json!({"phase":"check-export","expected":files.len(),"present_unverified":present,"missing":missing,"entries":entries}),
        present != files.len(),
    ))
}
