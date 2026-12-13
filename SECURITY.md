# Security policy

The current Windows preview on `main` is the maintenance target. There is no stable support window. Keep a separate backup of original exports and project files.

## Report a vulnerability privately

Use [GitHub private reporting](https://github.com/konkomaji/uapl/security/advisories/new) if available. Otherwise contact the maintainer at konkomaji@gmail.com with a short description and ask for a private exchange channel. Avoid public issues for vulnerabilities.

Include the commit, operating system, affected phase, expected boundary, observed effect and a minimal synthetic reproduction. Remove local usernames and account identifiers. Never attach real messages, exports, DPAPI material, database files, credentials or installed project contents.

## Trust boundaries

- Use a private local directory with access limited to the intended Windows user. DPAPI does not protect against other processes running as that user.
- Archive checks limit structure and size. They cannot prove origin. Secret filtering is heuristic. Raw imports preserve sensitive bytes.
- The vault encrypts object data. Metadata and equality signals are visible. Reviewed packages, retained backups and workspaces may contain plaintext.
- Use stable directories without concurrent writers. Reparse checks cannot eliminate all path replacement races.
- Inspect project instructions and skills as active content. Treat history as untrusted evidence. Global tool configuration can change how a receiving CLI behaves.
- Keep the trusted plan digest separately. If a receipt or package changes unexpectedly, stop and preserve the evidence. Do not approve a replacement plan until you understand the change.

See [recovery](docs/DEVELOPMENT.md#recovery) for the transaction states.
