//! Checks uploaded bytes as a PNG or JPEG image and reads its pixel size from the header
//! (M3.6a, canvas pages). Nothing is decoded: the stage renderer (the webview) draws the image;
//! this check only makes sure the file is what it claims to be, is not too large, and gives the
//! UI the pixel size so it can place the image at its aspect ratio. No dependency: the two
//! headers are parsed by hand.
//!
//! # Rules
//!
//! - **Size:** not empty, at most [`MAX_IMAGE_BYTES`] (20 MiB).
//! - **PNG:** the 8-byte signature, then the `IHDR` chunk (length 13, CRC checked) with a
//!   width and height of 1 ..= 2³¹−1, a valid bit depth / colour type pair, compression 0,
//!   filter 0, interlace 0 or 1; the file must end with the `IEND` chunk (a cut-off upload is
//!   refused). Animated PNGs are PNGs (the stage shows them like a browser does).
//! - **JPEG:** `FF D8 FF`, then the marker segments are walked by their lengths up to the first
//!   start-of-frame. Baseline, extended sequential and progressive frames (`SOF0`–`SOF2`) are
//!   accepted; lossless, hierarchical and arithmetic-coded frames are refused as unsupported
//!   (webviews do not draw them). A scan or the end marker before any frame, a zero width,
//!   or a zero height (height defined later by `DNL`) is refused. Data after the image (some
//!   cameras append previews or videos) is ignored.
//! - **Pixel size:** at most [`MAX_IMAGE_SIDE_PX`] per side and [`MAX_IMAGE_PIXELS`] in total
//!   (an image the stage computer would need hundreds of MB to decode is refused).
//! - GIF, WebP, HEIC/AVIF, BMP and SVG are recognized and refused as unsupported; anything else
//!   is "not an image".

use std::fmt;

use cs_domain::asset::AssetMime;

/// Largest accepted image file: 20 MiB.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Largest accepted width or height in pixels.
pub const MAX_IMAGE_SIDE_PX: u32 = 16_384;
/// Largest accepted pixel count (width × height): 50 megapixels.
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const PNG_IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82];

/// What the check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// [`AssetMime::Png`] or [`AssetMime::Jpeg`].
    pub mime: AssetMime,
    pub width: u32,
    pub height: u32,
}

/// Why bytes are not accepted as an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageProblem {
    /// Zero bytes.
    Empty,
    /// Larger than the limit.
    TooLarge { size: u64, limit: u64 },
    /// Neither PNG nor JPEG nor a recognized other image type.
    NotAnImage,
    /// Another image type or a PNG/JPEG variant webviews do not draw (English detail).
    Unsupported(String),
    /// Damaged or incomplete (English detail).
    Malformed(String),
    /// More pixels than allowed.
    DimensionsTooLarge { width: u32, height: u32 },
}

impl ImageProblem {
    /// `image_empty`, `image_too_large`, `not_an_image`, `image_unsupported`,
    /// `image_malformed`, `image_dimensions_too_large`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty => "image_empty",
            Self::TooLarge { .. } => "image_too_large",
            Self::NotAnImage => "not_an_image",
            Self::Unsupported(_) => "image_unsupported",
            Self::Malformed(_) => "image_malformed",
            Self::DimensionsTooLarge { .. } => "image_dimensions_too_large",
        }
    }
}

impl fmt::Display for ImageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the file is empty"),
            Self::TooLarge { size, limit } => write!(
                f,
                "the image has {size} bytes; at most {limit} bytes ({} MiB) are allowed",
                limit / (1024 * 1024)
            ),
            Self::NotAnImage => f.write_str("the file is not a PNG or JPEG image"),
            Self::Unsupported(why) => write!(f, "the image cannot be used: {why}"),
            Self::Malformed(why) => write!(f, "the image is damaged or incomplete: {why}"),
            Self::DimensionsTooLarge { width, height } => write!(
                f,
                "the image has {width}×{height} pixels; at most {MAX_IMAGE_SIDE_PX} pixels per \
                 side and {MAX_IMAGE_PIXELS} pixels in total are allowed"
            ),
        }
    }
}

impl std::error::Error for ImageProblem {}

/// Checks `bytes` as a whole PNG or JPEG file (rules in the module documentation).
pub fn inspect(bytes: &[u8]) -> Result<ImageInfo, ImageProblem> {
    if bytes.is_empty() {
        return Err(ImageProblem::Empty);
    }
    let size = bytes.len() as u64;
    if size > MAX_IMAGE_BYTES {
        return Err(ImageProblem::TooLarge {
            size,
            limit: MAX_IMAGE_BYTES,
        });
    }
    let info = match header(bytes)? {
        Header::Png(info) => {
            if !bytes.ends_with(&PNG_IEND) {
                return Err(malformed(
                    "the PNG does not end with its IEND chunk (cut off?)",
                ));
            }
            info
        }
        Header::Jpeg(info) => info,
    };
    check_dimensions(info)
}

/// The pixel size of a stored image from the start of its file (`prefix`; the whole file if it
/// is short). `Ok(None)` = the prefix ends before the size information (read more and call
/// again). Used for [`crate::pdfs::AssetSummary`] of images already in the store: the full
/// check ran when the image was added.
pub fn dimensions(prefix: &[u8]) -> Result<Option<ImageInfo>, ImageProblem> {
    match header(prefix) {
        Ok(Header::Png(i) | Header::Jpeg(i)) => Ok(Some(i)),
        Err(HeaderError::Truncated) => Ok(None),
        Err(HeaderError::Problem(p)) => Err(p),
    }
}

enum Header {
    Png(ImageInfo),
    Jpeg(ImageInfo),
}

enum HeaderError {
    /// The bytes end before the size information.
    Truncated,
    Problem(ImageProblem),
}

impl From<HeaderError> for ImageProblem {
    fn from(e: HeaderError) -> Self {
        match e {
            HeaderError::Truncated => malformed("the file ends before the image size"),
            HeaderError::Problem(p) => p,
        }
    }
}

fn malformed(why: &str) -> ImageProblem {
    ImageProblem::Malformed(why.to_owned())
}

fn problem(p: ImageProblem) -> HeaderError {
    HeaderError::Problem(p)
}

fn header(bytes: &[u8]) -> Result<Header, HeaderError> {
    if bytes.starts_with(&PNG_SIGNATURE) {
        return png_header(bytes).map(Header::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return jpeg_header(bytes).map(Header::Jpeg);
    }
    if bytes.len() < PNG_SIGNATURE.len() && PNG_SIGNATURE.starts_with(bytes) {
        return Err(HeaderError::Truncated);
    }
    Err(problem(other_type(bytes)))
}

/// Recognizes common image types that are not accepted.
fn other_type(bytes: &[u8]) -> ImageProblem {
    let unsupported = |what: &str| {
        ImageProblem::Unsupported(format!("{what} images are not supported; use PNG or JPEG"))
    };
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return unsupported("GIF");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return unsupported("WebP");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        match &bytes[8..12] {
            b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1" => return unsupported("HEIC"),
            b"avif" | b"avis" => return unsupported("AVIF"),
            _ => {}
        }
    }
    if bytes.len() >= 26 && bytes.starts_with(b"BM") && bytes[6..10] == [0, 0, 0, 0] {
        return unsupported("BMP");
    }
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace() && *b != 0xEF && *b != 0xBB && *b != 0xBF)
        .unwrap_or(bytes.len());
    let text = &bytes[start..bytes.len().min(start + 256)];
    let lower: Vec<u8> = text.iter().map(u8::to_ascii_lowercase).collect();
    if lower.starts_with(b"<svg") || (lower.starts_with(b"<?xml") && contains(&lower, b"<svg")) {
        return unsupported("SVG");
    }
    ImageProblem::NotAnImage
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn be_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn png_header(bytes: &[u8]) -> Result<ImageInfo, HeaderError> {
    // Signature (8) + length (4) + "IHDR" (4) + data (13) + CRC (4).
    let Some(chunk) = bytes.get(8..33) else {
        return Err(HeaderError::Truncated);
    };
    if be_u32(&chunk[0..4]) != 13 || &chunk[4..8] != b"IHDR" {
        return Err(problem(malformed(
            "the PNG does not start with an IHDR chunk",
        )));
    }
    if crc32(&chunk[4..21]) != be_u32(&chunk[21..25]) {
        return Err(problem(malformed("the PNG header checksum is wrong")));
    }
    let data = &chunk[8..21];
    let (width, height) = (be_u32(&data[0..4]), be_u32(&data[4..8]));
    let (depth, colour) = (data[8], data[9]);
    let depth_ok = match colour {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        2 | 4 | 6 => matches!(depth, 8 | 16),
        _ => false,
    };
    // PNG sizes are 1 ..= 2^31 - 1.
    if width == 0 || height == 0 || width > 0x7FFF_FFFF || height > 0x7FFF_FFFF {
        return Err(problem(malformed("the PNG has an invalid size")));
    }
    if !depth_ok || data[10] != 0 || data[11] != 0 || data[12] > 1 {
        return Err(problem(malformed("the PNG header has invalid values")));
    }
    Ok(ImageInfo {
        mime: AssetMime::Png,
        width,
        height,
    })
}

fn jpeg_header(bytes: &[u8]) -> Result<ImageInfo, HeaderError> {
    let mut i = 2; // after SOI
    loop {
        // A marker: one or more 0xFF fill bytes, then the marker code.
        match bytes.get(i) {
            None => return Err(HeaderError::Truncated),
            Some(0xFF) => {}
            Some(_) => return Err(problem(malformed("the JPEG markers are damaged"))),
        }
        while bytes.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i) else {
            return Err(HeaderError::Truncated);
        };
        i += 1;
        match marker {
            // Stand-alone markers without a length (TEM, RST0–7).
            0x01 | 0xD0..=0xD7 => continue,
            0xD8 => return Err(problem(malformed("the JPEG has a second start marker"))),
            0xD9 => return Err(problem(malformed("the JPEG ends before its image size"))),
            0xDA => {
                return Err(problem(malformed(
                    "the JPEG has image data before its size",
                )));
            }
            0x00 => return Err(problem(malformed("the JPEG markers are damaged"))),
            _ => {}
        }
        let Some(len) = bytes.get(i..i + 2).map(be_u16) else {
            return Err(HeaderError::Truncated);
        };
        let len = usize::from(len);
        if len < 2 {
            return Err(problem(malformed(
                "the JPEG has a segment with an invalid length",
            )));
        }
        let is_frame = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_frame {
            if !matches!(marker, 0xC0..=0xC2) {
                return Err(problem(ImageProblem::Unsupported(
                    "lossless, hierarchical or arithmetic-coded JPEGs are not supported; save it \
                     as a standard JPEG"
                        .into(),
                )));
            }
            // Length (2), precision (1), height (2), width (2), components (1).
            let Some(frame) = bytes.get(i..i + 8) else {
                return Err(HeaderError::Truncated);
            };
            if len < 8 {
                return Err(problem(malformed("the JPEG frame header is too short")));
            }
            let height = u32::from(be_u16(&frame[3..5]));
            let width = u32::from(be_u16(&frame[5..7]));
            if height == 0 {
                return Err(problem(ImageProblem::Unsupported(
                    "the JPEG defines its height after the image data".into(),
                )));
            }
            if width == 0 || frame[7] == 0 {
                return Err(problem(malformed("the JPEG has an invalid size")));
            }
            return Ok(ImageInfo {
                mime: AssetMime::Jpeg,
                width,
                height,
            });
        }
        i += len;
    }
}

fn check_dimensions(info: ImageInfo) -> Result<ImageInfo, ImageProblem> {
    let pixels = u64::from(info.width) * u64::from(info.height);
    if info.width > MAX_IMAGE_SIDE_PX
        || info.height > MAX_IMAGE_SIDE_PX
        || pixels > MAX_IMAGE_PIXELS
    {
        return Err(ImageProblem::DimensionsTooLarge {
            width: info.width,
            height: info.height,
        });
    }
    Ok(info)
}

/// CRC-32 (ISO-HDLC, as in PNG), bitwise: only used for the 17 bytes of the `IHDR` chunk.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Synthetic image files for tests (headers only plus filler; never decoded by these tests).
#[doc(hidden)]
pub mod synthetic {
    use super::{PNG_IEND, PNG_SIGNATURE, crc32};

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).expect("small").to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    /// A structurally complete PNG header of `width`×`height` (8-bit RGBA) with a tag in a
    /// text chunk (different tags → different bytes/hashes) and an empty `IDAT`.
    #[must_use]
    pub fn png(width: u32, height: u32, tag: &str) -> Vec<u8> {
        let mut out = PNG_SIGNATURE.to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        let mut text = b"Comment\0".to_vec();
        text.extend_from_slice(tag.as_bytes());
        chunk(&mut out, b"tEXt", &text);
        chunk(
            &mut out,
            b"IDAT",
            &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
        );
        out.extend_from_slice(&PNG_IEND);
        out
    }

    /// A JPEG with an APP0 (JFIF) segment, a comment segment of `comment_len` bytes (pushes
    /// the frame header further into the file), a baseline frame header of
    /// `width`×`height`, and an end marker.
    #[must_use]
    pub fn jpeg(width: u16, height: u16, comment_len: usize) -> Vec<u8> {
        jpeg_with_frame(0xC0, width, height, comment_len)
    }

    /// Like [`jpeg`] with another start-of-frame marker (`0xC0`–`0xCF`).
    #[must_use]
    pub fn jpeg_with_frame(sof: u8, width: u16, height: u16, comment_len: usize) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        out.extend_from_slice(&[
            0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
            0x00, 0x01, 0x00, 0x00,
        ]);
        let mut rest = comment_len;
        while rest > 0 {
            let n = rest.min(65_533);
            out.extend_from_slice(&[0xFF, 0xFE]);
            out.extend_from_slice(&u16::try_from(n + 2).expect("small").to_be_bytes());
            out.extend(std::iter::repeat_n(b'c', n));
            rest -= n;
        }
        out.extend_from_slice(&[0xFF, sof, 0x00, 0x11, 0x08]);
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        out.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x00, 0xFF, 0xD9]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::synthetic::{jpeg, jpeg_with_frame, png};
    use super::*;

    fn code(bytes: &[u8]) -> &'static str {
        inspect(bytes).expect_err("refused").code()
    }

    #[test]
    fn crc_matches_the_png_reference() {
        // CRC of "IEND" with no data is the constant at the end of every PNG.
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn png_size_from_the_header() {
        let info = inspect(&png(640, 480, "a")).expect("png");
        assert_eq!(
            info,
            ImageInfo {
                mime: AssetMime::Png,
                width: 640,
                height: 480
            }
        );
        assert_eq!(
            dimensions(&png(3, 7, "b")[..40]).expect("ok"),
            Some(ImageInfo {
                mime: AssetMime::Png,
                width: 3,
                height: 7
            })
        );
        assert_eq!(dimensions(&png(3, 7, "b")[..20]).expect("ok"), None);
        assert_eq!(dimensions(&PNG_SIGNATURE[..3]).expect("ok"), None);
    }

    #[test]
    fn png_refusals() {
        let good = png(10, 10, "x");
        // Cut off: no IEND at the end.
        assert_eq!(code(&good[..good.len() - 1]), "image_malformed");
        assert_eq!(code(&good[..30]), "image_malformed");
        // Header checksum.
        let mut bad = good.clone();
        bad[20] ^= 1;
        assert_eq!(code(&bad), "image_malformed");
        // Zero width, invalid depth.
        assert_eq!(code(&png(0, 10, "x")), "image_malformed");
        let mut bad = png(10, 10, "x");
        bad[24] = 3; // bit depth 3
        let crc = crc32(&bad[12..29]);
        bad[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(code(&bad), "image_malformed");
        // Pixel limits.
        assert_eq!(
            code(&png(MAX_IMAGE_SIDE_PX + 1, 10, "x")),
            "image_dimensions_too_large"
        );
        assert_eq!(
            code(&png(10_000, 10_000, "x")),
            "image_dimensions_too_large"
        );
        assert!(inspect(&png(MAX_IMAGE_SIDE_PX, 3000, "x")).is_ok());
    }

    #[test]
    fn jpeg_size_from_the_frame_header() {
        let info = inspect(&jpeg(1920, 1080, 0)).expect("jpeg");
        assert_eq!(
            info,
            ImageInfo {
                mime: AssetMime::Jpeg,
                width: 1920,
                height: 1080
            }
        );
        // Behind 200 KB of other segments.
        let far = jpeg(800, 600, 200_000);
        assert_eq!(inspect(&far).expect("jpeg").width, 800);
        assert_eq!(dimensions(&far[..64 * 1024]).expect("ok"), None);
        assert_eq!(dimensions(&far).expect("ok").map(|i| i.height), Some(600));
        // Progressive and extended frames are fine.
        assert!(inspect(&jpeg_with_frame(0xC2, 10, 10, 0)).is_ok());
        assert!(inspect(&jpeg_with_frame(0xC1, 10, 10, 0)).is_ok());
        // Fill bytes before a marker, data after the end marker.
        let mut padded = jpeg(5, 6, 10);
        padded.insert(20, 0xFF);
        padded.extend_from_slice(b"appended video");
        assert_eq!(inspect(&padded).expect("jpeg").height, 6);
    }

    #[test]
    fn jpeg_refusals() {
        for sof in [0xC3, 0xC5, 0xC9, 0xCB, 0xCF] {
            assert_eq!(code(&jpeg_with_frame(sof, 10, 10, 0)), "image_unsupported");
        }
        assert_eq!(code(&jpeg(10, 0, 0)), "image_unsupported");
        assert_eq!(code(&jpeg(0, 10, 0)), "image_malformed");
        // Cut off before the frame header.
        let j = jpeg(10, 10, 1000);
        assert_eq!(code(&j[..500]), "image_malformed");
        // Scan / end before any frame.
        assert_eq!(code(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), "image_malformed");
        assert_eq!(code(&[0xFF, 0xD8, 0xFF, 0xD9]), "image_malformed");
        // Garbage instead of a marker.
        assert_eq!(
            code(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0x12]),
            "image_malformed"
        );
        // Segment length < 2.
        assert_eq!(code(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 1]), "image_malformed");
        assert_eq!(code(&jpeg(20_000, 10, 0)), "image_dimensions_too_large");
    }

    #[test]
    fn other_files() {
        assert_eq!(code(b""), "image_empty");
        assert_eq!(code(b"%PDF-1.7\n"), "not_an_image");
        assert_eq!(code(b"hello"), "not_an_image");
        assert_eq!(code(b"GIF89a\x01\x00\x01\x00"), "image_unsupported");
        assert_eq!(code(b"RIFF\x10\0\0\0WEBPVP8 "), "image_unsupported");
        assert_eq!(code(b"\0\0\0\x18ftypheic\0\0\0\0"), "image_unsupported");
        assert_eq!(code(b"\0\0\0\x18ftypavif\0\0\0\0"), "image_unsupported");
        assert_eq!(
            code(b"  <svg xmlns='http://www.w3.org/2000/svg'/>"),
            "image_unsupported"
        );
        assert_eq!(code(b"<?xml version='1.0'?><svg/>"), "image_unsupported");
        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 30]);
        assert_eq!(code(&bmp), "image_unsupported");
        let big = vec![0u8; usize::try_from(MAX_IMAGE_BYTES).expect("fits") + 1];
        assert_eq!(code(&big), "image_too_large");
    }
}
