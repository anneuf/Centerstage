//! Bundle round trips, determinism, and one negative test per rejection rule (synthetic data).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use cs_backup::{
    BackupError, Limits, create_bundle, create_bundle_file, extract_to_dir, read_bundle,
    read_bundle_with_limits,
};
use cs_domain::id::BandId;
use cs_fixture_gen::{GeneratedBand, Profile, Spec, generate};
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::{import_dir, sha256_hex};
use serde_json::json;
use tar::{EntryType, Header};

fn band(profile: Profile) -> GeneratedBand {
    let fixture = generate(&Spec { seed: 1, profile }).expect("generate");
    fixture.bands.into_iter().next().expect("one band")
}

fn small() -> &'static GeneratedBand {
    static SMALL: OnceLock<GeneratedBand> = OnceLock::new();
    SMALL.get_or_init(|| band(Profile::Small))
}

fn bundle_of(b: &GeneratedBand) -> Vec<u8> {
    let mut out = Vec::new();
    create_bundle(&b.data, &b.assets, &mut out).expect("create");
    out
}

fn all_files(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) {
    for e in fs::read_dir(dir).expect("list") {
        let e = e.expect("entry");
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.file_type().expect("type").is_dir() {
            all_files(&e.path(), &format!("{name}/"), out);
        } else {
            out.insert(name, fs::read(e.path()).expect("read"));
        }
    }
}

#[test]
fn restore_equals_original_small_and_medium() {
    for profile in [Profile::Small, Profile::Medium] {
        let b = band(profile);
        let bytes = bundle_of(&b);
        let restored = read_bundle(&bytes[..]).expect("read");
        let files = b.file_map().expect("file map");
        assert_eq!(restored.outcome.data, b.data, "{profile}");
        assert_eq!(restored.files, files, "{profile}");
        assert_eq!(restored.summary.band_id, b.data.library.band.id);
        assert_eq!(restored.summary.file_count, files.len());

        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("restored");
        extract_to_dir(&bytes[..], &target).expect("extract");
        let mut on_disk = BTreeMap::new();
        all_files(&target, "", &mut on_disk);
        assert_eq!(on_disk, files, "{profile}: files byte-equal");
        let outcome = import_dir(&target, Some(b.data.library.band.id)).expect("import");
        assert_eq!(outcome.data, b.data);
        assert!(outcome.is_writable());
        // Only the target remains in the parent (no temp directory).
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 1);
    }
}

#[test]
fn bundle_bytes_are_deterministic_and_file_write_is_atomic() {
    let b = small();
    let first = bundle_of(b);
    assert_eq!(first, bundle_of(b));
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("band.csbackup");
    fs::write(&path, b"old").expect("old file");
    create_bundle_file(&b.data, &b.assets, &path).expect("create file");
    assert_eq!(fs::read(&path).expect("read"), first);
    assert_eq!(
        fs::read_dir(dir.path()).expect("list").count(),
        1,
        "no temp file left"
    );
}

#[test]
fn missing_asset_bytes_fail_creation_and_leave_no_file() {
    let b = small();
    assert!(!b.assets.is_empty());
    let empty: BTreeMap<cs_domain::asset::AssetHash, Vec<u8>> = BTreeMap::new();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("band.csbackup");
    let err = create_bundle_file(&b.data, &empty, &path).expect_err("must fail");
    assert!(matches!(err, BackupError::Asset { .. }), "{err}");
    assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 0);
}

// ---------------------------------------------------------------- malicious bundle builders

struct E {
    name: Vec<u8>,
    kind: EntryType,
    data: Vec<u8>,
    link: Option<Vec<u8>>,
}

fn reg(name: &str, data: &[u8]) -> E {
    E {
        name: name.as_bytes().to_vec(),
        kind: EntryType::Regular,
        data: data.to_vec(),
        link: None,
    }
}

/// Writes entries with raw names (bypassing the tar crate's path checks).
fn tar_of(entries: &[E]) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    for e in entries {
        let mut h = Header::new_ustar();
        h.as_old_mut().name[..e.name.len()].copy_from_slice(&e.name);
        if let Some(link) = &e.link {
            h.as_old_mut().linkname[..link.len()].copy_from_slice(link);
        }
        h.set_entry_type(e.kind);
        h.set_size(e.data.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append(&h, &e.data[..]).expect("append");
    }
    b.into_inner().expect("finish")
}

/// Canonical backup.json listing `(path, size, sha256)`.
fn listing_raw(band_id: BandId, files: &[(String, u64, String)]) -> Vec<u8> {
    let files: Vec<_> = files
        .iter()
        .map(|(p, s, h)| json!({"path": p, "size": s, "sha256": h}))
        .collect();
    to_canonical_bytes(&json!({
        "format": "cs-backup", "format_version": 1, "created_by": "test",
        "band_id": band_id.to_string(), "files": files,
    }))
}

fn listing(band_id: BandId, files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let rows: Vec<_> = files
        .iter()
        .map(|(p, b)| (p.clone(), b.len() as u64, sha256_hex(b)))
        .collect();
    listing_raw(band_id, &rows)
}

fn entries_of(files: &BTreeMap<String, Vec<u8>>) -> Vec<E> {
    files
        .iter()
        .map(|(p, b)| reg(&format!("repo/{p}"), b))
        .collect()
}

/// A valid bundle built from parts: backup.json listing `listed`, entries `extra` appended.
fn assemble(listed: &BTreeMap<String, Vec<u8>>, entries: Vec<E>) -> Vec<u8> {
    let mut all = vec![reg("backup.json", &listing(small_id(), listed))];
    all.extend(entries);
    tar_of(&all)
}

fn small_id() -> BandId {
    small().data.library.band.id
}

fn small_files() -> BTreeMap<String, Vec<u8>> {
    small().file_map().expect("file map")
}

fn reject(bytes: &[u8]) -> BackupError {
    read_bundle(bytes).expect_err("bundle must be rejected")
}

#[test]
fn handmade_valid_bundle_is_accepted() {
    let files = small_files();
    read_bundle(&assemble(&files, entries_of(&files))[..]).expect("valid");
}

#[test]
fn rejects_path_traversal_absolute_and_windows_paths() {
    let files = small_files();
    for bad in [
        "repo/../evil.json",
        "../evil.json",
        "/etc/evil",
        "repo/C:/evil.json",
        "C:\\evil.json",
        "\\\\server\\share\\evil.json",
        "repo\\songs\\evil.json",
        "repo/songs/a:b.json",
    ] {
        let mut entries = entries_of(&files);
        entries.push(reg(bad, b"x"));
        let err = reject(&assemble(&files, entries));
        assert!(
            matches!(err, BackupError::UnsafePath { .. }),
            "{bad}: {err}"
        );
    }
    // Same rules for listed paths, including NUL (not expressible in a ustar name).
    for bad in ["../x.json", "/x.json", "songs/a\0b.json", "C:\\x.json"] {
        let bytes = tar_of(&[reg(
            "backup.json",
            &listing_raw(small_id(), &[(bad.to_owned(), 1, "0".repeat(64))]),
        )]);
        let err = reject(&bytes);
        assert!(
            matches!(err, BackupError::UnsafePath { .. }),
            "{bad:?}: {err}"
        );
    }
}

#[test]
fn rejects_non_regular_entries() {
    let files = small_files();
    for (kind, link) in [
        (EntryType::Symlink, Some(b"../../etc/passwd".to_vec())),
        (EntryType::Link, Some(b"repo/band.json".to_vec())),
        (EntryType::Char, None),
        (EntryType::Block, None),
        (EntryType::Fifo, None),
        (EntryType::Directory, None),
    ] {
        let mut entries = entries_of(&files);
        entries.push(E {
            name: b"repo/songs/x.json".to_vec(),
            kind,
            data: Vec::new(),
            link,
        });
        let err = reject(&assemble(&files, entries));
        assert!(
            matches!(err, BackupError::NonRegularEntry { .. }),
            "{kind:?}: {err}"
        );
    }
}

#[test]
fn rejects_duplicate_entry() {
    let files = small_files();
    let mut entries = entries_of(&files);
    entries.push(reg("repo/band.json", &files["band.json"]));
    let err = reject(&assemble(&files, entries));
    assert!(matches!(err, BackupError::DuplicatePath { .. }), "{err}");
}

#[test]
fn rejects_duplicate_and_case_insensitive_duplicate_listing() {
    let h = "0".repeat(64);
    for rows in [
        vec![("a.json", 1), ("a.json", 1)],
        vec![("Songs/a.json", 1), ("songs/a.json", 1)],
    ] {
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(p, s)| (p.to_owned(), s, h.clone()))
            .collect();
        let err = reject(&tar_of(&[reg(
            "backup.json",
            &listing_raw(small_id(), &rows),
        )]));
        assert!(matches!(err, BackupError::DuplicatePath { .. }), "{err}");
    }
}

#[test]
fn rejects_unlisted_entry() {
    let files = small_files();
    let mut entries = entries_of(&files);
    entries.push(reg("repo/songs/extra.json", b"{}"));
    let err = reject(&assemble(&files, entries));
    assert!(matches!(err, BackupError::UnlistedEntry { .. }), "{err}");
}

#[test]
fn rejects_listed_but_missing_entry() {
    let files = small_files();
    let mut entries = entries_of(&files);
    entries.pop();
    let err = reject(&assemble(&files, entries));
    assert!(matches!(err, BackupError::MissingEntry { .. }), "{err}");
}

#[test]
fn rejects_size_mismatch() {
    let files = small_files();
    let mut entries = entries_of(&files);
    entries[0].data.push(b' ');
    let err = reject(&assemble(&files, entries));
    assert!(matches!(err, BackupError::SizeMismatch { .. }), "{err}");
}

#[test]
fn rejects_hash_mismatch() {
    let files = small_files();
    let mut entries = entries_of(&files);
    let last = entries[0].data.len() - 1;
    entries[0].data[last] ^= 0x01;
    let err = reject(&assemble(&files, entries));
    assert!(matches!(err, BackupError::HashMismatch { .. }), "{err}");
}

fn with_header(f: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let files = small_files();
    let mut v: serde_json::Value =
        serde_json::from_slice(&listing(small_id(), &files)).expect("json");
    f(&mut v);
    let mut all = vec![reg("backup.json", &to_canonical_bytes(&v))];
    all.extend(entries_of(&files));
    tar_of(&all)
}

#[test]
fn rejects_unknown_format() {
    let err = reject(&with_header(|v| v["format"] = json!("zip-backup")));
    assert!(matches!(err, BackupError::UnsupportedFormat(_)), "{err}");
}

#[test]
fn rejects_higher_format_version() {
    let err = reject(&with_header(|v| v["format_version"] = json!(2)));
    assert!(matches!(err, BackupError::UnsupportedVersion(2)), "{err}");
}

#[test]
fn rejects_missing_backup_json() {
    let files = small_files();
    let err = reject(&tar_of(&entries_of(&files)));
    assert!(
        matches!(err, BackupError::BackupJsonNotFirst { .. }),
        "{err}"
    );
    let err = reject(&tar_of(&[]));
    assert!(matches!(err, BackupError::BackupJsonMissing), "{err}");
}

#[test]
fn rejects_backup_json_not_first() {
    let files = small_files();
    let mut all = entries_of(&files);
    all.insert(1, reg("backup.json", &listing(small_id(), &files)));
    let err = reject(&tar_of(&all));
    assert!(
        matches!(err, BackupError::BackupJsonNotFirst { .. }),
        "{err}"
    );
}

#[test]
fn rejects_invalid_or_non_canonical_backup_json() {
    let files = small_files();
    let canonical = listing(small_id(), &files);
    let pretty =
        serde_json::to_vec(&serde_json::from_slice::<serde_json::Value>(&canonical).expect("json"))
            .expect("compact");
    for bad in [b"not json".to_vec(), pretty] {
        let mut all = vec![reg("backup.json", &bad)];
        all.extend(entries_of(&files));
        let err = reject(&tar_of(&all));
        assert!(matches!(err, BackupError::BackupJsonInvalid(_)), "{err}");
    }
    // A wrong field type.
    let err = reject(&with_header(|v| v["band_id"] = json!(7)));
    assert!(matches!(err, BackupError::BackupJsonInvalid(_)), "{err}");
}

#[test]
fn rejects_exceeded_limits() {
    let files = small_files();
    let bytes = assemble(&files, entries_of(&files));
    let limited = |l: Limits| read_bundle_with_limits(&bytes[..], &l).expect_err("limit");
    let err = limited(Limits {
        max_entries: 2,
        ..Limits::default()
    });
    assert!(
        matches!(err, BackupError::TooManyEntries { limit: 2 }),
        "{err}"
    );
    let err = limited(Limits {
        max_total_bytes: 100,
        ..Limits::default()
    });
    assert!(matches!(err, BackupError::TotalTooLarge { .. }), "{err}");
    let err = limited(Limits {
        max_backup_json_bytes: 10,
        ..Limits::default()
    });
    assert!(matches!(err, BackupError::FileTooLarge { .. }), "{err}");
    // Per-file limit of cs-repo-format (records: 1 MiB) checked on the listing.
    let rows = vec![("songs/a.json".to_owned(), 2 * 1024 * 1024, "0".repeat(64))];
    let err = reject(&tar_of(&[reg(
        "backup.json",
        &listing_raw(small_id(), &rows),
    )]));
    assert!(matches!(err, BackupError::FileTooLarge { .. }), "{err}");
}

#[test]
fn rejects_repository_import_issues() {
    let mut files = small_files();
    let song = files
        .keys()
        .find(|p| p.starts_with("songs/"))
        .expect("a song")
        .clone();
    files.insert(song, b"{\"broken\": true}\n".to_vec());
    let err = reject(&assemble(&files, entries_of(&files)));
    assert!(matches!(err, BackupError::ImportBlocked { .. }), "{err}");

    let mut files = small_files();
    files.insert("notes.txt".to_owned(), b"outside the layout".to_vec());
    let err = reject(&assemble(&files, entries_of(&files)));
    assert!(matches!(err, BackupError::ImportBlocked { .. }), "{err}");
}

#[test]
fn extract_refuses_non_empty_target_and_leaves_nothing_on_failure() {
    let bytes = bundle_of(small());
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("existing");
    fs::create_dir(&target).expect("mkdir");
    fs::write(target.join("keep.txt"), b"user data").expect("write");
    let err = extract_to_dir(&bytes[..], &target).expect_err("refuse");
    assert!(matches!(err, BackupError::TargetNotEmpty(_)), "{err}");
    assert_eq!(
        fs::read(target.join("keep.txt")).expect("kept"),
        b"user data"
    );
    assert_eq!(fs::read_dir(&target).expect("list").count(), 1);
    assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 1);

    // A file as target is refused too.
    let file_target = dir.path().join("file");
    fs::write(&file_target, b"x").expect("write");
    let err = extract_to_dir(&bytes[..], &file_target).expect_err("refuse");
    assert!(matches!(err, BackupError::TargetInvalid(_)), "{err}");

    // A corrupt bundle leaves neither the target nor a temp directory.
    let clean = tempfile::tempdir().expect("tempdir");
    let mut corrupt = bytes.clone();
    let mid = corrupt.len() / 2;
    corrupt[mid] ^= 0xff;
    let target = clean.path().join("restored");
    extract_to_dir(&corrupt[..], &target).expect_err("corrupt");
    assert_eq!(fs::read_dir(clean.path()).expect("list").count(), 0);

    // An existing empty directory is accepted.
    fs::create_dir(&target).expect("mkdir");
    extract_to_dir(&bytes[..], &target).expect("extract into empty dir");
    assert!(target.join("manifest.json").is_file());
    assert_eq!(fs::read_dir(clean.path()).expect("list").count(), 1);
}

/// Creates a link `link` -> `target` that `remove_stale` must not follow or remove: a symlink
/// on Unix, a junction on Windows (no privileges needed). `false` if the platform refused.
fn dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .arg("/c")
            .arg("mklink")
            .arg("/J")
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

#[test]
fn stale_temp_leftovers_of_the_same_target_are_removed_and_nothing_else() {
    let b = small();
    let dir = tempfile::tempdir().expect("tempdir");
    let d = dir.path();
    let keep = d.join("keep");
    fs::create_dir(&keep).expect("mkdir");
    fs::write(keep.join("sentinel"), b"data").expect("sentinel");

    // Leftovers of interrupted runs for `band.csbackup` and `restored` (removed).
    let stale_file = d.join(".band.csbackup.17-3.cs-tmp");
    fs::write(&stale_file, b"partial").expect("plant");
    let stale_dir = d.join(".restored.17-3.cs-restore");
    fs::create_dir_all(stale_dir.join("songs")).expect("plant");
    fs::write(stale_dir.join("songs").join("x.json"), b"partial").expect("plant");

    // Look-alikes that must survive.
    let survivors = [
        d.join(".other.csbackup.17-3.cs-tmp"),    // other target
        d.join(".band.csbackup.17-3.cs-tmp.bak"), // pattern + suffix
        d.join(".band.csbackup.x-3.cs-tmp"),      // not a pid
        d.join(".restored.17-4.cs-tmp"),          // file kind of another operation
        d.join("band.csbackup.17-3.cs-tmp"),      // not hidden
    ];
    for s in &survivors {
        fs::write(s, b"keep").expect("plant");
    }
    let dir_named_like_file = d.join(".band.csbackup.17-5.cs-tmp");
    fs::create_dir(&dir_named_like_file).expect("plant");
    let file_named_like_dir = d.join(".restored.17-5.cs-restore");
    fs::write(&file_named_like_dir, b"keep").expect("plant");
    let link = d.join(".restored.17-6.cs-restore");
    let linked = dir_link(&keep, &link);

    create_bundle_file(&b.data, &b.assets, &d.join("band.csbackup")).expect("create");
    let bytes = fs::read(d.join("band.csbackup")).expect("read");
    extract_to_dir(&bytes[..], &d.join("restored")).expect("extract");

    assert!(!stale_file.exists(), "stale bundle temp file still present");
    assert!(!stale_dir.exists(), "stale restore dir still present");
    for s in &survivors {
        assert!(s.is_file(), "{} was removed", s.display());
    }
    assert!(
        dir_named_like_file.is_dir(),
        "directory with file pattern removed"
    );
    assert!(
        file_named_like_dir.is_file(),
        "file with directory pattern removed"
    );
    if linked {
        assert!(
            fs::symlink_metadata(&link).is_ok(),
            "link with directory pattern removed"
        );
    } else {
        eprintln!("directory link not created on this platform; link case skipped");
    }
    assert_eq!(
        fs::read(keep.join("sentinel")).expect("sentinel kept"),
        b"data",
        "link target content touched"
    );
}
