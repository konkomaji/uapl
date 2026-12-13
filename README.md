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

## Next steps

Add restricted vault permissions, independent recovery, stable file identities, larger streamed captures, more export schemas, timestamp and tool-event mapping, and Freehand staging. Drive inventory lists drive letters only. CI includes a dependency audit that requires online access.
