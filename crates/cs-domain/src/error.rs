//! Error types shared by all domain modules.
//!
//! - [`ParseError`]: a string could not be parsed into a value type (ID, key, BPM, colour, ...).
//!   Value types validate on construction, so an invalid value cannot exist in memory.
//! - [`ValidationError`]: a rule on a record (song, page, set, ...) is violated. Validation
//!   functions collect **all** errors and return `Result<(), Vec<ValidationError>>`.

use std::fmt;

/// A string could not be parsed into a domain value type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// What was being parsed, e.g. `"musical key"`, `"song id"`.
    pub target: &'static str,
    /// The rejected input, verbatim.
    pub input: String,
    /// Human-readable reason (English; UI messages are localized elsewhere).
    pub reason: String,
}

impl ParseError {
    pub(crate) fn new(target: &'static str, input: &str, reason: impl Into<String>) -> Self {
        Self {
            target,
            input: input.to_owned(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid {} {:?}: {}",
            self.target, self.input, self.reason
        )
    }
}

impl std::error::Error for ParseError {}

/// One violated validation rule, located by a field path such as `song.bpm` or
/// `arrangement.page_ids[2]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    /// Field path relative to the validated record (`<record>.<field>[<index>]...`).
    pub path: String,
    /// The violated rule.
    pub kind: ValidationErrorKind,
}

/// The rule a [`ValidationError`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationErrorKind {
    /// Required text is empty or only whitespace, or a required list is empty.
    Empty,
    /// Text longer than allowed (counted in Unicode scalar values).
    TooLong { max: usize, actual: usize },
    /// Number outside the allowed inclusive range.
    OutOfRange { min: u64, max: u64, actual: u64 },
    /// Value occurs more than once where it must be unique.
    Duplicate { value: String },
    /// Text contains whitespace where none is allowed (e.g. chord symbols).
    ContainsWhitespace,
    /// Text contains `\n` or `\r`; page lines are explicit, never embedded line breaks.
    ContainsLineBreak,
    /// Text contains `/` or `\` (file names must not carry paths).
    ContainsPathSeparator,
    /// `PageDocument.schema` is not a supported version.
    UnsupportedSchema { found: String },
    /// Block type not allowed for the page layout (flow pages: lyrics only; canvas pages: canvas
    /// only).
    BlockNotAllowed {
        block: &'static str,
        layout: &'static str,
    },
    /// Chord anchor beyond the UTF-16 length of the line text.
    ChordAnchorOutOfRange { at: u32, line_len: u32 },
    /// Chord anchor points between the two halves of a UTF-16 surrogate pair.
    ChordAnchorSplitsSurrogatePair { at: u32 },
    /// Chords are not sorted by anchor.
    ChordsNotSorted,
    /// Two chords anchored at the same index.
    DuplicateChordAnchor { at: u32 },
    /// Width or height is zero.
    ZeroSize,
    /// A PDF asset has no page count.
    MissingPdfPageCount,
    /// A non-PDF asset carries a PDF page count.
    UnexpectedPdfPageCount,
    /// PDF larger than the configured limit.
    PdfTooLarge { limit_bytes: u64, actual_bytes: u64 },
    /// PDF page number beyond the asset's page count.
    PdfPageOutOfRange { page: u32, page_count: u32 },
    /// The supplied asset is not the one the value refers to.
    AssetMismatch,
    /// The referenced asset is not a PDF.
    NotAPdf,
    /// Not a normalised `https://` host address (`https://host[:port][/path]`, lowercase
    /// host, no trailing slash, no user info, query or fragment).
    NotAHostAddress,
}

impl fmt::Display for ValidationErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ValidationErrorKind as K;
        match self {
            K::Empty => write!(f, "must not be empty"),
            K::TooLong { max, actual } => {
                write!(f, "too long: {actual} characters, at most {max} allowed")
            }
            K::OutOfRange { min, max, actual } => {
                write!(f, "{actual} is outside the allowed range {min}..={max}")
            }
            K::Duplicate { value } => write!(f, "duplicate value {value:?}"),
            K::ContainsWhitespace => write!(f, "must not contain whitespace"),
            K::ContainsLineBreak => write!(f, "must not contain line breaks"),
            K::ContainsPathSeparator => write!(f, "must not contain '/' or '\\'"),
            K::UnsupportedSchema { found } => write!(f, "unsupported schema {found:?}"),
            K::BlockNotAllowed { block, layout } => {
                write!(f, "{block} blocks are not allowed on {layout} pages")
            }
            K::ChordAnchorOutOfRange { at, line_len } => write!(
                f,
                "chord anchor {at} is beyond the line length {line_len} (UTF-16 code units)"
            ),
            K::ChordAnchorSplitsSurrogatePair { at } => {
                write!(f, "chord anchor {at} splits a UTF-16 surrogate pair")
            }
            K::ChordsNotSorted => write!(f, "chords must be sorted by anchor"),
            K::DuplicateChordAnchor { at } => write!(f, "two chords anchored at {at}"),
            K::ZeroSize => write!(f, "width and height must be greater than zero"),
            K::MissingPdfPageCount => write!(f, "PDF assets need a page count of at least 1"),
            K::UnexpectedPdfPageCount => write!(f, "only PDF assets have a page count"),
            K::PdfTooLarge {
                limit_bytes,
                actual_bytes,
            } => write!(
                f,
                "PDF has {actual_bytes} bytes, the limit is {limit_bytes} bytes"
            ),
            K::PdfPageOutOfRange { page, page_count } => {
                write!(
                    f,
                    "PDF page {page} does not exist (the PDF has {page_count})"
                )
            }
            K::AssetMismatch => write!(f, "the supplied asset is not the referenced one"),
            K::NotAPdf => write!(f, "the referenced asset is not a PDF"),
            K::NotAHostAddress => write!(
                f,
                "not a normalised https:// address (lowercase host, no trailing slash)"
            ),
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.kind)
    }
}

impl std::error::Error for ValidationError {}

/// Collects validation errors; internal helper for the `validate` functions.
#[derive(Debug, Default)]
pub(crate) struct Errors(Vec<ValidationError>);

impl Errors {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn push(&mut self, path: impl Into<String>, kind: ValidationErrorKind) {
        self.0.push(ValidationError {
            path: path.into(),
            kind,
        });
    }

    /// Required single-line-or-not free text: trimmed non-empty, optionally length-limited.
    pub(crate) fn required_text(&mut self, path: &str, value: &str, max_chars: Option<usize>) {
        if value.trim().is_empty() {
            self.push(path, ValidationErrorKind::Empty);
            return;
        }
        if let Some(max) = max_chars {
            let actual = value.chars().count();
            if actual > max {
                self.push(path, ValidationErrorKind::TooLong { max, actual });
            }
        }
    }

    /// Range check for unsigned integers (inclusive).
    pub(crate) fn range(&mut self, path: &str, actual: u64, min: u64, max: u64) {
        if actual < min || actual > max {
            self.push(path, ValidationErrorKind::OutOfRange { min, max, actual });
        }
    }

    pub(crate) fn extend(&mut self, other: Errors) {
        self.0.extend(other.0);
    }

    pub(crate) fn finish(self) -> Result<(), Vec<ValidationError>> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(self.0)
        }
    }
}

/// Implements `Serialize`/`Deserialize` as a string via `Display`/`FromStr`.
macro_rules! serde_as_string {
    ($ty:ty, $expecting:literal) => {
        impl ::serde::Serialize for $ty {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $ty {
            fn deserialize<D: ::serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                struct V;
                impl ::serde::de::Visitor<'_> for V {
                    type Value = $ty;
                    fn expecting(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                        f.write_str($expecting)
                    }
                    fn visit_str<E: ::serde::de::Error>(self, v: &str) -> Result<$ty, E> {
                        v.parse::<$ty>().map_err(E::custom)
                    }
                }
                deserializer.deserialize_str(V)
            }
        }
    };
}
pub(crate) use serde_as_string;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_collects_all_and_finishes() {
        let mut e = Errors::new();
        e.required_text("a", "  ", None);
        e.required_text("b", "abcd", Some(3));
        e.range("c", 5, 1, 4);
        e.required_text("d", "ok", Some(3));
        let errs = e.finish().expect_err("three errors");
        assert_eq!(errs.len(), 3);
        assert_eq!(errs[0].kind, ValidationErrorKind::Empty);
        assert_eq!(
            errs[1].kind,
            ValidationErrorKind::TooLong { max: 3, actual: 4 }
        );
        assert_eq!(errs[2].path, "c");
        assert!(Errors::new().finish().is_ok());
    }

    #[test]
    fn display_includes_path_and_reason() {
        let e = ValidationError {
            path: "song.bpm".into(),
            kind: ValidationErrorKind::OutOfRange {
                min: 1,
                max: 2,
                actual: 3,
            },
        };
        assert_eq!(
            e.to_string(),
            "song.bpm: 3 is outside the allowed range 1..=2"
        );
        let p = ParseError::new("musical key", "120", "no note letter");
        assert_eq!(p.to_string(), "invalid musical key \"120\": no note letter");
    }
}
