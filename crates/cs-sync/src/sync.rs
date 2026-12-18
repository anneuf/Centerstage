//! Transport-independent sync steps: fetch with rewrite detection and barriers, fast-forward
//! push, bounded retry, clone.

use std::path::Path;

use cs_domain::id::BandId;

use crate::inspect::Inspection;
use crate::repo::FETCHED_REF;
use crate::{CommitId, LibraryRepo, RemoteUrl, SyncError, Transport};

/// Result of [`fetch`].
#[derive(Debug, Clone)]
pub struct FetchOutcome {
    /// The accepted remote head before this fetch.
    pub previous: Option<CommitId>,
    /// The remote head now (`None`: the remote has no `main` yet).
    pub remote_head: Option<CommitId>,
    /// The new remote head's content after the barriers; `None` when the head did not change
    /// (or the remote is empty). Merge only if [`Inspection::is_writable`]; otherwise the
    /// library is read-only for this app (ADR-0011).
    pub inspection: Option<Inspection>,
}

impl FetchOutcome {
    /// Whether the remote head changed.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.previous != self.remote_head
    }
}

/// Fetches the remote branch and accepts its head if it is safe:
///
/// 1. the transport downloads into the quarantine ref (nothing else changes);
/// 2. **remote-rewrite detection**: the new head must be the last seen remote head or descend
///    from it, else [`SyncError::RemoteRewritten`] (also when the branch was deleted);
/// 3. a changed head passes the barriers ([`LibraryRepo::inspect`]); fatal content →
///    [`SyncError::RemoteContentRejected`] / [`SyncError::RemoteTooLarge`];
/// 4. only then the tracking ref and the state file record the new head.
///
/// On any error nothing but objects and the quarantine ref changed; repeating is safe.
pub fn fetch(transport: &dyn Transport, repo: &LibraryRepo) -> Result<FetchOutcome, SyncError> {
    fetch_limited(transport, repo, None)
}

/// [`fetch`] with a download limit: more than `max_bytes` received →
/// [`SyncError::DownloadTooLarge`] (`None`: the transport's default limit).
pub fn fetch_limited(
    transport: &dyn Transport,
    repo: &LibraryRepo,
    max_bytes: Option<u64>,
) -> Result<FetchOutcome, SyncError> {
    let previous = repo.last_seen_remote()?;
    let fetched = match max_bytes {
        Some(max) => transport.fetch_limited(repo, max)?,
        None => transport.fetch(repo)?,
    };
    check_descends(repo, previous.as_ref(), fetched.as_ref())?;
    let inspection = match &fetched {
        Some(head) if Some(head) != previous.as_ref() => Some(repo.inspect(head)?),
        _ => None,
    };
    repo.accept_remote(fetched.as_ref())?;
    repo.delete_ref(FETCHED_REF)?;
    Ok(FetchOutcome {
        previous,
        remote_head: fetched,
        inspection,
    })
}

fn check_descends(
    repo: &LibraryRepo,
    last_seen: Option<&CommitId>,
    remote: Option<&CommitId>,
) -> Result<(), SyncError> {
    let Some(ls) = last_seen else {
        return Ok(());
    };
    let ok = match remote {
        None => false,
        Some(r) => repo.is_ancestor(ls, r)?,
    };
    if ok {
        Ok(())
    } else {
        Err(SyncError::RemoteRewritten {
            last_seen: ls.clone(),
            remote: remote.cloned(),
        })
    }
}

/// Result of [`push`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// No local commit yet.
    NothingToPush,
    /// The local head is the accepted remote head already.
    UpToDate(CommitId),
    /// The remote branch now points to this commit.
    Pushed(CommitId),
}

/// Pushes the local head, fast-forward only. Refuses with [`SyncError::NeedsMerge`] when the
/// local head does not contain the last seen remote head, and passes the transport's
/// [`SyncError::NonFastForward`] (push race) and [`SyncError::RemoteRewritten`] through. On
/// success the pushed commit becomes the accepted remote head.
///
/// Interrupted pushes are safe to repeat: if the objects (or even the ref update) reached the
/// remote before the interruption, the next push sends only what is missing, or nothing.
pub fn push(transport: &dyn Transport, repo: &LibraryRepo) -> Result<PushOutcome, SyncError> {
    let Some(local) = repo.local_head()? else {
        return Ok(PushOutcome::NothingToPush);
    };
    let last_seen = repo.last_seen_remote()?;
    if let Some(ls) = &last_seen {
        if *ls == local {
            return Ok(PushOutcome::UpToDate(local));
        }
        if !repo.is_ancestor(ls, &local)? {
            return Err(SyncError::NeedsMerge {
                local,
                last_seen: ls.clone(),
            });
        }
    }
    transport.push(repo, &local, last_seen.as_ref())?;
    repo.accept_remote(Some(&local))?;
    Ok(PushOutcome::Pushed(local))
}

/// Pushes with a bounded retry for push races (ADR-0011: "push fast-forward with bounded
/// retry"). On [`SyncError::NonFastForward`] or [`SyncError::NeedsMerge`] it fetches and calls
/// `merge` (the caller's record merge, M4.2b), which must leave a local head that contains the
/// fetched remote head; then it pushes again. After `max_attempts` pushes it returns
/// [`SyncError::RetryExhausted`] – the local commit stays and the next sync continues.
/// Every other error ends the loop at once.
pub fn push_with_retry(
    transport: &dyn Transport,
    repo: &LibraryRepo,
    max_attempts: u32,
    merge: &mut dyn FnMut(&LibraryRepo, &FetchOutcome) -> Result<(), SyncError>,
) -> Result<PushOutcome, SyncError> {
    let max_attempts = max_attempts.max(1);
    for attempt in 1..=max_attempts {
        match push(transport, repo) {
            Err(SyncError::NonFastForward | SyncError::NeedsMerge { .. }) => {
                if attempt == max_attempts {
                    break;
                }
                let fetched = fetch(transport, repo)?;
                merge(repo, &fetched)?;
            }
            other => return other,
        }
    }
    Err(SyncError::RetryExhausted {
        attempts: max_attempts,
    })
}

/// Creates the working copy for `band_id` in `dir` and fetches the band library. If the
/// remote has content (checked by the barriers), the local branch starts at the remote head;
/// the caller then materializes the files (M4.2b). An empty remote gives an empty clone (the
/// leader's first upload).
///
/// Interrupted after the init: open the directory with [`LibraryRepo::open`] and call
/// [`fetch`] again (then [`LibraryRepo::set_local_head`] from `None`).
pub fn clone_library(
    transport: &dyn Transport,
    remote: &RemoteUrl,
    dir: &Path,
    band_id: BandId,
) -> Result<(LibraryRepo, FetchOutcome), SyncError> {
    let repo = LibraryRepo::init(dir, remote, band_id)?;
    let fetched = fetch(transport, &repo)?;
    if let Some(head) = &fetched.remote_head {
        repo.set_local_head(None, head)?;
    }
    Ok((repo, fetched))
}
