//! Shared Codex and Antigravity project mapping. Never activate a profile or run source scripts.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use uapl_discovery::checked_root;
use uapl_import::snapshot;
pub fn project_target(target: &str) -> bool {
    matches!(target, "codex" | "antigravity")
}
pub fn antigravity_probe() -> Value {
    let candidate = std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            dir.is_absolute()
                && checked_root(&dir).is_ok()
                && fs::symlink_metadata(dir.join("agy.exe"))
                    .is_ok_and(|m| m.is_file() && !uapl_discovery::blocked(&m))
        })
    });
    json!({"phase":"probe","target":"antigravity","path_candidate":candidate,"native_verified":false,"executed":false,
    "instructions":"AGENTS.md","skills":".agents/skills/<name>/SKILL.md","mode":"isolated_project","schema":1,
    "reference":"https://antigravity.google/docs/rules/"})
}
pub fn probe() -> Value {
    let dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut version = None;
    for dir in dirs {
        if !dir.is_absolute() || checked_root(&dir).is_err() {
            continue;
        }
        let path = dir.join("node_modules/@openai/codex/package.json");
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.len() < 65536 && m.is_file()) {
            continue;
        }
        let Ok(bytes) = snapshot(&path, "json") else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if v["name"] == "@openai/codex"
            && let Some(s) = v["version"].as_str()
            && s.len() < 40
            && s.split('.').count() == 3
            && s.split('.').all(|n| n.parse::<u32>().is_ok())
        {
            version = Some(s.to_owned());
            break;
        }
    }
    json!({"phase":"probe","target":"codex","package_version":version,"native_verified":false,"executed":false,
 "instructions":"AGENTS.md","skills":".agents/skills/<name>/SKILL.md","mode":"isolated_project"})
}
fn skill(name: &str, text: &str) -> bool {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('-')
        || name.ends_with('-')
        || name.contains("--")
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return false;
    }
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return false;
    }
    let (mut named, mut described) = (false, false);
    for line in lines.by_ref() {
        if line == "---" {
            return named && described && lines.any(|l| !l.trim().is_empty());
        }
        if let Some(v) = line.strip_prefix("name: ") {
            if named || v != name {
                return false;
            }
            named = true
        } else if let Some(v) = line.strip_prefix("description: ") {
            if described
                || v.trim().is_empty()
                || v.len() > 1024
                || !v.chars().next().is_some_and(char::is_alphanumeric)
                || v.contains(['#', ':', '\t'])
            {
                return false;
            }
            described = true
        } else {
            return false;
        }
    }
    false
}
pub fn safe_component(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
    !part.is_empty()
        && part.len() <= 96
        && !part.starts_with('.')
        && !part.ends_with([' ', '.'])
        && part
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'))
        && !matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "COM" | "LPT")
        && !["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric))
        })
}
pub fn mapping(doc: &Value) -> Option<String> {
    let path = doc["relative"].as_str()?;
    let body = doc["body"].as_str()?;
    if body.trim().is_empty()
        || body.contains('\0')
        || body.lines().any(|s| s.trim_start().starts_with('@'))
    {
        return None;
    }
    if path.eq_ignore_ascii_case("CLAUDE.md") && body.len() <= 32768 {
        return Some("AGENTS.md".into());
    }
    let parts = path.split('/').collect::<Vec<_>>();
    if let Some((name, dirs)) = parts.split_last()
        && name.eq_ignore_ascii_case("CLAUDE.md")
        && body.len() <= 32768
        && !dirs.is_empty()
        && dirs.len() <= 16
        && dirs.iter().all(|part| safe_component(part))
    {
        return Some(format!("{}/AGENTS.md", dirs.join("/")));
    }
    if let [".claude", "skills", name, "SKILL.md"] = parts.as_slice()
        && safe_component(name)
        && skill(name, body)
    {
        return Some(format!(".agents/skills/{name}/SKILL.md"));
    }
    None
}
pub fn handoff(context: &Value) -> Result<String> {
    ensure!(
        context["format"] == "uapl-context-v1"
            && context["excerpts_only"] == false
            && context["trust"] == "untrusted history",
        "invalid handoff"
    );
    Ok(serde_json::to_string_pretty(context)?)
}
pub fn files(v: &Value) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if !project_target(v["adapter_lock"]["target"].as_str().unwrap_or("")) {
        return Ok(out);
    }
    for doc in v["documents"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("invalid documents"))?
    {
        if let Some(rel) = mapping(doc) {
            ensure!(doc["target"] == rel, "target mapping mismatch");
            let text = doc["body"].as_str().unwrap();
            ensure!(
                out.insert(rel, text.to_owned()).is_none(),
                "conflicting paths"
            );
        }
    }
    if v["coverage"]["include_handoff"] == true {
        out.insert("UAPL_CONTEXT.json".into(), handoff(&v["context"])?);
    }
    if let Some(config) = v["disabled_mcp_config"].as_str() {
        ensure!(
            v["adapter_lock"]["target"] == "codex"
                && v["coverage"]["include_mcp"] == true
                && super::migration::valid_config(config),
            "unexpected MCP configuration"
        );
        out.insert(".codex/config.toml".into(), config.to_owned());
    }
    Ok(out)
}
pub fn materialize(root: &Path, v: &Value) -> Result<()> {
    for (path, text) in files(v)? {
        let file = root.join(path);
        let parent = file.parent().unwrap();
        fs::create_dir_all(parent)?;
        checked_root(parent)?;
        let mut w = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(file)?;
        std::io::Write::write_all(&mut w, text.as_bytes())?;
        w.sync_all()?;
    }
    Ok(())
}
pub fn validate(root: &Path, v: &Value) -> Result<()> {
    validate_tree(root, v, true)
}
pub fn validate_tree(root: &Path, v: &Value, review: bool) -> Result<()> {
    checked_root(root)?;
    let mut expected = files(v)?;
    let metadata_file = if review {
        "review.json"
    } else {
        ".uapl-receipt"
    };
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir)? {
            let e = e?;
            let path = e.path();
            let rel = path
                .strip_prefix(root)?
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid path"))?
                .replace('\\', "/");
            let m = e.metadata()?;
            ensure!(!uapl_discovery::blocked(&m), "unsafe file");
            if m.is_dir() {
                ensure!(
                    expected.keys().any(|k| k.starts_with(&format!("{rel}/"))),
                    "unexpected directory"
                );
                dirs.push(path);
            } else if rel != metadata_file {
                let extension = if rel == "UAPL_CONTEXT.json" {
                    "json"
                } else if rel == ".codex/config.toml" {
                    "toml"
                } else {
                    "md"
                };
                let text = expected
                    .remove(&rel)
                    .ok_or_else(|| anyhow::anyhow!("unexpected file"))?;
                ensure!(
                    m.len() == text.len() as u64 && *snapshot(&path, extension)? == text.as_bytes(),
                    "staged document changed"
                );
            }
        }
    }
    ensure!(expected.is_empty(), "missing file");
    Ok(())
}
