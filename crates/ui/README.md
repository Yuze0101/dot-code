# Dot Code UI

The Native Shell (NSH) application for Dot Code. The screen is TSX, styled with
`nsh-glyph`, and backed by a Rust `nshm` crate that talks to `dot-code-host`.

```sh
nsh run crates/ui                 # desktop
nsh run crates/ui --target tui    # terminal
nsh check crates/ui
nsh test crates/ui
nsh test crates/ui --target tui
```

`App.tsx` mounts the workspace, `src/workspace.tsx` owns the shared component
tree, and `ext/dot-code-native` exposes the host-backed `Workbench` class.
Generated NSH files stay in `crates/ui/.nsh/`.

Run `scripts/e2e/run.sh` from the repository root for the local desktop and
TUI acceptance fixture.
