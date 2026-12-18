//! Legacy rows → a fresh [`BandLibrary`] (sample data, ADR-0003: lossy, not a migration).
//!
//! Every skipped, repaired or approximated item is counted by kind in [`Counts`]; no source text
//! ever goes into a count key.

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::ValidationError;
use cs_domain::arrangement::Arrangement;
use cs_domain::band::{Band, BandSettings};
use cs_domain::document::{Block, PageDocument};
use cs_domain::fit::{TextMetrics, check_fit};
use cs_domain::id::{
    ArrangementId, BandId, PageId, SetEntryId, SetId, ShowId, ShowSetEntryId, SongId,
};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::library::BandLibrary;
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use cs_domain::song::{Bpm, DURATION_RANGE_S, Song};
use rusqlite::types::Value;

use crate::html::{HtmlStats, html_to_lines, looks_like_chord_line};
use crate::legacy::{LegacyData, LegacyPage, int};

/// Counts by kind (sorted keys).
pub type Counts = BTreeMap<String, u64>;

fn bump(c: &mut Counts, kind: &str) {
    *c.entry(kind.to_owned()).or_default() += 1;
}

/// Kinds of failed validation rules, e.g. `invalid_song:song.title` (indices removed).
fn bump_invalid(c: &mut Counts, record: &str, errors: &[ValidationError]) {
    let paths: BTreeSet<String> = errors.iter().map(|e| strip_indices(&e.path)).collect();
    for p in paths {
        bump(c, &format!("invalid_{record}:{p}"));
    }
}

fn strip_indices(path: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in path.chars() {
        match ch {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Conservative monospace metrics for the fit warning count (regular 0.6 em, bold 0.7 em,
/// wide characters 1.2 em, line height 1.2 em). The real stage font is narrower, so this
/// over-reports rather than under-reports.
struct ConservativeMetrics;

impl TextMetrics for ConservativeMetrics {
    fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32 {
        let em: f32 = text
            .chars()
            .map(|c| {
                if c.len_utf16() == 2 || u32::from(c) >= 0x2E80 {
                    1.2
                } else if bold {
                    0.7
                } else {
                    0.6
                }
            })
            .sum();
        em * font_size_px
    }

    fn line_height(&self, font_size_px: f32) -> f32 {
        font_size_px * 1.2
    }
}

/// Result of the mapping.
pub struct Mapped {
    pub library: BandLibrary,
    pub counts: Counts,
    pub html: HtmlStats,
}

/// Maps the legacy rows to one band named `band_name`.
pub fn build(data: &LegacyData, band_name: &str) -> Result<Mapped, Vec<ValidationError>> {
    let band = Band {
        id: BandId::new_v7(),
        name: band_name.to_owned(),
        settings: BandSettings::default(),
    };
    band.validate()?;
    let band_id = band.id;
    let palette = band.settings.voice_palette.clone();
    let mut c = Counts::new();
    let mut html = HtmlStats::default();
    let mut lib = BandLibrary {
        band,
        members: Vec::new(),
        songs: Vec::new(),
        arrangements: Vec::new(),
        pages: Vec::new(),
        sets: Vec::new(),
        shows: Vec::new(),
        personal_contents: Vec::new(),
        assets: Vec::new(),
    };

    // Songs (+ one default arrangement each). legacy id → index into lib.arrangements.
    let mut songs: BTreeMap<i64, usize> = BTreeMap::new();
    let mut by_id: Vec<_> = data.songs.iter().collect();
    by_id.sort_by_key(|s| s.id);
    for s in by_id {
        let Some(legacy_id) = s.id else {
            bump(&mut c, "song_missing_id");
            continue;
        };
        if songs.contains_key(&legacy_id) {
            bump(&mut c, "song_duplicate_id");
            continue;
        }
        let title = s.name.as_deref().map(str::trim).unwrap_or_default();
        if title.is_empty() {
            bump(&mut c, "song_missing_title");
            continue;
        }
        let arrangement_id = ArrangementId::new_v7();
        let mut song = Song::new(SongId::new_v7(), band_id, title, arrangement_id);
        song.artist = s
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned);
        song.key = s.pitch.as_deref().and_then(|p| parse_key(p, &mut c));
        song.bpm = parse_tempo(&s.tempo, &mut c);
        song.duration_s = parse_duration(&s.duration, &mut c);
        if let Err(e) = song.validate() {
            bump_invalid(&mut c, "song", &e);
            continue;
        }
        let arrangement = Arrangement {
            id: arrangement_id,
            band_id,
            song_id: song.id,
            name: "Default".to_owned(),
            page_ids: Vec::new(),
            key_override: None,
            bpm_override: None,
            notes: None,
        };
        songs.insert(legacy_id, lib.arrangements.len());
        lib.songs.push(song);
        lib.arrangements.push(arrangement);
    }

    // Pages, ordered by (song, page number, rowid); missing page numbers last.
    let mut pages: Vec<(usize, &LegacyPage)> = data.pages.iter().enumerate().collect();
    pages.sort_by_key(|(row, p)| (p.song, p.page.is_none(), p.page, *row));
    let mut seen_numbers: BTreeSet<(i64, i64)> = BTreeSet::new();
    for (_, p) in pages {
        let Some(&arr) = p.song.and_then(|s| songs.get(&s)) else {
            bump(&mut c, "page_orphaned");
            continue;
        };
        match (p.song, p.page) {
            (Some(s), Some(n)) if !seen_numbers.insert((s, n)) => {
                bump(&mut c, "page_duplicate_number_kept");
            }
            (_, None) => bump(&mut c, "page_missing_number_kept_last"),
            _ => {}
        }
        let (lines, stats) = html_to_lines(p.content.as_deref().unwrap_or_default(), &palette);
        html.add(&stats);
        if lines.is_empty() {
            bump(&mut c, "page_empty_skipped");
            continue;
        }
        let chord_like = lines.iter().filter(|l| looks_like_chord_line(l)).count();
        let line_count = lines.len();
        let arrangement = &mut lib.arrangements[arr];
        let page = Page {
            id: PageId::new_v7(),
            band_id,
            arrangement_id: arrangement.id,
            layout: Layout::Flow,
            design: CanvasSize::default(),
            style: PageStyle::default(),
            document: PageDocument::new(vec![Block::Lyrics { lines }]),
        };
        if let Err(e) = page.validate() {
            bump_invalid(&mut c, "page", &e);
            continue;
        }
        if !check_fit(&page, &ConservativeMetrics).is_empty() {
            bump(&mut c, "page_fit_warning");
        }
        *c.entry("lines".to_owned()).or_default() += line_count as u64;
        if chord_like > 0 {
            *c.entry("chord_like_lines_kept_as_text".to_owned())
                .or_default() += chord_like as u64;
        }
        arrangement.page_ids.push(page.id);
        lib.pages.push(page);
    }

    // Shows.
    let mut shows: BTreeMap<i64, usize> = BTreeMap::new();
    let mut by_id: Vec<_> = data.shows.iter().collect();
    by_id.sort_by_key(|s| s.id);
    for s in by_id {
        let Some(legacy_id) = s.id else {
            bump(&mut c, "show_missing_id");
            continue;
        };
        if shows.contains_key(&legacy_id) {
            bump(&mut c, "show_duplicate_id");
            continue;
        }
        let label = s.label.as_deref().map(str::trim).unwrap_or_default();
        let name = if label.is_empty() {
            bump(&mut c, "show_label_missing_generated");
            format!("Show {}", shows.len() + 1)
        } else {
            label.to_owned()
        };
        let date = match s.finish.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(f) => {
                let parsed = f.get(..10).and_then(|d| d.parse::<ShowDate>().ok());
                if parsed.is_none() {
                    bump(&mut c, "show_date_unparsable");
                }
                parsed
            }
        };
        shows.insert(legacy_id, lib.shows.len());
        lib.shows.push(Show {
            id: ShowId::new_v7(),
            band_id,
            name,
            date,
            venue: None,
            notes: None,
            sets: Vec::new(),
        });
    }

    // Sets: one Set per (show, idset), entries by (position, rowid).
    type Entries = Vec<(Option<i64>, usize, Option<i64>)>;
    let mut grouped: BTreeMap<i64, BTreeMap<i64, Entries>> = BTreeMap::new();
    for (row, r) in data.sets.iter().enumerate() {
        let Some(show) = r.show.filter(|s| shows.contains_key(s)) else {
            bump(&mut c, "set_row_unknown_show");
            continue;
        };
        let Some(set) = r.set else {
            bump(&mut c, "set_row_missing_set_number");
            continue;
        };
        grouped
            .entry(show)
            .or_default()
            .entry(set)
            .or_default()
            .push((r.position, row, r.song));
    }
    for (show, sets) in grouped {
        let show_index = shows[&show];
        for (ordinal, (_, mut rows)) in sets.into_iter().enumerate() {
            rows.sort_by_key(|&(pos, row, _)| (pos.is_none(), pos, row));
            let mut positions = BTreeSet::new();
            let mut entries = Vec::new();
            for (pos, _, song) in rows {
                if let Some(p) = pos
                    && !positions.insert(p)
                {
                    bump(&mut c, "set_entry_duplicate_position_kept");
                }
                let Some(&arr) = song.and_then(|s| songs.get(&s)) else {
                    bump(&mut c, "set_entry_dangling_song_skipped");
                    continue;
                };
                entries.push(SetEntry {
                    id: SetEntryId::new_v7(),
                    song_id: lib.arrangements[arr].song_id,
                    arrangement_id: None,
                    key_override: None,
                    bpm_override: None,
                    note: None,
                });
            }
            let n = ordinal + 1;
            let show = &mut lib.shows[show_index];
            let set = Set {
                id: SetId::new_v7(),
                band_id,
                name: format!("{} – Set {n}", show.name),
                entries,
            };
            if let Err(e) = set.validate() {
                bump_invalid(&mut c, "set", &e);
                continue;
            }
            if set.entries.is_empty() {
                bump(&mut c, "set_empty_kept");
            }
            show.sets.push(ShowSetEntry {
                id: ShowSetEntryId::new_v7(),
                set_id: set.id,
                label: Some(format!("Set {n}")),
            });
            lib.sets.push(set);
        }
    }
    // Shows validated last (their set slots are complete now); an invalid show is dropped
    // together with its sets.
    let mut kept_shows = Vec::new();
    for show in std::mem::take(&mut lib.shows) {
        match show.validate() {
            Ok(()) => kept_shows.push(show),
            Err(e) => {
                bump_invalid(&mut c, "show", &e);
                let ids: BTreeSet<SetId> = show.sets.iter().map(|s| s.set_id).collect();
                lib.sets.retain(|s| !ids.contains(&s.id));
            }
        }
    }
    lib.shows = kept_shows;

    Ok(Mapped {
        library: lib,
        counts: c,
        html,
    })
}

/// Key from `pitch`: English notation first, then German (`H`); empty → none.
fn parse_key(pitch: &str, c: &mut Counts) -> Option<MusicalKey> {
    let pitch = pitch.trim();
    if pitch.is_empty() {
        return None;
    }
    if let Ok(k) = MusicalKey::parse(pitch, KeyNotation::English) {
        if matches!(pitch, "B" | "Bm") {
            // German data would mean B flat here; read as B natural (English first).
            bump(c, "key_ambiguous_b_read_as_english");
        }
        return Some(k);
    }
    if let Ok(k) = MusicalKey::parse(pitch, KeyNotation::German) {
        bump(c, "key_german_notation");
        return Some(k);
    }
    bump(c, "key_parse_failure");
    None
}

/// BPM from `tempo`: 0 / null / empty → none; out of range or unparsable → none (counted).
fn parse_tempo(v: &Value, c: &mut Counts) -> Option<Bpm> {
    let value: Option<f64> = match v {
        Value::Null => None,
        #[allow(clippy::cast_precision_loss)]
        Value::Integer(i) => Some(*i as f64),
        Value::Real(f) => Some(*f),
        Value::Text(s) if s.trim().is_empty() => None,
        Value::Text(s) => match s.trim().parse::<f64>() {
            Ok(f) => Some(f),
            Err(_) => {
                bump(c, "tempo_unparsable");
                return None;
            }
        },
        Value::Blob(_) => {
            bump(c, "tempo_unparsable");
            return None;
        }
    };
    let value = value.filter(|&f| f != 0.0);
    let Some(f) = value else {
        bump(c, "tempo_unknown");
        return None;
    };
    let hundredths = (f * 100.0).round();
    let bpm = (0.0..=f64::from(u32::MAX))
        .contains(&hundredths)
        .then(|| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let h = hundredths as u32;
            Bpm::from_hundredths(h).ok()
        })
        .flatten();
    if bpm.is_none() {
        bump(c, "tempo_out_of_range");
    }
    bpm
}

/// Duration in seconds from `duration` (`[h:]mm:ss[.fff]` text or a number of seconds);
/// zero / null → none; unparsable or out of range → none (counted).
fn parse_duration(v: &Value, c: &mut Counts) -> Option<u32> {
    let seconds: Option<i64> = match v {
        Value::Null => None,
        Value::Text(s) if s.trim().is_empty() => None,
        Value::Text(s) if s.contains(':') => {
            let parts: Option<Vec<i64>> = s
                .trim()
                .split(':')
                .map(|p| {
                    let whole = p.split('.').next().unwrap_or_default();
                    (!whole.is_empty() && whole.bytes().all(|b| b.is_ascii_digit()))
                        .then(|| whole.parse::<i64>().ok())
                        .flatten()
                })
                .collect();
            match parts.as_deref() {
                Some([m, s]) => Some(m * 60 + s),
                Some([h, m, s]) => Some(h * 3600 + m * 60 + s),
                _ => {
                    bump(c, "duration_unparsable");
                    return None;
                }
            }
        }
        other => match int(other.clone()) {
            Some(n) => Some(n),
            None => {
                bump(c, "duration_unparsable");
                return None;
            }
        },
    };
    let Some(s) = seconds.filter(|&s| s != 0) else {
        bump(c, "duration_unknown");
        return None;
    };
    let ok = u32::try_from(s)
        .ok()
        .filter(|s| (DURATION_RANGE_S.0..=DURATION_RANGE_S.1).contains(s));
    if ok.is_none() {
        bump(c, "duration_out_of_range");
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let mut c = Counts::new();
        let k = |p: &str, c: &mut Counts| parse_key(p, c).map(|k| k.to_string());
        assert_eq!(k("Em", &mut c).as_deref(), Some("Em"));
        assert_eq!(k(" H ", &mut c).as_deref(), Some("B"));
        assert_eq!(k("Hm", &mut c).as_deref(), Some("Bm"));
        assert_eq!(k("B", &mut c).as_deref(), Some("B"));
        assert_eq!(k("X7", &mut c), None);
        assert_eq!(k("", &mut c), None);
        assert_eq!(c["key_german_notation"], 2);
        assert_eq!(c["key_ambiguous_b_read_as_english"], 1);
        assert_eq!(c["key_parse_failure"], 1);
    }

    #[test]
    fn tempo_and_duration() {
        let mut c = Counts::new();
        assert_eq!(parse_tempo(&Value::Integer(0), &mut c), None);
        assert_eq!(parse_tempo(&Value::Null, &mut c), None);
        assert_eq!(
            parse_tempo(&Value::Integer(120), &mut c).map(Bpm::hundredths),
            Some(12_000)
        );
        assert_eq!(parse_tempo(&Value::Integer(999), &mut c), None);
        assert_eq!(parse_tempo(&Value::Text("x".into()), &mut c), None);
        assert_eq!(c["tempo_unknown"], 2);
        assert_eq!(c["tempo_out_of_range"], 1);
        assert_eq!(c["tempo_unparsable"], 1);

        let d = |v: Value, c: &mut Counts| parse_duration(&v, c);
        assert_eq!(d(Value::Text("00:03:25".into()), &mut c), Some(205));
        assert_eq!(d(Value::Text("4:05".into()), &mut c), Some(245));
        assert_eq!(d(Value::Text("4:05.5".into()), &mut c), Some(245));
        assert_eq!(d(Value::Integer(180), &mut c), Some(180));
        assert_eq!(d(Value::Text("00:00:00".into()), &mut c), None);
        assert_eq!(d(Value::Text("a:b".into()), &mut c), None);
        assert_eq!(d(Value::Text("03:00:00".into()), &mut c), None);
        assert_eq!(c["duration_unknown"], 1);
        assert_eq!(c["duration_unparsable"], 1);
        assert_eq!(c["duration_out_of_range"], 1);
    }

    #[test]
    fn index_stripping() {
        assert_eq!(
            strip_indices("page.document.blocks[0].lines[3].spans[1].text"),
            "page.document.blocks.lines.spans.text"
        );
    }
}
