//! Only create a new Codex project. Never merge into an existing tree.
use super::*;
use crate::codex;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Assessment {
    pub(super) inventory: integrations::Inventory,
    hooks: usize,
    policies: usize,
    unreadable: usize,
    servers: usize,
    configurations: usize,
}
impl Assessment {
    pub(super) fn inspect(
        &mut self,
        path: &Path,
        relative: &str,
        kind: &str,
        size: u64,
        include: bool,
    ) {
        if kind == "hooks" {
            self.hooks += 1;
            return;
        }
        self.configurations += 1;
        if !self.inventory.capacity() || size > 1024 * 1024 {
            self.unreadable += 1;
            return;
        }
        let Ok(data) = snapshot(path, "json") else {
            self.unreadable += 1;
            return;
        };
        let Ok(Value::Object(v)) = serde_json::from_slice::<Value>(&data) else {
            self.unreadable += 1;
            return;
        };
        self.inventory.inspect(relative, &data, &v, include);
        if v.contains_key("hooks") {
            self.hooks += 1
        }
        if [
            "permissions",
            "sandbox",
            "disableBypassPermissionsMode",
            "allowManagedPermissionRulesOnly",
        ]
        .iter()
        .any(|k| v.contains_key(*k))
        {
            self.policies += 1
        }
        match v.get("mcpServers") {
            Some(Value::Object(servers)) => self.servers += servers.len(),
            Some(_) => self.unreadable += 1,
            None if kind == "mcp" => self.unreadable += 1,
            _ => {}
        }
    }
    pub(super) fn report(
        &mut self,
        mapped: &[Value],
        omissions: &BTreeMap<String, usize>,
        errors: u64,
    ) -> Value {
        let integrations = self.inventory.report();
        let mut blockers = vec![];
        if integrations["truncated"] == true {
            blockers.push("integration_budget_exceeded")
        }
        if mapped.is_empty() {
            blockers.push("no_mapped_documents")
        }
        if self.policies > 0 {
            blockers.push("unmapped_permissions")
        }
        if self.hooks > 0 {
            blockers.push("unmapped_hooks")
        }
        if self.unreadable > 0 {
            blockers.push("unreadable_configuration")
        }
        if errors > 0
            || [
                "review_only",
                "over_budget",
                "unstable",
                "unavailable",
                "encoding",
                "path_encoding",
                "withheld",
            ]
            .iter()
            .any(|k| omissions.contains_key(*k))
        {
            blockers.push("incomplete_documents")
        }
        let mut lengths = BTreeMap::new();
        for item in mapped {
            if let Some(path) = item["target"].as_str().filter(|p| p.ends_with("AGENTS.md")) {
                lengths.insert(path, item["bytes"].as_u64().unwrap_or(0));
            }
        }
        for path in lengths.keys() {
            let total: u64 = Path::new(path)
                .ancestors()
                .skip(1)
                .map(|dir| dir.join("AGENTS.md").to_string_lossy().replace('\\', "/"))
                .filter_map(|name| lengths.get(name.as_str()))
                .sum();
            if total > 32768 {
                blockers.push("instruction_chain_over_budget");
                break;
            }
        }
        let generated = if integrations["truncated"] == true {
            0
        } else {
            integrations["mcp"]["disabled_template"]
                .as_u64()
                .unwrap_or(0) as usize
        };
        json!({"integrations":integrations,"install_blockers":blockers,"configurations":self.configurations,"hook_sources":self.hooks,
            "permission_sources":self.policies,"unreadable":self.unreadable,"mcp_servers_omitted":self.servers.saturating_sub(generated),"mcp_disabled":generated,
            "mcp_activated":0,"hooks_activated":0})
    }
}

pub(super) fn present(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
pub(super) fn destination(vault: &Path, p: &Path) -> Result<(PathBuf, String)> {
    let p = std::path::absolute(p)?;
    let parent = p.parent().context("missing parent")?;
    checked_root(parent)?;
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .context("invalid directory")?;
    ensure!(codex::safe_component(name), "invalid project folder name");
    let normalize = |p: &Path| -> Result<PathBuf> {
        Ok(PathBuf::from(
            p.canonicalize()?
                .to_str()
                .context("unsupported path")?
                .to_lowercase(),
        ))
    };
    let base = normalize(parent)?;
    let store = normalize(vault)?;
    if base.starts_with(&store) || base.components().next() != store.components().next() {
        return Err(
            Blocked("choose a private folder outside the vault on the same volume".into()).into(),
        );
    }
    let key = digest(base.join(name).to_str().unwrap().as_bytes());
    Ok((p, key))
}
const RECEIPT: &str = ".uapl-receipt";
fn verify_installed(root: &Path, v: &Value, receipt: &[u8]) -> Result<()> {
    checked_root(root)?;
    let path = root.join(RECEIPT);
    let m = fs::symlink_metadata(&path)?;
    ensure!(
        m.is_file()
            && !blocked(&m)
            && m.len() == receipt.len() as u64
            && fs::read(&path)? == receipt,
        "receipt mismatch"
    );
    codex::validate_tree(root, v, false)
}
pub(super) fn run(ticket: Ticket, dest: PathBuf, undo: bool) -> Result<(Value, bool)> {
    let id = ticket.plan;
    check_id(&id)?;
    let vault = std::path::absolute(ticket.vault)?;
    open_vault(vault.clone())?;
    let (dest, binding) = destination(&vault, &dest)?;
    let (location, package) = state(&vault, &id)?.context("missing reviewed export")?;
    let data = snapshot(&package.join(FILE), "json")?;
    ensure!(digest(&data) == id, "changed export");
    let v: Value = serde_json::from_slice(&data)?;
    if v["adapter_lock"]["target"] != "codex"
        || v["coverage"]["destination_digest"] != binding
        || v["coverage"]["compatibility"]["install_blockers"] != json!([])
    {
        return Err(
            Blocked("destination mismatch or unresolved compatibility blockers".into()).into(),
        );
    }
    ensure!(
        location == "exports" || (undo && location == "backups"),
        "export the reviewed package first"
    );
    let receipt_name = format!("{id}.install-intent");
    let log = folder(&vault, "journal")?;
    let intent = log.join(&receipt_name);
    let retained = folder(&vault, "backups")?.join(format!("project-{id}"));
    if !present(&intent)? {
        if undo || present(&dest)? || present(&retained)? {
            return Err(Conflict.into());
        }
        persist(
            &log,
            &receipt_name,
            format!("{id}-{:032x}", rand::random::<u128>()).as_bytes(),
        )?;
    }
    let meta = fs::symlink_metadata(&intent)?;
    ensure!(
        meta.is_file() && !blocked(&meta) && meta.len() == 97,
        "invalid journal"
    );
    let receipt = fs::read(intent)?;
    let check = |p: &Path| verify_installed(p, &v, &receipt).map_err(|_| Conflict);
    if undo {
        if present(&retained)? {
            if present(&dest)? {
                return Err(Conflict.into());
            }
        } else {
            check(&dest)?;
            journal(&vault, &id, "uninstall-intent")?;
            check(&dest)?;
            fs::rename(&dest, &retained)?;
        }
        check(&retained)?;
        journal(&vault, &id, "uninstalled")?;
    } else {
        if present(&retained)? || present(&log.join(format!("{id}.uninstall-intent")))? {
            return Err(Conflict.into());
        }
        if !present(&dest)? {
            if present(&log.join(format!("{id}.installed")))? {
                return Err(Conflict.into());
            }
            let tmp = tempfile::tempdir_in(folder(&vault, "staging")?)?;
            persist(tmp.path(), RECEIPT, &receipt)?;
            codex::materialize(tmp.path(), &v)?;
            check(tmp.path())?;
            ensure!(!present(&dest)?, "destination appeared");
            fs::rename(tmp.path(), &dest)?;
        }
        check(&dest)?;
        journal(&vault, &id, "installed")?;
    }
    Ok((
        json!({"phase":if undo{"uninstall"}else{"install"},"plan":id,"target":"codex","documents":codex::files(&v)?.len(),"executed":false,"transcript_copied":!undo && v["coverage"]["include_handoff"]==true}),
        false,
    ))
}
