# Bash code mode

Switch with `/code bash` between turns, or run `dot-code exec --tool bash ...`.

```mermaid
flowchart LR
    Host[Dot Code] -->|eval or inspect| Worker[dot-code_bash]
    Worker -->|one script| Shell[Fresh Bash process]
    Shell -->|stdout and stderr| File[Cell output file]
    Shell -->|exit status| Worker
    Worker -->|framed reply| Host
```

Every call gets a **new shell**. Keep dependent commands together: `cd`, variables and functions do not carry over. Use `eval` for writes and builds; group independent read-only `inspect` calls to let the host run them concurrently. There is no binding history or `pop`.

[mod.rs](mod.rs) prepends the [ripgrep fallback](../../protocol/rg.bash) and the [job prelude](jobs.bash), then runs Bash noninteractively. [launcher.rs](launcher.rs) handles Git Bash on Windows. Set `DOT_CODE_BASH` to an explicit executable to override discovery.

Managed jobs use the injected `job` command (`job spawn`, `job wait`, `job tail`, `job list`, `job poll`, `job cancel`); during each execute the worker runs a token-guarded loopback relay and re-executes itself as `--job-client`, forwarding job requests to the host supervisor. See [jobs.rs](jobs.rs).

The [manifest](plugin.toml) allows the host to retain the supervisor for eligible unpeered `eval` calls until turn end. That can keep a redirected background process alive, not shell state. Peered calls and inspections drain children before returning. See the [protocol](../../docs/code-mode-protocol.md) for lifecycle details.

Check the launcher with `bazel test //code_modes/bash:dot-code_bash_test`.
