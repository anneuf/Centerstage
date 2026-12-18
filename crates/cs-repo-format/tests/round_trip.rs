//! Round trips: data → files → data, files → data → files, preserved fields, determinism.

mod common;

use std::collections::BTreeMap;

use common::{asset_bytes, band_a, band_a_normalized, id, read_tree, temp_dir};
use cs_repo_format::{
    BandData, CONFLICTS_FIELD, ExportError, RecordKey, export, import_dir, import_files,
    write_to_dir,
};
use serde_json::{Value, json};

fn file_map(data: &BandData) -> BTreeMap<String, Vec<u8>> {
    export(data)
        .expect("export")
        .to_file_map(&asset_bytes())
        .expect("file map")
}

#[test]
fn data_to_files_to_data_in_memory() {
    let files = file_map(&band_a());
    let outcome = import_files(&files, Some(common::band_id())).expect("import");
    assert_eq!(outcome.issues, vec![]);
    assert_eq!(outcome.data, band_a_normalized());
}

#[test]
fn data_to_files_to_data_through_a_directory() {
    let dir = temp_dir();
    let files = export(&band_a()).expect("export");
    write_to_dir(dir.path(), &files, &asset_bytes()).expect("write");
    let outcome = import_dir(dir.path(), None).expect("import");
    assert_eq!(outcome.issues, vec![]);
    assert!(outcome.is_writable());
    assert_eq!(outcome.data, band_a_normalized());
}

#[test]
fn files_to_data_to_files_is_byte_identical() {
    let files = file_map(&band_a());
    let outcome = import_files(&files, None).expect("import");
    let again = file_map(&outcome.data);
    assert_eq!(again, files);

    // Through a directory as well: re-exporting an imported clone writes nothing.
    let dir = temp_dir();
    common::write_tree(dir.path(), &files);
    let imported = import_dir(dir.path(), None).expect("import");
    let report = write_to_dir(
        dir.path(),
        &export(&imported.data).expect("export"),
        &BTreeMap::new(), // every asset is present: the source is never asked
    )
    .expect("write");
    assert!(report.is_noop(), "{report:?}");
    assert_eq!(read_tree(dir.path()), files);
}

#[test]
fn output_does_not_depend_on_vector_order() {
    let mut shuffled = band_a();
    let l = &mut shuffled.library;
    l.members.reverse();
    l.songs.reverse();
    l.arrangements.reverse();
    l.pages.reverse();
    l.personal_contents.reverse();
    assert_eq!(file_map(&shuffled), file_map(&band_a()));
}

#[test]
fn ordered_children_keep_their_order() {
    let data = band_a();
    let outcome = import_files(&file_map(&data), None).expect("import");
    let arr = outcome
        .data
        .library
        .arrangements
        .iter()
        .find(|a| a.id == id(20))
        .expect("arrangement 20");
    // Pages 11, 10: not ID order.
    assert_eq!(arr.page_ids, vec![id(11), id(10)]);
}

#[test]
fn conflicts_round_trip_unchanged_including_unknown_entries() {
    let mut data = band_a();
    let entries = json!([
        {"path": "bpm", "kind": "value", "base": 120, "local": 128, "remote": 132,
         "local_commit": "a", "remote_commit": "b"},
        {"path": "title", "kind": "some-future-kind", "detail": {"nested": [1, 2, {"x": null}]}},
        {"kind": "order", "path": "page_ids", "base": ["x"], "local": [], "remote": ["y", "x"]}
    ]);
    data.preserved.insert(
        RecordKey::Arrangement(id(20)),
        BTreeMap::from([(CONFLICTS_FIELD.to_owned(), entries.clone())]),
    );
    let files = file_map(&data);
    let outcome = import_files(&files, None).expect("import");
    assert_eq!(outcome.issues, vec![]);
    assert_eq!(
        outcome.data.conflicts(&RecordKey::Arrangement(id(20))),
        entries.as_array()
    );
    assert_eq!(file_map(&outcome.data), files);
}

#[test]
fn unknown_top_level_fields_are_preserved() {
    let files = file_map(&band_a());
    let song_path = format!("songs/{}.json", id::<cs_domain::id::SongId>(31));
    let mut song: Value = serde_json::from_slice(&files[&song_path]).expect("json");
    song["future_field"] = json!({"from": "a newer app", "list": [3, 1, 2]});
    let mut edited = files.clone();
    edited.insert(song_path.clone(), serde_json::to_vec(&song).expect("json"));
    let manifest: Value = serde_json::from_slice(&files["manifest.json"]).expect("json");
    let mut manifest = manifest;
    manifest["future_manifest_field"] = json!(true);
    edited.insert(
        "manifest.json".into(),
        serde_json::to_vec(&manifest).expect("json"),
    );

    let outcome = import_files(&edited, None).expect("import");
    assert_eq!(outcome.issues, vec![], "top-level additions do not block");
    assert!(outcome.is_writable());
    let rewritten = file_map(&outcome.data);
    let song_back: Value = serde_json::from_slice(&rewritten[&song_path]).expect("json");
    assert_eq!(song_back, song);
    let manifest_back: Value = serde_json::from_slice(&rewritten["manifest.json"]).expect("json");
    assert_eq!(manifest_back, manifest);
}

#[test]
fn preserved_fields_must_not_shadow_domain_fields_or_dangle() {
    let mut data = band_a();
    data.preserved.insert(
        RecordKey::Song(id(31)),
        BTreeMap::from([("title".to_owned(), json!("shadow"))]),
    );
    assert!(matches!(
        export(&data),
        Err(ExportError::PreservedFieldCollision { .. })
    ));
    let mut data = band_a();
    data.preserved.insert(
        RecordKey::Song(id(999)),
        BTreeMap::from([("_conflicts".to_owned(), json!([]))]),
    );
    assert!(matches!(
        export(&data),
        Err(ExportError::PreservedForMissingRecord(_))
    ));
    let mut data = band_a();
    data.preserved.insert(
        RecordKey::Song(id(31)),
        BTreeMap::from([("_conflicts".to_owned(), json!({"not": "an array"}))]),
    );
    assert!(matches!(
        export(&data),
        Err(ExportError::InvalidConflicts(_))
    ));
}

#[test]
fn invalid_data_is_never_exported() {
    let mut data = band_a();
    data.library.songs[0].title = "   ".into();
    assert!(matches!(export(&data), Err(ExportError::Validation(_))));
    let mut data = band_a();
    data.library.arrangements[0].page_ids.clear();
    assert!(matches!(export(&data), Err(ExportError::Integrity(_))));
}

#[test]
fn manifest_values_survive_a_round_trip() {
    let mut data = band_a();
    data.repo.created_by = "some-other-app/9".into();
    let outcome = import_files(&file_map(&data), None).expect("import");
    assert_eq!(outcome.data.repo.created_by, "some-other-app/9");
    assert_eq!(outcome.manifest.band_name, "Synthetic Band");
}

/// ADR-0019 §3.4: `host_accounts` on member records is an additive `cs-repo v1` field –
/// written only when not empty (older files keep their bytes), read back losslessly, and an
/// explicit `[]` is not reported as data loss.
#[test]
fn member_host_accounts_round_trip_and_are_omitted_when_empty() {
    let plain = file_map(&band_a());
    let mut data = band_a();
    let member = data.library.members[0].id;
    let path = format!("members/{member}.json");
    let before: Value = serde_json::from_slice(&plain[&path]).expect("json");
    assert!(before.get("host_accounts").is_none(), "omitted when empty");

    data.library.members[0].host_accounts = vec![cs_domain::band::HostAccount {
        host: "https://git.example.org".into(),
        user_id: 1234,
        login: "bob".into(),
    }];
    let files = file_map(&data);
    let written: Value = serde_json::from_slice(&files[&path]).expect("json");
    assert_eq!(
        written["host_accounts"],
        json!([{"host": "https://git.example.org", "user_id": 1234, "login": "bob"}])
    );
    let outcome = import_files(&files, None).expect("import");
    assert_eq!(outcome.issues, vec![]);
    let back = outcome
        .data
        .library
        .members
        .iter()
        .find(|m| m.id == member)
        .expect("member");
    assert_eq!(back.host_accounts, data.library.members[0].host_accounts);
    assert_eq!(file_map(&outcome.data), files, "byte identical");

    let mut explicit = before;
    explicit["host_accounts"] = json!([]);
    let mut edited = plain.clone();
    edited.insert(path, serde_json::to_vec(&explicit).expect("json"));
    let outcome = import_files(&edited, None).expect("import");
    assert_eq!(outcome.issues, vec![], "explicit [] is not data loss");
}
