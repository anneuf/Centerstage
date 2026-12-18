//! Clone / commit / push / fetch with local bare repositories: round trip, determinism, push
//! races with bounded retry, interrupted fetch and push, remote-rewrite detection.

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{Device, bare, device, fixture_data, force_remote, remote_main, transport};
use cs_repo_format::export;
use cs_sync::{
    CommitOutcome, Git2Transport, LibraryRepo, PushOutcome, RemotePolicy, SyncError,
    TransferProgress, Transport, clone_library, fetch, push, push_with_retry,
};

/// Leader: empty remote, first commit, first push. Returns the bare repo and the device.
fn leader(root: &std::path::Path) -> (git2::Repository, cs_sync::RemoteUrl, Device) {
    let (bare_repo, url) = bare(&root.join("remote.git"));
    let mut a = device(&root.join("a"), &url);
    let f = fetch(&transport(), &a.repo).unwrap();
    assert_eq!(f.remote_head, None);
    assert!(matches!(
        a.commit("Band library created").unwrap(),
        CommitOutcome::Created(_)
    ));
    assert!(matches!(
        push(&transport(), &a.repo).unwrap(),
        PushOutcome::Pushed(_)
    ));
    (bare_repo, url, a)
}

fn join(root: &std::path::Path, url: &cs_sync::RemoteUrl, name: &str) -> Device {
    let data = fixture_data();
    let (repo, fetched) =
        clone_library(&transport(), url, &root.join(name), data.library.band.id).unwrap();
    let insp = fetched.inspection.expect("content");
    assert!(insp.is_writable(), "{:?}", insp.outcome.issues);
    Device::new(repo, insp.outcome.data)
}

#[test]
fn round_trip_clone_commit_push_fetch() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare_repo, url, a) = leader(tmp.path());
    let head_a = a.repo.local_head().unwrap().unwrap();
    assert_eq!(remote_main(&bare_repo).as_deref(), Some(head_a.as_str()));
    assert_eq!(
        transport().remote_head(&a.repo).unwrap(),
        Some(head_a.clone())
    );
    assert_eq!(
        a.repo.state().unwrap().last_seen_remote(),
        Some(head_a.clone())
    );

    // B joins: same data as A exported, every asset verified.
    let mut b = join(tmp.path(), &url, "b");
    assert_eq!(b.repo.local_head().unwrap(), Some(head_a.clone()));
    assert_eq!(export(&b.data).unwrap(), a.export());
    assert_eq!(b.data.library.assets.len(), 3);

    // B edits and pushes; A fetches and fast-forwards.
    b.edit(0, "Edited by B");
    let CommitOutcome::Created(head_b) = b.commit("Changes from B").unwrap() else {
        panic!("expected a commit")
    };
    assert_eq!(
        push(&transport(), &b.repo).unwrap(),
        PushOutcome::Pushed(head_b.clone())
    );
    let f = fetch(&transport(), &a.repo).unwrap();
    assert!(f.changed());
    assert_eq!(f.remote_head, Some(head_b.clone()));
    let insp = f.inspection.unwrap();
    assert!(insp.is_writable());
    assert!(
        insp.outcome
            .data
            .library
            .songs
            .iter()
            .any(|s| s.title == "Edited by B")
    );
    a.repo.set_local_head(Some(&head_a), &head_b).unwrap();
    assert_eq!(
        push(&transport(), &a.repo).unwrap(),
        PushOutcome::UpToDate(head_b)
    );

    // A no-op fetch reports no change and inspects nothing.
    let f = fetch(&transport(), &a.repo).unwrap();
    assert!(!f.changed() && f.inspection.is_none());
    // Reopen works and keeps band and remote.
    let reopened = LibraryRepo::open(a.repo.workdir(), RemotePolicy::WITH_LOCAL).unwrap();
    assert_eq!(reopened.band_id(), a.data.library.band.id);
    assert_eq!(reopened.remote(), &url);
    assert!(matches!(
        LibraryRepo::open(a.repo.workdir(), RemotePolicy::HTTPS_ONLY),
        Err(SyncError::InvalidRemote(_))
    ));
}

#[test]
fn commits_are_deterministic_and_unchanged_trees_make_no_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let (_b1, url) = bare(&tmp.path().join("r.git"));
    let mut x = device(&tmp.path().join("x"), &url);
    let mut y = device(&tmp.path().join("y"), &url);
    let cx = x.commit("Band library created").unwrap();
    let cy = y.commit("Band library created").unwrap();
    assert_eq!(cx, cy, "same export + meta → same commit id");
    // Nothing changed → no commit.
    assert_eq!(
        x.commit("again").unwrap(),
        CommitOutcome::Unchanged(cx.head().clone())
    );

    let git = git2::Repository::open(x.repo.workdir()).unwrap();
    let c = git
        .find_commit(git2::Oid::from_str(cx.head().as_str()).unwrap())
        .unwrap();
    let member = x.data.library.members[0].id;
    assert_eq!(
        c.author().email(),
        Ok(format!("{member}@members.centerstage.invalid").as_str())
    );
    assert_eq!(c.author().when().offset_minutes(), 0);
    assert_eq!(c.committer().email(), c.author().email());
    assert_eq!(c.message(), Ok("Band library created\n"));
    // The tree holds exactly the export (text files + assets).
    let files = x.export();
    let tree = c.tree().unwrap();
    for (path, bytes) in files.files() {
        let e = tree.get_path(std::path::Path::new(path)).unwrap();
        assert_eq!(
            git.find_blob(e.id()).unwrap().content(),
            bytes.as_slice(),
            "{path}"
        );
        assert_eq!(e.filemode(), 0o100_644);
    }
    for a in files.assets() {
        assert!(tree.get_path(std::path::Path::new(&a.path)).is_ok());
    }
}

#[test]
fn assets_are_never_removed_and_can_be_committed_in_batches() {
    let tmp = tempfile::tempdir().unwrap();
    let (_b, url) = bare(&tmp.path().join("r.git"));
    let mut d = device(&tmp.path().join("d"), &url);
    // Assets first (batched upload), then the records.
    let files = d.export();
    let src = cs_repo_format::DirAssetSource::new(common::fixture_dir().join("assets"));
    let first = d
        .repo
        .commit_assets(
            &files.assets()[..1],
            &src,
            &common::meta(&d.data, 1, "Assets"),
        )
        .unwrap();
    assert!(matches!(first, CommitOutcome::Created(_)));
    let again = d
        .repo
        .commit_assets(
            &files.assets()[..1],
            &src,
            &common::meta(&d.data, 2, "Assets"),
        )
        .unwrap();
    assert!(matches!(again, CommitOutcome::Unchanged(_)));
    d.commit("Band library created").unwrap();
    // An extra asset without a record (e.g. an upload batch of a later change)...
    let extra = b"synthetic extra asset".to_vec();
    let hash: cs_domain::asset::AssetHash = cs_repo_format::sha256_hex(&extra).parse().unwrap();
    let extra_file = cs_repo_format::AssetFile {
        hash: hash.clone(),
        path: format!("assets/{hash}.png"),
        file_name: format!("{hash}.png"),
        size_bytes: extra.len() as u64,
    };
    let extra_src = std::collections::BTreeMap::from([(hash, extra)]);
    d.repo
        .commit_assets(
            std::slice::from_ref(&extra_file),
            &extra_src,
            &common::meta(&d.data, 3, "Assets"),
        )
        .unwrap();
    // ...survives the next full commit, whose export does not list it.
    d.edit(0, "after the batch");
    let out = d.commit("Changes").unwrap();
    let git = git2::Repository::open(d.repo.workdir()).unwrap();
    let tree = git
        .find_commit(git2::Oid::from_str(out.head().as_str()).unwrap())
        .unwrap()
        .tree()
        .unwrap();
    assert!(
        tree.get_path(std::path::Path::new(&extra_file.path))
            .is_ok()
    );
    for a in files.assets() {
        assert!(tree.get_path(std::path::Path::new(&a.path)).is_ok());
    }
    // Wrong bytes for an asset are refused.
    let claimed: cs_domain::asset::AssetHash = cs_repo_format::sha256_hex(b"claimed bytes")
        .parse()
        .unwrap();
    let bad_file = cs_repo_format::AssetFile {
        hash: claimed.clone(),
        path: format!("assets/{claimed}.pdf"),
        file_name: format!("{claimed}.pdf"),
        size_bytes: 13,
    };
    let bad = std::collections::BTreeMap::from([(claimed, b"other bytes!!".to_vec())]);
    assert!(matches!(
        d.repo.commit_assets(
            std::slice::from_ref(&bad_file),
            &bad,
            &common::meta(&d.data, 9, "Bad")
        ),
        Err(SyncError::InvalidCommit(_))
    ));
}

#[test]
fn push_race_is_non_fast_forward_and_retry_merges() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url, mut a) = leader(tmp.path());
    let mut b = join(tmp.path(), &url, "b");
    let base = a.repo.local_head().unwrap().unwrap();

    a.edit(0, "A wins the race");
    a.commit("Changes from A").unwrap();
    push(&transport(), &a.repo).unwrap();

    b.edit(1, "B is second");
    let CommitOutcome::Created(b_commit) = b.commit("Changes from B").unwrap() else {
        panic!()
    };
    assert!(matches!(
        push(&transport(), &b.repo),
        Err(SyncError::NonFastForward)
    ));
    // Nothing changed locally.
    assert_eq!(b.repo.local_head().unwrap(), Some(b_commit.clone()));
    assert_eq!(b.repo.last_seen_remote().unwrap(), Some(base));

    // Retry with a "merge" (M4.2b stand-in: take the remote record of song 0, keep ours).
    let mut merges = 0;
    let common::Device { repo, data, clock } = &mut b;
    let out = push_with_retry(&transport(), repo, 3, &mut |repo, fetched| {
        merges += 1;
        let insp = fetched.inspection.as_ref().expect("new remote content");
        let theirs = &insp.outcome.data.library.songs[0];
        data.library.songs[0] = theirs.clone();
        assert_eq!(repo.local_head()?, Some(b_commit.clone()));
        common::commit_on(
            repo,
            data,
            clock,
            "Changes from B",
            fetched.remote_head.clone(),
        )?;
        Ok(())
    })
    .unwrap();
    assert_eq!(merges, 1);
    let PushOutcome::Pushed(merged) = out else {
        panic!("{out:?}")
    };
    let f = fetch(&transport(), &a.repo).unwrap();
    assert_eq!(f.remote_head, Some(merged));
    let titles: Vec<_> = f
        .inspection
        .unwrap()
        .outcome
        .data
        .library
        .songs
        .iter()
        .map(|s| s.title.clone())
        .collect();
    assert!(titles.contains(&"A wins the race".to_owned()));
    assert!(titles.contains(&"B is second".to_owned()));
}

#[test]
fn persistent_race_stops_after_bounded_attempts_and_keeps_the_local_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url, mut a) = leader(tmp.path());
    let mut b = join(tmp.path(), &url, "b");
    b.edit(1, "B never gets through");
    let CommitOutcome::Created(b_commit) = b.commit("Changes from B").unwrap() else {
        panic!()
    };
    let mut n = 0;
    // A pushes before every attempt of B (and in every merge).
    a.edit(0, "A 0");
    a.commit("A").unwrap();
    push(&transport(), &a.repo).unwrap();
    let common::Device { repo, data, clock } = &mut b;
    let err = push_with_retry(&transport(), repo, 3, &mut |repo, fetched| {
        common::commit_on(repo, data, clock, "merge", fetched.remote_head.clone())?;
        n += 1;
        fetch(&transport(), &a.repo)?;
        let h = a.repo.tracking_head()?.unwrap();
        let old = a.repo.local_head()?;
        a.repo.set_local_head(old.as_ref(), &h)?;
        a.edit(0, &format!("A {n}"));
        a.commit("A")?;
        push(&transport(), &a.repo)?;
        Ok(())
    })
    .unwrap_err();
    assert!(
        matches!(err, SyncError::RetryExhausted { attempts: 3 }),
        "{err}"
    );
    assert_eq!(n, 2);
    // B's edit is still committed locally (contained in the local head).
    let head = b.repo.local_head().unwrap().unwrap();
    assert!(b.repo.is_ancestor(&b_commit, &head).unwrap());
    // The next sync goes through.
    fetch(&transport(), &b.repo).unwrap();
    let remote = b.repo.tracking_head().unwrap();
    b.commit_with_merge("merge", remote).unwrap();
    assert!(matches!(
        push(&transport(), &b.repo).unwrap(),
        PushOutcome::Pushed(_)
    ));
}

#[test]
fn interrupted_fetch_changes_nothing_and_can_be_repeated() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url, _a) = leader(tmp.path());
    let data = fixture_data();
    let dir = tmp.path().join("b");
    let repo = LibraryRepo::init(&dir, &url, data.library.band.id).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let reports = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (f2, r2) = (flag.clone(), reports.clone());
    let t = Git2Transport::new()
        .with_cancel_flag(flag.clone())
        .with_progress(Box::new(move |p| {
            if matches!(p, TransferProgress::Receiving { .. }) {
                r2.fetch_add(1, Ordering::SeqCst);
                f2.store(true, Ordering::SeqCst); // cancel mid-transfer
            }
        }));
    let err = fetch(&t, &repo).unwrap_err();
    assert!(matches!(err, SyncError::Cancelled), "{err}");
    assert!(reports.load(Ordering::SeqCst) >= 1, "progress was reported");
    assert_eq!(repo.tracking_head().unwrap(), None);
    assert_eq!(repo.state().unwrap().last_seen_remote(), None);
    assert_eq!(repo.local_head().unwrap(), None);
    // Again, uninterrupted.
    flag.store(false, Ordering::SeqCst);
    let f = fetch(&transport(), &repo).unwrap();
    assert!(f.remote_head.is_some() && f.inspection.unwrap().is_writable());
}

#[test]
fn interrupted_push_can_be_repeated() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare_repo, url, mut a) = leader(tmp.path());
    let before = remote_main(&bare_repo);

    // 1. Cancelled before the upload.
    a.edit(0, "push 1");
    let c1 = a.commit("c1").unwrap().head().clone();
    let flag = Arc::new(AtomicBool::new(true));
    let t = Git2Transport::new().with_cancel_flag(flag);
    assert!(matches!(push(&t, &a.repo), Err(SyncError::Cancelled)));
    assert_eq!(remote_main(&bare_repo), before);
    assert_eq!(
        push(&transport(), &a.repo).unwrap(),
        PushOutcome::Pushed(c1.clone())
    );

    // 2. Objects reached the remote, the ref update did not (connection lost at the end).
    a.edit(0, "push 2");
    let c2 = a.commit("c2").unwrap().head().clone();
    {
        let git = git2::Repository::open(a.repo.workdir()).unwrap();
        let mut r = git.remote_anonymous(url.as_str()).unwrap();
        r.push(&["refs/heads/main:refs/heads/partial"], None)
            .unwrap();
        bare_repo
            .find_reference("refs/heads/partial")
            .unwrap()
            .delete()
            .unwrap();
    }
    assert_eq!(remote_main(&bare_repo).as_deref(), Some(c1.as_str()));
    assert_eq!(
        push(&transport(), &a.repo).unwrap(),
        PushOutcome::Pushed(c2.clone())
    );

    // 3. The push succeeded but the app died before recording it.
    a.edit(0, "push 3");
    let c3 = a.commit("c3").unwrap().head().clone();
    push(&transport(), &a.repo).unwrap();
    let git = git2::Repository::open(a.repo.workdir()).unwrap();
    git.reference(
        "refs/remotes/origin/main",
        git2::Oid::from_str(c2.as_str()).unwrap(),
        true,
        "test",
    )
    .unwrap();
    let state_path = a.repo.git_dir().join(cs_sync::state::STATE_FILE);
    let text = std::fs::read_to_string(&state_path).unwrap();
    std::fs::write(&state_path, text.replace(c3.as_str(), c2.as_str())).unwrap();
    assert_eq!(a.repo.last_seen_remote().unwrap(), Some(c2));
    assert_eq!(
        push(&transport(), &a.repo).unwrap(),
        PushOutcome::Pushed(c3.clone())
    );
    assert_eq!(a.repo.last_seen_remote().unwrap(), Some(c3.clone()));
    assert_eq!(remote_main(&bare_repo).as_deref(), Some(c3.as_str()));
}

#[test]
fn remote_rewrite_is_detected_on_fetch_and_push() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare_repo, url, mut a) = leader(tmp.path());
    let c1 = a.repo.local_head().unwrap().unwrap();
    a.edit(0, "second");
    let c2 = a.commit("c2").unwrap().head().clone();
    push(&transport(), &a.repo).unwrap();
    let mut b = join(tmp.path(), &url, "b");
    assert_eq!(b.repo.last_seen_remote().unwrap(), Some(c2.clone()));

    // Reset back to an ancestor (a force push of old history).
    force_remote(&bare_repo, Some(&c1));
    let err = fetch(&transport(), &b.repo).unwrap_err();
    match &err {
        SyncError::RemoteRewritten { last_seen, remote } => {
            assert_eq!(last_seen, &c2);
            assert_eq!(remote.as_ref(), Some(&c1));
        }
        other => panic!("{other}"),
    }
    // Nothing adopted.
    assert_eq!(b.repo.tracking_head().unwrap(), Some(c2.clone()));
    assert_eq!(b.repo.last_seen_remote().unwrap(), Some(c2.clone()));
    assert_eq!(b.repo.local_head().unwrap(), Some(c2.clone()));
    // A push on top of c2 is refused as well, and the remote stays as the rewriter left it.
    b.edit(2, "B after rewrite");
    b.commit("c3").unwrap();
    assert!(matches!(
        push(&transport(), &b.repo),
        Err(SyncError::RemoteRewritten { .. })
    ));
    assert_eq!(remote_main(&bare_repo).as_deref(), Some(c1.as_str()));

    // An unrelated history (another root commit) pushed with force.
    let mut rogue = device(&tmp.path().join("rogue"), &url);
    rogue.edit(0, "rogue");
    rogue.commit("rogue root").unwrap();
    {
        let git = git2::Repository::open(rogue.repo.workdir()).unwrap();
        let mut r = git.remote_anonymous(url.as_str()).unwrap();
        r.push(&["+refs/heads/main:refs/heads/main"], None).unwrap();
    }
    assert!(matches!(
        fetch(&transport(), &b.repo),
        Err(SyncError::RemoteRewritten { .. })
    ));

    // Branch deleted.
    force_remote(&bare_repo, None);
    match fetch(&transport(), &b.repo).unwrap_err() {
        SyncError::RemoteRewritten { remote: None, .. } => {}
        other => panic!("{other}"),
    }
    assert!(matches!(
        push(&transport(), &b.repo),
        Err(SyncError::RemoteRewritten { remote: None, .. })
    ));
    assert_eq!(b.repo.last_seen_remote().unwrap(), Some(c2));
}

#[test]
fn push_without_merging_the_seen_remote_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url, mut a) = leader(tmp.path());
    let mut b = join(tmp.path(), &url, "b");
    a.edit(0, "A");
    a.commit("A").unwrap();
    push(&transport(), &a.repo).unwrap();
    b.edit(1, "B");
    b.commit("B").unwrap();
    fetch(&transport(), &b.repo).unwrap(); // seen, not merged
    assert!(matches!(
        push(&transport(), &b.repo),
        Err(SyncError::NeedsMerge { .. })
    ));
}

#[test]
fn open_and_init_refuse_foreign_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url) = bare(&tmp.path().join("r.git"));
    let band = fixture_data().library.band.id;
    let plain = tmp.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(plain.join("x.txt"), "x").unwrap();
    assert!(matches!(
        LibraryRepo::init(&plain, &url, band),
        Err(SyncError::DirectoryNotEmpty(_))
    ));
    assert!(matches!(
        LibraryRepo::open(&plain, RemotePolicy::WITH_LOCAL),
        Err(SyncError::NotALibrary { .. })
    ));
    let other_git = tmp.path().join("other");
    git2::Repository::init(&other_git).unwrap();
    assert!(matches!(
        LibraryRepo::open(&other_git, RemotePolicy::WITH_LOCAL),
        Err(SyncError::NotALibrary { .. })
    ));
}

#[test]
fn insteadof_rewrite_in_git_config_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url, a) = leader(tmp.path());
    let (other_bare, other) = bare(&tmp.path().join("elsewhere.git"));
    let git = git2::Repository::open(a.repo.workdir()).unwrap();
    git.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str(&format!("url.{}.insteadOf", other.as_str()), url.as_str())
        .unwrap();
    assert!(matches!(
        fetch(&transport(), &a.repo),
        Err(SyncError::RemoteUrlRewritten)
    ));
    assert!(matches!(
        transport().remote_head(&a.repo),
        Err(SyncError::RemoteUrlRewritten)
    ));
    assert_eq!(remote_main(&other_bare), None);
}

#[test]
fn hooks_planted_in_the_clone_never_run() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url) = bare(&tmp.path().join("r.git"));
    let mut d = device(&tmp.path().join("d"), &url);
    let marker = tmp.path().join("hook-ran");
    let hooks = d.repo.git_dir().join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let m = marker.to_string_lossy().replace('\\', "/");
    for h in [
        "pre-commit",
        "post-commit",
        "pre-push",
        "reference-transaction",
        "post-checkout",
        "post-merge",
    ] {
        let p = hooks.join(h);
        std::fs::write(&p, format!("#!/bin/sh\ntouch '{m}'\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    fetch(&transport(), &d.repo).unwrap();
    d.commit("c").unwrap();
    push(&transport(), &d.repo).unwrap();
    fetch(&transport(), &d.repo).unwrap();
    assert!(!marker.exists());
}

#[test]
fn line_endings_and_attributes_never_change_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let (_bare, url) = bare(&tmp.path().join("r.git"));
    let mut a = device(&tmp.path().join("a"), &url);
    // Hostile local settings: autocrlf and an eol=crlf attribute in the working copy.
    let git = git2::Repository::open(a.repo.workdir()).unwrap();
    git.config()
        .unwrap()
        .open_level(git2::ConfigLevel::Local)
        .unwrap()
        .set_str("core.autocrlf", "true")
        .unwrap();
    let crlf_asset = b"%PDF-1.4\r\nbinary\r\n\x00\r".to_vec();
    let hash: cs_domain::asset::AssetHash =
        cs_repo_format::sha256_hex(&crlf_asset).parse().unwrap();
    let asset = cs_repo_format::AssetFile {
        hash: hash.clone(),
        path: format!("assets/{hash}.pdf"),
        file_name: format!("{hash}.pdf"),
        size_bytes: crlf_asset.len() as u64,
    };
    let src = std::collections::BTreeMap::from([(hash.clone(), crlf_asset.clone())]);
    a.repo
        .commit_assets(
            std::slice::from_ref(&asset),
            &src,
            &common::meta(&a.data, 0, "asset"),
        )
        .unwrap();
    let head = a.commit("records").unwrap().head().clone();
    std::fs::write(a.repo.workdir().join(".gitattributes"), "* text eol=crlf\n").unwrap();
    let tree = git
        .find_commit(git2::Oid::from_str(head.as_str()).unwrap())
        .unwrap()
        .tree()
        .unwrap();
    for (path, bytes) in a.export().files() {
        let blob = git
            .find_blob(tree.get_path(std::path::Path::new(path)).unwrap().id())
            .unwrap();
        assert_eq!(blob.content(), bytes.as_slice());
        assert!(!blob.content().contains(&b'\r'), "{path}");
    }
    push(&transport(), &a.repo).unwrap();
    // The other device receives the exact bytes.
    let data = fixture_data();
    let (b, f) = clone_library(
        &transport(),
        &url,
        &tmp.path().join("b"),
        data.library.band.id,
    )
    .unwrap();
    // The CRLF asset has no record: reported as an orphan (harmless), bytes intact.
    let insp = f.inspection.unwrap();
    assert!(insp.is_writable());
    let bgit = git2::Repository::open(b.workdir()).unwrap();
    let btree = bgit
        .find_commit(git2::Oid::from_str(head.as_str()).unwrap())
        .unwrap()
        .tree()
        .unwrap();
    let blob = bgit
        .find_blob(
            btree
                .get_path(std::path::Path::new(&asset.path))
                .unwrap()
                .id(),
        )
        .unwrap();
    assert_eq!(blob.content(), crlf_asset.as_slice());
}

/// Windows path length. libgit2 refuses any repository whose `.git` path plus 92 characters
/// (`objects/pack/pack-<64 hex>.pack.lock`) exceeds MAX_PATH (260), on init and on open,
/// whatever `core.longpaths` says. So a working copy path may have at most about 162
/// characters; below that every object, ref and layout file path stays under 260. The app's
/// clone path (`%APPDATA%/de.centerstage.desktop/bands/<uuid>/library`) is about 110.
#[cfg(windows)]
#[test]
fn windows_path_length_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let base_len = tmp.path().as_os_str().len();
    let at = |len: usize, name: &str| {
        tmp.path().join(format!(
            "{}{name}",
            "x".repeat(len - base_len - 1 - name.len())
        ))
    };
    let (_bare, url) = bare(&tmp.path().join("r.git"));
    // 160 characters: works end to end.
    let wc = at(160, "a");
    assert_eq!(wc.as_os_str().len(), 160);
    let mut a = device(&wc, &url);
    a.commit("c").unwrap();
    push(&transport(), &a.repo).unwrap();
    let data = fixture_data();
    let (b, f) = clone_library(&transport(), &url, &at(160, "b"), data.library.band.id).unwrap();
    assert!(f.inspection.unwrap().is_writable());
    assert_eq!(b.local_head().unwrap(), a.repo.local_head().unwrap());
    // 200 characters: refused with an error, never half-initialized.
    let too_long = at(200, "c");
    let err = LibraryRepo::init(&too_long, &url, data.library.band.id).unwrap_err();
    assert!(
        matches!(err, SyncError::LocalStorage(ref m) if m.contains("path too long")),
        "{err}"
    );
    assert!(LibraryRepo::open(&too_long, RemotePolicy::WITH_LOCAL).is_err());
}
