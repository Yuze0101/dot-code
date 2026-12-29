# Server readiness

This document records the app-server architecture: one wire protocol shared by the
in-process embedded server, the local daemon and the remote WebSocket server, so
TUI, CLI, ACP and desktop clients all drive live sessions through the same
request/response/event contract. The session files remain the source of truth;
the server is an owner/coordinator in front of them.

## Architecture

- `src/app` — UI-agnostic services for session CRUD/settings, context, history,
  jobs, peers, stats, models and user cells. No terminal/GUI dependencies.
- `src/app/controller.rs` — `SessionController` owns the live `Handle`, active turn
  task (`TurnTask`), deferred settings, jobs tracking and peer inbox/alerts. It is
  the only place in `app` that calls `runtime::spawn_turn`; frontends call its
  methods.
- `src/app/protocol.rs` — serializable wire types:
  - `SessionEvent` (`agent`, `turn_finished`, `user_cell`, `jobs_changed`, `peers_changed`)
  - `EventEnvelope { seq, session_id, timestamp_ms, event }` (per-session monotonic `seq`)
  - `SessionSnapshot` (metadata, running flag, jobs, peer alerts, optional history artifacts)
  - `AttachRequest { session_id, cursor, writer }` / `AttachResponse { snapshot, cursor, replayed, truncated, writer, writer_client }`
  - `HistoryPage`, `ContextSnapshot`, `WireImage`, `WireSteer`, `WireJob`
  - `InitializeParams` / `InitializeResponse` / `ServerInfo` / `ServerCapabilities`
    (camelCase JSON, Codex-style handshake)
  - `protocol_schema()` — portable JSON schema of methods, notifications, error codes
    and key `$defs` (equivalent of Codex's `generate-json-schema`).
- `src/app/bus.rs` — `SessionEventBus`: publish assigns an ordered envelope, stores a
  bounded replay ring, and fans out to attached `mpsc` subscribers (slow/dead
  subscribers are dropped). `attach` takes a snapshot + optional cursor and returns
  replayed events when inside the replay window; otherwise `truncated` tells the
  client to reset from the snapshot.
- `src/app/host.rs` — `SessionHost`: owns hosted `SessionController`s plus the bus
  and a worker-event channel. It exposes open/create/close/remove, attach,
  settings/rename, context edits, cancel/queue/steer, job cancel, `submit_turn`,
  `publish_event` and `drain_worker_events`. `HostRequest` / `HostResponse` are the
  serializable command envelopes (`HostRequest` tagged by `method`, `HostResponse`
  by `kind`, snake_case) covering every read and write, including `History`,
  `Context`, `Jobs`, `JobTail`, `Peers` (with `read_ids`), `Stats`, `StatsScopes`,
  `ListModels` and `ServerInfo`.

## Protocol (`src/server`)

All three transports speak newline-delimited JSON-RPC 2.0. Payloads are identical;
only framing differs (Unix/TCP lines vs. WebSocket text messages).

- Handshake: Codex-style `initialize` request followed by the `initialized`
  notification. `initialize` returns `serverInfo`, `capabilities` and `userAgent`
  (camelCase). The `Client`, `EmbeddedClient` and `RemoteClient` perform this
  automatically. Codex-style methods require a completed handshake or return
  `-32002` `"Not initialized"`.
- Legacy compatibility: `host.request` carries a `HostRequest` in `params` and
  returns a `HostResponse`; it is still accepted without a handshake so older
  desktop builds keep working. Live events are emitted as `session/event`
  notifications carrying an `EventEnvelope`.
- Codex-style methods: `thread/start`, `thread/resume`, `thread/read`,
  `thread/list`, `thread/archive`, `thread/delete`, `thread/unsubscribe`,
  `thread/turns/list` (paginated), `turn/start`, `turn/steer`, `turn/interrupt`,
  `model/list`, `history/read` (paginated), `context/read`, `jobs/read`,
  `peers/read`, `stats/read`, `stats/scopes`, `server/info`.
- Codex-style notifications alongside `session/event`: `turn/started`,
  `turn/completed`, `item/started`, `item/completed`, `item/agentMessage/delta`,
  `item/reasoning/delta`. Clients must ignore unknown notification methods.
- Error codes: standard JSON-RPC `-32700`/`-32600`/`-32601`/`-32602`/`-32603`,
  session/lease `-32000`, overloaded `-32001`, not initialized `-32002`.
- Overload/backpressure: `SubmitTurn` accepts at most 128 pending turns per session
  (`MAX_PENDING_TURNS`); further submits return an `"overloaded: ..."` error
  mapped to `-32001`.

## Session lifecycle

- One process/host owns a session at a time: the existing `host::Session` `.lock`
  stays the cross-process authority; inside the host, `SessionHost.controllers` is
  the single owner.
- Advisory single-writer lease per session (`writers: session -> client id`).
  `AttachRequest.writer = true` claims it when free; `AttachResponse.writer` /
  `writer_client` reports the outcome (a second writer attach is reported
  read-only). The lease is advisory: the host serializes all client commands, so
  any attached client can send messages, change settings or submit a turn; a submit
  while another turn runs is queued and started at the next turn boundary
  (`HostResponse::TurnSubmitted { ahead }`). `Detach`, close/remove and client
  disconnect release the lease.
- Idle unload: when the last subscriber leaves and no turn is running, a hosted
  session is unloaded after a grace period (default 5s, override with
  `DOT_CODE_SESSION_IDLE_GRACE_MS`). Sessions with a running turn are never
  unloaded, and queued pending turns are preserved and run to completion.
- Attach flow: client sends `AttachRequest` with last processed cursor; host returns
  snapshot + replay (if cursor is inside the replay window) + a live receiver for
  envelopes `> cursor`. If `truncated`, the client resets local state from the
  snapshot and continues from `cursor`.
- Reconnect: replay from the last cursor; if evicted, send a fresh snapshot.
  External edits to `transcript.json`/sidecars are out-of-band and should trigger a
  snapshot refresh/notice on the next poll or file watcher.
- Persistence: `transcript.json` plus sidecar files remain the truth; no SQLite or
  other database is required. Restarting a server reopens sessions on demand.

## Transports

### Embedded (`src/server/embedded.rs`)

`EmbeddedServer::start(home, config, extra_dirs)` owns a `SessionHost` on a
dedicated thread and speaks the exact same JSON-RPC protocol in-process, without a
socket, pidfile or daemon lock. Multiple clients (`EmbeddedClient`) can connect to
one server with independent handshake state and subscriptions. Dropping the server
shuts it down and joins the thread.

### Local daemon (`src/server/daemon.rs`, `local.rs`, `client.rs`)

- `daemon::serve(home, config, extra_dirs)` owns `SessionHost`, accepts clients over
  the local transport, spawns one reader thread per connection, forwards subscriber
  events, ticks `SessionHost` every 200ms (worker-event drain + jobs/peers refresh
  → bus notifications), and cleans up on shutdown.
- Transport (`local.rs`): Unix domain socket `$DOT_CODE_HOME/run/dot-code.sock`
  (`0700` run dir, `0600` socket) on Unix; on non-Unix platforms, or when
  `DOT_CODE_DAEMON_TRANSPORT=tcp` is set, a TCP loopback listener on an ephemeral
  port is published in `run/daemon.endpoint` with a per-start UUID token in
  `run/daemon.token` (`0600`). TCP clients must present the token in
  `initialize.params.token`; missing/wrong tokens are rejected. All platform
  branches compile on every target.
- Single instance: `run/daemon.lock` (exclusive `fs2` lock) rejects a duplicate
  daemon for the same home; stale sockets/endpoints/tokens are cleaned on start.
- Lifecycle: `run/daemon.pid` records the daemon pid. CLI `dot-code daemon
  start|stop|restart|status [--json]|version [--json]` plus library helpers
  `client::start_daemon` / `stop_daemon` / `restart_daemon` (stop returns whether a
  daemon was stopped). Lifecycle operations are serialized across processes via
  `run/daemon.lifecycle.lock` (exclusive lock, wait up to 20s).
- Idle shutdown: the daemon exits when no client is connected and no hosted session
  has a running turn for `DOT_CODE_DAEMON_IDLE_SECS` (default 300; 0 disables).
- Graceful shutdown: once shutdown starts the listener stops accepting and
  in-flight turns get `DOT_CODE_DAEMON_SHUTDOWN_GRACE_SECS` (default 10s, clamped to
  300) to drain before the daemon exits.
- `src/server/client.rs`: blocking `Client` (`AppServerClient`) with `connect`,
  `connect_or_spawn*`, automatic handshake, typed `request`, `attach`, buffered
  `next_event`/`take_events`, and `shutdown`. `SharedClient` reconnects after a
  daemon restart.
- TCP local transport: `tests/transport_tcp.rs`.

### Remote WebSocket (`src/server/remote.rs`)

- `RemoteServer::start(bind, token, home, config, extra_dirs)` serves HTTP
  `/healthz` (JSON `status`, `name`, `version`, `protocolVersion`) and a WebSocket
  `/ws` endpoint on the same listener. Authentication is `Authorization: Bearer
  <token>` or `?token=<token>`; missing/wrong auth returns `401`, a plain HTTP
  request without an upgrade returns `426`. WebSocket framing, SHA-1
  `Sec-WebSocket-Accept` and base64 are implemented in-tree (no async runtime).
- `RemoteClient::connect(url, token)` implements the same `AppServerClient` surface
  and automatic handshake as the local client. `wss://` is rejected by the
  built-in client.
- CLI `dot-code daemon --listen ADDR [--token TOKEN]` starts the remote server;
  when `--token` is omitted a UUID token is generated and printed.
- TUI/CLI accept `--remote URL` / `--remote-token TOKEN` (or
  `DOT_CODE_REMOTE_URL` / `DOT_CODE_REMOTE_TOKEN`). Explicit remote mode fails
  loudly on connection/auth errors and never falls back to a local daemon or
  embedded server.
- Tests: `tests/remote.rs`.

## Frontend integration

- ACP (`src/acp.rs`): control commands go through the daemon client; each prompt
  opens its own connection so live `session/update` events stream while other ACP
  requests continue. The ACP server does not take session locks itself.
- CLI `exec` (`src/cli/mod.rs::run_exec`): explicit remote uses `RemoteClient` and
  fails loudly; otherwise it reuses an existing daemon, or starts an
  `EmbeddedServer` and runs the same `run_exec_via_daemon<C: AppServerClient>`
  path. Ctrl-C cancels through the `CancelTurn` RPC; `--timeout-secs` is enforced
  by a separate watchdog client.
- TUI (`src/tui/remote.rs`, `state`, `mod`): production `run()` always goes through
  the app-server: explicit remote (`--remote`/env) > local daemon (spawn if
  needed) > embedded fallback. `DOT_CODE_TUI_INPROCESS=1` forces the embedded
  server. All live reads go through RPC, including history, context, jobs/peers
  (with `read_ids`), usage stats, stats overlay and `/stats text` (`StatsScopes`);
  the TUI no longer reads session files directly.
- Desktop native extension (`desktop/ext/dot-code-native`) still drives the daemon
  with legacy `host.request` and relies on the handshake-free legacy compatibility.

## Known limitations / remaining work

- No TLS/`wss://` support: remote transport is plain WebSocket and should sit
  behind a TLS-terminating proxy for untrusted networks.
- No Windows named-pipe transport; non-Unix uses the token-protected TCP loopback
  fallback.
- Still synchronous threads + blocking sockets; no `tokio` migration. Each remote
  WebSocket connection uses a blocking reader thread.
- The desktop native extension has not been migrated to the Codex-style handshake
  or replaced with an external `RemoteServer` connection yet.
- Optional Cargo feature gate for server-only code is not implemented.

## Tests

- `tests/server_protocol.rs` — handshake gating (`-32002`), legacy
  `host.request` compatibility, schema surface/error codes, embedded multi-client
  Codex methods/events/pagination/read RPCs, overload (`-32001`), running-session
  idle unload protection + pending turn preservation.
- `tests/idle_grace_env.rs` — `DOT_CODE_SESSION_IDLE_GRACE_MS` override.
- `tests/transport_tcp.rs` — TCP loopback endpoint/token auth and cleanup.
- `tests/remote.rs` — `/healthz`, `401`/`426`, `wss://` rejection, Bearer/query
  token, remote shared sessions/events, explicit-remote CLI failure with no
  fallback, and remote exec success.
- `tests/daemon.rs` — Unix socket roundtrip/replay/lease/stale-socket/duplicate
  instance/auto-spawn/restart, CLI lifecycle status/version JSON, concurrent
  start/stop serialization.
