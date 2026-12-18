//! Band members in the library (M3.9a, member views; ADR-0007, ADR-0014).
//!
//! Until band accounts exist on the device (M4) the desktop user picks the member they edit
//! for ("Edit for: <member>"); members are ordinary band records (`member/1`) edited through
//! the journal like songs.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::member_list`] | every member with revision and personal content counts |
//! | [`Library::create_member`] | new member (display name, instruments, role, active) |
//! | [`Library::update_member`] | rename, instruments, role, `active` |
//! | [`Library::member_usage`] | what deleting a member takes with it and what blocks it |
//! | [`Library::delete_member`] | member + all their personal content → trash (one undoable step) |
//!
//! # Rules
//!
//! - **Journal** like every edit ([`crate::edit`]): one transaction with the `member` (and
//!   `personal_content`) outbox rows and an undo entry; `stale_record` on a revision mismatch;
//!   no change → `undo: null`.
//! - **Deleting a member never loses their content silently:** the member and every personal
//!   content item of theirs go to the **trash in one step** (undo action `delete_member`,
//!   restorable while the IDs are free and the arrangements are there; removed for good only by
//!   [`Library::purge_deleted`]). [`Library::member_usage`] counts what goes with it for the
//!   confirmation. Refused (`in_use`) while a local personal content draft of the member exists
//!   (finish or discard it first) or while the member is this device's band account.
//! - **Leaving the band is not deleting** (domain model): `active: false` keeps the member and
//!   their content; inactive members are listed too (the UI may sort or filter them).
//! - **Names need not be unique** (members are identified by ID); the display name is trimmed
//!   and must not be blank; instruments are trimmed, blank entries are refused.

use cs_domain::band::{BandMember, HostAccount, MemberRole};
use cs_domain::id::{BandId, MemberId};
use cs_domain::personal::PersonalContent;
use cs_store::Reader;
use serde::{Deserialize, Serialize};

use crate::edit::{
    Checked, EditAction, Edited, FieldError, RecordSet, Subject, UndoEntry, Usage, check_revision,
    commit_edit, edit_error, field_error, in_use, nothing_written, read_error, revision,
};
use crate::library::{Library, LibraryError};

/// Member data from the member form (create and update). JSON `{ displayName, instruments?,
/// role?, active? }`; unknown fields are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberInput {
    pub display_name: String,
    /// Free text per entry ("Bass", "Vocals"); trimmed, blank entries refused.
    #[serde(default)]
    pub instruments: Vec<String>,
    /// `admin`, `editor` or `member` (default).
    #[serde(default = "default_role")]
    pub role: MemberRole,
    /// `false` = left the band (kept with their content). Default `true`.
    #[serde(default = "default_active")]
    pub active: bool,
}

fn default_role() -> MemberRole {
    MemberRole::Member
}

fn default_active() -> bool {
    true
}

/// One member in [`Library::member_list`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberSummary {
    pub id: String,
    /// Pass to [`Library::update_member`] / [`Library::delete_member`].
    pub revision: String,
    pub display_name: String,
    pub instruments: Vec<String>,
    pub role: MemberRole,
    pub active: bool,
    /// Personal content items of the member (all arrangements, unreferenced included).
    pub personal_contents: usize,
    /// Of those: page-scoped items whose page is no longer in their arrangement (ADR-0007).
    pub unreferenced: usize,
    /// Local personal content drafts of the member (unsaved work).
    pub drafts: usize,
    /// This device's band account is this member (M4; always `false` before).
    pub device_account: bool,
    /// The member's Git host accounts (M4.4, ADR-0019 §3.4; visible to all band members).
    /// Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub host_accounts: Vec<HostAccount>,
}

impl Library {
    /// The members of `band`, by display name (case-insensitive), then ID.
    pub fn member_list(&self, band: BandId) -> Result<Vec<MemberSummary>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let mut out = Vec::new();
                for m in r.list_members(band)? {
                    out.push(member_summary(r, band, &m)?);
                }
                out.sort_by(|a, b| {
                    (a.display_name.to_lowercase(), &a.id)
                        .cmp(&(b.display_name.to_lowercase(), &b.id))
                });
                Ok(Ok(out))
            })
            .map_err(read_error)?
    }

    /// Adds a member (undo action `create_member`).
    pub fn create_member(
        &self,
        band: BandId,
        input: &MemberInput,
    ) -> Result<Edited<MemberSummary>, LibraryError> {
        let member = build_member(MemberId::new_v7(), band, input)?;
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreateMember,
                    &Subject::member(&member),
                    RecordSet::default(),
                    RecordSet::members(vec![member.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: member_summary(w, band, &member)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Replaces name, instruments, role and `active` of `member` if its current revision is
    /// `expected_revision` (`stale_record` otherwise). No change → no undo entry.
    pub fn update_member(
        &self,
        band: BandId,
        member: MemberId,
        expected_revision: &str,
        input: &MemberInput,
    ) -> Result<Edited<MemberSummary>, LibraryError> {
        let mut updated = build_member(member, band, input)?;
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_member(w, band, member)? {
                    Ok(m) => m,
                    Err(e) => return Ok(Err(e)),
                };
                // The form does not edit host accounts (M4.4): keep them.
                updated.host_accounts.clone_from(&current.host_accounts);
                if let Err(e) = check_revision(&current, &expected, "member")? {
                    return Ok(Err(e));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateMember,
                    &Subject::member(&updated),
                    RecordSet::members(vec![current]),
                    RecordSet::members(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: member_summary(w, band, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// What deleting `member` would take to the trash (`personalContents`) and what blocks it
    /// (`personalDrafts`, `deviceAccount`). Other [`Usage`] fields are 0/empty.
    pub fn member_usage(&self, band: BandId, member: MemberId) -> Result<Usage, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_member(r, band, member)? {
                    Ok(m) => m,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(member_usage(r, band, &current)?.0))
            })
            .map_err(read_error)?
    }

    /// Moves `member` and all their personal content to the trash (one undo entry
    /// `delete_member`; restore with [`Library::undo`]). Refused with
    /// [`LibraryError::InUse`] while a personal content draft of the member exists or the
    /// member is this device's band account; [`LibraryError::StaleRecord`] if the member
    /// changed since `expected_revision`.
    pub fn delete_member(
        &self,
        band: BandId,
        member: MemberId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_member(w, band, member)? {
                    Ok(m) => m,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "member")? {
                    return Ok(Err(e));
                }
                let (usage, contents) = member_usage(w, band, &current)?;
                if usage.blocks_delete() {
                    return Ok(Err(in_use(
                        &format!("the member \"{}\"", current.display_name),
                        usage,
                    )));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeleteMember,
                    &Subject::member(&current),
                    RecordSet {
                        members: vec![current],
                        personal_contents: contents,
                        ..RecordSet::default()
                    },
                    RecordSet::default(),
                )?;
                Ok(undo.ok_or_else(nothing_written))
            })
            .map_err(edit_error)?
    }
}

/// A member of `band` (`unknown_band` / `not_found`).
pub(crate) fn load_member(
    r: &Reader<'_>,
    band: BandId,
    member: MemberId,
) -> cs_store::Result<Checked<BandMember>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_member(band, member)?
        .ok_or_else(|| LibraryError::NotFound(format!("member {member} is not in this band"))))
}

fn build_member(
    id: MemberId,
    band: BandId,
    input: &MemberInput,
) -> Result<BandMember, LibraryError> {
    let mut errors: Vec<FieldError> = Vec::new();
    let mut instruments = Vec::with_capacity(input.instruments.len());
    for (i, text) in input.instruments.iter().enumerate() {
        let t = text.trim();
        if t.is_empty() {
            errors.push(FieldError {
                field: format!("instruments[{i}]"),
                code: "empty",
                problem: "an instrument must not be blank".into(),
            });
        } else {
            instruments.push(t.to_owned());
        }
    }
    let member = BandMember {
        id,
        band_id: band,
        display_name: input.display_name.trim().to_owned(),
        instruments,
        role: input.role,
        active: input.active,
        host_accounts: Vec::new(),
    };
    if let Err(errs) = member.validate() {
        errors.extend(errs.iter().map(field_error));
    }
    if errors.is_empty() {
        Ok(member)
    } else {
        Err(LibraryError::Invalid(errors))
    }
}

/// The usage of `member` for a delete and their personal content (all of it).
fn member_usage(
    r: &Reader<'_>,
    band: BandId,
    member: &BandMember,
) -> cs_store::Result<(Usage, Vec<PersonalContent>)> {
    let contents: Vec<PersonalContent> = r
        .list_personal_contents(band)?
        .into_iter()
        .filter(|c| c.member_id == member.id)
        .collect();
    let drafts = crate::edit::personal_drafts_in(r, band, |c| c.member_id == member.id)?;
    let device_account = r
        .get_band_account(band)?
        .is_some_and(|a| a.member_id == member.id);
    Ok((
        Usage {
            personal_contents: contents.len(),
            personal_drafts: drafts,
            device_account,
            ..Usage::default()
        },
        contents,
    ))
}

pub(crate) fn member_summary(
    r: &Reader<'_>,
    band: BandId,
    m: &BandMember,
) -> cs_store::Result<MemberSummary> {
    let mut personal_contents = 0;
    let mut unreferenced = 0;
    for c in r.list_personal_contents(band)? {
        if c.member_id != m.id {
            continue;
        }
        personal_contents += 1;
        if let Some(a) = r.get_arrangement(band, c.arrangement_id)?
            && cs_domain::personal::is_unreferenced(&c, &a)
        {
            unreferenced += 1;
        }
    }
    Ok(MemberSummary {
        id: m.id.to_string(),
        revision: revision(m)?,
        display_name: m.display_name.clone(),
        instruments: m.instruments.clone(),
        role: m.role,
        active: m.active,
        personal_contents,
        unreferenced,
        drafts: crate::edit::personal_drafts_in(r, band, |c| c.member_id == m.id)?,
        device_account: r
            .get_band_account(band)?
            .is_some_and(|a| a.member_id == m.id),
        host_accounts: m.host_accounts.clone(),
    })
}

/// The member of `members` mapped to account `user_id` at `host` (M4.4).
#[cfg(feature = "host")]
pub(crate) fn find_mapped<'m>(
    members: &'m [BandMember],
    host: &str,
    user_id: u64,
) -> Option<&'m BandMember> {
    members.iter().find(|m| {
        m.host_accounts
            .iter()
            .any(|a| a.host == host && a.user_id == user_id)
    })
}

/// Creates a member mapped to `account` through the journal (undo action `create_member`,
/// outbox row) in the caller's transaction.
#[cfg(feature = "host")]
pub(crate) fn create_mapped_member(
    w: &cs_store::Writer<'_>,
    band: BandId,
    display_name: &str,
    role: MemberRole,
    account: HostAccount,
) -> cs_store::Result<BandMember> {
    let member = BandMember {
        id: MemberId::new_v7(),
        band_id: band,
        display_name: display_name.trim().to_owned(),
        instruments: Vec::new(),
        role,
        active: true,
        host_accounts: vec![account],
    };
    commit_edit(
        w,
        band,
        EditAction::CreateMember,
        &Subject::member(&member),
        RecordSet::default(),
        RecordSet::members(vec![member.clone()]),
    )?;
    Ok(member)
}

/// Changes `current` through the journal (undo action `update_member`, outbox row) in the
/// caller's transaction; no change → nothing written.
#[cfg(feature = "host")]
pub(crate) fn update_member_record(
    w: &cs_store::Writer<'_>,
    band: BandId,
    current: &BandMember,
    updated: BandMember,
) -> cs_store::Result<BandMember> {
    commit_edit(
        w,
        band,
        EditAction::UpdateMember,
        &Subject::member(&updated),
        RecordSet::members(vec![current.clone()]),
        RecordSet::members(vec![updated.clone()]),
    )?;
    Ok(updated)
}

/// `member` with `account` recorded (replacing an entry for the same host).
#[cfg(feature = "host")]
pub(crate) fn with_host_account(member: &BandMember, account: HostAccount) -> BandMember {
    let mut m = member.clone();
    m.host_accounts.retain(|a| a.host != account.host);
    m.host_accounts.push(account);
    m.host_accounts.sort();
    m
}
