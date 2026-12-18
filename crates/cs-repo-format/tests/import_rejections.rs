//! One negative test per import rejection rule (and the fatal errors).

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use common::{asset_bytes, band_a, id, pdf_hash, temp_dir, write_tree};
use cs_domain::id::{BandId, PageId, SongId};
use cs_repo_format::limits::{MAX_ASSET_BYTES, MAX_ENTRIES, MAX_MANIFEST_BYTES, MAX_RECORD_BYTES};
use cs_repo_format::{
    ImportError, ImportOutcome, IssueKind, ManifestError, export, import_dir, import_files,
};
use serde_json::{Value, json};

type Files = BTreeMap<String, Vec<u8>>;

fn files() -> Files {
    export(&band_a())
        .expect("export")
        .to_file_map(&asset_bytes())
        .expect("file map")
}

fn song_path(n: u64) -> String {
    format!("songs/{}.json", id::<SongId>(n))
}

fn asset_path() -> String {
    format!("assets/{}.pdf", pdf_hash())
}

fn asset_meta_path() -> String {
    format!("asset-meta/{}.json", pdf_hash())
}

fn json_of(files: &Files, path: &str) -> Value {
    serde_json::from_slice(&files[path]).expect("json")
}

fn set_json(files: &mut Files, path: &str, v: &Value) {
    files.insert(path.to_owned(), serde_json::to_vec_pretty(v).expect("json"));
}

fn import(files: &Files) -> ImportOutcome {
    import_files(files, None).expect("import")
}

/// The issue kinds reported for `path`.
fn kinds(outcome: &ImportOutcome, path: &str) -> Vec<IssueKind> {
    outcome
        .issues
        .iter()
        .filter(|i| i.path == path)
        .map(|i| i.kind.clone())
        .collect()
}

/// Asserts that `path` was reported (and only ignored-type issues exist if `blocking` is
/// false).
fn assert_reported(outcome: &ImportOutcome, path: &str, blocking: bool) -> IssueKind {
    let k = kinds(outcome, path);
    assert_eq!(k.len(), 1, "issues for {path}: {:?}", outcome.issues);
    assert_eq!(k[0].blocks_writing(), blocking, "{:?}", k[0]);
    assert_eq!(outcome.is_writable(), !blocking, "{:?}", outcome.issues);
    k[0].clone()
}

fn try_symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let r = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let r = std::os::windows::fs::symlink_file(target, link);
    match r {
        Ok(()) => true,
        Err(e) => {
            eprintln!("SKIP: cannot create symlinks here ({e}); symlink rejection untested");
            false
        }
    }
}

fn try_symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let r = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let r = std::os::windows::fs::symlink_dir(target, link);
    match r {
        Ok(()) => true,
        Err(e) => {
            eprintln!("SKIP: cannot create symlinks here ({e}); symlink rejection untested");
            false
        }
    }
}

#[test]
fn symlinks_are_reported_and_not_followed() {
    let repo = temp_dir();
    let outside = temp_dir();
    let base = files();
    write_tree(repo.path(), &base);
    // A valid song record outside the repository, linked into songs/ ...
    let target = outside.path().join("song.json");
    let mut song = json_of(&base, &song_path(31));
    let new_id = id::<SongId>(0x77);
    song["id"] = json!(new_id.to_string());
    fs::write(&target, serde_json::to_vec(&song).expect("json")).expect("write");
    let link = format!("songs/{new_id}.json");
    if !try_symlink_file(&target, &repo.path().join(&link)) {
        return;
    }
    // ... and a folder outside linked in as a page folder.
    let page_dir = format!("pages/{}", id::<PageId>(0x78));
    if !try_symlink_dir(outside.path(), &repo.path().join(&page_dir)) {
        return;
    }
    let outcome = import_dir(repo.path(), None).expect("import");
    assert_eq!(kinds(&outcome, &link), vec![IssueKind::Symlink]);
    assert_eq!(kinds(&outcome, &page_dir), vec![IssueKind::Symlink]);
    assert!(outcome.data.library.songs.iter().all(|s| s.id != new_id));
    assert!(
        outcome.is_writable(),
        "ignored entries do not block writing"
    );
}

#[test]
fn dot_dot_and_absolute_paths_are_rejected() {
    for bad in [
        "../manifest.json",
        "songs/../manifest.json",
        "/etc/passwd",
        "C:/Windows/win.ini",
        "songs\\0193c3f0-0000-7000-8000-00000000001e.json",
        "./band.json",
        "songs//x.json",
    ] {
        let mut f = files();
        f.insert(bad.into(), b"{}".to_vec());
        let outcome = import(&f);
        assert!(
            matches!(
                assert_reported(&outcome, bad, false),
                IssueKind::UnsafePath(_)
            ),
            "{bad}"
        );
    }
}

#[test]
fn names_that_are_not_lowercase_ids_or_hashes_are_rejected() {
    let upper = id::<SongId>(0x99).to_string().to_uppercase();
    for bad in [
        format!("songs/{upper}.json"),
        "songs/readme.txt".to_owned(),
        format!("songs/{}.JSON", id::<SongId>(0x99)),
        format!("assets/{}.exe", pdf_hash()),
        format!("assets/{}.pdf", pdf_hash().as_str().to_uppercase()),
        format!("pages/not-a-uuid/{}.json", id::<PageId>(1)),
        format!("asset-meta/{}.json", id::<SongId>(0x99)),
    ] {
        let mut f = files();
        f.insert(bad.clone(), b"{}".to_vec());
        let outcome = import(&f);
        assert_eq!(
            assert_reported(&outcome, &bad, false),
            IssueKind::InvalidName
        );
    }
}

#[test]
fn files_outside_the_layout_are_ignored() {
    for bad in [
        "README.md",
        "hooks/post-checkout",
        ".gitmodules",
        "songs/0193c3f0-0000-7000-8000-00000000001e/x.json",
        "pages/0193c3f0-0000-7000-8000-000000000014.json",
        ".git/config",
    ] {
        let mut f = files();
        f.insert(bad.into(), b"[core]\n\thooksPath = /tmp\n".to_vec());
        let outcome = import(&f);
        assert_eq!(
            assert_reported(&outcome, bad, false),
            IssueKind::OutsideLayout,
            "{bad}"
        );
    }
    // In a directory, `.git/` is the clone itself: skipped silently; other folders reported.
    let repo = temp_dir();
    write_tree(repo.path(), &files());
    write_tree(
        repo.path(),
        &BTreeMap::from([
            (".git/config".to_owned(), b"x".to_vec()),
            ("extra/notes.json".to_owned(), b"{}".to_vec()),
        ]),
    );
    let outcome = import_dir(repo.path(), None).expect("import");
    assert_eq!(kinds(&outcome, ".git"), vec![]);
    assert_eq!(kinds(&outcome, "extra"), vec![IssueKind::OutsideLayout]);
    assert_eq!(outcome.issues.len(), 1);
}

#[test]
fn oversized_record_is_skipped() {
    let mut f = files();
    let path = song_path(30);
    let mut bytes = f[&path].clone();
    let pad = usize::try_from(MAX_RECORD_BYTES).expect("fits") + 1 - bytes.len();
    bytes.splice(1..1, std::iter::repeat_n(b' ', pad)); // still valid JSON
    f.insert(path.clone(), bytes);
    let outcome = import(&f);
    assert!(matches!(
        kinds(&outcome, &path)[..],
        [IssueKind::TooLarge {
            limit: MAX_RECORD_BYTES,
            ..
        }]
    ));
    assert!(!outcome.is_writable());
    assert!(outcome.data.library.songs.iter().all(|s| s.id != id(30)));
}

#[test]
fn oversized_asset_is_rejected_without_reading_it() {
    let repo = temp_dir();
    write_tree(repo.path(), &files());
    let f = fs::OpenOptions::new()
        .write(true)
        .open(repo.path().join(asset_path()))
        .expect("open");
    f.set_len(MAX_ASSET_BYTES + 1).expect("grow");
    drop(f);
    let outcome = import_dir(repo.path(), None).expect("import");
    assert!(matches!(
        assert_reported(&outcome, &asset_path(), true),
        IssueKind::TooLarge {
            limit: MAX_ASSET_BYTES,
            ..
        }
    ));
    assert!(outcome.assets.is_empty());
}

#[test]
fn oversized_manifest_is_fatal() {
    let mut f = files();
    let mut bytes = f["manifest.json"].clone();
    let pad = usize::try_from(MAX_MANIFEST_BYTES).expect("fits") + 1 - bytes.len();
    bytes.splice(1..1, std::iter::repeat_n(b' ', pad));
    f.insert("manifest.json".into(), bytes);
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::ManifestTooLarge)
    ));
}

#[test]
fn record_of_another_band_is_rejected() {
    let mut f = files();
    let path = song_path(31);
    let mut v = json_of(&f, &path);
    v["band_id"] = json!(id::<BandId>(2).to_string());
    set_json(&mut f, &path, &v);
    let outcome = import(&f);
    assert!(matches!(
        kinds(&outcome, &path)[..],
        [IssueKind::WrongBand { .. }]
    ));
    assert!(!outcome.is_writable());
}

#[test]
fn repository_of_another_band_than_expected_is_fatal() {
    assert!(matches!(
        import_files(&files(), Some(id(2))),
        Err(ImportError::BandMismatch { .. })
    ));
    // band.json of another band than the manifest.
    let mut f = files();
    let mut v = json_of(&f, "band.json");
    v["band_id"] = json!(id::<BandId>(2).to_string());
    set_json(&mut f, "band.json", &v);
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::BandRecord(IssueKind::WrongBand { .. }))
    ));
}

#[test]
fn invalid_json_is_rejected() {
    let path = song_path(31);
    let mut with_bom = vec![0xef, 0xbb, 0xbf];
    with_bom.extend(files()[&path].clone());
    for bad in [
        b"{ not json".to_vec(),
        with_bom,
        vec![b'"', 0xff, 0xfe, b'"'],
        b"[1, 2]".to_vec(),
    ] {
        let mut f = files();
        f.insert(path.clone(), bad);
        let outcome = import(&f);
        let k = kinds(&outcome, &path);
        assert!(
            matches!(
                k[..],
                [IssueKind::InvalidJson(_)] | [IssueKind::InvalidRecord(_)]
            ),
            "{k:?}"
        );
        assert!(!outcome.is_writable());
    }
}

#[test]
fn duplicate_keys_are_rejected() {
    // serde_json would keep the last "title" silently; a rewrite would drop the first.
    let path = song_path(31);
    let mut f = files();
    let text = String::from_utf8(f[&path].clone()).expect("utf-8");
    let dup = text.replacen("{\n", "{\n  \"title\": \"Hidden first title\",\n", 1);
    f.insert(path.clone(), dup.into_bytes());
    let outcome = import(&f);
    assert!(
        matches!(&kinds(&outcome, &path)[..], [IssueKind::InvalidJson(m)] if m.contains("duplicate key")),
        "{:?}",
        outcome.issues
    );
}

#[test]
fn asset_hash_mismatch_is_rejected() {
    let mut f = files();
    let mut bytes = f[&asset_path()].clone();
    bytes[0] ^= 0x01; // same size, other content
    f.insert(asset_path(), bytes);
    let outcome = import(&f);
    assert!(matches!(
        assert_reported(&outcome, &asset_path(), true),
        IssueKind::AssetHashMismatch { .. }
    ));
    assert!(outcome.assets.is_empty());
}

#[test]
fn asset_size_mismatch_missing_and_orphan_files() {
    let mut f = files();
    let mut bytes = f[&asset_path()].clone();
    bytes.push(b'\n');
    f.insert(asset_path(), bytes);
    assert!(matches!(
        assert_reported(&import(&f), &asset_path(), true),
        IssueKind::AssetSizeMismatch { .. }
    ));

    let mut f = files();
    f.remove(&asset_path());
    assert_eq!(
        assert_reported(&import(&f), &asset_meta_path(), true),
        IssueKind::MissingAssetFile
    );

    // An asset file without record is kept and reported, but does not block writing.
    let mut f = files();
    let orphan_bytes = b"another synthetic asset".to_vec();
    let orphan = format!("assets/{}.png", cs_repo_format::sha256_hex(&orphan_bytes));
    f.insert(orphan.clone(), orphan_bytes);
    assert_eq!(
        assert_reported(&import(&f), &orphan, false),
        IssueKind::OrphanAssetFile
    );
}

#[test]
fn record_id_must_match_the_file_name() {
    let mut f = files();
    let path = song_path(31);
    let bytes = f.remove(&path).expect("song");
    let other = song_path(0x55);
    f.insert(other.clone(), bytes);
    let outcome = import(&f);
    assert!(matches!(
        kinds(&outcome, &other)[..],
        [IssueKind::IdMismatch { .. }]
    ));
}

#[test]
fn nested_record_must_be_in_its_parent_folder() {
    let mut f = files();
    let page = id::<PageId>(12);
    let from = format!("pages/{}/{page}.json", id::<SongId>(0x16));
    let to = format!("pages/{}/{page}.json", id::<SongId>(0x14));
    let bytes = f.remove(&from).expect("page 12");
    f.insert(to.clone(), bytes);
    let outcome = import(&f);
    assert!(matches!(
        kinds(&outcome, &to)[..],
        [IssueKind::FolderMismatch { .. }]
    ));
}

#[test]
fn unknown_schema_versions_and_missing_schema_are_rejected() {
    let path = song_path(31);
    let mut f = files();
    let mut v = json_of(&f, &path);
    v["schema"] = json!("song/2");
    set_json(&mut f, &path, &v);
    assert!(matches!(
        kinds(&import(&f), &path)[..],
        [IssueKind::UnsupportedSchema { .. }]
    ));
    let mut f = files();
    let mut v = json_of(&f, &path);
    v.as_object_mut().expect("object").remove("schema");
    set_json(&mut f, &path, &v);
    assert!(matches!(
        kinds(&import(&f), &path)[..],
        [IssueKind::InvalidRecord(_)]
    ));
}

#[test]
fn domain_validation_runs_on_imported_records() {
    let path = song_path(31);
    let mut f = files();
    let mut v = json_of(&f, &path);
    v["title"] = json!("   ");
    v["duration_s"] = json!(99_999);
    set_json(&mut f, &path, &v);
    let outcome = import(&f);
    match &kinds(&outcome, &path)[..] {
        [IssueKind::Validation(errors)] => assert_eq!(errors.len(), 2),
        other => panic!("unexpected {other:?}"),
    }
    // Type-level rules (value types validate on parse) are invalid records.
    let mut f = files();
    let mut v = json_of(&f, &path);
    v["bpm"] = json!(9000);
    set_json(&mut f, &path, &v);
    assert!(matches!(
        kinds(&import(&f), &path)[..],
        [IssueKind::InvalidRecord(_)]
    ));
}

#[test]
fn integrity_errors_are_reported() {
    let mut f = files();
    // Arrangement 22 gone: song 31's default arrangement, set entry 42 and page 12 dangle.
    f.remove(&format!("arrangements/{}.json", id::<SongId>(0x16)));
    let outcome = import(&f);
    let integrity = outcome
        .issues
        .iter()
        .filter(|i| matches!(i.kind, IssueKind::Integrity(_)))
        .count();
    assert!(integrity >= 3, "{:?}", outcome.issues);
    assert!(!outcome.is_writable());
}

#[test]
fn unknown_nested_fields_make_the_record_lossy() {
    let path = song_path(30);
    let mut f = files();
    let mut v = json_of(&f, &path);
    v["key"]["future_nested"] = json!("kept? no");
    set_json(&mut f, &path, &v);
    let outcome = import(&f);
    assert_eq!(kinds(&outcome, &path), vec![IssueKind::WouldLoseData]);
    assert!(!outcome.is_writable());
    assert!(
        outcome.data.library.songs.iter().any(|s| s.id == id(30)),
        "record still usable"
    );
}

#[test]
fn malformed_conflicts_are_rejected() {
    let path = song_path(31);
    let mut f = files();
    let mut v = json_of(&f, &path);
    v["_conflicts"] = json!("not an array");
    set_json(&mut f, &path, &v);
    assert!(matches!(
        kinds(&import(&f), &path)[..],
        [IssueKind::InvalidRecord(_)]
    ));
}

#[test]
fn newer_reader_version_opens_read_only() {
    let mut f = files();
    let mut m = json_of(&f, "manifest.json");
    m["format_version"] = json!(2);
    m["min_reader_version"] = json!(2);
    set_json(&mut f, "manifest.json", &m);
    let outcome = import(&f);
    assert_eq!(
        kinds(&outcome, "manifest.json"),
        vec![IssueKind::NewerFormat {
            min_reader_version: 2
        }]
    );
    assert!(!outcome.is_writable());
    assert!(!outcome.manifest.is_writable());
    assert_eq!(outcome.data.library.songs.len(), 2, "still readable");
    let msg = outcome
        .write_blockers()
        .next()
        .expect("blocker")
        .to_string();
    assert!(msg.contains("update the app"), "{msg}");
    // The data set of a newer repository cannot be exported (never written back).
    assert!(matches!(
        export(&outcome.data),
        Err(cs_repo_format::ExportError::NewerFormat {
            min_reader_version: 2
        })
    ));
}

#[test]
fn fatal_manifest_and_band_errors() {
    let mut f = files();
    f.remove("manifest.json");
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::ManifestMissing)
    ));
    let mut f = files();
    f.insert("manifest.json".into(), b"{".to_vec());
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::Manifest(ManifestError::Invalid(_)))
    ));
    let mut f = files();
    let mut m = json_of(&f, "manifest.json");
    m["format"] = json!("other-format");
    set_json(&mut f, "manifest.json", &m);
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::Manifest(
            ManifestError::NotABandRepository { .. }
        ))
    ));
    let mut f = files();
    f.remove("band.json");
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::BandRecordMissing)
    ));
    let not_a_dir = temp_dir();
    let file = not_a_dir.path().join("file");
    fs::write(&file, b"x").expect("write");
    assert!(matches!(
        import_dir(&file, None),
        Err(ImportError::InvalidRoot(_))
    ));
}

#[test]
fn too_many_entries_is_fatal() {
    let mut f = files();
    for i in 0..=MAX_ENTRIES {
        f.insert(format!("junk/{i}"), Vec::new());
    }
    assert!(matches!(
        import_files(&f, None),
        Err(ImportError::TooManyEntries { .. })
    ));
}
