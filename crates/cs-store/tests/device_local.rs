//! Device-local data (band accounts, page drafts) stays out of the band library.

mod common;

use common::{Ids, id, library, normalized, save, temp_store};
use cs_domain::id::{ArrangementId, PageId};
use cs_store::{BandAccount, DataSource, DraftPosition, FitStatus, PageDraft, StoreError};

fn account(ids: &Ids, name: &str, last_opened: Option<i64>) -> BandAccount {
    BandAccount {
        band_id: ids.band,
        member_id: ids.n(5),
        display_name: name.into(),
        data_source: DataSource::GitRemote,
        credential_ref: Some("centerstage/test-keystore-entry".into()),
        last_opened_ms: last_opened,
    }
}

#[test]
fn drafts_and_accounts_are_not_part_of_the_library() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;

    // Draft of an existing page (does not fit) and of a new imported page not in the library.
    let mut edited = lib.pages[0].clone();
    edited.style.font_size_px = 400;
    let existing = PageDraft {
        page: edited,
        base_revision: Some("rev-1".into()),
        fit_status: FitStatus::DoesntFit,
    };
    let new_page_id: PageId = id(0x1f00);
    let new_page = PageDraft {
        page: cs_domain::page::Page {
            id: new_page_id,
            ..lib.pages[2].clone()
        },
        base_revision: None,
        fit_status: FitStatus::Fits,
    };
    let acc = account(&ids, "Member Five", Some(1_000));
    let (d1, d2, a1) = (existing.clone(), new_page.clone(), acc.clone());
    store
        .write(move |w| {
            w.save_page_draft(band, &d1)?;
            w.save_page_draft(band, &d2)?;
            w.upsert_band_account(&a1)
        })
        .expect("save device-local data");

    let loaded = store.read(|r| r.load_library(band)).expect("load");
    assert_eq!(loaded, normalized(lib.clone()), "library unchanged");
    assert!(loaded.pages.iter().all(|p| p.id != new_page_id));

    store
        .read(|r| {
            let drafts = r.list_page_drafts(band)?;
            assert_eq!(drafts.len(), 2);
            let got = r.get_page_draft(band, existing.page.id)?.expect("draft");
            assert_eq!(got.draft, existing);
            assert!(got.updated_at_ms > 0);
            assert_eq!(
                r.get_page_draft(band, new_page_id)?.expect("new").draft,
                new_page
            );
            assert_eq!(r.get_band_account(band)?, Some(acc.clone()));
            Ok(())
        })
        .expect("read device-local");

    // Deleting the library page keeps its draft (never lose edits).
    let pid = existing.page.id;
    store
        .write(move |w| w.delete_page(band, pid))
        .expect("delete page");
    assert!(
        store
            .read(|r| r.get_page_draft(band, pid))
            .expect("read")
            .is_some()
    );
    // But an arrangement with drafts cannot be deleted silently.
    let arr: ArrangementId = ids.n(20);
    match store.write(move |w| w.delete_arrangement(band, arr)) {
        Err(StoreError::StillReferenced { dependents, .. }) => {
            assert!(
                dependents
                    .iter()
                    .any(|d| d.kind == cs_store::RecordType::PageDraft)
            );
        }
        other => panic!("unexpected {other:?}"),
    }
    store
        .write(move |w| {
            w.delete_page_draft(band, pid)?;
            w.delete_page_draft(band, new_page_id)
        })
        .expect("delete drafts");
    assert!(
        store
            .read(|r| r.list_page_drafts(band))
            .expect("read")
            .is_empty()
    );
}

#[test]
fn band_accounts_are_device_wide_and_ordered_by_last_opened() {
    let (_dir, store) = temp_store();
    let a = Ids::new(1, 0x1000);
    let b = Ids::new(2, 0x2000);
    let c = Ids::new(3, 0x3000);
    // Accounts may exist before any band data was fetched (no band rows here).
    let (aa, ab, ac) = (
        account(&a, "In band A", Some(10)),
        BandAccount {
            data_source: DataSource::StageServer,
            credential_ref: None,
            ..account(&b, "In band B", Some(20))
        },
        account(&c, "In band C", None),
    );
    let (x, y, z) = (aa.clone(), ab.clone(), ac.clone());
    store
        .write(move |w| {
            w.upsert_band_account(&x)?;
            w.upsert_band_account(&y)?;
            w.upsert_band_account(&z)
        })
        .expect("accounts");
    let list = store.read(|r| r.list_band_accounts()).expect("list");
    assert_eq!(list, vec![ab, aa, ac]);
    assert!(store.read(|r| r.list_bands()).expect("bands").is_empty());

    let bad = BandAccount {
        display_name: " ".into(),
        credential_ref: Some(String::new()),
        ..account(&a, "x", None)
    };
    match store.write(move |w| w.upsert_band_account(&bad)) {
        Err(StoreError::Validation(errs)) => assert_eq!(errs.len(), 2),
        other => panic!("unexpected {other:?}"),
    }
    let band = a.band;
    store
        .write(move |w| w.delete_band_account(band))
        .expect("delete");
    assert!(matches!(
        store.write(move |w| w.delete_band_account(band)),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn drafts_are_band_scoped() {
    let (_dir, store) = temp_store();
    let a = Ids::new(1, 0x1000);
    let b = Ids::new(2, 0x1000); // same page IDs in both bands
    let draft_a = PageDraft {
        page: library(&a).pages[0].clone(),
        base_revision: None,
        fit_status: FitStatus::Fits,
    };
    let draft_b = PageDraft {
        page: library(&b).pages[0].clone(),
        base_revision: Some("b".into()),
        fit_status: FitStatus::DoesntFit,
    };
    let (ba, bb) = (a.band, b.band);
    let (da, db) = (draft_a.clone(), draft_b.clone());
    store
        .write(move |w| {
            w.save_page_draft(ba, &da)?;
            w.save_page_draft(bb, &db)
        })
        .expect("drafts");
    let wrong = draft_a.clone();
    assert!(matches!(
        store.write(move |w| w.save_page_draft(bb, &wrong)),
        Err(StoreError::BandMismatch { .. })
    ));
    let pid = draft_a.page.id;
    store
        .write(move |w| w.delete_page_draft(ba, pid))
        .expect("delete A's draft");
    store
        .read(|r| {
            assert!(r.get_page_draft(ba, pid)?.is_none());
            assert_eq!(r.get_page_draft(bb, pid)?.map(|d| d.draft), Some(draft_b));
            Ok(())
        })
        .expect("read");
}

#[test]
fn draft_position_is_set_kept_by_autosave_and_cleared() {
    let (_dir, store) = temp_store();
    let ids = Ids::new(1, 0x1000);
    let lib = library(&ids);
    save(&store, &lib);
    let band = ids.band;
    let page_id: PageId = id(0x1f10);
    let draft = PageDraft {
        page: cs_domain::page::Page {
            id: page_id,
            ..lib.pages[0].clone()
        },
        base_revision: None,
        fit_status: FitStatus::DoesntFit,
    };
    let position = DraftPosition {
        after: Some(lib.pages[0].id),
        before: Some(lib.pages[1].id),
    };
    let (d, p) = (draft.clone(), position.clone());
    store
        .write(move |w| {
            w.save_page_draft(band, &d)?;
            w.set_page_draft_position(band, page_id, Some(&p))?;
            // Autosave keeps the position.
            w.save_page_draft(band, &d)
        })
        .expect("save");
    let get = |store: &cs_store::Store| {
        store
            .read(move |r| r.get_page_draft(band, page_id))
            .expect("read")
            .expect("draft")
    };
    assert_eq!(get(&store).position, Some(position));
    assert_eq!(
        store
            .read(|r| r.list_page_drafts(band))
            .expect("list")
            .iter()
            .filter(|d| d.position.is_some())
            .count(),
        1
    );
    store
        .write(move |w| w.set_page_draft_position(band, page_id, None))
        .expect("clear");
    assert_eq!(get(&store).position, None);
    // No draft: refused.
    let missing: PageId = id(0x1f11);
    let err = store
        .write(move |w| w.set_page_draft_position(band, missing, None))
        .expect_err("no draft");
    assert!(matches!(err, StoreError::NotFound(_)), "{err}");
}
