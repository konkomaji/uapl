#![forbid(unsafe_code)]
mod codex;
mod migration;
use anyhow::Result;
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf, process::ExitCode};
use uapl_storage::Vault;

#[derive(Parser)]
#[command(name = "uapl", version, about = "UAPL Windows recovery preview")]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Print a compact JSON report
    #[arg(long, global = true)]
    json: bool,
}
#[derive(Subcommand)]
enum Command {
    /// Describe target support without launching an installed harness
    Probe {
        #[arg(long,value_parser=["codex","freehand","antigravity"])]
        target: String,
    },
    /// Prepare and verify a portable review package
    Migrate {
        #[command(subcommand)]
        action: migration::Action,
    },
    /// List conversation endpoints without displaying message text
    Branches {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        source_id: i64,
        #[arg(long, default_value_t = 0)]
        entry: usize,
        #[arg(long, default_value_t = 0)]
        conversation: usize,
        /// Number of endpoints to skip, using next_offset from the previous page
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Report raw and derived coverage for one alias
    Audit {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
    },
    /// Build a filtered local text index from one verified capture
    Index {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        source_id: i64,
    },
    /// Find an exact phrase in indexed messages for one account
    Search {
        query: String,
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(long)]
        show_text: bool,
    },
    /// Compare indexed identities without merging historical records
    Reconcile {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
    },
    /// Validate a ZIP in memory without creating a vault
    CheckZip {
        #[arg(long)]
        file: PathBuf,
    },
    /// Preserve an entire ZIP or JSONL including potentially sensitive text
    Import {
        #[arg(long,value_parser=["anthropic-export","claude-code"])]
        source: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        vault: PathBuf,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        allow_raw: bool,
    },
    /// List captures for a local account alias
    Captures {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
    },
    /// Restore one original source to a new private file
    Restore {
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        source_id: i64,
        #[arg(long)]
        output: PathBuf,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        allow_plaintext: bool,
    },
    /// Create a new vault bound to the current Windows user
    Init {
        #[arg(long)]
        vault: PathBuf,
    },
    /// Authenticate all registered objects
    Verify {
        #[arg(long)]
        vault: PathBuf,
    },
    /// List interrupted inventory runs
    Pending {
        #[arg(long)]
        vault: PathBuf,
    },
    /// Check JSONL structure without printing transcript text
    CheckJsonl {
        #[arg(long)]
        file: PathBuf,
    },
    /// Check export ZIP names locally without downloading or extracting
    CheckExport {
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Save a metadata inventory. No source content is copied.
    Scan {
        #[arg(long)]
        root: PathBuf,
        #[arg(long)]
        vault: PathBuf,
        #[arg(long)]
        config_root: bool,
        #[arg(long)]
        resume: Option<String>,
        /// Pause after N new or changed findings
        #[arg(long)]
        limit: Option<std::num::NonZeroU64>,
    },
    /// List drive letters and check fixed drive metadata
    Volumes,
    /// Inspect names and file sizes only
    Discover {
        #[arg(long)]
        root: PathBuf,
        /// Treat this root as a Claude configuration directory
        #[arg(long)]
        config_root: bool,
        #[arg(long,required=true,action=clap::ArgAction::SetTrue)]
        dry_run: bool,
        /// Show relative paths in the first 500 findings
        #[arg(long)]
        show_paths: bool,
    },
    /// Exercise the encrypted vault with temporary synthetic data
    SelfTest,
}
#[derive(Debug)]
struct Blocked(String);
impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Blocked {}
fn validate_zip(bytes: &[u8]) -> Result<serde_json::Value> {
    Ok(uapl_import::zip::inspect(bytes).map_err(|e| Blocked(e.to_string()))?)
}
fn separate(vault: &std::path::Path, path: &std::path::Path) -> Result<()> {
    uapl_discovery::checked_root(vault)?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing parent"))?;
    uapl_discovery::checked_root(parent)?;
    let real = |p: &std::path::Path| -> Result<PathBuf> {
        Ok(PathBuf::from(
            p.canonicalize()?.to_string_lossy().to_lowercase(),
        ))
    };
    if real(parent)?.starts_with(real(vault)?) {
        return Err(Blocked("use a path outside the vault".into()).into());
    }
    Ok(())
}
fn open_vault(path: PathBuf) -> Result<Vault> {
    let path = std::path::absolute(path)?;
    uapl_discovery::checked_root(&path)?;
    Vault::open_user(&path)
}
fn run(command: Command) -> Result<(serde_json::Value, bool)> {
    match command {
        Command::Probe { target } => Ok((
            if target == "antigravity" {
                codex::antigravity_probe()
            } else if target == "codex" {
                codex::probe()
            } else {
                migration::probe()
            },
            true,
        )),
        Command::Migrate { action } => migration::run(action),
        Command::Branches {
            vault,
            account,
            source_id,
            entry,
            conversation,
            offset,
        } => open_vault(vault)?.with_indexed_capture(&account, source_id, |kind, raw, digest| {
            Ok(
                uapl_import::transcript::History::read(kind, raw, digest, entry, conversation)?
                    .page(offset),
            )
        }),
        Command::Audit { vault, account } => open_vault(vault)?.audit(&account),
        Command::Index {
            vault,
            account,
            source_id,
        } => open_vault(vault)?.index(&account, source_id, uapl_import::transcript::parse),
        Command::Search {
            vault,
            account,
            query,
            limit,
            show_text,
        } => {
            let report = open_vault(vault)?.search(&account, &query, limit, show_text)?;
            let partial = report["partial"] == true;
            Ok((report, partial))
        }
        Command::Reconcile { vault, account } => open_vault(vault)?.reconcile(&account),
        Command::CheckZip { file } => {
            let bytes = uapl_import::snapshot(&std::path::absolute(file)?, "zip")?;
            Ok((
                json!({"phase":"check-zip","structure":validate_zip(&bytes)?}),
                false,
            ))
        }
        Command::Import {
            source,
            file,
            account,
            vault,
            ..
        } => {
            let file = std::path::absolute(file)?;
            let vault = std::path::absolute(vault)?;
            separate(&vault, &file)?;
            let kind = if source == "anthropic-export" {
                "zip"
            } else {
                "jsonl"
            };
            let bytes = uapl_import::snapshot(&file, kind)?;
            let (structure, partial) = if kind == "zip" {
                (validate_zip(&bytes)?, false)
            } else {
                uapl_discovery::jsonl::inspect(bytes.as_slice())?
            };
            let capture = Vault::open_user(&vault)?.capture(&account, kind, &bytes, partial)?;
            Ok((
                json!({"phase":"import","source":source,"capture":capture,"structure":structure}),
                partial,
            ))
        }
        Command::Captures { vault, account } => {
            let vault = std::path::absolute(vault)?;
            uapl_discovery::checked_root(&vault)?;
            Ok((
                json!({"phase":"captures","items":Vault::open_user(&vault)?.inventory(&account)?}),
                false,
            ))
        }
        Command::Restore {
            vault,
            account,
            source_id,
            output,
            ..
        } => {
            let vault = std::path::absolute(vault)?;
            let output = std::path::absolute(output)?;
            separate(&vault, &output)?;
            Vault::open_user(&vault)?.restore(&account, source_id, &output)?;
            Ok((json!({"phase":"restore","source_id":source_id}), false))
        }
        Command::Init { vault } => {
            let path = std::path::absolute(vault)?;
            uapl_discovery::checked_root(
                path.parent()
                    .ok_or_else(|| anyhow::anyhow!("missing vault parent"))?,
            )?;
            Vault::init_user(&path)?;
            Ok((json!({"phase":"init","key":"windows-current-user"}), false))
        }
        Command::Verify { vault } => {
            let path = std::path::absolute(vault)?;
            uapl_discovery::checked_root(&path)?;
            Ok((
                json!({"phase":"verify","verified_objects":Vault::open_user(&path)?.verify()?}),
                false,
            ))
        }
        Command::Pending { vault } => {
            let path = std::path::absolute(vault)?;
            uapl_discovery::checked_root(&path)?;
            Ok((
                json!({"phase":"pending","scan_ids":Vault::open_user(&path)?.pending()?}),
                false,
            ))
        }
        Command::CheckExport { manifest } => Ok(uapl_discovery::manifest::inspect(
            &std::path::absolute(manifest)?,
        )?),
        Command::Scan {
            vault,
            root,
            config_root,
            resume,
            limit,
        } => {
            let root = std::path::absolute(root)?;
            let vault = std::path::absolute(vault)?;
            uapl_discovery::checked_root(&root)?;
            uapl_discovery::checked_root(&vault)?;
            let canonical = |p: &PathBuf| -> Result<PathBuf> {
                Ok(PathBuf::from(
                    p.canonicalize()?.to_string_lossy().to_lowercase(),
                ))
            };
            let a = canonical(&root)?;
            let b = canonical(&vault)?;
            anyhow::ensure!(
                !a.starts_with(&b) && !b.starts_with(&a),
                "vault and source must be separate"
            );
            let mut db = Vault::open_user(&vault)?;
            let mut scan = db.start(&a, config_root, resume)?;
            let mut error = None;
            let (counts, paused) = uapl_discovery::walk(&root, config_root, |p, k, n| {
                if let Err(e) = scan.record(p.strip_prefix(&root).unwrap_or(p), k, n) {
                    error = Some(e);
                    return false;
                }
                limit.is_none_or(|l| scan.saved < l.get())
            });
            if let Some(e) = error {
                return Err(e);
            }
            let partial = paused || counts.errors > 0 || counts.excluded > 0;
            let unseen = if paused {
                None
            } else {
                Some(scan.finish(partial)?)
            };
            Ok((
                json!({"phase":"scan","metadata_only":true,"scan_id":scan.id,"paused":paused,"saved":scan.saved,"reused":scan.reused,"not_seen":unseen,"counts":if paused{None}else{Some(counts)}}),
                partial,
            ))
        }
        Command::CheckJsonl { file } => {
            Ok(uapl_discovery::jsonl::check(&std::path::absolute(file)?)?)
        }
        Command::Volumes => {
            let rows = uapl_discovery::volumes()?;
            let partial = rows.iter().any(|row| row["status"] == "incomplete");
            Ok((json!({"phase":"volumes","drives":rows}), partial))
        }
        Command::Discover {
            root,
            config_root,
            show_paths,
            ..
        } => {
            let root = std::path::absolute(root)?;
            let mut items = Vec::new();
            let mut kinds = BTreeMap::<String, u64>::new();
            let counts = uapl_discovery::discover(&root, config_root, |path, kind, size| {
                *kinds.entry(kind.to_owned()).or_default() += 1;
                if show_paths && items.len() < 500 {
                    let rel = path.strip_prefix(&root).unwrap_or(path);
                    items.push(json!({"path":rel.to_string_lossy(),"kind":kind,"bytes":size}));
                }
            });
            let partial = counts.errors > 0 || counts.excluded > 0;
            Ok((
                json!({"phase":"discover","dry_run":true,"counts":counts,"findings_by_kind":kinds,
 "paths_truncated":show_paths&&kinds.values().sum::<u64>()>500,"sample":items,
 "next_action":if partial{"review exclusions and errors with --show-paths"}else{"review candidate counts"}}),
                partial,
            ))
        }
        Command::SelfTest => {
            let temp = tempfile::tempdir()?;
            let root = temp.path().join("vault");
            let key = rand::random::<[u8; 32]>();
            let mut vault = Vault::create(&root, &key)?;
            for label in ["synthetic-a", "synthetic-b"] {
                vault.put(label, "fixture", "same-id", b"shared fixture")?;
                vault.put(label, "fixture", "unique", label.as_bytes())?;
            }
            drop(vault);
            let verified = Vault::open(&root, &key)?.verify()?;
            anyhow::ensure!(verified == 3);
            temp.close()?;
            Ok((
                json!({"phase":"self-test","synthetic_accounts":2,"verified_objects":verified}),
                false,
            ))
        }
    }
}
fn main() -> ExitCode {
    let args = Cli::parse();
    let (mut report, status, code) = match run(args.command) {
        Ok((report, true)) => (report, "partial", 3),
        Ok((report, false)) => (report, "finished", 0),
        Err(e) if e.is::<migration::Conflict>() => {
            (json!({"error":e.to_string()}), "manual_reconciliation", 6)
        }
        Err(e) if e.is::<Blocked>() => (json!({"error":e.to_string()}), "blocked", 4),
        Err(e) => (json!({"error":e.to_string()}), "failed", 5),
    };
    report["run_id"] = json!(format!("{:032x}", rand::random::<u128>()));
    report["status"] = json!(status);
    if args.json {
        println!("{report}")
    } else {
        println!("{report:#}")
    }
    ExitCode::from(code)
}
