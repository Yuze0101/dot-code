# Desktop rewrite plan

Goal: a clean, Codex-quality desktop client for dot-code, built on NSH and
`nsh-tone`, sharing live sessions with the TUI through the local daemon.

## Principles

- Calm neutral canvas, one accent, generous whitespace, no decorative chrome.
- One centered reading column (760pt) for the thread and composer.
- Progressive disclosure: common path first; advanced controls live in the
  palette and inspector.
- Every state has a clear empty/loading/error treatment; input is never lost.
- Use `nsh-tone` components and tokens before inventing local styles.

## Status

1. **Shell and design foundation** — done.
2. **Transport + domain architecture** — done: two-socket Rust client, pure
   reducer, store orchestration, isolated `DOT_CODE_HOME` tests.
3. **Real thread and composer** — done: live history, smart stick-to-bottom
   stream, reasoning, tool cards, diffs, model/effort/context controls.
4. **Performance pass** — done: frame-coalesced batch reducer, computed
   selectors, bounded history/payloads, zero-wait event drain, single-write
   framing, 10ms daemon forwarding; 2000-delta frame regression ~3ms.
5. **Inspector and polish** — in progress: title rename (inline), reconnect
   with backoff and reattach, virtualized thread List for resize performance;
   next: diff accept/reject wiring, peer alerts, light/dark screenshot pass.
