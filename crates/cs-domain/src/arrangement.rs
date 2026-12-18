//! Arrangement (song version): the ordered list of pages. Page numbers are derived from the
//! order of `page_ids` (1-based) and never stored.

use std::collections::BTreeSet;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ValidationError, ValidationErrorKind};
use crate::id::{ArrangementId, BandId, PageId, SongId};
use crate::key::MusicalKey;
use crate::song::Bpm;

/// An arrangement of a song, e.g. "Standard", "Acoustic" (record `arrangement/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Arrangement {
    pub id: ArrangementId,
    pub band_id: BandId,
    pub song_id: SongId,
    pub name: String,
    /// Page order; page number = index + 1.
    pub page_ids: Vec<PageId>,
    pub key_override: Option<MusicalKey>,
    pub bpm_override: Option<Bpm>,
    pub notes: Option<String>,
}

impl Arrangement {
    /// Checks the name (non-empty) and that no page is listed twice.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("arrangement.name", &self.name, None);
        let mut seen = BTreeSet::new();
        for (i, page) in self.page_ids.iter().enumerate() {
            if !seen.insert(page) {
                e.push(
                    format!("arrangement.page_ids[{i}]"),
                    ValidationErrorKind::Duplicate {
                        value: page.to_string(),
                    },
                );
            }
        }
        e.finish()
    }

    /// 1-based page number of `page`, or `None` if it is not in this arrangement.
    #[must_use]
    pub fn page_number(&self, page: PageId) -> Option<NonZeroU32> {
        let index = self.page_ids.iter().position(|p| *p == page)?;
        u32::try_from(index + 1).ok().and_then(NonZeroU32::new)
    }

    /// The page with 1-based `number`, if it exists.
    #[must_use]
    pub fn page_at(&self, number: NonZeroU32) -> Option<PageId> {
        let index = usize::try_from(number.get() - 1).ok()?;
        self.page_ids.get(index).copied()
    }

    /// Number of pages.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.page_ids.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ids::id;

    fn arr() -> Arrangement {
        Arrangement {
            id: id(20),
            band_id: id(1),
            song_id: id(30),
            name: "Standard".into(),
            page_ids: vec![id(10), id(11), id(12)],
            key_override: None,
            bpm_override: None,
            notes: None,
        }
    }

    fn n(v: u32) -> NonZeroU32 {
        NonZeroU32::new(v).expect("non-zero")
    }

    #[test]
    fn valid_arrangement() {
        assert!(arr().validate().is_ok());
    }

    #[test]
    fn name_must_not_be_empty() {
        let mut a = arr();
        a.name = "\t".into();
        let e = a.validate().expect_err("empty");
        assert_eq!(e[0].path, "arrangement.name");
        assert_eq!(e[0].kind, ValidationErrorKind::Empty);
    }

    #[test]
    fn duplicate_page_ids_are_rejected() {
        let mut a = arr();
        a.page_ids.push(id(10));
        let e = a.validate().expect_err("dup");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, "arrangement.page_ids[3]");
        assert!(matches!(e[0].kind, ValidationErrorKind::Duplicate { .. }));
    }

    #[test]
    fn page_numbers_are_derived_from_order() {
        let mut a = arr();
        assert_eq!(a.page_number(id(10)), Some(n(1)));
        assert_eq!(a.page_number(id(12)), Some(n(3)));
        assert_eq!(a.page_number(id(99)), None);
        assert_eq!(a.page_at(n(2)), Some(id(11)));
        assert_eq!(a.page_at(n(4)), None);
        // Reordering re-derives numbers; IDs stay.
        a.page_ids.reverse();
        assert_eq!(a.page_number(id(10)), Some(n(3)));
        assert_eq!(a.page_at(n(1)), Some(id(12)));
        assert_eq!(a.page_count(), 3);
    }

    #[test]
    fn serde_round_trip() {
        let mut a = arr();
        a.bpm_override = Some("92.5".parse().expect("bpm"));
        let v = serde_json::to_value(&a).expect("ser");
        assert_eq!(v["bpm_override"], 92.5);
        assert!(v["key_override"].is_null());
        assert_eq!(serde_json::from_value::<Arrangement>(v).expect("de"), a);
    }
}
