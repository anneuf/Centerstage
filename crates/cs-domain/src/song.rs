//! Song record, tempo ([`Bpm`]) and [`TimeSignature`].
//!
//! Unknown metadata stays `None`; nothing here invents defaults (no "4:00", no "120 BPM").

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ParseError, ValidationError};
use crate::id::{ArrangementId, BandId, SongId};
use crate::key::MusicalKey;

/// Maximum song title length in characters (Unicode scalar values).
pub const MAX_TITLE_CHARS: usize = 200;
/// Allowed song duration in seconds (inclusive).
pub const DURATION_RANGE_S: (u32, u32) = (1, 7200);
/// Maximum tag length in characters.
pub const MAX_TAG_CHARS: usize = 50;

/// Tempo in beats per minute, 20–400 with at most two fractional digits, stored exactly as
/// hundredths. Parses/prints `128`, `92.5`, `92.25`; serialized as a JSON number (`128`,
/// `92.5`) per the band repository format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bpm(u32);

impl Bpm {
    /// Slowest allowed tempo, in hundredths (20 BPM).
    pub const MIN_HUNDREDTHS: u32 = 2_000;
    /// Fastest allowed tempo, in hundredths (400 BPM).
    pub const MAX_HUNDREDTHS: u32 = 40_000;

    /// Creates a tempo from hundredths of a BPM (`9250` = 92.5 BPM); rejects values outside
    /// 20–400 BPM.
    pub fn from_hundredths(hundredths: u32) -> Result<Self, ParseError> {
        if (Self::MIN_HUNDREDTHS..=Self::MAX_HUNDREDTHS).contains(&hundredths) {
            Ok(Self(hundredths))
        } else {
            Err(ParseError::new(
                "bpm",
                &format!("{}", Hundredths(hundredths)),
                "must be between 20 and 400",
            ))
        }
    }

    /// Hundredths of a BPM.
    #[must_use]
    pub const fn hundredths(self) -> u32 {
        self.0
    }

    /// Approximate value as a float (for display maths only; never store it).
    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from(self.0) / 100.0
    }

    fn from_f64(v: f64) -> Result<Self, String> {
        if !v.is_finite() || v < 0.0 || v > f64::from(u32::MAX) / 100.0 {
            return Err(format!("{v} is not a valid BPM"));
        }
        let scaled = v * 100.0;
        let rounded = scaled.round();
        if (scaled - rounded).abs() > 1e-6 {
            return Err(format!("{v}: at most 2 fractional digits allowed"));
        }
        // In range 0..=u32::MAX and integral (checked above), so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let h = rounded as u32;
        Self::from_hundredths(h).map_err(|e| e.to_string())
    }
}

/// Formats hundredths as a decimal without trailing zeros.
struct Hundredths(u32);

impl fmt::Display for Hundredths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let int = self.0 / 100;
        let frac = self.0 % 100;
        match frac {
            0 => write!(f, "{int}"),
            _ if frac.is_multiple_of(10) => write!(f, "{int}.{}", frac / 10),
            _ => write!(f, "{int}.{frac:02}"),
        }
    }
}

impl fmt::Display for Bpm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Hundredths(self.0).fmt(f)
    }
}

impl FromStr for Bpm {
    type Err = ParseError;
    /// Accepts `<digits>` or `<digits>.<1-2 digits>`; no sign, exponent or whitespace.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = |reason: &str| ParseError::new("bpm", s, reason);
        let (int, frac) = match s.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (s, None),
        };
        if int.is_empty() || int.len() > 3 || !int.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err("expected a number such as 128 or 92.5"));
        }
        let mut hundredths: u32 = int
            .parse::<u32>()
            .map_err(|_| err("expected a number such as 128 or 92.5"))?
            * 100;
        if let Some(frac) = frac {
            if frac.is_empty() || frac.len() > 2 || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return Err(err("expected 1 or 2 digits after the decimal point"));
            }
            let digits: u32 = frac
                .parse()
                .map_err(|_| err("expected 1 or 2 digits after the decimal point"))?;
            hundredths += if frac.len() == 1 { digits * 10 } else { digits };
        }
        Self::from_hundredths(hundredths).map_err(|_| err("must be between 20 and 400"))
    }
}

impl Serialize for Bpm {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(100) {
            serializer.serialize_u32(self.0 / 100)
        } else {
            serializer.serialize_f64(self.as_f64())
        }
    }
}

impl<'de> Deserialize<'de> for Bpm {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Bpm;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number between 20 and 400 with at most 2 fractional digits")
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Bpm, E> {
                let h = v
                    .checked_mul(100)
                    .and_then(|h| u32::try_from(h).ok())
                    .ok_or_else(|| E::custom(format!("{v} is not a valid BPM")))?;
                Bpm::from_hundredths(h).map_err(E::custom)
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Bpm, E> {
                let u =
                    u64::try_from(v).map_err(|_| E::custom(format!("{v} is not a valid BPM")))?;
                self.visit_u64(u)
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Bpm, E> {
                Bpm::from_f64(v).map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

/// Time signature `n/m`: `n` beats 1–32, note value `m` ∈ {1, 2, 4, 8, 16, 32}. Serialized as
/// the string `"n/m"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    beats: u8,
    note_value: u8,
}

impl TimeSignature {
    /// Allowed note values (denominator).
    pub const NOTE_VALUES: [u8; 6] = [1, 2, 4, 8, 16, 32];

    /// Creates a validated time signature.
    pub fn new(beats: u8, note_value: u8) -> Result<Self, ParseError> {
        let input = format!("{beats}/{note_value}");
        if !(1..=32).contains(&beats) {
            return Err(ParseError::new(
                "time signature",
                &input,
                "beats must be between 1 and 32",
            ));
        }
        if !Self::NOTE_VALUES.contains(&note_value) {
            return Err(ParseError::new(
                "time signature",
                &input,
                "note value must be 1, 2, 4, 8, 16 or 32",
            ));
        }
        Ok(Self { beats, note_value })
    }

    /// Numerator.
    #[must_use]
    pub const fn beats(self) -> u8 {
        self.beats
    }

    /// Denominator.
    #[must_use]
    pub const fn note_value(self) -> u8 {
        self.note_value
    }
}

impl fmt::Display for TimeSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.beats, self.note_value)
    }
}

impl FromStr for TimeSignature {
    type Err = ParseError;
    /// Strict `n/m` with plain decimal digits, no spaces, no leading zeros.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = || ParseError::new("time signature", s, "expected the form n/m, e.g. 4/4");
        let (n, m) = s.split_once('/').ok_or_else(err)?;
        let num = |p: &str| -> Result<u8, ParseError> {
            if p.is_empty()
                || p.len() > 2
                || p.starts_with('0')
                || !p.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(err());
            }
            p.parse().map_err(|_| err())
        };
        Self::new(num(n)?, num(m)?).map_err(|e| ParseError::new("time signature", s, e.reason))
    }
}

crate::error::serde_as_string!(TimeSignature, "a time signature such as \"4/4\"");

/// A song (contract `domain v0`, record `song/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Song {
    pub id: SongId,
    pub band_id: BandId,
    pub title: String,
    pub artist: Option<String>,
    pub duration_s: Option<u32>,
    pub key: Option<MusicalKey>,
    pub bpm: Option<Bpm>,
    pub time_signature: Option<TimeSignature>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    pub default_arrangement_id: ArrangementId,
    /// Unknown/extra metadata, kept as is.
    pub extra: BTreeMap<String, String>,
}

impl Song {
    /// A song with only the required fields; all metadata unknown.
    #[must_use]
    pub fn new(
        id: SongId,
        band_id: BandId,
        title: impl Into<String>,
        default_arrangement_id: ArrangementId,
    ) -> Self {
        Self {
            id,
            band_id,
            title: title.into(),
            artist: None,
            duration_s: None,
            key: None,
            bpm: None,
            time_signature: None,
            tags: Vec::new(),
            notes: None,
            default_arrangement_id,
            extra: BTreeMap::new(),
        }
    }

    /// Checks title (trimmed non-empty, ≤ 200 chars), duration (1–7200 s) and tags (non-empty,
    /// ≤ 50 chars, unique). Key, BPM and time signature are valid by construction.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("song.title", &self.title, Some(MAX_TITLE_CHARS));
        if let Some(d) = self.duration_s {
            e.range(
                "song.duration_s",
                u64::from(d),
                u64::from(DURATION_RANGE_S.0),
                u64::from(DURATION_RANGE_S.1),
            );
        }
        e.extend(validate_tags("song.tags", &self.tags));
        e.finish()
    }
}

fn validate_tags(path: &str, tags: &[String]) -> Errors {
    let mut e = Errors::new();
    let mut seen = BTreeSet::new();
    for (i, tag) in tags.iter().enumerate() {
        let p = format!("{path}[{i}]");
        e.required_text(&p, tag, Some(MAX_TAG_CHARS));
        // Duplicates are case-insensitive: "Rock" and "rock" are the same tag (owner decision).
        if !seen.insert(tag.trim().to_lowercase()) {
            e.push(
                p,
                crate::error::ValidationErrorKind::Duplicate { value: tag.clone() },
            );
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ValidationErrorKind as K;
    use crate::key::KeyNotation;
    use crate::test_ids::id;

    fn song() -> Song {
        Song::new(id(1), id(2), "Song A", id(3))
    }

    fn errors(s: &Song) -> Vec<ValidationError> {
        s.validate().expect_err("invalid song")
    }

    #[test]
    fn minimal_song_is_valid_and_unknowns_stay_none() {
        let s = song();
        assert!(s.validate().is_ok());
        assert_eq!(s.bpm, None);
        assert_eq!(s.duration_s, None);
        assert_eq!(s.key, None);
    }

    #[test]
    fn title_rules() {
        let mut s = song();
        s.title = "   ".into();
        assert_eq!(errors(&s)[0].kind, K::Empty);
        assert_eq!(errors(&s)[0].path, "song.title");
        s.title = "x".repeat(201);
        assert_eq!(
            errors(&s)[0].kind,
            K::TooLong {
                max: 200,
                actual: 201
            }
        );
        s.title = "ä".repeat(200);
        assert!(s.validate().is_ok());
    }

    #[test]
    fn duration_rules() {
        let mut s = song();
        for ok in [1, 7200] {
            s.duration_s = Some(ok);
            assert!(s.validate().is_ok());
        }
        for bad in [0, 7201] {
            s.duration_s = Some(bad);
            let e = errors(&s);
            assert_eq!(e[0].path, "song.duration_s");
            assert!(matches!(e[0].kind, K::OutOfRange { .. }));
        }
    }

    #[test]
    fn tag_rules() {
        let mut s = song();
        s.tags = vec!["rock".into(), "slow".into()];
        assert!(s.validate().is_ok());
        s.tags = vec!["rock".into(), " ".into(), "x".repeat(51), "rock".into()];
        let e = errors(&s);
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].path, "song.tags[1]");
        assert_eq!(e[0].kind, K::Empty);
        assert_eq!(
            e[1].kind,
            K::TooLong {
                max: 50,
                actual: 51
            }
        );
        assert_eq!(e[2].path, "song.tags[3]");
        assert!(matches!(e[2].kind, K::Duplicate { .. }));
    }

    #[test]
    fn duplicate_tags_ignore_case() {
        let mut s = song();
        s.tags = vec!["Rock".into(), "rock".into(), "Ärger".into(), "ÄRGER".into()];
        let e = errors(&s);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].path, "song.tags[1]");
        assert_eq!(
            e[0].kind,
            K::Duplicate {
                value: "rock".into()
            }
        );
        assert_eq!(e[1].path, "song.tags[3]");
    }

    #[test]
    fn present_but_empty_optional_text_is_allowed() {
        // Owner decision: an empty artist is stored as empty text, not rejected.
        let mut s = song();
        s.artist = Some(String::new());
        s.notes = Some(String::new());
        assert!(s.validate().is_ok());
    }

    #[test]
    fn collects_all_errors() {
        let mut s = song();
        s.title = String::new();
        s.duration_s = Some(0);
        s.tags = vec![String::new()];
        assert_eq!(errors(&s).len(), 3);
    }

    #[test]
    fn bpm_parse_and_display() {
        for (input, h, out) in [
            ("128", 12_800, "128"),
            ("92.5", 9_250, "92.5"),
            ("92.50", 9_250, "92.5"),
            ("92.25", 9_225, "92.25"),
            ("92.05", 9_205, "92.05"),
            ("20", 2_000, "20"),
            ("400", 40_000, "400"),
        ] {
            let b: Bpm = input.parse().expect(input);
            assert_eq!(b.hundredths(), h);
            assert_eq!(b.to_string(), out);
        }
    }

    #[test]
    fn bpm_rejects_out_of_range_and_bad_format() {
        for bad in [
            "19.99", "400.01", "0", "1000", "92.125", "92.", ".5", "-90", "+90", "1e2", " 90",
            "abc", "",
        ] {
            assert!(bad.parse::<Bpm>().is_err(), "{bad}");
        }
        assert!(Bpm::from_hundredths(1_999).is_err());
        assert!(Bpm::from_hundredths(40_001).is_err());
    }

    #[test]
    fn bpm_serde_is_a_number() {
        let b: Bpm = "128".parse().expect("128");
        assert_eq!(serde_json::to_string(&b).expect("ser"), "128");
        let b: Bpm = "92.5".parse().expect("92.5");
        assert_eq!(serde_json::to_string(&b).expect("ser"), "92.5");
        let b: Bpm = serde_json::from_str("92.25").expect("de");
        assert_eq!(b.hundredths(), 9_225);
        let b: Bpm = serde_json::from_str("128").expect("de");
        assert_eq!(b.hundredths(), 12_800);
        for bad in ["92.125", "10", "401", "-5", "\"128\""] {
            assert!(serde_json::from_str::<Bpm>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn time_signature_rules() {
        for ok in ["4/4", "3/4", "6/8", "7/8", "1/1", "32/32", "12/16"] {
            let t: TimeSignature = ok.parse().expect(ok);
            assert_eq!(t.to_string(), ok);
        }
        for bad in [
            "0/4", "33/4", "4/3", "4/0", "4/64", "4", "4/", "/4", "04/4", "4 / 4", "4/4/4", "a/4",
        ] {
            assert!(bad.parse::<TimeSignature>().is_err(), "{bad}");
        }
        assert!(TimeSignature::new(4, 4).is_ok());
        assert!(TimeSignature::new(0, 4).is_err());
        assert!(TimeSignature::new(4, 5).is_err());
    }

    #[test]
    fn serde_round_trip_matches_contract_field_names() {
        let mut s = song();
        s.bpm = Some("128".parse().expect("bpm"));
        s.duration_s = Some(225);
        s.key = Some(MusicalKey::parse("Em", KeyNotation::English).expect("key"));
        s.time_signature = Some("4/4".parse().expect("ts"));
        s.extra.insert("source".into(), "synthetic".into());
        let v = serde_json::to_value(&s).expect("ser");
        assert_eq!(v["bpm"], 128);
        assert_eq!(v["key"]["mode"], "minor");
        assert_eq!(v["key"]["tonic"], "E");
        assert_eq!(v["time_signature"], "4/4");
        assert!(v["artist"].is_null());
        let back: Song = serde_json::from_value(v).expect("de");
        assert_eq!(back, s);
    }
}
