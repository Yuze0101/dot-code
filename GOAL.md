# Goal — Dot Code rewrite (v1)

This file is the durable goal and anti-drift anchor for the rewrite branch. Read it before
every work session; update **Progress** and **Next** at the end of each session.

## Mission

Rebuild Dot Code from scratch as a token-efficient coding agent harness that follows
Microsoft Freehand's principles (one code tool, model-managed context, meter) and Freehands'
code modes and peering, with a Claude-Code-style TUI and no legacy UI stack.

## Locked stack (do not reopen without the user asking)

- **Language / build:** Rust, Cargo workspace only (edition 2024, no Bazel). Linux, macOS and
  Windows are first-class via GitHub Actions matrix.
- **Frontend v1:** Claude-Code-style **Ratatui + Crossterm TUI** and headless CLI. **No desktop
  GUI / Web / NSH.**
- **Headless v1:** `exec`, session and peer management, and **ACP v1 stdio server**.
- **Code modes v1:** **Bash, JavaScript (no TypeScript), SQL**. Port and trim Freehands (MIT)
  protocol v1 + worker SDK + these three workers. Drop OCaml, Starlark, C++ and TypeScript.
  Zero-toolchain: V8/oxc, DuckDB and bundled shell ship with the release.
- **Windows shell:** bundle **niubash** (`niu`) behind a shell adapter; keep fallbacks
  (Git Bash / env override).
- **Provider:** **magpie-only**. Port the old `main` provider thin layer (Responses / Chat /
  Anthropic + `magpie.rs` discovery + model metadata) from git history. Default gateway
  `http://127.0.0.1:3425/v1`. No provider login UI, no API-key management, no `rig-core`.
- **SELF context:** editable **`transcript.json` is the source of truth**. Sidecars:
  `journal.jsonl`, `last_good.json`, `pending.json`, `outputs/`. Wire-only harness prefix and
  peer digest must never be written into `transcript.json`.
- **Peering v1 (minimal, no locks):** file-based state/plan broadcast, verified changed paths
  + summaries, and peer messages. **Optimistic pre-write fingerprint check** that rejects
  stale writes with a diff; **after-the-fact overlap notification** for same-instant races.
  No reservations, waits, shared memory (`iceoryx2`), SQLite, private snapshots or peer undo.
  Only a per-session lock for own `transcript.json` is allowed.
- **Trust model:** code runs as the user without sandbox/approval gate (Freehand/Freehands
  parity); errors are surfaced to the agent as fallbacks instead of hard-coded workflows.

## Explicit non-goals for v1 (drift guard)

- Desktop/web GUI, NSH, Electron/Tauri
- OCaml, Starlark, C++ JIT, TypeScript type stripping/type checking
- Path reservation locks, wait queues, shared-memory peering, cross-machine peering
- Private git snapshots / cross-peer undo attribution
- Provider OAuth / key management in-app, `rig-core`
- WebSocket SELF continuation / live streaming interrupt (v1 uses HTTP SSE + queued follow-ups + step-boundary steer)
- MCP bridge in ACP, OS sandboxing / approval policies

## Deliverables / Definition of Done

1. `cargo test --workspace` passes on Linux (CI config for macOS/Windows included).
2. Protocol + three workers build from Cargo and speak protocol v1 to the host.
3. Provider crate discovers local magpie, lists models with effort metadata, streams
   Responses/Chat/Anthropic SSE (tested with fake server).
4. Core agent loop runs a real turn using a code-mode tool, edits `transcript.json` as
   source of truth, supports external edits + rollback, and executes Bash/JS/SQL cells.
5. Peering works across two processes in one checkout: presence/plan broadcast, peer
   messages, pre-write stale rejection with diff, post-hoc conflict notice.
6. `dot-code` CLI: TUI (notebook stream, environment/bindings, context editor, peers panel,
   sessions + magpie model picker), `exec`, `sessions`, `peer`, `acp`.
7. Release staging (`xtask`) bundles workers + niubash + third-party notices.
8. `README.md` and `docs/ARCHITECTURE.md` reflect the implemented system.

## Milestones

- [x] M0 — Goal, workspace skeleton, CI, docs skeleton
- [x] M1 — Protocol + worker SDK + Bash/JavaScript/SQL workers ported and tested
- [x] M2 — Provider crate ported (magpie discovery + 3 API shapes) with fake-server tests
- [x] M3 — Core agent loop + SELF transcript store + worker pool + change tracking
- [x] M4 — Lock-free file peering crate + two-process integration tests
- [x] M5 — CLI, ACP server, Claude-style TUI
- [ ] M6 — Packaging (`xtask`), docs, e2e smoke, CI matrix verification (Linux local done; macOS/Windows awaiting first CI run)

## Progress

- UI/core boundary foundation: added `src/app` application services (sessions/settings, context, history loading, jobs, peers, stats, user cells, model catalog), `src/present` pure formatting (moved out of `core/metrics`), pure `model` history projection (no disk/host), runtime `UserCellResult` without view-model dependency, TUI production code routed through `app` services, `tests/architecture.rs` boundary guards, and a default `tui` Cargo feature so the shared layers compile without terminal UI dependencies (`cargo check --lib --no-default-features`).
- Multi-session TUI tabs + status: `App` holds `tabs: Vec<SessionTab>` (Deref to active tab) with per-tab Handle/running/runtime/jobs/peer/transcript/composer/usage/overlays; `/sessions`, `/resume`, `/new` open or switch tabs without requiring idle (running turns continue in the background; events and `Done`/`UserCell` handles route by `session_id`); active tab can run a turn while another tab's turn runs; `/sessions` picker annotations (`tab N ● running / ✓ new / open`; switching clears unseen markers); per-tab peer wake/jobs/peer polling; `WorkerEvent::Agent { session_id, event }`; tests for tab state, event routing and switching while running; docs updated.
- TUI `/jobs` overlay (running/finished sections, filter, tail detail, Delete cancels running; 500ms refresh, selection preserved; `/jobs`/`/refresh`/help wired) and fixed jobs strip between transcript and composer (1–3 rows when jobs exist, summary on narrow/short terminals, click opens `/jobs` preselected, running→terminal toasts 8s + idle footer notice, no layout cost when no jobs; App refresh detects transitions from `$SESSION/jobs/`); model/render/state tests; docs updated.
- Managed jobs v2 (session-scoped/suspended jobs): `JobManager` replaced by a session-level `JobSupervisor` thread + `JobHandle` (`src/core/code_mode/jobs.rs`); jobs have `lifetime: turn|session` (turn end/cancellation cancels turn jobs only, session jobs stay suspended until cancel/timeout/session close); atomic records `$SESSION/jobs/jNNNN.json`, output `jobs/jNNNN.out`, `events.jsonl`, `seen.json`; restart reconciliation by PID/start time (alive adopted, dead marked lost); protocol adds `JobLifetime`, `Await.timeout_ms`, `List`, `Tail`, `Pending`; JS helpers `spawn(..., lifetime)`, `wait(id, timeout_ms)`, `jobs()`, `tail(id, lines)`; bounded wire-only `<jobs>` digest (1000 chars/8 lines) appended to `wire_context` and acked after successful responses; unit + agent + JS protocol tests; docs updated.
- 2026-12-24: Goal locked.
- 2026-12-24: M0–M5 implemented and verified on Linux.
  - Ported Freehands protocol v1 + Bash/JavaScript/SQL workers (Cargo only, V8/oxc 0.163,
    DuckDB 1.20001); dropped OCaml/Starlark/C++/TypeScript. `code-mode check` passes all three.
  - Ported provider layer from `main` (Responses/Chat/Anthropic, HTTP SSE, reasoning metadata,
    magpie discovery); magpie-only default (`/v1/responses`).
  - Agent loop + `transcript.json` SELF store (`last_good`/`pending`/`journal`/`outputs`),
    external edit adoption, provider-rejection rollback with current-turn retention, meter.
  - Lock-free file peering: member records, outbox/plans, change summaries with hash/diff,
    optimistic pre-write rejection, after-the-fact overlap warnings, peer messages.
  - CLI (`tui`, `exec`, `sessions`, `peer`, `acp`, `code-mode`, `rg`), ACP v1 stdio server,
    Claude-style Ratatui TUI with all five side tabs and `/run`, `/context`, `/drop`, `/restore`.
  - Tests: 42 core (provider/context/provider HTTP), 4 peering, 4 protocol, 2 bash, 14+1 JS,
    10 SQL, 4 CLI e2e (Bash/JS/SQL via fake magpie, SELF external edit + rollback, two-process
    peering stale reject + replan), 1 ACP lifecycle. Managed JS jobs verified against a fake
    provider; TUI verified in a PTY (streamed JS turn, `/run`, help, panels).
  - `xtask bundle` debug bundle verified; includes workers, manifests, licenses/notices, and
    optional niubash when `DOT_CODE_NIU`/PATH provides it.
- Residual before declaring v1 shipped:
  - First remote CI run on macOS/Windows (workflow is at `.github/workflows/ci.yml`; Bash worker
    falls back to Git Bash there when niubash is not present).
  - Optional real-magpie manual turn on the user's machine (fake magpie covers protocol paths;
    no real provider spend during development).
  - Optional release build (`cargo build --release --workspace`) and bundle with a niubash binary.
- 2026-12-24: TUI usability fix: interactive filterable model/effort/tool picker overlay
  (`/model`, `/effort`, `/tool`, F2/F3/F4) replacing the plain `/model list` transcript dump;
  2 picker unit tests + PTY check added; live TUI relaunched in hc terminal `dot-code-tui`.
- 2026-12-25: TUI slash command palette (type `/`, filter, ↑/↓, Tab complete, Enter run, Esc
  clear) with command list descriptions; 2 slash unit tests + PTY check; docs updated.
- 2026-12-25: `/resume` now opens a filterable saved-session picker (title, id prefix, tool,
  cwd, model) instead of requiring a known session ID; `/resume <id|prefix>` still works.
- 2026-12-25: TUI layout simplified: removed the Tab/Alt side panel and replaced it with a
  two-line info strip near the composer (model/effort/mode/context/cost; bindings/cells/peers/
  conflict). Context and Peers moved into `/context` and `/peers` overlays. Added session
  archive: `SessionMeta.archived`, CLI `sessions archive|unarchive`, TUI `/archive`,
  `/unarchive`, `/sessions` manager picker (Enter resume, Ctrl+A archive toggle, Ctrl+D/Delete
  twice delete), `/resume` hides archived; verified with PTY smoke (archive hides from resume,
  double-confirm delete removes session dir). The `/sessions` and `/context` overlays now stay
  open after archive/unarchive/delete (list refreshes in place, selection moves to a neighbor)
  and the active session cannot be deleted.
- 2026-12-25: TUI assistant Markdown rendering (`crates/tui/src/markdown.rs`, pulldown-cmark):
  headings, bold/italic/strikethrough, inline code, fenced code blocks with gutter, bullet/ordered
  lists, task markers, block quotes, links, horizontal rules, width-aware wrapping; 3 markdown
  unit tests + PTY visual check.
- 2026-12-25: Model-managed reasoning effort without adding any tool: instructions expose the
  per-session `$SESSION/effort` knob path and supported levels (written with existing Bash/JS file
  helpers; `auto`/`default`/`unset` or a level). Agent re-reads it before every model request,
  rebuilds the provider when changed, emits `EffortChanged` (TUI updates displayed effort); user
  `/effort`/ACP changes clear the file. ACP effort default display fixed to `auto`; e2e test proves
  a Bash cell writing `effort=high` makes the next request send `reasoning.effort=high`.
- 2026-12-25: Peering now tells the model (wire-only instructions when peering is active) its
  session ID, outbox path, and the existing `peer say --session` command, so two agents can
  negotiate plans/edits asynchronously with their ordinary code tool; no new tool/lock/wait.

- 2026-12-25: Swarm environment v2 (single scalable design, 1–50+ local sessions):
  workspace event field (`events/<hour>/<ns>-<uuid>.json`, atomic immutable files, TTL cleanup),
  member snapshots with name/role/pid heartbeat/PID-liveness presence, persistent DM/broadcast
  message events + seen cursor/read state, outbox as plan source of truth with plan events,
  fixed-4000-char digest v2 (bounded peers/messages/events + omission hints), optimistic conflict
  checks against edit-event request cursor + bounded small-repo snapshot, declared-path-only
  per-cell publication (no full workspace scan), worker env (`DOT_CODE_SESSION_ID/DIR/WORKSPACE/
  TMP`), CLI `peer help/whoami/list/show/log/inbox/say/label/plan`, `--name/--role` on exec/tui/acp,
  TUI `/peers` event/name view; tests for event field/TTL/bad files/persistent messages/names/
  digest budget/50-session stress + CLI worker-env e2e; docs updated. Fixed worker working
  directory to follow the session workspace (`--cwd`), with regression e2e.
  Real 8-agent swarm experiment (`minimax-cn/DeepSeek-Flash`, same checkout, `exec --peer`,
  neutral task append line to `shared.md`): 8/8 concurrent agents succeeded with all 8 lines +
  original preserved; 15 stale-write rejections with diffs were retried successfully; 0
  post-hoc conflicts; 0 messages/plans (models chose not to coordinate explicitly); 8 edit
  events published. Log at `/tmp/opencode/swarm-experiment2`.

- 2026-12-25: Harness metrics module (`crates/core/src/metrics.rs`): automatic per-turn JSONL at
  `$SESSION/metrics/turns.jsonl` (model, exposed code modes/auto selection, effort, per-request
  step/duration/first-delta/tokens/tool counts, per-tool-call mode/action/status/duration/
  conflicts/code size/description/timeout/editing/output/bindings/table, stale/posthoc conflicts,
  retries, context reloads/rollbacks, effort changes); Drop fallback records `incomplete`; no
  code/output content stored. CLI `dot-code stats [--session ID] [--cwd PATH] [--json]` aggregates
  by model/tool/action/selection with timings and tokens. Unit + CLI e2e tests cover all three
  code modes and stats filtering; docs updated.

- 2026-12-25: TUI experience pass: streaming no longer yanks a scrolled-up transcript;
  `Ctrl+End` follows bottom and `Down` at bottom re-enables auto-scroll with a footer scroll
  indicator; width-fitted header/info/footer with right-aligned spinner + elapsed seconds;
  compact context token formatting; conflict marker prioritized; temporary 6 s footer notices;
  composer `Ctrl+U`/`Ctrl+W`; `/stats` prints session harness metrics; tests added for
  scroll preservation, word delete, span fitting/token formatting.

- 2026-12-25: TUI experience batch 2 (decisions 1–10): mouse capture (click cell header toggle,
  wheel scroll/selection, picker click select/apply, overlay row select); full queue management
  (`/queue`: edit, Alt+↑↓ reorder, Ctrl+Enter send next, Delete remove); width-keyed per-item
  render cache with visible-window cloning; sectioned `/peers` overlay with filter + detail;
  live transcript search (`Ctrl+F` / `/find`, highlight, jump); scrollbar + position + clickable
  `↓ N new lines` marker; display-only name/role in header/session pickers; multiline composer
  line indicator + input history; smart cell auto-expand on failure/conflict; `/stats` overlay
  with aggregate header and recent turn drilldown (`/stats text` plain). Unit tests 16 in TUI.

- 2026-12-25: TUI UI/visual polish batch: follow terminal theme (default fg + bold/dim/reverse,
  restrained semantic ANSI colors); compact header (badge/title/name + right status spinner/timer)
  with id/cwd moved into info strip; Unicode-minimal icons (left rail removed on request); reasoning collapsed to
  last 2 lines with +N summary and click/Ctrl+R toggle; animated running cell `working...` and
  streaming caret; designed welcome panel (session/workspace/model, quick keys, recent sessions);
  unified thin dim-border panels with reversed selection + detail separators; mainstream terminal
  notice behavior (4 s transient footer status, events/errors persist in transcript). Tests 19 TUI.

- 2026-12-25: Deleting a session (`Session::remove`, used by `sessions rm` and TUI delete) now
  removes its peering member record from every workspace scope via `peering::remove_member`, so
  deleted sessions are no longer counted/shown as peers; e2e test added.

- 2026-12-25: TUI `/clear` command: clears current transcript.json and resets last_good baseline
  (`save(empty)` so provider rollback cannot resurrect cleared context), clears pending checkpoint, journals `context_cleared`,
  empties visible items/scroll/search/overlays; slash palette + help + README updated; state test.

- 2026-12-25: TUI action classification (simple visual semantics): `eval` normal success/failure
  marker, `inspect` dim `◇`, `stack`/`pop` dim `≡`/`↩`, `help` dim `?`; non-work success cells
  collapse to one-line previews; metrics `StatsSummary.by_action_category` groups actions into
  work/probe/notebook/help/error, shown in `/stats` overlay and `dot-code stats`.

- 2026-12-25: Visual language pass (decisions): Unicode blocks + Braille sparklines; single-line
  info strip with core metrics only (model/mode, context bar/percent, peers/conflict) while
  header carries cwd/id; `/stats` KPI cards + action/tool bar charts + turn sparkline + list/detail;
  transcript diff colors/JSON pretty+highlight/box tables/light syntax highlighting/header diff
  stats & size; `/peers` cards/timeline/badges/detail; CLI `stats` shares visual components by
  default (`--json` remains data); shared metrics visual helpers + TUI `widgets` module; tests +
  PTY smoke.

- 2026-12-25: Dot-code brand & layout refinement: Braille dot-matrix kept brand-only (welcome
  `DOT CODE` dot wordmark, `⠿ dot-code` header badge, breathing dot spinner); shade-density bars
  (`░▒▓█` with shaded edge) and block sparklines shared by TUI + CLI stats; borderless overlays
  with dotted `┄/┊` rules; borderless composer with `❯` prompt and dotted rule; more whitespace
  (extra blank before user turns); collapsed cells reduced to one dim line; active status verb
  + shimmer wave (Codex-like) and Claude-style status with elapsed/token count; writing caret
  dot pulse; welcome dot wave animation only while empty; body bright vs collapsible dim.

- 2026-12-25: TUI orientation pass: running/thinking status moved from header to a bottom line
  above the info strip (spinner + active verb shimmer + elapsed/token count); user messages render
  as shaded `❯` prompt blocks for clear turn boundaries; base guidance now requires the model to
  open each new request with a short plain-language plan message before tool calls/extended
  reasoning.

- 2026-12-25: TUI drag-selection auto-copy: mouse down records pending click, drag builds a
  screen-cell selection (reversed highlight rendered on the final buffer), release extracts text
  and copies automatically (wl-copy/xclip/xsel, pbcopy, clip.exe, OSC 52 fallback), click only
  fires on release without drag; Esc clears selection; pure selection extraction tests; docs.

- 2026-12-25: Fixes from model self-review: meta.json `calls` now tracks real executed tool
  calls via `TurnOutcome.tool_calls`; markdown ordered-list markers no longer repeat on wrapped
  continuation lines; CLI/TUI cost displays `n/a` when no model pricing was matched instead of
  `$0.0000`; `peer list` no longer duplicates unnamed short IDs and marks `(you)` / JSON `self`.
  Tests updated.

- 2026-12-25: Prompt-cache prefix optimization: dynamic peer digest moved out of `instructions`
  into `ProviderRequest::wire_context` appended at the request tail (Responses developer message,
  Chat user message, Anthropic user block); static system/instructions/tools/history prefix stays
  stable across steps/peer changes. E2E verifies digest is in input not instructions.

- 2026-12-25: Review follow-ups: `/clear` now resets last_good baseline (`save(empty)`) so a
  later provider 400/422 rollback cannot resurrect cleared context, with test simulating
  restore_last_good; `pending.json` leftovers are discarded + journaled `pending_discarded`
  on load (unit test); `Session::run_turn` wraps setup errors into turn_error journal and
  records `meta_save_failed` instead of silencing save errors.

- 2026-12-25: Cache-rate and token-speed display: StatsSummary gains `cache_hit_rate` and
  `output_tokens_per_sec`; CLI stats and `/stats` KPI cards/detail show cache % and tok/s;
  per-request detail shows tok/s; live running status shows tok/s; info strip shows live cache %
  when usage known. Tests updated.

- 2026-12-25: Tool-call grouping: consecutive successful calls collapse into `Item::CellGroup`
  (max `TOOL_GROUP_SIZE` = 5) rendered as one summary header (`bash ×5 · batch description ·
  total ms · ▸`); click toggles group, expanded groups indent cells whose headers still toggle
  individually; failed/conflict auto-expands group; history resume groups too; prompt/tool schema
  make per-call descriptions optional but require a batch description on the first call of each
  batch (up to 5). Tests for grouping, toggling, rendering/cache key.

- 2026-12-25: User-message card polish: softer `Indexed(236)` background (ANSI DarkGray was too
  bright on dark themes), 1-column side margins, 2-column horizontal padding, 1-line vertical
  padding around the prompt block; width-budget test added.

- 2026-12-25: TUI image input: Ctrl+V / Cmd+V reads OS clipboard images (wl-paste/xclip/
pngpaste/PowerShell), bracketed paste and drag text recognizes image paths and `file://` URIs,
attachments prepare via `images::prepare` (max 8 per message, 20MB input, 4MB output budget),
render as composer chips above the dotted rule and inside user cards (name, W×H, size),
support Backspace-on-empty removal and image-only messages, queue follow-ups with images,
and pass canonical `input_image` data URLs through `Session::run_turn` / `Agent::run_turn` into
Responses/Chat/Anthropic providers; transcript history restores image summaries; tests for
clipboard path parsing, attachment limits/clearing, and chip rendering.

- 2026-12-25: Welcome/header display polish: dot wordmark renders only lit dots (`●` with
  blank unlit pixels, 2-column letter gaps, 3-column word gap, fixed 50-column width) instead
  of a full `·` field so `DOT CODE` reads crisply; header badge uses cyan bold instead of
  reversed white and omits redundant title/workspace segments (default title equals workspace
  basename or `dot-code` brand); tagline wave uses a dim `·` trail with one accent `●`.
  Tests cover wordmark width/blank pixels and header dedupe.

- 2026-12-25: Thinking/file-edit display pass: thinking collapses to at most two wrapped
  display lines with a separate clickable `+N lines ▸` row (expanded shows full text plus a
  clickable `− collapse ▴` row); declared `editing` baselines now collect structured per-file
  edits (status/added/removed/diff) even without peering, with unified-diff fallback parsing
  from tool output, recorded in the session `edits.json` sidecar and restored on history load.
  Cell/group headers show `✎` file/line stats and expanded cells show per-file diff previews;
  turn end adds a collapsible `✎ Edited N files (+A -R)` card and dim turn summary line
  (duration, edits, calls, probes, failures); metrics/CLI/`/stats` record edited-file totals.
  Tests for reasoning wrapping/click rows, edit parsing/merging/sidecar, header display,
  turn summaries, history restore and stats.

- 2026-12-25: Selection-copy fixes: screen capture now marks wide-glyph continuation cells
  empty, and selection extraction includes a wide glyph whenever the selected terminal columns
  overlap any of its cells (no inserted spaces between CJK/emoji, no split at boundaries);
  mouse release uses the release coordinate even when no Drag event arrived (fast drags no
  longer silently become clicks). Tests for CJK screen rows and boundary selection.

- 2026-12-25: Codex-inspired TUI redesign (agreed with user): turns are collapsible work units
  (`Item::Turn` with narration/reasoning/semantic activities + final answer); completed turns
  auto-collapse to `▸ Worked for … · calls · files (+A -R) · HH:MM`, failed/conflict stay open;
  narration streamed before tools joins work trace dim, final answer renders Markdown without
  `●`; activities group `Explored files · ran N commands` / `Ran N commands` / `Edited N files
  (+A -R)` / notebook, expanded edit blocks use dark tinted diff backgrounds with line numbers;
  history restores turns via transcript+edits.json+metrics. Visual polish: 3-line plain header,
  full-width dark user/composer slabs (no dotted rule/side margins), 2-line footer (info +
  contextual hints; ctx% only >=70%, cache/peers in /stats /peers), floating running status and
  `↓ Back to bottom` overlay, no permanent scrollbar/info strip/header badge; dot wordmark
  welcome-only. Tests for turn folding, semantic activities, diff backgrounds, history and a
  TestBackend layout smoke.

- 2026-12-25: Composer alignment: placeholder, typed input lines and attachment chips are
  left-aligned with 2-column padding (reverted horizontal centering after visual check);
  single-line input stays vertically centered in the 3-row slab; TestBackend test asserts
  left alignment + vertical centering.

- 2026-12-25: Composer polish follow-ups: composer text left-aligned with 2-column padding
  (vertical centering kept); Worked header aligned with body content (removed extra indent);
  expanded work trace readability improved: narration, activity labels, cell headers, code,
  output, syntax/JSON/diff coloring and tables use default brightness, with dim kept only for
  arrows, separators, durations and secondary metadata; reasoning is italic without dim.
  Tests updated for alignment and non-dim activity labels.

- 2026-12-25: Work-trace/hover/thinking polish: process narration stays default foreground white (bullet dim), activity headers
  and successful cell headers dim again (only narration colored); cell expand arrow moved to
  the left; hover (crossterm any-motion tracking) changes every clickable region's text to the
  theme accent Cyan foreground (no fixed background), leaving narration default white unchanged;
  edited-file summary drops zero-line/no-diff entries (and edits
  with empty merged files fall back to `Ran N commands`), `MAX_DIFF_SOURCE_BYTES` raised to
  2 MiB so larger source files (render.rs/state.rs) produce real diffs; per-turn reasoning
  blocks persisted to session `thinking.json` by the agent (keyed by turn started_at_ms with
  after_calls placement) and restored into work trace on history; AgentEvent::TurnStarted
  carries started_at_ms. Tests for thinking sidecar/history restore, zero-edit filtering,
  narration/activity styling and hover highlight.

- 2026-12-25: Diff/table follow-ups: edit diff blocks are clickable (file header or
  `… N more diff lines ▸` toggles `expanded_diffs` per activity/file) to show every line with a
  `− collapse diff ▴` row; diff storage limit raised to 1 MiB (peer conflict/model messages
  still truncate to 4 KiB); inline Markdown code no longer renders literal backticks (styled
  text only) and process narration is rendered through the inline Markdown renderer so
  `README.md`-style code spans parse while base narration stays default white. Tests added for
  long-diff expansion and inline code markers.

- 2026-12-25: Markdown code highlighting: fenced code blocks retain their fence language and
  render through the shared lightweight syntax highlighter (Rust, JS/TS, Python, Bash/sh, SQL,
  JSON, C/C++, Go; TOML/YAML get comment/string/number highlighting); inline code renders
  without backticks and process narration uses inline Markdown parsing while keeping white
  base text. Tests assert Rust fence keyword coloring.

- 2026-12-25: Diff syntax highlighting: edit diff + / - / context lines now run through the
  shared language highlighter selected by file extension (Rust/JS/TS/Python/Bash/SQL/JSON/
  C/C++/Go/TOML/YAML), keeping the green/red diff background and using green/red for plain
  added/removed tokens while keywords/strings/numbers/comments keep syntax colors. Unknown
  extensions fall back to plain +/- coloring. Tests assert Rust diff keyword tokens + bg.

- 2026-12-25: Bash argument compatibility: `CellArgs::parse` now accepts `command` as an alias
  for `code` and defaults missing `action` to `eval`, so model calls shaped like
  `{"action":"eval","command":"..."}` or `{"command":"..."}` execute instead of failing with
  `unknown field command`; tests cover both shapes.

- 2026-12-25: Markdown renderer migration: replaced the custom pulldown-cmark event-to-lines
  renderer with `tui-markdown` 0.3.15 (Ratatui-native, CommonMark/GFM block layout, nested
  lists/code blocks in list items, tables, footnotes, blockquotes) with a dot-code StyleSheet
  (heading styles/markers, code style, dim list/quote/table borders, empty code fences and
  `•` bullet postprocess), Base16OceanDark syntect code highlighting, and our own width wrapping
  that preserves list/quote prefixes and external transcript prefixes. Fixes duplicate item
  numbering and unindented code/continuation paragraphs in multi-block list items; added
  regression test for the exact screenshot shape plus table/list/code/link/footnote coverage.

- 2026-12-25: Claude-style thinking motion: bottom running overlay rotates the six glyphs
  `· ✢ ✳ ✶ ✻ ✽` (accent cyan, 100ms tick) with the existing shimmer verb/elapsed/tokens/tok-s;
  message work-trace thinking blocks use static `∴` prefix, DIM + ITALIC text, keep 2-line
  collapsed preview + clickable `+N lines ▸` / `− collapse ▴`; hover still recolors clickable
  rows. Tests for symbol cycle and dim/italic thinking block.

- 2026-12-25: Cell-type-aware work trace polish: unified cell row is now
  `glyph action  description  tool ... right-aligned meta` with one leading glyph only (no success
  dot, no dotted separators, fold arrow at left); metadata shows duration/size/table rows/
  `+A -R` edit stats/exit status, omitting `0ms` for notebook/help rows; cell expansion previews
  at most 5 code lines and 5 output lines with clickable `… N more code/output lines`,
  expanding to full preview and showing `− collapse output`; diff/thinking/tail arrows removed
  (`▸ path +A -R`, `… N more lines`, `+N lines`, `− collapse`, `− collapse` diff). Edits activity
  keeps aggregate `Edited N files +A -R` header but now renders each edit cell row (action/
  description/tool/time/stats) followed by its file diff blocks (per-cell expanded-diffs state);
  Notebook stack/pop/help render as short cell rows without an activity header; tests updated
  for preview expansion, stable widths, grouped edits, and arrow cleanup.

- 2026-12-25: Welcome LED wordmark de-stretched: replaced the 5x7 single-column `●` bitmap
  with a 3x5 LED font where every pixel is a dot + spacer (2 columns wide), so the horizontal
  dot pitch matches the taller terminal row height and `DOT CODE` no longer reads vertically
  stretched; unlit LEDs stay as dim `·` to look like an LED panel while lit LEDs are cyan
  `●`. Wordmark is now 5 rows tall (57 columns wide); tests assert square pixel stride and
  both lit/unlit dots.

- 2026-12-25: Fix collapsed thinking block `∴` separation: reasoning text is trimmed and blank
  wrapped lines are dropped before preview/expansion, so `∴` always shares a line with preview
  text even when reasoning has blank-line paragraphs; test covers blank-line reasoning.

- 2026-12-25: Thinking blocks are click-to-toggle across their whole rendered area: any
  reasoning line (collapsed preview lines, hidden-lines row, expanded lines, collapse row)
  maps to `ToggleReasoning` instead of only the `+N lines`/`− collapse` row; short
  two-line thoughts stay non-toggleable. Hovering still highlights the clickable line cyan.

- 2026-12-25: Running work uses the rotating Braille dot-matrix spinner: activity headers and
  running cell rows now render the `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` dot cycle in accent cyan instead of the
  shade-density `░▒▓█` block spinner; the shared spinner sequence is now the rotating dot
  matrix itself.

- 2026-12-25: Removed the hand-written lightweight code highlighter; tool cell code previews,
  diff lines and pretty JSON output now use `syntect` directly via `widgets::CodeHighlighter`
  (stateful `HighlightLines` across consecutive lines) with the bundled Base16 Ocean Dark
  theme shared with Markdown fenced code blocks. Keyword lists and per-language scanners are
  gone; syntect token colors map to ratatui RGB spans, with theme-default tokens left unstyled
  so diff `+`/`-` plain green/red foreground and tinted backgrounds still apply.

- 2026-12-25: Codex-style popups became bottom sheets: slash command palette, model/effort/tool/
  session pickers and `/peers`/`/stats` list overlays now span the full terminal width, anchor
  to the bottom, use 2-column inner padding and fill with the composer `SLAB_BG` background
  (plus `.style(bg)` on title/filter/hint/list paragraphs). TestBackend test asserts full-width
  slab backgrounds and bottom anchoring for all three overlay families.

- 2026-12-25: Fix false diff stats on inspect/cell output: `is_diff_output` now requires a
  `@@` hunk or `diff --git ` header (not just `--- `/`+++ ` lines), and cell header only shows
  `+A -R` when output is actually diff; Markdown bullet lines in README output no longer appear
  as removed lines or color as diff. Regression test for inspect bullets.

- 2026-12-25: Thinking blocks are more secretive than tool rows: reasoning text uses explicit
  DarkGray + DIM + ITALIC, and the `+N lines`/`− collapse` rows use DarkGray + DIM, while tool
  cell rows keep the default foreground color.

- 2026-12-25: Bottom sheets slimmed down: removed the dotted `┄/┊` title lines and overlay
  list/detail/chart separators, replaced sheet titles with plain accent text, and made heights
  content-fitted/compact (slash palette max 10 rows, pickers fit items up to 12 rows, `/peers`
  fits items up to 18 rows, `/stats` capped at 18 rows). Full-width slab background retained.

- 2026-12-25: Thinking hover is block-wide background tint instead of text recoloring: hovering
  any line of a reasoning block paints every line's background with Indexed(237) while keeping
  the DarkGray DIM+ITALIC text unchanged; other clickable rows keep their cyan text hover.

- 2026-12-25: Thinking blocks default to collapsed: `toggle_cells` (`Ctrl+O`) no longer touches
  reasoning `expanded` state or `expand_all_reasoning`, keeping `Ctrl+R` as the sole reasoning
  expand-all toggle so newly streamed thinking stays collapsed after expanding work/activities.

- 2026-12-25: Auto session titles on first turn: `SessionMeta` gains `title_auto` (true when no
  explicit title was supplied); `Session::run_turn` makes a short one-shot provider request
  (title-only instructions, no tools, 10s timeout cap, no reasoning effort) before the first
  agent turn, cleans the response (quote/prefix/punctuation trim, 60-char cap) and saves it; on
  request failure/empty title it falls back to the collapsed user prompt (60 chars). Explicit
  `--title` / `/new <title>` / `/rename` / ACP `session/set_title` clear `title_auto`. Unit
  tests cover cleaning/fallback; e2e fake-provider test covers generated, fallback, and manual
  title paths.

- 2026-12-25: Hover redraw performance: `capture_screen` now rebuilds `screen_cells` only while a
  drag selection is active (reusing row strings instead of allocating per cell), so hover /
  streaming / animation redraws no longer copy the entire screen; mouse-move events only set
  the dirty flag when the hovered click target actually changes (positions over non-clickable
  areas or inside the same thinking block no longer trigger full redraws).

- 2026-12-25: TUI draw performance: `App.items` is now an `ItemList` wrapper that bumps a
  generation counter on mutable access; `RenderCache` remembers the generation and spinner, so
  hover/selection redraws with unchanged items reuse every cached rendered item without
  re-hashing the whole transcript (measured idle 20-draw pass ~90ms -> ~60ms in debug for 160
  synthetic items). Composer footer info line now right-aligns live context usage
  (`ctx used/window (%)`, warning/error colors at >=70/90%) and cache hit rate (`cache N%`, from
  `cached_tokens/input_tokens`) instead of only showing ctx when high.

- 2026-12-25: TUI exit prints a Codex-style resume hint after leaving the alternate screen:
  `To continue this session, run:` + `dot-code tui --session <full-session-id>`, captured before
  the handle moves into App so it also works when the active session switches during the run.

- 2026-12-25: Footer ctx/cache stats persist across reopen: `install_session(reload_history)`
  resets usage fields and restores the latest session metrics record (`context_tokens`,
  `context_window`, usage tokens/cached tokens/cost), falls back to the last record with
  positive input tokens for the cache rate, estimates context tokens from the loaded transcript
  when metrics are absent, and uses model metadata for the context window when not recorded.

- 2026-12-25: Welcome page art pass: LED `DOT CODE` wordmark gets a diagonal white/cyan
  brightness shimmer driven by tick, two braille sine-wave ribbons (cyan glowing primary +
  dim counter-wave) flow under it, and welcome animation redraws at 10fps (every tick) while
  the transcript is empty.

- 2026-12-26: Smoother Codex-style thinking shimmer: event loop ticks at 50ms (20fps) with 16ms
  poll while animating (spinner/running glyph and welcome keep prior 10fps cadence by halving
  tick), and `shimmer_line` now uses a fractional moving center with 3 soft brightness tiers
  (dim -> default -> bold) instead of a 2-tick hard-jump 5-char band.

- 2026-12-26: `ratatui-image` integration: TUI startup queries terminal graphics support
  (500ms query cap, halfblocks fallback) into `App.image_picker`, and Ghostty/Kitty env hints
  upgrade a halfblock-only probe (herdr/Ghostty answers only the cell-size query) to Kitty
  graphics. Composer images are inline atomic tokens (`ComposerPiece::Image`, shown as
  `[Image1]` `[Image2]`); the separate preview sheet was removed. Backspace/Delete removes a
  token and its attachment atomically, and submit sends images in token order. The composer is
  now a dynamic multiline editor: newlines/soft wraps grow its height (no fixed 3 rows), and
  mouse clicks map screen cells to composer cursor boundaries (`composer_hit_lines`).
  Sent user messages decode `data_url` images lazily into `StatefulProtocol`s
  (`App.transcript_images`) and render real thumbnails in the transcript with numbered `[1]`
  captions, clipped cleanly while scrolling. `ratatui-image` 12 is built with only
  `crossterm` (no chafa/system lib requirement). Tests cover inline token deletion, token
  ordering, click-to-caret, newline growth, transcript thumbnail rendering and Kitty probing.

- 2026-12-26: Static dot-matrix welcome: `welcome.rs` renders the 5×7 `dot` dot-matrix +
  bold `-code` lockup (only lit cyan `●` dots, no unlit grid noise) with tagline, model
  summary and optional recent sessions below the unchanged 3-line plain header. No
  mascot or middle animation; welcome draws do not tick. Removed startup
  `Terminal::clear()` so terminals/PTYs that ignore `ESC[6n` still start.

- 2026-12-26: Pixel-design study of Skecher UI `git-merge-flow` / `migration-ledger`
  (`CoDesign-Spa27/skecher-ui`, registry source cloned for reading): documented the shared
  pixel-instrument technique in `docs/PIXEL-UI-NOTES.md` — 3px pitch / 2px cell grid with 1px
  gutter, alpha+lit cell buffers quantized into 12-level buckets (24 draw calls), 4×4 Bayer
  dither for shadow/liquid/ambient/CSS bars, precomputed arc-length geometry with normals,
  one scalar MotionValue per scenario driving both canvas rAF and DOM overlays, sampled theme
  colors with RGB lerps, reduced-motion parity, 3×3 dot glyphs / 5×5 phase glyph / rolling
  odometer / shared-layout HEAD ring, and the transfer list for the Ratatui TUI (shade/Braille
  pitch, bucket-then-spans, Bayer shading, precomputed curves, named choreography constants).
  No code changes.

- 2026-12-26: Dynamic braille welcome wordmark: `welcome.rs` now rasterizes 5×7 `dot code`
  glyphs at 2× (2×2-dot strokes, 2-dot letter gap, 6-dot word gap) into an 86×14 dot grid, packs
  every 2×4 dots into a braille cell (43 cells × 4 rows, blank cells stay spaces) and renders a
  diagonal shimmer band (`band_level`: base cyan, lightcyan halo, lightcyan bold core; 64-tick
  sweep + 12-tick rest at 20 fps) by coalescing equal-brightness runs into spans. Event loop
  redraws on tick while `app.items.is_empty()`; static `●` lockup and its test replaced by
  braille/shimmer tests (shape stable across ticks, styles move) plus the 20 fps welcome redraw.
  Compared against cell-resolution `░▒▓█`/Bayer sketches and a sine-undulation variant (both
  read as noise; braille 2×4 sub-cell dots are the only usable pixel medium) — recorded in
  `docs/PIXEL-UI-NOTES.md`.

- 2026-12-26: Architecture cleanup (behavior-preserving): deleted the dead `core/src/event`
  module (1463 lines; only `Usage` was live, now `core/src/usage.rs`); split the 537-line
  `handle_command` into `tui/src/commands.rs` (dispatcher + one function per command); split
  `tui/src/render.rs` (3149 lines) into `render/{mod,transcript,composer,overlays,cache}.rs`;
  split `tui/src/state.rs` into `state/{mod,adapter}.rs` and grouped `App` into
  `Composer`/`ViewState`/`PointerState` so `render` only writes `app.view.*`; made all TUI
  modules crate-private except `run`/`TuiOptions`; documented the TUI module map and data flow
  in `docs/ARCHITECTURE.md`. `cargo test --workspace` green (67 TUI, 54 core + rest).

- 2026-12-26: 3D braille welcome wordmark: `welcome.rs` now extrudes the 86×14 dot grid
  4 voxels deep and renders it at yaw `0.42·sin(tick·0.05)` (~6.3 s swing) with perspective
  projection (`CAMERA 230`, `FOCAL 200`), face-normal lambert shading and per-voxel z-buffer;
  front faces (`nz < -0.55`) draw solid lightcyan bold, side faces are ordered-dithered with the
  4×4 Bayer matrix in cyan, then pack 2×4 dots per braille cell (4 trimmed rows). Also removed
  dead code surfaced by the private-module change (`PickerKind::Peers` picker branch,
  `latest_bindings`, `ListOverlay.header` + its summary string, `highlight_code_line`).
  `cargo test --workspace` green; PTY smoke shows braille + lightcyan/cyan tiers.

- 2026-12-26: Fix startup input leak: terminal replies to the `ratatui-image` capability query
  (kitty `ESC_Gi=31;OK ESC\\`, DA, cell size) that arrive after the `ESC[5n` status reply
  stayed queued on the tty and were parsed by the event loop as typed keys, showing up in the
  composer as `_Gi=31;OK\\`. `event_loop` now paints the first frame before the query and
  `drain_terminal_replies` (unix `poll`/`read` on stdin, `libc` added as a unix-only dep) drains
  up to 250 ms of stray replies; PTY repro verified for out-of-order replies at 30/100/200 ms,
  in-order replies and no reply, with `/help` typing still working.

- 2026-12-26: Release plumbing: crates.io metadata for the 10 publishable crates (description,
  repository, keywords, categories; `publish = false` dropped; workspace path deps carry
  `version = "0.1.0"`; worker build scripts moved from `crates/workers/bundle.rs` into each
  crate), `npm/` wrapper package (`dot-code`, postinstall downloads the platform bundle from
  GitHub releases, `bin/dot-code.js` launcher; `bun publish` packs it), and
  `.github/workflows/release.yml` (tag `v*` → per-OS release bundles + GitHub release →
  `cargo publish` in dependency order + `bun publish`, publish steps skipped while
  `CARGO_REGISTRY_TOKEN`/`NPM_TOKEN` secrets are absent). README install section added.
  Verified: `cargo publish --dry-run --no-verify` packages the leaf crates, `bun publish
  --dry-run` packs the npm files, and a local mirror test installs + launches the wrapper.

- 2026-12-26: Repo/CI ops: repository is public; `main` branch protection set (require pull request
  0 approvals, strict status check `linux (self-hosted)`, linear history, no force pushes/deletes,
  admins may bypass). Self-hosted GitHub Actions runner installed locally
  (`~/actions-runner/dot-code`, systemd user unit `actions-runner-dot-code.service`, labels
  `self-hosted,linux,x64,local`); CI/Release linux jobs target `[self-hosted, linux, x64]`, while
  macOS/Windows jobs stay in the matrix as `continue-on-error` experiments. Tag `v0.1.0` pushed and
  a GitHub release created (bundle jobs build the per-OS archives). Publishing to crates.io / npm
  waits on `CARGO_REGISTRY_TOKEN` and `NPM_TOKEN` repository secrets (publish steps skip while unset) —
  no tokens are available on this machine.

- 2026-12-26: Simplified distribution to npm + GitHub release bundles only: dropped crates.io
  publishing (publish.yml is npm-only; crates carry `publish = false` again; the five crates
  that slipped out at 0.1.0 — protocol, peering, core, host, acp — are yanked via the one-off
  `yank.yml` workflow). README install section lists npm/bun + release bundle only. Version
  0.1.1; a tag push builds the per-OS bundles, attaches them to the release, then publishes the
  `dot-code` npm wrapper (needs the `NPM_TOKEN` secret).

- 2026-12-26: npm publish: the unscoped name `dot-code` is rejected by npm as too similar to
  `dotcode`; the wrapper is published as `dot-code-cli@0.1.1` (bin is still `dot-code`). The
  bypass-2FA granular token now works for publishing. README/npm docs updated.

- 2026-12-26: Release docs PR: added `docs/RELEASING.md` (bundle + npm
  `dot-code-cli` distribution, version bump steps, tag → release → publish workflow chain,
  `NPM_TOKEN` needs Bypass 2FA, npm `0.0.0-stage` placeholder note, self-hosted runner labels and
  branch protection summary) and linked it from README.

- 2026-12-26: Unified publishing into one crates.io package: merged the eight internal Rust
  crates (`protocol`, `peering`, `core`, `host`, `acp`, `tui`, `cli`, three workers) into the
  root `dot-code` package (`src/` modules, `dot_code` lib, four `[[bin]]` targets), moved the
  worker manifests/prompts under `src/workers/`, embedded the manifests as a discovery fallback
  so `cargo install dot-code` works without a staged `code_modes/`, kept the vendored `ureq`
  patch in `Cargo.toml` (cargo strips it and normalizes the packaged `Cargo.lock` to the
  registry source, so `cargo publish --locked` stays consistent), kept only `crates/xtask`
  private, and wired `publish.yml` to `cargo publish --locked` when `CARGO_REGISTRY_TOKEN` is
  set.

- 2026-12-26: TUI cancellation + step-boundary steer: Esc/Ctrl+C cancel the active turn before
  selection/slash/overlay handling; `/run` cells run on a background thread with a cancel token;
  messages typed while a turn is running go into a shared `SteerQueue`, drained by
  `Agent::run_turn` before the next provider request (and before finishing a no-tool reply) into
  `transcript.json` as user messages with `AgentEvent::Steer` displayed inline; leftovers start
  the next turn after Done. Tests: TUI Esc/steer tests + agent steer append test.

- 2026-12-26: Queue-by-default follow-ups with steer conversion (Claude-style): Enter while a
  turn is running queues into `followups`; `↑` on an empty composer (or `/queue` Enter) pulls the
  last queued message into the editor with `queued_send_now`; Enter then pushes it into the
  running turn's `SteerQueue` instead of re-queueing. Composer hints and README updated; TUI test
  covers queue → ↑ → Enter → steer.

- 2026-12-26: Input history on plain arrows: with an empty composer (or while browsing history)
  ↑/↓ recalls previous prompts/draft; Alt/Ctrl+↑↓ still work anywhere and PageUp/PageDown scroll.
  Help/footer hints and a TUI regression test updated. Session install now seeds composer
  history from transcript user messages (deduped, last 100) so restart/resume has history immediately.

- 2026-12-26: Session CLI ergonomics: top-level TUI options are flattened so `dot-code --session
  <id>` works without the `tui` subcommand; TUI session resolution now uses shared
  `host::session::resolve_session_id` (full ID or unique prefix), matching exec/sessions.
  Client-side parse test + README updated.

- 2026-12-26: Release prep: renamed the unified package to `dot-code-cli` (matching the npm
  package; binaries stay `dot-code` and `dot-code-{bash,javascript,sql}`, `default-run` set),
  bumped Cargo/npm version to 0.1.2, fixed CI's ambiguous `cargo run` with `--bin dot-code`,
  and aligned README/RELEASING/ARCHITECTURE/install hints for crates.io publishing.

- 2026-12-26: Steer shortcut correction: `↑/↓` is input history again; `Ctrl+Enter` is steer-now
  (queued head when composer is empty, draft when composer has text). `/queue` Ctrl+Enter steers
  the selected queued message now; removed the Up-pulls-queued/queued_send_now path. Tests,
  hints and README updated.

- 2026-12-26: Mid-turn delivery fix for queue and steer: queued follow-ups (Enter while running)
  now ride a shared TUI queue lane drained by `Agent::run_turn` before the next tool call (any
  not-yet-started calls in the batch get skip outputs) and before the next model request, instead
  of waiting for the whole turn to finish; delivery emits `AgentEvent::Queued` with the follow-up
  id so `/queue` edits/reorders/deletes/steers stay synced. Steers (`Ctrl+Enter`) now interrupt
  immediately: a linked `CancelToken` observes the steer queue's pending flag, aborting an
  in-flight provider stream or cancelling a running tool cell (status 130), synthesizing outputs
  for pending calls, appending the steer message, and retrying the request at once. Tests:
  queue/steer queue ops, linked cancel token, agent queued/steer append + TUI sync; README,
  ARCHITECTURE, hints updated. `cargo test --lib` green (168 tests).

- 2026-12-27: Queue/steer UX follow-up (Codex-aligned): queued follow-ups render above the
  composer with real message previews ("Messages to be submitted after next tool call",
  truncated lines, image markers) and `Shift+←` / `Alt+↑` withdraw the last queued message
  back into the composer; TUI enables the kitty keyboard enhancement protocol
  (`DISAMBIGUATE_ESCAPE_CODES`) so Ctrl+Enter actually reaches the app in Ghostty/kitty-like
  terminals, with plain-Enter-empty-composer steer fallback for legacy terminals. Steer
  cancellation is now responsive during blocked SSE reads (worker-thread reader + 50 ms poll on
  the linked cancel flag) instead of waiting for the 60s stream idle timeout. Added mock-provider
  agent tests for in-flight provider steer interruption and queue-before-tool injection, plus
  TUI recall/preview/fallback tests. `cargo test --lib` green (173 tests).

- 2026-12-27: Steer shortcut fallback: `Alt+Enter` is now the primary steer shortcut (draft or
  queued head; `/queue` also accepts Alt+Enter), while `Ctrl+Enter` and the empty-composer
  Enter fallback remain supported. Hints, preview header, README updated; TUI test covers
  Alt+Enter draft + queued steer. `cargo test --lib` green (174 tests).

- 2026-12-27: Temporarily disabled Windows CI and release bundles: the unified crate linked
  DuckDB bundled C++ and Rusty V8 static libraries together in the Windows worker binaries,
  causing MSVC duplicate `std::exception_ptr` definitions (LNK2005/LNK1169) and CRT mismatch
  (LNK4098). Removed Windows from `ci.yml` and `release.yml` matrices, dropped the Windows
  archive step, and updated README/RELEASING/npm docs. Linux (self-hosted) remains required;
  macOS stays non-blocking.

- 2026-12-27: Background update detection: TUI startup spawns a non-blocking GitHub latest
  release check (`host/update.rs`) with `update-check.json` cache (24h success / 1h failure),
  semantic tag comparison, one-time notice and persistent `↑ vX update` info-line indicator;
  configurable via `config.json` `check_updates: false` or `DOT_CODE_NO_UPDATE_CHECK=1`,
  and `DOT_CODE_UPDATE_URL` for mirrors/tests. Unit tests cover version comparison, fresh/stale
  cache behavior, opt-out, and TUI message handling. `cargo test --lib` green (183 tests).

- 2026-12-28: Bash managed jobs bridge: the Bash worker now declares `managed_jobs` (manifest
  validation allows managed jobs on non-persistent workers) and exposes an injected `job` shell
  command (`spawn [--session] [--timeout SECS] [--] PROGRAM [ARGS...]`, `wait ID [TIMEOUT_MS]`,
  `poll`, `tail ID [LINES]`, `list`, `cancel`). Each execute starts a token-guarded loopback
  relay; `dot-code-bash --job-client` turns one invocation into a `Worker::Job` request while
  the host serves `JobResult` frames, so disposable Bash cells use the same session
  `JobSupervisor`, `$SESSION/jobs/` records, jobs strip, `/jobs` overlay and `<jobs>` digest as
  JavaScript. Added `tests/bash_protocol.rs`, a fake-provider e2e round trip, prompt/jobs text,
  plugin manifest metadata and docs.

- 2026-12-28: TUI steer split: mid-turn `AgentEvent::Steer` and `AgentEvent::Queued` now close the
  active `TurnView` as a finished Worked block (`show_worked_header`, duration from its own start,
  normal collapse rules), push a visible `Item::User` message for the steer/queued input, and start
  a fresh compact running `TurnView` below it; consecutive unheard steers reuse/drop an empty live
  block instead of leaving empty Worked headers. Removed the hidden `WorkItem::Steer` variant,
  made final turn duration use the active block's `started_at_ms` (so steered continuations time
  independently), and added state/render tests (260 lib tests green).

- 2026-12-28: UI/engine server-readiness refactor: extracted `app::controller::SessionController`
  (only owner of `Handle`/turn task; TUI now keeps only local interaction state and calls it),
  moved ACP/CLI onto `app` services, made the TUI a default Cargo feature (`--no-default-features`
  builds the shared layers without terminal deps), and added the transport-agnostic server
  foundation: serializable `app::protocol` wire types, `SessionEventBus` (per-session cursor,
  bounded replay, multi-subscriber fan-out) and `SessionHost` (hosted controllers + worker-event
  pump). Architecture tests guard the boundaries; full workspace tests green.

- 2026-12-28: Local session daemon transport: `src/server` implements newline-delimited
  JSON-RPC 2.0 over `$DOT_CODE_HOME/run/dot-code.sock` (`daemon::serve` single-instance lock +
  stale-socket cleanup + 200ms tick/worker-event pump, blocking `client::Client` with
  auto-spawn and event buffering, `dot-code daemon` CLI). Added single-writer leases to
  `AttachRequest`/`AttachResponse` and `SessionHost` (mutating requests from non-owner clients
  rejected), JSON-RPC error code mapping, and `SessionHost::tick` job/peer notifications.
  `tests/daemon.rs` covers socket attach/event forwarding/cursor replay, lease enforcement and
  detach release, stale socket + duplicate instance, and real auto-spawn (5 tests green).

- 2026-12-28: Daemon follow-through: `HostRequest::Stats` / `ListModels` expose usage stats
  and the model catalog over the transport; `SessionHost::drain_worker_events` releases the
  turn task on `Done` so hosted snapshots return to idle; daemon idle exit
  (`DOT_CODE_DAEMON_IDLE_SECS`, default 300, 0 disables); `tests/daemon.rs` now also runs a
  real fake-provider turn through two clients attached to the same live session and verifies
  both receive the ordered event stream + `TurnFinished`, the transcript/workspace output, and
  stats over the daemon (6 daemon tests green, workspace tests green).

## Next

- Keep GOAL.md scope locked. If continuing after v1: only polish items inside the locked stack
  (e.g. TUI visual polish, docs, more tests), or wait for the user to reopen a non-goal.
- User vision (post-v1, not locked yet): a desktop client shares live sessions with the TUI —
  both attach to the same session, render in sync and send messages without fighting over it.
  That needs a multi-client session owner (local daemon or attach/lease protocol) instead of the
  exclusive per-session `.lock`; keep files as truth and ACP as the control surface when picking
  it up. Current step completed: multi-tab TUI session switching + tab status display.
