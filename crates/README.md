# Rust crates

Shared Rust code: domain model, persistence (SQLite), sync (deterministic serialization, Git transport), realtime protocol.

Owner: Rust engineer, Sync engineer, Realtime engineer (per crate).

| Crate | Status |
| --- | --- |
| `cs-domain` | M1.2: entities, IDs, keys, validation, fit check, personal-content resolution, integrity; feature `json-schema` (M1.3) |
| `cs-store` | M1.4/M2.3: SQLite layer – schema v6 (v2: device-local `live_session`; v3: edit journal; v4: draft position hint; v5: device-local `local_snapshots` for the desktop teleprompter; v6: device-local `personal_drafts` and `local_personal_layers`, M3.9a) (STRICT, composite band FKs), migrations, single writer, band-scoped repositories, device-local drafts/accounts, backup, quick_check; M3.2a: `count_records`, `arrangement_counts` (SQL counts) |
| `cs-repo-format` | M1.5: `cs-repo v1` band repository files – canonical JSON export, atomic writer, safe import with issue classes, golden files (66 tests) |
| `cs-backup` | M1.7: `cs-backup v1` bundle (deterministic tar + checksums of the cs-repo file set), verified safe restore (21 tests) |
| `cs-legacy-sample` | M1.9: dev-only CLI – local sample DB/repo from a copy of the legacy DB into git-ignored `legacy/` (13 tests) |
| `cs-input` | M2.6: pure pedal gesture recognizer (short/long press, debounce, reset), shared vectors with the TS port |
| `cs-protocol` | M2.7: `cs-live-proto v1` message types (loopback profile), parse/error mapping; no runtime deps, builds for wasm32 |
| `cs-live` | M2.1: pure navigation state machine per ADR-0006/0012, builds for wasm32 (33 tests incl. property tests) |
| `cs-snapshot` | M2.2: immutable show snapshot with content-hash id, per-member personal layer, cs-live plan; wasm32 (13 tests) |
| `cs-host` | M4.3: Git host client – Gitea probe, browser sign-in (PKCE, loopback), tokens in the OS credential store with single-flight refresh, private repo, branch protection, collaborators (GitHub later) |
| `cs-sync` | M4.2a: Git transport for band libraries (git2, vendored libgit2/OpenSSL): working copy, deterministic commits of the canonical export, quarantined fetch, fast-forward push with rewrite detection, ADR-0011 barriers, sync state file |
| `cs-app` | M3.2a: application layer shared by stage server and desktop – asset byte store (atomic write, verified streaming), band repository import (prepare/commit, staging, rollback, repair, 128 MiB record budget), desktop library queries; M3.3–M3.7: pages, imports, sets/shows, PDFs, canvas, ChordPro export, standalone teleprompter (native `cs-live`); M3.9a: members, personal content, member views (no Tauri/axum/tokio) |
| `cs-schema-export` | M1.3: writes/checks `packages/contracts/schema/*.schema.json`; schema-vs-serde tests |

Further crates (`cs-sync`) follow
the backlog (ADR-0005).
