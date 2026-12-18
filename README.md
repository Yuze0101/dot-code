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
log, complete Bash output files, and one patch per Bash call that changed
files (`changes/`).

Change tracking compares the git working tree after each Bash call with its
state when the run started, so edits that predate a run are not attributed
to it. Outside a git repository no file changes are reported.

Project `AGENTS.md` files and `.dot-code/skills` are loaded only after the
repository is trusted with `dot-code trust [PATH]`. Use `dot-code untrust
[PATH]` to remove that decision. User instructions live in
`$DOT_CODE_HOME/AGENTS.md`, and user skills live in `$DOT_CODE_HOME/skills`.

`dot-code sessions rename ID TITLE` renames a session, and
`dot-code sessions rm ID --yes` moves it to `$DOT_CODE_HOME/trash`.

## License

MIT
