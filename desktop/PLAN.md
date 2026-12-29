# Desktop plan

Goal: a clean macOS-aesthetic desktop client for dot-code built on NSH and
`nsh-tone`, sharing live sessions with the TUI through the local daemon.

## Principles

- Codex-style clean and modern: minimal window chrome, quiet flat surfaces,
  subtle hairlines, one accent, generous whitespace, no glass layers or
  decorative cards.
- Left: quiet sidebar with search, a "New thread" action and a flat thread list
  (no project hierarchy).
- Center: one 760pt conversation column with inline tool cards and a standard
  composer.
- Right: collapsible resizable inspector via `ToneSplitPane` (controlled
  `collapsed`, `showCollapseButtons={false}`, `showRestore={false}`,
  `showHandleOnHover`), animated open/close via `LayoutAnimation`, with
  Changes and Context tabs.
- Use `nsh-tone` components and theme tokens throughout; no hand-drawn
  decorations.

## Status

1. **Full refactor done**: transport kept (`ext/dot-code-native`); model,
   store and UI rebuilt as independent layers (pure model, typed store,
   `nsh-tone` UI) with docs and tests updated.
2. **Core usable**: connect / auto-spawn daemon, flat session list with search
   and archived toggle, switching, live event stream (text, reasoning, folding
   tool cards, queued messages, peer alerts, jobs), input, queue and stop,
   reconnect with backoff, new session, inline rename, archive / delete.
3. **Model & context**: daemon model catalog and reasoning-effort pickers,
   context usage meter, cost, clear / restore context, usage statistics.
4. **Inspector**: `ToneSplitPane` (draggable width, hover-revealed grip,
   keyboard and screen-reader stepping, external `panelOpen` collapse with its
   built-in arrows/restore pill hidden) and `LayoutAnimation` open/close;
   Changes list + diff view; Context usage + actions.
5. **Command palette**: `Cmd/Ctrl+K` palette for thread, view, model and
   effort commands.
6. **Next**: unread/draft status ordering, Files/Git/terminal/preview tabs,
   per-step undo/revert, attachments, context window override UI, light/dark
   screenshot pass.
