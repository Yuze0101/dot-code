# Dot Code UI

The Native Shell (NSH) application for Dot Code. The screen is TSX, styled with
`nsh-glyph`, and backed by a Rust `nshm` crate that talks to `dot-code-host`.

```sh
nsh run crates/ui                 # desktop
nsh run crates/ui --target tui    # terminal
nsh run crates/ui/Showcase.tsx    # P0 + P1 + P2 component showcase, desktop
nsh run crates/ui/Showcase.tsx --target tui
nsh check crates/ui
nsh check crates/ui/Showcase.tsx
nsh test crates/ui
nsh test crates/ui --target tui
```

`App.tsx` mounts the workspace. `src/workspace.tsx` coordinates the workspace
and host calls; `src/workspace-parts.tsx` holds the status bar, session rail,
transcript, composer, and interaction gate; `src/workspace-dialogs.tsx` holds
the model, session, project, and attachment dialogs; `src/workspace-types.ts`
and `src/workspace-state.ts` hold shared types and snapshot parsing.
`src/components/` holds the project components, and `ext/dot-code-native`
exposes the host-backed `Workbench` class. The showcase entry is
`Showcase.tsx` with its state matrices in `src/showcase.tsx`,
`src/showcase-p1.tsx` and `src/showcase-p2.tsx`. It is the visual acceptance
route for the P0, P1 and P2 components across ASCII, Amber and Monochrome
themes and Light, Dark and System modes. Generated NSH files stay in
`crates/ui/.nsh/`.

Project components import only `nsh`, `nsh-glyph` and local helpers:

- P0: `ProjectPicker`, `TrustPrompt`, `ModelEffortPicker`, `PlanCard`,
  `PlanHandoff`, `ApprovalCard`, `ThinkingBlock`, `ContextMeter`,
  `CheckpointActions`, `UndoPreviewDialog`, `ActivityInbox`, `ProviderCard`,
  `OAuthDeviceFlow`, and `QuestionCard`.
- P1: `HomeStart`, `SideQuestionSheet`, `ApprovalQueue`, `PermissionRuleRow`,
  `AutoApproveRow`, `CompactionDivider`, `SubagentBar`, `SubagentChip`,
  `JobRow`, `UsageLimitBanner`, `SessionRecapCard`, `TurnStatsRow`,
  `CheckpointTimeline`, `RewindButton`, `SessionInfoPanel`, `BranchSelector`,
  `FilePreviewPane`, `TurnDoneToast`, `ProviderNotice`, `TerminalTabs`, and
  `IntegrationList`.
- P2: `HighlightsDialog`, `RecoveryCard`, `IncomingMessageRow`,
  `ReviewHeader`, `SessionForkDialog`, `WorktreeBadge`, `GitActionMenu`,
  `CommitBox`, and `ToolPermissionsTable`.
- Project-level assembly: `SettingsWindow`, composed from `SettingsList`,
  `ThemeSwatches`, `Switch`, `ToggleGroup`, `Input`, `ListPicker`, `Kbd`,
  `KeyValueList` and `NoticeBanner`.

The workspace shows `WAITING` only for real pending approvals or questions.
Approvals default to off (`allow_all`); the model settings dialog can switch
the policy. Unavailable capabilities stay disabled with a reason rather than
rendering fake controls. `Ctrl+,` and the command palette open `SettingsWindow`
with eight pages, immediate-apply host callbacks, live shortcut filtering,
wrapping narrow navigation and explicit disabled reasons.

Run `scripts/e2e/run.sh` from the repository root for the local desktop and
TUI acceptance fixture.

The UI depends on the published `nsh-glyph` 0.5.0 from crates.io; no local
path dependency is committed.
