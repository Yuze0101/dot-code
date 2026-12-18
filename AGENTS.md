# Repository Guidelines

## Project Structure & Module Organization

Dot Code is a Rust coding agent built around one model-managed context file,
one Bash tool, and a transport-neutral host.

- `crates/core/`: model providers, agent loop, Bash execution, context
  validation, events, pricing, and prompts.
- `crates/host/`: headless service API, transparent session storage,
  configuration, authentication, model catalog, traces, and project context.
- `crates/cli/`: the `dot-code` headless command line client.
- Future UI work uses a single Native Shell (NSH) application targeting TUI,
  desktop, web, and mobile through the host. Keep UI code separate from core
  and host.

Package names use the `dot-code-*` prefix. Dependencies flow from
`dot-code-cli` to `dot-code-host` to `dot-code-core`; core does not depend on
host, CLI, UI, or global home-directory paths.

## Build, Test, and Development Commands

Run commands from the repository root:

- `cargo build --workspace`: build all crates and the `dot-code` binary.
- `cargo test --workspace`: run unit and integration tests.
- `cargo fmt --all -- --check`: verify Rust formatting.
- `cargo clippy --workspace --all-targets -- -D warnings`: enforce lint-clean code.
- `cargo run -p dot-code-cli -- --help`: inspect CLI options.

Run targeted tests with `cargo test -p dot-code-core <test-name>` while
iterating.

## Coding Style & Naming Conventions

Use standard Rust formatting with four-space indentation. Name types in
`UpperCamelCase`, functions and variables in `snake_case`, and constants in
`SCREAMING_SNAKE_CASE`. Prefer one responsibility per module and small
interfaces across crate boundaries. Do not add comments to code; make names,
structure, and tests explain the behavior.

Keep the project self-bootstrapping: a fresh checkout must build from committed
source using only the documented Rust toolchain, without generated files,
hidden setup, or host-specific assumptions. The agent must also be able to
inspect, change, build, and verify this repository through its Bash loop.

Minimize project noise. Add files, dependencies, abstraction layers,
configuration, and generated content only when required. Prefer extending an
existing simple mechanism and remove obsolete scaffolding as the design
settles.

## Architecture Invariants

- Support OpenAI Responses, Anthropic Messages, and OpenAI-compatible Chat
  Completions directly, with built-in connection profiles, saved API keys, and
  OAuth support. Custom compatible gateways use the same connection system.
- Each session has one canonical Responses-format context file. Bash reads and
  edits that file directly, and provider adapters translate it for other APIs
  without rewriting its canonical form.
- Reload and validate the context file before every model call. Preserve and
  restore the last valid context when an edit is invalid.
- Start each chat with fresh context. Context management belongs to the model,
  without automatic summaries or hidden memory.
- Give the model one native `bash` tool. Persist complete Bash output outside
  the context and pass a bounded preview plus its file path.
- Treat Bash as executing with the user's full permissions. Isolation and
  access controls belong to the deployment boundary.
- Keep host state in transparent per-session directories with independent Dot
  Code formats. Do not add FreeHand file, environment variable, or CLI
  compatibility.

## Testing Guidelines

Name tests after observable behavior, such as
`valid_bash_result_advances_conversation`. Use temporary directories for
filesystem tests and local fake model servers for protocol tests. Default
tests must work offline and require no real credentials. Avoid process-wide
environment mutation in tests; use an explicit host data directory.

## Commit & Pull Request Guidelines

Use Conventional Commits, for example `feat(core): edit context through bash`.
Keep each pull request focused and describe intent, architectural impact, and
validation commands.
