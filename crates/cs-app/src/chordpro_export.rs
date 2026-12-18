//! ChordPro export of an arrangement (M3.7a, backlog 3.3): the library pages of an
//! arrangement as one `.cho` file that the text import ([`crate::text_import`]) reads back
//! to the same lines, chords and page boundaries.
//!
//! # Output
//!
//! UTF-8 without BOM, LF line endings, a trailing newline.
//!
//! - Header directives: `{title}` (song title), `{subtitle}` (arrangement name, owner
//!   2026-12-11), `{artist}`, `{key}`, `{tempo}`, `{time}`, `{duration}` when set. Key and tempo are the arrangement's override, else the song's.
//!   **Keys are written in English notation** (`Bb`, `F#m`; the storage form, ADR-0018)
//!   whatever the band's key notation setting: other ChordPro tools expect English, and the
//!   import reads it back unchanged. Chord symbols are written exactly as stored (as typed,
//!   no H/B conversion – ADR-0013 amendment 2026-12-08). The arrangement name is written as
//!   `{subtitle}` and is part of the suggested file name; the import shows it as a metadata
//!   suggestion only (no song field, never a lyric line, never applied).
//! - Pages in arrangement order, separated by a `{new_page}` line (the import turns it into
//!   a requested page break). Every line of a lyrics page is one file line, empty lines
//!   included; chords inline as `[Am]` before the character at their UTF-16 anchor (a chord
//!   at the line end follows the text).
//! - A line that is **entirely bold** (non-empty, no chords, no leading/trailing whitespace)
//!   becomes `{comment: text}`, which the import reads back as a bold line (the import's own
//!   mapping of comments). Other bold and every voice colour cannot be expressed in standard
//!   ChordPro: dropped, one warning per kind with the number of lines.
//! - **Escapes** (read by the import, [`crate::text_import::parse::CHORDPRO_ESCAPABLE`]): a
//!   `[` in the text is written `\[`; a `{` or `#` that is the first non-whitespace character
//!   of a line is written `\{` / `\#`; a backslash is written `\\` when the next written
//!   character is one of `\ [ ] { } #`. Nothing else is escaped, so ordinary lyrics stay
//!   readable in other tools.
//! - Canvas pages: text boxes become plain lyric lines in reading order (top to bottom, then
//!   left to right, then z), separated by an empty line, with a warning naming the page;
//!   images and PDF views are skipped with a warning naming the page.
//! - Characters the import would treat as line breaks or remove (control characters,
//!   U+0085, U+2028, U+2029 – not valid page text anyway) are written as spaces (anchors stay
//!   in place), with a warning.
//!
//! The export reads the **library version** of each page; a page with a local draft gets the
//! warning `draft_not_exported` (the draft is not lost, just not in the file).
//!
//! What the import does not restore exactly: blank lines at the top or bottom of a page (the
//! import drops them at page edges), a page without text, pages taller than a default page
//! (the import may propose an extra break), and anything listed in the warnings.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

use cs_domain::arrangement::Arrangement;
use cs_domain::document::{Block, CanvasElement, ElementKind, Line};
use cs_domain::id::{ArrangementId, BandId};
use cs_domain::page::Page;
use cs_domain::song::Song;
use serde::Serialize;

use crate::assets::sync_dir;
use crate::edit::{load_arrangement, read_error};
use crate::library::{Library, LibraryError};
use crate::text_import::parse::CHORDPRO_ESCAPABLE;

/// Longest suggested file name stem, in bytes (UTF-8), before `.cho`.
pub const MAX_FILE_STEM_BYTES: usize = 120;

/// The result of an export: the file text and what could not be expressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordProExport {
    /// `"<title> - <arrangement>.cho"`, safe as a file name on Windows, macOS and Linux.
    pub file_name_suggestion: String,
    /// The file content (UTF-8, LF, trailing newline).
    pub text: String,
    pub warnings: Vec<ExportWarning>,
}

/// Something the file does not carry (or carries differently).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportWarning {
    /// - `voice_colours_dropped`: `count` lines had a voice colour (`page` = first one).
    /// - `bold_dropped`: `count` lines had bold text that is not a whole-line comment.
    /// - `chord_skipped`: `count` chords whose symbol ChordPro cannot hold (contains `]`,
    ///   starts with `*`, empty or with whitespace); `text` = the first symbol.
    /// - `chord_moved`: `count` chords with an invalid anchor (past the line end or inside a
    ///   character) written at the nearest character start.
    /// - `control_characters_replaced`: `count` control/line-separator characters written as
    ///   spaces.
    /// - `canvas_text_exported`: page `page` is a canvas page; its `count` text boxes are
    ///   written as plain lines.
    /// - `image_skipped` / `pdf_view_skipped`: page `page` has `count` images / PDF views.
    /// - `empty_page`: page `page` has no text (an import will not recreate it).
    /// - `draft_not_exported`: page `page` has local unfinished changes; the library version
    ///   was exported.
    /// - `unlisted_drafts_not_exported`: `count` draft-only pages of this arrangement (not in
    ///   the library yet) are not in the file.
    pub code: &'static str,
    /// 1-based page number in the arrangement.
    pub page: Option<u32>,
    pub count: Option<u32>,
    pub text: Option<String>,
}

impl ExportWarning {
    fn new(code: &'static str, page: Option<u32>, count: Option<u32>) -> Self {
        Self {
            code,
            page,
            count,
            text: None,
        }
    }
}

/// A warning kind collected over the whole export: total count, first page.
#[derive(Default)]
struct Tally {
    count: u32,
    first_page: Option<u32>,
    text: Option<String>,
}

impl Tally {
    fn add(&mut self, page: u32, n: u32) {
        if n == 0 {
            return;
        }
        self.count = self.count.saturating_add(n);
        self.first_page.get_or_insert(page);
    }

    fn into_warning(self, code: &'static str) -> Option<ExportWarning> {
        (self.count > 0).then_some(ExportWarning {
            code,
            page: self.first_page,
            count: Some(self.count),
            text: self.text,
        })
    }
}

#[derive(Default)]
struct Tallies {
    voice: Tally,
    bold: Tally,
    chord_skipped: Tally,
    chord_moved: Tally,
    controls: Tally,
}

/// Exports `pages` (the library pages of `arrangement`, in arrangement order) of `song`
/// as ChordPro (pure; see the module documentation).
#[must_use]
pub fn export_chordpro(song: &Song, arrangement: &Arrangement, pages: &[Page]) -> ChordProExport {
    let mut out: Vec<String> = Vec::new();
    let mut directive = |name: &str, value: &str| {
        let value = directive_value(value);
        if !value.is_empty() {
            out.push(format!("{{{name}: {value}}}"));
        }
    };
    directive("title", &song.title);
    directive("subtitle", &arrangement.name);
    if let Some(artist) = &song.artist {
        directive("artist", artist);
    }
    if let Some(key) = arrangement.key_override.or(song.key) {
        directive("key", &key.to_string());
    }
    if let Some(bpm) = arrangement.bpm_override.or(song.bpm) {
        directive("tempo", &bpm.to_string());
    }
    if let Some(time) = &song.time_signature {
        directive("time", &time.to_string());
    }
    if let Some(seconds) = song.duration_s {
        directive("duration", &duration(seconds));
    }

    let mut tallies = Tallies::default();
    let mut warnings = Vec::new();
    for (k, page) in pages.iter().enumerate() {
        let number = u32::try_from(k + 1).unwrap_or(u32::MAX);
        if k > 0 {
            out.push("{new_page}".to_owned());
        }
        let mut lines: Vec<&Line> = Vec::new();
        for block in &page.document.blocks {
            match block {
                Block::Lyrics { lines: l } => lines.extend(l),
                Block::Canvas { elements } => {
                    canvas_lines(elements, number, &mut lines, &mut warnings);
                }
            }
        }
        if lines.iter().all(|l| is_blank(l)) {
            warnings.push(ExportWarning::new("empty_page", Some(number), None));
        }
        for line in lines {
            out.push(export_line(line, number, &mut tallies));
        }
    }
    let Tallies {
        voice,
        bold,
        chord_skipped,
        chord_moved,
        controls,
    } = tallies;
    warnings.extend(
        [
            voice.into_warning("voice_colours_dropped"),
            bold.into_warning("bold_dropped"),
            chord_skipped.into_warning("chord_skipped"),
            chord_moved.into_warning("chord_moved"),
            controls.into_warning("control_characters_replaced"),
        ]
        .into_iter()
        .flatten(),
    );

    let mut text = out.join("\n");
    text.push('\n');
    ChordProExport {
        file_name_suggestion: file_name_suggestion(&song.title, &arrangement.name),
        text,
        warnings,
    }
}

/// The separator between two text boxes of a canvas page (written as an empty line).
static BLANK: Line = Line {
    spans: Vec::new(),
    chords: Vec::new(),
};

/// The lines of the text boxes of a canvas page in reading order, with warnings for the
/// page.
fn canvas_lines<'a>(
    elements: &'a [CanvasElement],
    page: u32,
    lines: &mut Vec<&'a Line>,
    warnings: &mut Vec<ExportWarning>,
) {
    let mut order: Vec<(usize, &CanvasElement)> = elements.iter().enumerate().collect();
    order.sort_by_key(|(i, e)| (e.y, e.x, e.z, *i));
    let (mut boxes, mut images, mut pdfs) = (0u32, 0u32, 0u32);
    for (_, el) in order {
        match &el.kind {
            ElementKind::TextBox { lines: l } => {
                if boxes > 0 {
                    lines.push(&BLANK);
                }
                boxes += 1;
                lines.extend(l);
            }
            ElementKind::Image { .. } => images += 1,
            ElementKind::PdfView(_) => pdfs += 1,
        }
    }
    for (code, n) in [
        ("canvas_text_exported", boxes),
        ("image_skipped", images),
        ("pdf_view_skipped", pdfs),
    ] {
        if n > 0 {
            warnings.push(ExportWarning::new(code, Some(page), Some(n)));
        }
    }
}

/// A blank line as the import sees it: no chord, only whitespace.
fn is_blank(line: &Line) -> bool {
    line.chords.is_empty() && line.spans.iter().all(|s| s.text.trim().is_empty())
}

/// Characters the import would read as a line end or remove (see the module docs).
fn is_unsafe_char(c: char) -> bool {
    (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}')
}

/// A directive value on one line (control characters as spaces), trimmed.
fn directive_value(value: &str) -> String {
    value
        .chars()
        .map(|c| if is_unsafe_char(c) { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `m:ss`, or `h:mm:ss` from one hour.
fn duration(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A chord symbol the import reads back unchanged inside `[...]`.
fn chord_expressible(symbol: &str) -> bool {
    !symbol.is_empty()
        && !symbol.starts_with('*')
        && !symbol.contains(']')
        && !symbol.chars().any(char::is_whitespace)
}

/// One written piece of a lyrics line.
enum Piece<'a> {
    Text(char),
    Chord(&'a str),
}

/// One file line for `line` (see the module documentation).
fn export_line(line: &Line, page: u32, t: &mut Tallies) -> String {
    let has_voice = line.spans.iter().any(|s| s.voice.is_some());
    let any_bold = line.spans.iter().any(|s| s.bold);
    let all_bold = !line.spans.is_empty() && line.spans.iter().all(|s| s.bold);
    t.voice.add(page, u32::from(has_voice));

    let mut replaced = 0u32;
    let text: String = line
        .text()
        .chars()
        .map(|c| {
            if is_unsafe_char(c) {
                replaced += 1;
                ' '
            } else {
                c
            }
        })
        .collect();
    t.controls.add(page, replaced);

    if all_bold && line.chords.is_empty() && !text.is_empty() && text.trim() == text {
        return format!("{{comment: {text}}}");
    }
    t.bold.add(page, u32::from(any_bold));

    // Chords by character index (stable: chords sharing an anchor keep their order).
    let chars: Vec<char> = text.chars().collect();
    let mut starts = Vec::with_capacity(chars.len() + 1); // UTF-16 start of each char
    let mut units = 0u32;
    for c in &chars {
        starts.push(units);
        units += u32::try_from(c.len_utf16()).unwrap_or(2);
    }
    let mut chords: Vec<(usize, &str)> = Vec::new();
    for chord in &line.chords {
        if !chord_expressible(&chord.symbol) {
            t.chord_skipped.add(page, 1);
            t.chord_skipped
                .text
                .get_or_insert_with(|| chord.symbol.clone());
            continue;
        }
        let index = if chord.at >= units {
            chars.len()
        } else {
            starts.partition_point(|&s| s <= chord.at) - 1
        };
        let exact = starts.get(index).copied().unwrap_or(units) == chord.at;
        t.chord_moved.add(page, u32::from(!exact));
        chords.push((index, &chord.symbol));
    }
    chords.sort_by_key(|(i, _)| *i);

    let mut pieces: Vec<Piece<'_>> = Vec::with_capacity(chars.len() + chords.len());
    let mut next_chord = chords.iter().peekable();
    for (i, &c) in chars.iter().enumerate() {
        while let Some((_, s)) = next_chord.next_if(|(at, _)| *at == i) {
            pieces.push(Piece::Chord(s));
        }
        pieces.push(Piece::Text(c));
    }
    pieces.extend(next_chord.map(|(_, s)| Piece::Chord(s)));
    render(&pieces)
}

/// Writes the pieces with the minimal escapes (rendered from the end: a backslash depends on
/// the character written after it).
fn render(pieces: &[Piece<'_>]) -> String {
    let first_visible = pieces
        .iter()
        .position(|p| !matches!(p, Piece::Text(c) if c.is_whitespace()))
        .unwrap_or(pieces.len());
    let mut parts: Vec<String> = Vec::with_capacity(pieces.len());
    let mut next: Option<char> = None;
    for (i, piece) in pieces.iter().enumerate().rev() {
        let part = match *piece {
            Piece::Chord(s) => format!("[{s}]"),
            Piece::Text('[') => "\\[".to_owned(),
            Piece::Text(c @ ('{' | '#')) if i == first_visible => format!("\\{c}"),
            Piece::Text('\\') if next.is_some_and(|n| CHORDPRO_ESCAPABLE.contains(&n)) => {
                "\\\\".to_owned()
            }
            Piece::Text(c) => c.to_string(),
        };
        next = part.chars().next();
        parts.push(part);
    }
    parts.reverse();
    parts.concat()
}

/// Windows device names that cannot be a file name stem (also with an extension).
const RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// `"<title> - <arrangement>.cho"` as a safe file name: path separators, characters Windows
/// refuses (`< > : " / \ | ? *`) and control characters become `_`; leading/trailing dots and
/// spaces are removed; a Windows device name (`CON`, `COM1`, `LPT¹`, … before the first dot)
/// gets a leading `_`; the stem is cut to [`MAX_FILE_STEM_BYTES`] at a character boundary;
/// an empty stem becomes `song`.
#[must_use]
pub fn file_name_suggestion(title: &str, arrangement_name: &str) -> String {
    let raw = match (title.trim(), arrangement_name.trim()) {
        (t, "") => t.to_owned(),
        ("", a) => a.to_owned(),
        (t, a) => format!("{t} - {a}"),
    };
    let mut stem: String = raw
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || matches!(c, '\u{2028}' | '\u{2029}')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    if stem.len() > MAX_FILE_STEM_BYTES {
        let mut cut = MAX_FILE_STEM_BYTES;
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        stem.truncate(cut);
    }
    let mut stem = stem
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if stem.is_empty() {
        stem = "song".to_owned();
    }
    let device = stem.split('.').next().unwrap_or("").trim_end();
    let device: String = device
        .chars()
        .map(|c| match c {
            '¹' => '1',
            '²' => '2',
            '³' => '3',
            c => c.to_ascii_uppercase(),
        })
        .collect();
    if RESERVED_NAMES.contains(&device.as_str()) {
        stem.insert(0, '_');
    }
    format!("{stem}.cho")
}

/// Writes `bytes` to `path` atomically: a new temp file in the same directory, fsync, rename
/// over `path` (replacing an existing file only on success), directory fsync on Unix. On any
/// failure the temp file is removed and `path` is unchanged.
pub fn write_file_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let pid = std::process::id();
    let mut attempt = 0u32;
    let (tmp, file) = loop {
        let tmp = parent.join(format!(".{name}.cs-tmp-{pid}-{attempt}"));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 100 => attempt += 1,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        let mut file = file;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        sync_dir(&parent)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

impl Library {
    /// The ChordPro export of `arrangement` (library versions of its pages, see the module
    /// documentation), with warnings for local drafts that are not in the file.
    pub fn export_chordpro(
        &self,
        band: BandId,
        arrangement: ArrangementId,
    ) -> Result<ChordProExport, LibraryError> {
        self.store
            .read(|r| {
                let (song, a) = match load_arrangement(r, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let mut pages = Vec::with_capacity(a.page_ids.len());
                for id in &a.page_ids {
                    let Some(page) = r.get_page(band, *id)? else {
                        return Ok(Err(LibraryError::Failed(format!(
                            "page {id} of the arrangement is missing in the library"
                        ))));
                    };
                    pages.push(page);
                }
                let mut export = export_chordpro(&song, &a, &pages);
                let mut unlisted = 0u32;
                let mut drafted = Vec::new();
                for d in r.list_page_drafts(band)? {
                    if d.draft.page.arrangement_id != a.id {
                        continue;
                    }
                    match a.page_number(d.draft.page.id) {
                        Some(n) => drafted.push(n.get()),
                        None => unlisted += 1,
                    }
                }
                drafted.sort_unstable();
                export.warnings.extend(
                    drafted
                        .into_iter()
                        .map(|n| ExportWarning::new("draft_not_exported", Some(n), None)),
                );
                if unlisted > 0 {
                    export.warnings.push(ExportWarning::new(
                        "unlisted_drafts_not_exported",
                        None,
                        Some(unlisted),
                    ));
                }
                Ok(Ok(export))
            })
            .map_err(read_error)?
    }

    /// [`Library::export_chordpro`] written to `path` (chosen on the Rust side, e.g. by the
    /// desktop's save dialog) with [`write_file_atomically`]. An existing file is replaced
    /// only when the new one is complete. Returns the export (text and warnings).
    pub fn export_chordpro_to_file(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        path: &Path,
    ) -> Result<ChordProExport, LibraryError> {
        let export = self.export_chordpro(band, arrangement)?;
        write_file_atomically(path, export.text.as_bytes())
            .map_err(|e| LibraryError::Failed(format!("cannot write {}: {e}", path.display())))?;
        Ok(export)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use cs_domain::document::{Chord, PageDocument, Span};
    use cs_domain::id::{PageId, SongId};
    use cs_domain::key::{KeyNotation, MusicalKey};
    use cs_domain::page::{CanvasSize, Layout, PageStyle};
    use cs_domain::personal::{PdfFit, PdfView, Rotation};

    use super::*;
    use crate::text_import::{ImportProposal, TextFormat, propose};

    fn song() -> (Song, Arrangement) {
        let band = BandId::new_v7();
        let arr = ArrangementId::new_v7();
        let song = Song::new(SongId::new_v7(), band, "Synthetic Song", arr);
        let a = Arrangement {
            id: arr,
            band_id: band,
            song_id: song.id,
            name: "Standard".into(),
            page_ids: Vec::new(),
            key_override: None,
            bpm_override: None,
            notes: None,
        };
        (song, a)
    }

    fn page(layout: Layout, blocks: Vec<Block>) -> Page {
        Page {
            id: PageId::new_v7(),
            band_id: BandId::new_v7(),
            arrangement_id: ArrangementId::new_v7(),
            layout,
            design: CanvasSize::default(),
            style: PageStyle::default(),
            document: PageDocument::new(blocks),
        }
    }

    fn lyrics(lines: Vec<Line>) -> Page {
        page(Layout::Flow, vec![Block::Lyrics { lines }])
    }

    fn span(text: &str, voice: Option<&str>, bold: bool) -> Span {
        Span {
            text: text.into(),
            voice: voice.map(|v| v.parse().expect("voice")),
            bold,
        }
    }

    fn line(text: &str, chords: &[(u32, &str)]) -> Line {
        let mut l = Line {
            spans: vec![span(text, None, false)],
            chords: chords
                .iter()
                .map(|&(at, s)| Chord {
                    at,
                    symbol: s.into(),
                })
                .collect(),
        };
        l.canonicalize();
        l
    }

    fn export(pages: &[Page]) -> ChordProExport {
        let (s, a) = song();
        export_chordpro(&s, &a, pages)
    }

    fn reimport(e: &ChordProExport) -> ImportProposal {
        propose(
            e.text.as_bytes(),
            Some(&e.file_name_suggestion),
            TextFormat::Auto,
        )
        .expect("import")
    }

    /// The lines of each page after export → import.
    fn round_trip(pages: &[Page]) -> Vec<Vec<Line>> {
        let p = reimport(&export(pages));
        assert_eq!(p.format, TextFormat::ChordPro);
        p.pages.into_iter().map(|p| p.lines).collect()
    }

    fn page_lines(p: &Page) -> Vec<Line> {
        match &p.document.blocks[0] {
            Block::Lyrics { lines } => lines.clone(),
            Block::Canvas { .. } => unreachable!(),
        }
    }

    fn codes(e: &ChordProExport) -> Vec<(&'static str, Option<u32>, Option<u32>)> {
        e.warnings
            .iter()
            .map(|w| (w.code, w.page, w.count))
            .collect()
    }

    #[test]
    fn header_body_and_format() {
        let (mut s, mut a) = song();
        s.artist = Some("Band B".into());
        s.key = Some(MusicalKey::parse("Hm", KeyNotation::German).expect("key"));
        s.bpm = Some("92.5".parse().expect("bpm"));
        s.time_signature = Some("3/4".parse().expect("time"));
        s.duration_s = Some(245);
        a.bpm_override = Some("120".parse().expect("bpm"));
        let pages = [
            lyrics(vec![
                line("Sunny day", &[(0, "Am"), (6, "G/B")]),
                line("", &[]),
                line("end", &[(3, "C")]),
            ]),
            lyrics(vec![line("two", &[])]),
        ];
        let e = export_chordpro(&s, &a, &pages);
        assert_eq!(
            e.text,
            "{title: Synthetic Song}\n{subtitle: Standard}\n{artist: Band B}\n{key: Bm}\n{tempo: 120}\n{time: 3/4}\n\
             {duration: 4:05}\n[Am]Sunny [G/B]day\n\nend[C]\n{new_page}\ntwo\n"
        );
        assert!(!e.text.starts_with('\u{feff}') && !e.text.contains('\r'));
        assert!(e.warnings.is_empty());
        assert_eq!(e.file_name_suggestion, "Synthetic Song - Standard.cho");
        let p = reimport(&e);
        let meta: Vec<(&str, &str)> = p
            .metadata_suggestions
            .iter()
            .map(|m| (m.field, m.value.as_str()))
            .collect();
        assert_eq!(
            meta,
            [
                ("title", "Synthetic Song"),
                ("subtitle", "Standard"),
                ("artist", "Band B"),
                ("key", "Bm"),
                ("tempo", "120"),
                ("time", "3/4")
            ]
        );
        assert_eq!(duration(59), "0:59");
        assert_eq!(duration(3725), "1:02:05");
    }

    /// Owner 2026-12-11: the arrangement name is written as `{subtitle}` right after
    /// `{title}`. The import reads it back as a metadata suggestion only – never as a lyric
    /// line, never as a page – so the pages round-trip unchanged.
    #[test]
    fn arrangement_name_is_the_subtitle() {
        let (s, mut a) = song();
        let pages = [lyrics(vec![line("Sunny day", &[(0, "Am")])])];
        for (name, written) in [
            ("Acoustic", Some("Acoustic")),
            (
                "  Live {2026} [short] # \\ ",
                Some("Live {2026} [short] # \\"),
            ),
            ("Tab\tand\u{2028}break", Some("Tab\tand break")),
            ("   ", None),
        ] {
            a.name = name.into();
            let e = export_chordpro(&s, &a, &pages);
            let mut header = e.text.lines();
            assert_eq!(header.next(), Some("{title: Synthetic Song}"));
            match written {
                Some(w) => assert_eq!(header.next(), Some(format!("{{subtitle: {w}}}").as_str())),
                None => assert_eq!(header.next(), Some("[Am]Sunny day")),
            }
            assert!(e.warnings.is_empty(), "{name:?}: {:?}", e.warnings);
            let p = reimport(&e);
            let subtitles: Vec<&str> = p
                .metadata_suggestions
                .iter()
                .filter(|m| m.field == "subtitle")
                .map(|m| m.value.as_str())
                .collect();
            assert_eq!(
                subtitles,
                written.into_iter().collect::<Vec<_>>(),
                "{name:?}"
            );
            assert!(p.notes.is_empty(), "{name:?}: {:?}", p.notes);
            let back: Vec<Vec<Line>> = p.pages.into_iter().map(|p| p.lines).collect();
            assert_eq!(back, vec![page_lines(&pages[0])], "{name:?}");
        }
    }

    #[test]
    fn lyrics_pages_round_trip_exactly() {
        let pages = vec![
            lyrics(vec![
                line("Sunny day", &[(0, "Am"), (6, "G/B")]),
                line("", &[]),
                line("   ", &[]),
                line("end ", &[(4, "C")]),
            ]),
            lyrics(vec![
                // Combining accent (2 chars, 1 grapheme), emoji (2 UTF-16 units), CJK.
                line(
                    "Cafe\u{301} 😀 x 歌",
                    &[(3, "H7"), (6, "Bb"), (9, "cis"), (11, "D")],
                ),
                line("[Am] {x} #1 \\ [", &[(0, "E"), (5, "F#m")]),
                line("{title: not a directive}", &[]),
                line("  # not a comment", &[]),
                line("{new_page}", &[]),
                line("\\[C]\\\\x\\", &[(1, "A[b")]),
                line("tab\there", &[(3, "G")]),
            ]),
            lyrics(vec![line("x", &[(0, "C"), (1, "D")])]),
        ];
        let expected: Vec<Vec<Line>> = pages.iter().map(page_lines).collect();
        assert_eq!(round_trip(&pages), expected);
        assert!(export(&pages).warnings.is_empty());
    }

    #[test]
    fn escapes_are_minimal() {
        let pages = [lyrics(vec![
            line("a [b] {c} #d", &[]),
            line("{c}", &[]),
            line(" #x", &[]),
            line("#x", &[(0, "C")]),
            line("C:\\dir a\\[", &[]),
        ])];
        let e = export(&pages);
        let body: Vec<&str> = e.text.lines().skip(2).collect();
        assert_eq!(
            body,
            [
                "a \\[b] {c} #d",
                "\\{c}",
                " \\#x",
                "[C]#x",
                "C:\\dir a\\\\\\["
            ]
        );
    }

    #[test]
    fn bold_lines_become_comments_and_styles_are_reported() {
        let voiced = Line {
            spans: vec![span("Lead ", Some("lead"), false), span("all", None, false)],
            chords: vec![],
        };
        let part_bold = Line {
            spans: vec![span("Half ", None, true), span("bold", None, false)],
            chords: vec![],
        };
        let bold_with_chord = Line {
            spans: vec![span("Riff", None, true)],
            chords: vec![Chord {
                at: 0,
                symbol: "E".into(),
            }],
        };
        let pages = [
            lyrics(vec![
                Line {
                    spans: vec![span("Solo 2x", None, true)],
                    chords: vec![],
                },
                voiced,
            ]),
            lyrics(vec![part_bold, bold_with_chord]),
        ];
        let e = export(&pages);
        assert!(e.text.contains("\n{comment: Solo 2x}\n"));
        assert_eq!(
            codes(&e),
            [
                ("voice_colours_dropped", Some(1), Some(1)),
                ("bold_dropped", Some(2), Some(2)),
            ]
        );
        let back = round_trip(&pages);
        assert_eq!(back[0][0].spans, [span("Solo 2x", None, true)]);
        assert_eq!(back[0][1].text(), "Lead all");
        assert!(back[0][1].spans.iter().all(|s| s.voice.is_none()));
        assert_eq!(back[1][1].chords[0].symbol, "E");
    }

    #[test]
    fn canvas_pages() {
        let asset: cs_domain::asset::AssetHash = "a".repeat(64).parse().expect("hash");
        let el = |x, y, z, kind| CanvasElement {
            x,
            y,
            w: 100,
            h: 100,
            z,
            kind,
        };
        let text_box = |t: &str| ElementKind::TextBox {
            lines: vec![line(t, &[(0, "C")])],
        };
        let canvas = page(
            Layout::Canvas,
            vec![Block::Canvas {
                elements: vec![
                    el(0, 500, 0, text_box("bottom")),
                    el(
                        10,
                        10,
                        5,
                        ElementKind::Image {
                            asset: asset.clone(),
                        },
                    ),
                    el(600, 10, 1, text_box("top right")),
                    el(0, 10, 2, text_box("top left")),
                    el(
                        0,
                        900,
                        0,
                        ElementKind::PdfView(PdfView {
                            asset,
                            pdf_pages: vec![NonZeroU32::MIN],
                            rotation: Rotation::R0,
                            fit: PdfFit::Page,
                            zoom_percent: 100,
                        }),
                    ),
                ],
            }],
        );
        let only_image = page(
            Layout::Canvas,
            vec![Block::Canvas {
                elements: vec![el(
                    0,
                    0,
                    0,
                    ElementKind::Image {
                        asset: "b".repeat(64).parse().expect("hash"),
                    },
                )],
            }],
        );
        let pages = [lyrics(vec![line("one", &[])]), canvas, only_image];
        let e = export(&pages);
        assert!(
            e.text
                .ends_with("{new_page}\n[C]top left\n\n[C]top right\n\n[C]bottom\n{new_page}\n")
        );
        assert_eq!(
            codes(&e),
            [
                ("canvas_text_exported", Some(2), Some(3)),
                ("image_skipped", Some(2), Some(1)),
                ("pdf_view_skipped", Some(2), Some(1)),
                ("image_skipped", Some(3), Some(1)),
                ("empty_page", Some(3), None),
            ]
        );
    }

    #[test]
    fn unexpressible_chords_and_characters() {
        let l = Line {
            spans: vec![span("a😀b\u{2028}c\u{1}", None, false)],
            chords: vec![
                Chord {
                    at: 2,
                    symbol: "D".into(),
                },
                Chord {
                    at: 3,
                    symbol: "*Riff".into(),
                },
                Chord {
                    at: 4,
                    symbol: "A]".into(),
                },
                Chord {
                    at: 99,
                    symbol: "E".into(),
                },
            ],
        };
        let e = export(&[lyrics(vec![l])]);
        assert_eq!(e.text.lines().nth(2), Some("a[D]😀b c [E]"));
        assert_eq!(
            codes(&e),
            [
                ("chord_skipped", Some(1), Some(2)),
                ("chord_moved", Some(1), Some(2)),
                ("control_characters_replaced", Some(1), Some(2)),
            ]
        );
        assert_eq!(e.warnings[0].text.as_deref(), Some("*Riff"));
    }

    #[test]
    fn file_names() {
        let f = file_name_suggestion;
        assert_eq!(f("Song", "Standard"), "Song - Standard.cho");
        assert_eq!(f("A/B\\C:D*?\"<>|", "x\ty"), "A_B_C_D______ - x_y.cho");
        assert_eq!(f("..Hidden. ", "Live."), "Hidden. - Live.cho");
        assert_eq!(f("CON", ""), "_CON.cho");
        assert_eq!(f("nul.x", ""), "_nul.x.cho");
        assert_eq!(f("Com1 ", ""), "_Com1.cho");
        assert_eq!(f("lpt¹", ""), "_lpt¹.cho");
        assert_eq!(f("Console", ""), "Console.cho");
        assert_eq!(f("CON", "Standard"), "CON - Standard.cho");
        assert_eq!(f(" ", "..."), "song.cho");
        let long = f(&"ä".repeat(200), "Standard");
        assert_eq!(long, format!("{}.cho", "ä".repeat(60)));
        assert!(long.len() <= MAX_FILE_STEM_BYTES + 4);
    }

    /// Small deterministic generator (no extra dependency).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % n as u64).expect("small")
        }
    }

    const ALPHABET: [&str; 20] = [
        "a", "Z", " ", " ", "\t", "[", "]", "{", "}", "#", "\\", "é", "e\u{301}", "😀", ":", "*",
        "ü", "歌", "/", "\u{fe0f}",
    ];
    const SYMBOLS: [&str; 8] = ["Am", "G/B", "H7", "C#m7b5", "Bb", "N.C.", "[x", "A{b}"];

    fn random_line(rng: &mut Rng, edge: bool) -> Line {
        let mut text: String = (0..rng.below(14))
            .map(|_| ALPHABET[rng.below(ALPHABET.len())])
            .collect();
        if edge {
            text.push('x'); // a page never starts or ends with a blank line
        }
        let boundaries: Vec<u32> = {
            let mut v = vec![0u32];
            let mut u = 0;
            for c in text.chars() {
                u += u32::try_from(c.len_utf16()).expect("1 or 2");
                v.push(u);
            }
            v
        };
        let mut anchors: Vec<u32> = (0..rng.below(4))
            .map(|_| boundaries[rng.below(boundaries.len())])
            .collect();
        anchors.sort_unstable();
        anchors.dedup();
        line(
            &text,
            &anchors
                .iter()
                .map(|&a| (a, SYMBOLS[rng.below(SYMBOLS.len())]))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn random_lyrics_round_trip() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for case in 0..400 {
            let pages: Vec<Page> = (0..=rng.below(3))
                .map(|_| {
                    let n = 1 + rng.below(8);
                    lyrics(
                        (0..n)
                            .map(|i| random_line(&mut rng, i == 0 || i == n - 1))
                            .collect(),
                    )
                })
                .collect();
            let expected: Vec<Vec<Line>> = pages.iter().map(page_lines).collect();
            let e = export(&pages);
            assert!(e.warnings.is_empty(), "case {case}: {:?}", e.warnings);
            assert_eq!(round_trip(&pages), expected, "case {case}:\n{}", e.text);
        }
    }
}
