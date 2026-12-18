//! Shared helpers: synthetic band data from `tests/fixtures/repos/small` (generated, no real
//! data), local bare repositories, clones that edit / commit like the app.

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report
#![allow(dead_code)] // not every test file uses every helper

pub mod fake_local;

use std::path::{Path, PathBuf};

use cs_domain::id::MemberId;
use cs_repo_format::{BandData, DirAssetSource, ExportFiles, export, import_dir, write_to_dir};
use cs_sync::{
    CommitIdentity, CommitMeta, CommitOutcome, Git2Transport, LibraryRepo, RemoteUrl, SyncError,
};

pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/repos/small")
}

/// The synthetic `small` fixture library.
pub fn fixture_data() -> BandData {
    let outcome = import_dir(&fixture_dir(), None).expect("fixture imports");
    assert!(outcome.is_writable(), "{:?}", outcome.issues);
    outcome.data
}

pub fn member(data: &BandData) -> MemberId {
    data.library.members[0].id
}

pub fn meta(data: &BandData, n: i64, msg: &str) -> CommitMeta {
    CommitMeta {
        identity: CommitIdentity::member(member(data), "Synthetic Member"),
        message: msg.to_owned(),
        time_unix_s: 1_800_000_000 + n,
        merge_parent: None,
    }
}

/// An empty bare repository (the "host").
pub fn bare(dir: &Path) -> (git2::Repository, RemoteUrl) {
    let repo = git2::Repository::init_bare(dir).expect("bare init");
    let url = RemoteUrl::local(dir).expect("local remote");
    (repo, url)
}

pub fn transport() -> Git2Transport {
    Git2Transport::new()
}

/// One device: a working copy plus the band data the app holds in its DB.
pub struct Device {
    pub repo: LibraryRepo,
    pub data: BandData,
    pub clock: i64,
}

impl Device {
    pub fn new(repo: LibraryRepo, data: BandData) -> Self {
        Self {
            repo,
            data,
            clock: 0,
        }
    }

    pub fn export(&self) -> ExportFiles {
        export(&self.data).expect("export")
    }

    /// Writes the export into the working copy (as the app does) and commits it.
    pub fn commit(&mut self, msg: &str) -> Result<CommitOutcome, SyncError> {
        self.commit_with_merge(msg, None)
    }

    pub fn commit_with_merge(
        &mut self,
        msg: &str,
        merge_parent: Option<cs_sync::CommitId>,
    ) -> Result<CommitOutcome, SyncError> {
        commit_on(&self.repo, &self.data, &mut self.clock, msg, merge_parent)
    }

    /// Changes the title of song `i`.
    pub fn edit(&mut self, i: usize, title: &str) {
        title.clone_into(&mut self.data.library.songs[i].title);
    }
}

/// A fresh, empty working copy for the fixture band.
pub fn device(dir: &Path, remote: &RemoteUrl) -> Device {
    let data = fixture_data();
    let repo = LibraryRepo::init(dir, remote, data.library.band.id).expect("init");
    Device::new(repo, data)
}

/// Sets `refs/heads/main` of the bare repository (a force push / reset by someone else).
pub fn force_remote(bare: &git2::Repository, to: Option<&cs_sync::CommitId>) {
    match to {
        Some(c) => {
            bare.reference(
                "refs/heads/main",
                git2::Oid::from_str(c.as_str()).unwrap(),
                true,
                "test: force",
            )
            .unwrap();
        }
        None => bare
            .find_reference("refs/heads/main")
            .unwrap()
            .delete()
            .unwrap(),
    }
}

pub fn remote_main(bare: &git2::Repository) -> Option<String> {
    bare.refname_to_id("refs/heads/main")
        .ok()
        .map(|o| o.to_string())
}

/// Writes `data`'s export into the working copy (as the app does) and commits it.
pub fn commit_on(
    repo: &LibraryRepo,
    data: &BandData,
    clock: &mut i64,
    msg: &str,
    merge_parent: Option<cs_sync::CommitId>,
) -> Result<CommitOutcome, SyncError> {
    let files = export(data).expect("export");
    write_to_dir(
        repo.workdir(),
        &files,
        &DirAssetSource::new(fixture_dir().join("assets")),
    )
    .expect("write files");
    *clock += 1;
    let mut m = meta(data, *clock, msg);
    m.merge_parent = merge_parent;
    repo.commit_export(
        &files,
        &DirAssetSource::new(repo.workdir().join("assets")),
        &m,
    )
}
