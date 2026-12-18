//! The per-member personal layer of a snapshot (ADR-0007, ADR-0014).
//!
//! Kept apart from the shared snapshot so the shared `snapshot_id` is the same for every
//! member. Contains only the member's content for arrangements of the snapshot, and of that
//! only *referenced* content: song-wide content, and page content whose page is still in the
//! arrangement. Unreferenced content stays in the library ("unreferenced content" view) and is
//! never shown on stage.

use std::collections::BTreeSet;

use cs_domain::asset::AssetHash;
use cs_domain::band::VoiceId;
use cs_domain::id::{ArrangementId, MemberId, PageId};
use cs_domain::library::{BandLibrary, RecordKind};
use cs_domain::personal::{PersonalBody, PersonalContent, PersonalScope};

use crate::check::{
    AssetInfo, Lookup, check_asset_list, check_document, check_pdf_view, lookup_in, open, seal,
    snapshot_asset,
};
use crate::error::SnapshotError;
use crate::model::{FORMAT_VERSION, PERSONAL_FORMAT, PersonalLayerBody};
use crate::snapshot::{Snapshot, same_band, valid};

/// JSON key of the content hash in the serialized personal layer.
pub const LAYER_ID_KEY: &str = "layer_id";

/// What a member sees on a page (fallback order of ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalResolved<'a> {
    /// The member's content for exactly this page.
    Page(&'a PersonalContent),
    /// The member's song-wide content for the arrangement.
    Song(&'a PersonalContent),
    /// No personal content: render the shared page.
    Shared,
}

/// A member's verified personal layer for one snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalLayer {
    id: String,
    body: PersonalLayerBody,
    bytes: Vec<u8>,
}

impl PersonalLayer {
    /// The layer's own content hash.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn body(&self) -> &PersonalLayerBody {
        &self.body
    }

    #[must_use]
    pub fn member_id(&self) -> MemberId {
        self.body.member_id
    }

    /// The `snapshot_id` this layer belongs to.
    #[must_use]
    pub fn snapshot_id(&self) -> &str {
        &self.body.snapshot_id
    }

    /// Personal page → personal song-wide → shared. Several records at one level (a kept sync
    /// conflict): the lowest ID wins; conflicts are surfaced elsewhere.
    #[must_use]
    pub fn resolve(&self, arrangement: ArrangementId, page: PageId) -> PersonalResolved<'_> {
        let mine = || {
            self.body
                .items
                .iter()
                .filter(move |c| c.arrangement_id == arrangement)
        };
        if let Some(c) =
            mine().find(|c| matches!(c.scope, PersonalScope::Page { page_id } if page_id == page))
        {
            return PersonalResolved::Page(c);
        }
        if let Some(c) = mine().find(|c| c.scope == PersonalScope::Song) {
            return PersonalResolved::Song(c);
        }
        PersonalResolved::Shared
    }

    /// Canonical bytes (body + `layer_id`).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Loads and verifies a layer against the snapshot it belongs to.
    pub fn from_bytes(bytes: &[u8], snapshot: &Snapshot) -> Result<Self, SnapshotError> {
        let (stored, value) = open(bytes, PERSONAL_FORMAT, LAYER_ID_KEY)?;
        let body: PersonalLayerBody =
            serde_json::from_value(value).map_err(|e| SnapshotError::Malformed(e.to_string()))?;
        let (id, bytes) = seal(&body, LAYER_ID_KEY)?;
        if id != stored {
            return Err(SnapshotError::IdMismatch {
                stored,
                computed: id,
            });
        }
        validate_layer(&body, snapshot)?;
        Ok(Self { id, body, bytes })
    }
}

/// `true` if `c` targets an arrangement of the snapshot and is referenced there.
fn is_referenced(c: &PersonalContent, snapshot: &Snapshot) -> bool {
    snapshot
        .arrangement_pages(c.arrangement_id)
        .is_some_and(|pages| match c.scope {
            PersonalScope::Song => true,
            PersonalScope::Page { page_id } => pages.contains(&page_id),
        })
}

fn check_body(
    c: &PersonalContent,
    voices: &BTreeSet<&VoiceId>,
    lookup: Lookup<'_>,
    used: &mut BTreeSet<AssetHash>,
) -> Result<(), SnapshotError> {
    valid(RecordKind::PersonalContent, c.id, c.validate())?;
    match &c.body {
        PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => {
            check_document(doc, voices, lookup, used)
        }
        PersonalBody::PdfView(v) => check_pdf_view(v, lookup, used),
        PersonalBody::ChordPro(_) => Ok(()),
    }
}

/// Builds `member_id`'s personal layer for `snapshot` from the library the snapshot was built
/// from (same band).
pub fn build_personal_layer(
    lib: &BandLibrary,
    snapshot: &Snapshot,
    member_id: MemberId,
) -> Result<PersonalLayer, SnapshotError> {
    let band = lib.band.id;
    let snap_band = snapshot.body().band.id;
    if snap_band != band {
        return Err(SnapshotError::SnapshotMismatch {
            expected: band.to_string(),
            found: snap_band.to_string(),
        });
    }
    let member = lib
        .members
        .iter()
        .find(|m| m.id == member_id)
        .ok_or(SnapshotError::UnknownMember(member_id))?;
    same_band(band, RecordKind::Member, member.id, member.band_id)?;

    let mut items: Vec<PersonalContent> = lib
        .personal_contents
        .iter()
        .filter(|c| c.member_id == member_id && c.band_id == band && is_referenced(c, snapshot))
        .cloned()
        .map(|mut c| {
            c.canonicalize(); // canonical span form, as in build_snapshot
            c
        })
        .collect();
    items.sort_by_key(|c| c.id);
    if let Some(w) = items.windows(2).find(|w| w[0].id == w[1].id) {
        return Err(SnapshotError::Structure(format!(
            "duplicate personal content {}",
            w[0].id
        )));
    }

    let voices: BTreeSet<&VoiceId> = snapshot
        .body()
        .band
        .voice_palette
        .iter()
        .map(|v| &v.id)
        .collect();
    let lookup = |h: &AssetHash| {
        lib.assets.iter().find(|a| &a.hash == h).map(|a| AssetInfo {
            mime: a.mime,
            pdf_page_count: a.pdf_page_count,
        })
    };
    let mut used = BTreeSet::new();
    for c in &items {
        check_body(c, &voices, &lookup, &mut used)?;
    }
    let mut assets = Vec::with_capacity(used.len());
    for hash in &used {
        let a = lib
            .assets
            .iter()
            .find(|a| &a.hash == hash)
            .ok_or_else(|| SnapshotError::UnknownAsset(hash.clone()))?;
        same_band(band, RecordKind::Asset, hash, a.band_id)?;
        valid(RecordKind::Asset, hash, a.validate(u64::MAX))?;
        assets.push(snapshot_asset(a));
    }

    let body = PersonalLayerBody {
        format: PERSONAL_FORMAT.to_owned(),
        format_version: FORMAT_VERSION,
        band_id: band,
        member_id,
        snapshot_id: snapshot.id().to_owned(),
        items,
        assets,
    };
    validate_layer(&body, snapshot)?;
    let (id, bytes) = seal(&body, LAYER_ID_KEY)?;
    Ok(PersonalLayer { id, body, bytes })
}

fn validate_layer(body: &PersonalLayerBody, snapshot: &Snapshot) -> Result<(), SnapshotError> {
    if body.format != PERSONAL_FORMAT {
        return Err(SnapshotError::UnknownFormat(body.format.clone()));
    }
    if body.format_version != FORMAT_VERSION {
        return Err(SnapshotError::UnsupportedVersion(
            body.format_version.into(),
        ));
    }
    if body.snapshot_id != snapshot.id() {
        return Err(SnapshotError::SnapshotMismatch {
            expected: snapshot.id().to_owned(),
            found: body.snapshot_id.clone(),
        });
    }
    let band = snapshot.body().band.id;
    same_band(band, RecordKind::PersonalContent, "layer", body.band_id)?;
    if !body.items.windows(2).all(|w| w[0].id < w[1].id) {
        return Err(SnapshotError::Structure(
            "items are not sorted by ID or not unique".into(),
        ));
    }
    let voices: BTreeSet<&VoiceId> = snapshot
        .body()
        .band
        .voice_palette
        .iter()
        .map(|v| &v.id)
        .collect();
    let lookup = lookup_in(&body.assets);
    let mut used = BTreeSet::new();
    for c in &body.items {
        same_band(band, RecordKind::PersonalContent, c.id, c.band_id)?;
        if c.member_id != body.member_id {
            return Err(SnapshotError::Structure(format!(
                "item {} belongs to another member",
                c.id
            )));
        }
        if !is_referenced(c, snapshot) {
            return Err(SnapshotError::Structure(format!(
                "item {} is not referenced by the snapshot",
                c.id
            )));
        }
        check_body(c, &voices, &lookup, &mut used)?;
    }
    check_asset_list(&body.assets, &used)
}
