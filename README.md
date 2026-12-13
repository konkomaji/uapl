# UAPL | Windows engineering preview

UAPL (Universal Agent Portability Layer) is a local recovery tool for Claude Code and exported conversations. It preserves original files and supports account-specific text search. This Windows preview uses synthetic test data.
Use a Windows x64 Rust 2024 MSVC toolchain with C++ build tools. Local tests used Cargo 1.96.0.

## Try the synthetic project

Run in PowerShell from the project directory.

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
cargo build --locked
cargo test --workspace --locked
cargo clippy --all-targets --locked -- -D warnings
.\target\debug\uapl.exe self-test
.\target\debug\uapl.exe discover --root fixtures\project --dry-run --show-paths
.\target\debug\uapl.exe volumes --json
```

The example has three candidate files. The vault test writes four source references for two synthetic accounts. It verifies three distinct encrypted objects and removes the temporary vault.

## Scope and report

Discovery reads directory entries and metadata only. Select one trusted local directory on a fixed drive. Use --config-root only for a dedicated Claude configuration folder. The scanner classifies all files in that folder except policy exclusions. For normal project roots it looks for Claude markers. It does not launch binaries or contact providers.

Reports use JSON. Use --json for one line. Paths stay hidden unless you request --show-paths. This option shows up to 500 relative paths and can expose private names. The kind totals include classified directories. Candidate counts include files only. Excluded directories count once each. Exit 0 means the requested operation finished. Exit 2 indicates argument errors, 3 partial coverage 4 a blocked ZIP and 5 an operation failure. A finished dry run makes no claim about backup or recovery.

## Threat model and storage policy

- Treat all source material as untrusted. Use synthetic data for vault development. Do not rely on this build for backups.
- The scanner skips reparse points, offline and recall attributes, selected build directories and common credential names. These filters cannot identify all secrets. Concurrent path replacement is still a risk. Avoid changing or hostile trees.
- The storage library requires a trusted private directory and a caller-supplied random 32-byte key. The init command wraps a new random key with Windows user DPAPI. Keep user.dpapi and the Windows profile available. There is no independent recovery key. Use a private destination with trusted ACLs. Other applications under the same Windows user can unwrap this key.
- XChaCha20-Poly1305 protects object bytes. BLAKE3 identifiers expose equality. The manifest, object sizes and SQLite metadata are visible. Verification checks registered objects and database integrity. It cannot detect a deleted database row with all references removed or recover orphan objects.
- Objects have an 8 MiB limit. The writer checks a synced temporary file, publishes without overwrite, then commits references. A crash can leave staged files or orphan objects. No automatic deletion runs.

## Persistent metadata and local checks

Use a new vault directory outside the source. For this example, use the supplied synthetic project.

```powershell
$exe = ".\target\debug\uapl.exe"
& $exe init --vault vault
$pause = & $exe scan --root fixtures\project --vault vault --limit 2 --json | ConvertFrom-Json
& $exe pending --vault vault
& $exe scan --root fixtures\project --vault vault --resume $pause.scan_id
& $exe verify --vault vault
& $exe check-jsonl --file fixtures\project\.claude\projects\demo\session.jsonl
```

The limit deliberately pauses the inventory with exit 3. Use the scan ID from pending after an interruption. Resume with the same root and configuration flag. A new pass enumerates the tree again and compares keyed path hashes, categories and sizes. Unseen records remain marked in SQLite. No source content is saved. A verification result of zero objects is expected. Item sizes and categories remain visible. The database updates to schema 4 on open.

Use `check-export --manifest <path>` to compare a local JSON manifest with exact ZIP filenames in the same directory. It ignores URLs and never downloads data. It accepts up to 1 MiB and 4,096 entries. A matching file still requires archive validation. Keep manifests and exports private.

The JSONL check accepts one JSON object per line up to 1 MiB. It skips longer records, reports up to 100 errors with line numbers and byte offsets, and continues. It checks syntax and object shape only. It does not validate Claude message semantics.

## Preserve and restore a source

Use a private directory and keep independent backups. Use the vault from the example above. Run these commands from the project root.

```powershell
$exe = ".\target\debug\uapl.exe"
& $exe check-zip --file fixtures\synthetic.zip
$report = & $exe import --source anthropic-export --account demo --file fixtures\synthetic.zip --vault vault --allow-raw --json | ConvertFrom-Json
& $exe import --source claude-code --account demo --file fixtures\project\.claude\projects\demo\session.jsonl --vault vault --allow-raw
& $exe captures --account demo --vault vault
& $exe verify --vault vault
& $exe restore --account demo --source-id $report.capture.source_id --output restored-demo.zip --vault vault --allow-plaintext
Get-FileHash fixtures\synthetic.zip, restored-demo.zip
```

- Import stores the exact ZIP or JSONL file, including sensitive text. Use a non-sensitive local alias. Account aliases separate source records but do not provide access control. SQLite stores aliases, digests, sizes, chunk order and partial status in clear text.
- Each source is limited to 64 MiB in memory. The writer stores authenticated chunks of up to 8 MiB and commits all references in one SQLite transaction. Verification checks chunk order and SHA-256 for each capture. A repeat import under the same alias and type returns the existing ID for identical bytes.
- A nonempty JSONL file with invalid or oversized lines returns exit 3. The vault retains the original bytes. Indexing is a separate operation.
- Restore creates a new file outside the vault. Select a private destination. A crash during restore can leave a plaintext temporary file. No restore replaces an existing file.
- The ZIP32 reader supports stored and Deflate entries in local header order. It limits input to 4,096 entries, 32 MiB per expanded entry, 256 MiB total expansion, a 200 to 1 ratio and 32 path components. Unsupported layouts, encryption, link entries, unsafe paths, common credential names, recognised nested ZIPs and integrity errors block the whole import. No files are extracted or executed. ZIP64, archive comments, many extra fields and unsigned descriptors are unsupported. This is a structural check. It cannot identify all secrets or prove an archive came from Anthropic.
- The test archive is synthetic. The preview has not been validated with real account ZIPs. Do not use the tool as your only backup.

## Index, search and compare

Use the private vault created above. Use a separate alias for each account. The example uses the synthetic export included in this repository.

```powershell
$exe = ".\target\debug\uapl.exe"
$sample = & $exe import --source anthropic-export --account example --file fixtures\conversations.zip --vault vault --allow-raw --json | ConvertFrom-Json
& $exe index --account example --source-id $sample.capture.source_id --vault vault
& $exe search "orbit design" --account example --vault vault
& $exe reconcile --account example --vault vault
```

- Index reads one authenticated capture. Repeating the command replaces that source's index in a transaction. A failed rebuild rolls back. No index operation changes the original capture.
- The parser reads local JSONL messages and conversation JSON files in supported ZIPs. It accepts text from users and assistants. It skips tool blocks and messages that match sensitive patterns. Check the counts for skipped, invalid and deferred records. Raw evidence retains unknown fields.
- Search uses a case-insensitive sequence of words. The default output gives a source ID, ZIP entry number, conversation number, line or message position, and role. Zero denotes a standalone source or a JSONL stream in the entry or conversation field, respectively. Positions start at one. Use `--limit 1` through `--limit 100`. Exit 3 indicates partial coverage, including withheld records.
- Use `--show-text` only in a private terminal. This reveals the first 240 characters of a matching message. Detection can miss secrets. Do not send previews to an agent automatically. Shell history may record queries.
- SQLite FTS5 stores keyed word hashes scoped to the account. Text previews are encrypted. The database can still reveal word frequency, relative positions, message counts and relationships. Account names are labels, not security boundaries.
- Reconciliation compares records with matching session and message IDs within one alias. Differences in role, text or parent reference indicate a conflict. All original variants remain separate. It does not infer common ownership between aliases.
- The parser defers ZIP JSON documents larger than 8 MiB or above the structural budget, JSONL records over approximately 1 MiB, and message bodies over 64 KiB. Indexing stops and rolls back if the source exceeds the two-million-term budget.

## Claude Code to Codex

Start with an isolated project. Codex is the first target. Select a new, private destination. No command launches Codex or Freehand. Keep the vault outside the source project and out of shared or indexed folders. Use the vault from the earlier example. Run from the repository root.

```powershell
$exe = ".\target\debug\uapl.exe"
& $exe probe --target codex
$raw = & $exe import --source claude-code --file fixtures\project\.claude\projects\demo\session.jsonl --account local-demo --vault vault --allow-raw --json | ConvertFrom-Json
$id = $raw.capture.source_id
& $exe index --vault vault --account local-demo --source-id $id
& $exe audit --vault vault --account local-demo
$selection = @("--project","fixtures\project","--vault","vault","--target","codex","--account","local-demo","--source-id",$id,"--entry","0","--conversation","0")
$plan = & $exe migrate plan @selection --dry-run --json | ConvertFrom-Json
$hash = $plan.plan
& $exe migrate stage @selection --plan $hash --allow-plaintext
& $exe migrate validate --vault vault --plan $hash
Get-Content "vault\staging\$hash\review.json"
```

Inspect every file before export. Historical messages are untrusted. Do not run an agent inside the vault. Export moves the verified folder to a new directory under the vault. Rollback moves the unchanged folder to backups. Neither action deletes data. Both locations contain plaintext. The plan digest is deterministic for the same selection and detected target metadata.

```powershell
& $exe migrate export --vault vault --plan $hash --approve
& $exe migrate rollback --vault vault --plan $hash
```

| Source | Isolated Codex output |
|---|---|
| Root and nested CLAUDE.md | AGENTS.md in the same relative folder, with a 32 KiB installation budget per instruction chain. Imports with leading @ require manual review. |
| .claude/skills/name/SKILL.md | .agents/skills/name/SKILL.md for a matching lowercase name and simple name and description front matter. |
| Selected conversation | review.json contains the last 20 eligible excerpts from one branch, kept separate from instructions. |
| Settings, rules, scripts, hooks, plugins and MCP | No activation. Review the omissions and unsupported operations. |

The [Codex instruction guide](https://developers.openai.com/codex/guides/agents-md/) and [skill guide](https://developers.openai.com/codex/skills/) describe the target layout. The package probe reads npm metadata without running Codex. It cannot establish runtime compatibility. Probe and plan return partial status (3). A changed plan blocks staging (4). Unexpected file edits stop export or rollback (6). Staged, exported and retained folders are checked against the supplied digest. The journal records transition intent and completion. Retry the same command after interruption. Manually review conflicting states and abandoned temporary files.

To include excerpts, select an explicit account and source ID. Use entry 0 and conversation 0 for a standalone JSONL session. For a ZIP, use the entry and conversation numbers from a search hit. Select a tip when more than one branch or session is present. Ensure the selected project and conversation belong together. A project association is not inferred. Freehand supports review JSON only. Antigravity is pending.

### Carry one Claude Code branch into Codex

Run this command after indexing. Replace 1 with the capture ID.

```powershell
uapl branches --vault vault --account demo --source-id 1 --entry 0 --conversation 0 --json
```

The list shows up to 100 endpoints without message text. A tip is a one-based JSONL line number or message position in the selected export conversation. Use the same selection on both plan and stage. For example, replace `--instructions-only` with the following arguments on both commands.

```text
--account demo --source-id 1 --entry 0 --conversation 0 --tip 5 --include-handoff
```

Without `--include-handoff`, excerpts stay in the review package. With this flag, Codex requires an explicit tip. UAPL writes **plaintext** to `UAPL_CONTEXT.json` during staging, export and installation. Keep this file out of version control. Review the file before sharing it. Treat all past messages as untrusted data. You can ask Codex to read the file for background. UAPL does not resume a native session or add history to AGENTS.md.

UAPL follows parent links within a session. It uses file order only for an identified session or export conversation without parent fields. Missing parents, duplicate IDs and cycles block affected paths. Up to 100,000 records can be examined per selection. The handoff contains up to 100 complete eligible messages with a combined text limit of 64 KiB. Tool blocks and detected sensitive messages are excluded. Check the omission and truncation fields. Filters can miss private information.


## Install Codex instructions in a new folder

Use the Windows x64 executable from a successful [Windows workflow](https://github.com/konkomaji/uapl/actions/workflows/windows.yml) or build from source. The example uses an existing private vault and synthetic source. The destination must be new and outside both the vault and the source. Use a trusted private parent directory on the vault drive.

```powershell
$exe = ".\target\debug\uapl.exe"
$dest = "codex-sample"
$selection = @("--project","fixtures\project","--vault","vault","--target","codex","--instructions-only","--destination",$dest)
$plan = & $exe migrate plan @selection --dry-run --json | ConvertFrom-Json
$plan.coverage.compatibility
$hash = $plan.plan
& $exe migrate stage @selection --plan $hash --allow-plaintext
& $exe migrate validate --vault vault --plan $hash
Get-Content "vault\staging\$hash\review.json"
```

Check every instruction and skill. Stop if the report lists installation blockers. The check detects selected project settings and hooks. It cannot verify user-wide policy, external dependencies or runtime behaviour. Inspect the omitted items. Avoid concurrent writers.

```powershell
& $exe migrate export --vault vault --plan $hash --approve
& $exe migrate install --vault vault --plan $hash --destination $dest --approve
```

By default the new folder contains mapped instructions, compatible skill descriptions and an ownership receipt. Keep the receipt. Application source, settings, transcripts and review JSON stay out. MCP inspection reports counts and omission reasons. Hooks, unreadable settings, unmapped permissions, review-only documents and excess instruction bytes block installation. Scanning cannot guarantee detection of every secret or policy.

### Check the installed project

Run this before you start work in Codex or when you suspect a file has changed.

```powershell
& $exe migrate check-install --vault vault --plan $hash --destination $dest --json
```

The command checks the receipt and compares each managed file with the reviewed package. It does not repair files, start Codex or print message text. A clean installation with an opt-in handoff includes a suggested prompt for a new Codex conversation. Review the context before using the prompt.

- Exit 0 means the installed tree matches the exported package and the installation is recorded.
- Exit 3 means the check is incomplete or the state has changed. Inspect the file results and journal flags. An extra file can make `exact_tree` false even when all managed files match.
- Exit 4 indicates an incompatible plan or destination. Exit 6 indicates a conflict such as a missing or changed receipt.

### Undo installation

To undo installation, run the following command before editing the new folder. Any added, missing or changed file stops the operation with exit 6. The command moves the unchanged tree to the vault under `backups/project-<plan>`. The separate rollback command moves the review package only.

```powershell
& $exe migrate uninstall --vault vault --plan $hash --destination $dest --approve
```

## Review MCP and hooks before Codex installation

The default migration omits all MCP configuration. For an optional disabled configuration, add `--include-mcp` to the Codex selection before both planning and staging. Use the same selection for both commands. For example, after setting the installation selection above, run the following commands with your own authorised source.

```powershell
$selection += "--include-mcp"
$plan = & $exe migrate plan @selection --dry-run --json | ConvertFrom-Json
$plan.coverage.compatibility | ConvertTo-Json -Depth 8
$hash = $plan.plan
& $exe migrate stage @selection --plan $hash --allow-plaintext
& $exe migrate validate --vault vault --plan $hash
Get-Content "vault\staging\$hash\review.json"
```

Review the generated TOML before export. UAPL emits `.codex/config.toml` only for recognised entries in the project root `.mcp.json`. Each entry uses a generated alias such as `uapl_001` and `enabled = false`. No server is launched. The following inputs are supported.

- HTTP requires exactly `type` set to `http` and a matching `url`. Accepted values are `https://api.githubcopilot.com/mcp/`, `https://mcp.linear.app/mcp`, `https://mcp.notion.com/mcp` and `https://developers.openai.com/mcp`.
- Local stdio requires `npx` and one package under `@modelcontextprotocol/` named `server-memory`, `server-sequential-thinking` or `server-everything`. UAPL removes a leading `-y` or `--yes`. The package is not installed.
- Nested configurations, custom commands, environment variables, headers, OAuth settings and additional options are omitted. No credentials or source aliases are included in generated TOML. Review and configure each integration separately before enabling it. Endpoint availability and server behaviour are unverified.

The hook report groups event names, handler types and recognised matcher categories. A candidate means the event name exists in Codex. It does not guarantee equivalent execution or policy enforcement. Source commands, arbitrary matchers and prompts are not copied. Hook sources still block installation. Changes to valid source configuration invalidate the plan, including changes to values excluded from the output.

Review is limited to 128 configuration files, 1 MiB per file and 256 combined MCP entries and hook handlers. A budget overflow blocks installation. The plan and staging folder are a snapshot. Generate a new plan after source changes.

Format references include [Claude Code MCP](https://code.claude.com/docs/en/mcp), [Claude Code hooks](https://code.claude.com/docs/en/hooks), [Codex MCP](https://developers.openai.com/codex/mcp/) and [Codex hooks](https://developers.openai.com/codex/hooks/).

## Next steps

Add restricted vault permissions, independent recovery, stable file identities, larger streamed captures, more export schemas, timestamp and tool-event mapping, and additional target adapters. Drive inventory lists drive letters only. CI includes a dependency audit that requires online access.
