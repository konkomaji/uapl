//! A bounded parent graph rebuilt from verified evidence. Raw identifiers never leave it.
use super::{id, parse_inner};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

const MAX_RECORDS: usize = 100_000;
const MAX_TEXT: usize = 64 * 1024;
const PARENTS: [&str; 3] = ["parentUuid", "parent_message_uuid", "parent_id"];

struct Node {
    seq: usize,
    session: Option<String>,
    native: Option<String>,
    parent: Option<String>,
    declared: bool,
    previous: Option<usize>,
    issue: Option<&'static str>,
    visible: Option<(&'static str, Zeroizing<String>)>,
}
pub struct History {
    pub(super) entry: usize,
    pub(super) conversation: usize,
    digest: String,
    nodes: Vec<Node>,
    tips: Vec<usize>,
    gaps: bool,
}

impl History {
    pub fn read(
        kind: &str,
        raw: &[u8],
        digest: &str,
        entry: usize,
        conversation: usize,
    ) -> Result<Self> {
        let mut h = Self {
            entry,
            conversation,
            digest: digest.into(),
            nodes: vec![],
            tips: vec![],
            gaps: false,
        };
        let c = parse_inner(kind, raw, &mut |_| Ok(()), Some(&mut h))?;
        ensure!(c.indexed > 0, "no eligible messages for this selection");
        h.gaps = c.invalid + c.deferred + c.withheld + c.unsupported + c.opaque_files > 0;
        h.link();
        Ok(h)
    }

    pub(super) fn record(&mut self, v: &Value, session: Option<&str>, seq: usize) -> Result<()> {
        ensure!(
            self.nodes.len() < MAX_RECORDS,
            "conversation exceeds the record budget"
        );
        let native = id(v, &["uuid", "id"]);
        let parent = id(v, &PARENTS);
        let declared = PARENTS.iter().any(|k| v.get(k).is_some());
        let bad = PARENTS.iter().filter_map(|k| v.get(k)).any(|p| {
            if p.is_null() {
                parent.is_some()
            } else {
                p.as_str().is_none() || p.as_str() != parent
            }
        });
        self.nodes.push(Node {
            seq,
            session: session.map(str::to_owned),
            native: native.map(str::to_owned),
            parent: parent
                .filter(|s| *s != "00000000-0000-0000-0000-000000000000")
                .map(str::to_owned),
            declared,
            previous: None,
            issue: bad.then_some("invalid_parent"),
            visible: None,
        });
        Ok(())
    }
    pub(super) fn visible(&mut self, role: &str, body: &str) {
        let role = if role == "user" { "user" } else { "assistant" };
        self.nodes
            .last_mut()
            .expect("record precedes visibility")
            .visible = Some((role, Zeroizing::new(body.to_owned())));
    }

    fn link(&mut self) {
        // Never infer edges by position for a session that declares parent fields.
        let mut by_id = HashMap::new();
        let mut linked = HashSet::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let session = n.session.as_deref();
            if n.declared {
                linked.insert(session);
            }
            if let Some(id) = n.native.as_deref() {
                by_id
                    .entry((session, id))
                    .and_modify(|value| *value = None)
                    .or_insert(Some(i));
            }
        }
        let mut last = HashMap::new();
        let mut links = Vec::with_capacity(self.nodes.len());
        for (i, n) in self.nodes.iter().enumerate() {
            let session = n.session.as_deref();
            let mut issue = n.issue;
            if n.native
                .as_deref()
                .is_some_and(|id| by_id.get(&(session, id)) == Some(&None))
            {
                issue = Some("duplicate_id");
            }
            let previous = if self.conversation == 0 && session.is_none() {
                if n.parent.is_some() {
                    issue = Some("unknown_session");
                }
                None
            } else if let Some(id) = n.parent.as_deref() {
                match by_id.get(&(session, id)) {
                    Some(Some(p)) => Some(*p),
                    Some(None) => {
                        issue = Some("ambiguous_parent");
                        None
                    }
                    None => {
                        issue = Some("missing_parent");
                        None
                    }
                }
            } else if linked.contains(&session) {
                None
            } else {
                last.insert(session, i)
            };
            links.push((previous, issue));
        }
        for (n, (previous, issue)) in self.nodes.iter_mut().zip(links) {
            n.previous = previous;
            n.issue = issue;
        }
        // Iterative traversal avoids stack exhaustion on very long or cyclic histories.
        let mut state = vec![0u8; self.nodes.len()];
        for start in 0..state.len() {
            if state[start] != 0 {
                continue;
            }
            let mut trail = vec![];
            let mut cursor = Some(start);
            let mut issue = None;
            while let Some(i) = cursor {
                if state[i] != 0 {
                    issue = if state[i] == 1 {
                        Some("cycle")
                    } else {
                        self.nodes[i].issue
                    };
                    break;
                }
                state[i] = 1;
                trail.push(i);
                if self.nodes[i].issue.is_some() {
                    issue = self.nodes[i].issue;
                    break;
                }
                cursor = self.nodes[i].previous;
            }
            for i in trail {
                state[i] = 2;
                self.nodes[i].issue = issue;
            }
        }
        let mut ancestors = vec![false; self.nodes.len()];
        for n in self
            .nodes
            .iter()
            .filter(|n| n.visible.is_some() && n.issue.is_none())
        {
            let mut cursor = n.previous;
            while let Some(i) = cursor {
                if ancestors[i] {
                    break;
                }
                ancestors[i] = true;
                cursor = self.nodes[i].previous;
            }
        }
        self.tips = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| (n.visible.is_some() && !ancestors[i]).then_some(i))
            .collect();
    }

    pub fn branches(&self) -> (Value, bool) {
        let items=self.tips.iter().take(100).map(|&i|{
        let n=&self.nodes[i];
        json!({"tip":n.seq,"role":n.visible.as_ref().unwrap().0,"issue":n.issue,"selectable":n.issue.is_none()})
    }).collect::<Vec<_>>();
        let broken = self
            .tips
            .iter()
            .filter(|&&i| self.nodes[i].issue.is_some())
            .count();
        let partial = self.gaps || broken > 0 || self.tips.len() > 100;
        (
            json!({"phase":"branches","entry":self.entry,"conversation":self.conversation,
       "endpoints":self.tips.len(),"blocked":broken,"items":items,"truncated":self.tips.len()>100,
       "parser_omissions":self.gaps}),
            partial,
        )
    }

    pub fn context(&self, tip: Option<usize>, handoff: bool) -> Result<Value> {
        let index = if let Some(seq) = tip {
            self.nodes
                .binary_search_by_key(&seq, |n| n.seq)
                .ok()
                .filter(|&i| self.nodes[i].visible.is_some())
                .context("tip must be a visible message in the selected conversation")?
        } else {
            ensure!(
                self.tips.len() == 1,
                "multiple histories found. Use branches and select --tip"
            );
            self.tips[0]
        };
        if let Some(issue) = self.nodes[index].issue {
            anyhow::bail!("cannot establish ancestry: {issue}")
        }
        let mut messages = vec![];
        let mut omitted = 0;
        let mut earlier = false;
        let mut remaining = MAX_TEXT;
        let mut cursor = Some(index);
        while let Some(i) = cursor {
            let n = &self.nodes[i];
            cursor = n.previous;
            let Some((role, body)) = &n.visible else {
                omitted += 1;
                continue;
            };
            if messages.len() >= if handoff { 100 } else { 20 } || body.len() > remaining && handoff
            {
                earlier = true;
                break;
            }
            let mut item = json!({"sequence":n.seq,"role":role});
            if handoff {
                remaining -= body.len();
                item["text"] = json!(body.as_str());
            } else {
                let excerpt: String = body
                    .chars()
                    .take(240)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                item["excerpt"] = json!(excerpt);
            }
            messages.push(item);
        }
        messages.reverse();
        Ok(
            json!({"format":"uapl-context-v1","trust":"untrusted history","source_sha256":self.digest,
      "entry":self.entry,"conversation":self.conversation,"tip":self.nodes[index].seq,
      "excerpts_only":!handoff,"earlier_indexed_messages":earlier,"omitted_ancestors":omitted,
      "parser_omissions":self.gaps,"messages":messages}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn history(rows: Vec<Value>) -> History {
        let raw = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        History::read("jsonl", raw.as_bytes(), "test", 0, 0).unwrap()
    }
    fn row(id: &str, parent: &str) -> Value {
        json!({"sessionId":"one","type":"user","uuid":id,"parentUuid":parent,"message":{"content":"demo"}})
    }
    #[test]
    fn invalid_lineages_are_blocked() {
        let h = history(vec![
            row("a", "b"),
            row("b", "a"),
            row("d", "missing"),
            row("e", "d"),
            row("e", "d"),
            row("f", "e"),
        ]);
        assert_eq!(h.branches().0["blocked"], 6);
        for seq in 1..=6 {
            assert!(h.context(Some(seq), true).is_err());
        }
    }
    #[test]
    fn follow_links_even_when_out_of_order() {
        let mut root = row("a", "none");
        root["parentUuid"] = Value::Null;
        let h = history(vec![row("b", "a"), root]);
        let v = h.context(None, false).unwrap();
        assert_eq!(v["messages"][0]["sequence"], 2);
        assert_eq!(v["tip"], 1);
    }
    #[test]
    fn parentless_streams_respect_output_limits() {
        let make = |text: &str| json!({"sessionId":"one","type":"user","message":{"content":text}});
        let h = history(vec![make("demo"); 101]);
        for (full, n) in [(true, 100), (false, 20)] {
            let v = h.context(None, full).unwrap();
            assert_eq!(v["messages"].as_array().unwrap().len(), n);
            assert_eq!(v["earlier_indexed_messages"], true);
        }
        let v = history(vec![make(&"word ".repeat(8000)); 2])
            .context(None, true)
            .unwrap();
        assert_eq!(v["messages"].as_array().unwrap().len(), 1);
        assert_eq!(v["earlier_indexed_messages"], true);
    }
}
