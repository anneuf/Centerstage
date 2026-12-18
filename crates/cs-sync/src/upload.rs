//! Batched asset upload (ADR-0019 §2.2, M4.2c).
//!
//! A whole push is one HTTP request, and the reverse proxy in front of a Git host usually
//! limits the request body. So when the asset files a push would add exceed a byte budget
//! (default 40 MiB), [`push_batched`] uploads them first, in **asset batch commits** of at most
//! the budget, and pushes the commit with the records last.
//!
//! # Every pushed state is readable
//!
//! A batch commit's parent is the remote head and its tree is the remote head's tree plus the
//! batch's asset files: other members fetch "nothing changed, plus asset files without
//! records" (orphan asset files are reported and harmless). On an empty remote (first upload)
//! the first batch is a root commit with the manifest, the band record and the Git files: a
//! valid band library without songs. So a fetch never fails on an intermediate state
//! (`ManifestMissing` would). The alternative – teaching fetch to accept manifest-less
//! asset-only states – was rejected: it would weaken the barrier that refuses a remote without
//! a manifest, for every fetch, to serve a state only this function creates.
//!
//! # Records last
//!
//! The batch commits are not on the local branch. After the last batch, the local head is
//! joined with the remote head by an asset-only merge commit (tree = local head's tree, no
//! record merge: [`LibraryRepo::absorb_asset_commits`]), which is pushed as an ordinary
//! fast-forward and carries only the records (the asset blobs are on the host already).
//!
//! # Resume, refusal, progress
//!
//! - Each pushed batch is accepted as the remote head at once (state file). After an
//!   interruption the next sync sees a remote head that adds only assets and absorbs it the
//!   same way ([`crate::sync_once`]); the pending assets are computed against the remote head,
//!   so pushed batches are never sent again.
//! - [`SyncError::ServerRefusedSize`] (HTTP 413) → the budget is halved below the refused size
//!   and the remaining assets are planned again. A batch of a single asset that is refused →
//!   [`SyncError::AssetTooLargeForServer`]. An asset larger than the budget is **not** refused
//!   up front: it is sent alone (the per-asset limit of 50 MiB is above the default budget,
//!   and V11 measured hosts accepting 120 MiB pushes), so only the host decides.
//! - [`UploadOptions::on_progress`] reports assets and bytes after every pushed batch.

use crate::repo::{PendingAsset, UPLOAD_REF};
use crate::sync::PushOutcome;
use crate::{CommitIdentity, CommitMeta, LibraryRepo, SyncError, Transport};

/// Default push budget: asset bytes per push (ADR-0019 §2.2; tuned by V11 / M4.10).
pub const DEFAULT_UPLOAD_BUDGET: u64 = 40 * 1024 * 1024;

/// Commit message of an asset batch commit (musicians never see it).
pub const BATCH_MESSAGE: &str = "Files uploaded";
/// Commit message of the asset-only merge after the batches.
pub const ABSORB_MESSAGE: &str = "Uploaded files added";

/// Upload progress for "Uploading 12 of 80 MB" (counted for this call; after a resume, the
/// batches pushed before are not counted again).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadProgress {
    /// Asset files on the host.
    pub assets_done: usize,
    pub assets_total: usize,
    /// Asset bytes on the host.
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// The budget in effect (smaller than configured after a [`SyncError::ServerRefusedSize`]).
    pub budget_bytes: u64,
}

/// Options of [`push_batched`].
#[derive(Clone, Copy)]
pub struct UploadOptions<'a> {
    /// Largest asset bytes per push (at least 1).
    pub budget_bytes: u64,
    /// Called at the start and after every pushed batch and the final push.
    pub on_progress: Option<&'a dyn Fn(UploadProgress)>,
}

impl Default for UploadOptions<'_> {
    fn default() -> Self {
        Self {
            budget_bytes: DEFAULT_UPLOAD_BUDGET,
            on_progress: None,
        }
    }
}

impl std::fmt::Debug for UploadOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadOptions")
            .field("budget_bytes", &self.budget_bytes)
            .field("on_progress", &self.on_progress.is_some())
            .finish()
    }
}

fn bytes(assets: &[PendingAsset]) -> u64 {
    assets.iter().map(|a| a.size).sum()
}

/// The next batch: assets in name order while they fit the budget; at least one asset (an
/// asset larger than the budget goes alone).
fn next_batch(pending: &[PendingAsset], budget: u64) -> &[PendingAsset] {
    let mut sum = 0u64;
    let mut n = 0;
    for a in pending {
        if n > 0 && sum + a.size > budget {
            break;
        }
        sum += a.size;
        n += 1;
    }
    &pending[..n]
}

/// A smaller budget after the host refused `attempted` bytes: always below `attempted`
/// (for `attempted > 0`), so the next plan differs; 0 means one asset per batch.
fn shrink(budget: u64, attempted: u64) -> u64 {
    budget.min(attempted) / 2
}

/// Pushes the local head like [`crate::push`], uploading new asset files in batches first
/// when they exceed the budget (module documentation). `identity` and `time_unix_s` are used
/// for the batch and merge commits.
///
/// Returns [`PushOutcome::Pushed`] with the head now on the host (an asset-only merge commit
/// on top of the local head if batches were pushed). Errors: those of [`crate::push`] (a push
/// race is [`SyncError::NonFastForward`]: fetch, merge, call again – batches already pushed
/// are kept), [`SyncError::ServerRefusedSize`] if the records alone are refused,
/// [`SyncError::AssetTooLargeForServer`].
pub fn push_batched(
    transport: &dyn Transport,
    repo: &LibraryRepo,
    opts: &UploadOptions<'_>,
    identity: &CommitIdentity,
    time_unix_s: i64,
) -> Result<PushOutcome, SyncError> {
    let meta = |message: &str| CommitMeta {
        identity: identity.clone(),
        message: message.to_owned(),
        time_unix_s,
        merge_parent: None,
    };
    let Some(head) = repo.local_head()? else {
        return Ok(PushOutcome::NothingToPush);
    };
    let last_seen = repo.last_seen_remote()?;
    if let Some(ls) = &last_seen {
        if *ls == head {
            return Ok(PushOutcome::UpToDate(head));
        }
        if !repo.is_ancestor(ls, &head)? {
            return Err(SyncError::NeedsMerge {
                local: head,
                last_seen: ls.clone(),
            });
        }
    }
    let start = repo.pending_assets(&head, last_seen.as_ref())?;
    let mut progress = UploadProgress {
        assets_done: 0,
        assets_total: start.len(),
        bytes_done: 0,
        bytes_total: bytes(&start),
        budget_bytes: opts.budget_bytes.max(1),
    };
    let report = |p: &UploadProgress| {
        if let Some(f) = opts.on_progress {
            f(*p);
        }
    };
    report(&progress);
    loop {
        let head = repo
            .local_head()?
            .ok_or_else(|| SyncError::InvalidCommit("the local branch disappeared".into()))?;
        let remote = repo.last_seen_remote()?;
        let pending = repo.pending_assets(&head, remote.as_ref())?;
        let pending_bytes = bytes(&pending);
        if pending_bytes <= progress.budget_bytes {
            // Records (and the remaining assets) in one push.
            let head = match &remote {
                Some(r) if !repo.is_ancestor(r, &head)? => repo
                    .absorb_asset_commits(&head, r, &meta(ABSORB_MESSAGE))?
                    .ok_or_else(|| SyncError::NeedsMerge {
                        local: head.clone(),
                        last_seen: r.clone(),
                    })?,
                _ => head,
            };
            match transport.push(repo, &head, remote.as_ref()) {
                Ok(()) => {
                    repo.accept_remote(Some(&head))?;
                    repo.delete_ref(UPLOAD_REF)?;
                    progress.assets_done = progress.assets_total;
                    progress.bytes_done = progress.bytes_total;
                    report(&progress);
                    return Ok(PushOutcome::Pushed(head));
                }
                Err(SyncError::ServerRefusedSize) if pending_bytes > 0 => {
                    progress.budget_bytes = shrink(progress.budget_bytes, pending_bytes);
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        let batch = next_batch(&pending, progress.budget_bytes);
        let commit = repo.batch_commit(remote.as_ref(), &head, batch, &meta(BATCH_MESSAGE))?;
        match transport.push(repo, &commit, remote.as_ref()) {
            Ok(()) => {
                repo.accept_remote(Some(&commit))?;
                progress.assets_done =
                    (progress.assets_done + batch.len()).min(progress.assets_total);
                progress.bytes_done =
                    (progress.bytes_done + bytes(batch)).min(progress.bytes_total);
                report(&progress);
            }
            Err(SyncError::ServerRefusedSize) if batch.len() > 1 => {
                progress.budget_bytes = shrink(progress.budget_bytes, bytes(batch));
            }
            Err(SyncError::ServerRefusedSize) => {
                return Err(SyncError::AssetTooLargeForServer {
                    path: batch[0].path.clone(),
                    size_bytes: batch[0].size,
                });
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(size: u64) -> PendingAsset {
        PendingAsset {
            path: format!("assets/{size}"),
            oid: git2::Oid::ZERO_SHA1,
            size,
        }
    }

    #[test]
    fn batches_fill_the_budget_and_oversized_assets_go_alone() {
        let p = [a(5), a(4), a(2), a(20), a(1)];
        assert_eq!(next_batch(&p, 10).len(), 2); // 5 + 4
        assert_eq!(next_batch(&p[2..], 10).len(), 1); // 2, then 20 does not fit
        assert_eq!(next_batch(&p[3..], 10).len(), 1); // 20 alone
        assert_eq!(next_batch(&p[4..], 10).len(), 1);
        assert_eq!(next_batch(&p, 100).len(), 5);
        assert_eq!(shrink(100, 30), 15);
        assert_eq!(shrink(10, 30), 5);
        assert_eq!(shrink(1, 1), 0);
        assert_eq!(next_batch(&p, 0).len(), 1);
    }
}
