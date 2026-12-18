//! Import preview and selective commit (M3.2b) against temp dirs with synthetic fixtures
//! (`cs-fixture-gen`); local modifications are made in the tests. No real data.

use std::path::{Path, PathBuf};

use cs_app::assets;
use cs_app::import::{
    ChildKind, ImportFailure, ImportPreview, ImportReport, ImportSelection, ItemStatus,
    PreviewItem, Resolution, SelectedItem, prepare,
};
use cs_domain::id::{ArrangementId, PageId, SongId};
use cs_domain::key::KeyNotation;
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{GeneratedBand, Spec, generate};
use cs_store::Store;

fn small_band() -> GeneratedBand {
    generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("a band")
}

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    store: Store,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path().to_path_buf();
        let data = root.join("data");
        std::fs::create_dir_all(&data).expect("data");
        let store = Store::open(data.join("db.sqlite3")).expect("store");
        Self {
            _tmp: tmp,
            root,
            data,
            store,
        }
    }

    fn repo(&self, name: &str, band: &GeneratedBand) -> PathBuf {
        let dir = self.root.join(name);
        band.write_repo(&dir).expect("repo");
        dir
    }

    fn asset_dir(&self, band: &GeneratedBand) -> PathBuf {
        assets::band_dir(&self.data, band.data.library.band.id)
    }

    fn preview(&self, repo: &Path) -> ImportPreview {
        prepare(repo, None)
            .expect("prepare")
            .preview(&self.store)
            .expect("preview")
    }

    fn commit_all_new(&self, repo: &Path, band: &GeneratedBand) -> ImportReport {
        prepare(repo, None)
            .expect("prepare")
            .commit(&self.store, &self.asset_dir(band), "test DB")
            .expect("commit")
    }

    fn select(
        &self,
        repo: &Path,
        band: &GeneratedBand,
        items: Vec<SelectedItem>,
        suffix: Option<&str>,
    ) -> Result<ImportReport, ImportFailure> {
        let revision = self.preview(repo).revision;
        prepare(repo, None).expect("prepare").commit_selected(
            &self.store,
            &self.asset_dir(band),
            "test DB",
            &ImportSelection {
                revision,
                items,
                copy_title_suffix: suffix.map(str::to_owned),
            },
        )
    }

    fn library(&self, band: &GeneratedBand) -> Option<BandLibrary> {
        self.store
            .read(|r| match r.load_library(band.data.library.band.id) {
                Ok(l) => Ok(Some(l)),
                Err(cs_store::StoreError::NotFound(_)) => Ok(None),
                Err(e) => Err(e),
            })
            .expect("load")
    }
}

fn pick(id: String, resolution: Option<Resolution>) -> SelectedItem {
    SelectedItem { id, resolution }
}

fn song_item(id: SongId) -> String {
    format!("song:{id}")
}

fn all_items(p: &ImportPreview) -> Vec<&PreviewItem> {
    p.band_settings
        .items
        .iter()
        .chain(&p.members.items)
        .chain(&p.songs.items)
        .chain(&p.sets.items)
        .chain(&p.shows.items)
        .collect()
}

fn item<'a>(p: &'a ImportPreview, id: &str) -> &'a PreviewItem {
    all_items(p)
        .into_iter()
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("item {id}"))
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    files
}

/// Songs ordered by ID with at least one page.
fn songs_with_pages(lib: &BandLibrary) -> Vec<SongId> {
    lib.songs
        .iter()
        .filter(|s| {
            lib.arrangements
                .iter()
                .any(|a| a.song_id == s.id && !a.page_ids.is_empty())
        })
        .map(|s| s.id)
        .collect()
}

fn first_page_of(lib: &BandLibrary, song: SongId) -> (ArrangementId, PageId) {
    let a = lib
        .arrangements
        .iter()
        .find(|a| a.song_id == song && !a.page_ids.is_empty())
        .expect("arrangement with pages");
    (a.id, a.page_ids[0])
}

#[test]
fn first_preview_is_all_new_and_default_commit_imports_everything() {
    let env = Env::new();
    let band = small_band();
    let lib = &band.data.library;
    let repo = env.repo("repo", &band);

    let p = env.preview(&repo);
    assert!(!p.band_exists_locally);
    assert_eq!(p.band.id, lib.band.id.to_string());
    assert_eq!(p.songs.counts.new, lib.songs.len());
    assert_eq!(p.sets.counts.new, lib.sets.len());
    assert_eq!(p.shows.counts.new, lib.shows.len());
    assert_eq!(p.members.counts.new, lib.members.len());
    assert_eq!(p.band_settings.counts.new, 1);
    assert!(all_items(&p).iter().all(|i| i.status == ItemStatus::New));
    assert!(env.library(&band).is_none(), "preview writes nothing");

    let report = env.commit_all_new(&repo, &band);
    let outcome = report.selection.expect("outcome");
    assert_eq!(
        outcome.added,
        1 + lib.members.len() + lib.songs.len() + lib.sets.len() + lib.shows.len()
    );
    assert_eq!(report.asset_files_copied, band.assets.len());
    assert_eq!(env.library(&band).as_ref(), Some(lib));

    let again = env.preview(&repo);
    assert!(again.band_exists_locally);
    assert!(
        all_items(&again)
            .iter()
            .all(|i| i.status == ItemStatus::Unchanged)
    );
    assert_ne!(again.revision, p.revision);
}

/// Imports the fixture, then edits song 0 locally and song 1 in the folder, removes the last
/// show from the folder. Returns (env, original band, changed band, repo of the changed band).
fn diverged() -> (Env, GeneratedBand, GeneratedBand, PathBuf) {
    let env = Env::new();
    let band = small_band();
    let repo = env.repo("repo", &band);
    env.commit_all_new(&repo, &band);

    let songs = songs_with_pages(&band.data.library);
    let (s0, s1) = (songs[0], songs[1]);
    let bid = band.data.library.band.id;
    env.store
        .write(move |w| {
            let mut s = w.get_song(bid, s0)?.expect("song 0");
            s.title = "Locally renamed".into();
            w.upsert_song(bid, &s)
        })
        .expect("local edit");

    let mut changed = band.clone();
    let l = &mut changed.data.library;
    let song = l.songs.iter_mut().find(|s| s.id == s1).expect("song 1");
    song.artist = Some("Incoming Artist".into());
    let (_, page) = first_page_of(l, s1);
    let page = l.pages.iter_mut().find(|p| p.id == page).expect("page");
    page.style.font_size_px += 2;
    l.shows.pop().expect("a show");
    let repo2 = env.repo("repo2", &changed);
    (env, band, changed, repo2)
}

#[test]
fn statuses_and_diff_summary() {
    let (env, band, _, repo) = diverged();
    let lib = &band.data.library;
    let songs = songs_with_pages(lib);
    let p = env.preview(&repo);

    let s0 = item(&p, &song_item(songs[0]));
    assert_eq!(s0.status, ItemStatus::Changed);
    let c0 = s0.changes.as_ref().expect("changes");
    assert_eq!(c0.fields, vec!["title".to_owned()]);
    assert!(c0.children.is_empty());
    assert_eq!(
        s0.label,
        lib.songs
            .iter()
            .find(|s| s.id == songs[0])
            .expect("present")
            .title
    );

    let s1 = item(&p, &song_item(songs[1]));
    assert_eq!(s1.status, ItemStatus::Changed);
    let c1 = s1.changes.as_ref().expect("changes");
    assert_eq!(c1.fields, vec!["artist".to_owned()]);
    assert_eq!(c1.children.len(), 1);
    assert_eq!(c1.children[0].kind, ChildKind::Page);
    assert_eq!(
        (
            c1.children[0].added,
            c1.children[0].changed,
            c1.children[0].local_only
        ),
        (0, 1, 0)
    );
    assert!(s1.contents.expect("contents").pages > 0);

    let gone = lib.shows.last().expect("show");
    let show = item(&p, &format!("show:{}", gone.id));
    assert_eq!(show.status, ItemStatus::LocalOnly);
    assert_eq!(p.shows.counts.local_only, 1);
    assert_eq!(p.songs.counts.changed, 2);
    assert_eq!(p.songs.counts.unchanged, lib.songs.len() - 2);

    // JSON shape for the UI.
    let json = serde_json::to_value(&p).expect("json");
    assert_eq!(json["songs"]["counts"]["localOnly"], 0);
    let s0_json = json["songs"]["items"]
        .as_array()
        .expect("present")
        .iter()
        .find(|i| i["id"] == song_item(songs[0]))
        .expect("present")
        .clone();
    assert_eq!(s0_json["status"], "changed");
    assert_eq!(s0_json["changes"]["fields"][0], "title");
}

#[test]
fn default_commit_keeps_local_versions_and_never_deletes() {
    let (env, band, _, repo) = diverged();
    let songs = songs_with_pages(&band.data.library);
    let before = env.library(&band).expect("lib");
    let report = env.commit_all_new(&repo, &band);
    let outcome = report.selection.expect("outcome");
    assert_eq!(outcome.kept_local, 2);
    assert_eq!((outcome.added, outcome.replaced), (0, 0));
    let after = env.library(&band).expect("lib");
    assert_eq!(after, before, "nothing overwritten, the removed show stays");
    let s0 = after
        .songs
        .iter()
        .find(|s| s.id == songs[0])
        .expect("present");
    assert_eq!(s0.title, "Locally renamed");
}

#[test]
fn keep_local_keeps_and_take_incoming_replaces() {
    let (env, band, changed, repo) = diverged();
    let songs = songs_with_pages(&band.data.library);
    let report = env
        .select(
            &repo,
            &band,
            vec![
                pick(song_item(songs[0]), Some(Resolution::KeepLocal)),
                pick(song_item(songs[1]), Some(Resolution::TakeIncoming)),
            ],
            None,
        )
        .expect("commit");
    let o = report.selection.expect("outcome");
    assert_eq!((o.kept_local, o.replaced, o.added), (1, 1, 0));
    let after = env.library(&band).expect("lib");
    let s0 = after
        .songs
        .iter()
        .find(|s| s.id == songs[0])
        .expect("present");
    assert_eq!(s0.title, "Locally renamed");
    let s1 = after
        .songs
        .iter()
        .find(|s| s.id == songs[1])
        .expect("present");
    assert_eq!(s1.artist.as_deref(), Some("Incoming Artist"));
    let (_, pid) = first_page_of(&changed.data.library, songs[1]);
    let want = changed.data.library.pages.iter().find(|p| p.id == pid);
    assert_eq!(after.pages.iter().find(|p| p.id == pid), want);
    assert_eq!(
        after.shows.len(),
        band.data.library.shows.len(),
        "local-only show kept"
    );

    // A changed item without resolution is kept local.
    let report = env
        .select(&repo, &band, vec![pick(song_item(songs[0]), None)], None)
        .expect("commit");
    assert_eq!(report.selection.expect("present").kept_local, 1);
    let s0 = env.library(&band).expect("present");
    let s0 = s0
        .songs
        .iter()
        .find(|s| s.id == songs[0])
        .expect("present")
        .clone();
    assert_eq!(s0.title, "Locally renamed");
}

#[test]
fn keep_both_stores_a_copy_with_new_ids() {
    let (env, band, _, repo) = diverged();
    let songs = songs_with_pages(&band.data.library);
    let before = env.library(&band).expect("lib");
    let refused = env
        .select(
            &repo,
            &band,
            vec![pick(song_item(songs[0]), Some(Resolution::KeepBoth))],
            None,
        )
        .expect_err("no suffix");
    assert!(matches!(refused, ImportFailure::Refused(_)));

    let report = env
        .select(
            &repo,
            &band,
            vec![pick(song_item(songs[0]), Some(Resolution::KeepBoth))],
            Some(" (imported)"),
        )
        .expect("commit");
    assert_eq!(report.selection.expect("present").copied, 1);
    let after = env.library(&band).expect("lib");
    assert_eq!(after.songs.len(), before.songs.len() + 1);
    let original = band
        .data
        .library
        .songs
        .iter()
        .find(|s| s.id == songs[0])
        .expect("present");
    let copy = after
        .songs
        .iter()
        .find(|s| s.title == format!("{} (imported)", original.title))
        .expect("copy");
    assert_ne!(copy.id, original.id);
    let local = after
        .songs
        .iter()
        .find(|s| s.id == songs[0])
        .expect("present");
    assert_eq!(local.title, "Locally renamed");
    let orig_arrs = before
        .arrangements
        .iter()
        .filter(|a| a.song_id == songs[0])
        .count();
    let copy_arrs: Vec<_> = after
        .arrangements
        .iter()
        .filter(|a| a.song_id == copy.id)
        .collect();
    assert_eq!(copy_arrs.len(), orig_arrs);
    assert!(
        copy_arrs
            .iter()
            .all(|a| before.arrangements.iter().all(|b| b.id != a.id))
    );
    let song_pages = before
        .pages
        .iter()
        .filter(|p| {
            before
                .arrangements
                .iter()
                .any(|a| a.id == p.arrangement_id && a.song_id == songs[0])
        })
        .count();
    assert_eq!(after.pages.len(), before.pages.len() + song_pages);
    assert!(after.validate_integrity().is_ok());
}

#[test]
fn selecting_a_show_pulls_in_new_dependencies() {
    let env = Env::new();
    let band = small_band();
    let lib = &band.data.library;
    let repo = env.repo("repo", &band);
    let show = lib
        .shows
        .iter()
        .find(|s| !s.sets.is_empty())
        .expect("a show with sets");
    let p = env.preview(&repo);
    let set_id = format!("set:{}", show.sets[0].set_id);
    assert!(
        item(&p, &set_id)
            .needed_by
            .contains(&format!("show:{}", show.id))
    );

    let report = env
        .select(
            &repo,
            &band,
            vec![pick(format!("show:{}", show.id), None)],
            None,
        )
        .expect("commit");
    let o = report.selection.expect("outcome");
    assert!(o.auto_included.contains(&set_id));
    assert!(o.auto_included.contains(&format!("band:{}", lib.band.id)));
    let after = env.library(&band).expect("lib");
    assert_eq!(after.shows.len(), 1);
    let want_songs: std::collections::BTreeSet<SongId> = lib
        .sets
        .iter()
        .filter(|s| show.sets.iter().any(|x| x.set_id == s.id))
        .flat_map(|s| s.entries.iter().map(|e| e.song_id))
        .collect();
    assert_eq!(after.songs.len(), want_songs.len());
    assert!(after.validate_integrity().is_ok());
    // Only the assets of the imported records.
    assert!(after.assets.len() <= lib.assets.len());
    assert_eq!(files_in(&env.asset_dir(&band)).len(), after.assets.len());
}

#[test]
fn inconsistent_or_invalid_selections_are_refused_and_write_nothing() {
    let (env, band, _, repo) = diverged();
    let gone = band.data.library.shows.last().expect("present").id;
    let cases = vec![
        vec![pick(format!("show:{gone}"), None)],
        vec![pick("song:not-an-id".into(), None)],
        vec![pick(format!("song:{}", SongId::new_v7()), None)],
        vec![pick(
            format!("set:{}", band.data.library.sets[0].id),
            Some(Resolution::KeepBoth),
        )],
        vec![
            pick(format!("set:{}", band.data.library.sets[0].id), None),
            pick(format!("set:{}", band.data.library.sets[0].id), None),
        ],
    ];
    for items in cases {
        let err = env
            .select(&repo, &band, items.clone(), Some(" (x)"))
            .expect_err("refused");
        assert!(matches!(err, ImportFailure::Refused(_)), "{items:?}: {err}");
    }

    // A stale preview is refused.
    let stale = env.preview(&repo).revision;
    let bid = band.data.library.band.id;
    let s = band.data.library.songs[0].id;
    env.store
        .write(move |w| {
            let mut song = w.get_song(bid, s)?.expect("present");
            song.notes = Some("edited after the preview".into());
            w.upsert_song(bid, &song)
        })
        .expect("edit");
    let before = env.library(&band).expect("present");
    let err = prepare(&repo, None)
        .expect("present")
        .commit_selected(
            &env.store,
            &env.asset_dir(&band),
            "test DB",
            &ImportSelection {
                revision: stale,
                items: vec![pick(song_item(s), Some(Resolution::TakeIncoming))],
                copy_title_suffix: None,
            },
        )
        .expect_err("stale");
    assert!(matches!(err, ImportFailure::Stale(_)), "{err:?}");
    assert!(err.reason().contains("preview"), "{err}");
    // The desktop maps it to its own code without looking at the text.
    let lib_err = cs_app::library::LibraryError::from(err.clone());
    assert_eq!(lib_err.code(), "stale_preview");
    assert_eq!(lib_err.to_string(), err.to_string());
    assert_eq!(env.library(&band).expect("present"), before);
}

#[test]
fn a_set_needing_a_changed_song_version_is_refused_until_the_song_is_taken() {
    let env = Env::new();
    let band = small_band();
    let repo = env.repo("repo", &band);
    env.commit_all_new(&repo, &band);

    // Folder: a new arrangement of a song (a copy of one with its pages), used by set 0.
    let mut changed = band.clone();
    let l = &mut changed.data.library;
    let si = l
        .sets
        .iter()
        .position(|s| !s.entries.is_empty())
        .expect("a set");
    let entry_song = l.sets[si].entries[0].song_id;
    let base = l
        .arrangements
        .iter()
        .find(|a| a.song_id == entry_song)
        .expect("present")
        .clone();
    let mut arr = base.clone();
    arr.id = ArrangementId::new_v7();
    arr.name = "Acoustic".into();
    let mut new_pages = Vec::new();
    arr.page_ids = base
        .page_ids
        .iter()
        .map(|pid| {
            let mut p = l
                .pages
                .iter()
                .find(|p| p.id == *pid)
                .expect("present")
                .clone();
            p.id = PageId::new_v7();
            p.arrangement_id = arr.id;
            new_pages.push(p.clone());
            p.id
        })
        .collect();
    l.pages.extend(new_pages);
    l.sets[si].entries[0].arrangement_id = Some(arr.id);
    l.arrangements.push(arr);
    l.arrangements.sort_by_key(|a| a.id);
    l.pages.sort_by_key(|p| p.id);
    let set = format!("set:{}", l.sets[si].id);
    let repo2 = env.repo("repo2", &changed);

    let before = env.library(&band).expect("present");
    let err = env
        .select(
            &repo2,
            &band,
            vec![pick(set.clone(), Some(Resolution::TakeIncoming))],
            None,
        )
        .expect_err("inconsistent");
    assert!(err.reason().contains("arrangement"), "{err}");
    assert_eq!(env.library(&band).expect("present"), before);

    env.select(
        &repo2,
        &band,
        vec![
            pick(set, Some(Resolution::TakeIncoming)),
            pick(song_item(entry_song), Some(Resolution::TakeIncoming)),
        ],
        None,
    )
    .expect("consistent");
    let after = env.library(&band).expect("present");
    assert!(after.arrangements.iter().any(|a| a.name == "Acoustic"));
}

#[test]
fn take_incoming_keeps_local_pages_at_the_end() {
    let env = Env::new();
    let band = small_band();
    let repo = env.repo("repo", &band);
    env.commit_all_new(&repo, &band);
    let lib = &band.data.library;
    let song = songs_with_pages(lib)[0];
    let (aid, pid) = first_page_of(lib, song);
    let bid = lib.band.id;
    let mut extra = lib
        .pages
        .iter()
        .find(|p| p.id == pid)
        .expect("present")
        .clone();
    extra.id = PageId::new_v7();
    let extra_id = extra.id;
    env.store
        .write(move |w| {
            let mut a = w.get_arrangement(bid, aid)?.expect("present");
            a.page_ids.push(extra.id);
            w.upsert_arrangement(bid, &a)?;
            w.upsert_page(bid, &extra)
        })
        .expect("local page");

    let p = env.preview(&repo);
    let it = item(&p, &song_item(song));
    assert_eq!(it.status, ItemStatus::Changed);
    let pages = it
        .changes
        .as_ref()
        .expect("present")
        .children
        .iter()
        .find(|c| c.kind == ChildKind::Page)
        .expect("present");
    assert_eq!(pages.local_only, 1);

    let report = env
        .select(
            &repo,
            &band,
            vec![pick(song_item(song), Some(Resolution::TakeIncoming))],
            None,
        )
        .expect("commit");
    assert_eq!(report.selection.expect("present").kept_local_pages, 1);
    let after = env.library(&band).expect("present");
    let a = after
        .arrangements
        .iter()
        .find(|a| a.id == aid)
        .expect("present");
    assert_eq!(a.page_ids.last(), Some(&extra_id));
    assert!(after.pages.iter().any(|p| p.id == extra_id));
}

#[test]
fn a_failed_commit_rolls_back_records_and_asset_files() {
    let env = Env::new();
    let band = small_band();
    let repo = env.repo("repo", &band);
    let lib = &band.data.library;
    // A song that uses an asset.
    let song = lib
        .songs
        .iter()
        .find(|s| {
            lib.pages.iter().any(|p| {
                !p.document.asset_refs().is_empty()
                    && lib
                        .arrangements
                        .iter()
                        .any(|a| a.id == p.arrangement_id && a.song_id == s.id)
            })
        })
        .expect("a song with an asset");
    let revision = env.preview(&repo).revision;
    let prepared = prepare(&repo, None).expect("prepare");
    // The folder changes after the check: every asset file is damaged.
    for entry in walk(&repo.join("assets")) {
        std::fs::write(&entry, b"damaged").expect("damage");
    }
    let err = prepared
        .commit_selected(
            &env.store,
            &env.asset_dir(&band),
            "test DB",
            &ImportSelection {
                revision,
                items: vec![pick(song_item(song.id), None)],
                copy_title_suffix: None,
            },
        )
        .expect_err("refused");
    assert!(matches!(err, ImportFailure::Refused(_)), "{err}");
    assert!(env.library(&band).is_none());
    assert!(files_in(&env.asset_dir(&band)).is_empty());
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// ADR-0018: a different `key_notation` in the folder makes the band item `changed` (field
/// `settings`); it is only taken with an explicit `take_incoming`.
#[test]
fn a_changed_key_notation_is_a_band_settings_change() {
    let env = Env::new();
    let band = small_band();
    let repo = env.repo("repo", &band);
    env.commit_all_new(&repo, &band);

    let mut german = band.clone();
    german.data.library.band.settings.key_notation = KeyNotation::German;
    let repo2 = env.repo("repo2", &german);
    let p = env.preview(&repo2);
    assert_eq!(p.band.key_notation, KeyNotation::German);
    let band_item = format!("band:{}", band.data.library.band.id);
    let it = item(&p, &band_item);
    assert_eq!(it.status, ItemStatus::Changed);
    assert_eq!(
        it.changes.as_ref().expect("changes").fields,
        vec!["settings".to_owned()]
    );
    assert_eq!(p.band_settings.counts.changed, 1);
    assert_eq!(p.songs.counts.changed, 0);

    // Default: kept local.
    env.commit_all_new(&repo2, &band);
    let local = env.library(&band).expect("lib");
    assert_eq!(local.band.settings.key_notation, KeyNotation::English);

    // Taken explicitly.
    env.select(
        &repo2,
        &band,
        vec![pick(band_item, Some(Resolution::TakeIncoming))],
        None,
    )
    .expect("take incoming");
    let local = env.library(&band).expect("lib");
    assert_eq!(local.band.settings.key_notation, KeyNotation::German);
    assert_eq!(local.band, german.data.library.band);
}
