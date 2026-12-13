//! Portable review only. No harness profile, plugin or executable is installed.
use super::{Blocked, open_vault};
mod deploy;
mod integrations;
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
pub(crate) use integrations::valid_config;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uapl_discovery::{blocked, checked_root};
use uapl_import::snapshot;
use uapl_ir::sensitive;

#[derive(Debug)]
pub struct Conflict;
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Package changed or transaction state is ambiguous. Original files retained.")
    }
}
impl std::error::Error for Conflict {}

#[derive(Args)]
pub struct Selection {
    #[arg(long)]
    vault: PathBuf,
    #[arg(long)]
    project: PathBuf,
    #[arg(long)]
    account: Option<String>,
    /// Bind this plan to a new, separate project folder
    #[arg(long)]
    destination: Option<PathBuf>,
    /// Migrate project instructions without requiring a conversation
    #[arg(long,conflicts_with_all=["account","source_id","entry","conversation"])]
    instructions_only: bool,
    /// Generate disabled Codex recipes for recognised root MCP definitions
    #[arg(long)]
    include_mcp: bool,
    /// Select a visible message by its one-based sequence number
    #[arg(long, conflicts_with = "instructions_only")]
    tip: Option<usize>,
    /// Include the selected history as a separate plaintext context file
    #[arg(long, requires = "tip", conflicts_with = "instructions_only")]
    include_handoff: bool,
    #[arg(long)]
    source_id: Option<i64>,
    #[arg(long)]
    entry: Option<usize>,
    #[arg(long)]
    conversation: Option<usize>,
    #[arg(long,value_parser=["codex","freehand","antigravity"])]
    target: String,
}
#[derive(Args)]
pub struct Ticket {
    #[arg(long)]
    vault: PathBuf,
    #[arg(long)]
    plan: String,
}
#[derive(Subcommand)]
pub enum Action {
    /// Compute a package digest without creating a package
    Plan {
        #[command(flatten)]
        input: Selection,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        dry_run: bool,
    },
    /// Rebuild the exact plan and stage a plaintext review file
    Stage {
        #[command(flatten)]
        input: Selection,
        #[arg(long)]
        plan: String,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        allow_plaintext: bool,
    },
    /// Verify the staged or exported file against the plan
    Validate(Ticket),
    /// Publish to the private vault exports folder only
    Export {
        #[command(flatten)]
        ticket: Ticket,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        approve: bool,
    },
    /// Create a new project directory from a verified export
    Install {
        #[command(flatten)]
        ticket: Ticket,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        approve: bool,
    },
    /// Compare the installed project files with the reviewed export
    CheckInstall {
        #[command(flatten)]
        ticket: Ticket,
        #[arg(long)]
        destination: PathBuf,
    },
    /// Move the unchanged installed directory to the vault backups
    Uninstall {
        #[command(flatten)]
        ticket: Ticket,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        approve: bool,
    },
    /// Retain a staged or exported package under backups
    Rollback(Ticket),
}
pub fn probe() -> Value {
    let candidates = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .filter(|dir| dir.is_absolute() && checked_root(dir).is_ok())
        .any(|dir| {
            ["freehand.exe", "freehand.cmd", "freehand.bat"]
                .iter()
                .any(|name| {
                    fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_file() && !blocked(&m))
                })
        });
    json!({"phase":"probe","target":"freehand","path_candidate":candidates,"home_override":std::env::var_os("FREEHAND_HOME").is_some(),"version":null,"native_verified":false,"mode":"portable_review","executed":false})
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn build(s: &Selection) -> Result<(Vec<u8>, Value)> {
    let project = std::path::absolute(&s.project)?;
    let vault = std::path::absolute(&s.vault)?;
    checked_root(&project)?;
    checked_root(&vault)?;
    let lower = |p: &Path| -> Result<PathBuf> {
        Ok(p.canonicalize()?.to_string_lossy().to_lowercase().into())
    };
    let a = lower(&project)?;
    let b = lower(&vault)?;
    ensure!(
        !a.starts_with(&b) && !b.starts_with(&a),
        "use separate project and vault directories"
    );
    let isolated = crate::codex::project_target(&s.target);
    let binding = if let Some(dest) = &s.destination {
        ensure!(isolated, "choose Codex or Antigravity for installation");
        let (dest, binding) = deploy::destination(&vault, dest)?;
        if deploy::present(&dest)? || lower(dest.parent().unwrap())?.starts_with(&a) {
            return Err(Blocked("choose a new directory outside the source project".into()).into());
        }
        Some(binding)
    } else {
        None
    };
    let db = open_vault(vault)?;
    if s.include_handoff && !isolated {
        return Err(Blocked("Handoff requires Codex or Antigravity".into()).into());
    }
    let context = if s.instructions_only {
        Value::Null
    } else {
        let (Some(account), Some(source), Some(entry), Some(conversation)) =
            (&s.account, s.source_id, s.entry, s.conversation)
        else {
            return Err(Blocked("select a conversation or use --instructions-only".into()).into());
        };
        db.with_indexed_capture(account, source, |kind, raw, digest| {
            uapl_import::transcript::History::read(kind, raw, digest, entry, conversation)?
                .context(s.tip, s.include_handoff)
        })?
    };
    if s.include_mcp && s.target != "codex" {
        return Err(Blocked("MCP templates require the Codex target".into()).into());
    }
    let mut assessment = deploy::Assessment::default();
    let mut docs = vec![];
    let mut omissions = std::collections::BTreeMap::<String, usize>::new();
    let mut bytes = 0;
    let mut add = |path: &Path, kind: &str, n: u64| {
        let mut omit = |why: &str| *omissions.entry(why.to_owned()).or_default() += 1;
        if matches!(
            kind,
            "excluded"
                | "inaccessible"
                | "metadata_error"
                | "entry_error"
                | "traversal_limit"
                | "root_unavailable_or_blocked"
        ) {
            if kind == "excluded"
                && path.file_name().is_some_and(|n| {
                    [
                        ".claude",
                        ".mcp.json",
                        ".claude.json",
                        "settings.json",
                        "settings.local.json",
                        "hooks",
                    ]
                    .iter()
                    .any(|key| n.eq_ignore_ascii_case(key))
                })
            {
                omit("unavailable");
            } else {
                omit(kind);
            }
            return;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            omit("unavailable");
            return;
        };
        if meta.is_dir() {
            return;
        }
        let rel = path.strip_prefix(&project).unwrap_or(path);
        let Some(name) = rel.to_str() else {
            omit("path_encoding");
            return;
        };
        let path_key = name.replace('\\', "/");
        let key = path_key.to_ascii_lowercase();
        if isolated && matches!(kind, "settings" | "mcp" | "hooks" | "configuration") {
            assessment.inspect(path, &path_key, kind, n, s.include_mcp);
            omit(kind);
            return;
        }
        let category = if key == "claude.md" || (isolated && key.ends_with("/claude.md")) {
            "instructions"
        } else if key.starts_with(".claude/skills/") && key.ends_with("/skill.md") {
            "skill_description"
        } else if key.starts_with(".claude/rules/") && key.ends_with(".md") {
            "rule_description"
        } else {
            omit(kind);
            return;
        };
        if docs.len() >= 128 || n > 65536 || bytes + n > 1024 * 1024 {
            omit("over_budget");
            return;
        }
        let Ok(data) = snapshot(path, "md") else {
            omit("unavailable");
            return;
        };
        if data.len() as u64 != n {
            omit("unstable");
            return;
        }
        let Ok(text) = std::str::from_utf8(&data) else {
            omit("encoding");
            return;
        };
        if sensitive(text) || path_key.split('/').any(sensitive) || text.contains('\0') {
            omit("withheld");
            return;
        }
        bytes += n;
        docs.push(json!({"relative":path_key,"kind":category,"status":"review_only","sha256":digest(&data),"body":text}));
    };
    let counts = uapl_discovery::discover(&project, false, &mut add);
    docs.sort_by(|a, b| a["relative"].as_str().cmp(&b["relative"].as_str()));
    let mut mapped = vec![];
    if isolated {
        for doc in &mut docs {
            if let Some(rel) = crate::codex::mapping(doc) {
                doc["target"] = json!(rel);
                doc["status"] = json!("isolated_copy");
                mapped.push(json!({"target":rel,"sha256":doc["sha256"],"bytes":doc["body"].as_str().unwrap().len()}));
            } else {
                *omissions.entry("review_only".to_owned()).or_default() += 1;
            }
        }
    }
    let lock = if s.target == "antigravity" {
        crate::codex::antigravity_probe()
    } else if s.target == "codex" {
        crate::codex::probe()
    } else {
        json!({"target":s.target,"native_version":null,"native_verified":false,"schema":1,"mode":"portable_review","reference":"https://github.com/microsoft/FreeHand"})
    };
    let config = assessment.inventory.config();
    if let Some(text) = &config {
        mapped.push(json!({"target":".codex/config.toml","sha256":digest(text.as_bytes()),"bytes":text.len(),"status":"disabled"}));
    }
    if s.include_handoff {
        let text = crate::codex::handoff(&context)?;
        mapped.push(json!({"target":"UAPL_CONTEXT.json","sha256":digest(text.as_bytes()),"bytes":text.len(),"status":"untrusted_history"}));
    }
    let assessment = assessment.report(&mapped, &omissions, counts.errors);
    let report = json!({"include_mcp":s.include_mcp,"include_handoff":s.include_handoff,"selected_tip":context["tip"],"earlier_messages":context["earlier_indexed_messages"],"omitted_ancestors":context["omitted_ancestors"],"parser_omissions":context["parser_omissions"],"selection_counts":context["selection_counts"],"destination_digest":binding,"compatibility":assessment,"mapped":mapped,"documents":docs.len(),"omitted":omissions,"enumeration_errors":counts.errors,"native_activation":false,"excerpts":context["messages"].as_array().map(Vec::len)});
    let package = json!({"format":"uapl-review-v1","disabled_mcp_config":config,"adapter_lock":lock,"trust":"untrusted historical data","context":context,"documents":docs,"coverage":report,
 "unsupported":["native session resume","permission enforcement","hooks","MCP activation","plugin execution","skill dependencies"]});
    Ok((serde_json::to_vec_pretty(&package)?, report))
}

const FILE: &str = "review.json";
fn check_id(id: &str) -> Result<()> {
    ensure!(
        id.len() == 64
            && id
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "invalid plan ID"
    );
    Ok(())
}
fn folder(vault: &Path, name: &str) -> Result<PathBuf> {
    let p = vault.join(name);
    if !p.try_exists()? {
        fs::create_dir(&p)?;
    }
    checked_root(&p)?;
    Ok(p)
}
fn persist(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut f = NamedTempFile::new_in(dir)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    f.persist_noclobber(dir.join(name))?;
    Ok(())
}
fn verify(dir: &Path, id: &str) -> Result<()> {
    checked_root(dir)?;

    let path = dir.join(FILE);
    if !path.try_exists()? || fs::symlink_metadata(&path)?.len() > 10 * 1024 * 1024 {
        return Err(Conflict.into());
    }
    let bytes = snapshot(&path, "json")?;
    if digest(&bytes) != id {
        return Err(Conflict.into());
    }
    let v: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        v["format"] == "uapl-review-v1"
            && matches!(
                v["adapter_lock"]["mode"].as_str(),
                Some("portable_review" | "isolated_project")
            )
            && v["adapter_lock"]["native_verified"] == false,
        "invalid package"
    );
    crate::codex::validate(dir, &v).map_err(|_| Conflict)?;
    Ok(())
}
fn state(vault: &Path, id: &str) -> Result<Option<(&'static str, PathBuf)>> {
    let mut current = None;
    for name in ["staging", "exports", "backups"] {
        let dir = vault.join(name);
        if !dir.try_exists()? {
            continue;
        }
        checked_root(&dir)?;
        let path = dir.join(id);
        if path.try_exists()? {
            if current.is_some() {
                return Err(Conflict.into());
            }
            verify(&path, id)?;
            current = Some((name, path));
        }
    }
    Ok(current)
}
fn journal(vault: &Path, id: &str, step: &str) -> Result<()> {
    let dir = folder(vault, "journal")?;
    let name = format!("{id}.{step}");
    if !dir.join(&name).try_exists()? {
        persist(&dir, &name, step.as_bytes())?
    }
    Ok(())
}
pub fn run(action: Action) -> Result<(Value, bool)> {
    match action {
        Action::CheckInstall {
            ticket,
            destination,
        } => deploy::inspect(ticket, destination),
        Action::Install {
            ticket,
            destination,
            ..
        } => deploy::run(ticket, destination, false),
        Action::Uninstall {
            ticket,
            destination,
            ..
        } => deploy::run(ticket, destination, true),
        Action::Plan { input, .. } => {
            let (data, coverage) = build(&input)?;
            Ok((
                json!({"phase":"plan","target":input.target,"plan":digest(&data),"mode":if crate::codex::project_target(&input.target){"isolated_project"}else{"portable_review"},"coverage":coverage,"bytes":data.len(),"live_writes":false}),
                true,
            ))
        }
        Action::Stage { input, plan, .. } => {
            check_id(&plan)?;
            let (data, _) = build(&input)?;
            if digest(&data) != plan {
                return Err(Blocked("selection changed, generate a new plan".into()).into());
            }
            let vault = std::path::absolute(input.vault)?;
            if let Some((where_, _)) = state(&vault, &plan)? {
                ensure!(where_ == "staging", "plan already exported or rolled back");
            } else {
                let staging = folder(&vault, "staging")?;
                journal(&vault, &plan, "stage-intent")?;
                let tmp = tempfile::tempdir_in(&staging)?;
                persist(tmp.path(), FILE, &data)?;
                crate::codex::materialize(tmp.path(), &serde_json::from_slice(&data)?)?;
                verify(tmp.path(), &plan)?;
                fs::rename(tmp.path(), staging.join(&plan))?;
            }
            verify(&vault.join("staging").join(&plan), &plan)?;
            journal(&vault, &plan, "staged")?;
            Ok((
                json!({"phase":"stage","plan":plan,"file":format!("staging/{plan}/{FILE}")}),
                false,
            ))
        }
        other => {
            let (ticket, action, dest) = match other {
                Action::Validate(t) => (t, "validate", None),
                Action::Export { ticket, .. } => (ticket, "export", Some("exports")),
                Action::Rollback(t) => (t, "rollback", Some("backups")),
                _ => unreachable!(),
            };
            let id = ticket.plan;
            check_id(&id)?;
            let vault = std::path::absolute(ticket.vault)?;
            open_vault(vault.clone())?;
            let (from, path) = state(&vault, &id)?.context("plan not staged")?;
            let to = dest.unwrap_or(from);
            if from != to {
                ensure!(from != "backups", "rolled back package cannot be activated");
                let target = folder(&vault, to)?.join(&id);
                journal(&vault, &id, &format!("{action}-intent"))?;
                verify(&path, &id)?;
                ensure!(!target.try_exists()?, "destination exists");
                // Windows does not replace an existing directory on rename.
                fs::rename(&path, &target)?;
                verify(&target, &id)?;
            }
            journal(&vault, &id, &format!("{action}-verified"))?;
            Ok((
                json!({"phase":action,"plan":id,"file":format!("{to}/{id}/{FILE}"),"native_activation":false}),
                false,
            ))
        }
    }
}
