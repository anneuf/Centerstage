//! Typed record IDs (UUID v7, contract `domain v0` conventions).
//!
//! IDs are file names in the band repository (`songs/<song-id>.json`), so the only accepted
//! string form is the canonical lowercase hyphenated one (`0193c3f0-0000-7000-8000-000000000001`).
//! Uppercase, braces, `urn:uuid:` and the simple (unhyphenated) form are rejected.
//!
//! [`new_v7`](SongId::new_v7) is the only function in this crate that reads the clock / random
//! source; everything else is deterministic.

use std::fmt;
use std::str::FromStr;

use uuid::Uuid;

use crate::error::ParseError;

/// Checks the canonical form and parses it. `target` names the ID type for the error.
fn parse_canonical(s: &str, target: &'static str) -> Result<Uuid, ParseError> {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return Err(ParseError::new(
            target,
            s,
            "expected 36 characters in lowercase hyphenated UUID form",
        ));
    }
    for (i, &b) in bytes.iter().enumerate() {
        let ok = match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        };
        if !ok {
            return Err(ParseError::new(
                target,
                s,
                "expected lowercase hex digits in the form xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx",
            ));
        }
    }
    Uuid::parse_str(s).map_err(|e| ParseError::new(target, s, e.to_string()))
}

macro_rules! typed_id {
    ($(#[$meta:meta])* $name:ident, $target:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub struct $name(Uuid);

        impl $name {
            /// Generates a new time-ordered UUID v7. Reads the system clock and random source:
            /// the only non-deterministic constructor in this crate.
            #[must_use]
            pub fn new_v7() -> Self {
                Self(Uuid::now_v7())
            }

            /// Wraps an existing UUID (any version; used by tests and importers).
            #[must_use]
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// The wrapped UUID.
            #[must_use]
            pub const fn as_uuid(&self) -> &Uuid {
                &self.0
            }
        }

        impl From<Uuid> for $name {
            fn from(uuid: Uuid) -> Self {
                Self(uuid)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                // `Hyphenated` formats lowercase.
                fmt::Display::fmt(&self.0.hyphenated(), f)
            }
        }

        impl FromStr for $name {
            type Err = ParseError;
            fn from_str(s: &str) -> Result<Self, ParseError> {
                parse_canonical(s, $target).map(Self)
            }
        }

        crate::error::serde_as_string!($name, "a lowercase hyphenated UUID");
    };
}

typed_id!(
    /// ID of a band (and of its band-data repository).
    BandId,
    "band id"
);
typed_id!(
    /// ID of a band member.
    MemberId,
    "member id"
);
typed_id!(
    /// ID of a song.
    SongId,
    "song id"
);
typed_id!(
    /// ID of an arrangement (song version).
    ArrangementId,
    "arrangement id"
);
typed_id!(
    /// ID of a page; stable across reordering (page numbers are derived).
    PageId,
    "page id"
);
typed_id!(
    /// ID of a set (set list).
    SetId,
    "set id"
);
typed_id!(
    /// ID of one entry in a set; stable, distinct even when a song repeats.
    SetEntryId,
    "set entry id"
);
typed_id!(
    /// ID of a show.
    ShowId,
    "show id"
);
typed_id!(
    /// ID of one set slot in a show; distinct even when a set repeats.
    ShowSetEntryId,
    "show set entry id"
);
typed_id!(
    /// ID of a personal content record (ADR-0007).
    PersonalContentId,
    "personal content id"
);

#[cfg(test)]
mod tests {
    use super::*;

    const CANON: &str = "0193c3f0-0000-7000-8000-0000000000b1";

    #[test]
    fn parses_and_displays_canonical_form() {
        let id: SongId = CANON.parse().expect("canonical");
        assert_eq!(id.to_string(), CANON);
    }

    #[test]
    fn rejects_non_canonical_forms() {
        for bad in [
            "0193C3F0-0000-7000-8000-0000000000B1",
            "{0193c3f0-0000-7000-8000-0000000000b1}",
            "urn:uuid:0193c3f0-0000-7000-8000-0000000000b1",
            "0193c3f0000070008000000000000b1",
            "0193c3f00000700080000000000000b1",
            "0193c3f0-0000-7000-8000-0000000000g1",
            "0193c3f0_0000-7000-8000-0000000000b1",
            " 0193c3f0-0000-7000-8000-0000000000b1",
            "",
        ] {
            let err = bad.parse::<PageId>().expect_err(bad);
            assert_eq!(err.target, "page id");
        }
    }

    #[test]
    fn new_v7_is_version_7_and_round_trips() {
        let id = ShowId::new_v7();
        assert_eq!(id.as_uuid().get_version_num(), 7);
        let back: ShowId = id.to_string().parse().expect("round trip");
        assert_eq!(back, id);
    }

    #[test]
    fn serde_uses_the_canonical_string() {
        let id: BandId = CANON.parse().expect("canonical");
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, format!("\"{CANON}\""));
        let back: BandId = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, id);
        assert!(
            serde_json::from_str::<BandId>("\"0193C3F0-0000-7000-8000-0000000000B1\"").is_err()
        );
    }
}
