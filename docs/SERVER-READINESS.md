# Server readiness

This document records the boundary and protocol foundation added before turning Dot Code into a
local session server/daemon (so desktop, TUI, CLI and ACP clients can attach to the same live
session). It is a design + status note, not a shipped transport yet.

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

## Ownership / lease contract (decide before the transport ships)

- One process/host owns a session at a time: the existing `host::Session` `.lock` stays the
  cross-process authority; inside the host, `SessionHost.controllers` is the single owner.
- A session has one active controller/turn writer; attached clients are subscribers. The
  transport must designate one writer/controller lease (or allow all clients to issue commands
  through the host, with the host serializing them). Read-only attaches are always safe.
- Attach flow: client sends `AttachRequest` with last processed `cursor`; host returns snapshot
  + replay (if cursor is inside the replay window) + a live receiver for envelopes `> cursor`.
  If `truncated`, the client resets local state from the snapshot and continues from `cursor`.
- Reconnect: replay from the last cursor; if evicted, send a fresh snapshot. External edits to
  `transcript.json`/sidecars are out-of-band and should trigger a snapshot refresh/notice on the
  next poll or file watcher.
- Session lifecycle: daemon idle policy, close/detach vs delete, and crash/restart recovery are
  still open; files remain the source of truth.

## Transport plan

1. Keep `core` synchronous: run session actors/controllers and worker subprocesses on blocking
   threads; the transport only handles async I/O and bridges channels.
2. First transport: local Unix domain socket (Windows named pipe via `interprocess`) with
   newline-delimited JSON-RPC 2.0 (`tokio`, `tokio-util` framing, `serde_json`). Bind only under
   `$DOT_CODE_HOME/run/` with `0600`; single-instance lock; auto-spawn daemon on first connect;
   stale socket cleanup; log with `tracing`.
3. Protocol surface: attach/detach + session CRUD/settings, submit turn/cancel/steer/queue,
   context ops, jobs/peers/stats/models, and the event subscription (one writer + observers).
   Reuse `app::protocol` types; ACP stdio becomes a thin binding over the same host commands.
4. Gate server-only dependencies behind a Cargo feature (e.g. `server`), continuing the
   `tui` feature split so ordinary CLI/desktop builds stay light.

## Remaining work before a daemon ships

- [ ] Add client identity + writer lease fields to `AttachRequest`/host commands (or document
      host-serialized commands as the chosen policy).
- [ ] Define the JSON-RPC method/envelope framing and error model over `app::protocol`.
- [ ] Implement the local transport/daemon process and client library; add auto-spawn/lock/socket
      lifecycle tests.
- [ ] Wire `SessionHost::drain_worker_events` into the daemon loop and add job/peer periodic
      refresh notifications on the bus.
- [ ] Migrate TUI/ACP/CLI from in-process handling to the client (can be incremental; they
      already call the same app layer).
