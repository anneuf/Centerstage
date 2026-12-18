//! `sync_once` end to end with local bare repositories and an in-memory local database:
//! convergence of two and three devices, same-field conflicts, ID-keyed list merges, delete vs
//! edit, the mass deletion guard, the outbox, publish races and interruption after every
//! durable step (M4.2b, ADR-0011, ADR-0019).

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

mod common;

use std::cell::Cell;
use std::path::Path;

use common::fake_local::{FakeLocal, Peer, delete_song};
use common::{bare, fixture_data, transport};
use cs_domain::id::SetEntryId;
use cs_repo_format::RecordKey;
use cs_sync::{
    DeletionGuard, Git2Transport, LibraryRepo, ReviewDecision, Step, SyncError, SyncOutcome,
    Transport,
};
use serde_json::Value;

fn peer(root: &Path, url: &cs_sync::RemoteUrl, name: &str, local: FakeLocal) -> Peer {
    let band = fixture_data().library.band.id;
    let repo = LibraryRepo::init(&root.join(name), url, band).unwrap();
    Peer::new(repo, local, name)
}

/// Leader uploads the fixture library; `n` members join.
fn band(root: &Path, members: usize) -> (Git2Transport, Vec<Peer>) {
    let (_bare, url) = bare(&root.join("remote.git"));
    let t = transport();
    let mut a = peer(root, &url, "a", FakeLocal::leader());
    let r = a.sync(&t);
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    assert_eq!(a.local.pending(), 0, "outbox cleared after the push");
    let mut peers = vec![a];
    for i in 0..members {
        let mut p = peer(root, &url, &format!("m{i}"), FakeLocal::empty());
        let r = p.sync(&t);
        assert!(r.published);
        assert_eq!(p.local.lib(), peers[0].local.lib());
        peers.push(p);
    }
    (t, peers)
}

fn converged(peers: &[Peer]) {
    let lib = peers[0].local.lib();
    let head = peers[0].repo.local_head().unwrap();
    for p in &peers[1..] {
        let other = p.local.lib();
        macro_rules! same {
            ($f:ident) => {
                for (x, y) in other.$f.iter().zip(lib.$f.iter()) {
                    assert_eq!(x, y, concat!(stringify!($f), " differ"));
                }
                assert_eq!(other.$f.len(), lib.$f.len(), stringify!($f));
            };
        }
        same!(songs);
        same!(arrangements);
        same!(pages);
        same!(sets);
        same!(shows);
        same!(members);
        same!(personal_contents);
        same!(assets);
        assert_eq!(other, lib, "libraries differ");
        assert_eq!(p.repo.local_head().unwrap(), head, "heads differ");
    }
}

fn conflicts_of(p: &Peer, key: &RecordKey) -> Vec<Value> {
    let head = p.repo.local_head().unwrap().unwrap();
    let insp = p.repo.inspect(&head).unwrap();
    insp.outcome
        .data
        .conflicts(key)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn two_devices_converge_with_independent_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    p[0].local
        .edit("song0", |l| l.songs[0].title = "Title from A".into());
    p[1].local
        .edit("song1", |l| l.songs[1].notes = Some("Notes from B".into()));
    p[1].local
        .edit("song0", |l| l.songs[0].duration_s = Some(123));
    p[0].sync(&t);
    let r = p[1].sync(&t);
    assert!(r.published && r.conflicts.is_empty(), "{r:?}");
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)));
    p[0].sync(&t);
    converged(&p);
    let lib = p[0].local.lib();
    assert_eq!(lib.songs[0].title, "Title from A");
    assert_eq!(lib.songs[0].duration_s, Some(123));
    assert_eq!(lib.songs[1].notes.as_deref(), Some("Notes from B"));
    assert_eq!(p[0].local.pending() + p[1].local.pending(), 0);
}

#[test]
fn three_devices_converge() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 2);
    for (i, peer) in p.iter().enumerate() {
        peer.local
            .edit("song", |l| l.songs[i + 2].title = format!("Edited by {i}"));
    }
    for i in [0, 1, 2, 0, 1] {
        p[i].sync(&t);
    }
    converged(&p);
    let lib = p[2].local.lib();
    for i in 0..3 {
        assert_eq!(lib.songs[i + 2].title, format!("Edited by {i}"));
    }
}

#[test]
fn same_field_conflict_keeps_the_local_value_and_all_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    let song = p[0].local.lib().songs[3].id;
    p[0].local
        .edit("s", |l| l.songs[3].title = "A's title".into());
    p[1].local
        .edit("s", |l| l.songs[3].title = "B's title".into());
    p[0].sync(&t);
    let r = p[1].sync(&t);
    assert_eq!(r.conflicts.len(), 1, "{r:?}");
    assert_eq!(p[1].local.lib().songs[3].title, "B's title");
    let c = conflicts_of(&p[1], &RecordKey::Song(song));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["path"], "title");
    assert_eq!(c[0]["kind"], "value");
    assert_eq!(c[0]["local"], "B's title");
    assert_eq!(c[0]["remote"], "A's title");
    p[0].sync(&t);
    converged(&p);
    // The conflict travels with the record and survives further syncs and edits.
    p[0].local.edit("s", |l| l.songs[3].bpm = None);
    p[0].sync(&t);
    p[1].sync(&t);
    converged(&p);
    assert_eq!(conflicts_of(&p[0], &RecordKey::Song(song)).len(), 1);
}

#[test]
fn set_entries_and_page_lists_merge_by_id() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    let lib = p[0].local.lib();
    let si = lib.sets.iter().position(|s| s.entries.len() >= 4).unwrap();
    let ai = lib
        .arrangements
        .iter()
        .position(|a| a.page_ids.len() >= 3)
        .unwrap();
    let before_entries: Vec<_> = lib.sets[si].entries.iter().map(|e| e.id).collect();
    let pages = lib.arrangements[ai].page_ids.clone();
    let new_entry: SetEntryId = "0193c3f0-0000-7000-8000-00000000e001".parse().unwrap();
    // A: appends an entry (copy of the first) and moves the last page to the front.
    p[0].local.edit("set", |l| {
        let mut e = l.sets[si].entries[0].clone();
        e.id = new_entry;
        l.sets[si].entries.push(e);
        let last = l.arrangements[ai].page_ids.pop().unwrap();
        l.arrangements[ai].page_ids.insert(0, last);
    });
    // B: removes the second entry and moves the first to the end.
    p[1].local.edit("set", |l| {
        l.sets[si].entries.remove(1);
        let first = l.sets[si].entries.remove(0);
        l.sets[si].entries.push(first);
    });
    p[0].sync(&t);
    let r = p[1].sync(&t);
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    p[0].sync(&t);
    converged(&p);
    let lib = p[0].local.lib();
    let got: Vec<_> = lib.sets[si].entries.iter().map(|e| e.id).collect();
    // B's order; A's new entry is anchored after its predecessor in A's order.
    let mut want: Vec<_> = before_entries[2..].to_vec();
    want.push(new_entry);
    want.push(before_entries[0]);
    assert_eq!(got, want);
    let mut want_pages = pages.clone();
    let last = want_pages.pop().unwrap();
    want_pages.insert(0, last);
    assert_eq!(lib.arrangements[ai].page_ids, want_pages);
}

#[test]
fn delete_vs_edit_keeps_the_edited_song_with_its_arrangements_and_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    let lib = p[0].local.lib();
    let song = lib
        .songs
        .iter()
        .find(|s| {
            lib.sets
                .iter()
                .any(|set| set.entries.iter().any(|e| e.song_id == s.id))
        })
        .unwrap()
        .id;
    let arrangements = lib
        .arrangements
        .iter()
        .filter(|a| a.song_id == song)
        .count();
    p[0].local.edit("song", |l| delete_song(l, song));
    p[1].local.edit("song", |l| {
        l.songs.iter_mut().find(|s| s.id == song).unwrap().title = "Still needed".into();
    });
    p[0].sync(&t);
    let r = p[1].sync(&t);
    assert!(
        r.conflicts.iter().any(|c| c.entry["kind"] == "delete-edit"),
        "{r:?}"
    );
    let lib_b = p[1].local.lib();
    let kept = lib_b
        .songs
        .iter()
        .find(|s| s.id == song)
        .expect("edit kept");
    assert_eq!(kept.title, "Still needed");
    // The song's default arrangement (and its pages) came back with it; the other
    // arrangements stay deleted (not edited here) and go to the trash.
    assert!(
        lib_b
            .arrangements
            .iter()
            .any(|a| a.id == kept.default_arrangement_id)
    );
    assert!(
        lib_b
            .arrangements
            .iter()
            .filter(|a| a.song_id == song)
            .count()
            <= arrangements
    );
    assert!(!p[1].local.state.borrow().trash.is_empty());
    let c = conflicts_of(&p[1], &RecordKey::Song(song));
    assert_eq!(c[0]["kind"], "delete-edit");
    assert!(c[0].get("remote").is_none(), "remote side deleted: {c:?}");
    // A gets the song back.
    p[0].sync(&t);
    converged(&p);
    assert!(p[0].local.lib().songs.iter().any(|s| s.id == song));
}

#[test]
fn mass_deletion_guard_stops_before_publishing_until_reviewed() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 2);
    let songs: Vec<_> = p[0]
        .local
        .lib()
        .songs
        .iter()
        .take(3)
        .map(|s| s.id)
        .collect();
    p[0].local.edit("songs", |l| {
        for s in &songs {
            delete_song(l, *s);
        }
    });
    p[0].sync(&t);
    let guard = DeletionGuard {
        max_items: 2,
        ..DeletionGuard::default()
    };
    let before = p[1].local.lib();
    let head = p[1].repo.local_head().unwrap();
    let r = p[1].sync_with(Some(&t), guard, None).unwrap();
    let SyncOutcome::NeedsReview(review) = r.outcome else {
        panic!("{r:?}")
    };
    assert_eq!(review.removed.songs, 3);
    assert_eq!(review.removed_by, "a");
    assert_eq!(p[1].local.lib(), before, "nothing published");
    assert_eq!(p[1].repo.local_head().unwrap(), head, "nothing committed");
    // Asking again without a decision stops again.
    let r = p[1].sync_with(Some(&t), guard, None).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::NeedsReview(_)));
    // Apply: the songs go to the trash.
    let apply = ReviewDecision {
        remote: review.remote.clone(),
        apply_deletions: true,
    };
    let r = p[1].sync_with(Some(&t), guard, Some(&apply)).unwrap();
    assert!(r.published, "{r:?}");
    assert_eq!(p[1].local.lib().songs.len(), before.songs.len() - 3);
    let trash = p[1].local.state.borrow().trash.clone();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].0.as_deref(), Some("a"));
    assert_eq!(trash[0].1.songs, 3);
    // Keep ours: the third device keeps the songs and sends them back.
    let keep = ReviewDecision {
        remote: review.remote,
        apply_deletions: false,
    };
    let r = p[2].sync_with(Some(&t), guard, Some(&keep)).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    assert_eq!(p[2].local.lib().songs.len(), before.songs.len());
    p[0].sync(&t);
    p[1].sync(&t);
    converged(&p);
    assert_eq!(p[0].local.lib().songs.len(), before.songs.len());
}

#[test]
fn outbox_is_cleared_only_for_pushed_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 0);
    p[0].local.edit("s0", |l| l.songs[0].title = "x".into());
    // Offline: committed locally, still pending.
    let r = p[0]
        .sync_with(None, DeletionGuard::default(), None)
        .unwrap();
    assert_eq!(r.outcome, SyncOutcome::LocalOnly);
    assert_eq!(r.commits.len(), 1);
    assert_eq!(p[0].local.pending(), 1);
    // An edit after the export (during the sync) stays pending.
    let late = Cell::new(false);
    let local = &p[0].local;
    let hook = |s: Step| {
        if s == Step::Fetched && !late.get() {
            late.set(true);
            local.edit("s1", |l| l.songs[1].title = "late".into());
        }
        Ok(())
    };
    let identity = p[0].identity.clone();
    let mut opts = cs_sync::SyncOptions::new(&identity, 1_900_000_000);
    opts.on_step = Some(&hook);
    let r = cs_sync::sync_once(&p[0].repo, Some(&t), &p[0].local, opts).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)));
    assert_eq!(p[0].local.pending(), 1, "the late edit is still pending");
    let r = p[0].sync(&t);
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)));
    assert_eq!(p[0].local.pending(), 0);
}

#[test]
fn an_edit_racing_the_publish_is_never_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    p[0].local
        .edit("s0", |l| l.songs[0].title = "from A".into());
    p[0].sync(&t);
    p[1].local
        .edit("s1", |l| l.songs[1].title = "from B".into());
    *p[1].local.before_publish.borrow_mut() = Some(Box::new(|st| {
        st.library.as_mut().unwrap().songs[2].title = "racing edit".into();
        st.next_seq += 1;
        let seq = st.next_seq;
        st.outbox.insert("s2".into(), seq);
    }));
    let r = p[1].sync(&t);
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    let lib = p[1].local.lib();
    assert_eq!(lib.songs[0].title, "from A");
    assert_eq!(lib.songs[1].title, "from B");
    assert_eq!(lib.songs[2].title, "racing edit");
    p[0].sync(&t);
    converged(&p);
    assert_eq!(p[0].local.lib().songs[2].title, "racing edit");
}

#[test]
fn second_sync_of_the_same_library_is_refused_while_one_runs() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 0);
    let _held = p[0].repo.try_lock().unwrap();
    assert!(matches!(
        p[0].sync_with(Some(&t), DeletionGuard::default(), None),
        Err(SyncError::Busy)
    ));
}

/// Interrupts B's sync after its `n`-th durable step (as a crash would), makes a local edit,
/// then syncs normally: nothing is lost and both devices converge.
fn interrupted_at(n: usize) -> bool {
    eprintln!("interrupt after step {n}");
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    let song = p[0].local.lib().songs[4].id;
    p[0].local.edit("a", |l| l.songs[0].title = "A0".into());
    p[0].local.edit("a", |l| delete_song(l, song));
    p[0].sync(&t);
    p[1].local.edit("b", |l| l.songs[1].title = "B1".into());
    p[1].local.edit("b", |l| l.songs[0].bpm = None);

    let count = Cell::new(0usize);
    let hook = |_: Step| {
        count.set(count.get() + 1);
        if count.get() == n {
            Err(SyncError::Cancelled)
        } else {
            Ok(())
        }
    };
    let identity = p[1].identity.clone();
    let mut opts = cs_sync::SyncOptions::new(&identity, 1_900_000_000);
    opts.on_step = Some(&hook);
    let first = cs_sync::sync_once(&p[1].repo, Some(&t as &dyn Transport), &p[1].local, opts);
    let interrupted = first.is_err();
    if interrupted {
        assert!(matches!(first, Err(SyncError::Cancelled)), "{first:?}");
    }
    // An edit while the app was "down"/restarting.
    p[1].local.edit("b2", |l| l.songs[2].title = "B2".into());
    p[1].sync(&t);
    p[0].sync(&t);
    converged(&p);
    let lib = p[0].local.lib();
    assert_eq!(lib.songs[0].title, "A0", "step {n}");
    assert!(lib.songs[0].bpm.is_none(), "step {n}");
    assert_eq!(
        lib.songs.iter().find(|s| s.title == "B1").map(|_| ()),
        Some(())
    );
    assert!(lib.songs.iter().any(|s| s.title == "B2"), "step {n}");
    assert!(lib.songs.iter().all(|s| s.id != song), "step {n}");
    assert_eq!(p[1].local.pending(), 0, "step {n}");
    interrupted
}

#[test]
fn interruption_after_every_step_recovers_without_losing_edits() {
    let mut n = 1;
    while interrupted_at(n) {
        n += 1;
        assert!(n < 50, "too many steps");
    }
    assert!(n > 6, "expected the full step sequence, got {n}");
}

/// A sync killed while libgit2 updates a ref leaves `<ref>.lock` behind; libgit2 then refuses
/// every later update of that ref. The next sync removes them under the sync lock and completes.
#[test]
fn git_lock_files_left_by_a_killed_sync_do_not_block_later_syncs() {
    let tmp = tempfile::tempdir().unwrap();
    let (t, mut p) = band(tmp.path(), 1);
    p[0].local.edit("a", |l| l.songs[0].title = "A0".into());
    let git = p[0].repo.git_dir().to_path_buf();
    for name in [
        "refs/heads/main.lock",
        "refs/remotes/origin/main.lock",
        "packed-refs.lock",
        "FETCH_HEAD.lock",
    ] {
        std::fs::write(git.join(name), "").unwrap();
    }
    let r = p[0].sync(&t);
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    p[1].sync(&t);
    converged(&p);
    assert_eq!(p[1].local.lib().songs[0].title, "A0");
}
