//! Immutable binary assets (PDFs, images, licensed fonts), addressed by SHA-256.
//!
//! This crate never hashes or reads bytes; it only validates the metadata. The importer computes
//! and verifies the hash.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ParseError, ValidationError, ValidationErrorKind};
use crate::id::BandId;

/// Default maximum PDF size: 50 MiB (owner decision, ADR-0007; configurable).
pub const DEFAULT_PDF_LIMIT_BYTES: u64 = 50 * 1024 * 1024;

/// SHA-256 of the asset bytes as 64 lowercase hex characters (also the file name stem).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssetHash(String);

impl AssetHash {
    /// The hex string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AssetHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for AssetHash {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        if s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Ok(Self(s.to_owned()))
        } else {
            Err(ParseError::new(
                "asset hash",
                s,
                "expected 64 lowercase hex characters (SHA-256)",
            ))
        }
    }
}

crate::error::serde_as_string!(AssetHash, "a SHA-256 hash as 64 lowercase hex characters");

/// Validated asset type (serialized as the MIME type string).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum AssetMime {
    #[serde(rename = "application/pdf")]
    Pdf,
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/jpeg")]
    Jpeg,
    /// Licensed fonts only.
    #[serde(rename = "font/woff2")]
    Woff2,
}

impl AssetMime {
    /// File extension in the band repository (`assets/<hash>.<ext>`).
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            AssetMime::Pdf => "pdf",
            AssetMime::Png => "png",
            AssetMime::Jpeg => "jpg",
            AssetMime::Woff2 => "woff2",
        }
    }

    /// MIME type string.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            AssetMime::Pdf => "application/pdf",
            AssetMime::Png => "image/png",
            AssetMime::Jpeg => "image/jpeg",
            AssetMime::Woff2 => "font/woff2",
        }
    }

    /// Whether the asset can be used as an image element.
    #[must_use]
    pub const fn is_image(self) -> bool {
        matches!(self, AssetMime::Png | AssetMime::Jpeg)
    }
}

/// Asset metadata (record `asset/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Asset {
    pub hash: AssetHash,
    pub band_id: BandId,
    pub mime: AssetMime,
    pub size_bytes: u64,
    /// Original file name for display (no path).
    pub original_name: String,
    /// Required (≥ 1) for PDFs, absent for everything else.
    pub pdf_page_count: Option<u32>,
}

impl Asset {
    /// File extension (`pdf`, `png`, `jpg`, `woff2`).
    #[must_use]
    pub const fn extension(&self) -> &'static str {
        self.mime.extension()
    }

    /// File name in the repository: `<hash>.<ext>`.
    #[must_use]
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.hash, self.extension())
    }

    /// Checks size (> 0; PDFs ≤ `pdf_limit_bytes`, normally [`DEFAULT_PDF_LIMIT_BYTES`]), the
    /// PDF page count rule and the original name (non-empty, no `/` or `\`).
    pub fn validate(&self, pdf_limit_bytes: u64) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        if self.size_bytes == 0 {
            e.push("asset.size_bytes", ValidationErrorKind::Empty);
        }
        if self.mime == AssetMime::Pdf {
            if self.size_bytes > pdf_limit_bytes {
                e.push(
                    "asset.size_bytes",
                    ValidationErrorKind::PdfTooLarge {
                        limit_bytes: pdf_limit_bytes,
                        actual_bytes: self.size_bytes,
                    },
                );
            }
            if !matches!(self.pdf_page_count, Some(n) if n >= 1) {
                e.push(
                    "asset.pdf_page_count",
                    ValidationErrorKind::MissingPdfPageCount,
                );
            }
        } else if self.pdf_page_count.is_some() {
            e.push(
                "asset.pdf_page_count",
                ValidationErrorKind::UnexpectedPdfPageCount,
            );
        }
        e.required_text("asset.original_name", &self.original_name, None);
        if self.original_name.contains(['/', '\\']) {
            e.push(
                "asset.original_name",
                ValidationErrorKind::ContainsPathSeparator,
            );
        }
        e.finish()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::error::ValidationErrorKind as K;
    use crate::test_ids::id;

    pub(crate) fn hash(c: char) -> AssetHash {
        c.to_string().repeat(64).parse().expect("hash")
    }

    pub(crate) fn pdf(pages: u32) -> Asset {
        Asset {
            hash: hash('a'),
            band_id: id(1),
            mime: AssetMime::Pdf,
            size_bytes: 1_000,
            original_name: "synthetic.pdf".into(),
            pdf_page_count: Some(pages),
        }
    }

    fn kinds(a: &Asset) -> Vec<(String, ValidationErrorKind)> {
        a.validate(DEFAULT_PDF_LIMIT_BYTES)
            .expect_err("invalid")
            .into_iter()
            .map(|e| (e.path, e.kind))
            .collect()
    }

    #[test]
    fn hash_format() {
        assert!("0123456789abcdef".repeat(4).parse::<AssetHash>().is_ok());
        for bad in [
            "0123456789ABCDEF".repeat(4),
            "a".repeat(63),
            "a".repeat(65),
            "g".repeat(64),
            String::new(),
        ] {
            assert!(bad.parse::<AssetHash>().is_err(), "{bad}");
        }
    }

    #[test]
    fn valid_assets() {
        assert!(pdf(3).validate(DEFAULT_PDF_LIMIT_BYTES).is_ok());
        let mut a = pdf(1);
        a.size_bytes = DEFAULT_PDF_LIMIT_BYTES;
        assert!(a.validate(DEFAULT_PDF_LIMIT_BYTES).is_ok());
        let png = Asset {
            mime: AssetMime::Png,
            pdf_page_count: None,
            original_name: "image.png".into(),
            ..pdf(1)
        };
        assert!(png.validate(DEFAULT_PDF_LIMIT_BYTES).is_ok());
    }

    #[test]
    fn size_must_be_positive() {
        let mut a = pdf(1);
        a.size_bytes = 0;
        assert_eq!(kinds(&a), [("asset.size_bytes".into(), K::Empty)]);
    }

    #[test]
    fn pdf_size_limit_is_a_parameter() {
        let mut a = pdf(1);
        a.size_bytes = DEFAULT_PDF_LIMIT_BYTES + 1;
        assert!(matches!(kinds(&a)[0].1, K::PdfTooLarge { .. }));
        assert!(a.validate(DEFAULT_PDF_LIMIT_BYTES * 2).is_ok());
        // The limit applies to PDFs only.
        a.mime = AssetMime::Png;
        a.pdf_page_count = None;
        assert!(a.validate(DEFAULT_PDF_LIMIT_BYTES).is_ok());
    }

    #[test]
    fn pdf_page_count_rules() {
        let mut a = pdf(0);
        assert_eq!(kinds(&a)[0].1, K::MissingPdfPageCount);
        a.pdf_page_count = None;
        assert_eq!(kinds(&a)[0].1, K::MissingPdfPageCount);
        a.mime = AssetMime::Jpeg;
        a.pdf_page_count = Some(1);
        assert_eq!(kinds(&a)[0].1, K::UnexpectedPdfPageCount);
    }

    #[test]
    fn original_name_rules() {
        let mut a = pdf(1);
        a.original_name = " ".into();
        assert_eq!(kinds(&a)[0].1, K::Empty);
        for bad in ["dir/x.pdf", "dir\\x.pdf"] {
            a.original_name = bad.into();
            assert_eq!(kinds(&a)[0].1, K::ContainsPathSeparator);
        }
    }

    #[test]
    fn extensions_and_file_name() {
        assert_eq!(AssetMime::Pdf.extension(), "pdf");
        assert_eq!(AssetMime::Png.extension(), "png");
        assert_eq!(AssetMime::Jpeg.extension(), "jpg");
        assert_eq!(AssetMime::Woff2.extension(), "woff2");
        assert_eq!(pdf(1).file_name(), format!("{}.pdf", "a".repeat(64)));
    }

    #[test]
    fn serde_round_trip() {
        let a = pdf(2);
        let v = serde_json::to_value(&a).expect("ser");
        assert_eq!(v["mime"], "application/pdf");
        assert_eq!(serde_json::from_value::<Asset>(v).expect("de"), a);
    }
}
