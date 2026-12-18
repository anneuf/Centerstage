//! Musical keys (`{tonic, mode}`) with English and German (legacy) input notation.
//!
//! Canonical output is always English: `C`, `F#`, `Bb`, `Em`, `C#m`, `Ebm`.
//!
//! **The `B` ambiguity:** in English notation `B` is B natural; in German notation `B` is B flat
//! and B natural is written `H`. A string such as `"B"` or `"Bm"` therefore cannot be interpreted
//! without knowing the notation. [`MusicalKey::parse`] takes an explicit [`KeyNotation`];
//! [`MusicalKey::parse_auto`] treats input starting with `H` as German and everything else as
//! English, so it reads `"B"` as B natural. Importers that know their source is German must use
//! [`KeyNotation::German`].

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ParseError;

/// Natural note letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Letter {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
}

impl Letter {
    fn as_char(self) -> char {
        match self {
            Letter::A => 'A',
            Letter::B => 'B',
            Letter::C => 'C',
            Letter::D => 'D',
            Letter::E => 'E',
            Letter::F => 'F',
            Letter::G => 'G',
        }
    }
}

/// Accidental of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Accidental {
    Natural,
    Sharp,
    Flat,
}

/// A pitch class spelled as letter + accidental (spelling is preserved: `F#` is not `Gb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Note {
    pub letter: Letter,
    pub accidental: Accidental,
}

/// Major or minor (serialized as `"major"` / `"minor"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Major,
    Minor,
}

/// Key notation: how keys are typed and shown (storage is always English). Also the band
/// setting `settings.key_notation` (ADR-0018), serialized as `"english"` / `"german"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum KeyNotation {
    /// `B` = B natural, `Bb` = B flat; `H` is rejected.
    #[default]
    English,
    /// `H` = B natural, `B` = B flat (legacy data); `B` with an accidental is rejected as
    /// ambiguous. Other letters and accidentals as in English.
    German,
}

impl KeyNotation {
    /// Both notations, in contract order.
    pub const ALL: [KeyNotation; 2] = [KeyNotation::English, KeyNotation::German];

    /// `true` for the default ([`KeyNotation::English`]). Serializers omit the band setting
    /// then, so data written before ADR-0018 keeps its bytes and content hashes.
    #[must_use]
    #[allow(clippy::trivially_copy_pass_by_ref)] // signature required by `skip_serializing_if`
    pub fn is_english(&self) -> bool {
        *self == KeyNotation::English
    }
}

/// A musical key, e.g. E minor (contract: `{"tonic": "E", "mode": "minor"}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct MusicalKey {
    pub tonic: Note,
    pub mode: Mode,
}

const KEY: &str = "musical key";
const NOTE: &str = "note";

/// Parses `<letter>[accidental]` at the start of `s`; returns the note and the rest.
fn parse_note<'a>(
    s: &'a str,
    notation: KeyNotation,
    target: &'static str,
    input: &str,
) -> Result<(Note, &'a str), ParseError> {
    let mut chars = s.chars();
    let first = chars
        .next()
        .ok_or_else(|| ParseError::new(target, input, "empty"))?;
    let after_letter = chars.as_str();
    let mut acc_chars = after_letter.chars();
    let (acc, rest) = match acc_chars.next() {
        Some('#' | '♯') => (Accidental::Sharp, acc_chars.as_str()),
        Some('b' | '♭') => (Accidental::Flat, acc_chars.as_str()),
        _ => (Accidental::Natural, after_letter),
    };
    let letter = match first {
        'A' => Letter::A,
        'C' => Letter::C,
        'D' => Letter::D,
        'E' => Letter::E,
        'F' => Letter::F,
        'G' => Letter::G,
        'B' => match notation {
            KeyNotation::English => Letter::B,
            KeyNotation::German => {
                if acc != Accidental::Natural {
                    return Err(ParseError::new(
                        target,
                        input,
                        "German 'B' already means B flat; an extra accidental is ambiguous",
                    ));
                }
                return Ok((
                    Note {
                        letter: Letter::B,
                        accidental: Accidental::Flat,
                    },
                    rest,
                ));
            }
        },
        'H' => match notation {
            KeyNotation::German => Letter::B,
            KeyNotation::English => {
                return Err(ParseError::new(
                    target,
                    input,
                    "'H' is German notation; parse with KeyNotation::German",
                ));
            }
        },
        _ => {
            return Err(ParseError::new(
                target,
                input,
                "expected a note letter A-G (or H in German notation)",
            ));
        }
    };
    Ok((
        Note {
            letter,
            accidental: acc,
        },
        rest,
    ))
}

impl MusicalKey {
    /// Parses a key such as `C`, `F#`, `Bb`, `Em`, `C#m`, `Ebm` (also `♯`/`♭`); with
    /// [`KeyNotation::German`] also `H`, `Hm` (B natural) and `B`, `Bm` (B flat).
    /// Leading/trailing whitespace is ignored. Suffix `m` = minor, none = major.
    pub fn parse(s: &str, notation: KeyNotation) -> Result<Self, ParseError> {
        let trimmed = s.trim();
        let (tonic, rest) = parse_note(trimmed, notation, KEY, s)?;
        let mode = match rest {
            "" => Mode::Major,
            "m" => Mode::Minor,
            _ => {
                return Err(ParseError::new(
                    KEY,
                    s,
                    "expected nothing (major) or 'm' (minor) after the note",
                ));
            }
        };
        Ok(Self { tonic, mode })
    }

    /// Parses with German notation if the input starts with `H`, English otherwise. Note: `"B"`
    /// is read as B natural (English); see the module documentation.
    pub fn parse_auto(s: &str) -> Result<Self, ParseError> {
        let notation = if s.trim_start().starts_with('H') {
            KeyNotation::German
        } else {
            KeyNotation::English
        };
        Self::parse(s, notation)
    }
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.letter.as_char())?;
        match self.accidental {
            Accidental::Natural => Ok(()),
            Accidental::Sharp => f.write_str("#"),
            Accidental::Flat => f.write_str("b"),
        }
    }
}

impl FromStr for Note {
    type Err = ParseError;
    /// Canonical English form only (`C`, `F#`, `Bb`); used for the serialized `tonic`.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let (note, rest) = parse_note(s, KeyNotation::English, NOTE, s)?;
        if !rest.is_empty() {
            return Err(ParseError::new(
                NOTE,
                s,
                "unexpected characters after the note",
            ));
        }
        Ok(note)
    }
}

crate::error::serde_as_string!(Note, "a note such as \"C\", \"F#\" or \"Bb\"");

impl fmt::Display for MusicalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.tonic)?;
        if self.mode == Mode::Minor {
            f.write_str("m")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(s: &str) -> String {
        MusicalKey::parse(s, KeyNotation::English)
            .expect(s)
            .to_string()
    }

    fn de(s: &str) -> String {
        MusicalKey::parse(s, KeyNotation::German)
            .expect(s)
            .to_string()
    }

    #[test]
    fn parses_english_forms() {
        assert_eq!(en("C"), "C");
        assert_eq!(en("F#"), "F#");
        assert_eq!(en("Bb"), "Bb");
        assert_eq!(en("Em"), "Em");
        assert_eq!(en("C#m"), "C#m");
        assert_eq!(en("Ebm"), "Ebm");
        assert_eq!(en("B"), "B");
        assert_eq!(en("Bm"), "Bm");
        assert_eq!(en(" Am "), "Am");
    }

    #[test]
    fn parses_unicode_accidentals() {
        assert_eq!(en("F♯"), "F#");
        assert_eq!(en("E♭m"), "Ebm");
    }

    #[test]
    fn german_h_and_b() {
        assert_eq!(de("H"), "B");
        assert_eq!(de("Hm"), "Bm");
        assert_eq!(de("B"), "Bb");
        assert_eq!(de("Bm"), "Bbm");
        assert_eq!(de("Em"), "Em");
        assert_eq!(de("F#"), "F#");
        let k = MusicalKey::parse("Hm", KeyNotation::German).expect("Hm");
        assert_eq!(k.tonic.letter, Letter::B);
        assert_eq!(k.tonic.accidental, Accidental::Natural);
        assert_eq!(k.mode, Mode::Minor);
    }

    #[test]
    fn german_b_with_accidental_is_rejected() {
        assert!(MusicalKey::parse("Bb", KeyNotation::German).is_err());
        assert!(MusicalKey::parse("B#", KeyNotation::German).is_err());
    }

    #[test]
    fn english_rejects_h() {
        let err = MusicalKey::parse("H", KeyNotation::English).expect_err("H in English");
        assert!(err.reason.contains("German"));
    }

    #[test]
    fn auto_detects_h_and_reads_b_as_english() {
        assert_eq!(MusicalKey::parse_auto("H").expect("H").to_string(), "B");
        assert_eq!(MusicalKey::parse_auto("Hm").expect("Hm").to_string(), "Bm");
        assert_eq!(MusicalKey::parse_auto("B").expect("B").to_string(), "B");
        assert_eq!(MusicalKey::parse_auto("Bb").expect("Bb").to_string(), "Bb");
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["120", "", "  ", "c", "X", "Emaj", "E m", "C##", "Em7", "m"] {
            let err = MusicalKey::parse_auto(bad).expect_err(bad);
            assert_eq!(err.target, "musical key");
        }
        let err = MusicalKey::parse("120", KeyNotation::German).expect_err("120");
        assert!(err.to_string().contains("note letter"), "{err}");
    }

    #[test]
    fn note_from_str_is_canonical_english_only() {
        assert_eq!("Bb".parse::<Note>().expect("Bb").to_string(), "Bb");
        assert!("H".parse::<Note>().is_err());
        assert!("Em".parse::<Note>().is_err());
    }

    #[test]
    fn serde_matches_contract() {
        let k = MusicalKey::parse("Em", KeyNotation::English).expect("Em");
        let json = serde_json::to_string(&k).expect("serialize");
        assert_eq!(json, r#"{"tonic":"E","mode":"minor"}"#);
        let back: MusicalKey =
            serde_json::from_str(r#"{"mode":"major","tonic":"F#"}"#).expect("deserialize");
        assert_eq!(back.to_string(), "F#");
        assert!(serde_json::from_str::<MusicalKey>(r#"{"mode":"major","tonic":"H"}"#).is_err());
    }
}
