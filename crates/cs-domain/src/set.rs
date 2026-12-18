//! Set (set list) with stable entries. The same song may appear several times; each occurrence
//! has its own entry ID.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ValidationError, ValidationErrorKind};
use crate::id::{ArrangementId, BandId, SetEntryId, SetId, SongId};
use crate::key::MusicalKey;
use crate::song::Bpm;

/// One song slot in a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct SetEntry {
    pub id: SetEntryId,
    pub song_id: SongId,
    /// `None` = the song's default arrangement.
    pub arrangement_id: Option<ArrangementId>,
    pub key_override: Option<MusicalKey>,
    pub bpm_override: Option<Bpm>,
    pub note: Option<String>,
}

/// A set (record `set/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Set {
    pub id: SetId,
    pub band_id: BandId,
    pub name: String,
    pub entries: Vec<SetEntry>,
}

impl Set {
    /// Checks the name (non-empty) and that entry IDs are unique. Repeated songs are allowed.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("set.name", &self.name, None);
        let mut seen = BTreeSet::new();
        for (i, entry) in self.entries.iter().enumerate() {
            if !seen.insert(entry.id) {
                e.push(
                    format!("set.entries[{i}].id"),
                    ValidationErrorKind::Duplicate {
                        value: entry.id.to_string(),
                    },
                );
            }
        }
        e.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ids::id;

    fn entry(n: u128, song: u128) -> SetEntry {
        SetEntry {
            id: id(n),
            song_id: id(song),
            arrangement_id: None,
            key_override: None,
            bpm_override: None,
            note: None,
        }
    }

    fn set() -> Set {
        Set {
            id: id(40),
            band_id: id(1),
            name: "Set A".into(),
            entries: vec![entry(41, 30), entry(42, 31)],
        }
    }

    #[test]
    fn valid_set_and_repeated_songs_allowed() {
        assert!(set().validate().is_ok());
        let mut s = set();
        s.entries.push(entry(43, 30));
        assert!(s.validate().is_ok());
    }

    #[test]
    fn name_must_not_be_empty() {
        let mut s = set();
        s.name = String::new();
        assert_eq!(s.validate().expect_err("empty")[0].path, "set.name");
    }

    #[test]
    fn entry_ids_must_be_unique() {
        let mut s = set();
        s.entries.push(entry(41, 32));
        let e = s.validate().expect_err("dup");
        assert_eq!(e[0].path, "set.entries[2].id");
        assert!(matches!(e[0].kind, ValidationErrorKind::Duplicate { .. }));
    }

    #[test]
    fn serde_round_trip() {
        let s = set();
        let v = serde_json::to_value(&s).expect("ser");
        assert!(v["entries"][0]["arrangement_id"].is_null());
        assert_eq!(serde_json::from_value::<Set>(v).expect("de"), s);
    }
}
