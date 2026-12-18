//! Write rules: atomic, minimal writes; stale record removal only inside record folders;
//! assets never overwritten or deleted; files outside the layout untouched; refusals before
//! anything is written.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use common::{asset_bytes, band_a, id, pdf_hash, read_tree, temp_dir, write_tree};
use cs_domain::document::{Block, ElementKind};
use cs_domain::id::{MemberId, PersonalContentId, ShowId, SongId};
use cs_repo_format::{BandData, WriteError, export, write_to_dir};
use serde_json::json;

fn write(dir: &Path, data: &BandData) -> Result<cs_repo_format::WriteReport, WriteError> {
    write_to_dir(dir, &export(data).expect("export"), &asset_bytes())
}

fn old_time() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

/// Sets every file's modification time to [`old_time`].
fn age_all(root: &Path) {
    for rel in read_tree(root).keys() {
        let f = fs::OpenOptions::new()
            .write(true)
            .open(root.join(rel))
            .expect("open");
        f.set_modified(old_time()).expect("set mtime");
    }
}

fn mtime(root: &Path, rel: &str) -> SystemTime {
    fs::metadata(root.join(rel))
        .expect("meta")
        .modified()
        .expect("mtime")
}

fn asset_path() -> String {
    format!("assets/{}.pdf", pdf_hash())
}

#[test]
fn unchanged_files_are_not_rewritten() {
    let dir = temp_dir();
    let first = write(dir.path(), &band_a()).expect("write");
    assert_eq!(first.written.len(), read_tree(dir.path()).len());
    age_all(dir.path());

    let second = write(dir.path(), &band_a()).expect("write again");
    assert!(second.is_noop(), "{second:?}");
    assert_eq!(second.unchanged.len(), first.written.len());
    for rel in read_tree(dir.path()).keys() {
        assert_eq!(mtime(dir.path(), rel), old_time(), "{rel} was rewritten");
    }

    // One changed record: exactly that file is written.
    let mut data = band_a();
    data.library.songs[1].title = "Renamed Synthetic Song".into();
    let third = write(dir.path(), &data).expect("write changed");
    assert_eq!(
        third.written,
        vec![format!("songs/{}.json", id::<SongId>(31))]
    );
    assert!(third.removed.is_empty());
}

#[test]
fn no_temp_files_remain() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let mut data = band_a();
    data.library.songs[0].title = "Changed".into();
    write(dir.path(), &data).expect("write");
    assert!(
        read_tree(dir.path())
            .keys()
            .all(|k| !k.ends_with(".cs-tmp")),
        "temp file left behind"
    );
}

/// band_a without page 11 (the only user of the PDF) and without the asset record.
fn without_asset() -> BandData {
    let mut data = band_a();
    let lib = &mut data.library;
    lib.arrangements[0].page_ids.retain(|p| *p != id(11));
    lib.pages.retain(|p| {
        !p.document
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Canvas { elements } if elements.iter().any(|e| matches!(e.kind, ElementKind::PdfView(_)))))
    });
    lib.assets.clear();
    data
}

#[test]
fn asset_files_are_never_deleted() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let report = write(dir.path(), &without_asset()).expect("write without asset");
    let meta = format!("asset-meta/{}.json", pdf_hash());
    assert!(report.removed.contains(&meta), "{report:?}");
    assert!(!report.removed.iter().any(|p| p.starts_with("assets/")));
    assert_eq!(
        fs::read(dir.path().join(asset_path())).expect("asset still there"),
        common::PDF_BYTES
    );
}

#[test]
fn existing_asset_with_wrong_bytes_is_never_overwritten_and_stops_the_write() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let corrupt = b"corrupted bytes".to_vec();
    fs::write(dir.path().join(asset_path()), &corrupt).expect("corrupt");
    let before = read_tree(dir.path());

    let mut data = band_a();
    data.library.songs[1].title = "Pending change".into();
    let err = write(dir.path(), &data).expect_err("refused");
    assert!(
        matches!(err, WriteError::ExistingAssetMismatch { .. }),
        "{err}"
    );
    assert_eq!(read_tree(dir.path()), before, "nothing written");
}

#[test]
fn asset_source_must_match_the_hash() {
    let dir = temp_dir();
    let files = export(&band_a()).expect("export");
    let wrong = BTreeMap::from([(pdf_hash(), b"not the right bytes".to_vec())]);
    let err = write_to_dir(dir.path(), &files, &wrong).expect_err("refused");
    assert!(
        matches!(err, WriteError::AssetSourceMismatch { .. }),
        "{err}"
    );
    assert!(read_tree(dir.path()).is_empty(), "nothing written");
    let err = write_to_dir(dir.path(), &files, &BTreeMap::new()).expect_err("no bytes");
    assert!(matches!(err, WriteError::AssetSource { .. }), "{err}");
}

#[test]
fn stale_records_are_removed_only_inside_record_folders() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let pc101 = format!(
        "personal-content/{}/{}.json",
        id::<MemberId>(6),
        id::<PersonalContentId>(101)
    );
    let show = format!("shows/{}.json", id::<ShowId>(50));
    // Files that are not layout records, inside and outside layout folders.
    let foreign = BTreeMap::from([
        ("README.md".to_owned(), b"readme".to_vec()),
        (".git/config".to_owned(), b"[core]".to_vec()),
        ("custom/x.json".to_owned(), b"{}".to_vec()),
        ("songs/notes.txt".to_owned(), b"notes".to_vec()),
        (
            format!(
                "songs/{}.json",
                id::<SongId>(0x99).to_string().to_uppercase()
            ),
            b"{}".to_vec(),
        ),
        (
            format!("personal-content/{}/notes.txt", id::<MemberId>(5)),
            b"keep".to_vec(),
        ),
        ("assets/readme.txt".to_owned(), b"keep".to_vec()),
    ]);
    write_tree(dir.path(), &foreign);

    let mut data = band_a();
    data.library.personal_contents.retain(|p| p.id != id(101));
    data.library.personal_contents.retain(|p| p.id != id(100)); // member 5 folder keeps notes.txt
    data.library.shows.clear();
    let report = write(dir.path(), &data).expect("write");
    let pc100 = format!(
        "personal-content/{}/{}.json",
        id::<MemberId>(5),
        id::<PersonalContentId>(100)
    );
    let mut expected = vec![pc100, pc101, show];
    expected.sort();
    assert_eq!(report.removed, expected);
    assert!(report.written.is_empty(), "{report:?}");

    for (rel, bytes) in &foreign {
        assert_eq!(
            fs::read(dir.path().join(rel)).ok().as_ref(),
            Some(bytes),
            "{rel} was touched"
        );
    }
    // Member 6's folder became empty and is gone; member 5's still holds notes.txt.
    assert!(
        !dir.path()
            .join(format!("personal-content/{}", id::<MemberId>(6)))
            .exists()
    );
    assert!(
        dir.path()
            .join(format!("personal-content/{}", id::<MemberId>(5)))
            .exists()
    );
}

#[test]
fn newer_reader_version_is_never_written() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("manifest.json")).expect("read"))
            .expect("json");
    manifest["format_version"] = json!(2);
    manifest["min_reader_version"] = json!(2);
    fs::write(
        dir.path().join("manifest.json"),
        serde_json::to_vec(&manifest).expect("json"),
    )
    .expect("write manifest");
    let before = read_tree(dir.path());

    let mut data = band_a();
    data.library.songs[1].title = "Pending change".into();
    let err = write(dir.path(), &data).expect_err("refused");
    assert!(
        matches!(
            err,
            WriteError::ReadOnly {
                min_reader_version: 2
            }
        ),
        "{err}"
    );
    assert!(err.to_string().contains("update the app"));
    assert_eq!(read_tree(dir.path()), before, "nothing written");
}

#[test]
fn other_band_or_foreign_repositories_are_refused() {
    let dir = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    let mut other = band_a();
    let band2 = id(2);
    other.library.band.id = band2;
    let l = &mut other.library;
    l.members.iter_mut().for_each(|r| r.band_id = band2);
    l.songs.iter_mut().for_each(|r| r.band_id = band2);
    l.arrangements.iter_mut().for_each(|r| r.band_id = band2);
    l.pages.iter_mut().for_each(|r| r.band_id = band2);
    l.sets.iter_mut().for_each(|r| r.band_id = band2);
    l.shows.iter_mut().for_each(|r| r.band_id = band2);
    l.personal_contents
        .iter_mut()
        .for_each(|r| r.band_id = band2);
    l.assets.iter_mut().for_each(|r| r.band_id = band2);
    let before = read_tree(dir.path());
    assert!(matches!(
        write(dir.path(), &other),
        Err(WriteError::BandMismatch { .. })
    ));
    assert_eq!(read_tree(dir.path()), before);

    // A directory with record-named files but no manifest is not ours.
    let foreign = temp_dir();
    let song = format!("songs/{}.json", id::<SongId>(30));
    write_tree(
        foreign.path(),
        &BTreeMap::from([(song.clone(), b"{}".to_vec())]),
    );
    assert!(matches!(
        write(foreign.path(), &band_a()),
        Err(WriteError::UnmanagedLayout { path }) if path == song
    ));

    // A manifest of another format.
    let other_format = temp_dir();
    write_tree(
        other_format.path(),
        &BTreeMap::from([("manifest.json".to_owned(), br#"{"format":"x"}"#.to_vec())]),
    );
    assert!(matches!(
        write(other_format.path(), &band_a()),
        Err(WriteError::ExistingManifest(_))
    ));

    // The root must be a directory.
    let file = dir.path().join("README");
    fs::write(&file, b"x").expect("write");
    assert!(matches!(
        write(&file, &band_a()),
        Err(WriteError::InvalidRoot(_))
    ));
}

/// Links `link` to the directory `target`: a symlink on Unix, a junction on Windows (needs no
/// privilege). Returns false (test skipped) if that is not possible.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let ok = std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    let ok = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("SKIP: cannot create a directory link here");
    }
    ok
}

#[test]
fn linked_layout_folders_are_never_written_through() {
    let dir = temp_dir();
    let outside = temp_dir();
    write(dir.path(), &band_a()).expect("write");
    fs::remove_dir_all(dir.path().join("shows")).expect("remove shows");
    if !link_dir(outside.path(), &dir.path().join("shows")) {
        return;
    }
    let err = write(dir.path(), &band_a()).expect_err("refused");
    assert!(
        matches!(err, WriteError::NotALayoutEntry { ref path } if path == "shows"),
        "{err}"
    );
    assert!(
        read_tree(outside.path()).is_empty(),
        "wrote through the link"
    );

    // The importer reports the linked folder and does not read through it.
    fs::write(outside.path().join("x.json"), b"{}").expect("write outside");
    let outcome = cs_repo_format::import_dir(dir.path(), None).expect("import");
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.path == "shows" && i.kind == cs_repo_format::IssueKind::Symlink)
    );
}

#[test]
fn dir_asset_source_copies_assets_from_another_clone() {
    let first = temp_dir();
    let second = temp_dir();
    let files = export(&band_a()).expect("export");
    write_to_dir(first.path(), &files, &asset_bytes()).expect("write first");
    let source = cs_repo_format::DirAssetSource::new(first.path().join("assets"));
    write_to_dir(second.path(), &files, &source).expect("write second");
    assert_eq!(read_tree(second.path()), read_tree(first.path()));
}

#[test]
fn stale_temp_files_are_removed_and_look_alikes_kept() {
    let dir = temp_dir();
    let root = dir.path();
    write(root, &band_a()).expect("write");
    let page_dir = read_tree(root)
        .keys()
        .find(|k| k.starts_with("pages/"))
        .and_then(|k| k.rsplit_once('/'))
        .map(|(d, _)| d.to_owned())
        .expect("a page folder");
    let page_temp = format!("{page_dir}/.{}.json.1-0.cs-tmp", id::<SongId>(99));
    let stale = vec![
        ".manifest.json.4242-0.cs-tmp".to_owned(),
        format!("songs/.{}.json.4242-1.cs-tmp", id::<SongId>(31)),
        page_temp,
        format!("assets/.{}.pdf.1-7.cs-tmp", pdf_hash()),
    ];
    let keep = [
        "songs/.stale.json.1-0.cs-tmp".to_owned(),
        format!("songs/{}.json.1-0.cs-tmp", id::<SongId>(31)),
        format!("songs/.{}.json.1-0.tmp", id::<SongId>(31)),
        ".manifest.json.x-0.cs-tmp".to_owned(),
        format!("notes/.{}.json.1-0.cs-tmp", id::<SongId>(31)),
    ];
    for rel in stale.iter().chain(&keep) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, b"{\"half\": ").expect("plant");
    }
    // A directory link with a temp-like name is not a regular file: never removed or entered.
    let outside = temp_dir();
    fs::write(outside.path().join("victim"), b"x").expect("write");
    let linked = root
        .join("shows")
        .join(format!(".{}.json.1-1.cs-tmp", id::<ShowId>(1)));
    let have_link = link_dir(outside.path(), &linked);
    // A file symlink with a temp name (Unix; Windows only with symlink privilege).
    let target = outside.path().join("target.json");
    fs::write(&target, b"x").expect("write");
    let file_link = root.join(".band.json.1-2.cs-tmp");
    #[cfg(unix)]
    let have_file_link = std::os::unix::fs::symlink(&target, &file_link).is_ok();
    #[cfg(windows)]
    let have_file_link = std::os::windows::fs::symlink_file(&target, &file_link).is_ok();
    if !have_file_link {
        eprintln!("SKIP (file symlink part): cannot create a file symlink here");
    }

    let report = write(root, &band_a()).expect("write again");
    let mut expected = stale.clone();
    expected.sort();
    assert_eq!(report.cleaned, expected);
    assert!(report.is_noop(), "temp cleanup is not data: {report:?}");
    for rel in &stale {
        assert!(!root.join(rel).exists(), "{rel} not removed");
    }
    for rel in &keep {
        assert!(root.join(rel).is_file(), "{rel} was touched");
    }
    if have_link {
        assert!(fs::symlink_metadata(&linked).is_ok(), "link removed");
        assert!(outside.path().join("victim").is_file());
    }
    if have_file_link {
        assert!(
            fs::symlink_metadata(&file_link).is_ok(),
            "file symlink removed"
        );
        assert!(target.is_file());
    }
}
