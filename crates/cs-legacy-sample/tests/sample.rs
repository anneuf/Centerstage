//! End-to-end runs against a synthetic legacy-shaped database (invented rows only).

use std::fs;
use std::path::{Path, PathBuf};

use cs_domain::document::Block;
use cs_legacy_sample::{Error, Options, REPORT_JSON, SOURCE_COPY, run};
use rusqlite::Connection;

/// Invented strings that must never appear in the report.
const SECRETS: [&str; 7] = [
    "Synthetic",
    "Zorblax",
    "Qwertzlyric",
    "Plimbo",
    "Kappa",
    "Testartist",
    "Fnordline",
];

fn make_legacy(path: &Path) {
    let conn = Connection::open(path).expect("create legacy db");
    conn.execute_batch(
        r##"
        CREATE TABLE song (idsong integer NOT NULL, name varchar(45), artist varchar(45),
                           lyrics_pages integer, duration time, pitch varchar(2), tempo integer);
        CREATE TABLE pages (idsong integer, page integer, content varchar(2000));
        CREATE TABLE show (idshow integer NOT NULL, label varchar(45), sets integer, finish datetime);
        CREATE TABLE sets (idshow integer, idset integer, position integer, song integer);
        CREATE TABLE running_show (idrunning_show integer NOT NULL, idshow integer, idsets integer,
                           position integer, song integer, page integer, pages integer, bof integer, eof integer);
        CREATE TABLE pointer (pointer integer NOT NULL DEFAULT '1');
        CREATE TABLE current_show (idshow integer);

        INSERT INTO song VALUES (1, 'Synthetic Alpha', 'Testartist', 2, '00:03:25', 'H', 120);
        INSERT INTO song VALUES (2, 'Synthetic Beta', '', 2, NULL, 'Xq', 0);
        INSERT INTO song VALUES (3, 'Synthetic Gamma', NULL, 1, '4:00', 'Em', NULL);
        INSERT INTO song VALUES (4, '  ', NULL, 0, NULL, NULL, NULL);

        INSERT INTO pages VALUES (1, 1, 'Zorblax line one<br>line &amp; two <span style="color:#ffff00">yellow</span>');
        INSERT INTO pages VALUES (1, 2, '<p>Second <b>page</b></p><script>alert("Qwertzlyric")</script>');
        INSERT INTO pages VALUES (1, 2, '<div>duplicate numbered page</div>');
        INSERT INTO pages VALUES (2, 1, '');
        INSERT INTO pages VALUES (2, 2, '<font color="#80ff80">nested <em>tags <u>deep</u></em></font> &eacute;');
        INSERT INTO pages VALUES (3, 1, 'Am  G  C<br>Fnordline');
        INSERT INTO pages VALUES (99, 1, 'orphan Plimbo');

        INSERT INTO show VALUES (1, 'Synthetic Show Kappa', 2, '2025-05-01 22:00:00');
        INSERT INTO show VALUES (2, NULL, 1, 'garbage');

        INSERT INTO sets VALUES (1, 1, 1, 1);
        INSERT INTO sets VALUES (1, 1, 2, 3);
        INSERT INTO sets VALUES (1, 1, 2, 2);
        INSERT INTO sets VALUES (1, 2, 1, 99);
        INSERT INTO sets VALUES (1, 2, 2, 2);
        INSERT INTO sets VALUES (2, 5, 1, 3);
        INSERT INTO sets VALUES (7, 1, 1, 1);

        INSERT INTO running_show VALUES (1, 1, 1, 1, 1, 1, 2, 1, 0);
        INSERT INTO running_show VALUES (2, 1, 1, 1, 1, 2, 2, 0, 1);
        INSERT INTO pointer VALUES (1);
        INSERT INTO current_show VALUES (1);
        "##,
    )
    .expect("fill legacy db");
}

struct Env {
    _dir: tempfile::TempDir,
    repo_root: PathBuf,
    source: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo_root = dir.path().join("repo-root");
    fs::create_dir_all(repo_root.join("legacy")).expect("legacy dir");
    let source = dir.path().join("share").join("Centerstage.sqlite3");
    fs::create_dir_all(source.parent().expect("parent")).expect("share dir");
    make_legacy(&source);
    Env {
        _dir: dir,
        repo_root,
        source,
    }
}

fn opts(env: &Env, out: PathBuf) -> Options {
    Options {
        source: env.source.clone(),
        out,
        band_name: "Sample Band".into(),
        repo: true,
        force: false,
        keep_copy: false,
        allow_out_anywhere: false,
        repo_root: env.repo_root.clone(),
    }
}

#[test]
fn maps_counts_and_writes_loadable_outputs_without_touching_the_source() {
    let env = env();
    let before_bytes = fs::read(&env.source).expect("read source");
    let before_mtime = fs::metadata(&env.source)
        .and_then(|m| m.modified())
        .expect("mtime");
    let out = env.repo_root.join("legacy").join("sample");

    let report = run(&opts(&env, out.clone())).expect("run");

    // Source untouched (bytes + mtime), no sidecars created next to it.
    assert_eq!(fs::read(&env.source).expect("reread"), before_bytes);
    assert_eq!(
        fs::metadata(&env.source)
            .and_then(|m| m.modified())
            .expect("mtime"),
        before_mtime
    );
    let share = env.source.parent().expect("parent");
    assert_eq!(fs::read_dir(share).expect("list").count(), 1);
    // Copy removed by default.
    assert!(!out.join(SOURCE_COPY).exists());

    let o = &report.output;
    assert_eq!(o["songs"], 3);
    assert_eq!(o["arrangements"], 3);
    assert_eq!(o["pages"], 5);
    assert_eq!(o["shows"], 2);
    assert_eq!(o["sets"], 3);
    assert_eq!(o["set_entries"], 5);
    assert_eq!(o["show_set_slots"], 3);
    let i = &report.issues;
    let expect = [
        ("song_missing_title", 1),
        ("key_german_notation", 1),
        ("key_parse_failure", 1),
        ("tempo_unknown", 2),
        ("duration_unknown", 1),
        ("page_orphaned", 1),
        ("page_empty_skipped", 1),
        ("page_duplicate_number_kept", 1),
        ("chord_like_lines_kept_as_text", 1),
        ("html_active_content_removed", 1),
        ("html_other_tags_stripped", 4),
        ("color_mapped_exact", 1),
        ("color_mapped_nearest", 1),
        ("show_label_missing_generated", 1),
        ("show_date_unparsable", 1),
        ("set_row_unknown_show", 1),
        ("set_entry_duplicate_position_kept", 1),
        ("set_entry_dangling_song_skipped", 1),
        ("ignored_rows:running_show", 2),
        ("ignored_rows:pointer", 1),
        ("ignored_rows:current_show", 1),
    ];
    for (k, v) in expect {
        assert_eq!(i.get(k).copied(), Some(v), "issue {k}");
    }
    assert_eq!(report.source_rows["song"], 4);
    assert!(report.missing_tables.is_empty());

    // Report: counts only, none of the invented source strings.
    let json = fs::read_to_string(out.join(REPORT_JSON)).expect("report");
    for s in SECRETS {
        assert!(!json.contains(s), "report leaks {s}");
    }
    assert!(!report.summary().contains("Synthetic"));

    // The store opens and holds the mapped library.
    let store = cs_store::Store::open(out.join("library.sqlite3")).expect("open store");
    let bands = store.read(|r| r.list_bands()).expect("bands");
    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].name, "Sample Band");
    let lib = store.read(|r| r.load_library(bands[0].id)).expect("load");
    store.close().expect("close");
    let song = |t: &str| {
        lib.songs
            .iter()
            .find(|s| s.title == t)
            .expect("song by title")
    };
    let alpha = song("Synthetic Alpha");
    assert_eq!(alpha.key.map(|k| k.to_string()).as_deref(), Some("B"));
    assert_eq!(alpha.bpm.map(|b| b.hundredths()), Some(12_000));
    assert_eq!(alpha.duration_s, Some(205));
    assert_eq!(alpha.artist.as_deref(), Some("Testartist"));
    let beta = song("Synthetic Beta");
    assert_eq!(
        (beta.key, beta.bpm, beta.artist.as_deref()),
        (None, None, None)
    );
    assert_eq!(song("Synthetic Gamma").duration_s, Some(240));

    let pages_of = |song_title: &str| -> Vec<Vec<String>> {
        let s = song(song_title);
        let arr = lib
            .arrangements
            .iter()
            .find(|a| a.id == s.default_arrangement_id)
            .expect("arrangement");
        arr.page_ids
            .iter()
            .map(|id| {
                let p = lib.pages.iter().find(|p| p.id == *id).expect("page");
                p.document
                    .lines()
                    .map(cs_domain::document::Line::text)
                    .collect()
            })
            .collect()
    };
    assert_eq!(
        pages_of("Synthetic Alpha"),
        [
            vec!["Zorblax line one", "line & two yellow"],
            vec!["Second page"],
            vec!["duplicate numbered page"],
        ]
    );
    assert_eq!(pages_of("Synthetic Beta"), [vec!["nested tags deep é"]]);
    for p in &lib.pages {
        let Block::Lyrics { lines } = &p.document.blocks[0] else {
            panic!("flow page expected");
        };
        for l in lines {
            assert!(!l.text().contains("Qwertzlyric") && !l.text().contains('<'));
        }
    }
    let voices: Vec<&str> = lib
        .pages
        .iter()
        .flat_map(|p| p.document.lines())
        .flat_map(|l| l.spans.iter())
        .filter_map(|s| s.voice.as_ref().map(cs_domain::band::VoiceId::as_str))
        .collect();
    let mut voices = voices;
    voices.sort_unstable();
    assert_eq!(voices, ["voice-1-2", "voice-2"]);

    // Show 1: "Set 1" = [Alpha, Gamma, Beta] (position, then row order), "Set 2" = [Beta].
    let show = lib
        .shows
        .iter()
        .find(|s| s.name == "Synthetic Show Kappa")
        .expect("show");
    assert_eq!(
        show.date.map(|d| d.to_string()).as_deref(),
        Some("2025-05-01")
    );
    let labels: Vec<_> = show.sets.iter().map(|s| s.label.clone()).collect();
    assert_eq!(labels, [Some("Set 1".into()), Some("Set 2".into())]);
    let titles = |set_id| -> Vec<String> {
        let set = lib.sets.iter().find(|s| s.id == set_id).expect("set");
        set.entries
            .iter()
            .map(|e| {
                lib.songs
                    .iter()
                    .find(|s| s.id == e.song_id)
                    .expect("entry song")
                    .title
                    .clone()
            })
            .collect()
    };
    assert_eq!(
        titles(show.sets[0].set_id),
        ["Synthetic Alpha", "Synthetic Gamma", "Synthetic Beta"]
    );
    assert_eq!(titles(show.sets[1].set_id), ["Synthetic Beta"]);
    assert!(
        lib.shows
            .iter()
            .any(|s| s.name == "Show 2" && s.date.is_none())
    );

    // The repository tree imports cleanly.
    let outcome = cs_repo_format::import_dir(&out.join("repo"), None).expect("import repo");
    assert!(outcome.is_writable());
    assert!(outcome.issues.is_empty(), "{:?}", outcome.issues);
}

#[test]
fn out_dir_guard() {
    let env = env();
    // Outside legacy/.
    let outside = env.repo_root.join("elsewhere");
    assert!(matches!(
        run(&opts(&env, outside.clone())),
        Err(Error::OutNotInLegacy { .. })
    ));
    assert!(!outside.exists());
    // legacy/ itself and an escape via `..`.
    assert!(matches!(
        run(&opts(&env, env.repo_root.join("legacy"))),
        Err(Error::OutNotInLegacy { .. })
    ));
    let escape = env.repo_root.join("legacy").join("..").join("escape");
    assert!(run(&opts(&env, escape)).is_err());
    assert!(!env.repo_root.join("escape").exists());

    // Non-empty out refused; --force replaces only own outputs.
    let out = env.repo_root.join("legacy").join("busy");
    fs::create_dir_all(&out).expect("busy");
    fs::write(out.join("keep.txt"), "x").expect("keep");
    assert!(matches!(
        run(&opts(&env, out.clone())),
        Err(Error::OutNotEmpty(_))
    ));
    assert!(!out.join("library.sqlite3").exists());
    let mut forced = opts(&env, out.clone());
    forced.force = true;
    forced.keep_copy = true;
    run(&forced).expect("forced run");
    assert!(out.join(SOURCE_COPY).exists());
    run(&forced).expect("second forced run over own outputs");
    assert!(out.join("keep.txt").exists());
    let store = cs_store::Store::open(out.join("library.sqlite3")).expect("open");
    assert_eq!(store.read(|r| r.list_bands()).expect("bands").len(), 1);
    store.close().expect("close");

    // Anywhere with the explicit flag.
    let mut anywhere = opts(&env, outside.clone());
    anywhere.allow_out_anywhere = true;
    anywhere.repo = false;
    let report = run(&anywhere).expect("anywhere");
    assert!(!report.repo_written && !outside.join("repo").exists());

    // Source inside out is refused.
    let mut inside = opts(&env, env.source.parent().expect("share").to_path_buf());
    inside.allow_out_anywhere = true;
    inside.force = true;
    assert!(matches!(run(&inside), Err(Error::SourceInsideOut)));
}

#[test]
fn missing_optional_tables_and_bad_source() {
    let env = env();
    let conn = Connection::open(&env.source).expect("open");
    conn.execute_batch("DROP TABLE current_show; DROP TABLE running_show;")
        .expect("drop");
    drop(conn);
    let report = run(&opts(&env, env.repo_root.join("legacy").join("m"))).expect("run");
    assert_eq!(report.missing_tables, ["running_show", "current_show"]);
    assert_eq!(report.output["songs"], 3);

    let mut bad = opts(&env, env.repo_root.join("legacy").join("n"));
    bad.source = env.repo_root.join("nope.sqlite3");
    assert!(matches!(run(&bad), Err(Error::Source(..))));
}
