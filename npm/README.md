# dot-code-cli (npm)

npm wrapper for [dot-code](https://github.com/Yuze0101/dot-code) — a token-efficient
coding agent harness with a Claude-Code-style TUI and Bash / JavaScript / SQL code modes.

```sh
npm install -g dot-code-cli
# or
bun add -g dot-code-cli
dot-code tui
```

The `postinstall` script downloads the prebuilt bundle for your platform (Linux x64/arm64,
macOS x64/arm64; Windows is temporarily unavailable while the DuckDB/V8 MSVC link conflict is
resolved) from the matching GitHub release into `bin/native/` and the
launcher execs it. Set `DOT_CODE_SKIP_DOWNLOAD=1` to skip the download, or
`DOT_CODE_DOWNLOAD_BASE` to point at a mirror.

License: MIT.
