//! Navigation plan: the ordered pages of a show as the engine navigates them.
//!
//! A plan is a list of set occurrences, each a list of entries with a page count. Normalization
//! (ADR-0006 amendment 2026-11-30):
//!
//! - an entry with `page_count == 0` is navigated as one empty page;
//! - a set occurrence without entries is navigated as one empty page carrying the set label
//!   (a *placeholder slot* without an entry);
//! - a show without sets is navigated as one empty set with an empty label (see NOTES.md).
//!
//! The raw page counts are kept so renderers can tell an empty page from a real one.

use std::collections::BTreeSet;
use std::fmt;

use cs_domain::arrangement::Arrangement;
use cs_domain::id::{ArrangementId, SetEntryId, SetId, SongId};
use cs_domain::set::Set;
use cs_domain::show::Show;
use cs_domain::song::Song;
use serde::{Deserialize, Serialize};

/// One song slot of a set occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub entry_id: SetEntryId,
    pub song_id: SongId,
    /// Pages of the resolved arrangement; 0 is navigated as one empty page.
    pub page_count: u32,
}

impl PlanEntry {
    /// Navigable pages (at least 1).
    #[must_use]
    pub fn pages(&self) -> u32 {
        self.page_count.max(1)
    }
}

/// One set occurrence of the show (the same set may occur several times).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSet {
    /// Show slot label, else the set name.
    pub label: String,
    pub entries: Vec<PlanEntry>,
}

impl PlanSet {
    /// Navigable slots (at least 1: an empty set is one placeholder slot).
    #[must_use]
    pub fn slots(&self) -> u32 {
        u32::try_from(self.entries.len()).unwrap_or(u32::MAX).max(1)
    }

    /// Entry at a slot index (`None` for the placeholder slot of an empty set).
    #[must_use]
    pub fn entry(&self, index: u32) -> Option<&PlanEntry> {
        self.entries.get(usize::try_from(index).ok()?)
    }

    /// Navigable pages of a slot (1 for the placeholder slot).
    #[must_use]
    pub fn pages(&self, index: u32) -> u32 {
        self.entry(index).map_or(1, PlanEntry::pages)
    }
}

/// Why a plan cannot be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// Two entries of one set occurrence share an ID (goto would be ambiguous).
    DuplicateEntryId {
        set_index: usize,
        entry_id: SetEntryId,
    },
    /// More sets or entries than fit in `u32` positions.
    TooLarge,
    UnknownSet(SetId),
    UnknownSong(SongId),
    UnknownArrangement(ArrangementId),
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateEntryId {
                set_index,
                entry_id,
            } => write!(f, "set {set_index}: duplicate entry id {entry_id}"),
            Self::TooLarge => f.write_str("plan too large"),
            Self::UnknownSet(id) => write!(f, "unknown set {id}"),
            Self::UnknownSong(id) => write!(f, "unknown song {id}"),
            Self::UnknownArrangement(id) => write!(f, "unknown arrangement {id}"),
        }
    }
}

impl std::error::Error for PlanError {}

/// The validated, normalized plan. Immutable once built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<PlanSet>", into = "Vec<PlanSet>")]
pub struct NavigationPlan {
    sets: Vec<PlanSet>,
}

impl TryFrom<Vec<PlanSet>> for NavigationPlan {
    type Error = PlanError;
    fn try_from(sets: Vec<PlanSet>) -> Result<Self, PlanError> {
        Self::new(sets)
    }
}

impl From<NavigationPlan> for Vec<PlanSet> {
    fn from(plan: NavigationPlan) -> Self {
        plan.sets
    }
}

impl NavigationPlan {
    /// Plain constructor (tests, snapshot loader). A show without sets becomes one empty set.
    pub fn new(mut sets: Vec<PlanSet>) -> Result<Self, PlanError> {
        if sets.is_empty() {
            sets.push(PlanSet {
                label: String::new(),
                entries: Vec::new(),
            });
        }
        if u32::try_from(sets.len()).is_err() {
            return Err(PlanError::TooLarge);
        }
        for (set_index, set) in sets.iter().enumerate() {
            if u32::try_from(set.entries.len()).is_err() {
                return Err(PlanError::TooLarge);
            }
            let mut seen = BTreeSet::new();
            for e in &set.entries {
                if !seen.insert(e.entry_id) {
                    return Err(PlanError::DuplicateEntryId {
                        set_index,
                        entry_id: e.entry_id,
                    });
                }
            }
        }
        Ok(Self { sets })
    }

    /// Builds the plan of a show from domain records. The set label is the show slot label,
    /// else the set name; an entry's pages come from its arrangement, else the song's default
    /// arrangement.
    pub fn from_show(
        show: &Show,
        sets: &[Set],
        songs: &[Song],
        arrangements: &[Arrangement],
    ) -> Result<Self, PlanError> {
        let mut out = Vec::with_capacity(show.sets.len());
        for slot in &show.sets {
            let set = sets
                .iter()
                .find(|s| s.id == slot.set_id)
                .ok_or(PlanError::UnknownSet(slot.set_id))?;
            let mut entries = Vec::with_capacity(set.entries.len());
            for e in &set.entries {
                let arrangement_id = match e.arrangement_id {
                    Some(a) => a,
                    None => {
                        songs
                            .iter()
                            .find(|s| s.id == e.song_id)
                            .ok_or(PlanError::UnknownSong(e.song_id))?
                            .default_arrangement_id
                    }
                };
                let arrangement = arrangements
                    .iter()
                    .find(|a| a.id == arrangement_id)
                    .ok_or(PlanError::UnknownArrangement(arrangement_id))?;
                entries.push(PlanEntry {
                    entry_id: e.id,
                    song_id: e.song_id,
                    page_count: u32::try_from(arrangement.page_count())
                        .map_err(|_| PlanError::TooLarge)?,
                });
            }
            out.push(PlanSet {
                label: slot.label.clone().unwrap_or_else(|| set.name.clone()),
                entries,
            });
        }
        Self::new(out)
    }

    /// The set occurrences (at least one).
    #[must_use]
    pub fn sets(&self) -> &[PlanSet] {
        &self.sets
    }

    /// Set occurrence by index.
    #[must_use]
    pub fn set(&self, index: u32) -> Option<&PlanSet> {
        self.sets.get(usize::try_from(index).ok()?)
    }

    /// Number of set occurrences (at least 1).
    #[must_use]
    pub fn set_count(&self) -> u32 {
        // Checked in `new`.
        u32::try_from(self.sets.len()).unwrap_or(u32::MAX)
    }

    /// Total navigable pages of the show.
    #[must_use]
    pub fn total_pages(&self) -> u64 {
        self.sets
            .iter()
            .map(|s| (0..s.slots()).map(|i| u64::from(s.pages(i))).sum::<u64>())
            .sum()
    }

    /// Deterministic 64-bit FNV-1a digest of the plan's shape (labels, entry/song IDs, page
    /// counts). Stored in the persisted state to detect a changed plan on restore. Not a
    /// security hash; `cs-snapshot` (M2.2) provides the content hash.
    #[must_use]
    pub fn digest(&self) -> u64 {
        let mut h = Fnv::new();
        h.u64(self.sets.len() as u64);
        for s in &self.sets {
            h.bytes(s.label.as_bytes());
            h.u64(s.entries.len() as u64);
            for e in &s.entries {
                h.bytes(e.entry_id.as_uuid().as_bytes());
                h.bytes(e.song_id.as_uuid().as_bytes());
                h.u64(u64::from(e.page_count));
            }
        }
        h.0
    }
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn byte(&mut self, b: u8) {
        self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }
    fn bytes(&mut self, b: &[u8]) {
        self.u64(b.len() as u64);
        for &x in b {
            self.byte(x);
        }
    }
}
