//! Fetch barriers (ADR-0011, T5): hostile trees written straight into the "host" (raw tree
//! objects, so names git itself would refuse are possible), then fetched by a member.

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

mod common;

use common::{Device, bare, device, fixture_data, transport};
use cs_repo_format::IssueKind;
use cs_sync::{CommitId, LibraryRepo, SyncError, clone_library, fetch, push};
use git2::{ObjectType, Oid, Repository};

const UPPER: &str = "0193C3F0-0000-7000-8000-0000000000FF";
const NEW_ID: &str = "0193c3f0-0000-7000-8000-0000000000fe";

struct Host {
    _tmp: tempfile::TempDir,
    bare: Repository,
    member: LibraryRepo,
    leader: Device,
}

/// Leader pushes the fixture library; a member clones it.
fn host() -> Host {
    let tmp = tempfile::tempdir().unwrap();
    let (bare_repo, url) = bare(&tmp.path().join("remote.git"));
    let mut leader = device(&tmp.path().join("leader"), &url);
    leader.commit("Band library created").unwrap();
    push(&transport(), &leader.repo).unwrap();
    let (member, f) = clone_library(
        &transport(),
        &url,
        &tmp.path().join("member"),
        fixture_data().library.band.id,
    )
    .unwrap();
    assert!(f.inspection.unwrap().is_writable());
    Host {
        _tmp: tmp,
        bare: bare_repo,
        member,
        leader,
    }
}

type Entry = (u32, Vec<u8>, Oid);

fn entries_of(repo: &Repository, tree: Oid) -> Vec<Entry> {
    let t = repo.find_tree(tree).unwrap();
    t.iter()
        .map(|e| {
            (
                u32::try_from(e.filemode()).unwrap(),
                e.name_bytes().to_vec(),
                e.id(),
            )
        })
        .collect()
}

/// Writes a raw tree object (no name validation), in Git's order.
fn raw_tree(repo: &Repository, mut entries: Vec<Entry>) -> Oid {
    entries.sort_by_key(|(mode, name, _)| {
        let mut k = name.clone();
        if *mode == 0o040_000 {
            k.push(b'/');
        }
        k
    });
    let mut bytes = Vec::new();
    for (mode, name, oid) in entries {
        bytes.extend_from_slice(format!("{mode:o} ").as_bytes());
        bytes.extend_from_slice(&name);
        bytes.push(0);
        bytes.extend_from_slice(oid.as_bytes());
    }
    repo.odb().unwrap().write(ObjectType::Tree, &bytes).unwrap()
}

fn blob(repo: &Repository, bytes: &[u8]) -> Oid {
    repo.blob(bytes).unwrap()
}

fn head_tree(repo: &Repository) -> (git2::Commit<'_>, Oid) {
    let c = repo
        .find_commit(repo.refname_to_id("refs/heads/main").unwrap())
        .unwrap();
    let t = c.tree_id();
    (c, t)
}

/// Replaces (or adds) `name` in the subtree `folder` of `root`.
fn with_in_folder(repo: &Repository, root: Oid, folder: &str, add: Vec<Entry>) -> Oid {
    let mut top = entries_of(repo, root);
    let i = top
        .iter()
        .position(|(_, n, _)| n == folder.as_bytes())
        .unwrap();
    let mut sub = entries_of(repo, top[i].2);
    for e in add {
        sub.retain(|(_, n, _)| *n != e.1);
        sub.push(e);
    }
    top[i].2 = raw_tree(repo, sub);
    raw_tree(repo, top)
}

fn commit_on_host(repo: &Repository, tree: Oid) -> CommitId {
    let (parent, _) = head_tree(repo);
    let sig =
        git2::Signature::new("Rogue", "rogue@example.invalid", &git2::Time::new(0, 0)).unwrap();
    let tree = repo.find_tree(tree).unwrap();
    let oid = repo
        .commit(
            Some("refs/heads/main"),
            &sig,
            &sig,
            "rogue",
            &tree,
            &[&parent],
        )
        .unwrap();
    oid.to_string().parse().unwrap()
}

fn has(issues: &[cs_repo_format::ImportIssue], path: &str, pred: fn(&IssueKind) -> bool) -> bool {
    issues.iter().any(|i| i.path == path && pred(&i.kind))
}

#[test]
fn hostile_names_modes_and_foreign_files_are_reported_never_read() {
    let h = host();
    let r = &h.bare;
    let (_, root) = head_tree(r);
    let b = blob(r, b"#!/bin/sh\necho pwned\n");
    let hooks = raw_tree(r, vec![(0o100_755, b"post-checkout".to_vec(), b)]);
    let dotgit = raw_tree(r, vec![(0o040_000, b"hooks".to_vec(), hooks)]);
    let root = with_in_folder(
        r,
        root,
        "songs",
        vec![
            (0o100_644, b"CON.json".to_vec(), b),
            (0o100_644, b"a:b.json".to_vec(), b),
            (0o100_644, format!("{UPPER}.json").into_bytes(), b),
            (
                0o120_000,
                format!("{NEW_ID}.json").into_bytes(),
                blob(r, b"../../../outside"),
            ),
        ],
    );
    let mut top = entries_of(r, root);
    top.extend([
        (0o100_644, b"..".to_vec(), b),
        (0o040_000, b".git".to_vec(), dotgit),
        (0o040_000, b".GIT".to_vec(), dotgit),
        (0o040_000, b"hooks".to_vec(), hooks),
        (0o100_644, b"README.md".to_vec(), b),
        (0o100_644, b"nul".to_vec(), b),
        (0o120_000, b"link".to_vec(), blob(r, b"/etc/passwd")),
        (
            0o160_000,
            b"sub".to_vec(),
            Oid::from_str(&"1".repeat(40)).unwrap(),
        ),
    ]);
    let tree = raw_tree(r, top);
    let c = commit_on_host(r, tree);

    let f = fetch(&transport(), &h.member).unwrap();
    assert_eq!(f.remote_head, Some(c));
    let insp = f.inspection.unwrap();
    let issues = &insp.outcome.issues;
    let unsafe_path = |k: &IssueKind| matches!(k, IssueKind::UnsafePath(_));
    for p in [
        "..",
        ".git",
        ".GIT",
        "nul",
        "songs/CON.json",
        "songs/a:b.json",
    ] {
        assert!(has(issues, p, unsafe_path), "{p}: {issues:?}");
    }
    assert!(has(issues, "README.md", |k| *k == IssueKind::OutsideLayout));
    assert!(has(issues, "hooks", |k| *k == IssueKind::OutsideLayout));
    assert!(has(issues, "link", |k| *k == IssueKind::Symlink));
    assert!(has(issues, &format!("songs/{NEW_ID}.json"), |k| *k
        == IssueKind::Symlink));
    assert!(has(issues, "sub", |k| *k == IssueKind::SpecialFile));
    assert!(has(issues, &format!("songs/{UPPER}.json"), |k| *k
        == IssueKind::InvalidName));
    // All harmless: the library stays writable and its data is the leader's.
    assert!(
        insp.is_writable(),
        "{:?}",
        insp.outcome.write_blockers().collect::<Vec<_>>()
    );
    assert_eq!(
        cs_repo_format::export(&insp.outcome.data).unwrap(),
        h.leader.export()
    );
    // Nothing was written into the working copy (only `.git`).
    let names: Vec<_> = std::fs::read_dir(h.member.workdir())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from(".git")]);
    assert!(!h.member.workdir().join("../outside").exists());
}

#[test]
fn damaged_records_and_assets_make_the_library_read_only() {
    let h = host();
    let r = &h.bare;
    let (_, root) = head_tree(r);
    // A song whose id does not match its file name.
    let song = &h.leader.data.library.songs[0];
    let other = &h.leader.data.library.songs[1];
    let files = h.leader.export();
    let song_path = format!("songs/{}.json", song.id);
    let bytes = files.files()[&format!("songs/{}.json", other.id)].clone();
    let root = with_in_folder(
        r,
        root,
        "songs",
        vec![(
            0o100_644,
            format!("{}.json", song.id).into_bytes(),
            blob(r, &bytes),
        )],
    );
    // An oversized record (2 MiB) – never loaded.
    let big = vec![b' '; 2 * 1024 * 1024];
    let root = with_in_folder(
        r,
        root,
        "songs",
        vec![(
            0o100_644,
            format!("{NEW_ID}.json").into_bytes(),
            blob(r, &big),
        )],
    );
    // An asset whose bytes do not match its name (same size).
    let asset = &files.assets()[0];
    let real = std::fs::read(common::fixture_dir().join(&asset.path)).unwrap();
    let mut fake = real.clone();
    fake[0] ^= 0xff;
    let root = with_in_folder(
        r,
        root,
        "assets",
        vec![(
            0o100_644,
            asset.file_name.clone().into_bytes(),
            blob(r, &fake),
        )],
    );
    // A record with the executable bit is read like any file.
    let set = &h.leader.data.library.sets[0];
    let set_name = format!("{}.json", set.id);
    let set_bytes = files.files()[&format!("sets/{set_name}")].clone();
    let root = with_in_folder(
        r,
        root,
        "sets",
        vec![(0o100_755, set_name.into_bytes(), blob(r, &set_bytes))],
    );
    commit_on_host(r, root);

    let f = fetch(&transport(), &h.member).unwrap();
    let insp = f.inspection.unwrap();
    let issues = &insp.outcome.issues;
    assert!(
        has(issues, &song_path, |k| matches!(
            k,
            IssueKind::IdMismatch { .. }
        )),
        "{issues:?}"
    );
    assert!(has(issues, &format!("songs/{NEW_ID}.json"), |k| matches!(
        k,
        IssueKind::TooLarge {
            actual: 2_097_152,
            ..
        }
    )));
    assert!(has(issues, &asset.path, |k| matches!(
        k,
        IssueKind::AssetHashMismatch { .. }
    )));
    assert!(
        !issues.iter().any(|i| i.path.starts_with("sets/")),
        "{issues:?}"
    );
    assert!(!insp.is_writable());
    assert!(!insp.outcome.assets.iter().any(|a| a.path == asset.path));
    // The head is accepted (it is the remote's real history), but marked read-only for merging.
    assert_eq!(h.member.tracking_head().unwrap(), f.remote_head);
}

#[test]
fn asset_size_mismatch_and_missing_asset_are_reported() {
    let h = host();
    let r = &h.bare;
    let (_, root) = head_tree(r);
    let files = h.leader.export();
    let a0 = &files.assets()[0];
    let a1 = &files.assets()[1];
    let mut top = entries_of(r, root);
    let i = top.iter().position(|(_, n, _)| n == b"assets").unwrap();
    let mut assets = entries_of(r, top[i].2);
    assets.retain(|(_, n, _)| *n != a1.file_name.as_bytes());
    let pos = assets
        .iter()
        .position(|(_, n, _)| *n == a0.file_name.as_bytes())
        .unwrap();
    assets[pos].2 = blob(r, b"short");
    top[i].2 = raw_tree(r, assets);
    commit_on_host(r, raw_tree(r, top));
    let insp = fetch(&transport(), &h.member).unwrap().inspection.unwrap();
    let issues = &insp.outcome.issues;
    assert!(
        has(issues, &a0.path, |k| matches!(
            k,
            IssueKind::AssetSizeMismatch { .. }
        )),
        "{issues:?}"
    );
    assert!(has(issues, &format!("asset-meta/{}.json", a1.hash), |k| *k
        == IssueKind::MissingAssetFile));
    // The third asset is fine and verified.
    let a2 = &files.assets()[2];
    assert!(insp.outcome.assets.iter().any(|a| a.path == a2.path));
    assert!(!insp.is_writable());
}

#[test]
fn unreadable_content_is_rejected_and_nothing_is_adopted() {
    let h = host();
    let r = &h.bare;
    let before = h.member.tracking_head().unwrap();
    let (_, root) = head_tree(r);
    // Manifest of another band.
    let manifest = h.leader.export().files()["manifest.json"].clone();
    let text = String::from_utf8(manifest).unwrap();
    let band = h.leader.data.library.band.id.to_string();
    let other = format!("{}9", &band[..band.len() - 1]);
    let other = if other == band {
        format!("{}8", &band[..band.len() - 1])
    } else {
        other
    };
    let mut top = entries_of(r, root);
    for e in &mut top {
        if e.1 == b"manifest.json" {
            e.2 = blob(r, text.replace(&band, &other).as_bytes());
        }
    }
    commit_on_host(r, raw_tree(r, top));
    let err = fetch(&transport(), &h.member).unwrap_err();
    assert!(
        matches!(err, SyncError::RemoteContentRejected { .. }),
        "{err}"
    );
    assert_eq!(h.member.tracking_head().unwrap(), before);
    assert_eq!(h.member.state().unwrap().last_seen_remote(), before);

    // Manifest missing.
    let (_, root) = head_tree(r);
    let mut top = entries_of(r, root);
    top.retain(|e| e.1 != b"manifest.json");
    commit_on_host(r, raw_tree(r, top));
    assert!(matches!(
        fetch(&transport(), &h.member),
        Err(SyncError::RemoteContentRejected { .. })
    ));
    assert_eq!(h.member.tracking_head().unwrap(), before);
}
