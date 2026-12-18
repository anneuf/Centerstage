//! Process killed during a write (M1.8). The child process (`src/bin/child.rs`) writes in a
//! loop and acknowledges each successful write on stdout; it is killed after a staggered delay
//! (TerminateProcess / SIGKILL). The OS-crash / power-loss case is covered by the VM evidence
//! of ADR-0010 and is not repeated here.
//!
//! Iterations: small defaults for the gate; `CS_RESILIENCE_ITERATIONS=<n>` for long runs.

mod common;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;

use common::{delay, files, is_temp, report, run_and_kill};
use cs_fixture_gen::{Profile, Spec, generate, write_db};
use cs_repo_format::{export, import_dir, write_to_dir};
use cs_resilience::{band_for, iterations, member, member_number, variants};
use cs_store::Store;

/// Integrity and foreign keys on a separate raw read-only connection.
fn raw_checks(db: &std::path::Path) {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("raw open");
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .expect("integrity_check");
    assert_eq!(integrity, "ok");
    let fk_rows: i64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .expect("foreign_key_check");
    assert_eq!(fk_rows, 0, "foreign key violations");
}

#[test]
fn store_kill_during_write_keeps_every_acknowledged_commit() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db = tmp.path().join("store.sqlite3");
    let fixture = generate(&Spec {
        seed: 3,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    write_db(&db, &fixture).expect("write db");
    let refs: Vec<_> = fixture
        .bands
        .iter()
        .map(|b| b.data.library.clone())
        .collect();
    let bands = [refs[0].band.id, refs[1].band.id];

    let n = iterations(12);
    let mut acked_all = BTreeSet::new();
    let (mut total_acks, mut applied_unacked, mut killed_before_ready) = (0usize, 0usize, 0usize);
    for i in 0..n {
        let first = (i as u64 + 1) * 1_000_000;
        let args = [
            "store".to_owned(),
            db.display().to_string(),
            bands[0].to_string(),
            bands[1].to_string(),
            first.to_string(),
            "0".to_owned(),
        ];
        let k = run_and_kill(&args, delay(i, 250));
        assert!(k.stderr.is_empty(), "child error: {}", k.stderr);
        if k.acks.first().map(String::as_str) != Some("ready") {
            killed_before_ready += 1;
        }
        let acks: Vec<u64> = k
            .acks
            .iter()
            .filter(|l| *l != "ready")
            .map(|l| l.parse().expect("ack number"))
            .collect();
        assert!(acks.iter().copied().eq(first..first + acks.len() as u64));
        total_acks += acks.len();

        let store = Store::open(&db).expect("reopen after kill");
        store.quick_check().expect("quick_check after kill");
        let mut present = BTreeSet::new();
        for (bi, &band) in bands.iter().enumerate() {
            let mut lib = store.read(|r| r.load_library(band)).expect("load library");
            for m in &lib.members {
                assert_eq!(m.band_id, band, "band isolation");
                if let Some(n) = member_number(&m.id) {
                    assert_eq!(band_for(bands, n), band, "member {n} in the wrong band");
                    assert_eq!(m, &member(band, n), "member {n} content");
                    present.insert(n);
                }
            }
            // The fixture data is untouched.
            lib.members.retain(|m| member_number(&m.id).is_none());
            let r = &refs[bi];
            assert!(lib.band == r.band, "band {bi}: band changed");
            assert_eq!(lib.members, r.members, "band {bi}: members changed");
            assert!(lib.songs == r.songs, "band {bi}: songs changed");
            assert!(
                lib.arrangements == r.arrangements,
                "band {bi}: arrangements changed"
            );
            assert!(lib.pages == r.pages, "band {bi}: pages changed");
            assert!(lib.sets == r.sets, "band {bi}: sets changed");
            assert!(lib.shows == r.shows, "band {bi}: shows changed");
            assert!(
                lib.personal_contents == r.personal_contents,
                "band {bi}: personal changed"
            );
            assert!(lib.assets == r.assets, "band {bi}: assets changed");
        }
        let this_run: Vec<u64> = present.range(first..first + 1_000_000).copied().collect();
        assert!(
            this_run
                .iter()
                .copied()
                .eq(first..first + this_run.len() as u64),
            "commits of iteration {i} are not a prefix"
        );
        assert!(
            this_run.len() == acks.len() || this_run.len() == acks.len() + 1,
            "iteration {i}: {} acknowledged, {} present",
            acks.len(),
            this_run.len()
        );
        if this_run.len() > acks.len() {
            applied_unacked += 1; // committed, killed before the ack: normal (ADR-0010)
        }
        acked_all.extend(acks);
        let missing: Vec<_> = acked_all.difference(&present).collect();
        assert!(missing.is_empty(), "lost acknowledged commits: {missing:?}");
        raw_checks(&db);

        // The store accepts new writes.
        let probe = first + 999_999;
        let band = band_for(bands, probe);
        let m = member(band, probe);
        store
            .write(move |w| w.upsert_member(band, &m))
            .expect("write after recovery");
        acked_all.insert(probe);
        store.close().expect("close");
    }
    report(&format!(
        "store kill: {n} iterations, {total_acks} acknowledged commits, 0 lost; \
         {applied_unacked} kills after COMMIT before ack; {killed_before_ready} kills during open"
    ));
}

#[test]
fn repo_writer_kill_leaves_no_torn_files() {
    let v = variants().expect("variants");
    let band = v.a.library.band.id;
    let files_a = export(&v.a).expect("export a");
    let map_a = files_a.to_file_map(&v.assets).expect("map a");
    let map_b = export(&v.b)
        .expect("export b")
        .to_file_map(&v.assets)
        .expect("map b");
    let differing = map_a
        .iter()
        .filter(|(p, b)| map_b.get(*p) != Some(*b))
        .count();
    assert!(differing > 10, "variants must differ in many files");

    let tmp = tempfile::tempdir().expect("temp dir");
    let dir = tmp.path().join("repo");
    std::fs::create_dir(&dir).expect("mkdir");
    write_to_dir(&dir, &files_a, &v.assets).expect("initial write");

    let n = iterations(12);
    let (mut mixed, mut writes) = (0usize, 0usize);
    for i in 0..n {
        let k = run_and_kill(&["repo".as_ref(), dir.as_os_str()], delay(i, 300));
        assert!(k.stderr.is_empty(), "child error: {}", k.stderr);
        writes += k.acks.len();
        let (temps, real): (Vec<_>, Vec<_>) =
            files(&dir).into_iter().partition(|(p, _)| is_temp(p));
        let real: std::collections::BTreeMap<_, _> = real.into_iter().collect();
        assert!(
            real.keys().eq(map_a.keys()),
            "iteration {i}: file set changed (temp files: {})",
            temps.len()
        );
        let (mut from_a, mut from_b) = (0, 0);
        for (rel, bytes) in &real {
            let (a, b) = (&map_a[rel], &map_b[rel]);
            assert!(bytes == a || bytes == b, "iteration {i}: torn file {rel}");
            if a != b {
                if bytes == a {
                    from_a += 1;
                } else {
                    from_b += 1;
                }
            }
        }
        if from_a > 0 && from_b > 0 {
            mixed += 1; // per-file atomicity, not per-repository (expected, see RESULTS.md)
        }
        let outcome = import_dir(&dir, Some(band)).expect("import after kill");
        let blockers: Vec<String> = outcome.write_blockers().map(ToString::to_string).collect();
        assert!(blockers.is_empty(), "iteration {i}: {blockers:?}");
    }
    // The next write succeeds and restores data set A exactly.
    write_to_dir(&dir, &files_a, &v.assets).expect("write after kills");
    let (temps, real): (Vec<_>, Vec<_>) = files(&dir).into_iter().partition(|(p, _)| is_temp(p));
    assert!(
        real.into_iter().eq(map_a.clone()),
        "repository equals A after rewrite"
    );
    let outcome = import_dir(&dir, Some(band)).expect("import");
    assert!(outcome.is_writable());
    assert!(outcome.data == v.a);
    report(&format!(
        "repo kill: {n} iterations, {writes} completed writes, 0 torn files, {mixed} mixed A/B \
         states, {} *.cs-tmp leftovers after the final write",
        temps.len()
    ));
}

/// See `RESULTS.md`, finding F1.
#[test]
fn repo_writer_removes_stale_temp_files() {
    let v = variants().expect("variants");
    let files_a = export(&v.a).expect("export a");
    let tmp = tempfile::tempdir().expect("temp dir");
    let dir = tmp.path();
    write_to_dir(dir, &files_a, &v.assets).expect("write");
    let stale = dir
        .join("songs")
        .join(".0193c3f0-0000-7000-8000-000000000001.json.1-0.cs-tmp");
    std::fs::write(&stale, b"{\"half\": ").expect("plant temp file");
    write_to_dir(dir, &export(&v.b).expect("export b"), &v.assets).expect("write b");
    assert!(!stale.exists(), "stale temp file still present");
}

#[test]
fn bundle_create_kill_leaves_old_or_complete_bundle() {
    let v = variants().expect("variants");
    let mut bytes_a = Vec::new();
    cs_backup::create_bundle(&v.a, &v.assets, &mut bytes_a).expect("bundle a");
    let mut bytes_b = Vec::new();
    cs_backup::create_bundle(&v.b, &v.assets, &mut bytes_b).expect("bundle b");

    let tmp = tempfile::tempdir().expect("temp dir");
    let path = tmp.path().join("band.csbackup");
    let n = iterations(12);
    let (mut absent, mut created) = (0usize, 0usize);
    for i in 0..n {
        let had_old = i % 2 == 0;
        if had_old {
            std::fs::write(&path, &bytes_a).expect("old bundle");
        } else if path.exists() {
            std::fs::remove_file(&path).expect("remove bundle");
        }
        let k = run_and_kill(&["bundle".as_ref(), path.as_os_str()], delay(i, 200));
        assert!(k.stderr.is_empty(), "child error: {}", k.stderr);
        created += k.acks.len();
        if path.exists() {
            let got = std::fs::read(&path).expect("read bundle");
            assert!(
                got == bytes_a || got == bytes_b,
                "iteration {i}: partial bundle"
            );
            cs_backup::read_bundle(got.as_slice()).expect("bundle verifies");
        } else {
            assert!(!had_old, "iteration {i}: old bundle vanished");
            absent += 1;
        }
    }
    let leftovers = std::fs::read_dir(tmp.path())
        .expect("list")
        .filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.file_name().to_string_lossy().ends_with(".cs-tmp"))
        })
        .count();
    report(&format!(
        "bundle create kill: {n} iterations, {created} completed bundles, 0 partial, \
         {absent} absent (no old bundle), {leftovers} *.cs-tmp leftovers"
    ));
}

/// See `RESULTS.md`, finding F2.
#[test]
fn bundle_writer_removes_stale_temp_files() {
    let v = variants().expect("variants");
    let tmp = tempfile::tempdir().expect("temp dir");
    let stale_file = tmp.path().join(".band.csbackup.1-0.cs-tmp");
    let stale_dir = tmp.path().join(".restored.1-0.cs-restore");
    std::fs::write(&stale_file, b"partial").expect("plant temp file");
    std::fs::create_dir(&stale_dir).expect("plant temp dir");
    let bundle = tmp.path().join("band.csbackup");
    cs_backup::create_bundle_file(&v.a, &v.assets, &bundle).expect("bundle");
    let target = tmp.path().join("restored");
    cs_backup::extract_to_dir(BufReader::new(File::open(&bundle).expect("open")), &target)
        .expect("restore");
    assert!(!stale_file.exists(), "stale bundle temp file still present");
    assert!(!stale_dir.exists(), "stale restore temp dir still present");
}

#[test]
fn bundle_extract_kill_leaves_absent_or_complete_target() {
    let v = variants().expect("variants");
    let map_a = export(&v.a)
        .expect("export")
        .to_file_map(&v.assets)
        .expect("map");
    let tmp = tempfile::tempdir().expect("temp dir");
    let bundle = tmp.path().join("band.csbackup");
    cs_backup::create_bundle_file(&v.a, &v.assets, &bundle).expect("bundle");
    // Sanity: a direct restore gives exactly A.
    let check = tmp.path().join("check");
    cs_backup::extract_to_dir(BufReader::new(File::open(&bundle).expect("open")), &check)
        .expect("restore");
    assert!(files(&check) == map_a);

    let n = iterations(12);
    let (mut complete, mut empty, mut leftovers) = (0usize, 0usize, 0usize);
    for i in 0..n {
        let base = tmp.path().join(format!("run{i}"));
        std::fs::create_dir(&base).expect("mkdir");
        let k = run_and_kill(
            &["extract".as_ref(), bundle.as_os_str(), base.as_os_str()],
            delay(i, 300),
        );
        assert!(k.stderr.is_empty(), "child error: {}", k.stderr);
        for ack in &k.acks {
            assert!(
                base.join(format!("t{ack}")).is_dir(),
                "acknowledged restore {ack} missing"
            );
        }
        for entry in std::fs::read_dir(&base).expect("list") {
            let entry = entry.expect("entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".cs-restore") {
                leftovers += 1; // hidden temp dir of the interrupted restore
            } else if name.starts_with('t') {
                let got = files(&entry.path());
                if got.is_empty() {
                    empty += 1; // pre-created target not yet replaced
                } else {
                    assert!(got == map_a, "iteration {i}: partial restore in {name}");
                    complete += 1;
                }
            } else {
                panic!("unexpected entry {name}");
            }
        }
    }
    report(&format!(
        "bundle extract kill: {n} iterations, {complete} complete targets, 0 partial, \
         {empty} empty pre-created targets, {leftovers} *.cs-restore leftovers"
    ));
}
