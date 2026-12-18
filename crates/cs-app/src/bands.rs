//! Creating and renaming a band in the app (M3.3h). Local only: sharing the band with other
//! members (band repository, hosting, invites, accounts) is M4 (backlog 4.0).
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::create_band`] | new band: new [`BandId`], name, locale, key notation, the default voice palette |
//! | [`Library::rename_band`] | the band name (a band settings edit with revision check) |
//!
//! # Rules
//!
//! - **Validation** through `cs-domain` (`Band::validate`): the name is trimmed and must not be
//!   blank ([`LibraryError::Invalid`], field `name`, code `empty`). Nothing is written then.
//! - **Defaults:** voice palette = [`default_voice_palette`] (the legacy MK1.5 colours with
//!   neutral names `Voice 1` …, the palette of `BandSettings::default` and the fixtures); key
//!   notation `english` unless given; the locale is required (the UI passes its language).
//! - **No member is created.** The domain has no "at least one member" invariant
//!   (`Library::validate` and `cs-store` accept a band without members); members, roles and
//!   the device's band account come with sharing in M4 (ADR-0014).
//! - **Band names need not be unique.** A band is identified by its ID; a band imported later
//!   with the same name is a separate band (nothing is merged by name).
//! - **Journal** (ADR-0017): creating a band writes the band record, an outbox row
//!   (`band`/`upsert`, so the M4 export finds it) and an undo entry `create_band`, in one
//!   transaction. A rename is an `update_band_settings` entry like the other band settings.
//! - **Undo of `create_band`** removes the band again, but only while it is still empty and
//!   untouched: the band record unchanged since the creation, no songs, arrangements, pages,
//!   sets, shows, assets, members, personal content or page drafts, no other undo or trash
//!   entry, no band account and no live session on this device. Otherwise
//!   [`LibraryError::UndoNotPossible`]. The band's outbox rows go with it (it was never
//!   exported). **Refused once sharing started** (ADR-0017 open point 3, ADR-0019 §4.2): a
//!   setup row or a linked band library on this device → [`LibraryError::UndoShared`] (code
//!   `undo_not_possible`, [`LibraryError::reason`] `shared`).
//! - Deleting a band is not offered (out of scope of M3.3h).

use cs_domain::band::{Band, BandSettings, Locale, default_voice_palette};
use cs_domain::id::BandId;
use cs_domain::key::KeyNotation;
use cs_store::{StoreError, Writer};
use serde::{Deserialize, Serialize};

use crate::edit::{
    BandSettingsDetail, Checked, EditAction, Edited, FieldError, RecordSet, Subject, UndoEntry,
    band_settings_detail, check_revision, commit_edit, edit_error, field_error, load_band,
    subject_text,
};
use crate::library::{Library, LibraryError};

/// Input of [`Library::create_band`] (JSON, camelCase).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewBand {
    /// Band name; trimmed, must not be blank.
    pub name: String,
    /// Default UI language for the band's devices (`en`, `de`, `fr`, `it`, `es`).
    pub locale: Locale,
    /// `english` (default) or `german` (ADR-0018).
    #[serde(default)]
    pub key_notation: KeyNotation,
}

/// Field errors of a band name: the domain rules for `band.name`, reported as field `name`.
fn name_errors(band: &Band) -> Vec<FieldError> {
    match band.validate() {
        Ok(()) => Vec::new(),
        Err(errs) => errs
            .iter()
            .filter(|e| e.path == "band.name")
            .map(field_error)
            .collect(),
    }
}

impl Library {
    /// Creates a new, empty band (new ID, the default voice palette, see [`crate::bands`]).
    /// Returns its settings with the revision for later band edits and the undo entry
    /// `create_band`.
    pub fn create_band(&self, input: &NewBand) -> Result<Edited<BandSettingsDetail>, LibraryError> {
        let band = Band {
            id: BandId::new_v7(),
            name: input.name.trim().to_owned(),
            settings: BandSettings {
                voice_palette: default_voice_palette(),
                locale: input.locale,
                key_notation: input.key_notation,
            },
        };
        let errors = name_errors(&band);
        if !errors.is_empty() {
            return Err(LibraryError::Invalid(errors));
        }
        // The rest of the palette is the fixed default and valid; check the whole record.
        if let Err(errs) = band.validate() {
            return Err(LibraryError::Invalid(
                errs.iter().map(field_error).collect(),
            ));
        }
        let id = band.id;
        self.store
            .write(move |w| {
                if w.get_band(id)?.is_some() {
                    return Ok(Err(LibraryError::Failed(format!(
                        "a band with the new ID {id} already exists"
                    ))));
                }
                let undo = commit_edit(
                    w,
                    id,
                    EditAction::CreateBand,
                    &Subject::band(&band),
                    RecordSet::default(),
                    RecordSet::bands(vec![band.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: band_settings_detail(&band)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Renames `band` to `name` (trimmed, not blank) if the band record's current revision is
    /// `expected_revision` ([`LibraryError::StaleRecord`] otherwise). A band settings edit
    /// (outbox row, undo entry `update_band_settings`); the same name → no undo entry.
    pub fn rename_band(
        &self,
        band: BandId,
        expected_revision: &str,
        name: &str,
    ) -> Result<Edited<BandSettingsDetail>, LibraryError> {
        let expected = expected_revision.to_owned();
        let name = name.trim().to_owned();
        self.store
            .write(move |w| {
                let current = match load_band(w, band)? {
                    Ok(b) => b,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "band")? {
                    return Ok(Err(e));
                }
                let mut updated = current.clone();
                updated.name = name;
                let errors = name_errors(&updated);
                if !errors.is_empty() {
                    return Ok(Err(LibraryError::Invalid(errors)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateBandSettings,
                    &Subject::band(&updated),
                    RecordSet::bands(vec![current]),
                    RecordSet::bands(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: band_settings_detail(&updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }
}

/// Undoes `create_band` entry `entry` (`after` = the band as created): deletes the band, its
/// undo entry and its outbox rows, only while the band is still empty and untouched (see the
/// module rules). Refusals are returned before anything is written.
pub(crate) fn undo_create_band(
    w: &Writer<'_>,
    band: BandId,
    entry: i64,
    view: &UndoEntry,
    after: &RecordSet,
) -> cs_store::Result<Checked<UndoEntry>> {
    let refuse = |why: String| Ok(Err(LibraryError::UndoNotPossible(why)));
    let subject = subject_text(view);
    // ADR-0017 open point 3 (decided in ADR-0019 §4.2): never once sharing started or the
    // band is linked to a band library (setup row or remote on this device).
    if is_shared(w, band)? {
        return Ok(Err(LibraryError::UndoShared(format!(
            "{subject} is shared with the band (or sharing has started); it cannot be removed \
             by undo"
        ))));
    }
    if w.get_band(band)?.as_ref() != after.bands.first() {
        return refuse(format!(
            "{subject} was changed after it was created; undo the later steps first"
        ));
    }
    if w.list_undo(band, false, 2)?.iter().any(|e| e.seq != entry) {
        return refuse(format!(
            "{subject} has later steps or items in its trash; it can only be removed while \
             nothing else was done in it"
        ));
    }
    let counts = w.count_records(band)?.ok_or_else(|| {
        StoreError::NotFound(cs_store::RecordRef::new(cs_store::RecordType::Band, band))
    })?;
    let has_data = counts.songs
        + counts.arrangements
        + counts.pages
        + counts.sets
        + counts.shows
        + counts.assets
        > 0
        || !w.list_members(band)?.is_empty()
        || !w.list_page_drafts(band)?.is_empty();
    if has_data {
        return refuse(format!(
            "{subject} is not empty any more; only an empty band can be removed"
        ));
    }
    if w.get_band_account(band)?.is_some() || w.load_live_state(band)?.is_some() {
        return refuse(format!(
            "{subject} is in use on this device; it cannot be removed"
        ));
    }
    // From here on every failure is a `StoreError` (rolled back). `delete_band` checks the
    // band data once more and refuses to cascade.
    w.remove_undo(band, entry)?;
    w.clear_pending_changes(band, i64::MAX)?;
    w.delete_band(band)?;
    Ok(Ok(view.clone()))
}

/// Whether `band` has a setup row or a linked remote (ADR-0017 open point 3: undo of
/// `create_band` is refused then). Read from the store, so it holds without the `host`
/// feature too.
fn is_shared(w: &Writer<'_>, band: BandId) -> cs_store::Result<bool> {
    Ok(w.get_band_setup(band)?.is_some() || w.get_band_remote(band)?.is_some())
}
