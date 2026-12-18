//! Typed errors of building and loading snapshots and personal layers.

use std::fmt;

use cs_domain::ValidationError;
use cs_domain::asset::AssetHash;
use cs_domain::band::VoiceId;
use cs_domain::id::{ArrangementId, MemberId, PageId, SetId, ShowId, SongId};
use cs_domain::library::RecordKind;

use crate::compliance::{NonCompliantPage, fmt_pages};

/// Why a snapshot or personal layer cannot be built or loaded. Nothing partial is ever
/// returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    UnknownShow(ShowId),
    UnknownSet(SetId),
    UnknownSong(SongId),
    UnknownArrangement(ArrangementId),
    UnknownPage(PageId),
    UnknownAsset(AssetHash),
    UnknownMember(MemberId),
    /// A used record belongs to another band.
    ForeignBand {
        kind: RecordKind,
        id: String,
    },
    /// A set entry (or a song's default) names an arrangement of another song.
    ArrangementOfOtherSong {
        arrangement: ArrangementId,
        song: SongId,
    },
    /// A page listed by an arrangement names another arrangement as its owner.
    PageOfOtherArrangement {
        page: PageId,
        arrangement: ArrangementId,
    },
    /// Domain validation of a used record failed.
    Invalid {
        kind: RecordKind,
        id: String,
        errors: Vec<ValidationError>,
    },
    /// Pages of the show fail the stage compliance check (structure, overflow, overlapping
    /// chord labels; ADR-0013 defence in depth, [`crate::compliance`]). Lists every such page
    /// of the show in show order (each page once); the show cannot be loaded until they are
    /// fixed in the page editor.
    PagesNotCompliant(Vec<NonCompliantPage>),
    /// An image needs a PNG/JPEG asset, a PDF view a PDF asset.
    AssetTypeMismatch {
        asset: AssetHash,
    },
    /// A PDF view names a page beyond the asset's page count.
    PdfPageOutOfRange {
        asset: AssetHash,
        page: u32,
    },
    /// A span uses a voice that is not in the band palette.
    UnknownVoice(VoiceId),
    /// The bytes are not JSON of the expected shape.
    Malformed(String),
    /// `format` is not the expected format name.
    UnknownFormat(String),
    /// `format_version` is not supported by this reader (only 1).
    UnsupportedVersion(u64),
    /// The stored content hash does not match the content.
    IdMismatch {
        stored: String,
        computed: String,
    },
    /// The personal layer belongs to another snapshot or band.
    SnapshotMismatch {
        expected: String,
        found: String,
    },
    /// A structural rule of the format is violated (see the contract).
    Structure(String),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownShow(id) => write!(f, "unknown show {id}"),
            Self::UnknownSet(id) => write!(f, "unknown set {id}"),
            Self::UnknownSong(id) => write!(f, "unknown song {id}"),
            Self::UnknownArrangement(id) => write!(f, "unknown arrangement {id}"),
            Self::UnknownPage(id) => write!(f, "unknown page {id}"),
            Self::UnknownAsset(h) => write!(f, "unknown asset {h}"),
            Self::UnknownMember(id) => write!(f, "unknown member {id}"),
            Self::ForeignBand { kind, id } => write!(f, "{kind} {id} belongs to another band"),
            Self::ArrangementOfOtherSong { arrangement, song } => {
                write!(
                    f,
                    "arrangement {arrangement} does not belong to song {song}"
                )
            }
            Self::PageOfOtherArrangement { page, arrangement } => {
                write!(
                    f,
                    "page {page} does not belong to arrangement {arrangement}"
                )
            }
            Self::Invalid { kind, id, errors } => {
                write!(f, "invalid {kind} {id}:")?;
                for e in errors {
                    write!(f, " {e};")?;
                }
                Ok(())
            }
            Self::PagesNotCompliant(pages) => {
                let n = pages.len();
                write!(
                    f,
                    "{n} page{} of the show cannot be shown on stage (fix {} in the page                      editor): ",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "it" } else { "them" }
                )?;
                fmt_pages(f, pages)
            }
            Self::AssetTypeMismatch { asset } => write!(f, "asset {asset} has the wrong type"),
            Self::PdfPageOutOfRange { asset, page } => {
                write!(f, "PDF {asset} has no page {page}")
            }
            Self::UnknownVoice(v) => write!(f, "voice {v} is not in the band palette"),
            Self::Malformed(m) => write!(f, "malformed snapshot: {m}"),
            Self::UnknownFormat(m) => write!(f, "unknown format {m:?}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported format version {v}"),
            Self::IdMismatch { stored, computed } => {
                write!(
                    f,
                    "content hash mismatch: stored {stored}, computed {computed}"
                )
            }
            Self::SnapshotMismatch { expected, found } => {
                write!(f, "belongs to snapshot {found}, expected {expected}")
            }
            Self::Structure(m) => write!(f, "invalid snapshot structure: {m}"),
        }
    }
}

impl std::error::Error for SnapshotError {}
