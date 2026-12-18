//! Schema v7 (M4.4): member host accounts (band data) and the device-local band setup and
//! band remote rows.

mod common;

use common::{Ids, library, normalized, save, temp_store};
use cs_domain::band::HostAccount;
use cs_store::SetupKind;

#[test]
fn member_host_accounts_are_stored_with_the_member() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let mut lib = library(&ids);
    lib.members[0].host_accounts = vec![HostAccount {
        host: "https://git.example.org".into(),
        user_id: 42,
        login: "bob".into(),
    }];
    save(&store, &lib);
    let band = ids.band;
    let loaded = store.read(|r| r.load_library(band)).expect("load");
    assert_eq!(loaded, normalized(lib.clone()));
    assert_eq!(loaded.members[0].host_accounts[0].user_id, 42);

    // Removing the accounts again stores NULL and reads back as empty.
    let mut m = lib.members[0].clone();
    m.host_accounts.clear();
    let m2 = m.clone();
    store
        .write(move |w| w.upsert_member(band, &m2))
        .expect("update");
    let got = store
        .read(|r| r.get_member(band, m.id))
        .expect("get")
        .expect("member");
    assert_eq!(got, m);
}

#[test]
fn setup_and_remote_rows_are_device_local() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;
    store
        .write(move |w| {
            w.put_band_setup(band, SetupKind::Share, r#"{"step":"signed_in"}"#)?;
            w.put_band_remote(band, r#"{"host":"https://git.example.org"}"#)
        })
        .expect("write");
    let row = store
        .read(|r| r.get_band_setup(band))
        .expect("read")
        .expect("row");
    assert_eq!(row.kind, SetupKind::Share);
    assert_eq!(row.state, r#"{"step":"signed_in"}"#);
    let started = row.started_at_ms;

    store
        .write(move |w| w.put_band_setup(band, SetupKind::Share, r#"{"step":"created"}"#))
        .expect("update");
    let row = store
        .read(|r| r.get_band_setup(band))
        .expect("read")
        .expect("row");
    assert_eq!(row.started_at_ms, started, "start time kept");
    assert_eq!(store.read(|r| r.list_band_setups()).expect("list").len(), 1);

    // Not band data, and not JSON is refused.
    assert_eq!(
        store.read(|r| r.load_library(band)).expect("load"),
        normalized(lib)
    );
    assert!(
        store
            .write(move |w| w.put_band_setup(band, SetupKind::Join, "not json"))
            .is_err()
    );

    assert!(
        store
            .write(move |w| w.delete_band_setup(band))
            .expect("del")
    );
    assert!(
        !store
            .write(move |w| w.delete_band_setup(band))
            .expect("del")
    );
    assert!(
        store
            .read(|r| r.get_band_remote(band))
            .expect("read")
            .is_some()
    );
    assert!(
        store
            .write(move |w| w.delete_band_remote(band))
            .expect("del")
    );
    assert!(
        store
            .read(|r| r.get_band_remote(band))
            .expect("read")
            .is_none()
    );
}
