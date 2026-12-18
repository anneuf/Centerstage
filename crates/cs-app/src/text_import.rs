//! Text and ChordPro import into an arrangement (M3.3d, ADR-0013 "Text import with page
//! breaks"): parse a file, **propose page breaks** with the production fit metrics, let the
//! user move/add/remove breaks, then create the pages in one journal step.
//!
//! # Steps
//!
//! 1. [`propose`] (pure): bytes → [`ImportProposal`]: the text as `cs.page` lines (canonical
//!    span form), proposed `breaks`, the resulting pages with their fit report, notes about
//!    everything that did not become page text, metadata suggestions and the encoding used.
//! 2. [`repaginate`] (pure): the pages for the same lines with the user's breaks (preview
//!    while the user moves breaks).
//! 3. [`Library::import_text_pages`]: creates the pages for lines + breaks in an arrangement.
//!
//! # Decoding ([`decode`])
//!
//! UTF-8 (a BOM is removed), UTF-16 with a BOM, else Windows-1252 (ADR-0013 fallback); the
//! result is [`ImportProposal::encoding`]. Refused: more than [`MAX_IMPORT_BYTES`] (1 MiB),
//! NUL bytes or many control characters (`binary`), an invalid BOM-marked file. Any line
//! ending is accepted (`\r\n`, `\r`, `\n`, U+0085, U+2028, U+2029); a form feed ends a line
//! and requests a page break. Other control characters are not text: they are removed and
//! counted in a note.
//!
//! # Formats ([`TextFormat`])
//!
//! - **Plain text**: every line verbatim (also brackets and braces). With
//!   [`TextFormat::Auto`] (not with an explicit `text`), a **chord line** (every token a chord
//!   symbol – root `A`–`H`, accidental, quality words like `m`, `maj`, `sus`, `add`, `dim`,
//!   `aug`, digits and signs like `7b5`, `/bass` – or `N.C.`) directly above a lyric line
//!   becomes chords on that line, anchored by column (tabs = 8-column stops); a chord past
//!   the lyric end extends the line with spaces (note `lyric_line_extended`); each converted
//!   line is noted (`chord_line_converted`). A chord line before a blank line, another chord
//!   line or a requested break stays text.
//! - **ChordPro** (extensions [`parse::CHORDPRO_EXTENSIONS`], or [`TextFormat::Auto`] and the
//!   content has a known directive line or two `[chord]`-like brackets):
//!   - `[Am]` becomes a chord `{at, symbol}` on the character that follows it (UTF-16 offset,
//!     ADR-0013), the symbol exactly as typed (international notation, no H/B conversion –
//!     owner 2026-12-08). Brackets that are no chord symbol (`[*annotation]`, `[]`, `[A m]`)
//!     and unclosed brackets stay text (note `bracket_kept_as_text`). Two chords on one
//!     character are both kept (note `chords_share_position`); the fit check marks them, as
//!     in the editor (owner 2026-12-07).
//!   - Backslash escapes in lyrics lines (M3.7a, written by [`crate::chordpro_export`]):
//!     `\[`, `\]`, `\{`, `\}`, `\#`, `\\` are the literal character (`\[` never starts a
//!     chord; `\{`/`\#` at the line start keep a text line from being a directive or a file
//!     comment); a backslash before anything else is a literal backslash.
//!   - `title`/`t`, `subtitle`/`st`, `artist`, `key`, `tempo`, `time` (also as `{meta: …}`)
//!     → [`MetadataSuggestion`]s for the song form; **never applied by the import**.
//!   - Comments (`{c:}`, `{comment:}`, `{ci:}`, `{cb:}`, `{highlight:}`, …) → a **bold line**
//!     with the comment text (stage instructions like "Solo 2x" belong on the page).
//!   - Sections (`{soc}`/`{eoc}`, `{sov}`, `{sob}`, `{start_of_*}`/`{end_of_*}`) → block
//!     boundaries (preferred break points, like a blank line; no line is added); a section
//!     label (`{soc: Chorus}`) becomes a bold line. Tab and grid sections are verbatim.
//!     `{chorus: label}` → bold label line; `{chorus}` alone → note `chorus_reference`.
//!   - `{new_page}`/`{np}`/`{column_break}`/… → a proposed page break.
//!   - Other known directives (`{capo}`, fonts, colours, `{x_…}`) → note
//!     `directive_not_imported`; unknown ones → note `unknown_directive`; `#` lines → note
//!     `file_comment`. Every note carries the source line and text: nothing is lost silently.
//!
//! # Page breaks
//!
//! Pages use the defaults of a new page (flow layout, 1500×1080 canvas, Arimo 42 px, natural
//! line height) and the production fit check ([`crate::pages::fit_report`]: `Page::validate`
//! and `check_fit` with `ArimoMetrics`). Text lines form **blocks**, separated by blank lines,
//! section boundaries and requested breaks. Blocks are filled greedily into pages; a page
//! breaks before the block that would make it too tall, so lines are never split and a break
//! falls at a block boundary when one exists. A **block taller than a page is split between
//! lines** (owner, ADR-0013 amendment M3.3d): it starts a new page, and each page takes as
//! many of its lines as fit (the latest line that still fits); the last part can share its
//! page with the following blocks. An over-long line is placed anyway and its page is
//! reported with `fits: false` and its problems.
//!
//! **Blank lines at the start or end of a page are not part of the page** (they only
//! separate blocks; a page centred vertically on stage would otherwise be off centre). Every
//! other line – every line with text or a chord – is on exactly one page, in order.
//!
//! # Creating the pages ([`Library::import_text_pages`])
//!
//! ADR-0013 (amendment M3.3d, owner): a page that **passes the fit gate** at import time is
//! created as a **library page** (it would pass `finish_page` unchanged); a page that **does
//! not fit** is created as a **draft-only page** (device-local, listed in
//! `PageList::unlisted_drafts`, opened with `page_detail`, finished with
//! `finish_page(…, None)`). Its **intended position** is stored with the draft (`cs-store`
//! v4 `DraftPosition`: the page before and the page after it in text order, or the pages
//! around the import position at the edges); `finish_page` inserts it right after the page
//! before it if that is in the arrangement, else right before the page after it, else at
//! the start if it was meant to be first, else at the end. All in one transaction: library
//! pages, arrangement, outbox rows, one undo entry ([`EditAction::ImportText`]) and the
//! drafts with their positions. Undo removes the library pages of the import (refused once
//! one of them has a draft or the arrangement changed); draft-only pages are
//! never touched by undo (drafts are device-local and may hold edits) – they stay listed
//! until finished or discarded.

pub mod decode;
pub mod parse;

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::arrangement::Arrangement;
use cs_domain::document::{Block, Line, PageDocument};
use cs_domain::fit::{CHORD_ROW_HEIGHT_FACTOR, FIT_TOLERANCE_PX, TextMetrics};
use cs_domain::id::{ArrangementId, BandId, PageId};
use cs_domain::metrics::ArimoMetrics;
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_store::{DraftPosition, FitStatus, PageDraft};
use serde::{Deserialize, Serialize};

pub use decode::{Encoding, MAX_IMPORT_BYTES};
pub use parse::{ImportNote, MetadataSuggestion, TextFormat};

use crate::edit::{
    EditAction, Edited, RecordSet, Subject, check_revision, commit_edit, edit_error,
    load_arrangement,
};
use crate::library::{Library, LibraryError};
use crate::pages::{FitProblem, PageList, fit_report, page_list};

/// Most pages one import may create (a song has a handful; more means the wrong file).
pub const MAX_IMPORT_PAGES: usize = 200;
/// Most lines one import may hold.
pub const MAX_IMPORT_LINES: usize = 20_000;

// =============================================================================================
// Public types
// =============================================================================================

/// Why a file cannot be imported (nothing was saved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextImportError {
    /// Larger than [`MAX_IMPORT_BYTES`].
    TooLarge { size: usize, max: usize },
    /// Not a text file (NUL bytes or many control characters).
    Binary,
    /// A byte order mark that does not match the content.
    InvalidEncoding(String),
    /// No text at all (only blank lines).
    Empty,
    /// More than [`MAX_IMPORT_LINES`] lines.
    TooManyLines { lines: usize, max: usize },
    /// More than [`MAX_IMPORT_PAGES`] pages.
    TooManyPages { pages: usize, max: usize },
    /// Lines or breaks from the UI are malformed (e.g. a break that leaves an empty page).
    InvalidInput(String),
}

impl TextImportError {
    /// Stable machine-readable code for the UI.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooLarge { .. } => "too_large",
            Self::Binary => "binary",
            Self::InvalidEncoding(_) => "invalid_encoding",
            Self::Empty => "empty",
            Self::TooManyLines { .. } => "too_many_lines",
            Self::TooManyPages { .. } => "too_many_pages",
            Self::InvalidInput(_) => "invalid_input",
        }
    }
}

impl std::fmt::Display for TextImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { size, max } => {
                write!(f, "the file is too large ({size} bytes, at most {max})")
            }
            Self::Binary => f.write_str("the file is not a text file"),
            Self::InvalidEncoding(why) | Self::InvalidInput(why) => f.write_str(why),
            Self::Empty => f.write_str("the file has no text"),
            Self::TooManyLines { lines, max } => {
                write!(
                    f,
                    "the text has {lines} lines, at most {max} can be imported"
                )
            }
            Self::TooManyPages { pages, max } => {
                write!(
                    f,
                    "the text gives {pages} pages, at most {max} can be imported"
                )
            }
        }
    }
}

impl std::error::Error for TextImportError {}

impl From<TextImportError> for LibraryError {
    fn from(e: TextImportError) -> Self {
        LibraryError::InvalidArgument(e.to_string())
    }
}

/// One page of a proposal (or of [`repaginate`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedPage {
    /// Index of the page's first line in [`ImportProposal::lines`].
    pub first_line: usize,
    /// Index after the page's last line (exclusive). Blank lines between the previous page's
    /// end and `first_line` (or after `end_line`) are not on any page.
    pub end_line: usize,
    /// The page's lines (`lines[first_line..end_line]`).
    pub lines: Vec<Line>,
    /// Passes the fit gate: becomes a library page on import, else a draft-only page.
    pub fits: bool,
    /// What does not fit (as in `FitReport`); `line` indexes are relative to this page's
    /// `lines` (add `first_line` for the proposal line).
    pub problems: Vec<FitProblem>,
    /// Characters without a stage-font glyph (warning only).
    pub missing_glyphs: Vec<String>,
}

/// The result of [`propose`]: shown before anything is saved (ADR-0013).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProposal {
    /// The format used (`text` or `chordpro`; never `auto`).
    pub format: TextFormat,
    pub encoding: Encoding,
    /// Every page line of the text, in order (canonical span form). Pass back with the
    /// breaks to [`repaginate`] / [`Library::import_text_pages`].
    pub lines: Vec<Line>,
    /// Source line (1-based) of each entry of `lines` (for notes and the preview).
    pub source_lines: Vec<u32>,
    /// Proposed breaks: indexes into `lines` where a new page starts (strictly increasing,
    /// never 0).
    pub breaks: Vec<usize>,
    /// Where text blocks start (after blank lines and section boundaries): good break points
    /// for the UI to offer.
    pub block_starts: Vec<usize>,
    /// Breaks requested by the file (`{new_page}`, form feed); included in `breaks`.
    pub requested_breaks: Vec<usize>,
    pub pages: Vec<ProposedPage>,
    pub notes: Vec<ImportNote>,
    pub metadata_suggestions: Vec<MetadataSuggestion>,
}

/// Input of [`Library::import_text_pages`]: the proposal's lines with the user's breaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextImportPages {
    pub lines: Vec<Line>,
    pub breaks: Vec<usize>,
}

/// One created page in [`TextImported`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedPage {
    pub page_id: String,
    /// `true` = library page; `false` = draft-only page (did not fit).
    pub in_library: bool,
    /// 1-based number in the arrangement (`None` for a draft-only page).
    pub number: Option<u32>,
}

/// Result of [`Library::import_text_pages`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextImported {
    /// In text order.
    pub pages: Vec<ImportedPage>,
    /// The arrangement's pages now (the draft-only pages are in `unlistedDrafts`).
    pub list: PageList,
}

// =============================================================================================
// Proposal
// =============================================================================================

/// Reads `bytes` (a file named `file_name`, used for the extension only) as `format` and
/// proposes page breaks (see the module documentation).
pub fn propose(
    bytes: &[u8],
    file_name: Option<&str>,
    format: TextFormat,
) -> Result<ImportProposal, TextImportError> {
    let (text, encoding) = decode::decode(bytes)?;
    // Chord lines above lyric lines are converted only when the format was detected (`auto`);
    // an explicit `text` keeps every line verbatim (the user's way out of a wrong guess).
    let detected = format == TextFormat::Auto;
    let format = match format {
        TextFormat::Auto => {
            let ext = file_name
                .and_then(|n| n.rsplit_once('.'))
                .map(|(_, e)| e.to_lowercase());
            if ext.is_some_and(|e| parse::CHORDPRO_EXTENSIONS.contains(&e.as_str()))
                || parse::looks_like_chordpro(&text)
            {
                TextFormat::ChordPro
            } else {
                TextFormat::Text
            }
        }
        f => f,
    };
    let parsed = match format {
        TextFormat::ChordPro => parse::parse_chordpro(&text),
        _ => parse::parse_text(&text, detected),
    };
    if parsed.lines.len() > MAX_IMPORT_LINES {
        return Err(TextImportError::TooManyLines {
            lines: parsed.lines.len(),
            max: MAX_IMPORT_LINES,
        });
    }
    let blocks = blocks(&parsed.lines, &parsed.boundaries, &parsed.forced);
    if blocks.is_empty() {
        return Err(TextImportError::Empty);
    }
    let breaks = propose_breaks(&parsed.lines, &blocks);
    let pages = repaginate(&parsed.lines, &breaks)?;
    Ok(ImportProposal {
        format,
        encoding,
        source_lines: parsed.source_lines,
        block_starts: blocks.iter().map(|b| b.start).collect(),
        requested_breaks: blocks
            .iter()
            .filter(|b| b.forced)
            .map(|b| b.start)
            .collect(),
        breaks,
        pages,
        lines: parsed.lines,
        notes: parsed.notes,
        metadata_suggestions: parsed.metadata,
    })
}

/// The pages for `lines` with page breaks before the line indexes in `breaks` (strictly
/// increasing, each in `1..lines.len()`), with their fit reports. Refused: malformed breaks,
/// a page without text (only blank lines), too many pages or lines, lines containing a line
/// break.
pub fn repaginate(lines: &[Line], breaks: &[usize]) -> Result<Vec<ProposedPage>, TextImportError> {
    Ok(segments(lines, breaks)?
        .into_iter()
        .map(|(start, end)| {
            let page = new_page(
                BandId::new_v7(),
                ArrangementId::new_v7(),
                &lines[start..end],
            );
            let report = fit_report(&page);
            ProposedPage {
                first_line: start,
                end_line: end,
                lines: lyrics(&page).to_vec(),
                fits: report.fits,
                problems: report.problems,
                missing_glyphs: report.missing_glyphs,
            }
        })
        .collect())
}

/// A blank line: no chord and only whitespace.
fn is_blank(line: &Line) -> bool {
    line.chords.is_empty() && line.spans.iter().all(|s| s.text.trim().is_empty())
}

/// The page ranges for `breaks`, without blank lines at the page edges.
fn segments(lines: &[Line], breaks: &[usize]) -> Result<Vec<(usize, usize)>, TextImportError> {
    let invalid = |why: String| Err(TextImportError::InvalidInput(why));
    if lines.len() > MAX_IMPORT_LINES {
        return Err(TextImportError::TooManyLines {
            lines: lines.len(),
            max: MAX_IMPORT_LINES,
        });
    }
    if lines
        .iter()
        .flat_map(|l| &l.spans)
        .any(|s| s.text.contains(['\n', '\r']))
    {
        return invalid("a line contains a line break".into());
    }
    if breaks.len() >= MAX_IMPORT_PAGES {
        return Err(TextImportError::TooManyPages {
            pages: breaks.len() + 1,
            max: MAX_IMPORT_PAGES,
        });
    }
    let mut out = Vec::with_capacity(breaks.len() + 1);
    let mut start = 0;
    for (k, &end) in breaks
        .iter()
        .chain(std::iter::once(&lines.len()))
        .enumerate()
    {
        let is_last = k == breaks.len();
        if !is_last && (end <= start || end >= lines.len()) {
            return invalid(format!(
                "break {end} is out of order or outside the text (1..{})",
                lines.len()
            ));
        }
        let mut s = start;
        let mut e = end;
        while s < e && is_blank(&lines[s]) {
            s += 1;
        }
        while e > s && is_blank(&lines[e - 1]) {
            e -= 1;
        }
        if s == e {
            if lines.iter().all(is_blank) {
                return Err(TextImportError::Empty);
            }
            return invalid(format!("page {} would have no text", k + 1));
        }
        out.push((s, e));
        start = end;
    }
    Ok(out)
}

/// A run of text lines (no blank line inside, no boundary inside).
#[derive(Debug, Clone, Copy)]
struct TextBlock {
    start: usize,
    end: usize,
    /// The file requests a page break before this block.
    forced: bool,
}

fn blocks(
    lines: &[Line],
    boundaries: &BTreeSet<usize>,
    forced: &BTreeSet<usize>,
) -> Vec<TextBlock> {
    let mut out: Vec<TextBlock> = Vec::new();
    let mut open: Option<TextBlock> = None;
    let mut pending_forced = false;
    for (i, line) in lines.iter().enumerate() {
        let is_forced = forced.contains(&i);
        pending_forced |= is_forced;
        if is_forced || boundaries.contains(&i) || is_blank(line) {
            out.extend(open.take());
        }
        if is_blank(line) {
            continue;
        }
        match &mut open {
            Some(b) => b.end = i + 1,
            None => {
                open = Some(TextBlock {
                    start: i,
                    end: i + 1,
                    forced: pending_forced && !out.is_empty(),
                });
                pending_forced = false;
            }
        }
    }
    out.extend(open);
    out
}

/// Height of `lines` on a new page, summed exactly like `check_fit` (same order, same f32).
fn height(lines: &[Line], line_height: f32) -> f32 {
    lines
        .iter()
        .map(|l| {
            if l.chords.is_empty() {
                line_height
            } else {
                line_height * (1.0 + CHORD_ROW_HEIGHT_FACTOR)
            }
        })
        .sum()
}

/// Greedy fill: a page breaks before the block that would make it too tall, and before a
/// block with a requested break.
fn propose_breaks(lines: &[Line], blocks: &[TextBlock]) -> Vec<usize> {
    let style = PageStyle::default();
    #[allow(clippy::cast_precision_loss)]
    let font_size = style.font_size_px as f32;
    #[allow(clippy::cast_precision_loss)]
    let line_height = style
        .line_height_px
        .map_or_else(|| ArimoMetrics.line_height(font_size), |lh| lh as f32);
    #[allow(clippy::cast_precision_loss)]
    let available = CanvasSize::default().height as f32;
    let fits = |from: usize, to: usize| {
        height(&lines[from..to], line_height) <= available + FIT_TOLERANCE_PX
    };
    let mut breaks = Vec::new();
    let mut first: Option<usize> = None;
    for b in blocks {
        match first {
            Some(f) if !b.forced && fits(f, b.end) => continue,
            Some(_) => breaks.push(b.start),
            None => {}
        }
        // The block starts a page. A block taller than a page is split between lines: each
        // page takes as many lines as fit (at least one), the rest starts the next page.
        let mut start = b.start;
        while !fits(start, b.end) {
            let mut end = start + 1;
            while end < b.end && fits(start, end + 1) {
                end += 1;
            }
            breaks.push(end);
            start = end;
        }
        first = Some(start);
    }
    breaks
}

/// A new flow page (defaults of a new page) holding `lines` (canonical form).
fn new_page(band: BandId, arrangement: ArrangementId, lines: &[Line]) -> Page {
    let mut page = Page {
        id: PageId::new_v7(),
        band_id: band,
        arrangement_id: arrangement,
        layout: Layout::Flow,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document: PageDocument::new(vec![Block::Lyrics {
            lines: lines.to_vec(),
        }]),
    };
    page.canonicalize();
    page
}

fn lyrics(page: &Page) -> &[Line] {
    match page.document.blocks.first() {
        Some(Block::Lyrics { lines }) => lines,
        _ => &[],
    }
}

// =============================================================================================
// Apply
// =============================================================================================

impl Library {
    /// Creates the pages of a text import in `arrangement` (see the module documentation):
    /// `input.lines` split before the indexes in `input.breaks` (blank lines at page edges
    /// dropped). Pages that pass the fit gate become library pages, inserted in text order at
    /// `position` (0-based among the library pages; `None` = at the end); pages that do not
    /// fit become draft-only pages. One transaction with the outbox rows, one undo entry
    /// ([`EditAction::ImportText`], `None` if no page fits) and the drafts.
    ///
    /// Refused: [`LibraryError::StaleRecord`] if the arrangement changed since
    /// `expected_revision` (`PageList::arrangement_revision`), [`LibraryError::InvalidArgument`]
    /// for malformed lines/breaks or a position past the end. Nothing is written then.
    pub fn import_text_pages(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        expected_revision: &str,
        input: &TextImportPages,
        position: Option<usize>,
    ) -> Result<Edited<TextImported>, LibraryError> {
        let ranges = segments(&input.lines, &input.breaks)?;
        let lines: Vec<Vec<Line>> = ranges
            .iter()
            .map(|&(s, e)| input.lines[s..e].to_vec())
            .collect();
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let (song, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "arrangement")? {
                    return Ok(Err(e));
                }
                let count = current.page_ids.len();
                let at = position.unwrap_or(count);
                if at > count {
                    return Ok(Err(LibraryError::InvalidArgument(format!(
                        "position {at} is past the end of the page list ({count} pages)"
                    ))));
                }
                let mut library = Vec::new();
                let mut drafts = Vec::new();
                let mut order = Vec::new();
                for page_lines in &lines {
                    let page = new_page(band, arrangement, page_lines);
                    let fits = fit_report(&page).fits;
                    order.push((page.id, fits));
                    if fits {
                        library.push(page);
                    } else {
                        drafts.push(page);
                    }
                }
                // Neighbours of each page in text order, for the intended position of a
                // draft-only page (the pages around the import position at the edges).
                let before_import = at.checked_sub(1).map(|i| current.page_ids[i]);
                let after_import = current.page_ids.get(at).copied();
                let positions: BTreeMap<PageId, DraftPosition> = order
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, fits))| !fits)
                    .map(|(j, (id, _))| {
                        let after = match j.checked_sub(1) {
                            Some(prev) => Some(order[prev].0),
                            None => before_import,
                        };
                        let before = order.get(j + 1).map(|n| n.0).or(after_import);
                        (*id, DraftPosition { after, before })
                    })
                    .collect();
                let mut updated: Arrangement = current.clone();
                for (k, p) in library.iter().enumerate() {
                    updated.page_ids.insert(at + k, p.id);
                }
                let undo = match library.first() {
                    Some(first) => commit_edit(
                        w,
                        band,
                        EditAction::ImportText,
                        &Subject::page(&song, &updated, Some(first.id)),
                        RecordSet::arrangements(vec![current]),
                        RecordSet {
                            arrangements: vec![updated.clone()],
                            pages: library,
                            ..RecordSet::default()
                        },
                    )?,
                    None => None,
                };
                for page in drafts {
                    let id = page.id;
                    w.save_page_draft(
                        band,
                        &PageDraft {
                            page,
                            base_revision: None,
                            fit_status: FitStatus::DoesntFit,
                        },
                    )?;
                    w.set_page_draft_position(band, id, positions.get(&id))?;
                }
                let pages = order
                    .into_iter()
                    .map(|(id, in_library)| ImportedPage {
                        page_id: id.to_string(),
                        in_library,
                        number: updated
                            .page_number(id)
                            .map(std::num::NonZeroU32::get)
                            .filter(|_| in_library),
                    })
                    .collect();
                Ok(Ok(Edited {
                    value: TextImported {
                        pages,
                        list: page_list(w, band, &updated)?,
                    },
                    undo,
                }))
            })
            .map_err(edit_error)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_lines(p: &[ProposedPage]) -> Vec<Vec<String>> {
        p.iter()
            .map(|p| p.lines.iter().map(Line::text).collect())
            .collect()
    }

    fn verse(name: &str, n: usize) -> String {
        (1..=n).map(|i| format!("{name} line {i}\n")).collect()
    }

    #[test]
    fn short_text_is_one_fitting_page() {
        let p = propose(
            b"\n\nLine one\nLine two\n\n",
            Some("a.txt"),
            TextFormat::Auto,
        )
        .expect("proposal");
        assert_eq!(p.format, TextFormat::Text);
        assert_eq!(p.encoding, Encoding::Utf8);
        assert!(p.breaks.is_empty());
        assert_eq!(text_lines(&p.pages), [["Line one", "Line two"]]);
        assert_eq!((p.pages[0].first_line, p.pages[0].end_line), (2, 4));
        assert!(p.pages[0].fits);
    }

    #[test]
    fn breaks_prefer_blank_lines_and_fill_pages() {
        // 22 lines of 48 px fit (1056 px); verses of 8 lines + blank separators: two verses
        // (8 + 1 + 8 = 17 lines) fit, a third (26 lines) does not.
        let text = [verse("A", 8), verse("B", 8), verse("C", 8), verse("D", 8)].join("\n");
        let p = propose(text.as_bytes(), None, TextFormat::Text).expect("proposal");
        assert_eq!(p.breaks, [18]);
        assert_eq!(p.block_starts, [0, 9, 18, 27]);
        assert_eq!(p.pages.len(), 2);
        assert!(p.pages.iter().all(|pg| pg.fits));
        assert_eq!(p.pages[0].lines.len(), 17);
        assert_eq!(p.pages[0].lines[0].text(), "A line 1");
        assert_eq!(p.pages[1].lines[0].text(), "C line 1");
    }

    #[test]
    fn a_block_taller_than_a_page_is_split_between_lines() {
        // 22 lines of 48 px fit (1056 px), 23 do not. The long block starts a new page (block
        // boundary preferred) and fills it with 22 lines; its last 8 lines share the next page
        // with the following block.
        let text = [verse("A", 3), verse("Long", 30), verse("C", 3)].join("\n");
        let p = propose(text.as_bytes(), None, TextFormat::Text).expect("proposal");
        assert_eq!(p.breaks, [4, 26]);
        assert_eq!(p.pages.len(), 3);
        assert!(p.pages.iter().all(|pg| pg.fits));
        assert_eq!(p.pages[1].lines.len(), 22);
        assert_eq!(p.pages[1].lines[0].text(), "Long line 1");
        assert_eq!(p.pages[2].lines[0].text(), "Long line 23");
        assert_eq!(p.pages[2].lines.len(), 12);
        // A block of 50 lines: 22 + 22 + 6.
        let p = propose(verse("X", 50).as_bytes(), None, TextFormat::Text).expect("50");
        assert_eq!(p.breaks, [22, 44]);
    }

    #[test]
    fn an_over_long_line_is_kept_and_marked() {
        let long = "W".repeat(200);
        let p =
            propose(format!("a\n{long}\nb").as_bytes(), None, TextFormat::Text).expect("proposal");
        assert_eq!(p.pages.len(), 1);
        assert!(!p.pages[0].fits);
        assert_eq!(p.pages[0].problems[0].code, "line_too_wide");
        assert_eq!(p.pages[0].problems[0].line, Some(1));
        assert_eq!(p.pages[0].lines[1].text(), long);
    }

    #[test]
    fn chord_rows_count_in_the_height() {
        // A line with chords is 48 × 1.8 = 86.4 px: 12 fit (1036.8), 13 do not (1123.2).
        let chorded = |n: usize| -> String { (0..n).map(|i| format!("[Am]Line {i}\n")).collect() };
        let p = propose(chorded(12).as_bytes(), None, TextFormat::ChordPro).expect("12");
        assert_eq!(p.pages.len(), 1);
        assert!(p.pages[0].fits);
        let p = propose(chorded(13).as_bytes(), None, TextFormat::ChordPro).expect("13");
        assert_eq!(p.breaks, [12], "split after the last line that fits");
        assert!(p.pages.iter().all(|pg| pg.fits));
        // Separated by blank lines: k chord lines + (k - 1) blanks fit while
        // 86.4 k + 48 (k - 1) <= 1080, i.e. k = 8.
        let p = propose(
            chorded(13).replace('\n', "\n\n").as_bytes(),
            None,
            TextFormat::ChordPro,
        )
        .expect("blocks");
        assert_eq!(p.pages.len(), 2);
        assert_eq!(p.pages[0].lines.len(), 15);
        assert!(p.pages.iter().all(|pg| pg.fits));
    }

    #[test]
    fn requested_breaks_are_proposed() {
        let p =
            propose(b"{title: T}\na\n{new_page}\nb\n", None, TextFormat::Auto).expect("proposal");
        assert_eq!(p.format, TextFormat::ChordPro);
        assert_eq!(p.breaks, [1]);
        assert_eq!(p.requested_breaks, [1]);
        assert_eq!(text_lines(&p.pages), [["a"], ["b"]]);
    }

    #[test]
    fn extension_selects_chordpro() {
        let p = propose(b"[Am]x", Some("Song.CHO"), TextFormat::Auto).expect("proposal");
        assert_eq!(p.format, TextFormat::ChordPro);
        let p = propose(b"[Am]x", Some("Song.txt"), TextFormat::Auto).expect("proposal");
        assert_eq!(p.format, TextFormat::Text);
        let p = propose(b"[Am]x", Some("Song.txt"), TextFormat::ChordPro).expect("proposal");
        assert_eq!(p.format, TextFormat::ChordPro);
    }

    #[test]
    fn empty_and_blank_files_are_refused() {
        for empty in [&b""[..], b"\n\n  \n", b"{title: only metadata}"] {
            assert_eq!(
                propose(empty, Some("x.cho"), TextFormat::Auto),
                Err(TextImportError::Empty)
            );
        }
    }

    #[test]
    fn repaginate_validates_breaks() {
        let lines = propose(b"a\n\nb\nc", None, TextFormat::Text)
            .expect("proposal")
            .lines;
        assert_eq!(
            text_lines(&repaginate(&lines, &[]).expect("one")),
            [["a", "", "b", "c"]]
        );
        assert_eq!(
            text_lines(&repaginate(&lines, &[3]).expect("two")),
            [vec!["a", "", "b"], vec!["c"]]
        );
        for bad in [&[0][..], &[4], &[3, 3], &[3, 2], &[1, 2]] {
            assert!(
                matches!(
                    repaginate(&lines, bad),
                    Err(TextImportError::InvalidInput(_))
                ),
                "{bad:?}"
            );
        }
        let too_many: Vec<usize> = (1..=MAX_IMPORT_PAGES).collect();
        assert!(matches!(
            repaginate(&lines, &too_many),
            Err(TextImportError::TooManyPages { .. })
        ));
    }
}
