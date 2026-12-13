//! Parse user-visible text only. Original records remain in the encrypted capture.
use anyhow::Result;
mod history;
pub use history::History;
use serde_json::Value;
use uapl_ir::{Coverage, Message, Sink, sensitive};

fn id<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v[*k].as_str())
        .filter(|s| !s.trim().is_empty() && s.len() <= 512)
}
fn text(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_owned());
    }
    let mut result = String::new();
    for block in v.as_array()? {
        if block["type"] != "text" {
            return None;
        }
        if !result.is_empty() {
            result.push('\n')
        }
        result.push_str(block["text"].as_str()?);
    }
    Some(result)
}
struct Parser<'a, 'b> {
    coverage: Coverage,
    sink: &'a mut Sink<'b>,
    history: Option<&'a mut History>,
}
impl Parser<'_, '_> {
    fn message(
        &mut self,
        v: &Value,
        session: Option<&str>,
        entry: usize,
        conversation: usize,
        sequence: usize,
    ) -> Result<()> {
        let local = conversation == 0;
        let inner = if local { &v["message"] } else { v };
        let role = if local {
            v["type"].as_str().or(inner["role"].as_str())
        } else {
            v["sender"].as_str().or(v["role"].as_str())
        };
        if let Some(h) = &mut self.history {
            if h.entry != entry || h.conversation != conversation {
                return Ok(());
            }
            let turn = matches!(role, Some("human" | "user" | "assistant"));
            h.record(v, session, sequence, turn)?;
        }
        let role = match role {
            Some("human" | "user") => "user",
            Some("assistant") => "assistant",
            _ => {
                self.coverage.unsupported += 1;
                return Ok(());
            }
        };
        let content = &inner["content"];
        let visible =
            if !local && (content.is_null() || content.as_array().is_some_and(Vec::is_empty)) {
                text(&inner["text"])
            } else {
                text(content)
            };
        let Some(body) = visible.filter(|s| !s.trim().is_empty()) else {
            self.coverage.unsupported += 1;
            return Ok(());
        };
        if body.len() > 65536 {
            self.coverage.deferred += 1;
            return Ok(());
        }
        if sensitive(&body) {
            self.coverage.withheld += 1;
            return Ok(());
        }
        if let Some(h) = &mut self.history {
            h.visible(role, &body);
        }
        (self.sink)(Message {
            entry,
            conversation,
            sequence,
            role,
            text: &body,
            session,
            native: id(v, &["uuid", "id"]),
            parent: id(v, &["parentUuid", "parent_message_uuid", "parent_id"]),
        })?;
        self.coverage.indexed += 1;
        Ok(())
    }
    fn lines(&mut self, entry: usize, data: &[u8]) -> Result<()> {
        for (i, line) in data.split_inclusive(|c| *c == b'\n').enumerate() {
            if line.len() > 1024 * 1024 + 2 {
                self.coverage.deferred += 1;
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                self.coverage.invalid += 1;
                continue;
            };
            self.message(&v, id(&v, &["sessionId", "session_id"]), entry, 0, i + 1)?;
        }
        Ok(())
    }
    fn export(&mut self, entry: usize, data: &[u8]) -> Result<()> {
        // Cap both document and potential container allocations before building a JSON tree.
        if data.len() > 8 * 1024 * 1024
            || data
                .iter()
                .filter(|b| matches!(b, b',' | b'{' | b'['))
                .take(400001)
                .count()
                > 400000
        {
            self.coverage.deferred += 1;
            return Ok(());
        }
        let Ok(v) = serde_json::from_slice::<Value>(data) else {
            self.coverage.invalid += 1;
            return Ok(());
        };
        let conversations = if let Some(a) = v.as_array().or_else(|| v["conversations"].as_array())
        {
            a.as_slice()
        } else {
            std::slice::from_ref(&v)
        };
        for (i, c) in conversations.iter().enumerate() {
            if self
                .history
                .as_ref()
                .is_some_and(|h| h.conversation != i + 1)
            {
                continue;
            }
            let Some(rows) = c["chat_messages"]
                .as_array()
                .or_else(|| c["messages"].as_array())
            else {
                self.coverage.unsupported += 1;
                continue;
            };
            for (j, m) in rows.iter().enumerate() {
                self.message(m, id(c, &["uuid", "id"]), entry, i + 1, j + 1)?;
            }
        }
        Ok(())
    }
}
pub fn parse(kind: &str, raw: &[u8], sink: &mut Sink<'_>) -> Result<Coverage> {
    parse_inner(kind, raw, sink, None)
}
fn parse_inner(
    kind: &str,
    raw: &[u8],
    sink: &mut Sink<'_>,
    history: Option<&mut History>,
) -> Result<Coverage> {
    let mut p = Parser {
        history,
        coverage: Coverage::default(),
        sink,
    };
    match kind {
        "jsonl" => p.lines(0, raw)?,
        "zip" => {
            crate::zip::visit(raw, |entry, name, data| {
                // The archive reader still checks the structure and CRC of every entry.
                if p.history.as_ref().is_some_and(|h| h.entry != entry) {
                    return Ok(());
                }
                let base = name.rsplit('/').next().unwrap_or("");
                if base.ends_with(".jsonl") {
                    p.lines(entry, data)?
                } else if base.ends_with(".json") && base.starts_with("conversation") {
                    p.export(entry, data)?
                } else {
                    p.coverage.opaque_files += 1
                }
                Ok(())
            })?;
        }
        _ => anyhow::bail!("unknown capture type"),
    }
    Ok(p.coverage)
}
