//! Source values are untrusted. Only fixed, disabled MCP recipes reach TOML.
use super::*;
use std::collections::BTreeMap;

const MAX_ITEMS: usize = 256;
const MAX_CONFIGS: usize = 128;
const ENDPOINTS: &[&str] = &[
    "https://api.githubcopilot.com/mcp/",
    "https://mcp.linear.app/mcp",
    "https://mcp.notion.com/mcp",
    "https://developers.openai.com/mcp",
];
const PACKAGES: &[&str] = &[
    "@modelcontextprotocol/server-memory",
    "@modelcontextprotocol/server-sequential-thinking",
    "@modelcontextprotocol/server-everything",
];
const EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "PreCompact",
    "PostCompact",
    "SubagentStart",
    "SubagentStop",
    "Stop",
];

#[derive(Default)]
pub(super) struct Inventory {
    inputs: Vec<String>,
    reasons: BTreeMap<&'static str, usize>,
    hooks: BTreeMap<(&'static str, &'static str, &'static str), usize>,
    templates: Vec<String>,
    seen: usize,
    overflow: bool,
}

fn recipe(server: &Value) -> std::result::Result<String, &'static str> {
    let obj = server.as_object().ok_or("invalid_definition")?;
    if [
        "env",
        "headers",
        "http_headers",
        "oauth",
        "bearer_token_env_var",
        "envFile",
    ]
    .iter()
    .any(|key| obj.contains_key(*key))
    {
        return Err("credentials_or_environment");
    }
    let kind = match obj.get("type") {
        None => "stdio",
        Some(v) => v.as_str().ok_or("invalid_transport")?,
    };
    match kind {
        "http" => {
            if obj.keys().any(|k| !matches!(k.as_str(), "type" | "url")) {
                return Err("additional_options");
            }
            let url = server["url"].as_str().ok_or("invalid_url")?;
            let fixed = ENDPOINTS
                .iter()
                .find(|e| **e == url)
                .ok_or("unrecognised_endpoint")?;
            Ok(format!("url = \"{fixed}\""))
        }
        "stdio" => {
            if obj
                .keys()
                .any(|k| !matches!(k.as_str(), "type" | "command" | "args"))
            {
                return Err("additional_options");
            }
            if server["command"] != "npx" {
                return Err("unrecognised_command");
            }
            let args = server["args"].as_array().ok_or("invalid_arguments")?;
            let package = match args.as_slice() {
                [p] => p,
                [flag, p] if flag == "-y" || flag == "--yes" => p,
                _ => return Err("arguments_require_review"),
            };
            let fixed = PACKAGES
                .iter()
                .find(|p| package == **p)
                .ok_or("unrecognised_package")?;
            // Drop automatic installation consent. Enabling the recipe is a separate user action.
            Ok(format!("command = \"npx\"\nargs = [\"{fixed}\"]"))
        }
        _ => Err("unsupported_transport"),
    }
}
impl Inventory {
    pub(super) fn capacity(&mut self) -> bool {
        if self.inputs.len() >= MAX_CONFIGS {
            self.overflow = true;
            false
        } else {
            true
        }
    }
    pub(super) fn inspect(
        &mut self,
        path: &str,
        data: &[u8],
        v: &serde_json::Map<String, Value>,
        include: bool,
    ) {
        // Bind the plan to both the source location and bytes, even for omitted settings.
        self.inputs
            .push(digest(format!("{}\0{}", path, digest(data)).as_bytes()));
        if let Some(servers) = v.get("mcpServers").and_then(Value::as_object) {
            for server in servers.values() {
                if !self.next() {
                    break;
                }
                let status = if !include {
                    "not_requested"
                } else if !path.eq_ignore_ascii_case(".mcp.json") {
                    "non_root_scope"
                } else {
                    match recipe(server) {
                        Ok(item) => {
                            self.templates.push(item);
                            "disabled_template"
                        }
                        Err(reason) => reason,
                    }
                };
                *self.reasons.entry(status).or_default() += 1;
            }
        }
        if let Some(hooks) = v.get("hooks") {
            self.inspect_hooks(hooks)
        }
    }
    fn next(&mut self) -> bool {
        if self.seen >= MAX_ITEMS {
            self.overflow = true;
            false
        } else {
            self.seen += 1;
            true
        }
    }
    fn inspect_hooks(&mut self, hooks: &Value) {
        let Some(events) = hooks.as_object() else {
            *self
                .hooks
                .entry(("unknown", "invalid", "unknown"))
                .or_default() += 1;
            return;
        };
        for (event, groups) in events {
            let name = EVENTS
                .iter()
                .copied()
                .find(|k| *k == event)
                .unwrap_or("unsupported");
            let Some(groups) = groups.as_array() else {
                *self.hooks.entry((name, "invalid", "unknown")).or_default() += 1;
                continue;
            };
            for group in groups {
                let scope = match group.get("matcher") {
                    None => "all",
                    Some(m) if m == "Bash" => "Bash",
                    Some(m) if m == "Write|Edit" => "Write|Edit",
                    _ => "custom",
                };
                let Some(handlers) = group["hooks"].as_array() else {
                    *self.hooks.entry((name, "invalid", scope)).or_default() += 1;
                    continue;
                };
                for handler in handlers {
                    if !self.next() {
                        return;
                    }
                    let kind = match handler["type"].as_str() {
                        Some("command")
                            if handler["command"]
                                .as_str()
                                .is_some_and(|s| !s.trim().is_empty()) =>
                        {
                            "command"
                        }
                        Some("http") => "http",
                        Some("prompt") => "prompt",
                        Some("agent") => "agent",
                        _ => "unknown",
                    };
                    *self.hooks.entry((name, kind, scope)).or_default() += 1;
                }
            }
        }
    }
    pub(super) fn report(&mut self) -> Value {
        self.inputs.sort();
        let hooks = self
            .hooks
            .iter()
            .map(|(&(event, kind, matcher), count)| {
                let candidate = !matches!(event, "unsupported" | "unknown")
                    && kind == "command"
                    && matcher != "custom";
                json!({
                    "event":event,
                    "handler":kind,
                    "matcher":matcher,
                    "count":count,
                    "codex_event_candidate":candidate.then_some(event),
                    "status":if candidate {"requires_policy_review"} else {"unsupported"}
                })
            })
            .collect::<Vec<_>>();
        json!({
            "mcp":self.reasons,
            "hooks":hooks,
            "truncated":self.overflow,
            "configuration_digest":digest(self.inputs.join("").as_bytes())
        })
    }
    pub(super) fn config(&self) -> Option<String> {
        if self.overflow || self.templates.is_empty() {
            return None;
        }
        let mut out = String::from("# UAPL review copy. All MCP servers are disabled.\n");
        for (i, body) in self.templates.iter().enumerate() {
            out.push_str(&format!(
                "\n[mcp_servers.uapl_{:03}]\nenabled = false\n{body}\n",
                i + 1
            ));
        }
        Some(out)
    }
}

/// Accept only byte-for-byte canonical recipes, including the disabled flag.
pub(crate) fn valid_config(config: &str) -> bool {
    let mut lines = config.lines();
    if lines.next() != Some("# UAPL review copy. All MCP servers are disabled.") {
        return false;
    }
    let mut inv = Inventory::default();
    while let Some(blank) = lines.next() {
        let index = inv.templates.len() + 1;
        if index > MAX_ITEMS
            || !blank.is_empty()
            || lines.next() != Some(format!("[mcp_servers.uapl_{index:03}]").as_str())
            || lines.next() != Some("enabled = false")
        {
            return false;
        }
        let Some(line) = lines.next() else {
            return false;
        };
        let entry = if line == "command = \"npx\"" {
            let Some(args) = lines.next() else {
                return false;
            };
            let Some(pkg) = PACKAGES
                .iter()
                .find(|p| args == format!("args = [\"{p}\"]"))
            else {
                return false;
            };
            json!({"command":"npx","args":[pkg]})
        } else {
            let Some(url) = ENDPOINTS.iter().find(|e| line == format!("url = \"{e}\"")) else {
                return false;
            };
            json!({"type":"http","url":url})
        };
        let Ok(body) = recipe(&entry) else {
            return false;
        };
        inv.templates.push(body);
    }
    inv.config().as_deref() == Some(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_disabled_only() {
        let mut i = Inventory::default();
        for endpoint in ENDPOINTS {
            i.templates
                .push(recipe(&json!({"type":"http","url":endpoint})).unwrap())
        }
        for p in PACKAGES {
            i.templates
                .push(recipe(&json!({"command":"npx","args":["-y",p]})).unwrap())
        }
        let text = i.config().unwrap();
        assert!(valid_config(&text));
        assert!(!valid_config(
            &text.replace("enabled = false", "enabled = true")
        ));
        assert!(!valid_config(&format!("{text}env = {{}}\n")));
        assert!(!valid_config(&text.replace("npx", "shell")));
        assert!(!valid_config(&text.replace("uapl_001", "uapl_002")));
    }
    #[test]
    fn no_source_interpolation() {
        for v in [
            json!({"type":"http","url":"https://mcp.linear.app/mcp?key=hidden"}),
            json!({"type":"http","url":"https://mcp.linear.app/mcp","headers":{}}),
            json!({"command":"npx","args":["@modelcontextprotocol/server-memory","--extra"]}),
            json!({"command":"npx","args":["@modelcontextprotocol/server-memory"],"env":{}}),
            json!({"type":"sse","url":"https://mcp.linear.app/mcp"}),
            json!({"type":"stdio","command":"$CUSTOM"}),
        ] {
            assert!(recipe(&v).is_err());
        }
    }
}
