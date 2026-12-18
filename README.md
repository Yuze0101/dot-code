# Dot Code

Dot Code is a coding agent built around one shell tool, a model-managed
context file, and a headless host that future native apps can share.

The project is inspired by Microsoft FreeHand and the FreeHand-Rust port, but
its implementation, data model, CLI, and future UI stack are independent.

## Workspace

- `crates/core`: agent loop, model providers, Bash execution, context
  validation, events, pricing, and prompts.
- `crates/host`: transparent session storage, configuration, credentials,
  model catalog, trace files, and the headless host API.
- `crates/cli`: the `dot-code` headless command line client.

## Development

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p dot-code-cli -- --help
```

Default tests use temporary directories and local fake model servers. They do
not require network access or real credentials.

## Data

Dot Code stores data under `~/.dot-code` by default. Set `DOT_CODE_HOME` to
use a different directory. Each session owns a directory containing metadata,
the model-editable context file, its last valid copy, an append-only event
log, and complete Bash output files.

## License

MIT
