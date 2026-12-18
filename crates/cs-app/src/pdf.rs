//! PDF inspection for uploads (M3.5a, ADR-0007 "Validation and limits"): checks that bytes are a
//! readable, unencrypted PDF and counts its pages, **without** rendering or interpreting it.
//!
//! The band repository and the stage take `pdf_page_count` from the asset record (written by
//! whoever added the asset; until M3.5a only the fixture generator); nothing in the code base
//! parsed PDFs before. The desktop now counts the pages itself, so the stored count is what
//! pdf.js will find on the stage (the snapshot builder refuses PDF views past that count).
//!
//! What is checked ([`inspect`]):
//!
//! - size: not empty, at most [`MAX_PDF_BYTES`] (50 MiB, the asset limit of the band
//!   repository and the stage import);
//! - signature: `%PDF-<major>.<minor>` within the first 1024 bytes (as PDF readers accept);
//! - end marker `%%EOF` within the last 1024 bytes (a truncated download is refused);
//! - not encrypted (`/Encrypt` in a trailer or cross-reference stream);
//! - the document catalog (`/Root`), its page tree (`/Pages`), the `/Count` of the tree, and
//!   a walk of the tree whose leaves must match `/Count` (cycles and absurd depths refused).
//!
//! How: a small tolerant object parser. Objects are found by scanning the file for
//! `<n> <g> obj` (streams are skipped by `/Length`, or by `endstream`), so a damaged
//! cross-reference table does not matter; a later definition of an object wins (incremental
//! updates). Compressed object streams (`/Type /ObjStm`, PDF 1.5+) are inflated with
//! `miniz_oxide` (`/FlateDecode` only, size-limited); other filters on object streams are
//! reported as unsupported. Nothing else is decoded: page contents, fonts and images are
//! pdf.js's job in the sandboxed renderer (ADR-0013).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Largest PDF accepted: the asset limit of the band repository and the stage import.
pub const MAX_PDF_BYTES: u64 = crate::assets::MAX_ASSET_BYTES;

/// Most pages a PDF may have (sanity limit; a 50 MiB file with more is not a sheet).
pub const MAX_PDF_PAGES: u32 = 100_000;

/// Where the signature and the end marker must be.
const HEADER_WINDOW: usize = 1024;
const EOF_WINDOW: usize = 1024;
/// Nesting depth of arrays/dictionaries and of the page tree.
const MAX_DEPTH: usize = 64;
/// Page tree nodes visited at most.
const MAX_TREE_NODES: usize = 1_000_000;

/// What [`inspect`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfInfo {
    /// From the signature, e.g. `1.7`.
    pub version: String,
    /// Leaves of the page tree (equal to its `/Count`), at least 1.
    pub page_count: u32,
}

/// Why bytes are not accepted as a PDF. [`PdfProblem::code`] is the stable code for the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfProblem {
    /// Zero bytes.
    Empty,
    /// Larger than the limit.
    TooLarge { size: u64, limit: u64 },
    /// No PDF signature (another file type).
    NotAPdf,
    /// Password-protected / encrypted.
    Encrypted,
    /// Damaged or incomplete (English detail).
    Malformed(String),
    /// A valid PDF feature this check cannot read (English detail).
    Unsupported(String),
}

impl PdfProblem {
    /// `pdf_empty`, `pdf_too_large`, `not_a_pdf`, `pdf_encrypted`, `pdf_malformed`,
    /// `pdf_unsupported`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty => "pdf_empty",
            Self::TooLarge { .. } => "pdf_too_large",
            Self::NotAPdf => "not_a_pdf",
            Self::Encrypted => "pdf_encrypted",
            Self::Malformed(_) => "pdf_malformed",
            Self::Unsupported(_) => "pdf_unsupported",
        }
    }
}

impl fmt::Display for PdfProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the file is empty"),
            Self::TooLarge { size, limit } => write!(
                f,
                "the PDF has {size} bytes; at most {limit} bytes ({} MiB) are allowed",
                limit / (1024 * 1024)
            ),
            Self::NotAPdf => f.write_str("the file is not a PDF"),
            Self::Encrypted => f.write_str(
                "the PDF is password-protected or encrypted; save an unprotected copy and add \
                 that",
            ),
            Self::Malformed(why) => write!(f, "the PDF is damaged or incomplete: {why}"),
            Self::Unsupported(why) => write!(f, "the PDF cannot be read: {why}"),
        }
    }
}

impl std::error::Error for PdfProblem {}

/// Size limits of the inspection (inflated object streams).
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// Bytes one inflated object stream may have.
    stream: usize,
    /// Bytes all inflated object streams together may have.
    total: usize,
}

const LIMITS: Limits = Limits {
    stream: 64 * 1024 * 1024,
    total: 256 * 1024 * 1024,
};

/// Checks `bytes` (see the module documentation) and counts the pages.
pub fn inspect(bytes: &[u8]) -> Result<PdfInfo, PdfProblem> {
    inspect_with(bytes, LIMITS)
}

fn inspect_with(bytes: &[u8], limits: Limits) -> Result<PdfInfo, PdfProblem> {
    if bytes.is_empty() {
        return Err(PdfProblem::Empty);
    }
    let size = bytes.len() as u64;
    if size > MAX_PDF_BYTES {
        return Err(PdfProblem::TooLarge {
            size,
            limit: MAX_PDF_BYTES,
        });
    }
    let (header_at, version) = signature(bytes).ok_or(PdfProblem::NotAPdf)?;
    let tail = &bytes[bytes.len().saturating_sub(EOF_WINDOW)..];
    if find(tail, b"%%EOF", 0).is_none() {
        return Err(PdfProblem::Malformed(
            "the end marker is missing (the file may be cut off)".into(),
        ));
    }
    let doc = Document::scan(bytes, header_at, limits)?;
    if doc.trailers.iter().any(|t| get(t, b"Encrypt").is_some()) {
        return Err(PdfProblem::Encrypted);
    }
    let page_count = doc.count_pages()?;
    Ok(PdfInfo {
        version,
        page_count,
    })
}

/// Offset of `%PDF-` in the first [`HEADER_WINDOW`] bytes and the version after it.
fn signature(bytes: &[u8]) -> Option<(usize, String)> {
    let window = &bytes[..bytes.len().min(HEADER_WINDOW)];
    let at = find(window, b"%PDF-", 0)?;
    let rest = bytes.get(at + 5..)?;
    let major = *rest.first()?;
    let dot = *rest.get(1)?;
    let minor = *rest.get(2)?;
    (major.is_ascii_digit() && dot == b'.' && minor.is_ascii_digit())
        .then(|| (at, format!("{}.{}", char::from(major), char::from(minor))))
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

// =============================================================================================
// Objects and lexer
// =============================================================================================

/// A PDF object as far as this check needs it (strings and reals are not kept).
#[derive(Debug, Clone, PartialEq)]
enum Obj {
    Null,
    Bool,
    Int(i64),
    Real,
    Name(Vec<u8>),
    Str,
    Array(Vec<Obj>),
    Dict(Dict),
    /// Indirect reference (object number; the generation is ignored).
    Ref(u32),
}

type Dict = Vec<(Vec<u8>, Obj)>;

/// Value of `key` in `dict` (the last one if a broken file repeats it).
fn get<'a>(dict: &'a Dict, key: &[u8]) -> Option<&'a Obj> {
    dict.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_regular(b: u8) -> bool {
    !is_ws(b) && !is_delim(b)
}

struct Lexer<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(b: &'a [u8], pos: usize) -> Self {
        Self { b, pos }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if is_ws(c) {
                self.pos += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn regular_token(&mut self) -> &'a [u8] {
        let start = self.pos;
        while self.peek().is_some_and(is_regular) {
            self.pos += 1;
        }
        &self.b[start..self.pos]
    }

    /// Skips whitespace and consumes `kw` if it is the next token.
    fn keyword(&mut self, kw: &[u8]) -> bool {
        self.skip_ws();
        let save = self.pos;
        if self.regular_token() == kw {
            true
        } else {
            self.pos = save;
            false
        }
    }

    /// An unsigned integer token (no sign, digits only).
    fn uint(&mut self) -> Option<u64> {
        let save = self.pos;
        let tok = self.regular_token();
        if !tok.is_empty()
            && tok.iter().all(u8::is_ascii_digit)
            && let Some(n) = std::str::from_utf8(tok).ok().and_then(|s| s.parse().ok())
        {
            return Some(n);
        }
        self.pos = save;
        None
    }

    fn parse(&mut self, depth: usize) -> Option<Obj> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        let c = self.peek()?;
        match c {
            b'/' => {
                self.pos += 1;
                Some(Obj::Name(self.regular_token().to_vec()))
            }
            b'<' if self.b.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;
                let mut dict = Dict::new();
                loop {
                    self.skip_ws();
                    if self.b[self.pos..].starts_with(b">>") {
                        self.pos += 2;
                        return Some(Obj::Dict(dict));
                    }
                    if self.peek()? != b'/' {
                        return None;
                    }
                    self.pos += 1;
                    let key = self.regular_token().to_vec();
                    let value = self.parse(depth + 1)?;
                    dict.push((key, value));
                }
            }
            b'<' => {
                self.pos += 1;
                loop {
                    let c = self.peek()?;
                    self.pos += 1;
                    if c == b'>' {
                        return Some(Obj::Str);
                    }
                    if !(c.is_ascii_hexdigit() || is_ws(c)) {
                        return None;
                    }
                }
            }
            b'(' => {
                self.pos += 1;
                let mut nesting = 1_usize;
                loop {
                    let c = self.peek()?;
                    self.pos += 1;
                    match c {
                        b'\\' => self.pos += 1,
                        b'(' => nesting += 1,
                        b')' => {
                            nesting -= 1;
                            if nesting == 0 {
                                return Some(Obj::Str);
                            }
                        }
                        _ => {}
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek()? == b']' {
                        self.pos += 1;
                        return Some(Obj::Array(items));
                    }
                    items.push(self.parse(depth + 1)?);
                }
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => self.number(),
            _ if is_regular(c) => match self.regular_token() {
                b"true" | b"false" => Some(Obj::Bool),
                b"null" => Some(Obj::Null),
                _ => None,
            },
            _ => None,
        }
    }

    /// A number, or an indirect reference `<n> <g> R`.
    fn number(&mut self) -> Option<Obj> {
        let tok = self.regular_token();
        let text = std::str::from_utf8(tok).ok()?;
        if text.contains('.') {
            return text.parse::<f64>().ok().map(|_| Obj::Real);
        }
        let n: i64 = text.parse().ok()?;
        if let Ok(num) = u32::try_from(n)
            && tok[0].is_ascii_digit()
        {
            let save = self.pos;
            self.skip_ws();
            if self.uint().is_some() {
                self.skip_ws();
                if self.peek() == Some(b'R')
                    && self.b.get(self.pos + 1).is_none_or(|c| !is_regular(*c))
                {
                    self.pos += 1;
                    return Some(Obj::Ref(num));
                }
            }
            self.pos = save;
        }
        Some(Obj::Int(n))
    }
}

/// `<n> <g> obj` at `at`: the object number and the position after `obj`.
fn object_header(b: &[u8], at: usize) -> Option<(u32, usize)> {
    let mut lx = Lexer::new(b, at);
    let num = u32::try_from(lx.uint()?).ok()?;
    if !lx.peek().is_some_and(is_ws) {
        return None;
    }
    lx.skip_ws();
    lx.uint()?;
    if !lx.peek().is_some_and(is_ws) {
        return None;
    }
    lx.skip_ws();
    (lx.regular_token() == b"obj").then_some((num, lx.pos))
}

// =============================================================================================
// Document
// =============================================================================================

/// Order of a definition: file position of the object (or of its object stream) and the index
/// inside the object stream (0 = not compressed). A larger order is a later definition.
type Order = (usize, usize);

struct Stream {
    order: usize,
    dict: Dict,
    start: usize,
    end: usize,
}

struct Document {
    objects: BTreeMap<u32, (Order, Obj)>,
    /// Trailer dictionaries and cross-reference stream dictionaries, in file order.
    trailers: Vec<Dict>,
}

impl Document {
    fn scan(b: &[u8], from: usize, limits: Limits) -> Result<Self, PdfProblem> {
        let mut objects: BTreeMap<u32, (Order, Obj)> = BTreeMap::new();
        let mut trailers: Vec<(usize, Dict)> = Vec::new();
        let mut streams: Vec<Stream> = Vec::new();
        let mut i = from;
        while i < b.len() {
            let boundary = i == 0 || !is_regular(b[i - 1]);
            if boundary
                && b[i].is_ascii_digit()
                && let Some((num, after)) = object_header(b, i)
            {
                let mut lx = Lexer::new(b, after);
                let Some(obj) = lx.parse(0) else {
                    // Unreadable object: skip it.
                    i = find(b, b"endobj", after).map_or(b.len(), |p| p + 6);
                    continue;
                };
                let mut next = lx.pos;
                if let Obj::Dict(dict) = &obj
                    && lx.keyword(b"stream")
                {
                    let (start, end, resume) = stream_bounds(b, lx.pos, dict);
                    streams.push(Stream {
                        order: i,
                        dict: dict.clone(),
                        start,
                        end,
                    });
                    next = resume;
                }
                define(&mut objects, num, (i, 0), obj);
                i = next.max(i + 1);
                continue;
            }
            if boundary && b[i..].starts_with(b"trailer") {
                let mut lx = Lexer::new(b, i + 7);
                if let Some(Obj::Dict(d)) = lx.parse(0) {
                    trailers.push((i, d));
                    i = lx.pos;
                    continue;
                }
            }
            i += 1;
        }

        let mut budget = limits.total;
        for s in &streams {
            let ty = get(&s.dict, b"Type");
            if ty == Some(&Obj::Name(b"XRef".to_vec())) {
                trailers.push((s.order, s.dict.clone()));
            } else if ty == Some(&Obj::Name(b"ObjStm".to_vec())) {
                let data = decode(&s.dict, &b[s.start..s.end], limits.stream, &mut budget)?;
                expand_object_stream(&mut objects, s, &data);
            }
        }
        trailers.sort_by_key(|(order, _)| *order);
        Ok(Self {
            objects,
            trailers: trailers.into_iter().map(|(_, d)| d).collect(),
        })
    }

    fn resolve<'a>(&'a self, mut obj: &'a Obj) -> Option<&'a Obj> {
        for _ in 0..16 {
            match obj {
                Obj::Ref(n) => obj = &self.objects.get(n)?.1,
                other => return Some(other),
            }
        }
        None
    }

    fn dict<'a>(&'a self, obj: &'a Obj) -> Option<&'a Dict> {
        match self.resolve(obj)? {
            Obj::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// The catalog: `/Root` of the last trailer that names one, else the last object with
    /// `/Type /Catalog`.
    fn catalog(&self) -> Option<&Dict> {
        if let Some(root) = self.trailers.iter().rev().find_map(|t| get(t, b"Root")) {
            return self.dict(root);
        }
        self.objects
            .values()
            .filter_map(|(order, o)| match o {
                Obj::Dict(d) if get(d, b"Type") == Some(&Obj::Name(b"Catalog".to_vec())) => {
                    Some((order, d))
                }
                _ => None,
            })
            .max_by_key(|(order, _)| **order)
            .map(|(_, d)| d)
    }

    fn count_pages(&self) -> Result<u32, PdfProblem> {
        let malformed = |m: &str| PdfProblem::Malformed(m.into());
        let catalog = self
            .catalog()
            .ok_or_else(|| malformed("the document catalog is missing"))?;
        let root = get(catalog, b"Pages").ok_or_else(|| malformed("the page tree is missing"))?;
        let root_dict = self
            .dict(root)
            .ok_or_else(|| malformed("the page tree is missing"))?;
        let declared = match get(root_dict, b"Count").and_then(|c| self.resolve(c)) {
            Some(Obj::Int(n)) => *n,
            _ => return Err(malformed("the page tree has no page count")),
        };

        let mut leaves: u64 = 0;
        let mut visited: BTreeSet<u32> = BTreeSet::new();
        let mut nodes = 0_usize;
        let mut stack: Vec<(&Obj, usize)> = vec![(root, 0)];
        while let Some((node, depth)) = stack.pop() {
            nodes += 1;
            if depth > MAX_DEPTH || nodes > MAX_TREE_NODES {
                return Err(malformed("the page tree is too deep or too large"));
            }
            if let Obj::Ref(n) = node
                && !visited.insert(*n)
            {
                return Err(malformed("the page tree contains a loop"));
            }
            let dict = self
                .dict(node)
                .ok_or_else(|| malformed("a page tree entry is missing"))?;
            let ty = get(dict, b"Type");
            let kids = get(dict, b"Kids").and_then(|k| self.resolve(k));
            let is_branch = ty == Some(&Obj::Name(b"Pages".to_vec()))
                || (ty != Some(&Obj::Name(b"Page".to_vec())) && kids.is_some());
            if is_branch {
                let Some(Obj::Array(kids)) = kids else {
                    return Err(malformed("a page tree node has no kids"));
                };
                stack.extend(kids.iter().map(|k| (k, depth + 1)));
            } else {
                leaves += 1;
                if leaves > u64::from(MAX_PDF_PAGES) {
                    return Err(PdfProblem::Unsupported(format!(
                        "it has more than {MAX_PDF_PAGES} pages"
                    )));
                }
            }
        }
        if leaves == 0 {
            return Err(malformed("it has no pages"));
        }
        if i64::try_from(leaves).ok() != Some(declared) {
            return Err(PdfProblem::Malformed(format!(
                "the page tree says {declared} pages but contains {leaves}"
            )));
        }
        u32::try_from(leaves).map_err(|_| malformed("too many pages"))
    }
}

/// Keeps the later definition of object `num`.
fn define(objects: &mut BTreeMap<u32, (Order, Obj)>, num: u32, order: Order, obj: Obj) {
    match objects.get(&num) {
        Some((existing, _)) if *existing > order => {}
        _ => {
            objects.insert(num, (order, obj));
        }
    }
}

/// Stream data bounds after the `stream` keyword at `pos`: `(start, end, resume)` where
/// `resume` is the position after `endstream`.
fn stream_bounds(b: &[u8], pos: usize, dict: &Dict) -> (usize, usize, usize) {
    let mut start = pos;
    if b[start..].starts_with(b"\r\n") {
        start += 2;
    } else if b[start..].starts_with(b"\n") || b[start..].starts_with(b"\r") {
        start += 1;
    }
    if let Some(Obj::Int(len)) = get(dict, b"Length")
        && let Ok(len) = usize::try_from(*len)
        && let Some(end) = start.checked_add(len)
        && end <= b.len()
    {
        let mut lx = Lexer::new(b, end);
        if lx.keyword(b"endstream") {
            return (start, end, lx.pos);
        }
    }
    match find(b, b"endstream", start) {
        Some(at) => {
            let mut end = at;
            if end > start && b[end - 1] == b'\n' {
                end -= 1;
            }
            if end > start && b[end - 1] == b'\r' {
                end -= 1;
            }
            (start, end, at + 9)
        }
        None => (start, b.len(), b.len()),
    }
}

/// Inflates a stream (no filter or `/FlateDecode` only). An unsupported filter is an error;
/// damaged compressed data gives an empty result (the objects are then missing).
fn decode(
    dict: &Dict,
    raw: &[u8],
    stream_limit: usize,
    budget: &mut usize,
) -> Result<Vec<u8>, PdfProblem> {
    let filters: Vec<&[u8]> = match get(dict, b"Filter") {
        None | Some(Obj::Null) => Vec::new(),
        Some(Obj::Name(n)) => vec![n.as_slice()],
        Some(Obj::Array(a)) => a
            .iter()
            .map(|f| match f {
                Obj::Name(n) => Ok(n.as_slice()),
                _ => Err(PdfProblem::Malformed("an invalid stream filter".into())),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(PdfProblem::Malformed("an invalid stream filter".into())),
    };
    let predictor = get(dict, b"DecodeParms").is_some_and(|p| match p {
        Obj::Dict(d) => matches!(get(d, b"Predictor"), Some(Obj::Int(n)) if *n > 1),
        _ => false,
    });
    if predictor {
        return Err(PdfProblem::Unsupported(
            "compressed objects use a predictor".into(),
        ));
    }
    let mut data = raw.to_vec();
    for f in filters {
        if f != b"FlateDecode" && f != b"Fl" {
            return Err(PdfProblem::Unsupported(format!(
                "compressed objects use the filter {}",
                String::from_utf8_lossy(f)
            )));
        }
        let limit = stream_limit.min(*budget);
        // Some writers produce a damaged zlib wrapper: retry as raw deflate (as PDF readers
        // do), unless the data was simply too large.
        let inflated = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, limit)
            .or_else(|e| {
                if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput {
                    return Err(e);
                }
                miniz_oxide::inflate::decompress_to_vec_with_limit(
                    data.get(2..).unwrap_or_default(),
                    limit,
                )
            });
        match inflated {
            Ok(out) => {
                *budget -= out.len();
                data = out;
            }
            Err(e) if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                return Err(PdfProblem::Unsupported(
                    "compressed objects are too large".into(),
                ));
            }
            Err(_) => return Ok(Vec::new()),
        }
    }
    Ok(data)
}

/// Defines the objects of an inflated object stream (`/N` pairs of number and offset, then
/// the objects from `/First`).
fn expand_object_stream(objects: &mut BTreeMap<u32, (Order, Obj)>, s: &Stream, data: &[u8]) {
    let (Some(Obj::Int(n)), Some(Obj::Int(first))) = (get(&s.dict, b"N"), get(&s.dict, b"First"))
    else {
        return;
    };
    let (Ok(n), Ok(first)) = (usize::try_from(*n), usize::try_from(*first)) else {
        return;
    };
    let Some(header) = data.get(..first) else {
        return;
    };
    let mut lx = Lexer::new(header, 0);
    for k in 0..n {
        lx.skip_ws();
        let Some(num) = lx.uint() else { return };
        lx.skip_ws();
        let Some(offset) = lx.uint() else { return };
        let (Ok(num), Ok(offset)) = (u32::try_from(num), usize::try_from(offset)) else {
            return;
        };
        let Some(at) = first.checked_add(offset) else {
            return;
        };
        if let Some(obj) = Lexer::new(data, at).parse(0) {
            define(objects, num, (s.order, k + 1), obj);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_fixture_gen::pdf::synthetic_pdf;

    /// A PDF written from object bodies (1-based object numbers), with an xref table and a
    /// trailer `trailer_extra` (e.g. `/Encrypt 9 0 R`).
    fn build(objects: &[&[u8]], trailer_extra: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
        );
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn synthetic_pdfs_are_counted() {
        for n in [1, 2, 5, 40] {
            let info = inspect(&synthetic_pdf("Synthetic sheet", n)).expect("valid");
            assert_eq!(info.page_count, n);
            assert_eq!(info.version, "1.4");
        }
    }

    #[test]
    fn nested_page_tree_with_strings_and_comments() {
        let pdf = build(
            &[
                b"<< /Type /Catalog /Pages 2 0 R % comment with 9 0 obj\n>>",
                b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 3 >>",
                b"<< /Type /Pages /Parent 2 0 R /Kids [5 0 R 6 0 R] /Count 2 >>",
                b"<< /Type /Page /Parent 2 0 R /T (a (nested) \\) string 7 0 obj) >>",
                b"<< /Type /Page /Parent 3 0 R /H <48656c6c6f> >>",
                b"<< /Type /Page /Parent 3 0 R /R [0 0 595.5 842] >>",
            ],
            "",
        );
        assert_eq!(inspect(&pdf).expect("valid").page_count, 3);
    }

    #[test]
    fn rejects_non_pdfs_empty_and_cut_off_files() {
        assert_eq!(inspect(b""), Err(PdfProblem::Empty));
        assert_eq!(inspect(b"\x89PNG\r\n\x1a\n...."), Err(PdfProblem::NotAPdf));
        assert_eq!(inspect(b"hello %PDF-x"), Err(PdfProblem::NotAPdf));
        let mut late = vec![b' '; HEADER_WINDOW];
        late.extend(synthetic_pdf("t", 1));
        assert_eq!(inspect(&late), Err(PdfProblem::NotAPdf));
        let pdf = synthetic_pdf("t", 3);
        let cut = &pdf[..pdf.len() / 2];
        assert_eq!(inspect(cut).map_err(|e| e.code()), Err("pdf_malformed"));
        // A small prefix before the signature is accepted (PDF readers do).
        let mut prefixed = b"junk\n".to_vec();
        prefixed.extend(&pdf);
        assert_eq!(inspect(&prefixed).expect("valid").page_count, 3);
    }

    #[test]
    fn too_large_is_refused_before_parsing() {
        let big = vec![0_u8; usize::try_from(MAX_PDF_BYTES).expect("size") + 1];
        assert!(matches!(inspect(&big), Err(PdfProblem::TooLarge { .. })));
    }

    #[test]
    fn encrypted_pdfs_are_refused() {
        let pdf = build(
            &[
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                b"<< /Type /Page /Parent 2 0 R >>",
                b"<< /Filter /Standard /V 2 /R 3 /O <00> /U <00> /P -4 >>",
            ],
            "/Encrypt 4 0 R",
        );
        assert_eq!(inspect(&pdf), Err(PdfProblem::Encrypted));
        assert_eq!(PdfProblem::Encrypted.code(), "pdf_encrypted");
    }

    #[test]
    fn broken_page_trees_are_refused() {
        let cases: [&[&[u8]]; 5] = [
            // Count does not match the leaves.
            &[
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [3 0 R] /Count 2 >>",
                b"<< /Type /Page >>",
            ],
            // A loop.
            &[
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                b"<< /Type /Pages /Kids [2 0 R] /Count 1 >>",
            ],
            // A missing kid.
            &[
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [7 0 R] /Count 1 >>",
            ],
            // No page tree.
            &[b"<< /Type /Catalog >>"],
            // No pages.
            &[
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [] /Count 0 >>",
            ],
        ];
        for objects in cases {
            let pdf = build(objects, "");
            assert_eq!(
                inspect(&pdf).map_err(|e| e.code()),
                Err("pdf_malformed"),
                "{}",
                String::from_utf8_lossy(&pdf)
            );
        }
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let mut deep = b"<< /Type /Catalog /Pages 2 0 R /X ".to_vec();
        deep.extend(std::iter::repeat_n(b'[', 10_000));
        deep.extend(b" >>");
        let pdf = build(
            &[
                &deep,
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                b"<< /Type /Page >>",
            ],
            "",
        );
        // The unreadable catalog is skipped; without a catalog there is no page tree.
        assert_eq!(inspect(&pdf).map_err(|e| e.code()), Err("pdf_malformed"));
    }

    /// PDF 1.5 style: catalog and page tree inside a compressed object stream, a
    /// cross-reference stream instead of a table (no `trailer` keyword).
    fn compressed_pdf(pages: u32, compress: bool) -> Vec<u8> {
        let mut objs: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {pages} >>",
                (0..pages)
                    .map(|k| format!("{} 0 R", 3 + k))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ];
        objs.extend((0..pages).map(|_| "<< /Type /Page /Parent 2 0 R >>".to_owned()));
        let mut header = String::new();
        let mut body = String::new();
        for (k, o) in objs.iter().enumerate() {
            header.push_str(&format!("{} {} ", k + 1, body.len()));
            body.push_str(o);
            body.push('\n');
        }
        let first = header.len();
        let plain = format!("{header}{body}");
        let (data, filter) = if compress {
            (
                miniz_oxide::deflate::compress_to_vec_zlib(plain.as_bytes(), 6),
                "/Filter /FlateDecode ",
            )
        } else {
            (plain.into_bytes(), "")
        };
        let stm = objs.len() + 1;
        let mut out = b"%PDF-1.5\n".to_vec();
        out.extend(
            format!(
                "{stm} 0 obj\n<< /Type /ObjStm /N {} /First {first} {filter}/Length {} >>\nstream\n",
                objs.len(),
                data.len()
            )
            .as_bytes(),
        );
        out.extend(&data);
        out.extend(b"\nendstream\nendobj\n");
        let xref_at = out.len();
        // The xref stream data is not read by the inspector (a placeholder is enough here).
        out.extend(
            format!(
                "{} 0 obj\n<< /Type /XRef /Size {} /Root 1 0 R /W [1 2 1] /Length 4 >>\nstream\n\0\0\0\0\nendstream\nendobj\nstartxref\n{xref_at}\n%%EOF\n",
                stm + 1,
                stm + 2
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn compressed_object_streams_are_read() {
        assert_eq!(
            inspect(&compressed_pdf(7, true)).expect("valid").page_count,
            7
        );
        assert_eq!(
            inspect(&compressed_pdf(2, false))
                .expect("valid")
                .page_count,
            2
        );
    }

    #[test]
    fn inflating_is_limited() {
        let pdf = compressed_pdf(50, true);
        let small = Limits {
            stream: 64,
            total: 1024,
        };
        assert_eq!(
            inspect_with(&pdf, small).map_err(|e| e.code()),
            Err("pdf_unsupported")
        );
    }

    #[test]
    fn unsupported_filters_are_named() {
        let pdf = compressed_pdf(1, false);
        let text = String::from_utf8_lossy(&pdf)
            .replace("/Type /ObjStm ", "/Type /ObjStm /Filter /LZWDecode ");
        let err = inspect(text.as_bytes()).expect_err("unsupported");
        assert_eq!(err.code(), "pdf_unsupported");
        assert!(err.to_string().contains("LZWDecode"), "{err}");
    }

    #[test]
    fn incremental_updates_use_the_newest_definition() {
        let mut pdf = synthetic_pdf("t", 2);
        // Append an update that redefines the page tree with one more page (object 99).
        let update = "2 0 obj\n<< /Type /Pages /Kids [4 0 R 6 0 R 99 0 R] /Count 3 >>\nendobj\n\
                      99 0 obj\n<< /Type /Page /Parent 2 0 R >>\nendobj\n\
                      trailer\n<< /Size 100 /Root 1 0 R >>\nstartxref\n0\n%%EOF\n";
        pdf.extend_from_slice(update.as_bytes());
        assert_eq!(inspect(&pdf).expect("valid").page_count, 3);
    }

    #[test]
    fn streams_with_wrong_length_are_skipped_by_endstream() {
        let pdf = synthetic_pdf("t", 2);
        let text = String::from_utf8_lossy(&pdf).replacen("/Length ", "/Length 1", 1);
        assert_eq!(inspect(text.as_bytes()).expect("valid").page_count, 2);
    }
}
