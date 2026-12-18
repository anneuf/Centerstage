//! IPC through Tauri's mock runtime with the app's real config, capability and ACL
//! (`tauri::generate_context!()`): granted commands work on the `main` window only; core,
//! plugin and unknown commands, other windows and remote origins are denied.

use std::path::{Path, PathBuf};

use cs_desktop::{AppState, MAIN_WINDOW, with_commands};
use cs_fixture_gen::{GeneratedBand, Spec, generate};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

fn app(data_dir: &Path) -> App<MockRuntime> {
    with_commands(mock_builder())
        .manage(AppState::open(data_dir.to_path_buf()).expect("first instance"))
        .build(tauri::generate_context!())
        .expect("mock app")
}

fn window(app: &App<MockRuntime>, label: &str) -> WebviewWindow<MockRuntime> {
    WebviewWindowBuilder::new(app, label, Default::default())
        .build()
        .expect("window")
}

const APP_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

fn invoke_from(
    w: &WebviewWindow<MockRuntime>,
    origin: &str,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
    get_ipc_response(
        w,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().expect("url"),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|b| b.deserialize::<Value>().expect("json"))
}

fn invoke(w: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    invoke_from(w, APP_ORIGIN, cmd, args)
}

fn fixture_small() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/small")
}

#[test]
fn granted_commands_work_on_the_main_window() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);

    let info = invoke(&main, "app_info", json!({})).expect("app_info");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["dataDir"], tmp.path().display().to_string());
    assert_eq!(info["libraryError"], Value::Null);

    assert_eq!(invoke(&main, "list_bands", json!({})), Ok(json!([])));

    // Get data in through the application layer (the IPC import needs the native dialog).
    let state = app.state::<AppState>();
    let report = state
        .library()
        .expect("library")
        .import_repository(&fixture_small())
        .expect("import");
    let band = report.band.id.clone();

    let bands = invoke(&main, "list_bands", json!({})).expect("bands");
    assert_eq!(
        bands,
        json!([{ "id": band, "name": report.band.name, "keyNotation": "english" }])
    );
    let summary = invoke(&main, "library_summary", json!({ "bandId": band })).expect("summary");
    assert_eq!(summary["songs"], report.counts.songs);
    assert_eq!(summary["assets"], report.counts.assets);
    let songs = invoke(&main, "list_songs", json!({ "bandId": band })).expect("songs");
    assert_eq!(songs.as_array().map(Vec::len), Some(report.counts.songs));
    let first = &songs[0];
    for field in ["id", "title", "artist", "key", "bpm", "arrangements"] {
        assert!(first.get(field).is_some(), "song row field {field}");
    }
    let none = invoke(
        &main,
        "list_songs",
        json!({ "bandId": band, "query": "zzz-no-such-song-qqq" }),
    );
    assert_eq!(none, Ok(json!([])));
}

#[test]
fn malformed_arguments_are_rejected() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let err =
        invoke(&main, "library_summary", json!({ "bandId": "../../etc" })).expect_err("invalid id");
    assert_eq!(err["code"], "invalid_argument");
    // Missing / wrongly typed arguments fail in deserialization.
    assert!(invoke(&main, "library_summary", json!({})).is_err());
    assert!(invoke(&main, "list_songs", json!({ "bandId": 7 })).is_err());
    // The preview takes only a locale (one of the five UI locales); anything else is refused
    // before a dialog opens. No command accepts a folder.
    for bad in ["xx", "FR", "en-US", "../de", ""] {
        assert!(
            invoke(&main, "preview_band_import", json!({ "locale": bad })).is_err(),
            "{bad}"
        );
    }
    assert!(invoke(&main, "preview_band_import", json!({})).is_err());
    // The selection is typed: wrong shapes and unknown resolutions fail in deserialization.
    for bad in [
        json!({}),
        json!({ "selection": {} }),
        json!({ "selection": { "revision": "r", "items": "song:x" } }),
        json!({ "selection": { "revision": "r", "items": [{ "id": "song:x", "resolution": "delete_local" }] } }),
        json!({ "selection": { "revision": 7, "items": [] } }),
    ] {
        assert!(
            invoke(&main, "import_band_selected", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn core_plugin_and_unknown_commands_are_denied() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    for cmd in [
        "plugin:window|close",
        "plugin:webview|create_webview_window",
        "plugin:event|listen",
        "plugin:path|resolve_directory",
        "plugin:app|version",
        "plugin:fs|read_file",
        "plugin:shell|execute",
        "plugin:dialog|open",
        "plugin:opener|open_url",
        "plugin:http|fetch",
        "no_such_command",
    ] {
        assert!(
            invoke(&main, cmd, json!({})).is_err(),
            "{cmd} must be denied"
        );
    }
}

#[test]
fn other_windows_and_remote_origins_are_denied() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let other = window(&app, "other");
    assert!(invoke(&other, "app_info", json!({})).is_err());
    assert!(invoke(&other, "list_bands", json!({})).is_err());

    let main = window(&app, MAIN_WINDOW);
    for origin in ["https://example.com", "http://localhost:8080"] {
        assert!(
            invoke_from(&main, origin, "list_bands", json!({})).is_err(),
            "{origin} must be denied"
        );
    }
}

#[test]
fn an_unopenable_library_is_reported_by_every_data_command() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let info = invoke(&main, "app_info", json!({})).expect("app_info");
    assert!(info["libraryError"].is_string());
    let err = invoke(&main, "list_bands", json!({})).expect_err("unavailable");
    assert_eq!(err["code"], "library_unavailable");
    // Every UI locale (ADR-0016) is accepted; the library check comes before the dialog.
    for locale in ["en", "de", "fr", "it", "es"] {
        let err = invoke(&main, "preview_band_import", json!({ "locale": locale }))
            .expect_err("unavailable before any dialog");
        assert_eq!(err["code"], "library_unavailable", "{locale}");
    }
    let err = invoke(&main, "refresh_band_import", json!({})).expect_err("unavailable");
    assert_eq!(err["code"], "library_unavailable");
    let err = invoke(
        &main,
        "import_band_selected",
        json!({ "selection": { "revision": "r", "items": [] } }),
    )
    .expect_err("unavailable");
    assert_eq!(err["code"], "library_unavailable");
}

// ---------------------------------------------------------------------------------------------
// Import preview and selective import (M3.2b). The folder dialog cannot run under the mock
// runtime: the tests choose the folder on the Rust side (`AppState::preview_folder`, what the
// dialog of `preview_band_import` does) and use the IPC commands for everything else.

fn small_band() -> GeneratedBand {
    generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("a band")
}

fn write_repo(root: &Path, name: &str, band: &GeneratedBand) -> PathBuf {
    let dir = root.join(name);
    band.write_repo(&dir).expect("repo");
    dir
}

fn items(preview: &Value) -> Vec<Value> {
    ["bandSettings", "members", "songs", "sets", "shows"]
        .iter()
        .flat_map(|g| preview[*g]["items"].as_array().expect("items").clone())
        .collect()
}

fn selection(revision: &Value, items: Value) -> Value {
    json!({ "selection": { "revision": revision, "items": items } })
}

#[test]
fn preview_then_import_a_selection() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let band = small_band();
    let repo = write_repo(tmp.path(), "repo", &band);

    // Nothing to refresh or import before a folder was chosen.
    let err = invoke(&main, "refresh_band_import", json!({})).expect_err("no preview");
    assert_eq!(err["code"], "invalid_argument");
    let err = invoke(
        &main,
        "import_band_selected",
        selection(&json!("r"), json!([])),
    )
    .expect_err("no preview");
    assert_eq!(err["code"], "invalid_argument");

    app.state::<AppState>()
        .preview_folder(&repo)
        .expect("preview");
    let p = invoke(&main, "refresh_band_import", json!({})).expect("refresh");
    // JSON shape the UI relies on (src/ipc.ts).
    assert_eq!(p["band"]["id"], band.data.library.band.id.to_string());
    assert_eq!(p["bandExistsLocally"], false);
    assert!(p["revision"].is_string());
    assert!(p["warnings"].is_array());
    for group in ["bandSettings", "members", "songs", "sets", "shows"] {
        for field in ["new", "unchanged", "changed", "localOnly"] {
            assert!(p[group]["counts"][field].is_u64(), "{group}.{field}");
        }
    }
    let all = items(&p);
    for item in &all {
        for field in [
            "id", "kind", "label", "status", "changes", "needs", "neededBy", "contents",
        ] {
            assert!(item.get(field).is_some(), "item field {field}");
        }
        assert_eq!(item["status"], "new");
    }
    let song = &p["songs"]["items"][0];
    for field in ["arrangements", "pages", "personalContents", "assets"] {
        assert!(song["contents"][field].is_u64(), "contents.{field}");
    }

    // Import one set: its songs (and the members their personal content belongs to) and the
    // band come along automatically; everything else is left out.
    let set = &p["sets"]["items"][0];
    let report = invoke(
        &main,
        "import_band_selected",
        selection(&p["revision"], json!([{ "id": set["id"] }])),
    )
    .expect("import");
    let outcome = &report["selection"];
    for field in [
        "added",
        "replaced",
        "keptLocal",
        "copied",
        "unchanged",
        "notSelected",
        "keptLocalPages",
    ] {
        assert!(outcome[field].is_u64(), "outcome.{field}");
    }
    let auto: Vec<&str> = outcome["autoIncluded"]
        .as_array()
        .expect("autoIncluded")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        auto.contains(
            &p["bandSettings"]["items"][0]["id"]
                .as_str()
                .expect("band id")
        )
    );
    for need in set["needs"].as_array().expect("needs") {
        assert!(auto.contains(&need.as_str().expect("id")), "{need}");
    }
    assert_eq!(outcome["added"], auto.len() + 1);
    assert_eq!(outcome["notSelected"], all.len() - auto.len() - 1);
    for field in [
        "band",
        "counts",
        "assetFilesCopied",
        "assetFilesPresent",
        "assetFilesRepaired",
        "warnings",
    ] {
        assert!(report.get(field).is_some(), "report field {field}");
    }
    let summary = invoke(
        &main,
        "library_summary",
        json!({ "bandId": band.data.library.band.id.to_string() }),
    )
    .expect("summary");
    assert_eq!(summary["sets"], 1);
    assert_eq!(summary["shows"], 0);

    // The preview is used up: a second import needs a new preview.
    let err = invoke(
        &main,
        "import_band_selected",
        selection(&p["revision"], json!([{ "id": set["id"] }])),
    )
    .expect_err("used up");
    assert_eq!(err["code"], "invalid_argument");
}

#[test]
fn a_stale_preview_is_refused_and_can_be_refreshed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let band = small_band();
    let repo = write_repo(tmp.path(), "repo", &band);
    let state = app.state::<AppState>();
    let old = state.preview_folder(&repo).expect("preview");

    // A selection made from another preview.
    let err = invoke(
        &main,
        "import_band_selected",
        selection(&json!("0".repeat(64)), json!([])),
    )
    .expect_err("other preview");
    assert_eq!(err["code"], "stale_preview");

    // The library changes after the preview (another import): `cs-app` refuses the old
    // revision, the command reports it as `stale_preview` and keeps the folder for a refresh.
    state
        .library()
        .expect("library")
        .import_repository(&repo)
        .expect("import");
    let all_new = json!([{ "id": old.songs.items[0].id }]);
    let err = invoke(
        &main,
        "import_band_selected",
        selection(&json!(old.revision), all_new),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_preview", "{err}");

    let fresh = invoke(&main, "refresh_band_import", json!({})).expect("refresh");
    assert_ne!(fresh["revision"], json!(old.revision));
    assert_eq!(fresh["bandExistsLocally"], true);
    let unchanged: Vec<Value> = items(&fresh)
        .iter()
        .map(|i| {
            assert_eq!(i["status"], "unchanged");
            json!({ "id": i["id"] })
        })
        .collect();
    let report = invoke(
        &main,
        "import_band_selected",
        selection(&fresh["revision"], Value::Array(unchanged.clone())),
    )
    .expect("import after refresh");
    assert_eq!(report["selection"]["unchanged"], unchanged.len());
    assert_eq!(report["selection"]["added"], 0);
}

#[test]
fn changed_songs_follow_the_chosen_resolution() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let band = small_band();
    let state = app.state::<AppState>();
    let lib = state.library().expect("library");
    lib.import_repository(&write_repo(tmp.path(), "repo", &band))
        .expect("import");

    // The folder's version differs in two songs' artist.
    let mut changed = band.clone();
    let songs = &mut changed.data.library.songs;
    let (a, b) = (songs[0].id.to_string(), songs[1].id.to_string());
    songs[0].artist = Some("Incoming Artist A".into());
    songs[1].artist = Some("Incoming Artist B".into());
    let repo2 = write_repo(tmp.path(), "repo2", &changed);
    let p = state.preview_folder(&repo2).expect("preview");
    let p = serde_json::to_value(&p).expect("json");
    let item = |id: &str| {
        items(&p)
            .into_iter()
            .find(|i| i["id"] == format!("song:{id}"))
            .expect("item")
    };
    assert_eq!(item(&a)["status"], "changed");
    assert_eq!(item(&a)["changes"]["fields"], json!(["artist"]));
    assert!(item(&a)["changes"]["children"].is_array());

    let picks = json!([
        { "id": format!("song:{a}"), "resolution": "take_incoming" },
        { "id": format!("song:{b}"), "resolution": "keep_both" },
    ]);
    // An overlong copy suffix is refused before anything is read.
    let long = json!({ "selection": {
        "revision": p["revision"], "items": picks, "copyTitleSuffix": " (".repeat(30)
    } });
    let err = invoke(&main, "import_band_selected", long).expect_err("long suffix");
    assert_eq!(err["code"], "invalid_argument");
    // "Keep both" needs a suffix: refused by the selection rules, nothing written.
    let err = invoke(
        &main,
        "import_band_selected",
        selection(&p["revision"], picks.clone()),
    )
    .expect_err("no suffix");
    assert_eq!(err["code"], "refused");

    let ok = json!({ "selection": {
        "revision": p["revision"], "items": picks, "copyTitleSuffix": " (imported)"
    } });
    let report = invoke(&main, "import_band_selected", ok).expect("import");
    assert_eq!(report["selection"]["replaced"], 1);
    assert_eq!(report["selection"]["copied"], 1);
    let rows = invoke(
        &main,
        "list_songs",
        json!({ "bandId": band.data.library.band.id.to_string(), "query": "Incoming Artist" }),
    )
    .expect("songs");
    let rows = rows.as_array().expect("rows");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().any(|r| r["id"] == json!(a)));
    assert!(rows.iter().any(|r| {
        r["id"] != json!(b)
            && r["title"]
                .as_str()
                .is_some_and(|t| t.ends_with(" (imported)"))
    }));
}

// ---------------------------------------------------------------------------------------------
// Library editing (M3.2c): every edit command over IPC, the JSON shapes the UI relies on
// (src/ipc.ts), structured error details and band isolation. Data: synthetic fixtures only.

const NO_SUCH_ID: &str = "018f0000-0000-7000-8000-000000000001";

/// App with the `small` fixture imported; returns the band ID.
fn edit_app(data: &Path) -> (App<MockRuntime>, String) {
    let app = app(data);
    let report = app
        .state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&fixture_small())
        .expect("import");
    (app, report.band.id)
}

/// The first song of `band` (every song of the fixtures is used by a set).
fn first_song(main: &WebviewWindow<MockRuntime>, band: &str) -> Value {
    let songs = invoke(main, "list_songs", json!({ "bandId": band })).expect("songs");
    songs[0]["id"].clone()
}

/// Songs of `band` split into (used by no set, used by a set).
fn songs_by_use(main: &WebviewWindow<MockRuntime>, band: &str) -> (Vec<String>, Vec<String>) {
    let songs = invoke(main, "list_songs", json!({ "bandId": band })).expect("songs");
    let mut free = Vec::new();
    let mut used = Vec::new();
    for row in songs.as_array().expect("rows") {
        let id = row["id"].as_str().expect("id").to_owned();
        let usage =
            invoke(main, "song_usage", json!({ "bandId": band, "songId": id })).expect("usage");
        if usage["sets"].as_array().expect("sets").is_empty() {
            free.push(id);
        } else {
            used.push(id);
        }
    }
    (free, used)
}

fn detail(main: &WebviewWindow<MockRuntime>, band: &str, song: &Value) -> Value {
    invoke(
        main,
        "song_detail",
        json!({ "bandId": band, "songId": song }),
    )
    .expect("detail")
}

fn assert_fields(value: &Value, fields: &[&str], what: &str) {
    for field in fields {
        assert!(value.get(*field).is_some(), "{what} field {field}: {value}");
    }
}

const SONG_FIELDS: &[&str] = &[
    "id",
    "revision",
    "title",
    "artist",
    "durationS",
    "key",
    "bpm",
    "timeSignature",
    "tags",
    "notes",
    "extra",
    "defaultArrangementId",
    "arrangements",
];
const ARRANGEMENT_FIELDS: &[&str] = &[
    "id",
    "songId",
    "revision",
    "name",
    "pageCount",
    "keyOverride",
    "bpmOverride",
    "notes",
    "isDefault",
];
const UNDO_FIELDS: &[&str] = &[
    "id",
    "action",
    "songId",
    "songTitle",
    "arrangementId",
    "arrangementName",
    "atMs",
];
const USAGE_FIELDS: &[&str] = &[
    "sets",
    "shows",
    "isDefaultArrangement",
    "pageDrafts",
    "arrangements",
    "pages",
    "personalContents",
];

#[test]
fn songs_are_created_changed_deleted_and_restored_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);

    let created = invoke(
        &main,
        "create_song",
        json!({
            "bandId": band,
            "song": {
                "title": "Synthetic New Song", "artist": "Synthetic Artist", "durationS": 225,
                "key": "F#m", "keyNotation": "english", "bpm": "92.5", "timeSignature": "6/8",
                "tags": ["rock"], "notes": "Count in twice.",
            },
            "arrangementName": "Standard",
        }),
    )
    .expect("create");
    let song = &created["value"];
    assert_fields(song, SONG_FIELDS, "song");
    assert_eq!(song["title"], "Synthetic New Song");
    assert_eq!(song["durationS"], 225);
    assert_eq!(song["key"], "F#m");
    assert_eq!(song["bpm"], "92.5");
    assert_eq!(song["timeSignature"], "6/8");
    assert_eq!(song["tags"], json!(["rock"]));
    let arrangement = &song["arrangements"][0];
    assert_fields(arrangement, ARRANGEMENT_FIELDS, "arrangement");
    assert_eq!(arrangement["name"], "Standard");
    assert_eq!(arrangement["isDefault"], true);
    assert_eq!(arrangement["pageCount"], 0);
    let undo = &created["undo"];
    assert_fields(undo, UNDO_FIELDS, "undo entry");
    assert_eq!(undo["action"], "create_song");
    assert_eq!(undo["songTitle"], "Synthetic New Song");
    assert!(undo["id"].is_i64() && undo["atMs"].is_i64());
    let id = song["id"].clone();
    assert_eq!(&detail(&main, &band, &id), song);

    // Update with the loaded revision; German key notation (H = B).
    let updated = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": id, "revision": song["revision"],
            "song": { "title": "Synthetic New Song (v2)", "key": "H", "keyNotation": "german" },
        }),
    )
    .expect("update");
    assert_eq!(updated["value"]["title"], "Synthetic New Song (v2)");
    assert_eq!(updated["value"]["key"], "B");
    assert_eq!(updated["value"]["artist"], Value::Null);
    assert_eq!(updated["undo"]["action"], "update_song");
    // No change → no undo entry.
    let same = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": id, "revision": updated["value"]["revision"],
            "song": { "title": "Synthetic New Song (v2)", "key": "B" },
        }),
    )
    .expect("no change");
    assert_eq!(same["undo"], Value::Null);

    // The old revision is stale: refused, nothing overwritten, no details.
    let err = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": id, "revision": song["revision"],
            "song": { "title": "Lost update" },
        }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    assert!(err["message"].is_string());
    assert!(err.get("details").is_none(), "{err}");
    assert_eq!(
        detail(&main, &band, &id)["title"],
        "Synthetic New Song (v2)"
    );

    // Invalid input: field by field.
    let current = detail(&main, &band, &id);
    let err = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": id, "revision": current["revision"],
            "song": { "title": "  ", "bpm": "fast", "durationS": 0, "tags": ["a", "A"] },
        }),
    )
    .expect_err("invalid");
    assert_eq!(err["code"], "invalid_input");
    let fields = err["details"]["fields"].as_array().expect("fields");
    let pairs: Vec<(&str, &str)> = fields
        .iter()
        .map(|f| {
            assert!(f["problem"].is_string(), "{f}");
            (
                f["field"].as_str().expect("field"),
                f["code"].as_str().expect("code"),
            )
        })
        .collect();
    for expected in [
        ("title", "empty"),
        ("bpm", "unparsable"),
        ("durationS", "out_of_range"),
        ("tags[1]", "duplicate"),
    ] {
        assert!(pairs.contains(&expected), "{expected:?} in {pairs:?}");
    }

    // Usage and delete → trash → restore (undo of the trash entry).
    let usage =
        invoke(&main, "song_usage", json!({ "bandId": band, "songId": id })).expect("usage");
    assert_fields(&usage, USAGE_FIELDS, "usage");
    assert_eq!(usage["sets"], json!([]));
    assert_eq!(usage["arrangements"], 1);
    let deleted = invoke(
        &main,
        "delete_song",
        json!({ "bandId": band, "songId": id, "revision": current["revision"] }),
    )
    .expect("delete");
    assert_fields(&deleted, UNDO_FIELDS, "delete entry");
    assert_eq!(deleted["action"], "delete_song");
    let err = invoke(
        &main,
        "song_detail",
        json!({ "bandId": band, "songId": id }),
    )
    .expect_err("gone");
    assert_eq!(err["code"], "not_found");
    let trash = invoke(&main, "list_trash", json!({ "bandId": band })).expect("trash");
    assert_eq!(trash, json!([deleted.clone()]));
    let history = invoke(&main, "undo_history", json!({ "bandId": band })).expect("history");
    assert_eq!(history[0], deleted, "newest first, trash included");
    let restored = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": deleted["id"] }),
    )
    .expect("restore");
    assert_eq!(restored, deleted);
    assert_eq!(
        detail(&main, &band, &id)["title"],
        "Synthetic New Song (v2)"
    );
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": band })),
        Ok(json!([]))
    );

    // Undo of an older step after a later change of the same song: refused.
    let history = invoke(
        &main,
        "undo_history",
        json!({ "bandId": band, "limit": 100 }),
    )
    .expect("history");
    let update_entry = history
        .as_array()
        .expect("entries")
        .iter()
        .find(|e| e["action"] == "update_song")
        .expect("update entry")
        .clone();
    let current = detail(&main, &band, &id);
    invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": id, "revision": current["revision"],
            "song": { "title": "Synthetic New Song (v3)" },
        }),
    )
    .expect("later change");
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": update_entry["id"] }),
    )
    .expect_err("not possible");
    assert_eq!(err["code"], "undo_not_possible");
    assert!(err.get("details").is_none());
    // The newest step can be undone.
    let latest =
        invoke(&main, "undo_history", json!({ "bandId": band, "limit": 1 })).expect("latest");
    assert_eq!(latest.as_array().map(Vec::len), Some(1));
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": latest[0]["id"] }),
    )
    .expect("undo latest");
    assert_eq!(
        detail(&main, &band, &id)["title"],
        "Synthetic New Song (v2)"
    );
}

#[test]
fn arrangements_are_created_renamed_duplicated_deleted_and_purged_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let song = first_song(&main, &band);
    let before = detail(&main, &band, &song);
    let default = before["arrangements"][0].clone();
    assert_eq!(default["isDefault"], true);

    let created = invoke(
        &main,
        "create_arrangement",
        json!({
            "bandId": band, "songId": song,
            "arrangement": { "name": "Acoustic", "keyOverride": "Bb", "bpmOverride": "80" },
        }),
    )
    .expect("create");
    assert_fields(&created["value"], ARRANGEMENT_FIELDS, "arrangement");
    assert_eq!(created["value"]["isDefault"], false);
    assert_eq!(created["value"]["keyOverride"], "Bb");
    assert_eq!(created["undo"]["action"], "create_arrangement");
    assert_eq!(created["undo"]["arrangementName"], "Acoustic");
    let a = created["value"]["id"].clone();

    let renamed = invoke(
        &main,
        "update_arrangement",
        json!({
            "bandId": band, "arrangementId": a, "revision": created["value"]["revision"],
            "arrangement": { "name": "Acoustic (short)" },
        }),
    )
    .expect("rename");
    assert_eq!(renamed["value"]["name"], "Acoustic (short)");
    assert_eq!(renamed["value"]["keyOverride"], Value::Null);
    let err = invoke(
        &main,
        "update_arrangement",
        json!({
            "bandId": band, "arrangementId": a, "revision": created["value"]["revision"],
            "arrangement": { "name": "Lost" },
        }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    let err = invoke(
        &main,
        "update_arrangement",
        json!({
            "bandId": band, "arrangementId": a, "revision": renamed["value"]["revision"],
            "arrangement": { "name": "" , "keyOverride": "X#q" },
        }),
    )
    .expect_err("invalid");
    assert_eq!(err["code"], "invalid_input");
    let fields: Vec<&str> = err["details"]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .filter_map(|f| f["field"].as_str())
        .collect();
    assert!(
        fields.contains(&"name") && fields.contains(&"keyOverride"),
        "{fields:?}"
    );

    // Duplicate the default arrangement (with its pages).
    let copy = invoke(
        &main,
        "duplicate_arrangement",
        json!({ "bandId": band, "arrangementId": default["id"], "name": "Copy" }),
    )
    .expect("duplicate");
    assert_eq!(copy["value"]["pageCount"], default["pageCount"]);
    assert_ne!(copy["value"]["id"], default["id"]);
    assert_eq!(copy["undo"]["action"], "duplicate_arrangement");

    // The default arrangement cannot be deleted: in_use with the usage.
    let usage = invoke(
        &main,
        "arrangement_usage",
        json!({ "bandId": band, "arrangementId": default["id"] }),
    )
    .expect("usage");
    assert_fields(&usage, USAGE_FIELDS, "usage");
    assert_eq!(usage["isDefaultArrangement"], true);
    let err = invoke(
        &main,
        "delete_arrangement",
        json!({ "bandId": band, "arrangementId": default["id"], "revision": default["revision"] }),
    )
    .expect_err("default");
    assert_eq!(err["code"], "in_use");
    assert_eq!(err["details"]["usage"]["isDefaultArrangement"], true);
    assert_fields(&err["details"]["usage"], USAGE_FIELDS, "in_use usage");

    // Delete the copy → trash → purge for good.
    let usage = invoke(
        &main,
        "arrangement_usage",
        json!({ "bandId": band, "arrangementId": copy["value"]["id"] }),
    )
    .expect("usage");
    assert_eq!(usage["pages"], default["pageCount"]);
    assert_eq!(usage["isDefaultArrangement"], false);
    let deleted = invoke(
        &main,
        "delete_arrangement",
        json!({
            "bandId": band, "arrangementId": copy["value"]["id"],
            "revision": copy["value"]["revision"],
        }),
    )
    .expect("delete");
    assert_eq!(deleted["action"], "delete_arrangement");
    assert_eq!(deleted["arrangementName"], "Copy");
    let trash = invoke(&main, "list_trash", json!({ "bandId": band })).expect("trash");
    assert_eq!(trash, json!([deleted.clone()]));
    // Purge refuses ordinary undo entries.
    let err = invoke(
        &main,
        "purge_trash_item",
        json!({ "bandId": band, "entryId": renamed["undo"]["id"] }),
    )
    .expect_err("not trash");
    assert_eq!(err["code"], "invalid_argument");
    assert_eq!(
        invoke(
            &main,
            "purge_trash_item",
            json!({ "bandId": band, "entryId": deleted["id"] }),
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": band })),
        Ok(json!([]))
    );
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": deleted["id"] }),
    )
    .expect_err("purged");
    assert_eq!(err["code"], "not_found");
    let after = detail(&main, &band, &song);
    assert_eq!(
        after["arrangements"].as_array().map(Vec::len),
        Some(before["arrangements"].as_array().map_or(0, Vec::len) + 1)
    );
}

#[test]
fn deleting_a_song_used_by_a_set_removes_its_entries_and_restore_brings_them_back() {
    // Owner decision (ADR-0017, from M3.4a): no refusal; the usage names the sets and shows
    // for the confirmation and one undo step restores the song with its set entries.
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (_, used) = songs_by_use(&main, &band);
    let song = json!(used[0]);
    let current = detail(&main, &band, &song);
    let usage = invoke(
        &main,
        "song_usage",
        json!({ "bandId": band, "songId": song }),
    )
    .expect("usage");
    assert_fields(&usage, USAGE_FIELDS, "usage");
    let sets = usage["sets"].as_array().expect("sets");
    assert!(!sets.is_empty());
    for set in sets {
        assert!(set["id"].is_string() && set["name"].is_string(), "{set}");
    }
    for show in usage["shows"].as_array().expect("shows") {
        assert!(show["name"].is_string(), "{show}");
    }
    assert!(usage["setEntries"].as_u64().expect("setEntries") >= 1);
    let deleted = invoke(
        &main,
        "delete_song",
        json!({ "bandId": band, "songId": song, "revision": current["revision"] }),
    )
    .expect("delete");
    assert_eq!(deleted["action"], "delete_song");
    let listed = |song: &str| {
        invoke(&main, "list_songs", json!({ "bandId": band }))
            .expect("songs")
            .as_array()
            .expect("rows")
            .iter()
            .any(|row| row["id"] == song)
    };
    assert!(!listed(&used[0]), "the song is in the trash");
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": band })),
        Ok(json!([deleted.clone()]))
    );
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": deleted["id"] }),
    )
    .expect("restore");
    assert_eq!(detail(&main, &band, &song)["revision"], current["revision"]);
    assert_eq!(
        invoke(
            &main,
            "song_usage",
            json!({ "bandId": band, "songId": song }),
        )
        .expect("usage"),
        usage,
        "the set entries are back"
    );
}

#[test]
fn editing_is_scoped_to_one_band() {
    // The twin fixture uses the same record IDs in both bands (different records).
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    assert_ne!(a, b);
    let song = first_song(&main, &a);
    let in_a = detail(&main, &a, &song);
    let in_b = detail(&main, &b, &song);
    assert_eq!(in_a["id"], in_b["id"], "same ID in both bands");
    assert_ne!(in_a["revision"], in_b["revision"], "different records");

    // Edits in band A: a changed song, a new arrangement (deleted → trash).
    let updated = invoke(
        &main,
        "update_song",
        json!({
            "bandId": a, "songId": song, "revision": in_a["revision"],
            "song": { "title": "Only in band A" },
        }),
    )
    .expect("update in a");
    let created = invoke(
        &main,
        "create_arrangement",
        json!({ "bandId": a, "songId": song, "arrangement": { "name": "Extra" } }),
    )
    .expect("create");
    let new_arrangement = created["value"].clone();
    let deleted = invoke(
        &main,
        "delete_arrangement",
        json!({
            "bandId": a, "arrangementId": new_arrangement["id"],
            "revision": new_arrangement["revision"],
        }),
    )
    .expect("delete");
    // Band B's record with the same ID is untouched.
    assert_eq!(detail(&main, &b, &song), in_b);

    // A revision loaded in band A does not apply to band B's record.
    let err = invoke(
        &main,
        "update_song",
        json!({ "bandId": b, "songId": song, "revision": in_a["revision"], "song": { "title": "X" } }),
    )
    .expect_err("other band's revision");
    assert_eq!(err["code"], "stale_record");

    // Band B's commands never see band A's own records or entries.
    let other = new_arrangement["id"].clone();
    let calls = [
        (
            "update_arrangement",
            json!({ "bandId": b, "arrangementId": other, "revision": new_arrangement["revision"], "arrangement": { "name": "X" } }),
        ),
        (
            "duplicate_arrangement",
            json!({ "bandId": b, "arrangementId": other, "name": "X" }),
        ),
        (
            "arrangement_usage",
            json!({ "bandId": b, "arrangementId": other }),
        ),
        (
            "delete_arrangement",
            json!({ "bandId": b, "arrangementId": other, "revision": new_arrangement["revision"] }),
        ),
        (
            "undo_edit",
            json!({ "bandId": b, "entryId": deleted["id"] }),
        ),
        (
            "undo_edit",
            json!({ "bandId": b, "entryId": updated["undo"]["id"] }),
        ),
        (
            "purge_trash_item",
            json!({ "bandId": b, "entryId": deleted["id"] }),
        ),
    ];
    for (cmd, args) in calls {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "not_found", "{cmd}: {err}");
    }
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": b })),
        Ok(json!([]))
    );
    assert_eq!(
        invoke(&main, "undo_history", json!({ "bandId": b })),
        Ok(json!([]))
    );
    // Band A still has its trash item and its change; band B is unchanged.
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": a })),
        Ok(json!([deleted.clone()]))
    );
    assert_eq!(detail(&main, &a, &song)["title"], "Only in band A");
    assert_eq!(detail(&main, &b, &song), in_b);
    // A band that is not in the library.
    let err = invoke(&main, "list_trash", json!({ "bandId": NO_SUCH_ID })).expect_err("band");
    assert_eq!(err["code"], "unknown_band");
}

#[test]
fn edit_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let song = first_song(&main, &band);
    let d = detail(&main, &band, &song);

    // IDs are parsed by cs-app: anything but a canonical UUID is invalid_argument.
    for (cmd, args) in [
        ("song_detail", json!({ "bandId": band, "songId": "../x" })),
        ("song_detail", json!({ "bandId": "x", "songId": song })),
        ("song_usage", json!({ "bandId": band, "songId": "SONG" })),
        (
            "arrangement_usage",
            json!({ "bandId": band, "arrangementId": "" }),
        ),
        (
            "duplicate_arrangement",
            json!({ "bandId": band, "arrangementId": "1", "name": "x" }),
        ),
        ("list_trash", json!({ "bandId": "not-a-band" })),
    ] {
        let err = invoke(&main, cmd, args.clone()).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd} {args}");
    }
    // Typed inputs: unknown fields, wrong types and missing arguments fail deserialization.
    for (cmd, args) in [
        (
            "create_song",
            json!({ "bandId": band, "song": { "title": "x", "path": "C:/" }, "arrangementName": "S" }),
        ),
        (
            "create_song",
            json!({ "bandId": band, "song": { "title": "x" } }),
        ),
        (
            "create_song",
            json!({ "bandId": band, "song": { "title": "x", "keyNotation": "french" }, "arrangementName": "S" }),
        ),
        (
            "update_song",
            json!({ "bandId": band, "songId": song, "revision": d["revision"], "song": { "title": 7 } }),
        ),
        (
            "create_arrangement",
            json!({ "bandId": band, "songId": song, "arrangement": { "name": "x", "pageIds": [] } }),
        ),
        ("undo_edit", json!({ "bandId": band, "entryId": "1" })),
        ("purge_trash_item", json!({ "bandId": band })),
    ] {
        let err = invoke(&main, cmd, args.clone()).expect_err(cmd);
        assert!(err.get("code").is_none(), "{cmd} {args}: {err}");
    }
    // Short fields are bounded before anything is read: invalid_input with field details.
    let err = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": song, "revision": d["revision"],
            "song": { "title": "x", "key": "k".repeat(21), "tags": ["t".repeat(201)] },
        }),
    )
    .expect_err("too long");
    assert_eq!(err["code"], "invalid_input");
    assert_eq!(
        err["details"]["fields"]
            .as_array()
            .expect("fields")
            .iter()
            .map(|f| (f["field"].clone(), f["code"].clone()))
            .collect::<Vec<_>>(),
        vec![
            (json!("key"), json!("too_long")),
            (json!("tags[0]"), json!("too_long"))
        ]
    );
    // A request with more than 1 MiB of text is refused as a whole (technical guard).
    let mib = 1 << 20;
    for (cmd, args) in [
        (
            "update_song",
            json!({ "bandId": band, "songId": song, "revision": d["revision"],
                    "song": { "title": "x", "notes": "n".repeat(mib) } }),
        ),
        (
            "create_song",
            json!({ "bandId": band, "song": { "title": "x" }, "arrangementName": "s".repeat(mib + 1) }),
        ),
        (
            "create_arrangement",
            json!({ "bandId": band, "songId": song,
                    "arrangement": { "name": "a".repeat(mib / 2), "notes": "n".repeat(mib / 2 + 1) } }),
        ),
        (
            "duplicate_arrangement",
            json!({ "bandId": band, "arrangementId": d["arrangements"][0]["id"], "name": "s".repeat(mib + 1) }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd}");
        assert!(err.get("details").is_none(), "{cmd}");
    }
    let err = invoke(
        &main,
        "delete_song",
        json!({ "bandId": band, "songId": song, "revision": "r".repeat(129) }),
    )
    .expect_err("long revision");
    assert_eq!(err["code"], "invalid_argument");
    for limit in [0, 101] {
        let err = invoke(
            &main,
            "undo_history",
            json!({ "bandId": band, "limit": limit }),
        )
        .expect_err("limit");
        assert_eq!(err["code"], "invalid_argument", "{limit}");
    }
    // Nothing was written by any of these.
    assert_eq!(
        invoke(&main, "undo_history", json!({ "bandId": band })),
        Ok(json!([]))
    );
    assert_eq!(detail(&main, &band, &song), d);

    // No length limit for artist and notes (owner 2026-12-07): long values are saved as typed.
    let long_artist = "a".repeat(1_000);
    let long_notes = "n".repeat(100_000);
    let saved = invoke(
        &main,
        "update_song",
        json!({
            "bandId": band, "songId": song, "revision": d["revision"],
            "song": { "title": d["title"], "artist": long_artist, "notes": long_notes },
        }),
    )
    .expect("long artist and notes");
    assert_eq!(saved["value"]["artist"], json!(long_artist));
    assert_eq!(saved["value"]["notes"], json!(long_notes));
    let long_name = "Long arrangement name ".repeat(50);
    let created = invoke(
        &main,
        "create_arrangement",
        json!({ "bandId": band, "songId": song, "arrangement": { "name": long_name, "notes": long_notes } }),
    )
    .expect("long name and notes");
    assert_eq!(created["value"]["name"], json!(long_name));
}

#[test]
fn edit_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    for (cmd, args) in [
        ("song_detail", json!({ "bandId": id, "songId": id })),
        (
            "create_song",
            json!({ "bandId": id, "song": { "title": "x" }, "arrangementName": "S" }),
        ),
        (
            "update_song",
            json!({ "bandId": id, "songId": id, "revision": "r", "song": { "title": "x" } }),
        ),
        ("song_usage", json!({ "bandId": id, "songId": id })),
        (
            "delete_song",
            json!({ "bandId": id, "songId": id, "revision": "r" }),
        ),
        (
            "create_arrangement",
            json!({ "bandId": id, "songId": id, "arrangement": { "name": "x" } }),
        ),
        (
            "update_arrangement",
            json!({ "bandId": id, "arrangementId": id, "revision": "r", "arrangement": { "name": "x" } }),
        ),
        (
            "duplicate_arrangement",
            json!({ "bandId": id, "arrangementId": id, "name": "x" }),
        ),
        (
            "arrangement_usage",
            json!({ "bandId": id, "arrangementId": id }),
        ),
        (
            "delete_arrangement",
            json!({ "bandId": id, "arrangementId": id, "revision": "r" }),
        ),
        ("undo_history", json!({ "bandId": id })),
        ("undo_edit", json!({ "bandId": id, "entryId": 1 })),
        ("list_trash", json!({ "bandId": id })),
        ("purge_trash_item", json!({ "bandId": id, "entryId": 1 })),
        ("band_settings", json!({ "bandId": id })),
        (
            "set_band_key_notation",
            json!({ "bandId": id, "revision": "r", "keyNotation": "german" }),
        ),
        (
            "rename_voice",
            json!({ "bandId": id, "revision": "r", "voiceId": "voice-1", "name": "Lead" }),
        ),
        (
            "create_band",
            json!({ "band": { "name": "Synthetic", "locale": "en" } }),
        ),
        (
            "rename_band",
            json!({ "bandId": id, "revision": "r", "name": "Synthetic" }),
        ),
        // Text import: refused before the file dialog opens.
        (
            "propose_text_import",
            json!({ "locale": "en", "format": "auto" }),
        ),
        (
            "repropose_text_import",
            json!({ "token": "text-1", "format": "text" }),
        ),
        (
            "repaginate_text_import",
            json!({ "token": "text-1", "breaks": [] }),
        ),
        (
            "import_text_pages",
            json!({ "bandId": id, "arrangementId": id, "expectedRevision": "r", "token": "text-1", "breaks": [] }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
}

// ---------------------------------------------------------------------------------------------
// Band settings (M3.2e, ADR-0018): the band's key notation over IPC, with revision, undo and
// band isolation. Data: synthetic fixtures only.

const BAND_SETTINGS_FIELDS: &[&str] = &[
    "bandId",
    "revision",
    "name",
    "locale",
    "keyNotation",
    "voicePalette",
];

fn band_settings(main: &WebviewWindow<MockRuntime>, band: &str) -> Value {
    invoke(main, "band_settings", json!({ "bandId": band })).expect("band settings")
}

fn key_notation_of(main: &WebviewWindow<MockRuntime>, band: &str) -> Value {
    let bands = invoke(main, "list_bands", json!({})).expect("bands");
    bands
        .as_array()
        .expect("bands")
        .iter()
        .find(|b| b["id"] == band)
        .expect("band listed")["keyNotation"]
        .clone()
}

#[test]
fn the_band_key_notation_is_set_and_undone_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);

    let settings = band_settings(&main, &band);
    assert_fields(&settings, BAND_SETTINGS_FIELDS, "band settings");
    assert_eq!(settings["bandId"], band);
    let palette = settings["voicePalette"].as_array().expect("voice palette");
    assert!(!palette.is_empty(), "{settings}");
    for voice in palette {
        assert_fields(voice, &["id", "name", "color"], "voice");
    }
    assert_eq!(settings["keyNotation"], "english");
    assert_eq!(key_notation_of(&main, &band), "english");

    let set = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": band, "revision": settings["revision"], "keyNotation": "german" }),
    )
    .expect("set german");
    assert_eq!(set["value"]["keyNotation"], "german");
    assert_eq!(set["value"]["name"], settings["name"]);
    assert_ne!(set["value"]["revision"], settings["revision"]);
    let undo = &set["undo"];
    assert_fields(undo, UNDO_FIELDS, "undo entry");
    assert_eq!(undo["action"], "update_band_settings");
    assert_eq!(undo["songId"], Value::Null);
    assert_eq!(undo["songTitle"], Value::Null);
    assert_eq!(undo["bandName"], settings["name"]);
    assert_eq!(band_settings(&main, &band), set["value"]);
    assert_eq!(key_notation_of(&main, &band), "german");

    // The same value again: no change, no undo entry.
    let same = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": band, "revision": set["value"]["revision"], "keyNotation": "german" }),
    )
    .expect("no change");
    assert_eq!(same["undo"], Value::Null);

    // The old revision is stale: refused, nothing overwritten, no details.
    let err = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": band, "revision": settings["revision"], "keyNotation": "english" }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    assert!(err.get("details").is_none(), "{err}");
    assert_eq!(key_notation_of(&main, &band), "german");

    // The entry is the newest undo step; undo restores English.
    let history = invoke(&main, "undo_history", json!({ "bandId": band })).expect("history");
    assert_eq!(history[0], *undo);
    let undone = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": undo["id"] }),
    )
    .expect("undo");
    assert_eq!(undone, *undo);
    assert_eq!(band_settings(&main, &band)["keyNotation"], "english");
    assert_eq!(key_notation_of(&main, &band), "english");
    // Not in the trash (only deletions are).
    assert_eq!(
        invoke(&main, "list_trash", json!({ "bandId": band })),
        Ok(json!([]))
    );

    // Undo of an older step after a later change of the band: refused.
    let current = band_settings(&main, &band);
    let first = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": band, "revision": current["revision"], "keyNotation": "german" }),
    )
    .expect("german again");
    invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": band, "revision": first["value"]["revision"], "keyNotation": "english" }),
    )
    .expect("english again");
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": first["undo"]["id"] }),
    )
    .expect_err("not possible");
    assert_eq!(err["code"], "undo_not_possible");
    assert_eq!(key_notation_of(&main, &band), "english");
}

#[test]
fn band_settings_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let settings = band_settings(&main, &band);
    let revision = settings["revision"].clone();

    for (cmd, args) in [
        ("band_settings", json!({ "bandId": "../x" })),
        (
            "set_band_key_notation",
            json!({ "bandId": "x", "revision": revision, "keyNotation": "german" }),
        ),
        (
            "set_band_key_notation",
            json!({ "bandId": band, "revision": "r".repeat(129), "keyNotation": "german" }),
        ),
    ] {
        let err = invoke(&main, cmd, args.clone()).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd} {args}");
    }
    // Only the two notations, typed: anything else fails deserialization.
    for bad in [
        json!({ "bandId": band, "revision": revision, "keyNotation": "french" }),
        json!({ "bandId": band, "revision": revision, "keyNotation": "German" }),
        json!({ "bandId": band, "revision": revision, "keyNotation": "de" }),
        json!({ "bandId": band, "revision": revision, "keyNotation": null }),
        json!({ "bandId": band, "revision": revision }),
        json!({ "bandId": band, "keyNotation": "german" }),
    ] {
        let err = invoke(&main, "set_band_key_notation", bad.clone()).expect_err("typed");
        assert!(err.get("code").is_none(), "{bad}: {err}");
    }
    // A band that is not in the library.
    for (cmd, args) in [
        ("band_settings", json!({ "bandId": NO_SUCH_ID })),
        (
            "set_band_key_notation",
            json!({ "bandId": NO_SUCH_ID, "revision": revision, "keyNotation": "german" }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "unknown_band", "{cmd}: {err}");
    }
    // Nothing was written by any of these.
    assert_eq!(band_settings(&main, &band), settings);
    assert_eq!(
        invoke(&main, "undo_history", json!({ "bandId": band })),
        Ok(json!([]))
    );
}

#[test]
fn the_band_key_notation_is_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    let in_a = band_settings(&main, &a);
    let in_b = band_settings(&main, &b);
    assert_ne!(in_a["revision"], in_b["revision"]);

    let set = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": a, "revision": in_a["revision"], "keyNotation": "german" }),
    )
    .expect("set in a");
    assert_eq!(key_notation_of(&main, &a), "german");
    assert_eq!(key_notation_of(&main, &b), "english");
    assert_eq!(band_settings(&main, &b), in_b);

    // A revision of band A does not apply to band B.
    let err = invoke(
        &main,
        "set_band_key_notation",
        json!({ "bandId": b, "revision": set["value"]["revision"], "keyNotation": "german" }),
    )
    .expect_err("other band's revision");
    assert_eq!(err["code"], "stale_record");
    // Band B cannot undo band A's entry and does not list it.
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": b, "entryId": set["undo"]["id"] }),
    )
    .expect_err("other band's entry");
    assert_eq!(err["code"], "not_found", "{err}");
    assert_eq!(
        invoke(&main, "undo_history", json!({ "bandId": b })),
        Ok(json!([]))
    );
    assert_eq!(key_notation_of(&main, &a), "german");
    assert_eq!(band_settings(&main, &b), in_b);
}

// ---------------------------------------------------------------------------------------------
// Voice names (M3.3g): `rename_voice` over IPC – the name only, revision, undo, field errors,
// bounds and band isolation. Data: synthetic fixtures and names only.

fn rename_voice(
    main: &WebviewWindow<MockRuntime>,
    band: &str,
    revision: &Value,
    voice: &Value,
    name: &str,
) -> Result<Value, Value> {
    invoke(
        main,
        "rename_voice",
        json!({ "bandId": band, "revision": revision, "voiceId": voice, "name": name }),
    )
}

#[test]
fn a_voice_is_renamed_and_undone_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let settings = band_settings(&main, &band);
    let palette = settings["voicePalette"]
        .as_array()
        .expect("palette")
        .clone();
    let voice = palette[0]["id"].clone();

    let renamed = rename_voice(
        &main,
        &band,
        &settings["revision"],
        &voice,
        "  Synthetic Lead  ",
    )
    .expect("rename");
    assert_fields(&renamed["value"], BAND_SETTINGS_FIELDS, "band settings");
    let after = renamed["value"]["voicePalette"]
        .as_array()
        .expect("palette");
    // The name only (trimmed); colour, ID and order unchanged.
    assert_eq!(after.len(), palette.len());
    assert_eq!(after[0]["name"], "Synthetic Lead");
    assert_eq!(after[0]["id"], palette[0]["id"]);
    assert_eq!(after[0]["color"], palette[0]["color"]);
    assert_eq!(after[1..], palette[1..]);
    assert_ne!(renamed["value"]["revision"], settings["revision"]);
    let undo = &renamed["undo"];
    assert_fields(undo, UNDO_FIELDS, "undo entry");
    assert_eq!(undo["action"], "update_band_settings");
    assert_eq!(undo["bandName"], settings["name"]);
    assert_eq!(band_settings(&main, &band), renamed["value"]);

    // Stale: the old revision is refused, nothing overwritten.
    let err =
        rename_voice(&main, &band, &settings["revision"], &voice, "Other").expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    // Blank name: a field error on `name`.
    let current = renamed["value"]["revision"].clone();
    let err = rename_voice(&main, &band, &current, &voice, "   ").expect_err("empty");
    assert_eq!(err["code"], "invalid_input");
    assert_eq!(err["details"]["fields"][0]["field"], "name", "{err}");
    assert_eq!(err["details"]["fields"][0]["code"], "empty", "{err}");
    // A voice the palette does not have.
    let err = rename_voice(&main, &band, &current, &json!("voice-99"), "X").expect_err("unknown");
    assert_eq!(err["code"], "not_found", "{err}");
    assert_eq!(band_settings(&main, &band), renamed["value"]);

    // Undo restores the old name.
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": undo["id"] }),
    )
    .expect("undo");
    assert_eq!(band_settings(&main, &band)["voicePalette"], json!(palette));
}

#[test]
fn rename_voice_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let settings = band_settings(&main, &band);
    let revision = settings["revision"].clone();
    let voice = settings["voicePalette"][0]["id"].clone();
    // Long but within the bound: accepted (no domain limit).
    let long = "n".repeat(1024);
    let ok = rename_voice(&main, &band, &revision, &voice, &long).expect("1 KiB name");
    let revision = ok["value"]["revision"].clone();
    for (args, what) in [
        (
            json!({ "bandId": "x", "revision": revision, "voiceId": voice, "name": "A" }),
            "band",
        ),
        (
            json!({ "bandId": band, "revision": "r".repeat(129), "voiceId": voice, "name": "A" }),
            "revision",
        ),
        (
            json!({ "bandId": band, "revision": revision, "voiceId": "v".repeat(129), "name": "A" }),
            "long id",
        ),
        (
            json!({ "bandId": band, "revision": revision, "voiceId": "Voice 1!", "name": "A" }),
            "bad id",
        ),
        (
            json!({ "bandId": band, "revision": revision, "voiceId": voice, "name": "n".repeat(1025) }),
            "long name",
        ),
    ] {
        let err = invoke(&main, "rename_voice", args).expect_err(what);
        assert_eq!(err["code"], "invalid_argument", "{what}: {err}");
    }
    let err = rename_voice(&main, NO_SUCH_ID, &revision, &voice, "A").expect_err("no band");
    assert_eq!(err["code"], "unknown_band");
    // Nothing written by the refused calls.
    assert_eq!(band_settings(&main, &band), ok["value"]);
}

#[test]
fn voice_names_are_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id
        .to_string();
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id
        .to_string();
    let in_a = band_settings(&main, &a);
    let in_b = band_settings(&main, &b);
    let voice = in_a["voicePalette"][0]["id"].clone();
    let set = rename_voice(&main, &a, &in_a["revision"], &voice, "Only in A").expect("rename in a");
    assert_eq!(band_settings(&main, &b), in_b);
    // Band A's revision does not apply to band B; B cannot undo A's entry.
    let err = rename_voice(&main, &b, &set["value"]["revision"], &voice, "X").expect_err("other");
    assert_eq!(err["code"], "stale_record");
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": b, "entryId": set["undo"]["id"] }),
    )
    .expect_err("other band's entry");
    assert_eq!(err["code"], "not_found");
    assert_eq!(band_settings(&main, &b), in_b);
    assert_eq!(
        band_settings(&main, &a)["voicePalette"][0]["name"],
        "Only in A"
    );
}

// ---------------------------------------------------------------------------------------------
// Pages, drafts and the fit gate (M3.3c, ADR-0013): every page command over IPC with the JSON
// shapes the UI relies on (src/ipc.ts), `does_not_fit` details, stale drafts, band isolation.
// Data: synthetic fixtures and synthetic text only.

const PAGE_LIST_FIELDS: &[&str] = &[
    "arrangementId",
    "songId",
    "arrangementRevision",
    "pages",
    "unlistedDrafts",
];
const PAGE_SUMMARY_FIELDS: &[&str] = &[
    "id",
    "number",
    "revision",
    "layout",
    "preview",
    "fits",
    "hasDraft",
    "draftFits",
];
const PAGE_DETAIL_FIELDS: &[&str] = &[
    "pageId",
    "arrangementId",
    "songId",
    "number",
    "revision",
    "library",
    "libraryFit",
    "draft",
];
const DRAFT_DETAIL_FIELDS: &[&str] = &["page", "baseRevision", "stale", "savedAtMs", "fit"];
const DRAFT_SAVED_FIELDS: &[&str] = &["pageId", "savedAtMs", "baseRevision", "stale", "fit"];
const DRAFT_SUMMARY_FIELDS: &[&str] = &[
    "pageId",
    "arrangementId",
    "arrangementName",
    "songId",
    "songTitle",
    "pageNumber",
    "inLibrary",
    "stale",
    "fits",
    "savedAtMs",
];
const FIT_FIELDS: &[&str] = &["fits", "problems", "missingGlyphs"];
const FIT_PROBLEM_FIELDS: &[&str] = &[
    "code",
    "path",
    "block",
    "line",
    "element",
    "chord",
    "otherChord",
    "excessPx",
    "detail",
];
const UNFIT_PAGE_FIELDS: &[&str] = &[
    "itemId",
    "songId",
    "songTitle",
    "arrangementId",
    "arrangementName",
    "pageId",
    "pageNumber",
    "fit",
];
const PAGE_UNDO_FIELDS: &[&str] = &[
    "id",
    "action",
    "songId",
    "songTitle",
    "arrangementId",
    "arrangementName",
    "pageId",
    "pageNumber",
    "atMs",
];

/// A one-block `cs.page/1` document with plain lines, as JSON text (what the UI sends).
fn page_doc(lines: &[&str]) -> String {
    let lines: Vec<Value> = lines
        .iter()
        .map(|t| {
            let spans = if t.is_empty() {
                json!([])
            } else {
                json!([{ "text": t, "voice": null, "bold": false }])
            };
            json!({ "spans": spans, "chords": [] })
        })
        .collect();
    json!({ "schema": "cs.page/1", "blocks": [{ "type": "lyrics", "lines": lines }] }).to_string()
}

/// A line far wider than the stage (synthetic text).
fn too_wide() -> String {
    "Synthetic overflow ".repeat(20)
}

/// The default arrangement of the first song: `(song id, arrangement id)`.
fn first_arrangement(main: &WebviewWindow<MockRuntime>, band: &str) -> (Value, Value) {
    let song = first_song(main, band);
    let d = detail(main, band, &song);
    (song, d["arrangements"][0]["id"].clone())
}

fn page_list(main: &WebviewWindow<MockRuntime>, band: &str, arrangement: &Value) -> Value {
    invoke(
        main,
        "page_list",
        json!({ "bandId": band, "arrangementId": arrangement }),
    )
    .expect("page list")
}

fn page_detail(main: &WebviewWindow<MockRuntime>, band: &str, page: &Value) -> Value {
    invoke(
        main,
        "page_detail",
        json!({ "bandId": band, "pageId": page }),
    )
    .expect("page detail")
}

fn save_draft(
    main: &WebviewWindow<MockRuntime>,
    band: &str,
    page: &Value,
    base: &Value,
    doc: &str,
) -> Value {
    invoke(
        main,
        "save_draft",
        json!({ "bandId": band, "pageId": page, "baseRevision": base, "document": doc }),
    )
    .expect("save draft")
}

#[test]
fn pages_are_listed_created_edited_finished_and_deleted_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (song, arrangement) = first_arrangement(&main, &band);

    let list = page_list(&main, &band, &arrangement);
    assert_fields(&list, PAGE_LIST_FIELDS, "page list");
    assert_eq!(list["songId"], song);
    let before = list["pages"].as_array().expect("pages").len();
    if let Some(first) = list["pages"].get(0) {
        assert_fields(first, PAGE_SUMMARY_FIELDS, "page summary");
        assert_eq!(first["number"], 1);
        assert_eq!(first["hasDraft"], false);
        assert_eq!(first["draftFits"], Value::Null);
    }

    // A new page: an empty library page at the end (it always fits).
    let created = invoke(
        &main,
        "create_page",
        json!({ "bandId": band, "arrangementId": arrangement }),
    )
    .expect("create page");
    let page = created["value"]["pageId"].clone();
    assert_eq!(
        created["value"]["list"]["pages"].as_array().map(Vec::len),
        Some(before + 1)
    );
    let undo = &created["undo"];
    assert_fields(undo, PAGE_UNDO_FIELDS, "page undo entry");
    assert_eq!(undo["action"], "create_page");
    assert_eq!(undo["pageId"], page);
    assert_eq!(undo["pageNumber"], before + 1);

    let d = page_detail(&main, &band, &page);
    assert_fields(&d, PAGE_DETAIL_FIELDS, "page detail");
    assert_eq!(d["draft"], Value::Null);
    assert_eq!(d["number"], before + 1);
    assert_fields(&d["libraryFit"], FIT_FIELDS, "fit report");
    assert_eq!(d["libraryFit"]["fits"], true);
    // The library version is the domain record (snake_case fields as in the band repository).
    for f in [
        "id",
        "band_id",
        "arrangement_id",
        "layout",
        "design",
        "style",
        "document",
    ] {
        assert!(d["library"].get(f).is_some(), "library page field {f}");
    }

    // Autosave: the draft is stored with its fit report, the list marks it.
    let saved = save_draft(
        &main,
        &band,
        &page,
        &d["revision"],
        &page_doc(&["Synthetic line one", "", "Synthetic line two"]),
    );
    assert_fields(&saved, DRAFT_SAVED_FIELDS, "draft saved");
    assert_eq!(saved["pageId"], page);
    assert!(saved["savedAtMs"].is_i64());
    assert_eq!(saved["stale"], false);
    assert_eq!(saved["baseRevision"], d["revision"]);
    assert_eq!(saved["fit"]["fits"], true);
    let row = page_list(&main, &band, &arrangement)["pages"][before].clone();
    assert_eq!(
        (row["hasDraft"].clone(), row["draftFits"].clone()),
        (json!(true), json!(true))
    );
    let drafts = invoke(&main, "page_drafts", json!({ "bandId": band })).expect("drafts");
    assert_eq!(drafts.as_array().map(Vec::len), Some(1));
    assert_fields(&drafts[0], DRAFT_SUMMARY_FIELDS, "draft summary");
    assert_eq!(drafts[0]["pageNumber"], before + 1);
    let with_draft = page_detail(&main, &band, &page);
    assert_fields(&with_draft["draft"], DRAFT_DETAIL_FIELDS, "draft detail");
    assert_eq!(with_draft["draft"]["stale"], false);

    // A page with a draft cannot be deleted: `in_use` names the draft.
    let err = invoke(
        &main,
        "delete_page",
        json!({ "bandId": band, "pageId": page, "revision": d["revision"] }),
    )
    .expect_err("draft blocks delete");
    assert_eq!(err["code"], "in_use");
    assert_eq!(err["details"]["usage"]["pageDrafts"], 1);
    assert_eq!(err["details"]["usage"]["drafts"][0]["pageId"], page);

    // Finish: the draft becomes the library version (undo entry `update_page`).
    let finished = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": d["revision"] }),
    )
    .expect("finish");
    assert_eq!(finished["value"]["draft"], Value::Null);
    assert_ne!(finished["value"]["revision"], d["revision"]);
    assert_eq!(finished["undo"]["action"], "update_page");
    assert_eq!(finished["undo"]["pageNumber"], before + 1);
    let row = page_list(&main, &band, &arrangement)["pages"][before].clone();
    assert_eq!(row["preview"], "Synthetic line one");
    assert_eq!(row["hasDraft"], false);
    // Nothing to finish without a draft: the current detail, no undo entry.
    let again = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": finished["value"]["revision"] }),
    )
    .expect("finish without a draft");
    assert_eq!(again["undo"], Value::Null);

    // Duplicate (library version, right after it) and reorder (no page number).
    let dup = invoke(
        &main,
        "duplicate_page",
        json!({ "bandId": band, "pageId": page }),
    )
    .expect("duplicate");
    assert_eq!(dup["undo"]["action"], "duplicate_page");
    assert_eq!(dup["undo"]["pageNumber"], before + 2);
    let list = &dup["value"]["list"];
    let mut order: Vec<Value> = list["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|p| p["id"].clone())
        .collect();
    order.reverse();
    let reordered = invoke(
        &main,
        "reorder_pages",
        json!({
            "bandId": band, "arrangementId": arrangement,
            "revision": list["arrangementRevision"], "order": order,
        }),
    )
    .expect("reorder");
    assert_eq!(reordered["undo"]["action"], "reorder_pages");
    assert_eq!(reordered["undo"]["pageNumber"], Value::Null);
    assert_eq!(reordered["value"]["pages"][0]["id"], order[0]);
    // The old arrangement revision is stale now.
    let err = invoke(
        &main,
        "reorder_pages",
        json!({
            "bandId": band, "arrangementId": arrangement,
            "revision": list["arrangementRevision"], "order": order,
        }),
    )
    .expect_err("stale order");
    assert_eq!(err["code"], "stale_record");
    // An order that does not list every page exactly once.
    let err = invoke(
        &main,
        "reorder_pages",
        json!({
            "bandId": band, "arrangementId": arrangement,
            "revision": reordered["value"]["arrangementRevision"], "order": [order[0]],
        }),
    )
    .expect_err("incomplete order");
    assert_eq!(err["code"], "invalid_argument");

    // Delete → trash → restore.
    let current = page_detail(&main, &band, &page);
    let deleted = invoke(
        &main,
        "delete_page",
        json!({ "bandId": band, "pageId": page, "revision": current["revision"] }),
    )
    .expect("delete");
    assert_eq!(deleted["action"], "delete_page");
    assert_eq!(deleted["pageId"], page);
    let trash = invoke(&main, "list_trash", json!({ "bandId": band })).expect("trash");
    assert!(trash.as_array().expect("trash").contains(&deleted));
    let err = invoke(
        &main,
        "page_detail",
        json!({ "bandId": band, "pageId": page }),
    )
    .expect_err("deleted");
    assert_eq!(err["code"], "not_found");
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": deleted["id"] }),
    )
    .expect("restore");
    assert_eq!(
        page_detail(&main, &band, &page)["revision"],
        current["revision"]
    );

    // Discard: `false` without a draft, `true` with one; the library version stays.
    let discard = |p: &Value| {
        invoke(
            &main,
            "discard_draft",
            json!({ "bandId": band, "pageId": p }),
        )
        .expect("discard")
    };
    assert_eq!(discard(&page), json!(false));
    save_draft(
        &main,
        &band,
        &page,
        &current["revision"],
        &page_doc(&["Thrown away"]),
    );
    assert_eq!(discard(&page), json!(true));
    let after = page_detail(&main, &band, &page);
    assert_eq!(after["draft"], Value::Null);
    assert_eq!(after["revision"], current["revision"]);
    // A draft equal to the library version is not kept.
    let same = save_draft(
        &main,
        &band,
        &page,
        &current["revision"],
        &page_doc(&["Synthetic line one", "", "Synthetic line two"]),
    );
    assert_eq!(same["savedAtMs"], Value::Null);
    assert_eq!(page_detail(&main, &band, &page)["draft"], Value::Null);
}

#[test]
fn a_page_that_does_not_fit_stays_a_draft_with_its_fit_report() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let created = invoke(
        &main,
        "create_page",
        json!({ "bandId": band, "arrangementId": arrangement, "position": 0 }),
    )
    .expect("create at the start");
    let page = created["value"]["pageId"].clone();
    assert_eq!(created["value"]["list"]["pages"][0]["id"], page);
    let d = page_detail(&main, &band, &page);

    // Autosave never refuses overflowing text; it reports it.
    let wide = too_wide();
    let saved = save_draft(
        &main,
        &band,
        &page,
        &d["revision"],
        &page_doc(&["Synthetic fits", &wide]),
    );
    assert!(saved["savedAtMs"].is_i64());
    assert_eq!(saved["fit"]["fits"], false);
    let row = page_list(&main, &band, &arrangement)["pages"][0].clone();
    assert_eq!(
        (row["fits"].clone(), row["draftFits"].clone()),
        (json!(true), json!(false))
    );

    // The fit gate refuses it with the report in `details.fitReport`; nothing changes.
    let err = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": d["revision"] }),
    )
    .expect_err("does not fit");
    assert_eq!(err["code"], "does_not_fit", "{err}");
    let report = &err["details"]["fitReport"];
    assert_fields(report, FIT_FIELDS, "fit report");
    assert_eq!(report["fits"], false);
    let problem = &report["problems"][0];
    assert_fields(problem, FIT_PROBLEM_FIELDS, "fit problem");
    assert_eq!(problem["code"], "line_too_wide");
    assert_eq!(
        (problem["block"].clone(), problem["line"].clone()),
        (json!(0), json!(1))
    );
    assert!(problem["excessPx"].as_u64().is_some_and(|px| px > 0));
    let still = page_detail(&main, &band, &page);
    assert_eq!(still["revision"], d["revision"]);
    assert_eq!(still["draft"]["fit"]["fits"], false);
    assert_eq!(still["draft"]["fit"]["problems"], report["problems"]);

    // Fixed (the line shortened): the gate lets it through.
    save_draft(
        &main,
        &band,
        &page,
        &d["revision"],
        &page_doc(&["Synthetic fits", "Synthetic short"]),
    );
    let finished = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": d["revision"] }),
    )
    .expect("finish after the fix");
    assert_eq!(finished["value"]["libraryFit"]["fits"], true);
}

#[test]
fn a_draft_goes_stale_when_an_import_changes_its_page() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let band = small_band();
    let state = app.state::<AppState>();
    state
        .library()
        .expect("library")
        .import_repository(&write_repo(tmp.path(), "repo", &band))
        .expect("import");
    let band_id = band.data.library.band.id.to_string();

    // A draft on a page of the folder's first arrangement with pages.
    let page = band.data.library.pages[0].id.to_string();
    let page = json!(page);
    let d = page_detail(&main, &band_id, &page);
    save_draft(
        &main,
        &band_id,
        &page,
        &d["revision"],
        &page_doc(&["Synthetic draft"]),
    );

    // The folder's version of that page changed and does not fit (a too-wide line): the
    // preview lists it in `unfitPages`, the import (take the folder's song) reports it.
    let mut changed = band.clone();
    let mut v = serde_json::to_value(&changed.data.library.pages[0]).expect("page json");
    v["document"] = serde_json::from_str(&page_doc(&[&too_wide()])).expect("doc");
    changed.data.library.pages[0] = serde_json::from_value(v).expect("page");
    let repo2 = write_repo(tmp.path(), "repo2", &changed);
    let preview =
        serde_json::to_value(state.preview_folder(&repo2).expect("preview")).expect("json");
    let unfit = preview["unfitPages"].as_array().expect("unfitPages");
    assert_eq!(unfit.len(), 1, "{unfit:?}");
    assert_fields(&unfit[0], UNFIT_PAGE_FIELDS, "unfit page");
    assert_eq!(unfit[0]["pageId"], page);
    assert_eq!(unfit[0]["fit"]["problems"][0]["code"], "line_too_wide");
    let report = invoke(
        &main,
        "import_band_selected",
        selection(
            &preview["revision"],
            json!([{ "id": unfit[0]["itemId"], "resolution": "take_incoming" }]),
        ),
    )
    .expect("import");
    assert_eq!(report["unfitPages"][0]["pageId"], page);
    assert_fields(
        &report["unfitPages"][0],
        UNFIT_PAGE_FIELDS,
        "unfit page (report)",
    );

    // The draft is stale: finishing against the revision the editor showed is refused, the
    // draft stays; after seeing both versions it can replace the new library version.
    let now = page_detail(&main, &band_id, &page);
    assert_eq!(now["draft"]["stale"], true);
    assert_eq!(now["libraryFit"]["fits"], false);
    assert_ne!(now["revision"], d["revision"]);
    let drafts = invoke(&main, "page_drafts", json!({ "bandId": band_id })).expect("drafts");
    assert_eq!(drafts[0]["stale"], true);
    let err = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band_id, "pageId": page, "expectedRevision": d["revision"] }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    assert_eq!(page_detail(&main, &band_id, &page)["draft"]["stale"], true);
    let kept = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band_id, "pageId": page, "expectedRevision": now["revision"] }),
    )
    .expect("keep mine");
    assert_eq!(kept["value"]["draft"], Value::Null);
    assert_eq!(kept["value"]["libraryFit"]["fits"], true);
}

#[test]
fn page_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let created = invoke(
        &main,
        "create_page",
        json!({ "bandId": band, "arrangementId": arrangement }),
    )
    .expect("create");
    let page = created["value"]["pageId"].clone();
    let rev = page_detail(&main, &band, &page)["revision"].clone();
    let long = "0".repeat(129);

    for bad in ["", "x", "../pages", long.as_str()] {
        for (cmd, args) in [
            ("page_detail", json!({ "bandId": band, "pageId": bad })),
            ("duplicate_page", json!({ "bandId": band, "pageId": bad })),
            ("discard_draft", json!({ "bandId": band, "pageId": bad })),
            (
                "delete_page",
                json!({ "bandId": band, "pageId": bad, "revision": rev }),
            ),
            (
                "finish_page",
                json!({ "bandId": band, "pageId": bad, "expectedRevision": rev }),
            ),
            (
                "save_draft",
                json!({ "bandId": band, "pageId": bad, "document": page_doc(&["x"]) }),
            ),
            ("page_list", json!({ "bandId": band, "arrangementId": bad })),
            (
                "reorder_pages",
                json!({ "bandId": band, "arrangementId": arrangement, "revision": "r", "order": [bad] }),
            ),
        ] {
            let err = invoke(&main, cmd, args).expect_err(cmd);
            assert_eq!(err["code"], "invalid_argument", "{cmd} {bad:?}: {err}");
        }
    }
    // Revisions are bounded.
    for (cmd, args) in [
        (
            "finish_page",
            json!({ "bandId": band, "pageId": page, "expectedRevision": long }),
        ),
        (
            "save_draft",
            json!({ "bandId": band, "pageId": page, "baseRevision": long, "document": page_doc(&["x"]) }),
        ),
        (
            "delete_page",
            json!({ "bandId": band, "pageId": page, "revision": long }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd}");
    }
    // The document: bounded before parsing, then typed; nothing is written either way.
    let huge = page_doc(&[&"x".repeat(1 << 20)]);
    for doc in [
        huge.as_str(),
        "{not json",
        r#"{"schema":"cs.page/1","blocks":[{"type":"script","code":"x"}]}"#,
        r#"{"schema":"cs.page/1","blocks":"lyrics"}"#,
    ] {
        let err = invoke(
            &main,
            "save_draft",
            json!({ "bandId": band, "pageId": page, "baseRevision": rev, "document": doc }),
        )
        .expect_err("bad document");
        assert_eq!(err["code"], "invalid_argument", "{err}");
    }
    assert_eq!(page_detail(&main, &band, &page)["draft"], Value::Null);
    // The document is JSON text, not an object; positions are non-negative; orders are lists.
    assert!(
        invoke(
            &main,
            "save_draft",
            json!({ "bandId": band, "pageId": page, "document": { "schema": "cs.page/1", "blocks": [] } }),
        )
        .is_err()
    );
    assert!(
        invoke(
            &main,
            "create_page",
            json!({ "bandId": band, "arrangementId": arrangement, "position": -1 }),
        )
        .is_err()
    );
    let err = invoke(
        &main,
        "create_page",
        json!({ "bandId": band, "arrangementId": arrangement, "position": 999 }),
    )
    .expect_err("past the end");
    assert_eq!(err["code"], "invalid_argument");
    let too_many: Vec<String> = (0..=10_000).map(|_| NO_SUCH_ID.to_owned()).collect();
    let err = invoke(
        &main,
        "reorder_pages",
        json!({ "bandId": band, "arrangementId": arrangement, "revision": "r", "order": too_many }),
    )
    .expect_err("too many");
    assert_eq!(err["code"], "invalid_argument");
    assert!(
        invoke(
            &main,
            "reorder_pages",
            json!({ "bandId": band, "arrangementId": arrangement, "revision": "r", "order": NO_SUCH_ID }),
        )
        .is_err()
    );
    // Unknown IDs and bands.
    let err = invoke(
        &main,
        "page_detail",
        json!({ "bandId": band, "pageId": NO_SUCH_ID }),
    )
    .expect_err("unknown page");
    assert_eq!(err["code"], "not_found");
    let err = invoke(&main, "page_drafts", json!({ "bandId": NO_SUCH_ID })).expect_err("band");
    assert_eq!(err["code"], "unknown_band");
}

#[test]
fn pages_and_drafts_are_scoped_to_one_band() {
    // The twin fixture uses the same record IDs in both bands (different records).
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    let (_, arrangement) = first_arrangement(&main, &a);
    let list_a = page_list(&main, &a, &arrangement);
    let list_b = page_list(&main, &b, &arrangement);
    let page = list_a["pages"][0]["id"].clone();
    assert_eq!(list_b["pages"][0]["id"], page, "same page ID in both bands");
    assert_ne!(list_a["arrangementRevision"], list_b["arrangementRevision"]);
    let in_a = page_detail(&main, &a, &page);
    let in_b = page_detail(&main, &b, &page);
    assert_ne!(in_a["revision"], in_b["revision"]);

    // A draft in band A is invisible to band B.
    save_draft(
        &main,
        &a,
        &page,
        &in_a["revision"],
        &page_doc(&["Only in band A"]),
    );
    assert_eq!(page_detail(&main, &b, &page), in_b);
    assert_eq!(
        invoke(&main, "page_drafts", json!({ "bandId": b })),
        Ok(json!([]))
    );
    assert_eq!(
        invoke(
            &main,
            "discard_draft",
            json!({ "bandId": b, "pageId": page })
        ),
        Ok(json!(false))
    );
    // Band B finishes nothing (no draft there) and cannot use band A's revisions.
    let none = invoke(
        &main,
        "finish_page",
        json!({ "bandId": b, "pageId": page, "expectedRevision": in_b["revision"] }),
    )
    .expect("nothing to finish in b");
    assert_eq!(none["undo"], Value::Null);
    let err = invoke(
        &main,
        "delete_page",
        json!({ "bandId": b, "pageId": page, "revision": in_a["revision"] }),
    )
    .expect_err("other band's revision");
    assert_eq!(err["code"], "stale_record");
    let order: Vec<Value> = list_b["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|p| p["id"].clone())
        .collect();
    let err = invoke(
        &main,
        "reorder_pages",
        json!({ "bandId": b, "arrangementId": arrangement, "revision": list_a["arrangementRevision"], "order": order }),
    )
    .expect_err("other band's arrangement revision");
    assert_eq!(err["code"], "stale_record");
    // Band A's draft is still there and unchanged.
    assert_eq!(page_detail(&main, &a, &page)["draft"]["stale"], false);
    assert_eq!(page_list(&main, &b, &arrangement), list_b);
}

#[test]
fn page_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    for (cmd, args) in [
        ("page_list", json!({ "bandId": id, "arrangementId": id })),
        ("create_page", json!({ "bandId": id, "arrangementId": id })),
        ("duplicate_page", json!({ "bandId": id, "pageId": id })),
        (
            "delete_page",
            json!({ "bandId": id, "pageId": id, "revision": "r" }),
        ),
        (
            "reorder_pages",
            json!({ "bandId": id, "arrangementId": id, "revision": "r", "order": [id] }),
        ),
        ("page_detail", json!({ "bandId": id, "pageId": id })),
        (
            "save_draft",
            json!({ "bandId": id, "pageId": id, "document": page_doc(&["x"]) }),
        ),
        (
            "finish_page",
            json!({ "bandId": id, "pageId": id, "expectedRevision": "r" }),
        ),
        ("discard_draft", json!({ "bandId": id, "pageId": id })),
        ("page_drafts", json!({ "bandId": id })),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
}

// ---------------------------------------------------------------------------------------------
// Text / ChordPro import (M3.3d, ADR-0013): proposal kept in Rust under a token, breaks from the
// UI, pages that fit → library pages, the others → draft-only pages. The file dialog itself is
// not driven here (tests cannot set the debug environment hook; `unsafe_code` is forbidden):
// the proposal is made through `AppState::propose_text`, as `propose_text_import` does after
// the dialog. Data: synthetic text only.

const TEXT_PROPOSAL_FIELDS: &[&str] = &[
    "token",
    "fileName",
    "format",
    "encoding",
    "lines",
    "sourceLines",
    "breaks",
    "blockStarts",
    "requestedBreaks",
    "pages",
    "notes",
    "metadataSuggestions",
];
const PROPOSED_PAGE_FIELDS: &[&str] = &[
    "firstLine",
    "endLine",
    "lines",
    "fits",
    "problems",
    "missingGlyphs",
];

/// A synthetic ChordPro file: metadata, a comment, two sections, an ignored directive and a
/// second page (forced by `{new_page}`) whose line is far wider than the stage.
fn synthetic_chordpro() -> Vec<u8> {
    format!(
        "{{title: Synthetic Song}}\n{{artist: Test Band}}\n{{key: G}}\n{{capo: 2}}\n\
         {{c: Intro 2x}}\n{{start_of_verse}}\n[G]First synthetic [D]line\nSecond synthetic line\n\
         {{end_of_verse}}\n\n{{soc: Chorus}}\n[C]Chorus synthetic line\n{{eoc}}\n{{new_page}}\n{}\n",
        too_wide()
    )
    .into_bytes()
}

/// Proposes `bytes` as the open text import (what the dialog command does) → the token.
fn propose(app: &App<MockRuntime>, bytes: Vec<u8>, name: &str) -> String {
    app.state::<AppState>()
        .propose_text(
            bytes,
            name.to_owned(),
            cs_desktop::text_import::TextFormat::Auto,
        )
        .expect("proposal")
        .token
}

#[test]
fn a_text_file_is_proposed_repaginated_and_imported_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let list = page_list(&main, &band, &arrangement);
    let before = list["pages"].as_array().expect("pages").len();

    let first = propose(&app, synthetic_chordpro(), "synthetic.cho");
    // Format override: the same bytes read again as plain text, under a new token.
    let plain = invoke(
        &main,
        "repropose_text_import",
        json!({ "token": first, "format": "text" }),
    )
    .expect("repropose as text");
    assert_fields(&plain, TEXT_PROPOSAL_FIELDS, "text proposal");
    assert_eq!(plain["format"], "text");
    assert_eq!(plain["fileName"], "synthetic.cho");
    assert_ne!(plain["token"], first);
    let err = invoke(
        &main,
        "repaginate_text_import",
        json!({ "token": first, "breaks": [] }),
    )
    .expect_err("replaced token");
    assert_eq!(err["code"], "stale_preview");
    // … and back to ChordPro.
    let p = invoke(
        &main,
        "repropose_text_import",
        json!({ "token": plain["token"], "format": "chordpro" }),
    )
    .expect("repropose as chordpro");
    let token = p["token"].clone();
    assert_eq!(p["format"], "chordpro");
    assert_eq!(p["encoding"], "utf8");
    let pages = p["pages"].as_array().expect("pages");
    assert_eq!(pages.len(), 2, "{{new_page}} gives a second page");
    assert_fields(&pages[0], PROPOSED_PAGE_FIELDS, "proposed page");
    assert_eq!(
        (pages[0]["fits"].clone(), pages[1]["fits"].clone()),
        (json!(true), json!(false))
    );
    assert!(
        !pages[1]["problems"]
            .as_array()
            .expect("problems")
            .is_empty()
    );
    let has = |list: &Value, key: &str, value: &str| {
        list.as_array()
            .expect("list")
            .iter()
            .any(|n| n[key] == value)
    };
    assert!(has(&p["metadataSuggestions"], "field", "title"));
    assert!(has(&p["metadataSuggestions"], "field", "artist"));
    assert!(has(&p["notes"], "code", "directive_not_imported"));

    // Repaginate with the user's breaks (no breaks: one page, too wide).
    let one = invoke(
        &main,
        "repaginate_text_import",
        json!({ "token": token, "breaks": [] }),
    )
    .expect("repaginate");
    assert_eq!(one.as_array().map(Vec::len), Some(1));
    assert_eq!(one[0]["fits"], false);
    // Nothing was written by proposing.
    assert_eq!(page_list(&main, &band, &arrangement), list);

    // Import with the proposed breaks, after the first page (or at the start).
    let at = before.min(1);
    let done = invoke(
        &main,
        "import_text_pages",
        json!({
            "bandId": band, "arrangementId": arrangement,
            "expectedRevision": list["arrangementRevision"], "token": token,
            "breaks": p["breaks"], "position": at,
        }),
    )
    .expect("import");
    let imported = done["value"]["pages"].as_array().expect("imported");
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0]["inLibrary"], true);
    assert_eq!(imported[0]["number"], at + 1);
    assert_eq!(imported[1]["inLibrary"], false);
    assert_eq!(imported[1]["number"], Value::Null);
    let after = &done["value"]["list"];
    assert_eq!(after["pages"].as_array().map(Vec::len), Some(before + 1));
    assert_eq!(after["pages"][at]["id"], imported[0]["pageId"]);
    assert!(
        after["unlistedDrafts"]
            .as_array()
            .expect("drafts")
            .contains(&imported[1]["pageId"])
    );
    let undo = &done["undo"];
    assert_fields(undo, PAGE_UNDO_FIELDS, "import undo entry");
    assert_eq!(undo["action"], "import_text");
    assert_eq!(undo["pageId"], imported[0]["pageId"]);
    // The draft-only page opens like any page with a draft and carries its fit report.
    let draft = page_detail(&main, &band, &imported[1]["pageId"]);
    assert_eq!(draft["draft"]["fit"]["fits"], false);

    // The import is closed: its token is gone.
    let err = invoke(
        &main,
        "repaginate_text_import",
        json!({ "token": token, "breaks": [] }),
    )
    .expect_err("finished import");
    assert_eq!(err["code"], "invalid_argument");

    // Undo removes the library page; the draft-only page stays.
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": undo["id"] }),
    )
    .expect("undo");
    let undone = page_list(&main, &band, &arrangement);
    assert_eq!(undone["pages"].as_array().map(Vec::len), Some(before));
    assert!(
        undone["unlistedDrafts"]
            .as_array()
            .expect("drafts")
            .contains(&imported[1]["pageId"])
    );
}

#[test]
fn text_import_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let list = page_list(&main, &band, &arrangement);
    let rev = list["arrangementRevision"].clone();
    let import = |token: &Value, breaks: Value, position: Value, revision: &Value| {
        invoke(
            &main,
            "import_text_pages",
            json!({
                "bandId": band, "arrangementId": arrangement, "expectedRevision": revision,
                "token": token, "breaks": breaks, "position": position,
            }),
        )
    };

    // No open text import.
    let none = json!("text-1");
    let err = import(&none, json!([]), Value::Null, &rev).expect_err("nothing open");
    assert_eq!(err["code"], "invalid_argument");
    let err = invoke(
        &main,
        "repropose_text_import",
        json!({ "token": none, "format": "auto" }),
    )
    .expect_err("nothing open");
    assert_eq!(err["code"], "invalid_argument");

    let token = json!(propose(&app, synthetic_chordpro(), "synthetic.cho"));
    // Breaks: out of range, leaving an empty page, unsorted, too many.
    let lines = app
        .state::<AppState>()
        .pending_text()
        .expect("pending")
        .proposal
        .lines
        .len();
    let many: Vec<usize> = (1..=200).collect();
    for breaks in [
        json!([lines + 5]),
        json!([0]),
        json!([3, 2]),
        json!([2, 2]),
        json!(many),
    ] {
        let err = invoke(
            &main,
            "repaginate_text_import",
            json!({ "token": token, "breaks": breaks }),
        )
        .expect_err("bad breaks");
        assert_eq!(err["code"], "invalid_argument", "{breaks}");
        let err = import(&token, breaks.clone(), Value::Null, &rev).expect_err("bad breaks");
        assert_eq!(err["code"], "invalid_argument", "{breaks}");
    }
    // Tokens: another one is stale, an overlong one is malformed.
    let err = import(&json!("text-999"), json!([]), Value::Null, &rev).expect_err("other");
    assert_eq!(err["code"], "stale_preview");
    let err = import(&json!("t".repeat(200)), json!([]), Value::Null, &rev).expect_err("long");
    assert_eq!(err["code"], "invalid_argument");
    // Positions past the page list.
    let count = list["pages"].as_array().expect("pages").len();
    for position in [json!(count + 1), json!(10_001)] {
        let err = import(&token, json!([]), position.clone(), &rev).expect_err("position");
        assert_eq!(err["code"], "invalid_argument", "{position}");
    }
    // A malformed format or revision.
    assert!(
        invoke(
            &main,
            "repropose_text_import",
            json!({ "token": token, "format": "xml" }),
        )
        .is_err()
    );
    let err = import(&token, json!([]), Value::Null, &json!("r".repeat(200))).expect_err("rev");
    assert_eq!(err["code"], "invalid_argument");

    // The arrangement changed since the preview: stale, nothing written, the import stays open.
    let created = invoke(
        &main,
        "create_page",
        json!({ "bandId": band, "arrangementId": arrangement }),
    )
    .expect("create page");
    let now = created["value"]["list"].clone();
    let err = import(&token, json!([]), Value::Null, &rev).expect_err("stale revision");
    assert_eq!(err["code"], "stale_record");
    assert_eq!(page_list(&main, &band, &arrangement), now);
    let done = import(&token, json!([]), Value::Null, &now["arrangementRevision"])
        .expect("import with the current revision");
    // One page that does not fit: a draft-only page, no undo entry.
    assert_eq!(done["value"]["pages"][0]["inLibrary"], false);
    assert_eq!(done["undo"], Value::Null);

    // Refusals of the file itself carry the reason code.
    let state = app.state::<AppState>();
    let refused = state
        .propose_text(
            b"\n\n".to_vec(),
            "blank.txt".into(),
            cs_desktop::text_import::TextFormat::Auto,
        )
        .expect_err("empty");
    assert_eq!(refused.code(), "empty");
}

#[test]
fn text_imports_are_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    let (_, arrangement) = first_arrangement(&main, &a);
    let list_a = page_list(&main, &a, &arrangement);
    let list_b = page_list(&main, &b, &arrangement);
    let token = propose(
        &app,
        b"Synthetic line one\nSynthetic line two\n".to_vec(),
        "plain.txt",
    );
    // Band A's arrangement revision does not import into band B's arrangement (same ID).
    let err = invoke(
        &main,
        "import_text_pages",
        json!({
            "bandId": b, "arrangementId": arrangement,
            "expectedRevision": list_a["arrangementRevision"], "token": token, "breaks": [],
        }),
    )
    .expect_err("other band's revision");
    assert_eq!(err["code"], "stale_record");
    // With its own revision the page lands in band B only.
    let done = invoke(
        &main,
        "import_text_pages",
        json!({
            "bandId": b, "arrangementId": arrangement,
            "expectedRevision": list_b["arrangementRevision"], "token": token, "breaks": [],
        }),
    )
    .expect("import into b");
    assert_eq!(done["value"]["pages"][0]["inLibrary"], true);
    let b_pages = page_list(&main, &b, &arrangement)["pages"]
        .as_array()
        .expect("pages")
        .len();
    assert_eq!(
        b_pages,
        list_b["pages"].as_array().expect("pages").len() + 1
    );
    assert_eq!(page_list(&main, &a, &arrangement), list_a);
}

// ---------------------------------------------------------------------------------------------
// Creating and renaming a band (M3.3h): a local band from nothing, its name, undo of the
// creation while it is empty. Data: synthetic names only.

fn create_band(main: &WebviewWindow<MockRuntime>, band: Value) -> Result<Value, Value> {
    invoke(main, "create_band", json!({ "band": band }))
}

#[test]
fn a_band_is_created_renamed_and_its_creation_undone_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    assert_eq!(invoke(&main, "list_bands", json!({})), Ok(json!([])));

    let created = create_band(
        &main,
        json!({ "name": "  Synthetic New Band  ", "locale": "de", "keyNotation": "german" }),
    )
    .expect("create");
    let band = created["value"].clone();
    assert_fields(&band, BAND_SETTINGS_FIELDS, "band settings");
    assert_eq!(band["name"], "Synthetic New Band");
    assert_eq!(band["locale"], "de");
    assert_eq!(band["keyNotation"], "german");
    assert!(!band["voicePalette"].as_array().expect("palette").is_empty());
    let id = band["bandId"].as_str().expect("id").to_owned();
    assert_fields(&created["undo"], UNDO_FIELDS, "undo entry");
    assert_eq!(created["undo"]["action"], "create_band");
    let bands = invoke(&main, "list_bands", json!({})).expect("bands");
    assert_eq!(
        bands,
        json!([{ "id": id, "name": "Synthetic New Band", "keyNotation": "german" }])
    );
    assert_eq!(band_settings(&main, &id), band);
    // The key notation is optional (English).
    let second = create_band(&main, json!({ "name": "Synthetic Second", "locale": "en" }))
        .expect("create without notation");
    assert_eq!(second["value"]["keyNotation"], "english");

    // Blank name: a field error, nothing created; malformed input and the 1 KiB bound.
    let err = create_band(&main, json!({ "name": "  ", "locale": "en" })).expect_err("blank");
    assert_eq!(err["code"], "invalid_input");
    assert_eq!(err["details"]["fields"][0]["field"], "name", "{err}");
    assert_eq!(err["details"]["fields"][0]["code"], "empty", "{err}");
    for bad in [
        json!({ "name": "X" }),
        json!({ "name": "X", "locale": "xx" }),
        json!({ "name": "X", "locale": "en", "keyNotation": "french" }),
        json!({ "name": "X", "locale": "en", "extra": 1 }),
    ] {
        assert!(create_band(&main, bad.clone()).is_err(), "{bad}");
    }
    let err = create_band(&main, json!({ "name": "n".repeat(1025), "locale": "en" }))
        .expect_err("too long");
    assert_eq!(err["code"], "invalid_argument");
    assert!(create_band(&main, json!({ "name": "n".repeat(1024), "locale": "en" })).is_ok());
    let count = || {
        invoke(&main, "list_bands", json!({}))
            .expect("bands")
            .as_array()
            .map(Vec::len)
    };
    assert_eq!(count(), Some(3));

    // Rename: trimmed, undo entry, stale revision, blank name, bound, unknown band.
    let renamed = invoke(
        &main,
        "rename_band",
        json!({ "bandId": id, "revision": band["revision"], "name": " Synthetic Renamed " }),
    )
    .expect("rename");
    assert_eq!(renamed["value"]["name"], "Synthetic Renamed");
    assert_eq!(renamed["undo"]["action"], "update_band_settings");
    let rename = |revision: &Value, name: &str| {
        invoke(
            &main,
            "rename_band",
            json!({ "bandId": id, "revision": revision, "name": name }),
        )
    };
    assert_eq!(
        rename(&band["revision"], "Other").expect_err("stale")["code"],
        "stale_record"
    );
    let current = renamed["value"]["revision"].clone();
    let err = rename(&current, " ").expect_err("blank");
    assert_eq!(err["code"], "invalid_input");
    assert_eq!(err["details"]["fields"][0]["field"], "name", "{err}");
    assert_eq!(
        rename(&current, &"n".repeat(1025)).expect_err("long")["code"],
        "invalid_argument"
    );
    let err = invoke(
        &main,
        "rename_band",
        json!({ "bandId": NO_SUCH_ID, "revision": current, "name": "X" }),
    )
    .expect_err("unknown band");
    assert_eq!(err["code"], "unknown_band", "{err}");
    assert_eq!(band_settings(&main, &id), renamed["value"]);

    // Undo the rename, then the creation: the band is gone.
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": id, "entryId": renamed["undo"]["id"] }),
    )
    .expect("undo rename");
    assert_eq!(band_settings(&main, &id)["name"], "Synthetic New Band");
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": id, "entryId": created["undo"]["id"] }),
    )
    .expect("undo create");
    assert_eq!(count(), Some(2));
    assert!(invoke(&main, "band_settings", json!({ "bandId": id })).is_err());
}

#[test]
fn undoing_a_band_creation_is_refused_once_the_band_has_data() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let created = create_band(
        &main,
        json!({ "name": "Synthetic Busy Band", "locale": "en" }),
    )
    .expect("create");
    let id = created["value"]["bandId"].clone();
    invoke(
        &main,
        "create_song",
        json!({ "bandId": id, "song": { "title": "Synthetic Song" }, "arrangementName": "Standard" }),
    )
    .expect("song");
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": id, "entryId": created["undo"]["id"] }),
    )
    .expect_err("band has a song");
    assert_eq!(err["code"], "undo_not_possible");
    assert_eq!(
        invoke(&main, "list_bands", json!({}))
            .expect("bands")
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

// ---------------------------------------------------------------------------------------------
// Sets and shows (M3.4b): the set and show builder's commands over IPC, with revisions, undo,
// the delete rule, the stage check and band isolation. Data: synthetic fixtures only.

const SET_FIELDS: &[&str] = &[
    "id", "revision", "name", "entries", "duration", "fits", "shows",
];
const SET_ENTRY_FIELDS: &[&str] = &[
    "id",
    "songId",
    "songTitle",
    "artist",
    "arrangementId",
    "arrangementName",
    "followsDefault",
    "pageCount",
    "durationS",
    "key",
    "bpm",
    "keyOverride",
    "bpmOverride",
    "note",
    "fits",
    "unfitPages",
    "draftPages",
];
const SHOW_FIELDS: &[&str] = &[
    "id", "revision", "name", "date", "venue", "notes", "sets", "duration", "fits",
];
const SLOT_FIELDS: &[&str] = &[
    "slotId",
    "setId",
    "setName",
    "label",
    "entryCount",
    "duration",
    "fits",
];
const SET_UNDO_FIELDS: &[&str] = &["setId", "setName", "showId", "showName"];

fn set_call(main: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Value {
    invoke(main, cmd, args).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

fn set_detail_of(main: &WebviewWindow<MockRuntime>, band: &str, set: &Value) -> Value {
    set_call(main, "set_detail", json!({ "bandId": band, "setId": set }))
}

fn show_detail_of(main: &WebviewWindow<MockRuntime>, band: &str, show: &Value) -> Value {
    set_call(
        main,
        "show_detail",
        json!({ "bandId": band, "showId": show }),
    )
}

fn entry_ids(set: &Value) -> Vec<Value> {
    set["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|e| e["id"].clone())
        .collect()
}

fn undo(main: &WebviewWindow<MockRuntime>, band: &str, entry: &Value) -> Value {
    set_call(
        main,
        "undo_edit",
        json!({ "bandId": band, "entryId": entry["id"] }),
    )
}

#[test]
fn a_set_is_built_changed_and_undone_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let songs = invoke(&main, "list_songs", json!({ "bandId": band })).expect("songs");
    let s1 = songs[0]["id"].clone();
    let s2 = songs[1]["id"].clone();

    let blank = invoke(&main, "create_set", json!({ "bandId": band, "name": "  " }))
        .expect_err("blank name");
    assert_eq!(blank["code"], "invalid_input");
    assert_eq!(blank["details"]["fields"][0]["field"], "name");
    assert_eq!(blank["details"]["fields"][0]["code"], "empty");

    let created = set_call(
        &main,
        "create_set",
        json!({ "bandId": band, "name": " Synthetic Set " }),
    );
    let set = created["value"].clone();
    assert_fields(&set, SET_FIELDS, "set");
    assert_eq!(set["name"], "Synthetic Set");
    assert_eq!(created["undo"]["action"], "create_set");
    assert_fields(&created["undo"], SET_UNDO_FIELDS, "set undo entry");
    assert_eq!(created["undo"]["setName"], "Synthetic Set");
    let id = set["id"].clone();
    let listed = set_call(&main, "set_list", json!({ "bandId": band }));
    let row = listed
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["id"] == id)
        .expect("listed")
        .clone();
    assert_fields(
        &row,
        &["id", "name", "entryCount", "duration", "showCount"],
        "set row",
    );

    // Entries: two songs, the first again at the top (a song may appear several times).
    let mut revision = set["revision"].clone();
    for (song, position) in [(&s1, None), (&s2, None), (&s1, Some(0))] {
        let mut args = json!({
            "bandId": band, "setId": id, "revision": revision, "songId": song, "entry": {},
        });
        if let Some(p) = position {
            args["position"] = json!(p);
        }
        let added = set_call(&main, "add_set_entry", args);
        assert_eq!(added["undo"]["action"], "add_set_entry");
        revision = added["value"]["revision"].clone();
    }
    let current = set_detail_of(&main, &band, &id);
    let entries = current["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    assert_fields(&entries[0], SET_ENTRY_FIELDS, "set entry");
    assert_eq!(entries[0]["songId"], s1);
    assert_eq!(entries[1]["songId"], s1);
    assert_eq!(entries[2]["songId"], s2);
    assert_eq!(entries[0]["followsDefault"], true);
    // Durations: known seconds added up, unknown ones counted (never guessed).
    let unknown = entries.iter().filter(|e| e["durationS"].is_null()).count();
    let known: u64 = entries.iter().filter_map(|e| e["durationS"].as_u64()).sum();
    assert_eq!(current["duration"]["unknownCount"], unknown);
    assert_eq!(current["duration"]["knownS"], known);

    // Change an entry: explicit arrangement, key override in German notation (H = B), BPM.
    let arrangement = detail(&main, &band, &s2)["arrangements"][0]["id"].clone();
    let entry = entries[2]["id"].clone();
    let updated = set_call(
        &main,
        "update_set_entry",
        json!({
            "bandId": band, "setId": id, "revision": current["revision"], "entryId": entry,
            "entry": {
                "arrangementId": arrangement, "keyOverride": "H", "keyNotation": "german",
                "bpmOverride": "92.5", "note": "Synthetic note",
            },
        }),
    );
    assert_eq!(updated["undo"]["action"], "update_set_entry");
    assert_eq!(updated["undo"]["songId"], s2);
    let changed = &updated["value"]["entries"][2];
    assert_eq!(changed["arrangementId"], arrangement);
    assert_eq!(changed["followsDefault"], false);
    assert_eq!(changed["keyOverride"], "B");
    assert_eq!(changed["key"], "B");
    assert_eq!(changed["bpmOverride"], "92.5");
    assert_eq!(changed["note"], "Synthetic note");
    let bad = invoke(
        &main,
        "update_set_entry",
        json!({
            "bandId": band, "setId": id, "revision": updated["value"]["revision"], "entryId": entry,
            "entry": { "keyOverride": "X#q" },
        }),
    )
    .expect_err("bad key");
    assert_eq!(bad["code"], "invalid_input");
    assert_eq!(bad["details"]["fields"][0]["field"], "keyOverride");

    // Reorder (reversed), then remove the first entry.
    let mut order = entry_ids(&updated["value"]);
    order.reverse();
    let reordered = set_call(
        &main,
        "reorder_set_entries",
        json!({ "bandId": band, "setId": id, "revision": updated["value"]["revision"], "order": order }),
    );
    assert_eq!(entry_ids(&reordered["value"]), order);
    let removed = set_call(
        &main,
        "remove_set_entry",
        json!({
            "bandId": band, "setId": id, "revision": reordered["value"]["revision"],
            "entryId": order[0],
        }),
    );
    assert_eq!(entry_ids(&removed["value"]), order[1..].to_vec());

    // A revision loaded before is stale; rename with the current one.
    let stale = invoke(
        &main,
        "rename_set",
        json!({ "bandId": band, "setId": id, "revision": set["revision"], "name": "Late" }),
    )
    .expect_err("stale");
    assert_eq!(stale["code"], "stale_record");
    let renamed = set_call(
        &main,
        "rename_set",
        json!({
            "bandId": band, "setId": id, "revision": removed["value"]["revision"],
            "name": "Synthetic Set B",
        }),
    );
    assert_eq!(renamed["undo"]["action"], "update_set");

    // Duplicate: same songs, new entry IDs.
    let copy = set_call(
        &main,
        "duplicate_set",
        json!({ "bandId": band, "setId": id, "name": "Synthetic Copy" }),
    );
    assert_eq!(copy["undo"]["action"], "duplicate_set");
    assert_ne!(copy["value"]["id"], id);
    assert_eq!(copy["value"]["entries"].as_array().map(Vec::len), Some(2));
    for e in entry_ids(&copy["value"]) {
        assert!(!order.contains(&e), "new entry IDs");
    }

    // Every step undone, newest first, back to the empty set.
    for step in [
        &copy["undo"],
        &renamed["undo"],
        &removed["undo"],
        &reordered["undo"],
        &updated["undo"],
    ] {
        undo(&main, &band, step);
    }
    let back = set_detail_of(&main, &band, &id);
    assert_eq!(back["name"], "Synthetic Set");
    assert_eq!(entry_ids(&back), entry_ids(&current));
    assert_eq!(back["entries"][2]["followsDefault"], true);
    let err = invoke(
        &main,
        "set_detail",
        json!({ "bandId": band, "setId": copy["value"]["id"] }),
    )
    .expect_err("copy undone");
    assert_eq!(err["code"], "not_found");

    // Delete (no show uses it) → trash, restore.
    let usage = set_call(&main, "set_usage", json!({ "bandId": band, "setId": id }));
    assert_eq!(usage, json!({ "shows": [], "slots": 0 }));
    let deleted = set_call(
        &main,
        "delete_set",
        json!({ "bandId": band, "setId": id, "revision": back["revision"] }),
    );
    assert_eq!(deleted["action"], "delete_set");
    assert_eq!(deleted["setName"], "Synthetic Set");
    let trash = set_call(&main, "list_trash", json!({ "bandId": band }));
    assert_eq!(trash[0], deleted);
    undo(&main, &band, &deleted);
    assert_eq!(
        entry_ids(&set_detail_of(&main, &band, &id)),
        entry_ids(&current)
    );
}

/// A generated band whose first library page has a line far wider than the stage.
fn band_with_unfit_page(root: &Path) -> (App<MockRuntime>, String, String) {
    let app = app(&root.join("data"));
    let mut band = small_band();
    let mut v = serde_json::to_value(&band.data.library.pages[0]).expect("page json");
    v["document"] = serde_json::from_str(&page_doc(&[&too_wide()])).expect("doc");
    band.data.library.pages[0] = serde_json::from_value(v).expect("page");
    let page = band.data.library.pages[0].id.to_string();
    app.state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&write_repo(root, "repo", &band))
        .expect("import");
    (app, band.data.library.band.id.to_string(), page)
}

#[test]
fn a_show_holds_sets_and_is_checked_for_the_stage_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band, page) = band_with_unfit_page(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    // The song and arrangement of the unfit page.
    let songs = invoke(&main, "list_songs", json!({ "bandId": band })).expect("songs");
    let (song, arrangement) = songs
        .as_array()
        .expect("rows")
        .iter()
        .find_map(|row| {
            let d = detail(&main, &band, &row["id"]);
            d["arrangements"]
                .as_array()
                .expect("arrangements")
                .iter()
                .find_map(|a| {
                    let list = page_list(&main, &band, &a["id"]);
                    list["pages"]
                        .as_array()
                        .expect("pages")
                        .iter()
                        .any(|p| p["id"] == page.as_str())
                        .then(|| (row["id"].clone(), a["id"].clone()))
                })
        })
        .expect("the unfit page's arrangement");

    let a = set_call(
        &main,
        "create_set",
        json!({ "bandId": band, "name": "Synthetic A" }),
    );
    let a_id = a["value"]["id"].clone();
    let with_song = set_call(
        &main,
        "add_set_entry",
        json!({
            "bandId": band, "setId": a_id, "revision": a["value"]["revision"], "songId": song,
            "entry": { "arrangementId": arrangement },
        }),
    );
    let entry = &with_song["value"]["entries"][0];
    assert_eq!(entry["fits"], false);
    assert!(
        !entry["unfitPages"]
            .as_array()
            .expect("unfitPages")
            .is_empty()
    );
    assert_eq!(with_song["value"]["fits"], false);
    let b = set_call(
        &main,
        "create_set",
        json!({ "bandId": band, "name": "Synthetic B" }),
    );
    let b_id = b["value"]["id"].clone();

    let bad_date = invoke(
        &main,
        "create_show",
        json!({ "bandId": band, "show": { "name": "Synthetic Show", "date": "31.12.2026" } }),
    )
    .expect_err("date");
    assert_eq!(bad_date["code"], "invalid_input");
    assert_eq!(bad_date["details"]["fields"][0]["field"], "date");
    let created = set_call(
        &main,
        "create_show",
        json!({
            "bandId": band,
            "show": { "name": "Synthetic Show", "date": "2026-12-31", "venue": "Synthetic Hall" },
        }),
    );
    assert_eq!(created["undo"]["action"], "create_show");
    assert_eq!(created["undo"]["showName"], "Synthetic Show");
    let show = created["value"].clone();
    assert_fields(&show, SHOW_FIELDS, "show");
    let id = show["id"].clone();

    // Two slots, a label, reorder.
    let one = set_call(
        &main,
        "add_show_set",
        json!({ "bandId": band, "showId": id, "revision": show["revision"], "setId": a_id }),
    );
    assert_eq!(one["undo"]["action"], "add_show_set");
    assert_eq!(one["undo"]["setName"], "Synthetic A");
    let two = set_call(
        &main,
        "add_show_set",
        json!({
            "bandId": band, "showId": id, "revision": one["value"]["revision"], "setId": b_id,
            "label": "Encore", "position": 1,
        }),
    );
    let slots = two["value"]["sets"].as_array().expect("slots").clone();
    assert_eq!(slots.len(), 2);
    assert_fields(&slots[0], SLOT_FIELDS, "slot");
    assert_eq!(slots[1]["label"], "Encore");
    assert_eq!(two["value"]["fits"], false);
    let labelled = set_call(
        &main,
        "update_show_set",
        json!({
            "bandId": band, "showId": id, "revision": two["value"]["revision"],
            "slotId": slots[0]["slotId"], "label": "Main",
        }),
    );
    assert_eq!(labelled["undo"]["action"], "update_show_set");
    let reordered = set_call(
        &main,
        "reorder_show_sets",
        json!({
            "bandId": band, "showId": id, "revision": labelled["value"]["revision"],
            "order": [slots[1]["slotId"], slots[0]["slotId"]],
        }),
    );
    assert_eq!(reordered["value"]["sets"][0]["setId"], b_id);
    assert_eq!(reordered["undo"]["action"], "reorder_show_sets");
    let rows = set_call(&main, "show_list", json!({ "bandId": band }));
    let row = rows
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["id"] == id)
        .expect("listed")
        .clone();
    assert_fields(
        &row,
        &["id", "name", "date", "venue", "setCount", "duration"],
        "show row",
    );
    assert_eq!(row["setCount"], 2);
    let updated = set_call(
        &main,
        "update_show",
        json!({
            "bandId": band, "showId": id, "revision": reordered["value"]["revision"],
            "show": { "name": "Synthetic Show", "date": "", "notes": "Synthetic notes" },
        }),
    );
    assert_eq!(updated["value"]["date"], Value::Null);
    assert_eq!(updated["value"]["notes"], "Synthetic notes");
    let stale = invoke(
        &main,
        "update_show",
        json!({ "bandId": band, "showId": id, "revision": show["revision"], "show": { "name": "X" } }),
    )
    .expect_err("stale");
    assert_eq!(stale["code"], "stale_record");

    // The stage check: the unfit page blocks; the empty set is a warning only.
    let check = set_call(&main, "check_show", json!({ "bandId": band, "showId": id }));
    assert_fields(
        &check,
        &["showId", "loadable", "unfitPages", "error", "warnings"],
        "show check",
    );
    assert_eq!(check["loadable"], false);
    assert_eq!(check["unfitPages"][0]["pageId"], page.as_str());
    assert_eq!(check["unfitPages"][0]["arrangementId"], arrangement);
    assert!(
        check["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .any(|w| w["code"] == "empty_set" && w["setId"] == b_id),
        "{check}"
    );

    // Deleting a set used by the show removes its slot; restoring brings it back.
    let usage = set_call(&main, "set_usage", json!({ "bandId": band, "setId": b_id }));
    assert_eq!(usage["shows"][0]["id"], id);
    assert_eq!(usage["slots"], 1);
    let b_now = set_detail_of(&main, &band, &b_id);
    let deleted = set_call(
        &main,
        "delete_set",
        json!({ "bandId": band, "setId": b_id, "revision": b_now["revision"] }),
    );
    assert_eq!(
        show_detail_of(&main, &band, &id)["sets"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    undo(&main, &band, &deleted);
    assert_eq!(
        show_detail_of(&main, &band, &id)["sets"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    // Duplicate and delete the show; restore it from the trash.
    let copy = set_call(
        &main,
        "duplicate_show",
        json!({ "bandId": band, "showId": id, "name": "Synthetic Copy" }),
    );
    assert_eq!(copy["undo"]["action"], "duplicate_show");
    assert_eq!(copy["value"]["sets"].as_array().map(Vec::len), Some(2));
    let current = show_detail_of(&main, &band, &id);
    let gone = set_call(
        &main,
        "delete_show",
        json!({ "bandId": band, "showId": id, "revision": current["revision"] }),
    );
    assert_eq!(gone["action"], "delete_show");
    assert_eq!(gone["showName"], "Synthetic Show");
    assert!(
        set_call(&main, "list_trash", json!({ "bandId": band }))
            .as_array()
            .expect("trash")
            .contains(&gone)
    );
    undo(&main, &band, &gone);
    assert_eq!(show_detail_of(&main, &band, &id), current);
    // Undo the slot steps back to the empty show.
    for step in [
        &updated["undo"],
        &reordered["undo"],
        &labelled["undo"],
        &two["undo"],
        &one["undo"],
    ] {
        undo(&main, &band, step);
    }
    assert_eq!(show_detail_of(&main, &band, &id)["sets"], json!([]));
}

#[test]
fn set_and_show_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let song = first_song(&main, &band);
    let set = set_call(
        &main,
        "create_set",
        json!({ "bandId": band, "name": "Synthetic" }),
    )["value"]
        .clone();
    let show = set_call(
        &main,
        "create_show",
        json!({ "bandId": band, "show": { "name": "Synthetic" } }),
    )["value"]
        .clone();
    let (sid, srev) = (set["id"].clone(), set["revision"].clone());
    let (hid, hrev) = (show["id"].clone(), show["revision"].clone());
    let long = "x".repeat((1 << 20) + 1);
    let invalid_argument = [
        ("set_detail", json!({ "bandId": band, "setId": "../x" })),
        ("show_detail", json!({ "bandId": band, "showId": "x" })),
        ("create_set", json!({ "bandId": band, "name": long })),
        (
            "rename_set",
            json!({ "bandId": band, "setId": sid, "revision": "r".repeat(129), "name": "X" }),
        ),
        (
            "remove_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "entryId": "nope" }),
        ),
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": {}, "position": 10_001 }),
        ),
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": {}, "position": 5 }),
        ),
        (
            "reorder_set_entries",
            json!({ "bandId": band, "setId": sid, "revision": srev, "order": vec![NO_SUCH_ID; 10_001] }),
        ),
        (
            "reorder_set_entries",
            json!({ "bandId": band, "setId": sid, "revision": srev, "order": ["nope"] }),
        ),
        (
            "reorder_show_sets",
            json!({ "bandId": band, "showId": hid, "revision": hrev, "order": [NO_SUCH_ID] }),
        ),
        (
            "add_show_set",
            json!({ "bandId": band, "showId": hid, "revision": hrev, "setId": sid, "label": long }),
        ),
        (
            "update_show_set",
            json!({ "bandId": band, "showId": hid, "revision": hrev, "slotId": "nope" }),
        ),
        (
            "create_show",
            json!({ "bandId": band, "show": { "name": "X", "notes": long } }),
        ),
    ];
    for (cmd, args) in invalid_argument {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd}: {err}");
    }
    let too_long = [
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": { "keyOverride": "C".repeat(21) } }),
            "keyOverride",
        ),
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": { "bpmOverride": "1".repeat(21) } }),
            "bpmOverride",
        ),
        (
            "create_show",
            json!({ "bandId": band, "show": { "name": "X", "date": "2".repeat(21) } }),
            "date",
        ),
    ];
    for (cmd, args, field) in too_long {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "invalid_input", "{cmd}: {err}");
        assert_eq!(err["details"]["fields"][0]["field"], field);
        assert_eq!(err["details"]["fields"][0]["code"], "too_long");
    }
    // Typed inputs: unknown fields and wrong types fail in deserialization.
    for (cmd, args) in [
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": { "path": "/etc" } }),
        ),
        (
            "add_set_entry",
            json!({ "bandId": band, "setId": sid, "revision": srev, "songId": song, "entry": {}, "position": -1 }),
        ),
        (
            "create_show",
            json!({ "bandId": band, "show": { "name": "X", "sql": "drop" } }),
        ),
        ("create_show", json!({ "bandId": band, "show": {} })),
        (
            "reorder_show_sets",
            json!({ "bandId": band, "showId": hid, "revision": hrev, "order": "x" }),
        ),
    ] {
        assert!(invoke(&main, cmd, args.clone()).is_err(), "{cmd} {args}");
    }
    // Nothing was written by the refused calls.
    assert_eq!(set_detail_of(&main, &band, &sid)["revision"], srev);
    assert_eq!(show_detail_of(&main, &band, &hid)["revision"], hrev);
}

#[test]
fn sets_and_shows_are_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    // The twin bands use the same set IDs (different records).
    let sets_a = set_call(&main, "set_list", json!({ "bandId": a }));
    let sets_b = set_call(&main, "set_list", json!({ "bandId": b }));
    let shared = sets_a[0]["id"].clone();
    assert!(
        sets_b
            .as_array()
            .expect("rows")
            .iter()
            .any(|r| r["id"] == shared),
        "same set ID in both bands"
    );
    let in_a = set_detail_of(&main, &a, &shared);
    let in_b = set_detail_of(&main, &b, &shared);
    assert_ne!(in_a["revision"], in_b["revision"]);
    let renamed = set_call(
        &main,
        "rename_set",
        json!({ "bandId": a, "setId": shared, "revision": in_a["revision"], "name": "Only in A" }),
    );
    assert_eq!(set_detail_of(&main, &b, &shared), in_b);
    // Band A's revision does not apply to band B's record.
    let err = invoke(
        &main,
        "rename_set",
        json!({ "bandId": b, "setId": shared, "revision": renamed["value"]["revision"], "name": "X" }),
    )
    .expect_err("other band's revision");
    assert_eq!(err["code"], "stale_record");

    // Records created in band A are not found from band B.
    let own = set_call(&main, "create_set", json!({ "bandId": a, "name": "Own" }))["value"].clone();
    let show = set_call(
        &main,
        "create_show",
        json!({ "bandId": a, "show": { "name": "Own show" } }),
    );
    let sh = show["value"].clone();
    for (cmd, args) in [
        ("set_detail", json!({ "bandId": b, "setId": own["id"] })),
        ("set_usage", json!({ "bandId": b, "setId": own["id"] })),
        (
            "delete_set",
            json!({ "bandId": b, "setId": own["id"], "revision": own["revision"] }),
        ),
        (
            "duplicate_set",
            json!({ "bandId": b, "setId": own["id"], "name": "X" }),
        ),
        ("show_detail", json!({ "bandId": b, "showId": sh["id"] })),
        ("check_show", json!({ "bandId": b, "showId": sh["id"] })),
        (
            "add_show_set",
            json!({ "bandId": b, "showId": sh["id"], "revision": sh["revision"], "setId": shared }),
        ),
        (
            "undo_edit",
            json!({ "bandId": b, "entryId": show["undo"]["id"] }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "not_found", "{cmd}: {err}");
    }
    // A set of band B cannot go into band A's show (the same ID names band A's own set).
    let added = set_call(
        &main,
        "add_show_set",
        json!({ "bandId": a, "showId": sh["id"], "revision": sh["revision"], "setId": shared }),
    );
    assert_eq!(added["value"]["sets"][0]["setName"], "Only in A");
    let err = invoke(&main, "show_list", json!({ "bandId": NO_SUCH_ID })).expect_err("band");
    assert_eq!(err["code"], "unknown_band");
}

#[test]
fn set_and_show_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    let calls = [
        ("set_list", json!({ "bandId": id })),
        ("set_detail", json!({ "bandId": id, "setId": id })),
        ("create_set", json!({ "bandId": id, "name": "x" })),
        (
            "rename_set",
            json!({ "bandId": id, "setId": id, "revision": "r", "name": "x" }),
        ),
        (
            "duplicate_set",
            json!({ "bandId": id, "setId": id, "name": "x" }),
        ),
        ("set_usage", json!({ "bandId": id, "setId": id })),
        (
            "delete_set",
            json!({ "bandId": id, "setId": id, "revision": "r" }),
        ),
        (
            "add_set_entry",
            json!({ "bandId": id, "setId": id, "revision": "r", "songId": id, "entry": {} }),
        ),
        (
            "update_set_entry",
            json!({ "bandId": id, "setId": id, "revision": "r", "entryId": id, "entry": {} }),
        ),
        (
            "remove_set_entry",
            json!({ "bandId": id, "setId": id, "revision": "r", "entryId": id }),
        ),
        (
            "reorder_set_entries",
            json!({ "bandId": id, "setId": id, "revision": "r", "order": [] }),
        ),
        ("show_list", json!({ "bandId": id })),
        ("show_detail", json!({ "bandId": id, "showId": id })),
        (
            "create_show",
            json!({ "bandId": id, "show": { "name": "x" } }),
        ),
        (
            "update_show",
            json!({ "bandId": id, "showId": id, "revision": "r", "show": { "name": "x" } }),
        ),
        (
            "duplicate_show",
            json!({ "bandId": id, "showId": id, "name": "x" }),
        ),
        (
            "delete_show",
            json!({ "bandId": id, "showId": id, "revision": "r" }),
        ),
        (
            "add_show_set",
            json!({ "bandId": id, "showId": id, "revision": "r", "setId": id }),
        ),
        (
            "update_show_set",
            json!({ "bandId": id, "showId": id, "revision": "r", "slotId": id }),
        ),
        (
            "remove_show_set",
            json!({ "bandId": id, "showId": id, "revision": "r", "slotId": id }),
        ),
        (
            "reorder_show_sets",
            json!({ "bandId": id, "showId": id, "revision": "r", "order": [] }),
        ),
        ("check_show", json!({ "bandId": id, "showId": id })),
    ];
    assert_eq!(calls.len(), 22);
    for (cmd, args) in calls {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
}

// ---------------------------------------------------------------------------------------------
// PDFs (M3.5b, ADR-0007): the PDF file dialog is not driven here (tests cannot set the debug
// environment hook): a PDF is added through `commands::add_pdf_path`, what `add_pdf` does with
// the chosen file; everything else goes over IPC. Synthetic PDFs only.

use cs_desktop::commands::add_pdf_path;
use cs_fixture_gen::pdf::synthetic_pdf;
use tauri::ipc::InvokeResponseBody;

/// Writes `bytes` to `dir/name` and adds it to `band` → the `Edited<PdfAdded>` JSON.
fn add_pdf(app: &App<MockRuntime>, band: &str, dir: &Path, name: &str, bytes: &[u8]) -> Value {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write pdf");
    let added = add_pdf_path(&app.state::<AppState>(), band, &path).expect("add pdf");
    serde_json::to_value(added).expect("json")
}

fn add_pdf_code(app: &App<MockRuntime>, band: &str, path: &Path) -> &'static str {
    add_pdf_path(&app.state::<AppState>(), band, path)
        .expect_err("refused")
        .code
}

/// `asset_bytes` answers raw bytes (not JSON).
fn asset_bytes(
    main: &WebviewWindow<MockRuntime>,
    band: &str,
    hash: &Value,
) -> Result<Vec<u8>, Value> {
    get_ipc_response(
        main,
        InvokeRequest {
            cmd: "asset_bytes".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_ORIGIN.parse().expect("url"),
            body: InvokeBody::Json(json!({ "bandId": band, "hash": hash })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|b| match b {
        InvokeResponseBody::Raw(bytes) => bytes,
        InvokeResponseBody::Json(text) => panic!("expected raw bytes, got {text}"),
    })
}

fn asset_use(main: &WebviewWindow<MockRuntime>, band: &str, hash: &Value) -> Value {
    let list = invoke(main, "asset_list", json!({ "bandId": band })).expect("asset list");
    list.as_array()
        .expect("assets")
        .iter()
        .find(|a| a["hash"] == *hash)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The PDF views (`asset`, `pdf_pages`) of a page's library version.
fn pdf_views(main: &WebviewWindow<MockRuntime>, band: &str, page: &Value) -> Vec<(Value, Value)> {
    let d = page_detail(main, band, page);
    let mut views = Vec::new();
    for block in d["library"]["document"]["blocks"]
        .as_array()
        .expect("blocks")
    {
        for el in block["elements"].as_array().into_iter().flatten() {
            if el["kind"]["type"] == "pdf_view" {
                views.push((el["kind"]["asset"].clone(), el["kind"]["pdf_pages"].clone()));
            }
        }
    }
    views
}

#[test]
fn pdfs_are_added_paged_replaced_and_undone_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let old_bytes = synthetic_pdf("Synthetic sheet v1", 3);
    let new_bytes = synthetic_pdf("Synthetic sheet v2", 2);

    // Add: the asset, its undo entry; nothing uses it yet.
    let added = add_pdf(&app, &band, tmp.path(), "sheet-v1.pdf", &old_bytes);
    assert_fields(&added, &["value", "undo"], "edited");
    assert_fields(
        &added["value"],
        &["asset", "alreadyPresent", "fileRepaired"],
        "pdf added",
    );
    assert_fields(
        &added["value"]["asset"],
        &["hash", "mime", "sizeBytes", "originalName", "pdfPageCount"],
        "asset",
    );
    let old = added["value"]["asset"]["hash"].clone();
    assert_eq!(added["value"]["asset"]["mime"], "application/pdf");
    assert_eq!(added["value"]["asset"]["originalName"], "sheet-v1.pdf");
    assert_eq!(added["value"]["asset"]["pdfPageCount"], 3);
    assert_eq!(added["value"]["alreadyPresent"], false);
    assert_eq!(added["undo"]["action"], "add_pdf");
    assert_eq!(added["undo"]["assetHash"], old);
    assert_eq!(added["undo"]["assetName"], "sheet-v1.pdf");
    let use_old = asset_use(&main, &band, &old);
    assert_fields(
        &use_old,
        &[
            "hash",
            "mime",
            "sizeBytes",
            "originalName",
            "pdfPageCount",
            "pages",
            "personalContents",
            "drafts",
            "historyEntries",
            "referenced",
            "file",
        ],
        "asset use",
    );
    assert_eq!(
        (&use_old["pages"], &use_old["referenced"], &use_old["file"]),
        (&json!(0), &json!(false), &json!("present"))
    );
    let unused = invoke(&main, "unreferenced_assets", json!({ "bandId": band })).expect("unused");
    assert_fields(&unused, &["assets", "orphanFiles"], "unreferenced");
    assert!(
        unused["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .any(|a| a["hash"] == old)
    );
    // The stored bytes come back verified and raw.
    assert_eq!(asset_bytes(&main, &band, &old).expect("bytes"), old_bytes);
    let none = "0".repeat(64);
    let err = asset_bytes(&main, &band, &json!(none)).expect_err("unknown asset");
    assert_eq!(err["code"], "not_found");

    // A damaged stored file (same size, other bytes) is refused, without a path in the message.
    let data = tmp.path().join("data");
    let stored = cs_desktop::assets::path_for(
        &cs_desktop::assets::band_dir(
            &data,
            cs_desktop::library::parse_band_id(&band).expect("band"),
        ),
        &cs_desktop::pdfs::parse_asset_hash(old.as_str().expect("hash")).expect("hash"),
    );
    let mut damaged = old_bytes.clone();
    damaged[20] ^= 1;
    std::fs::write(&stored, &damaged).expect("damage");
    let err = asset_bytes(&main, &band, &old).expect_err("damaged");
    assert_eq!(err["code"], "failed");
    assert!(
        !err["message"].as_str().expect("msg").contains("assets"),
        "{err}"
    );
    std::fs::write(&stored, &old_bytes).expect("restore");
    assert_eq!(asset_bytes(&main, &band, &old).expect("bytes"), old_bytes);

    // The same PDF again: not added twice, no undo entry.
    let again = add_pdf(&app, &band, tmp.path(), "copy.pdf", &old_bytes);
    assert_eq!(again["value"]["alreadyPresent"], true);
    assert_eq!(again["undo"], Value::Null);
    assert_eq!(again["value"]["asset"]["originalName"], "sheet-v1.pdf");

    // PDF pages 2–3 at the start of the arrangement.
    let (_, arrangement) = first_arrangement(&main, &band);
    let list = page_list(&main, &band, &arrangement);
    let count = list["pages"].as_array().expect("pages").len();
    let pages = invoke(
        &main,
        "add_pdf_pages",
        json!({
            "bandId": band,
            "arrangementId": arrangement,
            "expectedRevision": list["arrangementRevision"],
            "input": { "asset": old, "firstPage": 2, "lastPage": 3, "fit": "width" },
            "position": 0,
        }),
    )
    .expect("pdf pages");
    assert_fields(&pages["value"], &["pageIds", "list"], "pdf pages added");
    let ids = pages["value"]["pageIds"].as_array().expect("ids").clone();
    assert_eq!(ids.len(), 2);
    let new_list = &pages["value"]["list"];
    assert_eq!(
        new_list["pages"].as_array().expect("pages").len(),
        count + 2
    );
    assert_eq!(new_list["pages"][0]["id"], ids[0]);
    assert_eq!(new_list["pages"][1]["id"], ids[1]);
    assert_eq!(new_list["pages"][0]["layout"], "canvas");
    assert_eq!(new_list["pages"][0]["fits"], true);
    assert_eq!(pages["undo"]["action"], "add_pdf_pages");
    assert_eq!(pages["undo"]["assetHash"], old);
    assert_eq!(
        pdf_views(&main, &band, &ids[0]),
        vec![(old.clone(), json!([2]))]
    );
    assert_eq!(
        pdf_views(&main, &band, &ids[1]),
        vec![(old.clone(), json!([3]))]
    );
    let d = page_detail(&main, &band, &ids[0]);
    assert_eq!(
        d["library"]["document"]["blocks"][0]["elements"][0]["kind"]["fit"],
        "width"
    );
    assert_eq!(asset_use(&main, &band, &old)["pages"], 2);
    // A used PDF cannot be taken back.
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": added["undo"]["id"] }),
    )
    .expect_err("in use");
    assert_eq!(err["code"], "undo_not_possible");

    // Replacement preview: default mapping (same page number while the new PDF has it).
    let new =
        add_pdf(&app, &band, tmp.path(), "sheet-v2.pdf", &new_bytes)["value"]["asset"]["hash"]
            .clone();
    let request = json!({ "oldAsset": old, "newAsset": new });
    let preview = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": band, "request": request }),
    )
    .expect("preview");
    assert_fields(
        &preview,
        &[
            "revision",
            "oldAsset",
            "newAsset",
            "arrangementId",
            "pages",
            "personalContents",
            "blockingDrafts",
            "changedPages",
            "keptViews",
        ],
        "replacement preview",
    );
    assert_eq!(
        (&preview["changedPages"], &preview["keptViews"]),
        (&json!(1), &json!(1))
    );
    let by_page = |p: &Value, id: &Value| -> Value {
        p["pages"]
            .as_array()
            .expect("pages")
            .iter()
            .find(|x| x["pageId"] == *id)
            .cloned()
            .expect("page in preview")
    };
    assert_eq!(
        by_page(&preview, &ids[1])["views"][0]["after"],
        Value::Null,
        "stays on old"
    );
    assert_eq!(by_page(&preview, &ids[0])["views"][0]["after"], json!([2]));

    // An explicit mapping: old page 3 → new page 1; the earlier preview is stale for it.
    let mapped = json!({
        "oldAsset": old,
        "newAsset": new,
        "arrangementId": arrangement,
        "mapping": [{ "oldPage": 3, "newPage": 1 }],
    });
    let preview = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": band, "request": mapped }),
    )
    .expect("mapped preview");
    assert_eq!(
        (&preview["changedPages"], &preview["keptViews"]),
        (&json!(2), &json!(0))
    );
    let err = invoke(
        &main,
        "replace_pdf",
        json!({ "bandId": band, "request": mapped, "expectedRevision": "0".repeat(64) }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");

    // A local draft of a page that would change blocks it.
    // (An unchanged document is not kept as a draft: change the zoom.)
    let mut doc = d["library"]["document"].clone();
    doc["blocks"][0]["elements"][0]["kind"]["zoom_percent"] = json!(120);
    let doc = serde_json::to_string(&doc).expect("doc");
    save_draft(&main, &band, &ids[0], &d["revision"], &doc);
    let blocked = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": band, "request": mapped }),
    )
    .expect("preview with draft");
    assert_eq!(
        blocked["blockingDrafts"].as_array().expect("drafts").len(),
        1
    );
    let err = invoke(
        &main,
        "replace_pdf",
        json!({ "bandId": band, "request": mapped, "expectedRevision": blocked["revision"] }),
    )
    .expect_err("draft blocks");
    assert_eq!(err["code"], "in_use");
    assert_eq!(
        err["details"]["usage"]["drafts"]
            .as_array()
            .expect("drafts")
            .len(),
        1
    );
    assert_eq!(
        invoke(
            &main,
            "discard_draft",
            json!({ "bandId": band, "pageId": ids[0] })
        ),
        Ok(json!(true))
    );

    // Apply, then undo.
    let preview = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": band, "request": mapped }),
    )
    .expect("preview again");
    let done = invoke(
        &main,
        "replace_pdf",
        json!({ "bandId": band, "request": mapped, "expectedRevision": preview["revision"] }),
    )
    .expect("replace");
    assert_eq!(done["undo"]["action"], "replace_pdf");
    assert_eq!(done["undo"]["assetHash"], old);
    assert_eq!(
        pdf_views(&main, &band, &ids[0]),
        vec![(new.clone(), json!([2]))]
    );
    assert_eq!(
        pdf_views(&main, &band, &ids[1]),
        vec![(new.clone(), json!([1]))]
    );
    assert_eq!(asset_use(&main, &band, &old)["pages"], 0);
    assert_eq!(
        asset_use(&main, &band, &old)["file"],
        "present",
        "never deleted"
    );
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": done["undo"]["id"] }),
    )
    .expect("undo replace");
    assert_eq!(
        pdf_views(&main, &band, &ids[0]),
        vec![(old.clone(), json!([2]))]
    );
    assert_eq!(
        pdf_views(&main, &band, &ids[1]),
        vec![(old.clone(), json!([3]))]
    );

    // Undo the PDF pages: the arrangement is back to its pages.
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": pages["undo"]["id"] }),
    )
    .expect("undo pages");
    assert_eq!(
        page_list(&main, &band, &arrangement)["pages"],
        list["pages"]
    );
}

#[test]
fn refused_pdfs_keep_their_reason_code() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let before = invoke(&main, "asset_list", json!({ "bandId": band })).expect("assets");
    let mut encrypted = synthetic_pdf("Synthetic encrypted", 1);
    let at = encrypted
        .windows(5)
        .rposition(|w| w == b"/Root")
        .expect("trailer");
    encrypted.splice(at..at, b"/Encrypt 99 0 R ".iter().copied());
    let full = synthetic_pdf("Synthetic cut", 4);
    // An object stream with a filter the check does not read.
    let mut unsupported = synthetic_pdf("Synthetic LZW", 1);
    let header_end = unsupported
        .iter()
        .position(|b| *b == b'\n')
        .expect("header")
        + 1;
    unsupported.splice(
        header_end..header_end,
        b"98 0 obj\n<< /Type /ObjStm /N 1 /First 4 /Filter /LZWDecode /Length 4 >>\nstream\nabcd\nendstream\nendobj\n"
            .iter()
            .copied(),
    );
    let cases: [(&str, &[u8], &str); 5] = [
        ("empty.pdf", &[], "pdf_empty"),
        ("text.pdf", b"Just some synthetic text\n", "not_a_pdf"),
        ("enc.pdf", &encrypted, "pdf_encrypted"),
        ("cut.pdf", &full[..full.len() - 40], "pdf_malformed"),
        ("lzw.pdf", &unsupported, "pdf_unsupported"),
    ];
    for (name, bytes, expected) in cases {
        let path = tmp.path().join(name);
        std::fs::write(&path, bytes).expect("write");
        assert_eq!(add_pdf_code(&app, &band, &path), expected, "{name}");
    }
    // Larger than 50 MiB: refused from the file size (sparse file).
    let big = tmp.path().join("big.pdf");
    let f = std::fs::File::create(&big).expect("create");
    f.set_len(cs_desktop::assets::MAX_ASSET_BYTES + 1)
        .expect("len");
    drop(f);
    assert_eq!(add_pdf_code(&app, &band, &big), "pdf_too_large");
    // Nothing was added.
    assert_eq!(
        invoke(&main, "asset_list", json!({ "bandId": band })),
        Ok(before)
    );
    // Band and path problems.
    let ok = tmp.path().join("ok.pdf");
    std::fs::write(&ok, synthetic_pdf("Synthetic ok", 1)).expect("write");
    assert_eq!(
        add_pdf_code(&app, &band, &tmp.path().join("missing.pdf")),
        "not_found"
    );
    // Messages name no path (security review I4).
    let err = add_pdf_path(
        &app.state::<AppState>(),
        &band,
        &tmp.path().join("missing.pdf"),
    )
    .expect_err("missing");
    assert!(!err.message.contains("missing.pdf"), "{}", err.message);
    assert_eq!(add_pdf_code(&app, "../x", &ok), "invalid_argument");
    assert_eq!(add_pdf_code(&app, NO_SUCH_ID, &ok), "unknown_band");
}

#[test]
fn pdf_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let hash = add_pdf(
        &app,
        &band,
        tmp.path(),
        "s.pdf",
        &synthetic_pdf("Synthetic s", 2),
    )["value"]["asset"]["hash"]
        .clone();
    let (_, arrangement) = first_arrangement(&main, &band);
    let list = page_list(&main, &band, &arrangement);
    let rev = list["arrangementRevision"].clone();
    let pages = |input: Value, position: Value| {
        invoke(
            &main,
            "add_pdf_pages",
            json!({
                "bandId": band, "arrangementId": arrangement, "expectedRevision": rev,
                "input": input, "position": position,
            }),
        )
    };
    // Asset hashes: bounded, hex only.
    for bad in [
        json!("../x"),
        json!("a".repeat(MAX_LONG)),
        json!("g".repeat(64)),
    ] {
        let err = pages(json!({ "asset": bad }), Value::Null).expect_err("bad hash");
        assert_eq!(err["code"], "invalid_argument");
    }
    // Unknown fields and wrong fits fail in deserialization.
    assert!(pages(json!({ "asset": hash, "path": "/etc" }), Value::Null).is_err());
    assert!(pages(json!({ "asset": hash, "fit": "stretch" }), Value::Null).is_err());
    // Ranges: field errors.
    let err = pages(json!({ "asset": hash, "firstPage": 3 }), Value::Null).expect_err("range");
    assert_eq!(err["code"], "invalid_input");
    let err = pages(json!({ "asset": hash }), json!(999_999)).expect_err("position");
    assert_eq!(err["code"], "invalid_argument");
    let err = invoke(
        &main,
        "add_pdf_pages",
        json!({
            "bandId": band, "arrangementId": arrangement, "expectedRevision": "0".repeat(64),
            "input": { "asset": hash },
        }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    // Replacement requests.
    let replace = |request: Value| {
        invoke(
            &main,
            "preview_pdf_replacement",
            json!({ "bandId": band, "request": request }),
        )
    };
    let err = replace(json!({ "oldAsset": hash, "newAsset": hash })).expect_err("same");
    assert_eq!(err["code"], "invalid_argument");
    let err =
        replace(json!({ "oldAsset": hash, "newAsset": "0".repeat(64) })).expect_err("unknown");
    assert_eq!(err["code"], "not_found");
    let err = replace(json!({ "oldAsset": hash, "newAsset": "x" })).expect_err("bad hash");
    assert_eq!(err["code"], "invalid_argument");
    let err = replace(json!({ "oldAsset": hash, "newAsset": hash, "arrangementId": "x" }))
        .expect_err("bad arrangement");
    assert_eq!(err["code"], "invalid_argument");
    let long: Vec<Value> = (0..=100_000).map(|n| json!({ "oldPage": n + 1 })).collect();
    let err = replace(json!({ "oldAsset": hash, "newAsset": hash, "mapping": long }))
        .expect_err("mapping too long");
    assert_eq!(err["code"], "invalid_argument");
    assert!(replace(json!({ "oldAsset": hash, "newAsset": hash, "extra": 1 })).is_err());
    let err = invoke(
        &main,
        "replace_pdf",
        json!({
            "bandId": band, "request": { "oldAsset": hash, "newAsset": hash },
            "expectedRevision": "r".repeat(MAX_LONG),
        }),
    )
    .expect_err("long revision");
    assert_eq!(err["code"], "invalid_argument");
    let err = asset_bytes(&main, &band, &json!("../../x")).expect_err("bad hash");
    assert_eq!(err["code"], "invalid_argument");
    let err = invoke(&main, "asset_list", json!({ "bandId": "../x" })).expect_err("bad band");
    assert_eq!(err["code"], "invalid_argument");
    // `add_pdf` takes a band and a locale, never a path.
    for bad in [
        json!({ "bandId": band }),
        json!({ "bandId": band, "locale": "xx" }),
    ] {
        assert!(invoke(&main, "add_pdf", bad.clone()).is_err(), "{bad}");
    }
}

/// Longer than any accepted token.
const MAX_LONG: usize = 200;

#[test]
fn pdfs_are_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    let bytes = synthetic_pdf("Synthetic only in A", 2);
    let hash = add_pdf(&app, &a, tmp.path(), "a.pdf", &bytes)["value"]["asset"]["hash"].clone();
    assert!(asset_use(&main, &a, &hash).is_object());
    assert_eq!(asset_use(&main, &b, &hash), Value::Null);
    assert_eq!(asset_bytes(&main, &a, &hash).expect("in a"), bytes);
    let err = asset_bytes(&main, &b, &hash).expect_err("not in b");
    assert_eq!(err["code"], "not_found");
    // The twin fixture shares record IDs: band B's arrangement with A's PDF is refused.
    let (_, arrangement) = first_arrangement(&main, &b);
    let list = page_list(&main, &b, &arrangement);
    let err = invoke(
        &main,
        "add_pdf_pages",
        json!({
            "bandId": b, "arrangementId": arrangement,
            "expectedRevision": list["arrangementRevision"], "input": { "asset": hash },
        }),
    )
    .expect_err("A's PDF in B");
    assert_eq!(err["code"], "not_found");
    assert_eq!(page_list(&main, &b, &arrangement), list);
    let other = add_pdf(
        &app,
        &b,
        tmp.path(),
        "b.pdf",
        &synthetic_pdf("Synthetic B", 1),
    )["value"]["asset"]["hash"]
        .clone();
    let err = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": b, "request": { "oldAsset": hash, "newAsset": other } }),
    )
    .expect_err("A's PDF in B");
    assert_eq!(err["code"], "not_found");
    let unused_b = invoke(&main, "unreferenced_assets", json!({ "bandId": b })).expect("b");
    assert!(!unused_b.to_string().contains(hash.as_str().expect("hash")));
}

#[test]
fn pdf_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    let hash = "0".repeat(64);
    let request = json!({ "oldAsset": hash, "newAsset": "1".repeat(64) });
    for (cmd, args) in [
        // The library check comes before the dialog.
        ("add_pdf", json!({ "bandId": id, "locale": "de" })),
        (
            "add_pdf_pages",
            json!({ "bandId": id, "arrangementId": id, "expectedRevision": "r", "input": { "asset": hash } }),
        ),
        (
            "preview_pdf_replacement",
            json!({ "bandId": id, "request": request }),
        ),
        (
            "replace_pdf",
            json!({ "bandId": id, "request": request, "expectedRevision": "r" }),
        ),
        ("asset_list", json!({ "bandId": id })),
        ("unreferenced_assets", json!({ "bandId": id })),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
    let err = asset_bytes(&main, id, &json!(hash)).expect_err("asset bytes");
    assert_eq!(err["code"], "library_unavailable");
    let ok = tmp.path().join("ok.pdf");
    std::fs::write(&ok, synthetic_pdf("Synthetic ok", 1)).expect("write");
    assert_eq!(add_pdf_code(&app, id, &ok), "library_unavailable");
}

// ---------------------------------------------------------------------------------------------
// Personal content on a new PDF (M3.5b part 2): one member's item at a time. The `small` fixture
// copy gets two SYNTHETIC personal content items of two members on "Synthetic Song 7 (PDF)"
// (arrangement `5f5e7137…`, whose band pages show `chart-zun-1.pdf`).

const SONG7_ARRANGEMENT: &str = "5f5e7137-0e7e-7269-9f0e-fad242212ce8";
const SONG7_PAGE: &str = "e4a1aab1-d216-7241-9693-e006f06672fa";
const CHART_ZUN: &str = "adbd9626bfcd52f7b4edce7ea264435d117d52611a482cd5007baf72f559d989";
const PERSONAL_A: &str = "019b0000-0000-7000-8000-00000000a001";
const PERSONAL_B: &str = "019b0000-0000-7000-8000-00000000b002";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("dir");
    for entry in std::fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

/// A copy of `small` with two members' personal PDF views (old PDF pages 1 and 4) on Song 7.
fn small_with_personal(root: &Path) -> PathBuf {
    let repo = root.join("small-personal");
    copy_dir(&fixture_small(), &repo);
    let band: Value =
        serde_json::from_str(&std::fs::read_to_string(repo.join("band.json")).expect("band"))
            .expect("json");
    let band_id = band["id"].as_str().expect("band id");
    for (member, id, pages) in [
        ("c0695288-6e44-7239-b484-a7b5f8407f0e", PERSONAL_A, 1),
        ("a696eb77-2220-7c5d-93f3-81796f610738", PERSONAL_B, 4),
    ] {
        let item = json!({
            "arrangement_id": SONG7_ARRANGEMENT,
            "band_id": band_id,
            "body": {
                "content": {
                    "asset": CHART_ZUN, "fit": "page", "pdf_pages": [pages],
                    "rotation": 0, "zoom_percent": 100,
                },
                "type": "pdf_view",
            },
            "id": id,
            "member_id": member,
            "schema": "personal-content/1",
            "scope": { "page_id": SONG7_PAGE, "type": "page" },
        });
        let dir = repo.join("personal-content").join(member);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_string_pretty(&item).expect("json"),
        )
        .expect("write");
    }
    repo
}

#[test]
fn one_members_content_moves_to_a_new_pdf_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let band = app
        .state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&small_with_personal(tmp.path()))
        .expect("import")
        .band
        .id;
    let new = add_pdf(
        &app,
        &band,
        tmp.path(),
        "synthetic-v2.pdf",
        &synthetic_pdf("Synthetic v2", 3),
    )["value"]["asset"]["hash"]
        .clone();
    // Nothing is on a replaced PDF yet.
    let list = |main: &WebviewWindow<MockRuntime>| {
        invoke(main, "personal_on_replaced_pdfs", json!({ "bandId": band }))
            .expect("list")
            .as_array()
            .expect("items")
            .iter()
            .filter(|i| i["oldAsset"]["hash"] == CHART_ZUN)
            .map(|i| i["personalContent"]["id"].as_str().expect("id").to_owned())
            .collect::<Vec<_>>()
    };
    assert!(list(&main).is_empty());
    // The band pages of Song 7 move to the new PDF (personal content is not changed).
    let request =
        json!({ "oldAsset": CHART_ZUN, "newAsset": new, "arrangementId": SONG7_ARRANGEMENT });
    let preview = invoke(
        &main,
        "preview_pdf_replacement",
        json!({ "bandId": band, "request": request }),
    )
    .expect("preview");
    invoke(
        &main,
        "replace_pdf",
        json!({ "bandId": band, "request": request, "expectedRevision": preview["revision"] }),
    )
    .expect("replace");
    let mut items = list(&main);
    items.sort();
    assert_eq!(items, vec![PERSONAL_A.to_owned(), PERSONAL_B.to_owned()]);
    let all = invoke(
        &main,
        "personal_on_replaced_pdfs",
        json!({ "bandId": band }),
    )
    .expect("all");
    let item = all
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["personalContent"]["id"] == PERSONAL_A)
        .expect("item A")
        .clone();
    assert_fields(
        &item,
        &["personalContent", "oldAsset", "suggestedAssets"],
        "personal on replaced pdf",
    );
    // Suggestions: the other PDFs on the band pages of that arrangement, by file name.
    let suggested: Vec<&Value> = item["suggestedAssets"]
        .as_array()
        .expect("suggested")
        .iter()
        .map(|a| &a["hash"])
        .collect();
    assert!(suggested.contains(&&new), "{suggested:?}");
    assert!(!suggested.contains(&&json!(CHART_ZUN)));
    assert_eq!(item["personalContent"]["memberName"], "Member Rao");

    // Member A's item: preview, a stale revision, the move, undo.
    let mv = json!({ "personalContentId": PERSONAL_A, "oldAsset": CHART_ZUN, "newAsset": new });
    let p = invoke(
        &main,
        "preview_personal_pdf_move",
        json!({ "bandId": band, "request": mv }),
    )
    .expect("move preview");
    assert_fields(
        &p,
        &[
            "revision",
            "oldAsset",
            "newAsset",
            "personalContent",
            "changes",
            "keptViews",
        ],
        "personal move preview",
    );
    assert_eq!((&p["changes"], &p["keptViews"]), (&json!(true), &json!(0)));
    assert_eq!(p["personalContent"]["views"][0]["after"], json!([1]));
    let err = invoke(
        &main,
        "move_personal_pdf",
        json!({ "bandId": band, "request": mv, "expectedRevision": "0".repeat(64) }),
    )
    .expect_err("stale");
    assert_eq!(err["code"], "stale_record");
    let done = invoke(
        &main,
        "move_personal_pdf",
        json!({ "bandId": band, "request": mv, "expectedRevision": p["revision"] }),
    )
    .expect("move");
    assert_eq!(done["undo"]["action"], "move_personal_pdf");
    assert_eq!(done["undo"]["assetHash"], CHART_ZUN);
    // Only A moved; B (another member) stays.
    assert_eq!(list(&main), vec![PERSONAL_B.to_owned()]);
    // B: old page 4 has no counterpart in a three-page PDF → stays; an explicit mapping moves it.
    let mv_b = json!({ "personalContentId": PERSONAL_B, "oldAsset": CHART_ZUN, "newAsset": new });
    let pb = invoke(
        &main,
        "preview_personal_pdf_move",
        json!({ "bandId": band, "request": mv_b }),
    )
    .expect("b preview");
    assert_eq!(
        (&pb["changes"], &pb["keptViews"]),
        (&json!(false), &json!(1))
    );
    let mapped = json!({
        "personalContentId": PERSONAL_B, "oldAsset": CHART_ZUN, "newAsset": new,
        "mapping": [{ "oldPage": 4, "newPage": 3 }],
    });
    let pb = invoke(
        &main,
        "preview_personal_pdf_move",
        json!({ "bandId": band, "request": mapped }),
    )
    .expect("b mapped");
    assert_eq!(pb["personalContent"]["views"][0]["after"], json!([3]));
    // Undo A's move: it is listed again.
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": done["undo"]["id"] }),
    )
    .expect("undo");
    let mut items = list(&main);
    items.sort();
    assert_eq!(items, vec![PERSONAL_A.to_owned(), PERSONAL_B.to_owned()]);

    // Bounds and refusals.
    let bad = |request: Value| {
        invoke(
            &main,
            "preview_personal_pdf_move",
            json!({ "bandId": band, "request": request }),
        )
        .expect_err("refused")["code"]
            .clone()
    };
    assert_eq!(
        bad(json!({ "personalContentId": NO_SUCH_ID, "oldAsset": CHART_ZUN, "newAsset": new })),
        "not_found"
    );
    assert_eq!(
        bad(
            json!({ "personalContentId": "x".repeat(MAX_LONG), "oldAsset": CHART_ZUN, "newAsset": new })
        ),
        "invalid_argument"
    );
    assert_eq!(
        bad(json!({ "personalContentId": PERSONAL_A, "oldAsset": "../x", "newAsset": new })),
        "invalid_argument"
    );
    let long: Vec<Value> = (0..=100_000).map(|n| json!({ "oldPage": n + 1 })).collect();
    assert_eq!(
        bad(
            json!({ "personalContentId": PERSONAL_A, "oldAsset": CHART_ZUN, "newAsset": new, "mapping": long })
        ),
        "invalid_argument"
    );
    assert!(
        invoke(
            &main,
            "preview_personal_pdf_move",
            json!({ "bandId": band, "request": { "personalContentId": PERSONAL_A, "oldAsset": CHART_ZUN, "newAsset": new, "all": true } }),
        )
        .is_err(),
        "unknown fields refused"
    );
    let err = invoke(
        &main,
        "move_personal_pdf",
        json!({ "bandId": band, "request": mv, "expectedRevision": "r".repeat(MAX_LONG) }),
    )
    .expect_err("long revision");
    assert_eq!(err["code"], "invalid_argument");

    // Another band sees nothing of it.
    let other = create_band(
        &main,
        json!({ "name": "Synthetic Other Band", "locale": "en" }),
    )
    .expect("other band")["value"]["bandId"]
        .clone();
    assert_eq!(
        invoke(
            &main,
            "personal_on_replaced_pdfs",
            json!({ "bandId": other })
        ),
        Ok(json!([]))
    );
    let err = invoke(
        &main,
        "preview_personal_pdf_move",
        json!({ "bandId": other, "request": mv }),
    )
    .expect_err("other band");
    assert_eq!(err["code"], "not_found");
    let err = asset_bytes(&main, other.as_str().expect("id"), &new).expect_err("other band");
    assert_eq!(err["code"], "not_found");
}

#[test]
fn personal_pdf_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    let mv =
        json!({ "personalContentId": id, "oldAsset": "0".repeat(64), "newAsset": "1".repeat(64) });
    for (cmd, args) in [
        (
            "preview_personal_pdf_move",
            json!({ "bandId": id, "request": mv }),
        ),
        (
            "move_personal_pdf",
            json!({ "bandId": id, "request": mv, "expectedRevision": "r" }),
        ),
        ("personal_on_replaced_pdfs", json!({ "bandId": id })),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
}

// ---------------------------------------------------------------------------------------------
// Canvas pages and images (M3.6c, ADR-0013 M3.6a/M3.6b amendments): an empty canvas page over
// IPC, text box / image / PDF view through the draft and the fit gate, the canvas fit codes in
// `does_not_fit`, images added through `commands::add_image_path` (what `add_image` does after
// the dialog) with their refusal codes, bounds, band isolation. Synthetic images only
// (`cs_app::image::synthetic`: headers plus filler, never real pictures).

use cs_app::image::synthetic::png as synthetic_png;
use cs_desktop::commands::add_image_path;

/// Writes `bytes` to `dir/name` and adds it to `band` → the `Edited<ImageAdded>` JSON.
fn add_image(app: &App<MockRuntime>, band: &str, dir: &Path, name: &str, bytes: &[u8]) -> Value {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write image");
    let added = add_image_path(&app.state::<AppState>(), band, &path).expect("add image");
    serde_json::to_value(added).expect("json")
}

fn add_image_code(app: &App<MockRuntime>, band: &str, path: &Path) -> &'static str {
    add_image_path(&app.state::<AppState>(), band, path)
        .expect_err("refused")
        .code
}

/// A `cs.page/1` canvas document with `elements` (JSON text, what the UI sends).
fn canvas_doc(elements: Value) -> String {
    json!({ "schema": "cs.page/1", "blocks": [{ "type": "canvas", "elements": elements }] })
        .to_string()
}

fn text_box(x: u32, y: u32, w: u32, h: u32, text: &str) -> Value {
    json!({
        "x": x, "y": y, "w": w, "h": h, "z": 0,
        "kind": { "type": "text_box", "lines": [{ "spans": [{ "text": text, "voice": null, "bold": false }], "chords": [] }] },
    })
}

fn image_el(x: u32, y: u32, w: u32, h: u32, z: u32, asset: &Value) -> Value {
    json!({ "x": x, "y": y, "w": w, "h": h, "z": z, "kind": { "type": "image", "asset": asset } })
}

fn pdf_el(asset: &Value, page: u32, z: u32) -> Value {
    json!({
        "x": 900, "y": 40, "w": 500, "h": 700, "z": z,
        "kind": { "type": "pdf_view", "asset": asset, "pdf_pages": [page], "fit": "page", "rotation": 0, "zoom_percent": 100 },
    })
}

fn create_canvas(main: &WebviewWindow<MockRuntime>, args: Value) -> Result<Value, Value> {
    invoke(main, "create_canvas_page", args)
}

fn problem_codes(report: &Value) -> Vec<String> {
    report["problems"]
        .as_array()
        .expect("problems")
        .iter()
        .map(|p| p["code"].as_str().expect("code").to_owned())
        .collect()
}

#[test]
fn a_canvas_page_is_created_edited_and_finished_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let before = page_list(&main, &band, &arrangement)["pages"]
        .as_array()
        .expect("pages")
        .len();

    // An empty canvas page at position 0: a library page that fits, undo entry `create_page`.
    let created = create_canvas(
        &main,
        json!({ "bandId": band, "arrangementId": arrangement, "position": 0 }),
    )
    .expect("create canvas page");
    let page = created["value"]["pageId"].clone();
    let list = &created["value"]["list"];
    assert_eq!(list["pages"].as_array().map(Vec::len), Some(before + 1));
    assert_eq!(list["pages"][0]["id"], page);
    assert_eq!(list["pages"][0]["layout"], "canvas");
    assert_eq!(list["pages"][0]["fits"], true);
    assert_fields(&created["undo"], PAGE_UNDO_FIELDS, "page undo entry");
    assert_eq!(created["undo"]["action"], "create_page");
    assert_eq!(created["undo"]["pageNumber"], 1);
    let d = page_detail(&main, &band, &page);
    assert_eq!(d["library"]["layout"], "canvas");
    assert_eq!(
        d["library"]["design"],
        json!({ "width": 1500, "height": 1080 })
    );
    assert_eq!(
        d["library"]["document"]["blocks"],
        json!([{ "type": "canvas", "elements": [] }])
    );
    assert_eq!(d["libraryFit"]["fits"], true);

    // An image (synthetic PNG) and a PDF: what the toolbar pickers add.
    let added = add_image(
        &app,
        &band,
        tmp.path(),
        "synthetic-photo.png",
        &synthetic_png(640, 480, "canvas"),
    );
    let asset = &added["value"]["asset"];
    for f in [
        "hash",
        "mime",
        "sizeBytes",
        "originalName",
        "pixelWidth",
        "pixelHeight",
    ] {
        assert!(asset.get(f).is_some(), "image asset field {f}");
    }
    assert_eq!(asset["mime"], "image/png");
    assert_eq!(
        (asset["pixelWidth"].clone(), asset["pixelHeight"].clone()),
        (json!(640), json!(480))
    );
    assert_eq!(asset["originalName"], "synthetic-photo.png");
    assert_eq!(added["value"]["alreadyPresent"], false);
    assert_eq!(added["undo"]["action"], "add_image");
    assert_eq!(added["undo"]["assetName"], "synthetic-photo.png");
    assert_eq!(added["undo"]["assetHash"], asset["hash"]);
    let image = asset["hash"].clone();
    // The editor's preview reads the verified bytes like a PDF's.
    let bytes = synthetic_png(640, 480, "canvas");
    assert_eq!(
        asset_bytes(&main, &band, &image).expect("image bytes"),
        bytes
    );
    // The same image again: not added twice, no undo entry.
    let again = add_image(&app, &band, tmp.path(), "copy.png", &bytes);
    assert_eq!(again["value"]["alreadyPresent"], true);
    assert_eq!(again["undo"], Value::Null);
    assert_eq!(
        again["value"]["asset"]["originalName"],
        "synthetic-photo.png"
    );
    let pdf = add_pdf(
        &app,
        &band,
        tmp.path(),
        "canvas.pdf",
        &synthetic_pdf("Synthetic canvas", 2),
    )["value"]["asset"]["hash"]
        .clone();
    let listed = asset_use(&main, &band, &image);
    assert_eq!(listed["pixelWidth"], 640);

    // Draft with a text box, the image and a PDF view: fits, finishes, the list follows.
    let doc = canvas_doc(json!([
        text_box(40, 40, 800, 120, "Synthetic canvas text"),
        image_el(40, 300, 640, 480, 1, &image),
        pdf_el(&pdf, 2, 2),
    ]));
    let saved = save_draft(&main, &band, &page, &d["revision"], &doc);
    assert_eq!(saved["fit"]["fits"], true, "{}", saved["fit"]);
    let finished = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": d["revision"] }),
    )
    .expect("finish");
    assert_eq!(finished["undo"]["action"], "update_page");
    let elements = finished["value"]["library"]["document"]["blocks"][0]["elements"].clone();
    assert_eq!(elements.as_array().map(Vec::len), Some(3));
    assert_eq!(elements[1]["kind"]["asset"], image);
    // The image is in use now: undoing its addition is refused.
    let err = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": added["undo"]["id"] }),
    )
    .expect_err("image in use");
    assert_eq!(err["code"], "undo_not_possible");

    // Canvas fit problems: an element too small, one outside the frame, an unknown asset, a
    // PDF page the PDF does not have, an image element on the PDF.
    let revision = page_detail(&main, &band, &page)["revision"].clone();
    let bad = canvas_doc(json!([
        text_box(40, 40, 4, 4, ""),
        image_el(1400, 900, 400, 300, 1, &image),
        image_el(40, 300, 100, 100, 2, &json!("0".repeat(64))),
        pdf_el(&pdf, 9, 3),
        image_el(200, 300, 100, 100, 4, &pdf),
    ]));
    let saved = save_draft(&main, &band, &page, &revision, &bad);
    assert_eq!(saved["fit"]["fits"], false);
    let codes = problem_codes(&saved["fit"]);
    for code in [
        "element_too_small",
        "outside_frame",
        "unknown_asset",
        "pdf_page_out_of_range",
        "wrong_asset_type",
    ] {
        assert!(codes.iter().any(|c| c == code), "{code} in {codes:?}");
    }
    // Every canvas problem names its element.
    for p in saved["fit"]["problems"].as_array().expect("problems") {
        assert_fields(p, FIT_PROBLEM_FIELDS, "fit problem");
        assert!(p["element"].is_u64(), "{p}");
    }
    let err = invoke(
        &main,
        "finish_page",
        json!({ "bandId": band, "pageId": page, "expectedRevision": revision }),
    )
    .expect_err("does not fit");
    assert_eq!(err["code"], "does_not_fit");
    assert_eq!(err["details"]["fitReport"], saved["fit"]);
    // The library version is unchanged; discarding the draft brings it back.
    assert_eq!(
        page_detail(&main, &band, &page)["library"]["document"]["blocks"][0]["elements"],
        elements
    );
    invoke(
        &main,
        "discard_draft",
        json!({ "bandId": band, "pageId": page }),
    )
    .expect("discard");
    assert_eq!(page_detail(&main, &band, &page)["draft"], Value::Null);

    // Undo of the creation (the newest page steps first): the finished edit, then the page.
    let undo = invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": finished["undo"]["id"] }),
    )
    .expect("undo edit");
    assert_eq!(undo["action"], "update_page");
    invoke(
        &main,
        "undo_edit",
        json!({ "bandId": band, "entryId": created["undo"]["id"] }),
    )
    .expect("undo create");
    assert_eq!(
        page_list(&main, &band, &arrangement)["pages"]
            .as_array()
            .map(Vec::len),
        Some(before)
    );
}

#[test]
fn refused_images_keep_their_reason_code() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let before = invoke(&main, "asset_list", json!({ "bandId": band })).expect("assets");
    let full = synthetic_png(32, 32, "cut");
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&[1, 0, 1, 0, 0, 0, 0, 0x3B]);
    let cases: [(&str, &[u8], &str); 5] = [
        ("empty.png", &[], "image_empty"),
        ("text.png", b"Just some synthetic text\n", "not_an_image"),
        ("anim.gif", &gif, "image_unsupported"),
        ("cut.png", &full[..full.len() - 20], "image_malformed"),
        (
            "huge.png",
            &synthetic_png(20_000, 10, "wide"),
            "image_dimensions_too_large",
        ),
    ];
    for (name, bytes, expected) in cases {
        let path = tmp.path().join(name);
        std::fs::write(&path, bytes).expect("write");
        assert_eq!(add_image_code(&app, &band, &path), expected, "{name}");
    }
    // Larger than 20 MiB: refused from the file size (sparse file).
    let big = tmp.path().join("big.png");
    let f = std::fs::File::create(&big).expect("create");
    f.set_len(20 * 1024 * 1024 + 1).expect("len");
    drop(f);
    assert_eq!(add_image_code(&app, &band, &big), "image_too_large");
    // A PDF is not an image.
    let pdf = tmp.path().join("sheet.pdf");
    std::fs::write(&pdf, synthetic_pdf("Synthetic not an image", 1)).expect("write");
    assert_eq!(add_image_code(&app, &band, &pdf), "not_an_image");
    // Nothing was added.
    assert_eq!(
        invoke(&main, "asset_list", json!({ "bandId": band })),
        Ok(before)
    );
    // Path problems: messages name no path (security review I4).
    let missing = tmp.path().join("missing-secret.png");
    let err = add_image_path(&app.state::<AppState>(), &band, &missing).expect_err("missing");
    assert_eq!(err.code, "not_found");
    assert!(!err.message.contains("missing-secret"), "{}", err.message);
    let err = add_image_path(&app.state::<AppState>(), &band, tmp.path()).expect_err("folder");
    assert!(
        !err.message.contains(&tmp.path().display().to_string()),
        "{}",
        err.message
    );
    let ok = tmp.path().join("ok.png");
    std::fs::write(&ok, synthetic_png(8, 8, "ok")).expect("write");
    assert_eq!(add_image_code(&app, "../x", &ok), "invalid_argument");
    assert_eq!(add_image_code(&app, NO_SUCH_ID, &ok), "unknown_band");
}

#[test]
fn canvas_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let (_, arrangement) = first_arrangement(&main, &band);
    let list = page_list(&main, &band, &arrangement);
    for (args, code) in [
        (
            json!({ "bandId": "../x", "arrangementId": arrangement }),
            "invalid_argument",
        ),
        (
            json!({ "bandId": band, "arrangementId": "x".repeat(MAX_LONG) }),
            "invalid_argument",
        ),
        (
            json!({ "bandId": band, "arrangementId": NO_SUCH_ID }),
            "not_found",
        ),
        (
            json!({ "bandId": band, "arrangementId": arrangement, "position": 999_999 }),
            "invalid_argument",
        ),
        (
            json!({ "bandId": NO_SUCH_ID, "arrangementId": arrangement }),
            "unknown_band",
        ),
    ] {
        let err = create_canvas(&main, args.clone()).expect_err("refused");
        assert_eq!(err["code"], code, "{args}");
    }
    // Malformed arguments fail in deserialization.
    for bad in [
        json!({ "bandId": band }),
        json!({ "bandId": band, "arrangementId": arrangement, "position": -1 }),
        json!({ "bandId": band, "arrangementId": arrangement, "position": "end" }),
    ] {
        assert!(create_canvas(&main, bad.clone()).is_err(), "{bad}");
    }
    // Nothing was created.
    assert_eq!(page_list(&main, &band, &arrangement), list);
    // `add_image` takes a band and a locale, never a path.
    // (A valid call would open the dialog, which cannot run under the mock runtime.)
    for bad in [
        json!({ "bandId": band }),
        json!({ "bandId": band, "locale": "xx" }),
        json!({ "bandId": band, "locale": "EN" }),
    ] {
        assert!(invoke(&main, "add_image", bad.clone()).is_err(), "{bad}");
    }
    let err = invoke(
        &main,
        "add_image",
        json!({ "bandId": "../x", "locale": "de" }),
    )
    .expect_err("bad band");
    assert_eq!(err["code"], "invalid_argument");
}

#[test]
fn images_and_canvas_pages_are_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    let bytes = synthetic_png(100, 50, "only in A");
    let image = add_image(&app, &a, tmp.path(), "a.png", &bytes)["value"]["asset"]["hash"].clone();
    assert_eq!(asset_bytes(&main, &a, &image).expect("in a"), bytes);
    let err = asset_bytes(&main, &b, &image).expect_err("not in b");
    assert_eq!(err["code"], "not_found");
    assert_eq!(asset_use(&main, &b, &image), Value::Null);
    // Band B's canvas page showing A's image: `unknown_asset`, the gate refuses it.
    let (_, arrangement) = first_arrangement(&main, &b);
    let created = create_canvas(&main, json!({ "bandId": b, "arrangementId": arrangement }))
        .expect("canvas page in b");
    let page = created["value"]["pageId"].clone();
    let rev = page_detail(&main, &b, &page)["revision"].clone();
    let saved = save_draft(
        &main,
        &b,
        &page,
        &rev,
        &canvas_doc(json!([image_el(10, 10, 100, 50, 0, &image)])),
    );
    assert_eq!(problem_codes(&saved["fit"]), vec!["unknown_asset"]);
    // The twin fixture shares record IDs: A's page list is unchanged.
    let (_, arrangement_a) = first_arrangement(&main, &a);
    assert!(
        !page_list(&main, &a, &arrangement_a)["pages"]
            .as_array()
            .expect("pages")
            .iter()
            .any(|p| p["id"] == page)
    );
    let err = invoke(&main, "page_detail", json!({ "bandId": a, "pageId": page }))
        .expect_err("b's page in a");
    assert_eq!(err["code"], "not_found");
}

#[test]
fn canvas_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    for (cmd, args) in [
        (
            "create_canvas_page",
            json!({ "bandId": id, "arrangementId": id }),
        ),
        // The library check comes before the dialog.
        ("add_image", json!({ "bandId": id, "locale": "es" })),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
    let ok = tmp.path().join("ok.png");
    std::fs::write(&ok, synthetic_png(8, 8, "ok")).expect("write");
    assert_eq!(add_image_code(&app, id, &ok), "library_unavailable");
}

// ---------------------------------------------------------------------------------------------
// ChordPro export (M3.7b, ADR-0013 M3.7a amendment): an arrangement's library pages written to
// a file through `commands::export_chordpro_path` (what `export_chordpro` does after the save
// dialog) and, in a child test process, through the command itself with the debug save hook;
// the written file read back by the text import; refusals, bounds, band isolation. Synthetic
// fixtures only.

use cs_desktop::commands::export_chordpro_path;

/// "Vindoro" / "Standard" of the `small` fixture: four lyrics pages.
const VINDORO_ARRANGEMENT: &str = "6f0277b1-6206-7ad6-ab64-4bef78007373";
const VINDORO_SONG: &str = "d7c5fa41-f5dd-72d2-a3ed-ce3bc782911a";
const EXPORT_FIELDS: &[&str] = &["fileName", "warnings"];

fn export_to(app: &App<MockRuntime>, band: &str, arrangement: &str, path: &Path) -> Value {
    let done =
        export_chordpro_path(&app.state::<AppState>(), band, arrangement, path).expect("export");
    serde_json::to_value(done).expect("json")
}

fn export_code(app: &App<MockRuntime>, band: &str, arrangement: &str, path: &Path) -> String {
    let err = export_chordpro_path(&app.state::<AppState>(), band, arrangement, path)
        .expect_err("refused");
    assert!(
        !err.message.contains(&path.display().to_string()),
        "the message names the path: {}",
        err.message
    );
    err.code.to_owned()
}

/// The non-empty line texts of each page of `arrangement` (library versions).
fn page_texts(
    main: &WebviewWindow<MockRuntime>,
    band: &str,
    arrangement: &str,
) -> Vec<Vec<String>> {
    let list = page_list(main, band, &json!(arrangement));
    list["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|p| {
            let d = page_detail(main, band, &p["id"]);
            d["library"]["document"]["blocks"]
                .as_array()
                .expect("blocks")
                .iter()
                .flat_map(|b| b["lines"].as_array().cloned().unwrap_or_default())
                .map(|l| {
                    l["spans"]
                        .as_array()
                        .expect("spans")
                        .iter()
                        .map(|s| s["text"].as_str().expect("text").to_owned())
                        .collect::<String>()
                })
                .filter(|t| !t.trim().is_empty())
                .collect()
        })
        .collect()
}

#[test]
fn an_arrangement_is_exported_as_chordpro_and_reads_back() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let out = tmp.path().join("out");
    std::fs::create_dir_all(&out).expect("out");
    let history = invoke(&main, "undo_history", json!({ "bandId": band })).expect("history");
    let list = page_list(&main, &band, &json!(VINDORO_ARRANGEMENT));

    let target = out.join("Vindoro - Standard.cho");
    let done = export_to(&app, &band, VINDORO_ARRANGEMENT, &target);
    assert_fields(&done, EXPORT_FIELDS, "export");
    assert_eq!(done["fileName"], "Vindoro - Standard.cho");
    let text = std::fs::read_to_string(&target).expect("written");
    assert!(text.starts_with("{title: Vindoro}\n"), "{text}");
    assert_eq!(text.matches("{new_page}").count(), 3, "four pages");
    assert!(text.ends_with('\n') && !text.contains('\r'));
    // Only the file was written: no temp file left, the library is unchanged.
    let names: Vec<_> = std::fs::read_dir(&out)
        .expect("out")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(
        names,
        vec![std::ffi::OsString::from("Vindoro - Standard.cho")]
    );
    assert_eq!(
        invoke(&main, "undo_history", json!({ "bandId": band })).expect("history"),
        history
    );
    assert_eq!(page_list(&main, &band, &json!(VINDORO_ARRANGEMENT)), list);

    // Read back: the text import reads the file to the same pages (the file's page breaks),
    // and imports them into a new arrangement (pages that need another style become drafts).
    let token = propose(&app, text.clone().into_bytes(), "Vindoro - Standard.cho");
    let proposal = app.state::<AppState>().pending_text().expect("proposal");
    let requested = proposal.proposal.requested_breaks.clone();
    let lines = serde_json::to_value(&proposal.proposal.lines).expect("lines");
    let lines = lines.as_array().expect("lines");
    let mut bounds = vec![0];
    bounds.extend(requested.iter().copied());
    bounds.push(lines.len());
    let read_back: Vec<Vec<String>> = bounds
        .windows(2)
        .map(|w| {
            lines[w[0]..w[1]]
                .iter()
                .map(|l| {
                    l["spans"]
                        .as_array()
                        .expect("spans")
                        .iter()
                        .map(|s| s["text"].as_str().expect("text").to_owned())
                        .collect::<String>()
                })
                .filter(|t| !t.trim().is_empty())
                .collect()
        })
        .collect();
    assert_eq!(read_back, page_texts(&main, &band, VINDORO_ARRANGEMENT));
    let created = invoke(
        &main,
        "create_arrangement",
        json!({ "bandId": band, "songId": VINDORO_SONG, "arrangement": { "name": "Round trip" } }),
    )
    .expect("arrangement");
    let copy = created["value"]["id"].clone();
    let copy_list = page_list(&main, &band, &copy);
    let imported = invoke(
        &main,
        "import_text_pages",
        json!({
            "bandId": band, "arrangementId": copy,
            "expectedRevision": copy_list["arrangementRevision"], "token": token,
            "breaks": requested,
        }),
    )
    .expect("import");
    assert_eq!(imported["value"]["pages"].as_array().map(Vec::len), Some(4));

    // Exporting again replaces the file (complete new content, no temp file).
    std::fs::write(&target, "old content").expect("old");
    export_to(&app, &band, VINDORO_ARRANGEMENT, &target);
    assert_eq!(std::fs::read_to_string(&target).expect("again"), text);
    assert_eq!(std::fs::read_dir(&out).expect("out").count(), 1);

    // A local draft is not exported; the warning names its page.
    let page = list["pages"][1]["id"].clone();
    let rev = page_detail(&main, &band, &page)["revision"].clone();
    save_draft(
        &main,
        &band,
        &page,
        &rev,
        &page_doc(&["Synthetic draft line"]),
    );
    let done = export_to(&app, &band, VINDORO_ARRANGEMENT, &out.join("draft.cho"));
    assert!(
        done["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .any(|w| w["code"] == "draft_not_exported" && w["page"] == 2),
        "{done}"
    );
    let draft_text = std::fs::read_to_string(out.join("draft.cho")).expect("draft.cho");
    assert!(!draft_text.contains("Synthetic draft line"));
    assert_eq!(draft_text, text);
}

#[test]
fn chordpro_export_refusals_name_no_path() {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let (app, band) = edit_app(&data);
    // Never into the app's data dir (the library DB, the band's assets).
    for target in [
        data.join("library.sqlite3"),
        data.join("x.cho"),
        data.join("bands").join(&band).join("assets").join("x.cho"),
    ] {
        let before = std::fs::read(&target).ok();
        assert_eq!(
            export_code(&app, &band, VINDORO_ARRANGEMENT, &target),
            "target_in_library",
            "{}",
            target.display()
        );
        assert_eq!(std::fs::read(&target).ok(), before);
    }
    // A folder that does not exist: `failed`, nothing written.
    let missing = tmp.path().join("no such folder").join("x.cho");
    assert_eq!(
        export_code(&app, &band, VINDORO_ARRANGEMENT, &missing),
        "failed"
    );
    assert!(!missing.exists());
    // The target is a folder: `failed`, the folder stays.
    let folder = tmp.path().join("a folder.cho");
    std::fs::create_dir(&folder).expect("folder");
    assert_eq!(
        export_code(&app, &band, VINDORO_ARRANGEMENT, &folder),
        "failed"
    );
    assert!(folder.is_dir());
    let ok = tmp.path().join("ok.cho");
    assert_eq!(export_code(&app, &band, NO_SUCH_ID, &ok), "not_found");
    assert_eq!(export_code(&app, &band, "../x", &ok), "invalid_argument");
    assert_eq!(
        export_code(&app, "../x", VINDORO_ARRANGEMENT, &ok),
        "invalid_argument"
    );
    assert_eq!(
        export_code(&app, NO_SUCH_ID, VINDORO_ARRANGEMENT, &ok),
        "unknown_band"
    );
    assert!(!ok.exists());
}

#[test]
fn chordpro_export_arguments_are_parsed_before_the_dialog() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    // Every refusal here comes before the save dialog (which cannot run under the mock runtime).
    for (args, code) in [
        (
            json!({ "bandId": "../x", "arrangementId": VINDORO_ARRANGEMENT, "locale": "en" }),
            "invalid_argument",
        ),
        (
            json!({ "bandId": band, "arrangementId": "x".repeat(MAX_LONG), "locale": "en" }),
            "invalid_argument",
        ),
        (
            json!({ "bandId": band, "arrangementId": NO_SUCH_ID, "locale": "de" }),
            "not_found",
        ),
        (
            json!({ "bandId": NO_SUCH_ID, "arrangementId": VINDORO_ARRANGEMENT, "locale": "fr" }),
            "unknown_band",
        ),
    ] {
        let err = invoke(&main, "export_chordpro", args.clone()).expect_err("refused");
        assert_eq!(err["code"], code, "{args}");
    }
    // Malformed arguments fail in deserialization; there is no path argument.
    for bad in [
        json!({ "bandId": band, "arrangementId": VINDORO_ARRANGEMENT }),
        json!({ "bandId": band, "arrangementId": VINDORO_ARRANGEMENT, "locale": "xx" }),
        json!({ "bandId": band, "arrangementId": VINDORO_ARRANGEMENT, "locale": "EN" }),
        json!({ "bandId": band, "locale": "en" }),
    ] {
        assert!(
            invoke(&main, "export_chordpro", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn chordpro_export_is_scoped_to_one_band() {
    let tmp = tempfile::tempdir().expect("tmp");
    let app = app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let lib = app.state::<AppState>().library().expect("library");
    let two = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/two-bands");
    let a = lib
        .import_repository(&two.join("band-a"))
        .expect("a")
        .band
        .id;
    let b = lib
        .import_repository(&two.join("band-b"))
        .expect("b")
        .band
        .id;
    // B's own arrangement exports; an arrangement created only in A is unknown to B.
    let (_, arrangement_b) = first_arrangement(&main, &b);
    let b_id = arrangement_b.as_str().expect("id");
    export_to(&app, &b, b_id, &tmp.path().join("b.cho"));
    let song_a = first_song(&main, &a);
    let created = invoke(
        &main,
        "create_arrangement",
        json!({ "bandId": a, "songId": song_a, "arrangement": { "name": "Only in A" } }),
    )
    .expect("create");
    let only_a = created["value"]["id"].clone();
    let only_a = only_a.as_str().expect("id");
    export_to(&app, &a, only_a, &tmp.path().join("a.cho"));
    let target = tmp.path().join("cross.cho");
    assert_eq!(export_code(&app, &b, only_a, &target), "not_found");
    let err = invoke(
        &main,
        "export_chordpro",
        json!({ "bandId": b, "arrangementId": only_a, "locale": "en" }),
    )
    .expect_err("a's arrangement in b");
    assert_eq!(err["code"], "not_found");
    assert!(!target.exists());
}

#[test]
fn chordpro_export_reports_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    // The library check comes before the dialog.
    let err = invoke(
        &main,
        "export_chordpro",
        json!({ "bandId": NO_SUCH_ID, "arrangementId": NO_SUCH_ID, "locale": "it" }),
    )
    .expect_err("unavailable");
    assert_eq!(err["code"], "library_unavailable");
    let target = tmp.path().join("x.cho");
    assert_eq!(
        export_code(&app, NO_SUCH_ID, NO_SUCH_ID, &target),
        "library_unavailable"
    );
}

/// Name of the variable the child process gets (the debug hook of debug builds).
const SAVE_HOOK_ENV: &str = "CS_DESKTOP_DEBUG_SAVE_FILE";

/// The whole `export_chordpro` command, dialog answered by the debug hook. Tests cannot set an
/// environment variable (`unsafe_code` is forbidden), so this test runs itself again as a child
/// process with `CS_DESKTOP_DEBUG_SAVE_FILE` set; the child does the work. Release builds have
/// no hook: nothing to test there.
#[test]
fn chordpro_export_runs_through_the_debug_save_hook() {
    const NAME: &str = "chordpro_export_runs_through_the_debug_save_hook";
    let Some(pointer) = std::env::var_os(SAVE_HOOK_ENV) else {
        if !cfg!(debug_assertions) {
            return;
        }
        let tmp = tempfile::tempdir().expect("tmp");
        let pointer = tmp.path().join("save.txt");
        let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([NAME, "--exact", "--test-threads=1", "--nocapture"])
            .env(SAVE_HOOK_ENV, &pointer)
            .output()
            .expect("child test");
        assert!(
            output.status.success(),
            "child test failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        // The child really ran the test (not filtered out).
        assert!(tmp.path().join("done").exists(), "the child did not run");
        return;
    };
    let pointer = PathBuf::from(pointer);
    let root = pointer.parent().expect("root").to_path_buf();
    let (app, band) = edit_app(&root.join("data"));
    let main = window(&app, MAIN_WINDOW);
    let args = json!({ "bandId": band, "arrangementId": VINDORO_ARRANGEMENT, "locale": "de" });
    // Cancelled (empty pointer): nothing written.
    std::fs::write(&pointer, "").expect("pointer");
    let cancelled = invoke(&main, "export_chordpro", args.clone()).expect("cancelled");
    assert_eq!(cancelled, json!({ "status": "cancelled" }));
    // A file chosen in a folder with a space: written, only its name comes back.
    let out = root.join("export folder");
    std::fs::create_dir_all(&out).expect("out");
    let target = out.join("Vindoro - Standard.cho");
    std::fs::write(&pointer, target.display().to_string()).expect("pointer");
    let done = invoke(&main, "export_chordpro", args.clone()).expect("exported");
    assert_eq!(done["status"], "exported");
    assert_eq!(done["fileName"], "Vindoro - Standard.cho");
    assert!(done["warnings"].is_array());
    assert!(!done.to_string().contains("export folder"));
    let text = std::fs::read_to_string(&target).expect("written");
    assert!(text.starts_with("{title:"));
    assert!(text.contains("{new_page}"));
    // A target in the data dir is refused without its path.
    let inside = root.join("data").join("x.cho");
    std::fs::write(&pointer, inside.display().to_string()).expect("pointer");
    let err = invoke(&main, "export_chordpro", args.clone()).expect_err("inside");
    assert_eq!(err["code"], "target_in_library");
    assert!(!err.to_string().contains(&root.display().to_string()));
    assert!(!inside.exists());
    // An unwritable target: `failed` without its path.
    let missing = root.join("no such folder").join("x.cho");
    std::fs::write(&pointer, missing.display().to_string()).expect("pointer");
    let err = invoke(&main, "export_chordpro", args).expect_err("missing folder");
    assert_eq!(err["code"], "failed");
    assert!(
        !err["message"]
            .as_str()
            .expect("message")
            .contains("no such folder")
    );
    std::fs::write(root.join("done"), "").expect("marker");
}

// ---------------------------------------------------------------------------------------------
// Teleprompter (M3.7c, ADR-0014 M3.7c amendment): the main window opens a show and the window;
// the teleprompter window (own capability) pages, checks, reloads and closes. The engine is
// cs-app's (tested there step by step); here: the IPC surface, its JSON, its ACL and bounds.

use cs_desktop::TELEPROMPTER_WINDOW;

const TP_STATE_FIELDS: &[&str] = &[
    "bandId",
    "sessionId",
    "phase",
    "blackout",
    "revision",
    "position",
    "snapshotId",
    "show",
    "view",
    "recovery",
    "positionAdjusted",
    "member",
    "memberRecovery",
];
const TP_OPENED_FIELDS: &[&str] = &["state", "changed", "positionMoved", "assetProblems"];
const TP_CHECK_FIELDS: &[&str] = &[
    "snapshotId",
    "library",
    "check",
    "personal",
    "assetProblems",
];

/// A command that answers raw bytes (not JSON).
fn raw(w: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Vec<u8>, Value> {
    get_ipc_response(
        w,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_ORIGIN.parse().expect("url"),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|b| match b {
        InvokeResponseBody::Raw(bytes) => bytes,
        InvokeResponseBody::Json(text) => panic!("expected raw bytes, got {text}"),
    })
}

/// `teleprompter_apply` with `expectedRevision` (`null` = pedal/keyboard).
fn tp_apply(w: &WebviewWindow<MockRuntime>, band: &str, action: Value, expected: Value) -> Value {
    invoke(
        w,
        "teleprompter_apply",
        json!({ "bandId": band, "action": action, "expectedRevision": expected }),
    )
    .expect("apply")
}

fn first_show(w: &WebviewWindow<MockRuntime>, band: &str) -> Value {
    let shows = invoke(w, "show_list", json!({ "bandId": band })).expect("shows");
    shows[0].clone()
}

#[test]
fn the_teleprompter_runs_a_show_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let tp = window(&app, TELEPROMPTER_WINDOW);

    // Idle at first.
    let idle = invoke(&main, "teleprompter_state", json!({ "bandId": band })).expect("state");
    assert_fields(&idle, TP_STATE_FIELDS, "teleprompter state");
    assert_eq!(idle["phase"], "idle");
    assert_eq!(idle["snapshotId"], Value::Null);
    assert_eq!(idle["view"], Value::Null);
    let check = invoke(&tp, "teleprompter_check", json!({ "bandId": band })).expect("check");
    assert_fields(&check, TP_CHECK_FIELDS, "teleprompter check");
    assert_eq!(check["library"], "none");

    // The main window opens a show (the window reads the band's shows itself).
    let show = first_show(&tp, &band);
    let opened = invoke(
        &main,
        "teleprompter_open",
        json!({ "bandId": band, "showId": show["id"] }),
    )
    .expect("open");
    assert_fields(&opened, TP_OPENED_FIELDS, "teleprompter opened");
    let state = &opened["state"];
    assert_eq!(state["phase"], "prepared");
    assert_eq!(state["show"]["name"], show["name"]);
    let snapshot_id = state["snapshotId"]
        .as_str()
        .expect("snapshot id")
        .to_owned();
    assert_eq!(snapshot_id.len(), 64);
    assert_eq!(opened["assetProblems"], json!([]));
    // `view` keeps the snake_case wire form of cs-live (the stage view adapter's input).
    for field in [
        "phase",
        "position",
        "set_label",
        "entry_index",
        "page",
        "page_count",
    ] {
        assert!(state["view"].get(field).is_some(), "view field {field}");
    }
    assert!(state["position"].get("set_index").is_some());

    // The snapshot bytes: the stage's cs-snapshot v1 JSON, fetched once per ID.
    let bytes = raw(
        &tp,
        "teleprompter_snapshot",
        json!({ "bandId": band, "snapshotId": snapshot_id }),
    )
    .expect("snapshot");
    let body: Value = serde_json::from_slice(&bytes).expect("snapshot json");
    assert_eq!(body["snapshot_id"], snapshot_id.as_str());
    assert_eq!(body["show"]["name"], show["name"]);
    let other_id = "0".repeat(64);
    let err = raw(
        &tp,
        "teleprompter_snapshot",
        json!({ "bandId": band, "snapshotId": other_id }),
    )
    .expect_err("another version");
    assert_eq!(err["code"], "stale_record");

    // Asset bytes: only the open snapshot's assets.
    for asset in body["assets"].as_array().expect("assets") {
        let got = raw(
            &tp,
            "teleprompter_asset_bytes",
            json!({ "bandId": band, "hash": asset["hash"] }),
        )
        .expect("asset bytes");
        assert_eq!(Some(got.len() as u64), asset["size_bytes"].as_u64());
    }
    let unused = "f".repeat(64);
    let err = raw(
        &tp,
        "teleprompter_asset_bytes",
        json!({ "bandId": band, "hash": unused }),
    )
    .expect_err("not used by the show");
    assert_eq!(err["code"], "not_found");

    // Pedal steps (no revision): the first NEXT starts the show on page 1, the next one moves.
    let step = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    assert_fields(&step, &["outcome", "state"], "teleprompter step");
    assert_eq!(step["outcome"]["status"], "accepted");
    assert_eq!(step["state"]["phase"], "live");
    let started = step["state"]["position"].clone();
    let step = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    assert_eq!(step["outcome"]["status"], "accepted");
    assert_ne!(step["state"]["position"], started);
    // A click on what was shown before is refused as stale (nothing moves).
    let revision = step["state"]["revision"].clone();
    let stale = tp_apply(
        &tp,
        &band,
        json!({ "action": "next_song" }),
        json!(revision.as_u64().expect("revision") - 1),
    );
    assert_eq!(stale["outcome"]["status"], "rejected");
    assert_eq!(stale["outcome"]["reason"], "stale");
    assert_eq!(stale["state"]["revision"], revision);
    // A click with the shown revision is applied.
    let clicked = tp_apply(&tp, &band, json!({ "action": "next_song" }), revision);
    assert_eq!(clicked["outcome"]["status"], "accepted");
    // Back to the start of the show: the boundary is reported, never wrapped.
    let mut boundary = None;
    for _ in 0..200 {
        let s = tp_apply(&tp, &band, json!({ "action": "prev_page" }), Value::Null);
        if s["outcome"]["status"] == "rejected" {
            boundary = Some(s);
            break;
        }
    }
    let boundary = boundary.expect("the first page of the show");
    assert_eq!(boundary["outcome"]["reason"], "boundary");
    assert_eq!(boundary["state"]["position"], started);

    // Blackout and pause as on stage.
    let dark = tp_apply(
        &tp,
        &band,
        json!({ "action": "blackout", "args": { "on": true } }),
        Value::Null,
    );
    assert_eq!(dark["state"]["blackout"], true);
    let lit = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    assert_eq!(lit["state"]["blackout"], false);
    assert_eq!(
        lit["state"]["position"], started,
        "a pedal step only ends the blackout"
    );
    let paused = tp_apply(&tp, &band, json!({ "action": "pause" }), Value::Null);
    assert_eq!(paused["state"]["phase"], "paused");
    let refused = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    assert_eq!(refused["outcome"]["reason"], "invalid");
    let resumed = tp_apply(&tp, &band, json!({ "action": "resume" }), Value::Null);
    assert_eq!(resumed["state"]["phase"], "live");
    let moved = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    let position = moved["state"]["position"].clone();

    // The library unchanged: `current`. Renamed: `changed`, reloaded only on request.
    let check = invoke(&tp, "teleprompter_check", json!({ "bandId": band })).expect("check");
    assert_eq!(check["library"], "current");
    assert_eq!(check["snapshotId"], snapshot_id.as_str());
    let detail = show_detail_of(&main, &band, &show["id"]);
    set_call(
        &main,
        "update_show",
        json!({
            "bandId": band, "showId": show["id"], "revision": detail["revision"],
            "show": { "name": "Synthetic Renamed Show" },
        }),
    );
    let check = invoke(&tp, "teleprompter_check", json!({ "bandId": band })).expect("check");
    assert_eq!(check["library"], "changed");
    let still = invoke(&tp, "teleprompter_state", json!({ "bandId": band })).expect("state");
    assert_eq!(
        still["snapshotId"],
        snapshot_id.as_str(),
        "never reloaded by itself"
    );
    let err = invoke(
        &tp,
        "teleprompter_reload",
        json!({ "bandId": band, "expectedSnapshotId": "0".repeat(64) }),
    )
    .expect_err("another version");
    assert_eq!(err["code"], "stale_record");
    let reloaded = invoke(
        &tp,
        "teleprompter_reload",
        json!({ "bandId": band, "expectedSnapshotId": snapshot_id }),
    )
    .expect("reload");
    assert_fields(&reloaded, TP_OPENED_FIELDS, "teleprompter reloaded");
    assert_eq!(reloaded["changed"], true);
    assert_eq!(reloaded["positionMoved"], false);
    assert_eq!(reloaded["state"]["show"]["name"], "Synthetic Renamed Show");
    assert_eq!(reloaded["state"]["position"], position);
    assert_eq!(reloaded["state"]["phase"], "live");
    let new_id = reloaded["state"]["snapshotId"].clone();
    assert_ne!(new_id, json!(snapshot_id));

    // Close: idle, the snapshot is gone; the show stays in the library.
    let closed = invoke(&tp, "teleprompter_close", json!({ "bandId": band })).expect("close");
    assert_fields(&closed, TP_STATE_FIELDS, "closed state");
    assert_eq!(closed["phase"], "idle");
    assert_eq!(closed["snapshotId"], Value::Null);
    let err = raw(
        &tp,
        "teleprompter_snapshot",
        json!({ "bandId": band, "snapshotId": new_id }),
    )
    .expect_err("closed");
    assert_eq!(err["code"], "not_found");
    let shows = invoke(&tp, "show_list", json!({ "bandId": band })).expect("shows");
    assert!(
        shows
            .as_array()
            .expect("shows")
            .iter()
            .any(|s| s["id"] == show["id"] && s["name"] == "Synthetic Renamed Show")
    );
}

/// The position survives closing the app: the library opened again (as at the next start)
/// restores the same session. (The single-instance lock of the mock app is not released before
/// the test process ends, so the library is opened directly; the restart of the real app is
/// covered by `visual/shots.mjs teleprompter`.)
#[test]
fn the_teleprompter_position_survives_a_restart() {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let (app, band) = edit_app(&data);
    let main = window(&app, MAIN_WINDOW);
    let tp = window(&app, TELEPROMPTER_WINDOW);
    let show = first_show(&tp, &band);
    invoke(
        &main,
        "teleprompter_open",
        json!({ "bandId": band, "showId": show["id"] }),
    )
    .expect("open");
    for _ in 0..3 {
        tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    }
    let before = invoke(&tp, "teleprompter_state", json!({ "bandId": band })).expect("state");
    app.state::<AppState>().close();
    let err = invoke(&tp, "teleprompter_state", json!({ "bandId": band })).expect_err("closed");
    assert_eq!(err["code"], "library_unavailable");

    let lib = cs_desktop::library::Library::open(&data).expect("library again");
    let id = cs_desktop::library::parse_band_id(&band).expect("band");
    let after = serde_json::to_value(lib.teleprompter_state(id).expect("restored")).expect("json");
    for field in [
        "phase",
        "position",
        "revision",
        "snapshotId",
        "show",
        "sessionId",
        "view",
    ] {
        assert_eq!(after[field], before[field], "{field}");
    }
    assert_eq!(after["recovery"], Value::Null);
}

#[test]
fn teleprompter_commands_are_granted_per_window() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let tp = window(&app, TELEPROMPTER_WINDOW);
    let other = window(&app, "other");
    let show = first_show(&main, &band);
    let opened = invoke(
        &main,
        "teleprompter_open",
        json!({ "bandId": band, "showId": show["id"] }),
    )
    .expect("the main window opens a show");
    let id = opened["state"]["snapshotId"].clone();
    let b = json!({ "bandId": band });

    // The main window starts a show and the window, nothing else of the teleprompter.
    for (cmd, args) in [
        (
            "teleprompter_apply",
            json!({ "bandId": band, "action": { "action": "next_page" }, "expectedRevision": null }),
        ),
        (
            "teleprompter_snapshot",
            json!({ "bandId": band, "snapshotId": id }),
        ),
        (
            "teleprompter_asset_bytes",
            json!({ "bandId": band, "hash": CHART_ZUN }),
        ),
        ("teleprompter_check", b.clone()),
        (
            "teleprompter_reload",
            json!({ "bandId": band, "expectedSnapshotId": id }),
        ),
        ("teleprompter_close", b.clone()),
        ("teleprompter_fullscreen", json!({ "on": true })),
    ] {
        assert!(
            invoke(&main, cmd, args).is_err(),
            "{cmd} must be denied to the main window"
        );
    }
    // Still open and on its first page: the denied calls did nothing.
    let state = invoke(&main, "teleprompter_state", b.clone()).expect("state");
    assert_eq!(state["phase"], "prepared");
    assert_eq!(state["snapshotId"], id);

    // The teleprompter window: no library, editing, import, dialogs or library asset bytes.
    for (cmd, args) in [
        ("app_info", json!({})),
        ("list_bands", json!({})),
        ("list_songs", b.clone()),
        (
            "show_detail",
            json!({ "bandId": band, "showId": show["id"] }),
        ),
        (
            "check_show",
            json!({ "bandId": band, "showId": show["id"] }),
        ),
        ("asset_bytes", json!({ "bandId": band, "hash": CHART_ZUN })),
        (
            "update_show",
            json!({ "bandId": band, "showId": show["id"], "revision": "x", "show": { "name": "X" } }),
        ),
        ("preview_band_import", json!({ "locale": "en" })),
        (
            "open_teleprompter_window",
            json!({ "bandId": band, "locale": "en" }),
        ),
        ("plugin:window|set_fullscreen", json!({ "value": true })),
        ("plugin:event|listen", json!({})),
    ] {
        assert!(
            invoke(&tp, cmd, args).is_err(),
            "{cmd} must be denied to the teleprompter window"
        );
    }
    // Other windows get nothing; remote origins neither.
    for cmd in ["teleprompter_state", "show_list", "teleprompter_check"] {
        assert!(invoke(&other, cmd, b.clone()).is_err(), "{cmd} (other)");
        assert!(
            invoke_from(&tp, "https://example.com", cmd, b.clone()).is_err(),
            "{cmd} (remote origin)"
        );
    }
    // What the teleprompter window may do.
    invoke(&tp, "teleprompter_state", b.clone()).expect("state");
    invoke(&tp, "show_list", b.clone()).expect("shows");
    invoke(&tp, "teleprompter_check", b.clone()).expect("check");
    invoke(
        &tp,
        "teleprompter_open",
        json!({ "bandId": band, "showId": show["id"] }),
    )
    .expect("open from its own idle screen");
    invoke(&tp, "teleprompter_close", b).expect("close");
}

#[test]
fn teleprompter_arguments_are_checked_before_the_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let tp = window(&app, TELEPROMPTER_WINDOW);
    let hex = "a".repeat(64);
    for (w, cmd, args, code) in [
        (
            &tp,
            "teleprompter_state",
            json!({ "bandId": "../x" }),
            "invalid_argument",
        ),
        (
            &tp,
            "teleprompter_state",
            json!({ "bandId": NO_SUCH_ID }),
            "unknown_band",
        ),
        (
            &main,
            "teleprompter_open",
            json!({ "bandId": band, "showId": "../x" }),
            "invalid_argument",
        ),
        (
            &main,
            "teleprompter_open",
            json!({ "bandId": band, "showId": NO_SUCH_ID }),
            "not_found",
        ),
        (
            &main,
            "teleprompter_open",
            json!({ "bandId": NO_SUCH_ID, "showId": NO_SUCH_ID }),
            "unknown_band",
        ),
        (
            &tp,
            "teleprompter_reload",
            json!({ "bandId": band, "expectedSnapshotId": "x".repeat(MAX_LONG) }),
            "invalid_argument",
        ),
        (
            &tp,
            "teleprompter_reload",
            json!({ "bandId": band, "expectedSnapshotId": "A".repeat(64) }),
            "invalid_argument",
        ),
        (
            &tp,
            "teleprompter_reload",
            json!({ "bandId": band, "expectedSnapshotId": hex }),
            "not_found",
        ),
        (
            &tp,
            "teleprompter_apply",
            json!({ "bandId": "../x", "action": { "action": "next_page" } }),
            "invalid_argument",
        ),
        (
            &main,
            "open_teleprompter_window",
            json!({ "bandId": NO_SUCH_ID, "locale": "en" }),
            "unknown_band",
        ),
        (
            &main,
            "open_teleprompter_window",
            json!({ "bandId": "../x", "locale": "en" }),
            "invalid_argument",
        ),
    ] {
        let err = invoke(w, cmd, args.clone()).expect_err("refused");
        assert_eq!(err["code"], code, "{cmd} {args}");
    }
    for (cmd, args, code) in [
        (
            "teleprompter_snapshot",
            json!({ "bandId": band, "snapshotId": "../../x" }),
            "invalid_argument",
        ),
        (
            "teleprompter_snapshot",
            json!({ "bandId": band, "snapshotId": hex }),
            "not_found",
        ),
        (
            "teleprompter_asset_bytes",
            json!({ "bandId": band, "hash": "../../x" }),
            "invalid_argument",
        ),
        (
            "teleprompter_asset_bytes",
            json!({ "bandId": band, "hash": "x".repeat(MAX_LONG) }),
            "invalid_argument",
        ),
        (
            "teleprompter_asset_bytes",
            json!({ "bandId": band, "hash": CHART_ZUN }),
            "not_found",
        ),
    ] {
        let err = raw(&tp, cmd, args.clone()).expect_err("refused");
        assert_eq!(err["code"], code, "{cmd} {args}");
    }
    // Malformed actions and arguments fail in deserialization.
    for bad in [
        json!({ "bandId": band, "action": { "action": "jump" } }),
        json!({ "bandId": band, "action": "next_page" }),
        json!({ "bandId": band, "action": { "action": "goto" } }),
        json!({ "bandId": band, "action": { "action": "blackout", "args": { "on": "yes" } } }),
        json!({ "bandId": band, "action": { "action": "next_page" }, "expectedRevision": -1 }),
        json!({ "bandId": band, "action": { "action": "next_page" }, "expectedRevision": "1" }),
        json!({ "bandId": band }),
    ] {
        assert!(
            invoke(&tp, "teleprompter_apply", bad.clone()).is_err(),
            "{bad}"
        );
    }
    for bad in [json!({}), json!({ "on": "yes" })] {
        assert!(
            invoke(&tp, "teleprompter_fullscreen", bad.clone()).is_err(),
            "{bad}"
        );
    }
    for bad in [
        json!({ "bandId": band }),
        json!({ "bandId": band, "locale": "xx" }),
    ] {
        assert!(
            invoke(&main, "open_teleprompter_window", bad.clone()).is_err(),
            "{bad}"
        );
    }
    // Idle: a pedal step is refused by the engine, nothing is written.
    let step = tp_apply(&tp, &band, json!({ "action": "next_page" }), Value::Null);
    assert_eq!(step["outcome"]["status"], "rejected");
    assert_eq!(step["state"]["phase"], "idle");
}

#[test]
fn an_unloadable_show_is_refused_with_its_show_check() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band, page) = band_with_unfit_page(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let shows = invoke(&main, "show_list", json!({ "bandId": band })).expect("shows");
    let mut refused = 0;
    for show in shows.as_array().expect("shows") {
        let Err(err) = invoke(
            &main,
            "teleprompter_open",
            json!({ "bandId": band, "showId": show["id"] }),
        ) else {
            continue;
        };
        refused += 1;
        assert_eq!(err["code"], "show_not_loadable", "{err}");
        let check = &err["details"]["showCheck"];
        assert_fields(
            check,
            &["showId", "loadable", "unfitPages", "error", "warnings"],
            "show check details",
        );
        assert_eq!(check["loadable"], false);
        assert_eq!(check["showId"], show["id"]);
        assert!(
            check["unfitPages"]
                .as_array()
                .expect("unfit")
                .iter()
                .any(|u| u["pageId"] == page.as_str()),
            "{check}"
        );
        // The same as the show builder's stage check.
        let same = set_call(
            &main,
            "check_show",
            json!({ "bandId": band, "showId": show["id"] }),
        );
        assert_eq!(*check, same);
    }
    assert!(refused > 0, "a show with the unfit page is refused");
    let state = invoke(&main, "teleprompter_state", json!({ "bandId": band })).expect("state");
    assert_eq!(state["phase"], "idle", "a refused show changes nothing");
}

#[test]
fn the_main_window_opens_the_teleprompter_window() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    assert!(app.get_webview_window(TELEPROMPTER_WINDOW).is_none());
    let opened = invoke(
        &main,
        "open_teleprompter_window",
        json!({ "bandId": band, "locale": "de" }),
    )
    .expect("window");
    assert_eq!(opened, Value::Null);
    let tp = app
        .get_webview_window(TELEPROMPTER_WINDOW)
        .expect("the teleprompter window");
    assert_eq!(
        cs_desktop::teleprompter_path(&band),
        format!("teleprompter.html?band={band}")
    );
    let url = tp.url().expect("url");
    assert!(
        url.as_str()
            .ends_with(&format!("/teleprompter.html?band={band}")),
        "{url}"
    );
    // Again: the same window, brought to the front (no second one).
    invoke(
        &main,
        "open_teleprompter_window",
        json!({ "bandId": band, "locale": "en" }),
    )
    .expect("again");
    assert_eq!(
        app.webview_windows()
            .keys()
            .filter(|l| l.as_str() == TELEPROMPTER_WINDOW)
            .count(),
        1
    );
    // The window it created is the one the teleprompter capability names.
    invoke(&tp, "teleprompter_state", json!({ "bandId": band })).expect("granted");
    assert!(invoke(&tp, "list_bands", json!({})).is_err());
}

// ---------------------------------------------------------------------------------------------
// Members and personal content (M3.9b, ADR-0007 M3.9a amendment): the members list with
// "Left the band" and delete + undo; one member's personal versions (own page, own for the
// whole song, drafts, fit gate, back to the band version, unreferenced content, PDF
// assignment); the teleprompter "as" a member and its personal layer (teleprompter window
// only). The rules are cs-app's (tested there); here: the IPC surface, its JSON, ACL and bounds.

const MEMBER_FIELDS: &[&str] = &[
    "id",
    "revision",
    "displayName",
    "instruments",
    "role",
    "active",
    "personalContents",
    "unreferenced",
    "drafts",
    "deviceAccount",
];
const MEMBER_VIEW_FIELDS: &[&str] = &[
    "memberId",
    "memberName",
    "memberActive",
    "songId",
    "songTitle",
    "arrangementId",
    "arrangementName",
    "arrangementRevision",
    "pages",
    "songItem",
    "items",
    "pagesWithoutPersonal",
];
const STAGE_PAGE_FIELDS: &[&str] = &[
    "pageId",
    "number",
    "source",
    "personalContentId",
    "ownPageItem",
    "shown",
    "fits",
    "hasDraft",
    "sharedRevision",
    "newWithoutPersonal",
];
const PERSONAL_ITEM_FIELDS: &[&str] = &[
    "id",
    "revision",
    "memberId",
    "arrangementId",
    "scope",
    "pageId",
    "pageNumber",
    "unreferenced",
    "kind",
    "preview",
    "inLibrary",
    "fits",
    "hasDraft",
    "draftFits",
];
const PERSONAL_DETAIL_FIELDS: &[&str] = &["item", "library", "libraryPage", "libraryFit", "draft"];
const ASSIGNMENT_FIELDS: &[&str] = &[
    "revision",
    "memberId",
    "memberName",
    "arrangementId",
    "arrangementName",
    "songTitle",
    "asset",
    "rows",
    "creates",
    "replaces",
    "blockingDrafts",
];
const MEMBER_RAO: &str = "c0695288-6e44-7239-b484-a7b5f8407f0e";

use cs_desktop::commands::{
    MAX_ASSIGN_PDF_PAGES, MAX_DOCUMENT_BYTES, MAX_EDIT_PAYLOAD_BYTES, MAX_INSTRUMENTS,
    MAX_TAG_CHARS, MAX_TOKEN_CHARS,
};

fn rich_body(lines: &[&str]) -> String {
    let doc: Value = serde_json::from_str(&page_doc(lines)).expect("doc");
    json!({ "type": "richtext", "content": doc }).to_string()
}

fn members(main: &WebviewWindow<MockRuntime>, band: &str) -> Vec<Value> {
    invoke(main, "member_list", json!({ "bandId": band }))
        .expect("members")
        .as_array()
        .expect("rows")
        .clone()
}

fn member_view(main: &WebviewWindow<MockRuntime>, band: &str, member: &Value) -> Value {
    invoke(
        main,
        "member_view",
        json!({ "bandId": band, "memberId": member, "arrangementId": VINDORO_ARRANGEMENT }),
    )
    .expect("member view")
}

#[test]
fn members_are_added_changed_left_and_deleted_with_undo_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);

    let list = members(&main, &band);
    assert!(list.len() >= 3, "the fixture has members");
    for m in &list {
        assert_fields(m, MEMBER_FIELDS, "member");
    }
    assert!(list.iter().any(|m| m["active"] == false), "one has left");

    let created = invoke(
        &main,
        "create_member",
        json!({ "bandId": band, "member": { "displayName": "  Synthetic Kora ", "instruments": ["Keys"] } }),
    )
    .expect("create");
    let m = &created["value"];
    assert_fields(m, MEMBER_FIELDS, "created member");
    assert_eq!(m["displayName"], "Synthetic Kora");
    assert_eq!(m["role"], "member");
    assert_eq!(m["active"], true);
    assert_eq!(created["undo"]["action"], "create_member");
    assert_eq!(created["undo"]["memberName"], "Synthetic Kora");
    let id = m["id"].clone();

    // Left the band: `active: false`, the member stays with their content.
    let left = invoke(
        &main,
        "update_member",
        json!({ "bandId": band, "memberId": id, "revision": m["revision"],
                "member": { "displayName": "Synthetic Kora", "instruments": ["Keys"], "active": false } }),
    )
    .expect("left");
    assert_eq!(left["value"]["active"], false);
    assert_eq!(left["undo"]["action"], "update_member");
    // A stale revision changes nothing.
    let stale = invoke(
        &main,
        "update_member",
        json!({ "bandId": band, "memberId": id, "revision": m["revision"],
                "member": { "displayName": "X" } }),
    )
    .expect_err("stale");
    assert_eq!(stale["code"], "stale_record");
    // Blank name → field error.
    let blank = invoke(
        &main,
        "update_member",
        json!({ "bandId": band, "memberId": id, "revision": left["value"]["revision"],
                "member": { "displayName": "  " } }),
    )
    .expect_err("blank");
    assert_eq!(blank["code"], "invalid_input");
    assert_eq!(blank["details"]["fields"][0]["field"], "displayName");

    // Delete: usage first, then the trash; undo brings the member back.
    let usage = invoke(
        &main,
        "member_usage",
        json!({ "bandId": band, "memberId": id }),
    )
    .expect("usage");
    assert_eq!(usage["personalContents"], 0);
    let entry = invoke(
        &main,
        "delete_member",
        json!({ "bandId": band, "memberId": id, "revision": left["value"]["revision"] }),
    )
    .expect("delete");
    assert_eq!(entry["action"], "delete_member");
    assert_eq!(entry["memberName"], "Synthetic Kora");
    assert!(members(&main, &band).iter().all(|x| x["id"] != id));
    undo(&main, &band, &entry);
    assert!(members(&main, &band).iter().any(|x| x["id"] == id));
}

#[test]
fn a_members_own_versions_are_made_edited_and_removed_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let member = json!(MEMBER_RAO);
    let pages = page_list(&main, &band, &json!(VINDORO_ARRANGEMENT));
    let first = pages["pages"][0]["id"].clone();
    let second = pages["pages"][1]["id"].clone();

    let view = member_view(&main, &band, &member);
    assert_fields(&view, MEMBER_VIEW_FIELDS, "member view");
    assert_fields(&view["pages"][0], STAGE_PAGE_FIELDS, "stage page view");
    assert_eq!(view["pages"][0]["source"], "shared");

    // Make my own version of page 1.
    let own = invoke(
        &main,
        "make_own_version",
        json!({ "bandId": band, "memberId": member, "pageId": first }),
    )
    .expect("own version");
    assert_fields(&own["value"], PERSONAL_DETAIL_FIELDS, "personal detail");
    assert_fields(&own["value"]["item"], PERSONAL_ITEM_FIELDS, "personal item");
    assert_eq!(own["undo"]["action"], "create_personal_content");
    let item = own["value"]["item"].clone();
    let pid = item["id"].clone();
    assert_eq!(item["scope"], "page");
    assert_eq!(item["kind"], "richtext");
    let view = member_view(&main, &band, &member);
    assert_eq!(view["pages"][0]["source"], "own_page");
    assert_eq!(view["pages"][0]["personalContentId"], pid);
    // Page 2 is now "new without own version" (the member has page items on other pages).
    assert_eq!(view["pages"][1]["newWithoutPersonal"], true);
    // A second one for the same page is refused (target duplicate).
    let dup = invoke(
        &main,
        "make_own_version",
        json!({ "bandId": band, "memberId": member, "pageId": first }),
    )
    .expect_err("duplicate");
    assert_eq!(dup["code"], "invalid_input");
    assert_eq!(dup["details"]["fields"][0]["field"], "target");
    assert_eq!(dup["details"]["fields"][0]["code"], "duplicate");

    // Edit it: draft, then the fit gate.
    let saved = invoke(
        &main,
        "save_personal_draft",
        json!({ "bandId": band, "personalContentId": pid, "baseRevision": item["revision"],
                "body": rich_body(&["Synthetic own line"]) }),
    )
    .expect("draft");
    assert_fields(
        &saved,
        &[
            "personalContentId",
            "savedAtMs",
            "baseRevision",
            "stale",
            "fit",
        ],
        "personal draft saved",
    );
    assert_eq!(saved["fit"]["fits"], true);
    let drafts = invoke(&main, "personal_drafts", json!({ "bandId": band })).expect("drafts");
    assert_eq!(drafts.as_array().map(Vec::len), Some(1));
    let detail = invoke(
        &main,
        "personal_detail",
        json!({ "bandId": band, "personalContentId": pid }),
    )
    .expect("detail");
    assert_fields(
        &detail["draft"],
        &[
            "content",
            "page",
            "baseRevision",
            "stale",
            "savedAtMs",
            "fit",
        ],
        "personal draft",
    );
    // While the draft exists, the item cannot go back to the band version.
    let blocked = invoke(
        &main,
        "delete_personal",
        json!({ "bandId": band, "personalContentId": pid, "revision": item["revision"] }),
    )
    .expect_err("draft blocks");
    assert_eq!(blocked["code"], "in_use");
    let finished = invoke(
        &main,
        "finish_personal",
        json!({ "bandId": band, "personalContentId": pid, "expectedRevision": item["revision"] }),
    )
    .expect("finish");
    assert_eq!(finished["undo"]["action"], "update_personal_content");
    assert_eq!(finished["value"]["draft"], Value::Null);
    // A body that does not fit stays a draft (`does_not_fit` with the report).
    let wide = too_wide();
    invoke(
        &main,
        "save_personal_draft",
        json!({ "bandId": band, "personalContentId": pid,
                "baseRevision": finished["value"]["item"]["revision"],
                "body": rich_body(&[wide.as_str()]) }),
    )
    .expect("wide draft");
    let unfit = invoke(
        &main,
        "finish_personal",
        json!({ "bandId": band, "personalContentId": pid,
                "expectedRevision": finished["value"]["item"]["revision"] }),
    )
    .expect_err("does not fit");
    assert_eq!(unfit["code"], "does_not_fit");
    assert_eq!(unfit["details"]["fitReport"]["fits"], false);
    assert_eq!(
        invoke(
            &main,
            "discard_personal_draft",
            json!({ "bandId": band, "personalContentId": pid }),
        ),
        Ok(json!(true))
    );

    // Own version for the whole song (a song-wide item).
    let song = invoke(
        &main,
        "create_personal",
        json!({ "bandId": band, "memberId": member, "arrangementId": VINDORO_ARRANGEMENT,
                "target": { "scope": "song" }, "body": rich_body(&["Synthetic song-wide"]) }),
    )
    .expect("song-wide");
    assert_eq!(song["value"]["item"]["scope"], "song");
    let view = member_view(&main, &band, &member);
    assert_eq!(view["pages"][1]["source"], "own_song");
    assert_eq!(view["songItem"]["id"], song["value"]["item"]["id"]);

    // Back to the band version: delete the page item (trash, undoable).
    let rev = finished["value"]["item"]["revision"].clone();
    let back = invoke(
        &main,
        "delete_personal",
        json!({ "bandId": band, "personalContentId": pid, "revision": rev }),
    )
    .expect("back to band version");
    assert_eq!(back["action"], "delete_personal_content");
    assert_eq!(
        member_view(&main, &band, &member)["pages"][0]["source"],
        "own_song"
    );
    undo(&main, &band, &back);
    assert_eq!(
        member_view(&main, &band, &member)["pages"][0]["source"],
        "own_page"
    );

    // Deleting the band page leaves the own version without a page (unreferenced).
    let page_rev =
        page_list(&main, &band, &json!(VINDORO_ARRANGEMENT))["pages"][0]["revision"].clone();
    invoke(
        &main,
        "delete_page",
        json!({ "bandId": band, "pageId": first, "revision": page_rev }),
    )
    .expect("delete band page");
    let lost = invoke(
        &main,
        "unreferenced_personal",
        json!({ "bandId": band, "memberId": member }),
    )
    .expect("unreferenced");
    let lost = lost
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["id"] == pid)
        .expect("the own version is listed without a page")
        .clone();
    assert_eq!(lost["unreferenced"], true);
    let all = invoke(&main, "unreferenced_personal", json!({ "bandId": band })).expect("all");
    assert!(
        all.as_array()
            .expect("items")
            .iter()
            .any(|i| i["id"] == pid)
    );
    // Reassign it to another page.
    let moved = invoke(
        &main,
        "retarget_personal",
        json!({ "bandId": band, "personalContentId": pid, "revision": lost["revision"],
                "target": { "scope": "page", "pageId": second } }),
    )
    .expect("retarget");
    assert_eq!(moved["undo"]["action"], "retarget_personal_content");
    assert_eq!(moved["value"]["item"]["pageId"], second);
    // A page of another arrangement is refused (`target` `invalid`).
    let other = invoke(
        &main,
        "retarget_personal",
        json!({ "bandId": band, "personalContentId": pid,
                "revision": moved["value"]["item"]["revision"],
                "target": { "scope": "page", "pageId": SONG7_PAGE } }),
    )
    .expect_err("other arrangement");
    assert_eq!(other["code"], "invalid_input");
    assert_eq!(other["details"]["fields"][0]["code"], "invalid");

    let items = invoke(
        &main,
        "personal_items",
        json!({ "bandId": band, "memberId": member }),
    )
    .expect("items");
    assert!(items.as_array().expect("items").len() >= 2);
}

#[test]
fn pdf_pages_are_assigned_to_stage_pages_in_one_step_over_ipc() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let count = page_list(&main, &band, &json!(VINDORO_ARRANGEMENT))["pages"]
        .as_array()
        .expect("pages")
        .len();
    assert!(count >= 2);
    let request = json!({ "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT,
                          "asset": CHART_ZUN, "pdfPages": [1], "firstPage": 1, "lastPage": 2 });
    let preview = invoke(
        &main,
        "preview_pdf_assignment",
        json!({ "bandId": band, "request": request }),
    )
    .expect("preview");
    assert_fields(&preview, ASSIGNMENT_FIELDS, "assignment preview");
    assert_eq!(preview["creates"], 2);
    assert_eq!(preview["rows"][0]["change"], "create");
    let done = invoke(
        &main,
        "assign_pdf",
        json!({ "bandId": band, "request": request, "expectedRevision": preview["revision"] }),
    )
    .expect("assign");
    assert_eq!(done["undo"]["action"], "assign_pdf");
    let view = member_view(&main, &band, &json!(MEMBER_RAO));
    assert_eq!(view["pages"][0]["source"], "own_page");
    assert_eq!(view["pages"][1]["source"], "own_page");
    // The same request again: unchanged; a stale revision is refused.
    let again = invoke(
        &main,
        "preview_pdf_assignment",
        json!({ "bandId": band, "request": request }),
    )
    .expect("preview again");
    assert_eq!(again["rows"][0]["change"], "unchanged");
    let stale = invoke(
        &main,
        "assign_pdf",
        json!({ "bandId": band, "request": request, "expectedRevision": preview["revision"] }),
    )
    .expect_err("stale");
    assert_eq!(stale["code"], "stale_record");
    // Undo removes both in one step.
    undo(&main, &band, &done["undo"]);
    let view = member_view(&main, &band, &json!(MEMBER_RAO));
    assert_eq!(view["pages"][0]["source"], "shared");
    // A range past the last page is refused with its field.
    let bad = invoke(
        &main,
        "preview_pdf_assignment",
        json!({ "bandId": band, "request": { "memberId": MEMBER_RAO,
                "arrangementId": VINDORO_ARRANGEMENT, "asset": CHART_ZUN, "pdfPages": [1],
                "firstPage": 1, "lastPage": count + 5 } }),
    )
    .expect_err("past the end");
    assert_eq!(bad["code"], "invalid_input");
}

#[test]
fn the_teleprompter_opens_as_a_member_and_only_its_window_reads_the_layer() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let tp = window(&app, TELEPROMPTER_WINDOW);
    let show = first_show(&main, &band);
    let opened = invoke(
        &main,
        "teleprompter_open_as",
        json!({ "bandId": band, "showId": show["id"], "memberId": MEMBER_RAO }),
    )
    .expect("open as member");
    let state = &opened["state"];
    assert_fields(state, &["member", "memberRecovery"], "teleprompter state");
    assert_eq!(state["member"]["id"], MEMBER_RAO);
    assert_eq!(state["memberRecovery"], Value::Null);
    let layer = state["member"]["layerId"]
        .as_str()
        .expect("layer id")
        .to_owned();
    assert_eq!(layer.len(), 64);
    // Only the teleprompter window reads the layer.
    let args = json!({ "bandId": band, "layerId": layer });
    assert!(invoke(&main, "teleprompter_personal_layer", args.clone()).is_err());
    let bytes = raw(&tp, "teleprompter_personal_layer", args).expect("layer bytes");
    let body: Value = serde_json::from_slice(&bytes).expect("layer json");
    assert_eq!(body["format"], "cs-snapshot-personal");
    assert_eq!(body["member_id"], MEMBER_RAO);
    assert_eq!(body["layer_id"], layer);
    assert_eq!(body["snapshot_id"], state["snapshotId"]);
    // Another layer ID: stale.
    let stale = invoke(
        &tp,
        "teleprompter_personal_layer",
        json!({ "bandId": band, "layerId": "0".repeat(64) }),
    )
    .expect_err("stale layer");
    assert_eq!(stale["code"], "stale_record");
    let check = invoke(&tp, "teleprompter_check", json!({ "bandId": band })).expect("check");
    assert_eq!(check["personal"], "current");
    // The teleprompter window cannot open "as" a member; the main window opens shared again.
    assert!(
        invoke(
            &tp,
            "teleprompter_open_as",
            json!({ "bandId": band, "showId": show["id"], "memberId": MEMBER_RAO }),
        )
        .is_err()
    );
    let shared = invoke(
        &main,
        "teleprompter_open_as",
        json!({ "bandId": band, "showId": show["id"], "memberId": null }),
    )
    .expect("open shared");
    assert_eq!(shared["state"]["member"], Value::Null);
    let none = invoke(
        &tp,
        "teleprompter_personal_layer",
        json!({ "bandId": band, "layerId": layer }),
    )
    .expect_err("no layer");
    assert_eq!(none["code"], "not_found");
    // An unknown member is refused, nothing changes.
    let unknown = invoke(
        &main,
        "teleprompter_open_as",
        json!({ "bandId": band, "showId": show["id"], "memberId": NO_SUCH_ID }),
    )
    .expect_err("unknown member");
    assert_eq!(unknown["code"], "not_found");
}

#[test]
fn member_and_personal_arguments_are_parsed_and_bounded() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (app, band) = edit_app(&tmp.path().join("data"));
    let main = window(&app, MAIN_WINDOW);
    let long = "x".repeat(MAX_TOKEN_CHARS + 1);
    let bad_ids = ["../x", "not-a-uuid", long.as_str()];
    for bad in bad_ids {
        for (cmd, args) in [
            ("member_usage", json!({ "bandId": band, "memberId": bad })),
            (
                "member_view",
                json!({ "bandId": band, "memberId": bad, "arrangementId": VINDORO_ARRANGEMENT }),
            ),
            (
                "personal_detail",
                json!({ "bandId": band, "personalContentId": bad }),
            ),
            (
                "make_own_version",
                json!({ "bandId": band, "memberId": MEMBER_RAO, "pageId": bad }),
            ),
            (
                "unreferenced_personal",
                json!({ "bandId": band, "memberId": bad }),
            ),
            (
                "teleprompter_open_as",
                json!({ "bandId": band, "showId": NO_SUCH_ID, "memberId": bad }),
            ),
        ] {
            let err = invoke(&main, cmd, args).expect_err(cmd);
            assert_eq!(err["code"], "invalid_argument", "{cmd} {bad}");
        }
    }
    // Member form: unknown fields fail in deserialization, too many instruments and long ones
    // are field errors, a huge name is refused before anything is read.
    assert!(
        invoke(
            &main,
            "create_member",
            json!({ "bandId": band, "member": { "displayName": "A", "email": "x" } }),
        )
        .is_err()
    );
    let many: Vec<String> = (0..=MAX_INSTRUMENTS).map(|i| format!("i{i}")).collect();
    let err = invoke(
        &main,
        "create_member",
        json!({ "bandId": band, "member": { "displayName": "A", "instruments": many } }),
    )
    .expect_err("too many");
    assert_eq!(err["code"], "invalid_input");
    assert_eq!(err["details"]["fields"][0]["field"], "instruments");
    let err = invoke(
        &main,
        "create_member",
        json!({ "bandId": band, "member": { "displayName": "A", "instruments": ["k".repeat(MAX_TAG_CHARS + 1)] } }),
    )
    .expect_err("long instrument");
    assert_eq!(err["details"]["fields"][0]["field"], "instruments[0]");
    let err = invoke(
        &main,
        "create_member",
        json!({ "bandId": band, "member": { "displayName": "n".repeat(MAX_EDIT_PAYLOAD_BYTES + 1) } }),
    )
    .expect_err("huge");
    assert_eq!(err["code"], "invalid_argument");
    // Bodies: too large, not a body, a wrong target shape.
    let huge = format!("{}{}", rich_body(&["a"]), " ".repeat(MAX_DOCUMENT_BYTES));
    for body in [huge, "{\"type\":\"video\"}".to_owned(), "[]".to_owned()] {
        let err = invoke(
            &main,
            "create_personal",
            json!({ "bandId": band, "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT,
                    "target": { "scope": "song" }, "body": body }),
        )
        .expect_err("body");
        assert_eq!(err["code"], "invalid_argument");
    }
    assert!(
        invoke(
            &main,
            "create_personal",
            json!({ "bandId": band, "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT,
                    "target": { "scope": "band" }, "body": rich_body(&["a"]) }),
        )
        .is_err()
    );
    // PDF assignment: bad hash, too many PDF pages, unknown fields.
    for request in [
        json!({ "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT, "asset": "zz",
                "pdfPages": [1], "firstPage": 1, "lastPage": 1 }),
        json!({ "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT, "asset": CHART_ZUN,
                "pdfPages": vec![1; MAX_ASSIGN_PDF_PAGES + 1], "firstPage": 1, "lastPage": 1 }),
    ] {
        let err = invoke(
            &main,
            "preview_pdf_assignment",
            json!({ "bandId": band, "request": request }),
        )
        .expect_err("assignment");
        assert_eq!(err["code"], "invalid_argument");
    }
    assert!(
        invoke(
            &main,
            "preview_pdf_assignment",
            json!({ "bandId": band, "request": { "memberId": MEMBER_RAO,
                    "arrangementId": VINDORO_ARRANGEMENT, "asset": CHART_ZUN, "pdfPages": [1],
                    "firstPage": 1, "lastPage": 1, "pages": "all" } }),
        )
        .is_err()
    );
    // Layer IDs are SHA-256 hex.
    let tp = window(&app, TELEPROMPTER_WINDOW);
    for bad in ["x", "../../etc", &"A".repeat(64)] {
        let err = invoke(
            &tp,
            "teleprompter_personal_layer",
            json!({ "bandId": band, "layerId": bad }),
        )
        .expect_err("layer id");
        assert_eq!(err["code"], "invalid_argument");
    }
    // Another band's ID: unknown band, nothing read.
    let err = invoke(&main, "member_list", json!({ "bandId": NO_SUCH_ID })).expect_err("band");
    assert_eq!(err["code"], "unknown_band");
    let err = invoke(
        &main,
        "member_view",
        json!({ "bandId": NO_SUCH_ID, "memberId": MEMBER_RAO, "arrangementId": VINDORO_ARRANGEMENT }),
    )
    .expect_err("band");
    assert!(
        err["code"] == "unknown_band" || err["code"] == "not_found",
        "{err}"
    );
}

#[test]
fn member_commands_report_an_unopenable_library() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::write(tmp.path().join("library.sqlite3"), b"").expect("empty db");
    let app = app(tmp.path());
    let main = window(&app, MAIN_WINDOW);
    let id = NO_SUCH_ID;
    let member = json!({ "displayName": "A" });
    let body = rich_body(&["a"]);
    let assignment = json!({ "memberId": id, "arrangementId": id, "asset": CHART_ZUN,
                             "pdfPages": [1], "firstPage": 1, "lastPage": 1 });
    for (cmd, args) in [
        ("member_list", json!({ "bandId": id })),
        ("create_member", json!({ "bandId": id, "member": member })),
        (
            "update_member",
            json!({ "bandId": id, "memberId": id, "revision": "r", "member": member }),
        ),
        ("member_usage", json!({ "bandId": id, "memberId": id })),
        (
            "delete_member",
            json!({ "bandId": id, "memberId": id, "revision": "r" }),
        ),
        (
            "member_view",
            json!({ "bandId": id, "memberId": id, "arrangementId": id }),
        ),
        ("personal_items", json!({ "bandId": id, "memberId": id })),
        (
            "personal_detail",
            json!({ "bandId": id, "personalContentId": id }),
        ),
        (
            "create_personal",
            json!({ "bandId": id, "memberId": id, "arrangementId": id,
                    "target": { "scope": "song" }, "body": body }),
        ),
        (
            "make_own_version",
            json!({ "bandId": id, "memberId": id, "pageId": id }),
        ),
        (
            "save_personal_draft",
            json!({ "bandId": id, "personalContentId": id, "baseRevision": null, "body": body }),
        ),
        (
            "finish_personal",
            json!({ "bandId": id, "personalContentId": id, "expectedRevision": null }),
        ),
        (
            "discard_personal_draft",
            json!({ "bandId": id, "personalContentId": id }),
        ),
        ("personal_drafts", json!({ "bandId": id })),
        (
            "delete_personal",
            json!({ "bandId": id, "personalContentId": id, "revision": "r" }),
        ),
        (
            "retarget_personal",
            json!({ "bandId": id, "personalContentId": id, "revision": "r",
                    "target": { "scope": "song" } }),
        ),
        ("unreferenced_personal", json!({ "bandId": id })),
        (
            "preview_pdf_assignment",
            json!({ "bandId": id, "request": assignment }),
        ),
        (
            "assign_pdf",
            json!({ "bandId": id, "request": assignment, "expectedRevision": "r" }),
        ),
        (
            "teleprompter_open_as",
            json!({ "bandId": id, "showId": id, "memberId": id }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "library_unavailable", "{cmd}");
    }
}
