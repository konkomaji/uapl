# UAPL work log

## 13 December 2026

[Code tested](https://github.com/konkomaji/uapl/commit/d3457c439a6f78b0d2a1b066f74091c79681fd8d) · [Windows CI and audit](https://github.com/konkomaji/uapl/actions/runs/49138680479) · [Handoff guide](HANDOFF.md)

### Changes

- Consolidated the original four development branches into the [Windows preview baseline](https://github.com/konkomaji/uapl/commit/85adeb361df0fa8f686455456ca50b96e260689f) and removed their branch references.
- Added isolated Codex and Antigravity workspaces, branch selection, an optional history file, installation checks and undo.
- Added developer and operator guides, security guidance, issue forms and CI demonstrations.
- Added selection counts to branch listings and migration plans. Use `--offset` with the returned `next_offset` to list more than 100 endpoints.

### Verification

| Check | Result |
|---|---|
| GitHub Windows workspace tests | 45 passed, 0 failed. The opt-in local test ran separately. |
| Formatting, Clippy, release build and dependency audit | Passed |
| Synthetic Codex and Antigravity demos | Each verified three installed files and completed undo |
| Local Claude Code sample | Import and integrity checks passed. Index coverage was partial. |
| Both migration dry runs | Counts matched the branch list. No installation blockers. |

The local sample contained 38 records. Of the two conversation turns, one was eligible and one matched the privacy filter. The remaining 36 records were metadata. No records were invalid or deferred. The test used a synthetic project and stopped before plaintext export. The temporary vault was removed.

Local offline tests used cached dependencies. GitHub CI used the committed lockfile. This log contains no transcript text, account identifiers or private file paths.

### Open work

- Verify instruction loading and continuation in live provider sessions with synthetic data.
- Assess native session conversion separately. The current handoff starts a new conversation with selected historical context.
