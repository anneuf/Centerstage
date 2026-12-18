//! Stage compliance of pages (ADR-0013 "defence in depth", M3.3e).
//!
//! A page may only reach the stage if it passes the same gate as leaving the page editor
//! (`cs_app::pages::fit_report`): structural validation (`Page::validate`) and the fit rule
//! (`cs_domain::fit::check_fit`) with the production stage font metrics
//! ([`ArimoMetrics`], pure data tables: available on wasm32 too). [`crate::build_snapshot`]
//! runs it on every page it includes and refuses the show with
//! [`crate::SnapshotError::PagesNotCompliant`] if any page fails; loading a stored snapshot
//! ([`crate::Snapshot::from_bytes`]) does **not** run it (a stored snapshot was checked when
//! it was built; see the contract `show-snapshot.md`). [`crate::Snapshot::non_compliant_pages`]
//! re-runs it on demand (the stage server logs the result when it restores a show).
//!
//! The problem codes are those of `cs_app::pages::FitProblem::code`. Missing glyphs are not a
//! problem (they are measured on the safe side, ADR-0013 amendment M2.4b).

use std::fmt;

use cs_domain::fit::{FitViolationKind, check_fit};
use cs_domain::id::{ArrangementId, PageId, SongId};
use cs_domain::metrics::ArimoMetrics;
use cs_domain::page::Page;

/// Most pages listed in the `Display` text of a [`crate::SnapshotError::PagesNotCompliant`]
/// (the rest as "and N more pages"); the error value itself lists all of them.
pub const MAX_LISTED_PAGES: usize = 5;

/// One reason a page may not reach the stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProblem {
    /// `invalid` (structure, e.g. a chord anchor past the line end), `line_too_wide`,
    /// `too_tall`, `chords_overlap`, `chord_past_right_edge`, `outside_frame` or
    /// `element_too_small`.
    pub code: &'static str,
    /// Location like a validation error (`page.document.blocks[0].lines[3].chords[1]`).
    pub path: String,
    /// English detail.
    pub detail: String,
}

impl fmt::Display for PageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.code {
            "invalid" => "invalid content",
            "line_too_wide" => "a line is too wide",
            "too_tall" => "the text is too tall",
            "chords_overlap" => "chord labels overlap",
            "chord_past_right_edge" => "a chord passes the right edge",
            "outside_frame" => "an element is outside the frame",
            "element_too_small" => "an element is too small",
            other => other,
        };
        write!(f, "{what} ({}: {})", self.path, self.detail)
    }
}

/// A page of a show that fails the stage compliance check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonCompliantPage {
    pub song_id: SongId,
    pub song_title: String,
    pub arrangement_id: ArrangementId,
    pub arrangement_name: String,
    pub page_id: PageId,
    /// 1-based position in the arrangement.
    pub page_number: u32,
    /// Never empty.
    pub problems: Vec<PageProblem>,
}

impl fmt::Display for NonCompliantPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "song \"{}\" (arrangement \"{}\"), page {}: ",
            self.song_title, self.arrangement_name, self.page_number
        )?;
        if let Some(first) = self.problems.first() {
            write!(f, "{first}")?;
        }
        match self.problems.len() {
            0 | 1 => Ok(()),
            2 => f.write_str(" and 1 more problem"),
            n => write!(f, " and {} more problems", n - 1),
        }
    }
}

/// The compliance check for one page: structure first, then the fit rule; empty = the page
/// may reach the stage.
#[must_use]
pub fn page_problems(page: &Page) -> Vec<PageProblem> {
    let mut out = Vec::new();
    if let Err(errors) = page.validate() {
        for e in errors {
            out.push(PageProblem {
                code: "invalid",
                path: e.path.clone(),
                detail: e.kind.to_string(),
            });
        }
    }
    for v in check_fit(page, &ArimoMetrics) {
        let (code, detail) = match v.kind {
            FitViolationKind::LineTooWide { width, available } => (
                "line_too_wide",
                format!("the line is {width:.1} px wide, {available:.1} px are available"),
            ),
            FitViolationKind::TooTall { height, available } => (
                "too_tall",
                format!("the content is {height:.1} px tall, {available:.1} px are available"),
            ),
            FitViolationKind::ChordsOverlap { other_chord } => (
                "chords_overlap",
                format!("the chord label overlaps chord {other_chord} of the same line"),
            ),
            FitViolationKind::ChordPastRightEdge { right, available } => (
                "chord_past_right_edge",
                format!("the chord label ends at {right:.1} px, {available:.1} px are available"),
            ),
            FitViolationKind::OutsideFrame {
                right,
                bottom,
                width,
                height,
            } => (
                "outside_frame",
                format!(
                    "the element ends at {right}×{bottom} px, the frame is {width}×{height} px"
                ),
            ),
            FitViolationKind::ElementTooSmall { w, h, min } => (
                "element_too_small",
                format!("the element is {w}×{h} px, at least {min}×{min} px are needed"),
            ),
        };
        out.push(PageProblem {
            code,
            path: v.path,
            detail,
        });
    }
    out
}

/// `Display` of a list of non-compliant pages (at most [`MAX_LISTED_PAGES`]).
pub(crate) fn fmt_pages(f: &mut fmt::Formatter<'_>, pages: &[NonCompliantPage]) -> fmt::Result {
    for (i, p) in pages.iter().take(MAX_LISTED_PAGES).enumerate() {
        if i > 0 {
            f.write_str("; ")?;
        }
        write!(f, "{p}")?;
    }
    if pages.len() > MAX_LISTED_PAGES {
        write!(f, "; and {} more pages", pages.len() - MAX_LISTED_PAGES)?;
    }
    Ok(())
}
