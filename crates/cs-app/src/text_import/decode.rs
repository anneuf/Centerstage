//! Bytes → text for the text import: UTF-8 (with or without BOM), UTF-16 with a BOM, else
//! Windows-1252 (ADR-0013: "UTF-8, with Windows-1252 fallback"); binaries are refused.

use serde::Serialize;

use super::TextImportError;

/// Largest file the text import accepts (1 MiB; a song text is a few KiB).
pub const MAX_IMPORT_BYTES: usize = 1 << 20;

/// How the file was decoded (shown in the preview, ADR-0013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Encoding {
    /// UTF-8 without a byte order mark.
    #[serde(rename = "utf8")]
    Utf8,
    /// UTF-8 with a byte order mark (removed).
    #[serde(rename = "utf8_bom")]
    Utf8Bom,
    /// UTF-16 little endian with a byte order mark (Windows "Unicode").
    #[serde(rename = "utf16le")]
    Utf16Le,
    /// UTF-16 big endian with a byte order mark.
    #[serde(rename = "utf16be")]
    Utf16Be,
    /// Not valid UTF-8: read as Windows-1252 (the fallback).
    #[serde(rename = "windows1252")]
    Windows1252,
}

/// Windows-1252 code points of the bytes 0x80..=0x9F (the rest equals Latin-1). The five
/// undefined bytes map to the C1 control of the same value (as in the WHATWG encoding
/// standard); they are removed later as control characters, with a note.
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

/// Decodes `bytes` (see the module documentation). Refuses files over [`MAX_IMPORT_BYTES`],
/// files with NUL bytes or many control characters (binaries), and BOM-marked files that are
/// not valid in their encoding.
pub fn decode(bytes: &[u8]) -> Result<(String, Encoding), TextImportError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(TextImportError::TooLarge {
            size: bytes.len(),
            max: MAX_IMPORT_BYTES,
        });
    }
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        let text = std::str::from_utf8(rest).map_err(|e| {
            TextImportError::InvalidEncoding(format!(
                "the file starts with a UTF-8 byte order mark but is not valid UTF-8 \
                 (byte {})",
                e.valid_up_to() + 3
            ))
        })?;
        (text.to_owned(), Encoding::Utf8Bom)
    } else if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        (utf16(rest, u16::from_le_bytes)?, Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        (utf16(rest, u16::from_be_bytes)?, Encoding::Utf16Be)
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        (text.to_owned(), Encoding::Utf8)
    } else {
        (windows_1252(bytes), Encoding::Windows1252)
    };
    if looks_binary(&text) {
        return Err(TextImportError::Binary);
    }
    Ok((text, encoding))
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, TextImportError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(TextImportError::InvalidEncoding(
            "the file starts with a UTF-16 byte order mark but has an odd length".into(),
        ));
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|&c| unit(c));
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| {
            TextImportError::InvalidEncoding(
                "the file starts with a UTF-16 byte order mark but is not valid UTF-16".into(),
            )
        })
}

fn windows_1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => {
                char::from_u32(u32::from(CP1252_HIGH[usize::from(b - 0x80)])).unwrap_or('\u{FFFD}')
            }
            _ => char::from(b),
        })
        .collect()
}

/// A control character that is neither a line break nor a tab or form feed (those are layout).
pub(super) fn is_stray_control(c: char) -> bool {
    c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{0C}' | '\u{85}')
}

/// NUL anywhere, or more than 1 % stray control characters (and more than a handful).
fn looks_binary(text: &str) -> bool {
    if text.contains('\0') {
        return true;
    }
    let total = text.chars().count();
    let controls = text.chars().filter(|&c| is_stray_control(c)).count();
    controls > 4 && controls * 100 > total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_with_and_without_bom() {
        assert_eq!(
            decode("Grüße".as_bytes()).expect("utf8"),
            ("Grüße".to_owned(), Encoding::Utf8)
        );
        let mut bom = b"\xEF\xBB\xBF".to_vec();
        bom.extend_from_slice("Grüße".as_bytes());
        assert_eq!(
            decode(&bom).expect("bom"),
            ("Grüße".to_owned(), Encoding::Utf8Bom)
        );
        bom.push(0xFF);
        assert!(matches!(
            decode(&bom),
            Err(TextImportError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn windows_1252_fallback() {
        // "Grüße – €5" in Windows-1252.
        let bytes = b"Gr\xFC\xDFe \x96 \x805";
        assert_eq!(
            decode(bytes).expect("1252"),
            ("Grüße – €5".to_owned(), Encoding::Windows1252)
        );
    }

    #[test]
    fn utf16_with_bom() {
        let le: Vec<u8> = b"\xFF\xFE"
            .iter()
            .copied()
            .chain("Hé\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(
            decode(&le).expect("le"),
            ("Hé\n".to_owned(), Encoding::Utf16Le)
        );
        let be: Vec<u8> = b"\xFE\xFF"
            .iter()
            .copied()
            .chain("Hé".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(
            decode(&be).expect("be"),
            ("Hé".to_owned(), Encoding::Utf16Be)
        );
        assert!(matches!(
            decode(b"\xFF\xFEa"),
            Err(TextImportError::InvalidEncoding(_))
        ));
        // A lone surrogate.
        assert!(matches!(
            decode(b"\xFF\xFE\x00\xD8"),
            Err(TextImportError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn binaries_are_refused() {
        assert!(matches!(
            decode(b"%PDF-1.7\n\x00\x01\x02"),
            Err(TextImportError::Binary)
        ));
        // UTF-16 without a BOM has NUL bytes.
        let no_bom: Vec<u8> = "Hello".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(matches!(decode(&no_bom), Err(TextImportError::Binary)));
        let noisy: Vec<u8> = (0..100u8)
            .map(|i| if i % 5 == 0 { 0x01 } else { b'a' })
            .collect();
        assert!(matches!(decode(&noisy), Err(TextImportError::Binary)));
        // A few stray controls in a long text are not a binary.
        let mut text = "a".repeat(1000).into_bytes();
        text.extend_from_slice(b"\x01\x02");
        assert!(decode(&text).is_ok());
    }

    #[test]
    fn size_bound() {
        let big = vec![b'a'; MAX_IMPORT_BYTES + 1];
        assert!(matches!(
            decode(&big),
            Err(TextImportError::TooLarge { .. })
        ));
        assert!(decode(&vec![b'a'; MAX_IMPORT_BYTES]).is_ok());
    }
}
