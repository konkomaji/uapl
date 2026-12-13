# UAPL

[![Windows checks](https://github.com/konkomaji/uapl/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/konkomaji/uapl/actions/workflows/windows.yml)

**Universal Agent Portability Layer** is a Windows command-line tool for moving project instructions and selected Claude Code conversations into a new Codex or Antigravity workspace.

UAPL preserves the original JSONL or ZIP in a local vault. You choose a conversation branch, review the proposed files and approve a new folder. The receiving agent can use that history in a new chat. Your source project and existing agent profiles stay in place.

**Engineering preview** · Windows x64 · Rust 2024 · Local processing

[Run the handoff](docs/HANDOFF.md) · [Operator guide](docs/OPERATIONS.md) · [Developer guide](docs/DEVELOPMENT.md) · [Security](SECURITY.md) · [Changes](CHANGELOG.md)

## What transfers

| Claude source | Codex | Antigravity | Freehand |
|---|---|---|---|
| Root and scoped `CLAUDE.md` | `AGENTS.md` | `AGENTS.md` | Root in review JSON |
| Compatible `SKILL.md` | Workspace skill description | Workspace skill description | Review JSON |
| Selected branch | Optional `UAPL_CONTEXT.json` | Optional `UAPL_CONTEXT.json` | Excerpts in review JSON |
| MCP definitions | Optional disabled templates for a limited set | Inventory only | Omitted |
| Hooks, permission rules and scripts | No execution | No execution | No execution |

UAPL does not transfer logins, run shell commands from history, copy application source, or create native provider session IDs. A skill description can refer to missing code. Review all instructions before opening a generated folder in an agent.

## Try it on Windows

Download `uapl-windows-x64` from a successful [main workflow run](https://github.com/konkomaji/uapl/actions/workflows/windows.yml?query=branch%3Amain). Extract the archive and run `.\uapl.exe self-test` in PowerShell. Workflow artifacts expire. To build from the repository, install Git, stable Rust for the MSVC host and Visual Studio C++ Build Tools with a Windows SDK.

```powershell
git clone https://github.com/konkomaji/uapl.git
Set-Location uapl
cargo build --locked
.\target\debug\uapl.exe self-test
.\target\debug\uapl.exe discover --root fixtures\project --dry-run
```

The self-test creates a temporary vault and verifies three objects. To try either full migration with synthetic data, run the following from the repository root.

```powershell
powershell.exe -NoProfile -File scripts/demo.ps1 -Target codex
powershell.exe -NoProfile -File scripts/demo.ps1 -Target antigravity
```

Each run creates a separate temporary project, checks the installation, tests undo and removes the temporary data. No account, API key or installed agent is needed. See [the handoff guide](docs/HANDOFF.md) to retain a reviewed project.

## Privacy and recovery

The vault key is bound to the current Windows user. Keep an independent backup. Database metadata is visible. Staging, exports, backups of reviewed packages and installed files can contain **plaintext**. Use private directories outside shared, synced and version-controlled folders. Secret detection is incomplete.

A plan can report partial coverage even when it succeeds. Review omissions before continuing. If an installed file changes, UAPL stops automatic removal. Preserve your edits and check the [recovery procedure](docs/DEVELOPMENT.md#recovery).

## Development

Read [CONTRIBUTING.md](CONTRIBUTING.md) for build checks, fixture rules and pull requests. Use [GitHub Issues](https://github.com/konkomaji/uapl/issues) for reproducible bugs with synthetic data. Report vulnerabilities privately using [SECURITY.md](SECURITY.md).
