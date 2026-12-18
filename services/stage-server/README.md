# Stage server (`cs-stage-server`)

Service on the stage box: authoritative performance state, sole owner of the stage DB, show
snapshots, the loopback HTTP/WebSocket API for the kiosk stage view and the local admin (M2.7),
later the LAN API (M5). Owner: rust-engineer (realtime parts: realtime-engineer).

## Run

```sh
cargo run -p cs-stage-server -- services/stage-server/config.example.json
cargo run -p cs-stage-server -- --control-stdin <config.json>        # + stdin harness (dev/test)
cargo run -p cs-stage-server -- import <config.json> <repo-dir>       # band repository → stage DB
```

The server runs until SIGINT/SIGTERM (Ctrl-C on Windows), then closes the stage DB and exits 0;
the end of stdin does not stop it (except with `--control-stdin`). stderr always logs
`listening on 127.0.0.1:<port>`. Exit codes: 0 clean stop, 1 runtime error (stage DB, port in
use), 2 usage/config error.

Config (JSON, unknown keys refused at every level): `band_id` (required), `data_dir` (default
`data`, relative to the config file), `display_name` (default `Centerstage stage`, at most 64
characters), `foot_switch` (optional object: `enabled` default `true`, `device` absolute path of
one evdev node instead of discovery, `long_press_ms` default 600 (200–5000), `bounce_ms` default
50 (0–150)), `http` (optional object: `port` default `8710`, `0` = any free port; `web_root`
optional directory with the built stage view, relative to the config file, e.g.
`../../apps/stage-view/dist/web` after `npm run build -w @cs/stage-view`). There is no bind
address setting: the API binds `127.0.0.1` only (an `"address"` key is refused as unknown).

## Loopback API (M2.7)

Contract: [loopback-api.md](../../docs/architecture/contracts/loopback-api.md) (message types in
`crates/cs-protocol`). Summary:

- `127.0.0.1:<http.port>` only; every request must carry `Host: 127.0.0.1:<port>` or
  `localhost:<port>` (else `403`); a WebSocket upgrade with an `Origin` must name
  `http://127.0.0.1:<port>` or `http://localhost:<port>` (no `Origin` is allowed). `TCP_NODELAY`
  on every socket.
- `GET /api/v1/status` (`LoopbackState`), `GET /api/v1/shows` (`[{id, name, set_count}]`, sorted
  by name), `GET /api/v1/snapshots/{id}` (the verified snapshot file, immutable cache header;
  `400` unless 64 lowercase hex, `404` unknown), `GET /api/v1/assets/{hash}` (asset bytes, see
  below). HTTP is read-only (other methods `405`).
- `GET /api/v1/assets/{hash}` (M2.9): `400` unless 64 lowercase hex (checked before anything
  else; no path is built from anything but a valid hash); `404` if the stage DB has no asset
  record of the configured band with that hash, or the record exists but the bytes are not
  stored (e.g. a DB imported before M2.9: import again); the file is then verified (size from
  the record + SHA-256) – `500` if it fails. `200`: `Content-Type` = the record's MIME type,
  `Content-Length`, `Cache-Control: public, max-age=31536000, immutable`,
  `X-Content-Type-Options: nosniff`. The body is streamed in 64 KiB chunks from the verified,
  still open file (≈ 256 KiB buffered per request, a 50 MiB PDF is never held in memory) and
  hashed again while streaming; the last chunk is held back until that hash matches, so a file
  changed after verification aborts the connection instead of completing a response. Each
  request reads the file twice (verify, then stream); browsers cache it (immutable). No range
  requests.
- Static files from `http.web_root`: `/` → `index.html`; `/admin` → `admin.html` if present,
  else `index.html`; other paths → that file. Segments that are empty, `.`/`..`, start with a dot
  or contain `\`, `:` or NUL answer `404`; the resolved file must stay inside the web root. No
  `web_root` → `404` with a hint.
- WebSocket `/ws`: `hello` → `welcome` + `state`; `command` (the `cs-live` command JSON) →
  `result` to the requester, then `state` to every client if the state changed; `load_show` →
  `load_result` (+ `state`); `ping` → `pong`; `resync` → `state` (to the requester). Before
  `hello` only `error not_ready`; one `command`/`load_show` in flight per connection (`error
  busy`); messages ≤ 16 KiB; server ping every 5 s, closed after 15 s silence.

Threads: one **writer** thread owns `StageServer` (all state changes, SQLite commits, replies
and broadcasts, in order); a 2-worker Tokio runtime runs axum and one task per connection;
the stdin harness, foot-switch pump and Linux device scan send work through a `Handle`. A client
whose outbound queue (64 messages) is full is disconnected (it reconnects and resyncs).

## Import (interim until the M4 Git sync)

`cs-stage-server import <config.json> <repo-dir>` reads a `cs-repo v1` band repository and writes
it into the stage DB in one transaction (`cs-store` `save_library`: validated, integrity
checked). Refused (exit 3, nothing written) if the repository belongs to another band, is not a
band repository, has write blockers (newer format, damaged or skipped records) or unresolved
`_conflicts`, or the persisted live session is `prepared`/`live`/`paused`. Exit 1: stage DB
or asset store I/O error; exit 2: usage/config. Records are inserted/updated, never deleted. A
running server is not locked out – stop it or keep it idle while importing; never run two
imports at once.

Asset bytes (M2.9): every asset with an asset record is copied to `<data_dir>/assets/<sha256>`.
The repository reader already refuses a missing asset file or a hash/size mismatch (exit 3,
nothing written); the copy is hashed again while written and must match too (exit 3 if the
repository changed meanwhile). Order: all copies staged as fsynced temp files → renamed into
place → library committed in one transaction; a refusal or failure before the commit removes
the temps and the files this import added. A stored file that verifies is skipped; one that
does not is replaced by the verified copy ("repaired"). Limit: 50 MiB per asset (the band
repository limit; larger files are refused by the reader). The summary line reports
`asset files: <n> copied, <n> already present, <n> repaired`.

Since M3.2a the import and the asset store are the shared application layer `cs-app`
(`crates/cs-app`, also used by the desktop); `src/import.rs` keeps only the band and
live-session checks and the exit codes. Further limits from `cs-app`: the record files of one
repository (everything outside `assets/` and `.git/`) may total at most 128 MiB (exit 3);
refusal messages list at most 20 blockers or conflicted records, then "and N more".

## Foot switch (M2.6, Linux only)

The USB foot switch (HID keyboard, `PageDown` = next, `PageUp` = previous) is read from evdev
(`src/input/`): short press = page (on release), long press ≥ 600 ms = song (while held).
Every second `/proc/bus/input/devices` is scanned for devices reporting `KEY_PAGEUP` and
`KEY_PAGEDOWN` (any keyboard matches; set `foot_switch.device` to restrict); unplugged devices
are reopened when they return. The service account needs read access to `/dev/input/event*`
(group `input`). Each gesture is applied as a local command, persisted, and logged to stderr
with the input-to-ack time. Attach/detach is reported to the writer: `foot_switch.attached` in
the loopback state is `true` while at least one device is open, and the kiosk then ignores the
pedal keys it receives itself (ADR-0008). On other platforms the reader is compiled out
(`attached` stays `false`).

Data directory:

- `stage.sqlite3` – `cs-store` database (band library + device-local `live_session`); this
  process is its only writer.
- `snapshots/<snapshot_id>.json` – show snapshots (`cs-snapshot v1`), written atomically,
  verified (hash + file-name ID) on every read.
- `assets/<sha256>` – asset bytes (PDFs, images), content-addressed, no extension (the MIME type
  and size are in the stage DB). Written only by `import`, atomically (temp `.<hash>.<pid>-<n>.cs-tmp`
  + fsync + rename + directory fsync on Unix; stale temps removed by the next import), verified
  on every read, never modified or deleted by the server.

## Control channel (dev/test harness only, `--control-stdin`)

Line-delimited JSON on stdin, one response line per request on stdout, written after the
result is persisted (see `src/control.rs`). The first line is `{"event":"ready","http_port":…}`;
the end of stdin stops the server. Used by the kill test; do not build on it.

```json
{"op":"status"}
{"op":"load_show","show_id":"<uuid>"}
{"op":"local","action":"next_page"}
{"op":"command","command":{"command_id":"<uuid>","session_id":"<uuid>","expected_revision":3,"action":"next_page"}}
```

## Restore on start

- Persisted session with a valid snapshot → exactly the persisted state (phase, position,
  blackout, revision, dedup memory); never advanced.
- Snapshot file missing/corrupt/wrong ID, or state not restorable → `Idle`, no show, a recorded
  `recovery` reason (ready line, `status`, stderr `WARN`); the stored session is left untouched
  until the operator loads a show. No crash, no invented position.
- No session yet → new session ID, persisted immediately.
