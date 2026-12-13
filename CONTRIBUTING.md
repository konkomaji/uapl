# Contributing to UAPL

Start with the [developer guide](docs/DEVELOPMENT.md). This workspace targets Windows x64 with the Rust 2024 edition, the MSVC toolchain, C++ Build Tools and a Windows SDK. Use the committed lockfile for routine changes.

## Reproduce a change

```powershell
rustc -Vv
cargo -V
cargo fmt --all --check
cargo build --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --workspace
powershell.exe -NoProfile -File scripts/demo.ps1 -Target codex
powershell.exe -NoProfile -File scripts/demo.ps1 -Target antigravity
```

For a focused run use `cargo test --locked --test continuity --test install`. To check dependencies, install `cargo-audit` and run `cargo audit` with network access. CI runs that audit separately.

## Test data

Use invented accounts, paths and transcript text. Do not commit real exports, local profiles, tokens, raw CLI reports or vault data. Build small synthetic fixtures that reproduce a specific condition. Explain the expected result, including partial coverage. Include an error case that proves the input stays intact.

The optional local parser test reads one explicitly chosen JSONL file in memory. It does not contact the provider. Use it only with a transcript you are authorised to inspect. Leave it disabled in CI.

```powershell
$env:UAPL_SAMPLE = (Resolve-Path 'fixtures\project\.claude\projects\demo\session.jsonl').Path
try { cargo test --locked --test local_sample -- --ignored --nocapture }
finally { Remove-Item Env:UAPL_SAMPLE }
```

## Pull requests

Start a short branch from current `main`. Keep a parser, schema or adapter change with its tests and documentation. Explain any effect on existing vaults, plan digests, permissions, secret filtering and recovery. Include exact test commands and failures. Use synthetic output only. Squash related changes when merging. Do not rewrite shared history.

For changes to generated files, exercise both targets. Compare the generated tree with the reviewed package. Change one file, check that uninstall refuses it, and confirm the edited bytes remain. Test a normal uninstall separately. For parsing changes, test a withheld message between two visible turns.

Follow the [conduct guidelines](CODE_OF_CONDUCT.md). Use [private security reporting](SECURITY.md) for vulnerabilities.
