//! Show (a gig): ordered sets plus optional date and venue. The same set may appear more than
//! once (distinct slot IDs).

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ParseError, ValidationError, ValidationErrorKind};
use crate::id::{BandId, SetId, ShowId, ShowSetEntryId};

/// A calendar date `YYYY-MM-DD` (proleptic Gregorian, years 0001–9999). Own small type: no
/// clock, no time zone. Serialized as the string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShowDate {
    year: u16,
    month: u8,
    day: u8,
}

const fn is_leap(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl ShowDate {
    /// Creates a date; rejects days that do not exist (e.g. 2026-02-29).
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, ParseError> {
        let input = format!("{year:04}-{month:02}-{day:02}");
        if !(1..=9999).contains(&year) {
            return Err(ParseError::new("date", &input, "year must be 0001-9999"));
        }
        if !(1..=12).contains(&month) {
            return Err(ParseError::new("date", &input, "month must be 01-12"));
        }
        if day < 1 || day > days_in_month(year, month) {
            return Err(ParseError::new(
                "date",
                &input,
                "day does not exist in that month",
            ));
        }
        Ok(Self { year, month, day })
    }

    #[must_use]
    pub const fn year(self) -> u16 {
        self.year
    }

    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }
}

impl fmt::Display for ShowDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for ShowDate {
    type Err = ParseError;
    /// Exactly `YYYY-MM-DD` with ASCII digits.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let b = s.as_bytes();
        let shape_ok = b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !shape_ok {
            return Err(ParseError::new("date", s, "expected YYYY-MM-DD"));
        }
        let num = |r: std::ops::Range<usize>| s[r].parse::<u16>();
        let (Ok(y), Ok(m), Ok(d)) = (num(0..4), num(5..7), num(8..10)) else {
            return Err(ParseError::new("date", s, "expected YYYY-MM-DD"));
        };
        // m and d are two digits, so they fit in u8.
        let m = u8::try_from(m).map_err(|_| ParseError::new("date", s, "invalid month"))?;
        let d = u8::try_from(d).map_err(|_| ParseError::new("date", s, "invalid day"))?;
        Self::new(y, m, d).map_err(|e| ParseError::new("date", s, e.reason))
    }
}

crate::error::serde_as_string!(ShowDate, "a date in the form YYYY-MM-DD");

/// One set slot in a show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct ShowSetEntry {
    pub id: ShowSetEntryId,
    pub set_id: SetId,
    /// e.g. "Set 1", "Encore".
    pub label: Option<String>,
}

/// A show (record `show/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Show {
    pub id: ShowId,
    pub band_id: BandId,
    pub name: String,
    pub date: Option<ShowDate>,
    pub venue: Option<String>,
    pub notes: Option<String>,
    pub sets: Vec<ShowSetEntry>,
}

impl Show {
    /// Checks the name (non-empty) and that slot IDs are unique. Repeated sets are allowed.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("show.name", &self.name, None);
        let mut seen = BTreeSet::new();
        for (i, entry) in self.sets.iter().enumerate() {
            if !seen.insert(entry.id) {
                e.push(
                    format!("show.sets[{i}].id"),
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

    #[test]
    fn date_parse_and_display() {
        for ok in [
            "2026-11-29",
            "2024-02-29",
            "2000-02-29",
            "0001-01-01",
            "9999-12-31",
        ] {
            assert_eq!(ok.parse::<ShowDate>().expect(ok).to_string(), ok);
        }
    }

    #[test]
    fn date_rejects_invalid_calendar_dates() {
        for bad in [
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-01-32",
            "0000-01-01",
        ] {
            assert!(bad.parse::<ShowDate>().is_err(), "{bad}");
        }
    }

    #[test]
    fn date_rejects_bad_shapes() {
        for bad in [
            "2026-1-29",
            "26-11-29",
            "2026/11/29",
            "2026-11-29T00:00",
            " 2026-11-29",
            "",
            "2026-1a-29",
            "+026-11-29",
        ] {
            assert!(bad.parse::<ShowDate>().is_err(), "{bad}");
        }
    }

    #[test]
    fn leap_years() {
        assert!(is_leap(2024));
        assert!(is_leap(2000));
        assert!(!is_leap(1900));
        assert!(!is_leap(2026));
        assert!(ShowDate::new(2024, 2, 29).is_ok());
        assert!(ShowDate::new(2023, 2, 29).is_err());
    }

    fn slot(n: u128, set: u128) -> ShowSetEntry {
        ShowSetEntry {
            id: id(n),
            set_id: id(set),
            label: None,
        }
    }

    fn show() -> Show {
        Show {
            id: id(50),
            band_id: id(1),
            name: "Show A".into(),
            date: Some("2026-12-31".parse().expect("date")),
            venue: None,
            notes: None,
            sets: vec![slot(51, 40), slot(52, 40)],
        }
    }

    #[test]
    fn valid_show_with_repeated_set() {
        assert!(show().validate().is_ok());
    }

    #[test]
    fn name_must_not_be_empty() {
        let mut s = show();
        s.name = " ".into();
        assert_eq!(s.validate().expect_err("empty")[0].path, "show.name");
    }

    #[test]
    fn slot_ids_must_be_unique() {
        let mut s = show();
        s.sets.push(slot(51, 41));
        let e = s.validate().expect_err("dup");
        assert_eq!(e[0].path, "show.sets[2].id");
        assert!(matches!(e[0].kind, ValidationErrorKind::Duplicate { .. }));
    }

    #[test]
    fn serde_round_trip() {
        let s = show();
        let v = serde_json::to_value(&s).expect("ser");
        assert_eq!(v["date"], "2026-12-31");
        assert_eq!(serde_json::from_value::<Show>(v).expect("de"), s);
        assert!(
            serde_json::from_str::<ShowDate>("\"2026-02-30\"").is_err(),
            "invalid date must not deserialize"
        );
    }
}
