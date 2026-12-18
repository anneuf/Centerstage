//! Band sharing over IPC (M4.5b, ADR-0019) with the debug-build fake Git host (band libraries
//! in local bare repositories, `cs_desktop::fake_host`): sign-in, share, invite, join on a
//! second computer, sync now, offline and public-library stops, sign-out, diagnostics, input
//! validation. Synthetic fixture data only; no network, no OS credential store, no browser.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};

use cs_desktop::{AppState, MAIN_WINDOW, with_commands};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

const HOST: &str = "https://band-host.example";

fn app(data_dir: &Path, host_root: &Path) -> App<MockRuntime> {
    with_commands(mock_builder())
        .manage(
            AppState::open_with_fake_host(data_dir.to_path_buf(), host_root)
                .expect("first instance"),
        )
        .build(tauri::generate_context!())
        .expect("mock app")
}

fn window(app: &App<MockRuntime>) -> WebviewWindow<MockRuntime> {
    WebviewWindowBuilder::new(app, MAIN_WINDOW, Default::default())
        .build()
        .expect("window")
}

const APP_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

fn invoke(w: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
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
    .map(|b| b.deserialize::<Value>().expect("json"))
}

fn fixture_small() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/repos/small")
}

fn mode(root: &Path, text: &str) {
    std::fs::write(root.join("mode.txt"), text).expect("mode");
}

fn sign_in(w: &WebviewWindow<MockRuntime>) -> Value {
    invoke(
        w,
        "sign_in",
        json!({ "host": "band-host.example", "clientId": null, "locale": "en" }),
    )
    .expect("sign in")
}

#[test]
fn share_invite_join_and_sync_with_the_test_host() {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = tmp.path().join("host");
    mode(&root_dir(&root), "user=alex\nsign_in_ms=0\n");

    // ---- leader computer
    let leader_dir = tmp.path().join("leader");
    let leader = app(&leader_dir, &root);
    let main = window(&leader);
    let report = leader
        .state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&fixture_small())
        .expect("import");
    let band = report.band.id.clone();

    let overview = invoke(&main, "sharing_overview", json!({})).expect("overview");
    assert_eq!(overview["accounts"], json!([]));
    assert_eq!(overview["testHost"], HOST);
    assert_eq!(overview["credentialStore"], "test");

    let account = sign_in(&main);
    assert_eq!(account["login"], "alex");
    assert_eq!(account["hostName"], "band-host.example");
    assert_eq!(account["kind"], "oauth");
    let user_id = account["userId"].clone();
    // No token in the account list file.
    let file = std::fs::read_to_string(leader_dir.join("host-accounts.json")).expect("accounts");
    assert!(
        file.contains("\"login\": \"alex\"") && !file.contains("tok-"),
        "{file}"
    );

    let before = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(before["remote"], Value::Null);
    assert_eq!(before["sync"]["state"], "not_shared");

    let shared = invoke(
        &main,
        "share_band",
        json!({ "bandId": band, "host": HOST, "userId": user_id }),
    )
    .expect("share");
    assert_eq!(shared["status"], "linked", "{shared}");
    assert_eq!(shared["hostName"], "band-host.example");
    let after = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(after["remote"]["login"], "alex");
    assert_eq!(after["setup"], Value::Null);
    assert_eq!(after["operation"], Value::Null);
    // Sharing records a sync (M4.9d): the band is synced at once and nothing is due.
    assert_eq!(after["sync"]["state"], "synced", "{after}");
    let auto = invoke(&main, "auto_sync", json!({})).expect("auto sync");
    assert_eq!(auto, json!({ "synced": [], "skipped": null }));
    let after = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(after["sync"]["state"], "synced", "{after}");
    let auto = invoke(&main, "auto_sync", json!({})).expect("auto sync");
    assert_eq!(auto, json!({ "synced": [], "skipped": null }));

    // Invite Sam: confirm the account, then the invite (link + code), then the second time.
    let found = invoke(
        &main,
        "find_host_user",
        json!({ "bandId": band, "login": "sam" }),
    )
    .expect("find");
    assert_eq!(
        found,
        json!({ "found": true, "login": "sam", "fullName": "Sam Drums" })
    );
    let made = invoke(
        &main,
        "invite_member",
        json!({ "bandId": band, "displayName": "Synthetic Sam", "login": "sam" }),
    )
    .expect("invite");
    let link = made["link"].as_str().expect("link").to_owned();
    assert!(link.starts_with("centerstage:join?v=1&"), "{link}");
    assert!(made["code"].as_str().expect("code").len() == 11);
    assert_eq!(made["synced"], true);
    let members = invoke(&main, "member_list", json!({ "bandId": band })).expect("members");
    let sam = members
        .as_array()
        .expect("list")
        .iter()
        .find(|m| m["displayName"] == "Synthetic Sam")
        .expect("sam");
    assert_eq!(sam["hostAccounts"][0]["login"], "sam");
    let again = invoke(
        &main,
        "invite_again",
        json!({ "bandId": band, "memberId": sam["id"] }),
    )
    .expect("again");
    assert_eq!(again["code"], made["code"]);

    // Offline: "Sync now" reports the state, not an error; back online it is synced.
    mode(&root, "user=alex\nfail=offline\n");
    let st = invoke(&main, "sync_now", json!({ "bandId": band })).expect("sync");
    assert_eq!(st["state"], "offline", "{st}");
    mode(&root, "user=alex\n");
    let st = invoke(&main, "sync_now", json!({ "bandId": band })).expect("sync");
    assert_eq!(st["state"], "synced", "{st}");

    // Diagnostics: codes and names only, no token, no path.
    let diag = invoke(&main, "diagnostics", json!({}))
        .expect("diagnostics")
        .to_string();
    assert!(diag.contains("band-host.example") && diag.contains("cs-repo v1"));
    // The persisted status: the offline attempt was a failure, the next one a success.
    assert!(diag.contains("\"consecutiveFailures\":0"), "{diag}");
    assert!(!diag.contains("tok-"));
    assert!(!diag.contains(&*leader_dir.to_string_lossy().replace('\\', "\\\\")));

    // ---- member computer
    mode(&root, "user=sam\nsign_in_ms=0\n");
    let member_dir = tmp.path().join("member");
    let member = app(&member_dir, &root);
    let mw = window(&member);
    let message = format!(
        "Hi Sam, join us: {link} (code {})",
        made["code"].as_str().unwrap_or("")
    );
    let read = invoke(&mw, "read_invite", json!({ "text": message })).expect("read");
    assert_eq!(read["kind"], "link");
    assert_eq!(read["login"], "sam");
    assert_eq!(read["knownHost"], true);
    assert_eq!(read["old"], false);
    assert_eq!(read["accounts"], json!([]));
    // Joining needs the account first.
    let err = invoke(&mw, "join_band", json!({ "text": message, "userId": 2 }))
        .expect_err("not signed in");
    assert_eq!(err["code"], "sign_in_required");
    assert_eq!(err["details"]["host"], HOST);
    let sam_account = sign_in(&mw);
    assert_eq!(sam_account["login"], "sam");
    let joined = invoke(
        &mw,
        "join_band",
        json!({ "text": message, "userId": sam_account["userId"] }),
    )
    .expect("join");
    assert_eq!(joined["status"], "joined", "{joined}");
    assert_eq!(joined["bandId"], band);
    let bands = invoke(&mw, "list_bands", json!({})).expect("bands");
    assert_eq!(bands[0]["id"], band);
    let read = invoke(&mw, "read_invite", json!({ "text": link })).expect("read");
    assert_eq!(read["alreadyHere"], "linked");
    let st = invoke(&mw, "sync_now", json!({ "bandId": band })).expect("sync");
    assert_eq!(st["state"], "synced", "{st}");

    // Sign-out: sync needs a new sign-in; the band and its data stay.
    let out = invoke(
        &mw,
        "sign_out",
        json!({ "host": HOST, "userId": sam_account["userId"] }),
    )
    .expect("sign out");
    assert_eq!(out["bands"].as_array().map(Vec::len), Some(1));
    let s = invoke(&mw, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(s["sync"]["state"], "needs_attention");
    assert_eq!(s["sync"]["reason"], "sign_in_required");
    assert_eq!(
        invoke(&mw, "list_bands", json!({})).expect("bands")[0]["id"],
        band
    );
}

/// M4.5c: removing a member (host access + inactive), join with only the short code (looked
/// up among the account's band libraries).
#[test]
fn code_join_and_remove_member() {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = root_dir(&tmp.path().join("host"));
    mode(&root, "user=alex\nsign_in_ms=0\n");
    let leader_dir = tmp.path().join("leader");
    let band;
    let code;
    {
        let leader = app(&leader_dir, &root);
        let main = window(&leader);
        band = leader
            .state::<AppState>()
            .library()
            .expect("library")
            .import_repository(&fixture_small())
            .expect("import")
            .band
            .id
            .clone();
        let account = sign_in(&main);
        let shared = invoke(
            &main,
            "share_band",
            json!({ "bandId": band, "host": HOST, "userId": account["userId"] }),
        )
        .expect("share");
        assert_eq!(shared["status"], "linked");
        let made = invoke(
            &main,
            "invite_member",
            json!({ "bandId": band, "displayName": "Synthetic Kim", "login": "kim" }),
        )
        .expect("invite");
        code = made["code"].as_str().expect("code").to_owned();
        assert_eq!(made["synced"], true);

        // Remove Kim: access at the host goes, the member stays (inactive).
        let kim = invoke(&main, "member_list", json!({ "bandId": band }))
            .expect("members")
            .as_array()
            .expect("list")
            .iter()
            .find(|m| m["displayName"] == "Synthetic Kim")
            .cloned()
            .expect("kim");
        let err = invoke(
            &main,
            "remove_band_member",
            json!({ "bandId": band, "memberId": kim["id"], "revision": "stale" }),
        )
        .expect_err("stale");
        assert_eq!(err["code"], "stale_record");
        let removed = invoke(
            &main,
            "remove_band_member",
            json!({ "bandId": band, "memberId": kim["id"], "revision": kim["revision"] }),
        )
        .expect("remove");
        assert_eq!(removed["member"]["active"], false, "{removed}");
        assert_eq!(removed["synced"], true);
        let state = std::fs::read_to_string(root.join("fake-host.json")).expect("state");
        let state: Value = serde_json::from_str(&state).expect("json");
        assert_eq!(state["repos"][0]["collaborators"], json!([]), "{state}");
    }

    // ---- Sam's computer: the code alone
    mode(&root, "user=sam\nsign_in_ms=0\n");
    let member = app(&tmp.path().join("member"), &root);
    let mw = window(&member);
    let read = invoke(&mw, "read_invite", json!({ "text": code })).expect("read");
    assert_eq!(read, json!({ "kind": "code", "code": code }));
    let sam = sign_in(&mw);
    // Sam has no access yet: the code leads nowhere.
    let err = invoke(
        &mw,
        "find_invite_by_code",
        json!({ "text": code, "host": HOST, "userId": sam["userId"] }),
    )
    .expect_err("no access");
    assert_eq!(err["code"], "code_not_found");
    // Without a server to search, a code cannot be joined.
    let err = invoke(
        &mw,
        "join_band",
        json!({ "text": code, "userId": sam["userId"] }),
    )
    .expect_err("no host");
    assert_eq!(err["code"], "invalid_argument");
    // Given access at the host (as an invitation would): now the code finds the library.
    add_collaborator(&root, "sam");
    let found = invoke(
        &mw,
        "find_invite_by_code",
        json!({ "text": code, "host": HOST, "userId": sam["userId"] }),
    )
    .expect("found");
    assert_eq!(found["invite"]["kind"], "link", "{found}");
    assert_eq!(found["invite"]["bandLocal"], false);
    assert_eq!(found["invite"]["bandId"], band, "{found}");
    assert_eq!(found["invite"]["login"], "sam");
    let link = found["text"].as_str().expect("link").to_owned();
    assert!(link.starts_with("centerstage:join?v=1&"), "{link}");

    // Joining with the code (the server of the account to search with).
    let r = invoke(
        &mw,
        "join_band",
        json!({ "text": code, "userId": sam["userId"], "host": HOST, "member": "new" }),
    )
    .expect("join by code");
    assert_eq!(r["status"], "joined", "{r}");
    let s = invoke(&mw, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(s["remote"]["login"], "sam");
    let d = invoke(&mw, "discard_band_setup", json!({ "bandId": band })).expect("discard");
    assert_eq!(d["status"], "none");
}

/// Gives `login` access to every band library on the fake host (as an invitation would).
fn add_collaborator(root: &Path, login: &str) {
    let id = match login {
        "sam" => 2,
        "kim" => 3,
        _ => 1,
    };
    let path = root.join("fake-host.json");
    let mut state: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("state")).expect("json");
    for r in state["repos"].as_array_mut().expect("repos") {
        r["collaborators"]
            .as_array_mut()
            .expect("collaborators")
            .push(json!(id));
    }
    std::fs::write(&path, serde_json::to_vec(&state).expect("json")).expect("write");
}

/// The fake host folder (created by the app on first use; `mode.txt` may be written first).
fn root_dir(root: &Path) -> PathBuf {
    std::fs::create_dir_all(root).expect("root");
    root.to_path_buf()
}

#[test]
fn a_public_library_stops_the_share_and_cancel_keeps_the_band_local() {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = root_dir(&tmp.path().join("host"));
    mode(&root, "user=alex\nsign_in_ms=0\nfail=public\n");
    let a = app(&tmp.path().join("leader"), &root);
    let main = window(&a);
    let report = a
        .state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&fixture_small())
        .expect("import");
    let band = report.band.id.clone();
    let account = sign_in(&main);
    let err = invoke(
        &main,
        "share_band",
        json!({ "bandId": band, "host": HOST, "userId": account["userId"] }),
    )
    .expect_err("public");
    assert_eq!(err["code"], "not_private");
    let s = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(s["remote"], Value::Null);
    assert_eq!(s["setup"]["kind"], "share", "{s}");
    // Cancel: the band stays local; the library left on the host is named.
    // Discard (M4.5c): the same as cancelling an interrupted share.
    let c = invoke(&main, "discard_band_setup", json!({ "bandId": band })).expect("discard");
    assert_eq!(c["status"], "cancelled", "{c}");
    assert_eq!(c["kind"], "share");
    assert_eq!(c["resumable"], false);
    assert_eq!(c["hostName"], "band-host.example");
    let s = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(s["setup"], Value::Null);
    let c = invoke(&main, "cancel_band_setup", json!({ "bandId": band })).expect("cancel");
    assert_eq!(c["status"], "none");
    // Offline before the share: a stop message, nothing linked.
    mode(&root, "user=alex\nfail=offline\n");
    let err = invoke(
        &main,
        "share_band",
        json!({ "bandId": band, "host": HOST, "userId": account["userId"] }),
    )
    .expect_err("offline");
    assert_eq!(err["code"], "offline");
}

#[test]
fn sharing_inputs_are_validated_in_rust() {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = root_dir(&tmp.path().join("host"));
    mode(&root, "sign_in_ms=0\n");
    let a = app(&tmp.path().join("d"), &root);
    let main = window(&a);
    for (host, code) in [
        ("http://band-host.example", "invalid_address"),
        ("", "invalid_address"),
        ("https://user:pw@band-host.example", "invalid_address"),
        ("other.example", "not_a_host"),
    ] {
        let err = invoke(
            &main,
            "sign_in",
            json!({ "host": host, "clientId": null, "locale": "en" }),
        )
        .expect_err(host);
        assert_eq!(err["code"], code, "{host}");
    }
    assert!(
        invoke(
            &main,
            "sign_in",
            json!({ "host": HOST, "clientId": null, "locale": "xx" })
        )
        .is_err()
    );
    let err = invoke(
        &main,
        "sign_in_with_token",
        json!({ "host": HOST, "clientId": null, "token": "two words" }),
    )
    .expect_err("token");
    assert_eq!(err["code"], "invalid_token");
    let ok = invoke(
        &main,
        "sign_in_with_token",
        json!({ "host": HOST, "clientId": null, "token": "tok-3" }),
    )
    .expect("token sign-in");
    assert_eq!(ok["login"], "kim");
    assert_eq!(ok["kind"], "pat");
    // Host pages: only the two kinds, URL built in Rust; no free URL argument.
    for bad in [
        json!({ "target": { "page": "applications", "host": "http://x.example" } }),
        json!({ "target": { "page": "website", "url": "https://evil.example" } }),
        json!({ "target": { "page": "applications", "host": HOST, "url": "https://evil.example" } }),
        json!({ "url": "https://evil.example" }),
    ] {
        assert!(
            invoke(&main, "open_host_page", bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert!(
        invoke(
            &main,
            "open_host_page",
            json!({ "target": { "page": "applications", "host": HOST } })
        )
        .is_ok()
    );
    // Invitations: bounded and parsed all-or-nothing.
    let long = "x".repeat(5000);
    for (text, code) in [
        (long.as_str(), "invalid_invite"),
        ("hello", "invalid_invite"),
        ("centerstage:join?v=2&host=x", "invite_too_new"),
    ] {
        let err = invoke(&main, "read_invite", json!({ "text": text })).expect_err("bad");
        assert_eq!(err["code"], code);
    }
    let code = invoke(&main, "read_invite", json!({ "text": "abcde-fghjk" })).expect("code");
    assert_eq!(code, json!({ "kind": "code", "code": "ABCDE-FGHJK" }));
    let err = invoke(
        &main,
        "join_band",
        json!({ "text": "abcde-fghjk", "userId": 3 }),
    )
    .expect_err("code without a server");
    assert_eq!(err["code"], "invalid_argument");
    // A code is looked up only with a signed-in account (and a link is not a code).
    let err = invoke(
        &main,
        "find_invite_by_code",
        json!({ "text": "abcde-fghjk", "host": HOST, "userId": 99 }),
    )
    .expect_err("not signed in");
    assert_eq!(err["code"], "sign_in_required");
    let err = invoke(
        &main,
        "find_invite_by_code",
        json!({ "text": "abcde-fghjk", "host": "http://band-host.example", "userId": 3 }),
    )
    .expect_err("address");
    assert_eq!(err["code"], "invalid_address");
    let err = invoke(
        &main,
        "remove_band_member",
        json!({ "bandId": "../x", "memberId": "m", "revision": "r" }),
    )
    .expect_err("id");
    assert_eq!(err["code"], "invalid_argument");
    // IDs are checked before anything is read.
    let err = invoke(&main, "band_sharing", json!({ "bandId": "../x" })).expect_err("id");
    assert_eq!(err["code"], "invalid_argument");
    assert!(invoke(&main, "sync_now", json!({ "bandId": 7 })).is_err());
}

#[test]
fn review_commands_validate_their_input_and_report_nothing_to_review() {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = tmp.path().join("host");
    mode(&root_dir(&root), "user=alex\nsign_in_ms=0\n");
    let a = app(&tmp.path().join("data"), &root);
    let main = window(&a);
    let band = a
        .state::<AppState>()
        .library()
        .expect("library")
        .import_repository(&fixture_small())
        .expect("import")
        .band
        .id;
    let item = "a".repeat(64);

    // Nothing waits: empty list, zero counts, a status without review.
    let list = invoke(&main, "review_items", json!({ "bandId": band })).expect("items");
    assert_eq!(list["versions"], json!([]));
    assert_eq!(list["removals"], Value::Null);
    let counts = invoke(&main, "review_counts", json!({ "bandId": band })).expect("counts");
    assert_eq!(counts["recordsWithVersions"], 0);
    assert_eq!(counts["removalsWaiting"], false);
    let sharing = invoke(&main, "band_sharing", json!({ "bandId": band })).expect("sharing");
    assert_eq!(sharing["sync"]["review"]["recordsWithVersions"], 0);

    // An item that is gone (or resolved before) changes nothing and says so.
    let done = invoke(
        &main,
        "resolve_versions",
        json!({ "bandId": band, "itemId": item, "choice": "keep_mine" }),
    )
    .expect("resolve");
    assert_eq!(done["alreadyResolved"], true, "{done}");
    // A removal stop that does not exist: `false`.
    let none = invoke(
        &main,
        "resolve_removals",
        json!({ "bandId": band, "reviewId": "abc123", "choice": "accept" }),
    )
    .expect("resolve removals");
    assert_eq!(none, json!(false));

    // Input is checked before anything is read or written.
    for (cmd, args) in [
        ("review_items", json!({ "bandId": "../x" })),
        ("review_counts", json!({ "bandId": "../x" })),
        (
            "resolve_versions",
            json!({ "bandId": band, "itemId": "xyz", "choice": "keep_mine" }),
        ),
        (
            "resolve_versions",
            json!({ "bandId": band, "itemId": item, "choice": "keep_both", "copyName": "a".repeat(201) }),
        ),
        (
            "resolve_versions",
            json!({ "bandId": band, "itemId": item, "choice": "keep_both", "copyName": "a\nb" }),
        ),
        (
            "resolve_removals",
            json!({ "bandId": band, "reviewId": "../x", "choice": "accept" }),
        ),
        (
            "resolve_removals",
            json!({ "bandId": band, "reviewId": "", "choice": "accept" }),
        ),
    ] {
        let err = invoke(&main, cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "invalid_argument", "{cmd}: {err}");
    }
    // An unknown choice is refused by the argument decoding.
    assert!(
        invoke(
            &main,
            "resolve_versions",
            json!({ "bandId": band, "itemId": item, "choice": "delete_all" })
        )
        .is_err()
    );
    assert!(
        invoke(
            &main,
            "resolve_removals",
            json!({ "bandId": band, "reviewId": "abc", "choice": "merge" })
        )
        .is_err()
    );
}
