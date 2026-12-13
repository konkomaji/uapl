use super::*;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use uapl_ir::{Coverage, Message, Sink, VERSION, words};

fn tag(key: &[u8; 32], domain: &str, s: &str) -> String {
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(domain.as_bytes())
        .update(&[0])
        .update(s.as_bytes());
    h.finalize().to_hex()[..32].to_string()
}
fn account_key(key: &[u8; 32], alias: &str) -> [u8; 32] {
    *blake3::keyed_hash(key, format!("terms-v1/{alias}").as_bytes()).as_bytes()
}
fn tokens(key: &[u8; 32], text: &str) -> String {
    words(text)
        .map(|word| tag(key, "word", &word))
        .collect::<Vec<_>>()
        .join(" ")
}
fn aad(source: i64, entry: usize, conversation: usize, seq: usize) -> String {
    format!("preview-v1/{source}/{entry}/{conversation}/{seq}")
}
impl Vault {
    pub fn index(
        &mut self,
        account: &str,
        source: i64,
        parse: fn(&str, &[u8], &mut Sink<'_>) -> Result<Coverage>,
    ) -> Result<(Value, bool)> {
        let kind:String=self.db.query_row("SELECT kind FROM captures JOIN source_instances ON id=source WHERE source=?1 AND account=?2",params![source,account],|r|r.get(0))?;
        let mut raw = Zeroizing::new(Vec::new());
        self.replay(source, &mut *raw)?;
        let key = account_key(&self.index_key, account);
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM terms WHERE rowid IN (SELECT id FROM messages WHERE source=?1)",
            [source],
        )?;
        tx.execute("DELETE FROM transcript_index WHERE source=?1", [source])?;
        tx.execute(
            "INSERT INTO transcript_index VALUES(?1,?2,'{}')",
            params![source, VERSION],
        )?;
        let mut budget = 2_000_000usize;
        let c = parse(&kind, &raw, &mut |m: Message| {
            let encoded = tokens(&key, m.text);
            budget = budget
                .checked_sub(encoded.len() / 33 + 1)
                .ok_or_else(|| anyhow!("index term budget exceeded"))?;
            let hash_id = |x: &str| tag(&key, "id", x);
            let fingerprint = tag(&key, m.role, m.text);
            let mut nonce = [0; 24];
            OsRng.try_fill_bytes(&mut nonce)?;
            let preview: String = m
                .text
                .chars()
                .take(240)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let mut blob = nonce.to_vec();
            blob.extend(
                self.cipher
                    .encrypt(
                        (&nonce).into(),
                        Payload {
                            msg: preview.as_bytes(),
                            aad: aad(source, m.entry, m.conversation, m.sequence).as_bytes(),
                        },
                    )
                    .map_err(|_| anyhow!("preview encryption failed"))?,
            );
            tx.execute("INSERT INTO messages(source,entry,conversation,seq,role,session,native,parent,fingerprint,preview) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![source,m.entry,m.conversation,m.sequence,m.role,m.session.map(hash_id),m.native.map(hash_id),m.parent.map(hash_id),fingerprint,blob])?;
            tx.execute(
                "INSERT INTO terms(rowid,tokens) VALUES(?1,?2)",
                params![tx.last_insert_rowid(), encoded],
            )?;
            Ok(())
        })?;
        let partial = c.indexed == 0
            || c.invalid + c.deferred + c.unsupported + c.withheld + c.opaque_files > 0;
        let report = json!({"phase":"index","partial":partial,"source_id":source,"version":VERSION,"indexed":c.indexed,"invalid":c.invalid,"deferred":c.deferred,"unsupported":c.unsupported,"withheld":c.withheld,"opaque_files":c.opaque_files});
        tx.execute(
            "UPDATE transcript_index SET report=?2 WHERE source=?1",
            params![source, report.to_string()],
        )?;
        tx.commit()?;
        Ok((report, partial))
    }
    pub fn search(&self, account: &str, query: &str, limit: u32, show: bool) -> Result<Value> {
        ensure!(
            query.len() <= 512 && (1..=100).contains(&limit),
            "invalid search limits"
        );
        let terms = tokens(&account_key(&self.index_key, account), query);
        ensure!(!terms.is_empty(), "enter at least one search word");
        let mut stmt = self.db.prepare(
            "SELECT m.source,m.entry,m.conversation,m.seq,m.role,m.preview
 FROM terms JOIN messages m ON m.id=terms.rowid JOIN source_instances s ON s.id=m.source
 WHERE terms MATCH ?1 AND s.account=?2 ORDER BY m.source,m.entry,m.conversation,m.seq LIMIT ?3",
        )?;
        let mut rows = stmt.query(params![format!("\"{terms}\""), account, limit + 1])?;
        let mut hits = vec![];
        let mut more = false;
        while let Some(row) = rows.next()? {
            if hits.len() == limit as usize {
                more = true;
                break;
            }
            let source: i64 = row.get(0)?;
            let entry: usize = row.get(1)?;
            let conversation: usize = row.get(2)?;
            let seq: usize = row.get(3)?;
            let mut hit = json!({"source_id":source,"entry":entry,"conversation":conversation,"sequence":seq,"role":row.get::<_,String>(4)?});
            if show {
                let b: Vec<u8> = row.get(5)?;
                hit["preview"] = json!(self.preview(&b, source, entry, conversation, seq)?);
            }
            hits.push(hit);
        }
        let (coverage, partial) = self.coverage(account)?;
        Ok(json!({"phase":"search","coverage":coverage,"partial":partial,"hits":hits,"more":more}))
    }
    fn coverage(&self, account: &str) -> Result<(Value, bool)> {
        let (captures,indexed,limited):(usize,usize,usize)=self.db.query_row(
          "SELECT count(*),count(t.source),count(CASE WHEN json_extract(t.report,'$.partial')=1 THEN 1 END)
           FROM captures c JOIN source_instances s ON s.id=c.source
           LEFT JOIN transcript_index t ON t.source=c.source WHERE s.account=?1",
          [account],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        Ok((
            json!({"captures":captures,"indexed_sources":indexed,"partial_sources":limited}),
            captures == 0 || captures != indexed || limited > 0,
        ))
    }
    pub fn reconcile(&self, account: &str) -> Result<(Value, bool)> {
        let mut q=self.db.prepare("SELECT m.session,m.native,count(*),count(DISTINCT fingerprint),count(DISTINCT coalesce(parent,'')),min(m.source),max(m.source)
 FROM messages m JOIN source_instances s ON s.id=m.source
 WHERE s.account=?1 AND m.native IS NOT NULL AND m.session IS NOT NULL
 GROUP BY m.session,m.native HAVING count(*)>1 ORDER BY 1,2")?;
        let mut rows = q.query([account])?;
        let (mut conflicts, mut repeated) = (0, 0);
        let mut sample = Vec::new();
        while let Some(r) = rows.next()? {
            let conflict = r.get::<_, usize>(3)? > 1 || r.get::<_, usize>(4)? > 1;
            if conflict {
                conflicts += 1
            } else {
                repeated += 1
            }
            if sample.len() < 100 {
                sample.push(json!({"session_ref":r.get::<_,String>(0)?,"message_ref":r.get::<_,String>(1)?,"records":r.get::<_,usize>(2)?,"conflict":conflict,"first_source":r.get::<_,i64>(5)?,"last_source":r.get::<_,i64>(6)?}));
            }
        }
        let (coverage, partial) = self.coverage(account)?;
        let missing:usize=self.db.query_row("SELECT count(*) FROM messages m JOIN source_instances s ON m.source=s.id WHERE s.account=?1 AND (m.native IS NULL OR m.session IS NULL)",[account],|r|r.get(0))?;
        Ok((
            json!({"phase":"reconcile","coverage":coverage,"conflict_groups":conflicts,"matching_groups":repeated,"missing_identity":missing,"sample":sample,"merged":0}),
            partial || conflicts > 0 || missing > 0,
        ))
    }
}
impl Vault {
    pub fn audit(&self, account: &str) -> Result<(Value, bool)> {
        let (coverage, mut partial) = self.coverage(account)?;
        let mut captures = self.inventory(account)?;
        for item in &mut captures {
            let source = item["source_id"]
                .as_i64()
                .ok_or_else(|| anyhow!("invalid source"))?;
            let ok = self.replay(source, &mut std::io::sink()).is_ok();
            item["integrity"] = json!(if ok { "verified" } else { "failed" });
            partial |= !ok;
            let report: Option<String> = self
                .db
                .query_row(
                    "SELECT report FROM transcript_index WHERE source=?1",
                    [source],
                    |r| r.get(0),
                )
                .optional()?;
            item["index"] = match report {
                Some(s) => serde_json::from_str(&s)?,
                None => Value::Null,
            };
        }
        Ok((
            json!({"phase":"audit","coverage":coverage,"sources":captures}),
            partial,
        ))
    }

    /// Return a bounded selection from one conversation, never an account-wide transcript.
    pub fn context(
        &self,
        account: &str,
        source: i64,
        entry: usize,
        conversation: usize,
    ) -> Result<Value> {
        let digest:String=self.db.query_row("SELECT digest FROM captures JOIN source_instances ON source=id JOIN transcript_index USING(source) WHERE account=?1 AND source=?2",params![account,source],|r|r.get(0))?;
        self.replay(source, &mut std::io::sink())?;
        if conversation == 0 {
            let (sessions,unidentified,count):(usize,usize,usize)=self.db.query_row(
              "SELECT count(DISTINCT session),count(*)-count(session),count(*) FROM messages WHERE source=?1 AND entry=?2 AND conversation=0",
              params![source,entry],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            ensure!(
                sessions <= 1 && (unidentified == 0 || count == 1),
                "mixed or ambiguous sessions require a narrower selection"
            );
        }
        let mut q=self.db.prepare("SELECT seq,role,preview FROM messages WHERE source=?1 AND entry=?2 AND conversation=?3 ORDER BY seq DESC LIMIT 21")?;
        let mut rows = q.query(params![source, entry, conversation])?;
        let mut selected = vec![];
        let mut earlier = false;
        while let Some(row) = rows.next()? {
            if selected.len() == 20 {
                earlier = true;
                break;
            }
            let seq: usize = row.get(0)?;
            let blob: Vec<u8> = row.get(2)?;
            let body = self.preview(&blob, source, entry, conversation, seq)?;
            selected.push(json!({"sequence":seq,"role":row.get::<_,String>(1)?,"excerpt":body}));
        }
        ensure!(
            !selected.is_empty(),
            "no indexed messages for this selection"
        );
        selected.reverse();
        Ok(
            json!({"source_sha256":digest,"entry":entry,"conversation":conversation,"earlier_indexed_messages":earlier,"excerpts_only":true,"messages":selected}),
        )
    }
    fn preview(
        &self,
        b: &[u8],
        source: i64,
        entry: usize,
        conversation: usize,
        seq: usize,
    ) -> Result<String> {
        ensure!((40..=1000).contains(&b.len()), "invalid preview");
        let data = self
            .cipher
            .decrypt(
                b[..24].into(),
                Payload {
                    msg: &b[24..],
                    aad: aad(source, entry, conversation, seq).as_bytes(),
                },
            )
            .map_err(|_| anyhow!("preview authentication failed"))?;
        Ok(String::from_utf8(data)?)
    }
}
