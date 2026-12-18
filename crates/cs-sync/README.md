# cs-sync

Band library sync (ADR-0011, ADR-0019): **transport** (M4.2a), **record merge, staging
validation, publishing, outbox clearing, sync lock and crash recovery** (M4.2b) and **batched
asset upload and the asset hash cache** (M4.2c). Git (libgit2
via `git2`) is used as an object store, a compare-and-swap ref database and a transport only.
It never does a checkout, index, merge or reset. Commits are built in memory from
`ExportFiles`; the merge happens on the record files in the app. Since M4.2b the working
directory is not written at all: the local database is the materialized state.

Owner: sync-engineer. Full API: rustdoc (`cargo doc -p cs-sync --open`).

## API

| Item | Purpose |
| --- | --- |
| `LibraryRepo::init(dir, &RemoteUrl, band_id)` / `open(dir, RemotePolicy)` | the working copy (one per band, app data dir). `init` uses no templates (so no hooks) and sets `core.autocrlf=false`, `core.longpaths=true` and `gc.auto=0`. The remote address is stored without credentials |
| `commit_export(&ExportFiles, &dyn AssetSource, &CommitMeta)` | local commit of the full export. The tree is the export's text files, its assets and every asset already in the local head (asset files are never deleted). Asset bytes are checked against hash and size. Returns `Created`/`Unchanged` (no commit if the tree is equal). `CommitMeta::merge_parent` makes a merge commit (M4.2b) |
| `commit_assets(&[AssetFile], …)` | local commit of the local head's tree plus assets |
| `push_batched(t, repo, &UploadOptions, identity, time)` | push with asset batches under a byte budget (M4.2c, below); used by `sync_once` |
| `asset_hashes_computed()` | SHA-256 computations of asset blobs by this handle (cache misses; diagnostics) |
| `local_head`, `tracking_head`, `last_seen_remote`, `is_ancestor`, `merge_base`, `set_local_head(expected, new)` | refs (compare-and-swap) and ancestry |
| `inspect(commit) -> Inspection` | fetch barriers (below), giving a `cs_repo_format::ImportOutcome` |
| `Transport` (trait) / `Git2Transport` | `remote_head`, `fetch` (into the quarantine ref `refs/cs-sync/fetched/main` only) and `push` (fast-forward only, with a negotiation check). Options: `with_credentials`, `with_cancel_flag`, `with_progress`, `pin_certificate` (dev builds only) |
| `fetch(&dyn Transport, &repo) -> FetchOutcome` | download → rewrite check → barriers → accept (tracking ref + state file). `inspection` is set when the head changed |
| `push(&dyn Transport, &repo) -> PushOutcome` | `NothingToPush` / `UpToDate` / `Pushed`. Returns `NeedsMerge` if the local head does not contain the last seen remote head |
| `push_with_retry(t, repo, max, &mut merge)` | on `NonFastForward`/`NeedsMerge`: fetch → caller's `merge` → push again; `RetryExhausted` after `max` attempts (the local commit is kept) |
| `clone_library(t, &remote, dir, band_id)` | init + fetch. The local branch starts at the remote head (materialization is M4.2b) |
| `RemoteUrl::parse(s, RemotePolicy)`, `CredentialSource`, `HttpsCredentials`, `SecretToken` | addresses and tokens (below) |
| `SyncState` (`.git/centerstage-sync.json`) | band ID and last seen remote head. Written atomically (temp → fsync → rename → dir fsync on Unix); unknown fields are preserved |
| `SyncError` | typed errors; see the table below |

### M4.2b: one sync (`sync_once`)

| Item | Purpose |
| --- | --- |
| `sync_once(repo, Option<&dyn Transport>, &dyn LocalLibrary, SyncOptions) -> SyncReport` | lock → local step (export DB → commit; completes an interrupted sync) → fetch → merge → staging validation → deletion guard → commit → publish → push (bounded retry) → clear the outbox. `None` transport: local step only |
| `LocalLibrary` (trait) | the app DB: `snapshot` (records + highest outbox `seq`, one read transaction), `publish(expected, library, info)` (one transaction; `LocalError::Changed` if the DB no longer equals `expected`; deletions to the trash; never writes the outbox), `clear_outbox(seq)`, asset read/check/store. Implemented by `cs_app::sync::StoreLibrary` (`Library::sync_band`) |
| `SyncOptions` | identity, clock, `max_push_attempts` (3), `DeletionGuard` (10 items / 25 % / min 3), `review: Option<&ReviewDecision>`, `on_step` hook (called after every durable `Step`; an error ends the sync there), `upload_budget_bytes` (40 MiB), `on_upload` (`UploadProgress`: assets and bytes done/total, budget in effect) |
| `SyncOutcome` | `LocalOnly`, `UpToDate`, `Pushed`, `NeedsReview(DeletionReview)` (nothing committed or published), `ReadOnly { blockers }` (remote not writable) |
| `SyncReport` | outcome, head, commits created, `published`, `conflicts` (`NewConflict`: file + `_conflicts` entry), `outbox_cleared_up_to` |
| `merge::merge_record`, `dataset::{merge_files, stage}` | record merge and staging (below) |
| `SyncLock` / `LibraryRepo::try_lock` | per-band OS file lock `.git/centerstage-sync.lock`; `SyncError::Busy`. Once taken, libgit2 `*.lock` files left by a killed sync (`.git/*.lock`, `refs/**`, `logs/**`) are removed, else that ref could never be updated again |
| `SyncState::materialized` / `export_point` | crash recovery and outbox clearing (below) |

## Decisions

- **Refs:** `refs/heads/main` holds the local history. `refs/remotes/origin/main` and the state
  file hold the accepted remote head. `refs/cs-sync/fetched/main` is the quarantine ref for
  fetches. Fetched content is adopted only after the rewrite check and the barriers.
- **Remote-rewrite detection (T20):** a fetch or push fails with `RemoteRewritten` (both commit
  IDs) when the remote branch does not descend from the last seen head. This covers a deleted
  branch, a reset and a force push of unrelated history. Nothing is adopted or overwritten.
  Pushes run the same check in libgit2's push negotiation, before any upload.
- **Push race:** `NonFastForward` is detected locally in the negotiation or from the server's
  ref status. The caller fetches, merges and retries (bounded).
- **Repeatable after interruption:** fetch only writes objects and the quarantine ref. A push is
  fast-forward only, so a push whose objects (or even its ref update) already reached the host
  sends only what is missing.
- **Commit identity (ADR-0019 §2.2):** the member's display name (`<`, `>` and control
  characters removed) and `<member-id>@members.centerstage.invalid`. The time comes from the
  caller and the offset is always UTC, so equal inputs give equal commit IDs.
- **Credentials:** the caller supplies them through `CredentialSource` when the host asks. They
  are used only for the remote's own scheme and host (a redirect or a `url.*.insteadOf` rewrite
  gets no token), at most once per operation. They are never put in URLs or config, and never
  read from the user's Git config, credential helpers or the environment. Remote URLs with user
  info, query or fragment are refused. `RemoteUrlRewritten` is returned if any Git config level
  rewrites the address. Redirects are off. libgit2 messages pass `redact()`.
- **TLS:** verified by libgit2 against the system trust store: WinHTTP on Windows,
  SecureTransport on macOS, and vendored OpenSSL with the system CA bundle (`openssl-probe`) on
  Linux. Self-signed servers are refused. **The only exception is
  `Git2Transport::pin_certificate(authority, sha256)`**, which accepts one host's leaf
  certificate by the SHA-256 of its DER bytes, for the self-signed development Gitea (M4.1
  V12). It is refused in release builds (`cfg!(debug_assertions)`) and applies only to that
  host. A dev CA in the dev machines' trust stores would make it unnecessary (M4.1 proposal
  14). `http://` is accepted only in debug builds, and only with
  `RemotePolicy::allow_plain_http`.
- **Auth failures on WinHTTP:** git2 reports a refused token as "failed to parse supported auth
  schemes", not as HTTP 401 (M4.1). If credentials were sent and the operation failed before
  any transfer without a specific reason, the error is `AuthenticationMaybeFailed`. The caller
  confirms with `GET /api/v1/user`: 401 → refresh → sign in again.
- **Barriers on fetch (ADR-0011, T5):** only `100644`/`100755` blobs and trees are read.
  Symlinks and submodules are reported and not read. Unsafe names are reported and not read:
  `..`, `.git` and `git~1`, Windows device names (`CON`, `com1.json`, …), reserved
  characters, and trailing dots or spaces. Folders outside the layout are not descended. Blob
  sizes are checked from the object header before loading. There are limits of 200 000
  entries and 256 MiB of record files (`RemoteTooLarge`). Layout, ID/file-name, record,
  integrity and format-version rules come from `cs_repo_format::import_files`, the same reader
  the folder import uses. Assets are hash-verified here one at a time, so memory is bounded by
  one asset. Fatal content (`RemoteContentRejected`), such as no manifest or another band, is
  not adopted. A head with blocking issues is accepted as the remote's real history, but
  `Inspection::is_writable()` is false: the caller must not merge or commit on top of it (the
  library is read-only).
- **Windows path length:** libgit2 refuses a repository whose `.git` path plus 92 characters is
  over 260, on init and on open, whatever `core.longpaths` says. So the working copy path is
  limited to about 162 characters. The app's path is about 110.

- **Record merge (M4.2b):** three-way per record file by JSON field (base = merge base,
  local = the DB's export, remote = the fetched head after the barriers); nested objects merge
  key by key; other arrays and scalars are single values. Competing values: the local value
  stays active and a `_conflicts` entry (`path` like `bpm` or `entries/<id>/note`, `kind`
  `value` / `delete-edit` / `order`, `base`/`local`/`remote` when present, both commit IDs)
  is added; `_conflicts` merges as a set (resolved stays resolved). Delete vs edit of a record
  keeps the edit with a `delete-edit` conflict.
- **ID-keyed lists:** `set.entries`, `show.sets` and `arrangement.page_ids` merge by element
  ID: both sides' insertions (anchored after their predecessor) and removals merge, a move by
  one side moves, element fields merge like records; competing moves of the same element keep
  the local order with one `order` conflict for the list; an element removed on one side and
  changed on the other stays (`delete-edit`).
- **Staging validation:** the merged files go through `cs_repo_format::import_files`
  (layout, records, domain validation, integrity). Repairs, never dropping data: a reference
  to a record one side deleted restores that record (`delete-edit`); a page no arrangement
  lists is listed again where a side had it (`order`); a record whose field merge is invalid
  stays as the local (else remote) version as a whole (`value`). Anything else:
  `SyncError::MergeInvalid`, nothing committed or published. A delete-edit restores only what
  the kept record needs (e.g. an edited song keeps its default arrangement and its pages; its
  other, unedited arrangements stay deleted and go to the trash).
- **Order and crash recovery:** commit → publish → record the commit as `materialized` in the
  state file. If the local branch is ahead of `materialized` at the start, the previous sync
  stopped between commit and publish: the local step merges the DB (local) with the branch
  head (remote) over `materialized` (base) and publishes. Edits made meanwhile are the local
  side, so they are never overwritten. Preserved fields (`_conflicts`, newer apps' fields) and
  manifest values for the DB export come from the materialized commit.
- **Never overwriting local edits:** `publish` is refused if the DB changed since the snapshot
  the merge was made from; the sync merges again (3 rounds, then `SyncError::LocalBusy`; the
  next sync completes it).
- **Outbox (ADR-0017/0019 §4.2):** each local commit records an export point (commit, highest
  outbox `seq` of its snapshot); once the accepted remote head contains it, the outbox is
  cleared up to that `seq`. Publishing never writes the outbox.
- **Deletion guard (Q7):** before committing a merge, records the merge would remove from the
  DB are counted: more than 10 songs, sets or shows, or more than 25 % (and at least 3) of the
  members, songs, sets or shows → `NeedsReview`, nothing committed or published. Parts of
  songs (arrangements, pages, personal content) do not count towards the percentage. A
  `ReviewDecision` for that remote head applies the removals (to the trash) or keeps ours
  (records removed remotely and unchanged locally are kept and pushed back).
- **Assets:** a merge commit keeps the asset files of both parents; assets the published
  library needs are copied verified from the commit into the app's asset store first.

### M4.2c: batched asset upload and the asset hash cache

- **Batches (ADR-0019 §2.2):** if the asset files a push would add exceed the budget, they are
  pushed first in **asset batch commits** (`refs/cs-sync/upload/main`, not on the local
  branch), each at most the budget, in file-name order. The last push carries the records plus
  the remaining assets that fit the budget. An asset larger than the budget goes alone.
- **Every pushed state is readable:** a batch commit's parent is the remote head and its tree
  is the remote head's tree plus the batch's files, so other members see "unchanged plus
  orphan asset files" (harmless). The first batch to an empty remote is a root commit with
  the manifest, band record and Git files: a valid library without songs. Chosen over making
  fetch accept manifest-less states, which would weaken the `ManifestMissing` barrier for every
  fetch. Tested by cloning the host after every accepted push.
- **Records last, no record merge:** after the batches, the local head and the remote head are
  joined by an asset-only merge commit (tree = local head plus the remote's asset files);
  the materialized commit moves with it (same records), nothing is published.
- **Resume:** each pushed batch becomes the accepted remote head at once. A fetched remote
  head that only adds asset files (single-parent commits changing only `assets/`, from a
  commit the local head contains or from such a root commit) is joined the same way by
  `sync_once` instead of a record merge. Pending assets are computed against the remote head,
  so nothing is sent twice.
- **HTTP 413 (`ServerRefusedSize`):** the budget is halved below the refused size and the rest
  is planned again; a refused batch of one asset → `AssetTooLargeForServer { path,
  size_bytes }`. Assets above the budget are not refused up front: the per-asset limit
  (50 MiB) is above the default budget (40 MiB) and hosts may accept more (V11: 120 MiB), so
  only the host decides. A records-only push that is refused stays `ServerRefusedSize`.
- **Asset hash cache:** `.git/centerstage-asset-hashes` (`<blob id> <sha256>` lines, sorted,
  atomic write) remembers the SHA-256 of every asset blob hashed or written from verified
  bytes. A blob ID is the SHA-1 of the content, so the SHA-256 never changes: inspections
  (several per sync) and commits hash each blob once per working copy. A damaged file is
  ignored (hashes are computed again); a failed write never fails an operation.

## Errors the caller maps to UI states (ADR-0019 §4.3)

`Network` → offline · `AuthenticationRequired` / `AuthenticationFailed` /
`AuthenticationMaybeFailed` (after an API check) → sign in again · `AccessDenied` (Gitea answers
404) → access removed · `ServerRefusedSize` / `AssetTooLargeForServer` (names the file) →
server limit · `RemoteRewritten` → unexpected
change · `RemoteContentRejected` / `RemoteTooLarge` / a non-writable `Inspection` → unreadable
change or newer format · `NonFastForward` / `NeedsMerge` → internal (retry) · `Cancelled` ·
`Busy` → sync already running · `MergeInvalid` → unreadable change · `LocalBusy` → retry
later · `Local` → diagnostics.

## Tests

`cargo test -p cs-sync`. The tests use local bare repositories only and synthetic data
(`tests/fixtures/repos/small`).

- Unit tests: URL policy, credential decision, redaction, error mapping, identity, state file,
  unsafe names, certificate pin.
- `tests/sync_flow.rs`: round trip, deterministic commits, assets never removed, push race with
  retry, bounded retry, interrupted fetch, interrupted push (three cases), remote rewrite, push
  without merge, foreign directories, `insteadOf` refusal, planted hooks never run, CRLF and
  attributes, Windows path limit.
- `tests/record_sync.rs` (M4.2b, in-memory `LocalLibrary`): two and three devices converge,
  same-field conflict kept with all versions, set entries and page lists merged by ID,
  delete vs edit, deletion guard (stop, apply, keep ours), outbox cleared only for pushed
  edits, an edit racing the publish, sync lock, interruption after every durable step (9
  points) with an edit in between.
- `cs-app/tests/sync.rs` (real library DB): two desktops converge, an incoming deletion lands
  in the trash and its restore synchronizes, a child process creating songs and syncing is
  killed at six moments and every acknowledged song survives and converges.
- `tests/upload.rs` (M4.2c, simulated host with a per-push size limit): first upload and a
  later sync in batches with a member clone after every accepted push, each asset sent once,
  progress; 413 → smaller batches, a single oversized asset → typed error, then success after
  the limit is raised; interruption before and after every push (batches and records) with
  an edit in between resumes without re-sending; hash cache (each blob hashed once, persisted,
  damaged file ignored).
- `tests/barriers.rs`: hostile raw trees (names, modes, foreign files), damaged records and
  assets, size mismatch and missing asset, other band and missing manifest.
