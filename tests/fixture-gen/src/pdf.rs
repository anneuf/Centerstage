//! Minimal, deterministic PDF 1.4 files written by hand: N A4 pages, each with a header line
//! and a large page number (Helvetica, a standard font, nothing embedded). No timestamps, no
//! `/ID`, no `/Info`: the bytes depend only on the title and page count.
//!
//! [`inspect`] is a small structural verifier (header, cross-reference offsets, stream lengths,
//! page tree count) used by the tests; it only understands files of this shape.

use std::fmt::Write as _;

const A4: (u32, u32) = (595, 842);
const NUMBER_SIZE: u32 = 360;
/// Helvetica digit advance: 556/1000 em.
const DIGIT_PER_MILLE: u32 = 556;

/// Keeps printable ASCII except the PDF string delimiters; everything else becomes `?`.
fn pdf_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            if (c.is_ascii_graphic() && !matches!(c, '(' | ')' | '\\')) || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect()
}

fn content_stream(title: &str, page: u32, pages: u32) -> String {
    let number = page.to_string();
    let digits = u32::try_from(number.len()).unwrap_or(1);
    let width = digits * DIGIT_PER_MILLE * NUMBER_SIZE / 1000;
    let x = A4.0.saturating_sub(width) / 2;
    format!(
        "BT\n/F1 24 Tf\n56 790 Td\n({} - page {page} of {pages}) Tj\nET\nBT\n/F1 {NUMBER_SIZE} Tf\n{x} 300 Td\n({number}) Tj\nET\n",
        pdf_text(title)
    )
}

/// A valid PDF with `pages` pages (at least 1).
#[must_use]
pub fn synthetic_pdf(title: &str, pages: u32) -> Vec<u8> {
    let pages = pages.max(1);
    let mut out: Vec<u8> = Vec::new();
    // Header; the comment with high bytes marks the file as binary for transfer tools.
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets: Vec<usize> = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &str| {
        offsets.push(out.len());
        let n = offsets.len();
        out.extend_from_slice(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    };
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    obj(&mut out, "<< /Type /Catalog /Pages 2 0 R >>");
    obj(
        &mut out,
        &format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ),
    );
    obj(
        &mut out,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    for i in 0..pages {
        let content_id = 5 + 2 * i;
        obj(
            &mut out,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>",
                A4.0, A4.1
            ),
        );
        let stream = content_stream(title, i + 1, pages);
        obj(
            &mut out,
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        );
    }
    let xref_at = out.len();
    let size = offsets.len() + 1;
    let mut xref = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for off in &offsets {
        // Each entry is exactly 20 bytes.
        let _ = writeln!(xref, "{off:010} 00000 n ");
    }
    let _ = write!(
        xref,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n"
    );
    out.extend_from_slice(xref.as_bytes());
    out
}

/// What [`inspect`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfInfo {
    /// Pages in the page tree (`/Count`), equal to the number of page objects.
    pub page_count: u32,
    /// Objects in the cross-reference table (without entry 0).
    pub objects: usize,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

fn number_at(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let digits = bytes
        .get(at..)?
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let s = std::str::from_utf8(bytes.get(at..at + digits)?).ok()?;
    Some((s.parse().ok()?, at + digits))
}

/// Verifies the structure of a PDF written by [`synthetic_pdf`]: header and trailer,
/// `startxref` → `xref`, every cross-reference offset points at `<n> 0 obj`, every stream's
/// `/Length` matches, the page tree `/Count` equals the number of page objects, and no
/// varying metadata (`/ID`, `/CreationDate`, `/ModDate`) is present.
pub fn inspect(bytes: &[u8]) -> Result<PdfInfo, String> {
    if !bytes.starts_with(b"%PDF-1.") {
        return Err("missing %PDF header".into());
    }
    if !bytes.ends_with(b"%%EOF\n") {
        return Err("missing %%EOF trailer".into());
    }
    for forbidden in [&b"/ID"[..], b"/CreationDate", b"/ModDate"] {
        if find(bytes, forbidden, 0).is_some() {
            return Err(format!(
                "contains varying metadata {}",
                String::from_utf8_lossy(forbidden)
            ));
        }
    }
    let sx = rfind(bytes, b"startxref\n").ok_or("no startxref")?;
    let (xref_at, _) = number_at(bytes, sx + 10).ok_or("bad startxref offset")?;
    if !bytes[xref_at..].starts_with(b"xref\n0 ") {
        return Err(format!(
            "startxref {xref_at} does not point at the xref table"
        ));
    }
    let (size, after) = number_at(bytes, xref_at + 7).ok_or("bad xref size")?;
    let mut pos = after + 1;
    let entry = |i: usize| -> Result<&[u8], String> {
        bytes
            .get(pos + 20 * i..pos + 20 * (i + 1))
            .ok_or_else(|| format!("xref entry {i} truncated"))
    };
    if entry(0)? != b"0000000000 65535 f \n" {
        return Err("xref entry 0 is not the free-list head".into());
    }
    let mut obj_offsets = Vec::new();
    for i in 1..size {
        let e = entry(i)?;
        if !e.ends_with(b" 00000 n \n") {
            return Err(format!("xref entry {i} malformed"));
        }
        let (off, _) = number_at(e, 0).ok_or("bad xref offset")?;
        let header = format!("{i} 0 obj\n");
        if !bytes
            .get(off..)
            .is_some_and(|b| b.starts_with(header.as_bytes()))
        {
            return Err(format!("xref offset {off} of object {i} is wrong"));
        }
        obj_offsets.push(off);
    }
    pos += 20 * size;
    let trailer = &bytes[pos..];
    let size_entry = format!("/Size {size} ");
    if find(trailer, size_entry.as_bytes(), 0).is_none()
        || find(trailer, b"/Root 1 0 R", 0).is_none()
    {
        return Err("trailer lacks /Size or /Root".into());
    }
    // Streams.
    let mut from = 0;
    while let Some(l) = find(bytes, b"/Length ", from) {
        let (len, after) = number_at(bytes, l + 8).ok_or("bad /Length")?;
        if !bytes[after..].starts_with(b" >>\nstream\n") {
            return Err("unexpected stream dictionary".into());
        }
        let start = after + 11;
        if !bytes
            .get(start + len..)
            .is_some_and(|b| b.starts_with(b"endstream"))
        {
            return Err(format!("stream at {start}: /Length {len} is wrong"));
        }
        from = start + len;
    }
    // Page tree.
    let mut page_objects = 0u32;
    let mut from = 0;
    while let Some(p) = find(bytes, b"/Type /Page", from) {
        if bytes.get(p + 11) != Some(&b's') {
            page_objects += 1;
        }
        from = p + 11;
    }
    let count_at = find(bytes, b"/Count ", 0).ok_or("no /Count")?;
    let (count, _) = number_at(bytes, count_at + 7).ok_or("bad /Count")?;
    let count = u32::try_from(count).map_err(|_| "page count too large")?;
    if count != page_objects {
        return Err(format!("/Count {count} but {page_objects} page objects"));
    }
    Ok(PdfInfo {
        page_count: count,
        objects: obj_offsets.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_is_valid_for_several_page_counts() {
        for n in [1, 2, 4, 12] {
            let pdf = synthetic_pdf("Synthetic chart lorav", n);
            let info = inspect(&pdf).expect("valid structure");
            assert_eq!(info.page_count, n);
            assert_eq!(info.objects, 3 + 2 * n as usize);
        }
    }

    #[test]
    fn bytes_are_deterministic_and_title_dependent() {
        assert_eq!(synthetic_pdf("a", 3), synthetic_pdf("a", 3));
        assert_ne!(synthetic_pdf("a", 3), synthetic_pdf("b", 3));
        assert_ne!(synthetic_pdf("a", 3), synthetic_pdf("a", 4));
    }

    #[test]
    fn delimiters_and_non_ascii_are_replaced() {
        assert_eq!(pdf_text("a(b)c\\ü d"), "a?b?c?? d");
        let pdf = synthetic_pdf("x (y) ü", 1);
        assert!(inspect(&pdf).is_ok());
    }

    #[test]
    fn inspect_detects_a_shifted_offset() {
        let mut pdf = synthetic_pdf("t", 2);
        // Insert a byte inside object 1: every later offset is now wrong.
        pdf.insert(20, b' ');
        assert!(inspect(&pdf).is_err());
        let mut pdf = synthetic_pdf("t", 2);
        let at = find(&pdf, b"/Count 2", 0).expect("count");
        pdf[at + 7] = b'3';
        assert!(inspect(&pdf).is_err());
    }
}
