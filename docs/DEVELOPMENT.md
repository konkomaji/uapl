# Developer guide

[Overview](../README.md) · [Build and contribution checks](../CONTRIBUTING.md) · [Operator guide](OPERATIONS.md)

## Architecture

The CLI coordinates local operations. Parsing, storage and target generation have separate contracts. A discovered path is a candidate. Only explicit import creates a durable capture.

```mermaid
flowchart TD
  D[Discovery] -->|Metadata| S[SQLite inventory]
  I[Explicit import] -->|Original bytes| V[Encrypted objects]
  V -->|Verified replay| P[Transcript parser]
  P -->|Eligible records| X[Account index]
  X -->|Source selection| B[Branch reconstruction]
  V -->|Parent links| B
  B --> R[Review package]
  M[Project documents] --> R
  R -->|Plan and approval| T[Isolated workspace]
```

| Crate | Responsibility | Primary code |
|---|---|---|
| `uapl-discovery` | Directory policy, local volume checks, manifests and JSONL syntax | [lib.rs](../crates/uapl-discovery/src/lib.rs) |
| `uapl-import` | Bounded snapshots, ZIP checks, visible messages and branch reconstruction | [transcript.rs](../crates/uapl-import/src/transcript.rs) |
| `uapl-ir` | Borrowed message representation, coverage counters, filtering and tokenisation | [lib.rs](../crates/uapl-ir/src/lib.rs) |
| `uapl-storage` | Vault keys, object publication, SQLite state, search and recovery | [lib.rs](../crates/uapl-storage/src/lib.rs) |
| `uapl-cli` | Arguments, exit codes, plan generation, target files and journal transitions | [main.rs](../crates/uapl-cli/src/main.rs) |

## Capture lifecycle

1. Discovery classifies names and sizes. A resumable scan compares keyed path metadata and marks unseen entries. Equal sizes cannot prove equal content.
2. Import validates the chosen source. [Snapshot](../crates/uapl-import/src/lib.rs) checks path ancestry, file type, size and modification time. Keep the source stable. A concurrently replaced directory can invalidate a check.
3. [Capture](../crates/uapl-storage/src/capture.rs) records the source digest and ordered object references. Objects use BLAKE3 identities and XChaCha20-Poly1305. SQLite stores metadata and references. An interrupted write can leave an unreferenced object. Never infer that deleting an object is safe from one missing row.
4. Indexing verifies the original and passes records through the parser. A sink receives borrowed text. Derive owned values only when necessary. Failed indexing must leave the previous usable index intact.
5. Restore reconstructs the captured bytes. A partial parser result can coexist with an intact original. Compare the restored SHA-256 with the source when testing recovery.

The Windows user key is protected by DPAPI. Schema scripts [v1](../crates/uapl-storage/src/v1.sql), [v2](../crates/uapl-storage/src/v2.sql), [v3](../crates/uapl-storage/src/v3.sql) and [v4](../crates/uapl-storage/src/v4.sql) describe the database. Add a new migration for persisted format changes. Test clean creation, upgrade from each supported version, interrupted migration and reopen. Keep the transcript index version independent of the database version.

## Search and source identity

[The index](../crates/uapl-storage/src/index.rs) derives account-specific term keys and stores keyed tokens for phrase lookup. Encrypted previews bind the source, entry, conversation and sequence through authenticated data. The alias is a namespace inside one Windows user's vault. It provides no operating-system access boundary. Equality and frequency still disclose information.

- Standalone JSONL uses entry 0 and conversation 0. Sequence numbers start at 1 and preserve original line positions.
- An archive uses the parser's entry number. Export conversations and message positions start at 1. A JSONL member uses conversation 0.
- Reconciliation compares identities and fingerprints. Never collapse two messages solely because their text matches.
- When changing message eligibility, update the index version and test reindexing. The branch reader checks the alias, source and version before replay.

## Branch algorithm

[History](../crates/uapl-import/src/transcript/history.rs) rebuilds a bounded graph in memory. It records links before applying message filters. This allows a visible reply to retain a visible ancestor across a hidden tool record. Raw identifiers stay inside reconstruction.

The graph keys native IDs by session. Duplicate IDs make references ambiguous. Parent fields take precedence over position. File order is used only in a known session or export conversation without declared parent fields. Unidentified standalone messages remain separate. Iterative traversal detects cycles and propagates failures to descendants. Parent links can point forward in file order.

Each page reports up to 100 endpoints. Pass the returned `next_offset` as `--offset` to inspect later endpoints. Offsets count endpoints, while tips identify source positions. An explicit visible sequence can also stop at an intermediate message. Ambiguous implicit selection fails. Traversal starts at the chosen message, follows its ancestors and reverses the collected results. It never takes a neighbouring branch to fill a gap.

| Limit | Behaviour at the boundary |
|---|---|
| 64 MiB source | Reject oversized snapshots |
| 100,000 records in a selected conversation | Stop graph construction |
| 20 excerpts of 240 characters | Default review context |
| 100 messages or 64 KiB of message text | Stop before a complete message would exceed either limit |
| 128 documents, 64 KiB each, 1 MiB combined | Report excluded documents |
| 32 KiB of inherited instructions | Block an oversized instruction chain |

The text budget excludes JSON structure. `earlier_indexed_messages` signals a budget cutoff. `omitted_ancestors` counts hidden ancestors encountered on the selected path. `parser_omissions` can reflect other input omissions. These fields answer different questions.

## Target contract

[Plan generation](../crates/uapl-cli/src/migration.rs) sorts documents, maps reviewed paths and serialises `uapl-review-v1`. The SHA-256 of the exact pretty-printed bytes becomes the plan ID. Reformatting JSON changes its identity. Configuration, destination binding and detected target metadata can also change it. A digest authenticates correspondence with a trusted plan ID. It does not establish who authored the instructions.

The embedded `adapter_lock` records the target, mode and probe evidence. The [shared project module](../crates/uapl-cli/src/codex.rs) derives the expected tree from eligible documents. It regenerates paths and checks them against the package before writing. Freehand stays in portable review mode. Codex alone accepts disabled MCP templates. [Integration assessment](../crates/uapl-cli/src/migration/integrations.rs) inventories capability gaps without executing tools.

`uapl-context-v1` contains source SHA-256, entry, conversation, tip, trust label, budget flags and ordered messages. A message carries a sequence, role and either `excerpt` or `text`. Only a full handoff is eligible for `UAPL_CONTEXT.json`. Never concatenate past turns into active instructions or shell arguments.

## Recovery

| Last operation | Evidence to check | Safe next step |
|---|---|---|
| Plan | Digest and coverage | Re-plan after any input change |
| Stage | `staging/<plan>/review.json` and generated files | Validate the original plan before export |
| Export | Exactly one package in staging, exports or backups | Retry the same operation if the tree verifies |
| Install | Journal intent, destination binding and receipt | Retry the same install after an interrupted publication |
| Check | Managed file statuses and `exact_tree` | Preserve edits if anything differs |
| Uninstall | `backups/project-<plan>` and original destination | Verify the retained tree before retrying |
| Rollback | `backups/<plan>` | Retain the package for review |

[Deployment](../crates/uapl-cli/src/migration/deploy.rs) binds a private destination on the vault drive. Publication uses a prepared directory and rename. Receipt validation establishes ownership before undo. An extra file causes a conflict even if every managed file matches. Do not remove receipts, manufacture journal entries or delete additional files to force a clean result.

## Exit and automation contract

| Exit | Meaning | Caller action |
|---|---|---|
| 0 | Finished | Read the command-specific result |
| 2 | Argument error | Correct the invocation before reading JSON |
| 3 | Partial result, including probe and plan | Inspect coverage, limits and blockers |
| 4 | Blocked operation | Review selection, destination or unsupported input |
| 5 | Failed operation | Correct the reported cause |
| 6 | Conflict | Stop automation and preserve both states |

`--json` produces compact output. Argument parsing can exit before any JSON exists. Check the exit code immediately and retain the plan ID separately from the per-invocation run ID. Never log complete review packages.

## Extending an adapter

1. Document the actual target version and reference. Implement a non-executing probe. Keep native verification false until demonstrated.
2. Add an explicit target allowlist. Define mapping, budget and omission behaviour. Do not reuse another target's executable configuration.
3. Derive files from reviewed data. Reject unsafe names, duplicate destinations, stale plan IDs and changed trees.
4. Exercise stage, validate, export, install, inspect and undo. Include cross-target substitution, changed input, conflicting files and missing receipts.
5. Test the receiving CLI separately with synthetic data and explicit consent for network use. Record the scope of verification in the handoff guide.
