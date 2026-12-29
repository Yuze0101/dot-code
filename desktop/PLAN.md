# Desktop rewrite plan

Goal: a clean macOS-aesthetic desktop client for dot-code built on NSH and
`nsh-tone`, sharing live sessions with the TUI through the local daemon.

## Principles

- Codex-style clean and modern: minimal window chrome, quiet flat surfaces,
  subtle hairlines, one accent, generous whitespace, no glass layers or
  decorative cards.
- Left: quiet sidebar with a "New thread" action and a flat thread list (no
  project hierarchy).
- Center: one 760pt conversation column with inline tool cards and a standard
  composer.
- Right: resizable Changes pane via `ToneSplitPane`, animated open/close via
  `LayoutAnimation`.
- Use `nsh-tone` components and theme tokens throughout; no hand-drawn
  decorations.

## Status

1. **Rewrite done**: transport kept (`ext/dot-code-native`); model, store and
   UI rebuilt from scratch in a clean Codex-like style on `nsh-tone`.
2. **Core usable**: connect / auto-spawn daemon, flat session list and
   switching, live event stream (text, reasoning, folding tool cards), input,
   queue and stop, reconnect with backoff, new session.
3. **Changes pane**: `ToneSplitPane` (draggable width, collapse/restore,
   keyboard stepping) and `LayoutAnimation` open/close; changed-file list and
   diff view.
4. **Next**: Activity inbox (running / failed / unread), unread/draft status
   ordering, command palette, model/effort controls and context meter, inline
   rename, Files/Git/terminal/preview tabs, per-step undo/revert, attachments,
   light/dark screenshot pass.
