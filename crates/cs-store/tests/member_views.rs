//! Schema v6 (M3.9a): personal content drafts and the teleprompter's personal layer are
//! device-local, band-scoped, never part of the library, and never discarded by library
//! changes.

mod common;

use common::{Ids, hash, library, normalized, save, temp_store};
use cs_domain::personal::{PersonalBody, PersonalContent};
use cs_store::{FitStatus, LocalPersonalLayer, PersonalDraft, RecordType, StoreError};

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

#[test]
fn personal_drafts_are_device_local_and_survive_library_changes() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;

    // Content 102 shows PDF 'a'; its draft keeps showing it.
    let original: PersonalContent = lib
        .personal_contents
        .iter()
        .find(|c| matches!(c.body, PersonalBody::PdfView(_)))
        .expect("pdf item")
        .clone();
    let draft = PersonalDraft {
        content: original.clone(),
        base_revision: Some("rev".into()),
        fit_status: FitStatus::DoesntFit,
    };
    let d = draft.clone();
    let saved_at = store
        .write(move |w| w.save_personal_draft(band, &d))
        .expect("save");
    assert!(saved_at > 0);
    assert_eq!(
        store.read(|r| r.load_library(band)).expect("load"),
        normalized(lib.clone()),
        "library unchanged"
    );
    let got = store
        .read(|r| r.get_personal_draft(band, original.id))
        .expect("read")
        .expect("draft");
    assert_eq!(got.draft, draft);
    assert_eq!(got.updated_at_ms, saved_at);

    // Another band sees nothing; a record of another band is refused.
    let other = Ids::new(2, 0x2000).band;
    assert!(
        store
            .read(|r| r.list_personal_drafts(other))
            .expect("list")
            .is_empty()
    );
    let d = draft.clone();
    assert!(matches!(
        store.write(move |w| w.save_personal_draft(other, &d)),
        Err(StoreError::BandMismatch { .. })
    ));

    // The draft blocks removing the PDF's asset record and the band, named as a dependent.
    let a = hash('a');
    let err = store
        .write(move |w| {
            w.delete_personal_content(band, original.id)?;
            w.delete_asset(band, &a)
        })
        .expect_err("still used by the draft");
    let StoreError::StillReferenced { dependents, .. } = err else {
        panic!("{err:?}")
    };
    assert!(
        dependents
            .iter()
            .any(|d| d.kind == RecordType::PersonalDraft && d.id == original.id.to_string())
    );

    // Deleting the library item keeps the draft (never lose edits).
    store
        .write(move |w| w.delete_personal_content(band, original.id))
        .expect("delete item");
    assert_eq!(
        store
            .read(|r| r.list_personal_drafts(band))
            .expect("list")
            .len(),
        1
    );
    store
        .write(move |w| w.delete_personal_draft(band, original.id))
        .expect("delete draft");
    assert!(matches!(
        store.write(move |w| w.delete_personal_draft(band, original.id)),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn the_personal_layer_is_one_row_per_band_replaced_and_removed() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;
    let layer = LocalPersonalLayer {
        snapshot_id: hex('a'),
        layer_id: hex('b'),
        member_id: lib.members[0].id,
        member_name: "Member".into(),
        bytes: b"{}".to_vec(),
    };
    let l = layer.clone();
    store
        .write(move |w| w.set_local_personal_layer(band, Some(&l)))
        .expect("store");
    assert_eq!(
        store
            .read(|r| r.load_local_personal_layer(band))
            .expect("load"),
        Some(layer.clone())
    );
    let replaced = LocalPersonalLayer {
        layer_id: hex('c'),
        ..layer.clone()
    };
    let l = replaced.clone();
    store
        .write(move |w| w.set_local_personal_layer(band, Some(&l)))
        .expect("replace");
    assert_eq!(
        store
            .read(|r| r.load_local_personal_layer(band))
            .expect("load"),
        Some(replaced)
    );
    let other = Ids::new(2, 0x2000).band;
    assert_eq!(
        store
            .read(|r| r.load_local_personal_layer(other))
            .expect("load"),
        None
    );
    // Malformed IDs and empty bytes are refused.
    for bad in [
        LocalPersonalLayer {
            layer_id: "B".repeat(64),
            ..layer.clone()
        },
        LocalPersonalLayer {
            bytes: Vec::new(),
            ..layer.clone()
        },
    ] {
        assert!(
            store
                .write(move |w| w.set_local_personal_layer(band, Some(&bad)))
                .is_err()
        );
    }
    store
        .write(move |w| w.set_local_personal_layer(band, None))
        .expect("remove");
    assert_eq!(
        store
            .read(|r| r.load_local_personal_layer(band))
            .expect("load"),
        None
    );
    assert_eq!(
        store.read(|r| r.load_library(band)).expect("load"),
        normalized(lib)
    );
}
