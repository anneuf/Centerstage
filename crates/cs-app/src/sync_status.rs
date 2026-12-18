//! Sync status per band and the automatic sync policy (M4.5c, ADR-0019 §4.1, §4.3).
//!
//! - **Status** ([`Library::sync_status`]): last attempt, last success, last error code and
//!   failures in a row, persisted device-locally (`cs-store` `sync_status`, schema v8) by
//!   `Library::sync_linked_band` around every attempt; "changes pending" is read live from the
//!   outbox, so an edit after the last attempt shows at once.
//! - **Policy** ([`sync_due`], pure): when the desktop timer should start the next automatic
//!   sync of a linked band. The timer itself lives in the app.
//!
//! | Situation | Next automatic sync |
//! | --- | --- |
//! | never attempted, or not yet since the app started | now ("on start") |
//! | last attempt failed (n failures in a row) | [`SYNC_BACKOFF_MS`]`[n-1]` after it (1, 2, 5, 10, 20, 30 min; capped) |
//! | last attempt failed with a code the user must act on ([`NEEDS_USER_CODES`]) | 30 min after it |
//! | local changes pending | [`SYNC_INTERVAL_PENDING_MS`] (5 min) after the last attempt |
//! | nothing pending | [`SYNC_INTERVAL_IDLE_MS`] (15 min) after the last attempt |
//! | the clock went back (last attempt in the future) | now |
//! | a sync stopped by many removals waits for the musician (M4.6) | never (until decided) |
//! | decided after such a stop (last error `needs_review`) | now |
//!
//! "Synchronize now" ignores the policy.

use cs_domain::id::BandId;
use serde::Serialize;

use crate::edit::read_error;
use crate::library::{Library, LibraryError};
use crate::review::{ReviewCounts, review_counts};

const MINUTE_MS: i64 = 60_000;
/// Interval while local changes are pending.
pub const SYNC_INTERVAL_PENDING_MS: i64 = 5 * MINUTE_MS;
/// Interval while nothing is pending (fetch only).
pub const SYNC_INTERVAL_IDLE_MS: i64 = 15 * MINUTE_MS;
/// Wait after 1, 2, 3, … failures in a row; the last value is the cap.
pub const SYNC_BACKOFF_MS: [i64; 6] = [
    MINUTE_MS,
    2 * MINUTE_MS,
    5 * MINUTE_MS,
    10 * MINUTE_MS,
    20 * MINUTE_MS,
    30 * MINUTE_MS,
];
/// Error codes a retry cannot fix (the user signs in again, reviews changes, updates the
/// app, or lost access): retried only at the back-off cap.
pub const NEEDS_USER_CODES: [&str; 5] = [
    "sign_in_required",
    "access_removed",
    "needs_review",
    "read_only",
    "wrong_account",
];

/// The sync status of a band for the UI and the policy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    /// When the last attempt started (UTC ms); `None` = never.
    pub last_attempt_ms: Option<i64>,
    /// When the last successful attempt started (UTC ms); `None` = never.
    pub last_success_ms: Option<i64>,
    /// Error code of the last attempt if it failed (`offline`, `sign_in_required`, …).
    pub last_error: Option<String>,
    /// Failed attempts in a row (0 after a success).
    pub consecutive_failures: u32,
    /// Local changes not yet in the band library (the outbox, read now).
    pub pending_changes: bool,
    /// Something waits for the musician ("Review changes", M4.6): different versions or a
    /// sync stopped by many removals.
    pub needs_review: bool,
    /// What waits, with counts (read now).
    pub review: ReviewCounts,
}

/// When the next automatic sync is due (UTC ms; module documentation). `app_started_ms`:
/// when this app run started – a band not attempted since then is due at once.
#[must_use]
pub fn next_sync_ms(status: &SyncStatus, app_started_ms: i64) -> i64 {
    let Some(last) = status.last_attempt_ms else {
        return i64::MIN;
    };
    if last < app_started_ms {
        return i64::MIN;
    }
    let wait = if status.consecutive_failures > 0 {
        let needs_user = status
            .last_error
            .as_deref()
            .is_some_and(|c| NEEDS_USER_CODES.contains(&c));
        let cap = SYNC_BACKOFF_MS[SYNC_BACKOFF_MS.len() - 1];
        if needs_user {
            cap
        } else {
            let i = usize::try_from(status.consecutive_failures - 1).unwrap_or(usize::MAX);
            SYNC_BACKOFF_MS.get(i).copied().unwrap_or(cap)
        }
    } else if status.pending_changes {
        SYNC_INTERVAL_PENDING_MS
    } else {
        SYNC_INTERVAL_IDLE_MS
    };
    last.saturating_add(wait)
}

/// Whether an automatic sync is due at `now_ms` (module documentation). Pure.
#[must_use]
pub fn sync_due(status: &SyncStatus, now_ms: i64, app_started_ms: i64) -> bool {
    if status.review.removals_waiting {
        return false; // stopped by many removals: only the musician's decision continues
    }
    if status.review.removals_decided && status.last_error.as_deref() == Some("needs_review") {
        return true; // decided after the stop: carry it out now (once; then the normal rules)
    }
    if status.last_attempt_ms.is_some_and(|last| last > now_ms) {
        return true; // the clock went back: do not wait for it to catch up
    }
    now_ms >= next_sync_ms(status, app_started_ms)
}

impl Library {
    /// The sync status of `band` (never attempted: all `None`).
    pub fn sync_status(&self, band: BandId) -> Result<SyncStatus, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let pending = !r.list_pending_changes(band)?.is_empty();
                let review = review_counts(r, band)?;
                let row = r.get_sync_status(band)?;
                Ok(Ok(match row {
                    None => SyncStatus {
                        pending_changes: pending,
                        needs_review: review.needs_review(),
                        review,
                        ..SyncStatus::default()
                    },
                    Some(s) => SyncStatus {
                        last_attempt_ms: s.last_attempt_ms,
                        last_success_ms: s.last_success_ms,
                        last_error: s.last_error,
                        consecutive_failures: s.consecutive_failures,
                        pending_changes: pending,
                        needs_review: review.needs_review(),
                        review,
                    },
                }))
            })
            .map_err(read_error)?
    }

    /// Whether `band` is linked to a band library and an automatic sync is due at `now_ms`
    /// ([`sync_due`]). Unlinked bands are never due.
    pub fn sync_due(
        &self,
        band: BandId,
        now_ms: i64,
        app_started_ms: i64,
    ) -> Result<bool, LibraryError> {
        let linked = self
            .store
            .read(|r| r.get_band_remote(band))
            .map_err(read_error)?
            .is_some();
        if !linked {
            return Ok(false);
        }
        Ok(sync_due(&self.sync_status(band)?, now_ms, app_started_ms))
    }

    /// Records that a sync of `band` starts at `at_ms` (before any transfer).
    #[cfg(feature = "host")]
    pub(crate) fn record_sync_attempt(&self, band: BandId, at_ms: i64) -> Result<(), LibraryError> {
        self.store
            .write(move |w| {
                let pending = !w.list_pending_changes(band)?.is_empty();
                w.record_sync_attempt(band, at_ms, pending)
            })
            .map_err(crate::edit::edit_error)
    }

    /// Records the result of the attempt started at `attempt_ms` (`error: None` = success).
    #[cfg(feature = "host")]
    pub(crate) fn record_sync_result(
        &self,
        band: BandId,
        attempt_ms: i64,
        error: Option<&'static str>,
    ) -> Result<(), LibraryError> {
        self.store
            .write(move |w| {
                let pending = !w.list_pending_changes(band)?.is_empty();
                w.record_sync_result(band, attempt_ms, error, pending)
            })
            .map_err(crate::edit::edit_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_000_000_000;

    fn st(last: Option<i64>, failures: u32, error: Option<&str>, pending: bool) -> SyncStatus {
        SyncStatus {
            last_attempt_ms: last,
            last_success_ms: None,
            last_error: error.map(str::to_owned),
            consecutive_failures: failures,
            pending_changes: pending,
            ..SyncStatus::default()
        }
    }

    #[test]
    fn a_removal_stop_waits_for_the_decision() {
        let last = START + 10;
        let mut s = st(Some(last), 1, Some("needs_review"), true);
        s.review.removals_waiting = true;
        assert!(!sync_due(&s, last + 365 * 24 * 60 * MINUTE_MS, START));
        assert!(!sync_due(&s, START - 1, START + 5), "not even on start");
        s.review.removals_waiting = false;
        s.review.removals_decided = true;
        assert!(sync_due(&s, last + 1, START));
        // The decided sync failed (offline): normal back-off again, no loop.
        s.last_error = Some("offline".into());
        assert!(!sync_due(&s, last + 1, START));
    }

    #[test]
    fn due_on_start_and_when_never_attempted() {
        assert!(sync_due(&st(None, 0, None, false), START, START));
        // Attempted in an earlier app run, a moment ago: due again on start.
        assert!(sync_due(&st(Some(START - 1), 0, None, false), START, START));
        // Even after failures: start always tries once.
        assert!(sync_due(
            &st(Some(START - 1), 4, Some("offline"), false),
            START,
            START
        ));
    }

    #[test]
    fn intervals_depend_on_pending_changes() {
        let last = START + 10;
        let pending = st(Some(last), 0, None, true);
        assert!(!sync_due(
            &pending,
            last + SYNC_INTERVAL_PENDING_MS - 1,
            START
        ));
        assert!(sync_due(&pending, last + SYNC_INTERVAL_PENDING_MS, START));
        let idle = st(Some(last), 0, None, false);
        assert!(!sync_due(&idle, last + SYNC_INTERVAL_PENDING_MS, START));
        assert!(!sync_due(&idle, last + SYNC_INTERVAL_IDLE_MS - 1, START));
        assert!(sync_due(&idle, last + SYNC_INTERVAL_IDLE_MS, START));
    }

    #[test]
    fn failures_back_off_up_to_thirty_minutes() {
        let last = START + 10;
        let expected_min = [1, 2, 5, 10, 20, 30, 30, 30];
        for (i, m) in expected_min.iter().enumerate() {
            let failures = u32::try_from(i + 1).expect("small");
            // Back-off applies whether or not changes are pending.
            for pending in [false, true] {
                let s = st(Some(last), failures, Some("offline"), pending);
                assert_eq!(next_sync_ms(&s, START), last + m * MINUTE_MS, "{failures}");
                assert!(!sync_due(&s, last + m * MINUTE_MS - 1, START));
                assert!(sync_due(&s, last + m * MINUTE_MS, START));
            }
        }
        let s = st(Some(last), u32::MAX, Some("offline"), false);
        assert_eq!(next_sync_ms(&s, START), last + 30 * MINUTE_MS);
    }

    #[test]
    fn errors_the_user_must_fix_wait_for_the_cap() {
        let last = START + 10;
        for code in NEEDS_USER_CODES {
            let s = st(Some(last), 1, Some(code), true);
            assert_eq!(next_sync_ms(&s, START), last + 30 * MINUTE_MS, "{code}");
        }
    }

    #[test]
    fn a_clock_that_went_back_does_not_block_syncing() {
        let s = st(Some(START + 60 * MINUTE_MS), 0, None, false);
        assert!(sync_due(&s, START + MINUTE_MS, START));
    }
}
