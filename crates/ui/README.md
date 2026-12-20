# Dot Code UI

The Native Shell (NSH) application for Dot Code. The screen is TSX, styled with
`nsh-glyph`, and backed by a Rust `nshm` crate that talks to `dot-code-host`.

```sh
nsh run crates/ui                 # desktop
nsh run crates/ui --target tui    # terminal
nsh run crates/ui/Showcase.tsx    # P0 component showcase, desktop
nsh run crates/ui/Showcase.tsx --target tui
nsh check crates/ui
nsh test crates/ui
nsh test crates/ui --target tui
```

`App.tsx` mounts the workspace, `src/workspace.tsx` owns the shared component
tree, `src/components/` holds the project components, and
`ext/dot-code-native` exposes the host-backed `Workbench` class. The showcase
entry is `Showcase.tsx` with its state matrices in `src/showcase.tsx`.
Generated NSH files stay in `crates/ui/.nsh/`.

Project components import only `nsh`, `nsh-glyph` and local helpers:
`ProjectPicker`, `TrustPrompt`, `ModelEffortPicker`, `PlanCard`,
`PlanHandoff`, `ApprovalCard`, `ThinkingBlock`, `ContextMeter`,
`CheckpointActions`, `UndoPreviewDialog`, `ActivityInbox`, `ProviderCard`,
`OAuthDeviceFlow`, and `QuestionCard`.

The workspace shows `WAITING` only for real pending approvals or questions.
Approvals default to off (`allow_all`); the model settings dialog can switch
the policy. Unavailable capabilities stay disabled with a reason rather than
rendering fake controls.

Run `scripts/e2e/run.sh` from the repository root for the local desktop and
TUI acceptance fixture.

The P0 components require an nsh-glyph build containing the v1.1 agent
components. Link that checkout locally for review; the machine-specific
dependency path stays out of the PR until the library release is published.
