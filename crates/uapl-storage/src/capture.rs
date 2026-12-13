use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

impl Vault {
    /// Publish authenticated ciphertext first. Commit all references together.
    pub fn capture(
        &mut self,
        account: &str,
        kind: &str,
        raw: &[u8],
        partial: bool,
    ) -> Result<Value> {
        ensure!(
            matches!(kind, "zip" | "jsonl") && (1..=8 * LIMIT).contains(&raw.len()),
            "invalid capture"
        );
        ensure!(
            (1..=64).contains(&account.len())
                && account
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
            "use a short local account alias"
        );
        let digest = format!("{:x}", Sha256::digest(raw));
        let origin = format!("capture-v1/{kind}/{digest}");
        let mut chunks = vec![];
        for part in raw.chunks(LIMIT) {
            chunks.push((self.publish(part)?, part.len()));
        }
        let tx = self.db.transaction()?;
        let new = tx.execute(
            "INSERT INTO source_instances(account,origin) VALUES(?1,?2) ON CONFLICT DO NOTHING",
            [account, &origin],
        )?;
        let source: i64 = tx.query_row(
            "SELECT id FROM source_instances WHERE account=?1 AND origin=?2",
            [account, &origin],
            |r| r.get(0),
        )?;
        if new == 1 {
            for (i, (id, n)) in chunks.iter().enumerate() {
                tx.execute(
                    "INSERT INTO objects VALUES(?1,?2) ON CONFLICT DO NOTHING",
                    params![id, n],
                )?;
                tx.execute(
                    "INSERT INTO source_refs VALUES(?1,?2,?3)",
                    params![source, i.to_string(), id],
                )?;
            }
            tx.execute(
                "INSERT INTO captures VALUES(?1,?2,?3,?4,?5,?6)",
                params![source, kind, digest, raw.len(), chunks.len(), partial],
            )?;
        }
        tx.commit()?;
        self.replay(source, &mut std::io::sink())?;
        Ok(
            json!({"source_id":source,"sha256":digest,"bytes":raw.len(),"chunks":chunks.len(),"duplicate":new==0}),
        )
    }
    pub(super) fn replay(&self, source: i64, writer: &mut impl Write) -> Result<()> {
        let (digest, bytes, chunks): (String, usize, usize) = self.db.query_row(
            "SELECT digest,bytes,chunks FROM captures WHERE source=?1",
            [source],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut hash = Sha256::new();
        let mut q=self.db.prepare("SELECT native_id,object,size FROM source_refs JOIN objects ON object=objects.id WHERE source=?1 ORDER BY native_id")?;
        let mut rows = q.query([source])?;
        let mut total = 0;
        for i in 0..chunks {
            let row = rows.next()?.ok_or_else(|| anyhow!("missing chunk"))?;
            ensure!(
                row.get::<_, String>(0)? == i.to_string(),
                "chunk order mismatch"
            );
            let id: String = row.get(1)?;
            let raw = self.validate(&self.path(&id)?, &id, row.get(2)?)?;
            total += raw.len();
            hash.update(&raw);
            writer.write_all(&raw)?;
        }
        ensure!(
            rows.next()?.is_none() && total == bytes && format!("{:x}", hash.finalize()) == digest,
            "capture integrity failure"
        );
        Ok(())
    }
    pub(super) fn verify_captures(&self) -> Result<()> {
        let mut q = self.db.prepare("SELECT source FROM captures")?;
        for id in q.query_map([], |r| r.get(0))? {
            self.replay(id?, &mut std::io::sink())?;
        }
        Ok(())
    }
    pub fn restore(&self, account: &str, source: i64, path: &Path) -> Result<()> {
        let kind:String=self.db.query_row("SELECT kind FROM captures JOIN source_instances ON id=source WHERE source=?1 AND account=?2",params![source,account],|r|r.get(0))?;
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(&kind))
                && !path.try_exists()?,
            "use a new file with the original extension"
        );
        let mut tmp = NamedTempFile::new_in(
            path.parent()
                .ok_or_else(|| anyhow!("missing output directory"))?,
        )?;
        self.replay(source, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
        Ok(())
    }
    pub fn inventory(&self, account: &str) -> Result<Vec<Value>> {
        let mut q=self.db.prepare("SELECT source,kind,digest,bytes,chunks,partial FROM captures JOIN source_instances ON id=source WHERE account=?1 ORDER BY source")?;
        let rows=q.query_map([account],|r|Ok(json!({"source_id":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"sha256":r.get::<_,String>(2)?,"bytes":r.get::<_,usize>(3)?,"chunks":r.get::<_,usize>(4)?,"partial":r.get::<_,bool>(5)?})))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
#[test]
fn two_chunks_and_missing_reference() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut vault = Vault::create(&tmp.path().join("v"), &[12; 32])?;
    let mut raw = vec![b'x'; LIMIT];
    raw.extend_from_slice(b"tail");
    let result = vault.capture("demo", "jsonl", &raw, true)?;
    assert_eq!(result["chunks"], 2);
    let source = result["source_id"].as_i64().unwrap();
    let out = tmp.path().join("restored.jsonl");
    vault.restore("demo", source, &out)?;
    assert_eq!(fs::read(&out)?, raw);
    vault.db.execute(
        "DELETE FROM source_refs WHERE source=?1 AND native_id='0'",
        [source],
    )?;
    assert!(vault.verify_captures().is_err());
    let bad = tmp.path().join("damaged.jsonl");
    assert!(vault.restore("demo", source, &bad).is_err());
    assert!(!bad.exists());
    Ok(())
}
