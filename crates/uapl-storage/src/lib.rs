#![deny(unsafe_code)]
mod capture;
#[allow(unsafe_code)]
mod dpapi;
mod index;
mod scan;
use anyhow::{Result, anyhow, ensure};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use rand::{RngCore, rngs::OsRng};
use rusqlite::{Connection, params};
pub use scan::Scan;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

pub const LIMIT: usize = 8 * 1024 * 1024;
pub struct Vault {
    root: PathBuf,
    db: Connection,
    cipher: XChaCha20Poly1305,
    index_key: Zeroizing<[u8; 32]>,
}
fn connect(root: &Path, create: bool) -> Result<Connection> {
    let path = root.join("database/uapl.sqlite3");
    ensure!(create || path.is_file(), "missing database");
    let db = Connection::open(path)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
    if create {
        db.execute_batch(include_str!("v1.sql"))?;
    }
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 1 {
        db.execute_batch(include_str!("v2.sql"))?;
    }
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 2 {
        db.execute_batch(include_str!("v3.sql"))?;
    }
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 3 {
        db.execute_batch(include_str!("v4.sql"))?;
    }
    ensure!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 4,
        "unknown schema"
    );
    Ok(db)
}
impl Vault {
    // Only for a trusted private destination. The caller owns the random key.
    pub fn create(root: &Path, key: &[u8; 32]) -> Result<Self> {
        fs::create_dir(root)?;
        for sub in ["objects", "database", "staging"] {
            fs::create_dir(root.join(sub))?;
        }
        let db = connect(root, true)?;
        let cipher = XChaCha20Poly1305::new(key.into());
        let mut nonce = [0; 24];
        OsRng.try_fill_bytes(&mut nonce)?;
        let check = cipher
            .encrypt((&nonce).into(), b"uapl-v1".as_slice())
            .map_err(|_| anyhow!("key check failed"))?;
        let mut manifest = NamedTempFile::new_in(root)?;
        serde_json::to_writer(
            &mut manifest,
            &serde_json::json!({"version":1,"nonce":nonce,"check":check}),
        )?;
        manifest.as_file().sync_all()?;
        manifest.persist_noclobber(root.join("manifest.json"))?;
        Ok(Self {
            root: root.into(),
            db,
            cipher,
            index_key: Zeroizing::new(blake3::derive_key("UAPL inventory v1", key)),
        })
    }
    pub fn open(root: &Path, key: &[u8; 32]) -> Result<Self> {
        let m: serde_json::Value =
            serde_json::from_reader(fs::File::open(root.join("manifest.json"))?.take(4096))?;
        ensure!(m["version"] == 1, "invalid version");
        let nonce: [u8; 24] = serde_json::from_value(m["nonce"].clone())?;
        let check: Vec<u8> = serde_json::from_value(m["check"].clone())?;
        let cipher = XChaCha20Poly1305::new(key.into());
        ensure!(
            cipher
                .decrypt((&nonce).into(), check.as_slice())
                .is_ok_and(|v| v == b"uapl-v1"),
            "invalid key or manifest"
        );
        Ok(Self {
            root: root.into(),
            db: connect(root, false)?,
            cipher,
            index_key: Zeroizing::new(blake3::derive_key("UAPL inventory v1", key)),
        })
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid object ID"
        );
        Ok(self.root.join("objects").join(&id[..2]).join(id))
    }
    fn validate(&self, path: &Path, id: &str, size: usize) -> Result<Zeroizing<Vec<u8>>> {
        ensure!(size <= LIMIT, "oversize object");
        let mut data = Vec::new();
        fs::File::open(path)?
            .take((LIMIT + 41) as u64)
            .read_to_end(&mut data)?;
        ensure!(data.len() == size + 40, "wrong length");
        let raw = Zeroizing::new(
            self.cipher
                .decrypt(
                    data[..24].into(),
                    Payload {
                        msg: &data[24..],
                        aad: id.as_bytes(),
                    },
                )
                .map_err(|_| anyhow!("authentication failed"))?,
        );
        ensure!(blake3::hash(&raw).to_hex().as_str() == id, "wrong digest");
        Ok(raw)
    }
    pub fn put(&mut self, account: &str, origin: &str, native: &str, raw: &[u8]) -> Result<String> {
        ensure!(raw.len() <= LIMIT, "object exceeds prototype limit");
        ensure!(
            [account, origin, native]
                .iter()
                .all(|s| !s.trim().is_empty()),
            "missing identity"
        );
        let id = self.publish(raw)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO objects VALUES(?1,?2) ON CONFLICT DO NOTHING",
            params![id, raw.len()],
        )?;
        tx.execute(
            "INSERT INTO source_instances(account,origin) VALUES(?1,?2) ON CONFLICT DO NOTHING",
            [account, origin],
        )?;
        tx.execute("INSERT INTO source_refs SELECT id,?3,?4 FROM source_instances WHERE account=?1 AND origin=?2 ON CONFLICT DO NOTHING",[account,origin,native,&id])?;
        tx.commit()?;
        Ok(id)
    }
    fn publish(&self, raw: &[u8]) -> Result<String> {
        ensure!(raw.len() <= LIMIT, "object size limit");
        let id = blake3::hash(raw).to_hex().to_string();
        let path = self.path(&id)?;
        if !path.try_exists()? {
            fs::create_dir_all(path.parent().unwrap())?;
            let mut tmp = NamedTempFile::new_in(self.root.join("staging"))?;
            let mut nonce = [0; 24];
            OsRng.try_fill_bytes(&mut nonce)?;
            let encrypted = self
                .cipher
                .encrypt(
                    (&nonce).into(),
                    Payload {
                        msg: raw,
                        aad: id.as_bytes(),
                    },
                )
                .map_err(|_| anyhow!("encryption failed"))?;
            tmp.write_all(&nonce)?;
            tmp.write_all(&encrypted)?;
            tmp.as_file().sync_all()?;
            self.validate(tmp.path(), &id, raw.len())?;
            tmp.persist_noclobber(&path)?;
        }
        self.validate(&path, &id, raw.len())?;
        Ok(id)
    }
    pub fn verify(&self) -> Result<usize> {
        ensure!(
            self.db
                .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?
                == "ok",
            "database damaged"
        );
        ensure!(
            !self.db.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "broken reference"
        );
        let mut q = self.db.prepare("SELECT id,size FROM objects")?;
        let mut rows = q.query([])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            self.validate(&self.path(&id)?, &id, row.get(1)?)?;
            count += 1;
        }
        self.verify_captures()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("vault");
        let mut v = Vault::create(&root, &[1; 32])?;
        let id = v.put("a", "zip", "1", b"sample")?;
        for label in ["a", "b"] {
            v.put(label, "zip", "1", b"sample")?;
        }
        assert_eq!(
            v.db.query_row("SELECT count(*) FROM source_refs", [], |r| r
                .get::<_, i64>(0))?,
            2
        );
        v.put("a", "zip", "1", b"revision")?;
        fs::write(root.join("staging/interrupted"), b"partial")?;
        drop(v);
        assert!(Vault::open(&root, &[0; 32]).is_err());
        let mut v = Vault::open(&root, &[1; 32])?;
        assert_eq!(v.verify()?, 2);
        let path = v.path(&id)?;
        let mut data = fs::read(&path)?;
        data[25] ^= 1;
        fs::write(&path, data)?;
        assert!(v.verify().is_err());
        assert!(v.put("a", "zip", "1", b"sample").is_err());
        fs::write(path, b"short")?;
        assert!(v.verify().is_err());
        Ok(())
    }
    #[test]
    fn refuse_overwrite_and_invalid_refs() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("vault");
        let mut v = Vault::create(&root, &[0; 32])?;
        assert!(Vault::create(&root, &[0; 32]).is_err());
        assert!(
            v.db.execute("INSERT INTO source_refs VALUES(1,'x','y')", [])
                .is_err()
        );
        assert!(v.put("a", "b", "c", &vec![0; LIMIT + 1]).is_err());
        assert_eq!(v.verify()?, 0);
        Ok(())
    }
}
