# Server readiness

This document records the local session daemon (so desktop, TUI, CLI and ACP clients can attach
to the same live session) and the boundary work that made it possible. Status: the transport,
writer leases, JSON-RPC framing, client library and the frontend migration are implemented and
tested. ACP, the TUI and `dot-code exec` all drive the daemon; TUI/exec fall back to the
in-process path when no daemon is available.

## Current foundation

- `src/app` — UI-agnostic services for session CRUD/settings, context, history, jobs, peers,
  stats, models and user cells. No terminal/GUI dependencies.
- `src/app/controller.rs` — `SessionController` owns the live `Handle`, active turn task
  (`TurnTask`), deferred settings, jobs tracking and peer inbox/alerts. It is the only place in
  `app` that calls `runtime::spawn_turn`; frontends call its methods.
- `src/app/protocol.rs` — serializable wire types:
  - `SessionEvent` (`agent`, `turn_finished`, `user_cell`, `jobs_changed`, `peers_changed`)
  - `EventEnvelope { seq, session_id, timestamp_ms, event }` (per-session monotonic `seq`)
  - `SessionSnapshot` (metadata, running flag, jobs, peer alerts, optional history artifacts)
  - `AttachRequest { session_id, cursor }` / `AttachResponse { snapshot, cursor, replayed, truncated }`
  - `WireJob` projection for job views; `event_from_worker` maps `WorkerEvent` to wire events.
- `src/app/bus.rs` — `SessionEventBus`: publish assigns an ordered envelope, stores a bounded
  replay ring, and fans out to attached `mpsc` subscribers (slow/dead subscribers are dropped).
  `attach` takes a snapshot + optional cursor and returns replayed events when inside the replay
  window; otherwise `truncated` tells the client to reset from the snapshot.
- `src/app/host.rs` — `SessionHost`: owns hosted `SessionController`s plus the bus and a
  worker-event channel. It exposes open/create/close/remove, attach, settings/rename, context
  edits, cancel/queue/steer, job cancel, `submit_turn`, `publish_event` and `drain_worker_events`.
  `HostRequest` / `HostResponse` are serializable command envelopes (`#[serde(tag = "method")]`)
  covering those operations plus `WireImage` (base64 → `core::images::prepare`) and `WireSteer`;
  `SessionHost::dispatch` maps a decoded request to `HostResponse` and returns the subscriber
  receiver for `attach`. A transport loop only needs to decode `HostRequest` JSON, call
  `dispatch`, encode `HostResponse`, and forward subscriber envelopes.

## Ownership / lease contract (implemented)

- One process/host owns a session at a time: the existing `host::Session` `.lock` stays the
  cross-process authority; inside the host, `SessionHost.controllers` is the single owner.
- `SessionHost` tracks an advisory single-writer lease per session (`writers: session -> client
  id`). `AttachRequest.writer = true` claims it when free; `AttachResponse.writer/writer_client`
  reports the outcome (a second writer attach is reported as read-only). The lease is
  advisory: the host serializes all client commands, so any attached client can send messages,
  change settings or submit a turn; a submit while another turn runs is queued and started at
  the next turn boundary (`HostResponse::TurnSubmitted { ahead }`). `HostRequest::Detach`,
  close/remove and client disconnect release the lease; when the last attachment detaches and
  no turn is running the host closes the session to release its `.lock`.
- Attach flow: client sends `AttachRequest` with last processed `cursor`; host returns snapshot
  + replay (if cursor is inside the replay window) + a live receiver for envelopes `> cursor`.
  If `truncated`, the client resets local state from the snapshot and continues from `cursor`.
- Reconnect: replay from the last cursor; if evicted, send a fresh snapshot. External edits to
  `transcript.json`/sidecars are out-of-band and should trigger a snapshot refresh/notice on the
  next poll or file watcher.
- Session lifecycle: daemon idle policy, close/detach vs delete, and crash/restart recovery are
  still open; files remain the source of truth.

## Transport (implemented: `src/server`)

- `src/server/rpc.rs` — newline-delimited JSON-RPC 2.0 framing over `app::protocol`:
  `host.request` carries a `HostRequest` as params, results return a `HostResponse`, errors use
  standard codes (`-32700` parse, `-32600/2` invalid request/params, `-32601` unknown method,
  `-32000` session/lease errors, `-32603` internal). Live events are `session/event`
  notifications carrying an `EventEnvelope`.
- `src/server/daemon.rs` — `daemon::serve(home, config, extra_dirs)` owns `SessionHost`, binds
  `$DOT_CODE_HOME/run/dot-code.sock` (`0700` run dir, `0600` socket), holds
  `run/daemon.lock` (single instance per home), removes stale sockets, accepts connections on a
  non-blocking listener, spawns one reader thread per connection, writes responses, forwards
  subscriber events, ticks `SessionHost` every 200ms (worker-event drain + jobs/peers refresh →
  bus notifications), and cleans the socket on shutdown.
- `src/server/client.rs` — blocking `Client`: `connect`, `connect_or_spawn` (resolves the
  `dot-code` binary via `DOT_CODE_DAEMON_BIN` / sibling / current exe / `PATH`, spawns
  `dot-code daemon` detached, waits for readiness), typed `request`, `attach`, buffered
  `next_event`/`take_events`, and `shutdown`.
- `dot-code daemon` CLI subcommand starts the daemon.
- `HostRequest::Stats` and `HostRequest::ListModels` expose usage stats and the model catalog
  over the same transport; `HostRequest::Attach` also accepts a `writer` lease request and
  `HostResponse::Event` publishes application events. `SessionHost::drain_worker_events` clears
  the finished turn task so snapshots return to idle after `TurnFinished`.
- Daemon idle policy: exits when no client is connected and no hosted session has a running
  turn for `DOT_CODE_DAEMON_IDLE_SECS` (default 300; 0 disables). Crash recovery remains
  file-based (sessions and `transcript.json` are the truth; restarting the daemon reopens them
  on demand).
- Tests: `tests/daemon.rs` covers socket create/attach/event forwarding/cursor replay, writer
  lease enforcement + detach release, stale-socket cleanup + duplicate instance rejection, and
  real auto-spawn against the built `dot-code` binary. `src/server/rpc.rs` and `src/app/host.rs`
  unit tests cover JSON-RPC error mapping, lease downgrade/rejection, `tick()` job/peer
  notification publishing.

The transport stays synchronous (threads + blocking sockets) on purpose: `core` runs worker
subprocesses and session controllers on blocking threads, so no async runtime is needed yet.
No extra dependencies were added (standard library Unix sockets + `fs2` + `serde_json`).

## Remaining work

- [x] Migrate TUI/ACP/CLI from in-process handling to `server::client::Client`
      (they already call the same `app` layer, so this was incremental):
      - ACP (`src/acp.rs`): control commands go through the daemon client; each prompt opens
        its own signed connection so live `session/update` events stream while other ACP
        requests continue. The ACP server no longer takes session locks itself, so a TUI or
        desktop client attached to the same daemon sees the same live session.
      - CLI (`src/cli/mod.rs::run_exec`): if a daemon is already listening for the home, `exec`
        opens/creates the session and submits the turn through it (sharing a live TUI session);
        otherwise it keeps the in-process headless path (so no extra long-lived process is
        started for ordinary one-shot runs).
      - TUI (`src/tui/remote.rs`, `src/tui/state`, `src/tui/mod.rs`): connects via
        `RemoteHandle` (a `SharedClient` request connection + a dedicated event thread that
        attaches/reattaches and fans out `EventEnvelope`s), installs remote snapshots through
        `SessionController::install_remote` and drives settings/context/turns/jobs/steers over
        `HostTransport`. Read-only views (history/jobs/peers/context) still read the shared
        session directory. Set `DOT_CODE_TUI_INPROCESS=1` to force the old in-process mode; if
        the daemon cannot be reached the TUI warns and falls back to in-process.
- [ ] Consider a Cargo feature gate for server-only code and a Windows named-pipe transport;
      the daemon is Unix-only for now (`server::client`/`server::daemon` compile as stubs
      elsewhere).
