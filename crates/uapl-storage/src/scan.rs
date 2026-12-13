use super::*;
use std::os::windows::ffi::OsStrExt;

pub struct Scan<'a> {
    vault: &'a Vault,
    pub id: String,
    pass: i64,
    pub saved: u64,
    pub reused: u64,
}
impl Vault {
    fn locator(&self, path: &Path) -> String {
        let mut h = blake3::Hasher::new_keyed(&self.index_key);
        for word in path.as_os_str().encode_wide() {
            h.update(&word.to_le_bytes());
        }
        h.finalize().to_hex().to_string()
    }
    pub fn start(&mut self, root: &Path, config: bool, resume: Option<String>) -> Result<Scan<'_>> {
        let origin = format!("metadata-v1-{}-{}", config, self.locator(root));
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO source_instances(account,origin) VALUES('local',?1) ON CONFLICT DO NOTHING",[&origin])?;
        let source: i64 = tx.query_row(
            "SELECT id FROM source_instances WHERE account='local' AND origin=?1",
            [origin],
            |r| r.get(0),
        )?;
        let id = match resume {
            Some(id) => id,
            None => {
                let id = format!("{:032x}", rand::random::<u128>());
                tx.execute(
                    "INSERT INTO scan_runs(id,source,status) VALUES(?1,?2,'running')",
                    params![id, source],
                )?;
                id
            }
        };
        let pass=tx.query_row("UPDATE scan_runs SET pass=pass+1,status='running' WHERE id=?1 AND source=?2 AND status='running' RETURNING pass",params![id,source],|r|r.get(0)).map_err(|_|anyhow!("no pending scan for this root and mode"))?;
        tx.commit()?;
        Ok(Scan {
            vault: self,
            id,
            pass,
            saved: 0,
            reused: 0,
        })
    }
    pub fn pending(&self) -> Result<Vec<String>> {
        let mut q = self.db.prepare(
            "SELECT id FROM scan_runs WHERE status='running' ORDER BY rowid DESC LIMIT 100",
        )?;
        Ok(q.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}
impl Scan<'_> {
    pub fn record(&mut self, path: &Path, kind: &str, size: u64) -> Result<()> {
        let hash = self.vault.locator(path);
        let tx = self.vault.db.unchecked_transaction()?;
        let active: bool = tx.query_row(
            "SELECT pass=?2 AND status='running' FROM scan_runs WHERE id=?1",
            params![self.id, self.pass],
            |r| r.get(0),
        )?;
        ensure!(active, "scan superseded");
        let changed = tx.execute(
            "INSERT INTO scan_items(run,locator,disposition,attempts,kind,bytes,seen)
 VALUES(?1,?2,'inventory',1,?3,?4,?5) ON CONFLICT(run,locator) DO UPDATE SET
 attempts=attempts+1,kind=excluded.kind,bytes=excluded.bytes,seen=excluded.seen
 WHERE kind<>excluded.kind OR bytes<>excluded.bytes",
            params![self.id, hash, kind, size, self.pass],
        )?;
        if changed == 0 {
            tx.execute(
                "UPDATE scan_items SET seen=?3 WHERE run=?1 AND locator=?2",
                params![self.id, hash, self.pass],
            )?;
            self.reused += 1;
        } else {
            self.saved += 1;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn finish(&self, partial: bool) -> Result<usize> {
        let tx = self.vault.db.unchecked_transaction()?;
        let state = if partial { "partial" } else { "finished" };
        let changed = tx.execute(
            "UPDATE scan_runs SET status=?3 WHERE id=?1 AND pass=?2 AND status='running'",
            params![self.id, self.pass, state],
        )?;
        ensure!(changed == 1, "scan superseded");
        let unseen = tx.execute(
            "UPDATE scan_items SET disposition='not_seen' WHERE run=?1 AND seen<>?2",
            params![self.id, self.pass],
        )?;
        tx.commit()?;
        Ok(unseen)
    }
}
