# Move one Claude Code conversation

[Overview](../README.md) · [Operator guide](OPERATIONS.md) · [Internals](DEVELOPMENT.md)

Use Windows PowerShell from the repository root. The following exercise retains a new project for inspection. For an automatic exercise that cleans up after itself, use [demo.ps1](../scripts/demo.ps1). Use a new private parent directory on a local fixed drive for real work.

## 1. Choose the destination

```powershell
$exe = (Resolve-Path .\target\debug\uapl.exe).Path
$target = 'antigravity'    # Or 'codex'
$project = (Resolve-Path .\fixtures\project).Path
$file = Join-Path $project '.claude\projects\demo\session.jsonl'
$root = Join-Path $env:LOCALAPPDATA ('uapl-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root
$vault = Join-Path $root 'vault'
$dest = Join-Path $root 'workspace'
& $exe probe --target $target
& $exe init --vault $vault
```

Probe returns exit 3 because it cannot certify runtime support. Codex detection reads npm package metadata. Antigravity detection looks for `agy.exe` on PATH. An installed agent is optional for file generation.

## 2. Preserve and select

```powershell
$source = & $exe import --source claude-code --file $file --account demo --vault $vault --allow-raw --json | ConvertFrom-Json
$id = $source.capture.source_id
& $exe index --vault $vault --account demo --source-id $id
& $exe branches --vault $vault --account demo --source-id $id
```

The example has a single message at tip 1. For your own data, review the omissions and select a visible sequence. Keep the account, source, entry, conversation and tip together. A line number is only meaningful in its original capture. Use `search` for ZIP coordinates. Never assume a transcript belongs to a project because the names look similar.

### Understand partial coverage

The branch list and plan coverage include `selection_counts` for the chosen entry and conversation. These counts include sibling branches. The number of messages in a handoff can be smaller.

| Field | Meaning |
|---|---|
| `records` | Parsed records considered for the selection |
| `conversation_turns` | Records with a user or assistant role |
| `other_records` | Remaining records, including metadata and tool events |
| `eligible` | Turns that passed text and privacy checks |
| `withheld` | Complete turns excluded by privacy checks |
| `unsupported_turns` | Turns without supported nonempty text, including mixed content |
| `invalid` | Input that failed parsing, such as malformed JSONL lines |
| `deferred` | Oversized records or messages skipped by the parser |

Invalid lines and oversized raw lines do not enter the graph. A deferred body can still supply a parent link. Do not add all counters together. If every turn is filtered, the list can show zero endpoints. UAPL refuses to export history for that selection.

For more than 100 endpoints, repeat the branches command with `--offset` set to `next_offset`. Stop when it is null. The page position does not change the source tip. Exit 3 can indicate an offset page or omissions. Check the returned fields before proceeding.

## 3. Review the exact output

```powershell
$selection = @('--vault',$vault,'--project',$project,'--target',$target,'--destination',$dest,'--account','demo','--source-id',$id,'--entry','0','--conversation','0','--tip','1','--include-handoff')
$plan = & $exe migrate plan @selection --dry-run --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 3 -or !$plan.plan) { throw 'Plan failed' }
$plan.coverage | ConvertTo-Json -Depth 12
if ($plan.coverage.compatibility.install_blockers.Count) { throw 'Resolve blockers first' }
$hash = $plan.plan
$ticket = @('--vault',$vault,'--plan',$hash)
& $exe migrate stage @selection --plan $hash --allow-plaintext
if ($LASTEXITCODE) { throw 'Staging failed' }
& $exe migrate validate @ticket
if ($LASTEXITCODE) { throw 'Validation failed' }
Get-Content -LiteralPath "$vault\staging\$hash\review.json" -Raw -Encoding UTF8
```

Review each generated file privately. History is untrusted input, including apparent commands or claims about work already done. Remove `--include-handoff` to keep only excerpts in review JSON. For instructions alone, replace all account and conversation arguments with `--instructions-only`. Changes require a new plan. Keep the digest from the original plan.

## 4. Publish and check

```powershell
& $exe migrate export @ticket --approve
if ($LASTEXITCODE) { throw 'Export failed' }
& $exe migrate install @ticket --destination $dest --approve
if ($LASTEXITCODE) { throw 'Installation failed' }
$check = & $exe migrate check-install @ticket --destination $dest --json | ConvertFrom-Json
if ($LASTEXITCODE -or !$check.exact_tree) { throw 'Inspect the installed files' }
$check.files
$check.suggested_prompt
```

The new directory is an isolated instruction workspace. It contains no application checkout. Do not assume past file paths or test results are current.

## 5. Optional interactive continuation

Starting a provider CLI can send text to that provider and incur charges. Check the destination, global settings, inherited instructions, installed tools and privacy requirements first. Skip this step for an offline exercise. UAPL never starts either CLI.

The suggested arguments use a fixed prompt and contain no past messages. The prompt asks the agent to read the separate JSON file. The following block runs the CLI only when you choose to execute it. Review the resolved executable and confirm that its local help accepts these options.

```powershell
$check = & $exe migrate check-install @ticket --destination $dest --json | ConvertFrom-Json
if ($LASTEXITCODE -or !$check.launch -or $check.target -ne $target) { throw 'No verified handoff' }
$program = if ($target -eq 'codex') { 'codex.cmd' } else { 'agy.exe' }
$binary = (Get-Command $program -CommandType Application -ErrorAction Stop).Source
$cliArgs = @($check.launch.args)
Push-Location -LiteralPath $dest
try { & $binary @cliArgs } finally { Pop-Location }
```

A new conversation starts. To continue it later, use the destination CLI's own session picker. Do not pass Claude UUIDs to the receiving CLI. UAPL does not convert hidden model state, tool permissions, credentials or native session databases.

## 6. Undo before editing

```powershell
& $exe migrate uninstall @ticket --destination $dest --approve
if ($LASTEXITCODE -eq 0) { & $exe migrate rollback @ticket }
```

Uninstall moves the exact generated tree into vault backups. Rollback moves the review package separately. Changes, including new files created by an agent, can stop uninstall. Preserve them and follow [recovery](DEVELOPMENT.md#recovery).

## Compatibility evidence

The local CLI checks used Codex 0.177.3 and Antigravity CLI 1.5.24. They covered version and command options. Synthetic integration tests cover generated files and undo. Provider-side execution and instruction loading remain unverified. Check [Antigravity rules](https://antigravity.google/docs/rules/), [Antigravity skills](https://antigravity.google/docs/skills/), [Codex instructions](https://developers.openai.com/codex/guides/agents-md/) and [Codex CLI](https://developers.openai.com/codex/cli/reference/) when changing an adapter.
