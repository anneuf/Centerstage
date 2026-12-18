//! Text → lines for the text import: plain text (every line verbatim) and ChordPro (inline
//! chords, directives, sections). Pure functions.

use std::collections::BTreeSet;

use cs_domain::document::{Chord, Line, Span};
use serde::Serialize;

use super::decode::is_stray_control;

/// The input format of a text import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    /// Decide from the file extension, else from the content.
    Auto,
    /// Plain text: every line verbatim, no chords, no directives. (With [`TextFormat::Auto`],
    /// plain text also converts chord lines above lyric lines into chords.)
    Text,
    /// ChordPro: `[Am]` chords, `{directive}` lines, `#` comments.
    #[serde(rename = "chordpro")]
    ChordPro,
}

/// File extensions read as ChordPro (lower case, without the dot).
pub const CHORDPRO_EXTENSIONS: [&str; 5] = ["cho", "chordpro", "chopro", "crd", "pro"];

/// Something the import did not turn into page text, or changed – shown in the preview so
/// nothing is lost silently.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportNote {
    /// `directive_not_imported` (a known ChordPro directive with no page equivalent, e.g.
    /// `{capo: 2}`), `unknown_directive`, `file_comment` (a ChordPro `#` line),
    /// `chorus_reference` (`{chorus}`: "repeat the chorus here", no text of its own),
    /// `bracket_kept_as_text` (`[…]` that is not a chord symbol – annotation, empty or with
    /// spaces – kept as text), `chords_share_position` (two chords on one character; both
    /// kept, the fit check marks them), `unclosed_section` (a section not ended before the
    /// end of the file), `control_characters_removed` (`count` of them; not text),
    /// `chord_line_converted` (plain text: a chord line became chords on the next line; `text`
    /// = the chord line), `lyric_line_extended` (`count` spaces added so a chord past the end
    /// of the lyric line keeps its column).
    pub code: &'static str,
    /// Source line (1-based) the note is about.
    pub line: Option<u32>,
    /// The source text concerned (the whole directive line, the bracket, …).
    pub text: Option<String>,
    pub count: Option<u32>,
}

/// A ChordPro metadata directive, offered to the user for the song's fields – never applied
/// by the import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataSuggestion {
    /// `title`, `subtitle`, `artist`, `key`, `tempo` or `time` (ChordPro names; the song
    /// fields are title, artist, key, BPM and time signature – a subtitle has none).
    pub field: &'static str,
    /// As written in the file (trimmed).
    pub value: String,
    /// Source line (1-based).
    pub line: u32,
}

/// The result of parsing: page lines plus what the break proposal and the preview need.
#[derive(Debug, Default)]
pub(super) struct Parsed {
    /// Canonical span form.
    pub lines: Vec<Line>,
    /// Source line (1-based) of each line.
    pub source_lines: Vec<u32>,
    /// Line indexes where a section starts or ends (a block boundary even without a blank
    /// line).
    pub boundaries: BTreeSet<usize>,
    /// Line indexes before which a page break is requested (`{new_page}`, form feed).
    pub forced: BTreeSet<usize>,
    pub notes: Vec<ImportNote>,
    pub metadata: Vec<MetadataSuggestion>,
}

impl Parsed {
    fn push(&mut self, line: Line, source: u32) {
        let mut line = line;
        line.canonicalize();
        self.lines.push(line);
        self.source_lines.push(source);
    }

    fn note(&mut self, code: &'static str, line: u32, text: Option<&str>) {
        self.notes.push(ImportNote {
            code,
            line: Some(line),
            text: text.map(str::to_owned),
            count: None,
        });
    }
}

/// Physical lines of `text` with their 1-based number; any line ending (`\r\n`, `\r`, `\n`,
/// U+0085, U+2028, U+2029). A form feed also ends a line and requests a page break before
/// the next one (`true`).
fn physical_lines(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push((std::mem::take(&mut cur), false));
            }
            '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                out.push((std::mem::take(&mut cur), false));
            }
            '\u{0C}' => out.push((std::mem::take(&mut cur), true)),
            _ => cur.push(c),
        }
    }
    out.push((cur, false));
    out
}

/// Removes stray control characters (not text) and counts them.
fn strip_controls(line: &str, removed: &mut u32) -> String {
    line.chars()
        .filter(|&c| {
            let stray = is_stray_control(c);
            if stray {
                *removed += 1;
            }
            !stray
        })
        .collect()
}

fn plain(text: &str, bold: bool) -> Line {
    Line {
        spans: vec![Span {
            text: text.to_owned(),
            voice: None,
            bold,
        }],
        chords: Vec::new(),
    }
}

fn number(i: usize) -> u32 {
    u32::try_from(i + 1).unwrap_or(u32::MAX)
}

/// Shared driver: splits lines, removes controls, records form feeds; `each` handles one line.
fn parse_lines(text: &str, mut each: impl FnMut(&mut Parsed, &str, u32)) -> Parsed {
    let mut parsed = Parsed::default();
    let mut removed = 0u32;
    let mut first_removed = None;
    for (i, (raw, form_feed)) in physical_lines(text).into_iter().enumerate() {
        let before = removed;
        let line = strip_controls(&raw, &mut removed);
        if removed > before && first_removed.is_none() {
            first_removed = Some(number(i));
        }
        each(&mut parsed, &line, number(i));
        if form_feed {
            parsed.forced.insert(parsed.lines.len());
        }
    }
    if removed > 0 {
        parsed.notes.push(ImportNote {
            code: "control_characters_removed",
            line: first_removed,
            text: None,
            count: Some(removed),
        });
    }
    parsed
}

/// Plain text: every line verbatim; with `chord_lines`, chord sheets are converted (see
/// [`convert_chord_lines`]).
pub(super) fn parse_text(text: &str, chord_lines: bool) -> Parsed {
    let mut parsed = parse_lines(text, |p, line, n| p.push(plain(line, false), n));
    if chord_lines {
        convert_chord_lines(&mut parsed);
    }
    parsed
}

/// A chord token of a plain-text chord line: a chord symbol ([`looks_like_chord`]) or "no
/// chord" (`N.C.`, `N.C`, `NC`, any case).
fn is_chord_token(token: &str) -> bool {
    matches!(token.to_ascii_uppercase().as_str(), "N.C." | "N.C" | "NC") || looks_like_chord(token)
}

/// A line with at least one token where every whitespace-separated token is a chord.
fn is_chord_line(text: &str) -> bool {
    let mut tokens = text.split_whitespace().peekable();
    tokens.peek().is_some() && tokens.all(is_chord_token)
}

/// Tab stops of the column grid (as in a text editor).
const TAB_COLUMNS: usize = 8;

/// Start column of every character of `text` (tabs advance to the next tab stop), and the
/// total width in columns.
fn columns(text: &str) -> (Vec<usize>, usize) {
    let mut col = 0;
    let starts = text
        .chars()
        .map(|c| {
            let start = col;
            col = if c == '\t' {
                (col / TAB_COLUMNS + 1) * TAB_COLUMNS
            } else {
                col + 1
            };
            start
        })
        .collect();
    (starts, col)
}

/// Plain-text chord sheets (owner, ADR-0013 amendment M3.3d): a line made only of chord
/// tokens, directly followed by a lyric line (not blank, not a chord line, no requested break
/// between them), becomes chords on that lyric line, anchored by column: a chord starting in
/// column `c` sits on the lyric character that covers column `c` (UTF-16 offset). A chord
/// past the end of the lyric line extends the line with spaces up to its column (never
/// dropped; note `lyric_line_extended` with the number of spaces). Each converted line gets
/// a note `chord_line_converted` with the chord line's text. Chord symbols are kept as typed.
fn convert_chord_lines(p: &mut Parsed) {
    let old_lines = std::mem::take(&mut p.lines);
    let old_sources = std::mem::take(&mut p.source_lines);
    let mut new_index = Vec::with_capacity(old_lines.len() + 1);
    let mut i = 0;
    while i < old_lines.len() {
        let text = old_lines[i].text();
        let next = old_lines.get(i + 1).map(Line::text);
        let convert = is_chord_line(&text)
            && !p.forced.contains(&(i + 1))
            && next
                .as_deref()
                .is_some_and(|l| !l.trim().is_empty() && !is_chord_line(l));
        if let (true, Some(lyric)) = (convert, next) {
            let line = chorded_line(p, &text, old_sources[i], &lyric, old_sources[i + 1]);
            new_index.push(p.lines.len());
            new_index.push(p.lines.len());
            p.lines.push(line);
            p.source_lines.push(old_sources[i + 1]);
            i += 2;
        } else {
            new_index.push(p.lines.len());
            p.lines.push(old_lines[i].clone());
            p.source_lines.push(old_sources[i]);
            i += 1;
        }
    }
    new_index.push(p.lines.len());
    p.forced = p.forced.iter().map(|&f| new_index[f]).collect();
    p.boundaries = p.boundaries.iter().map(|&b| new_index[b]).collect();
}

fn chorded_line(p: &mut Parsed, chords: &str, chord_n: u32, lyric: &str, lyric_n: u32) -> Line {
    p.note("chord_line_converted", chord_n, Some(chords));
    let mut text = lyric.to_owned();
    let (starts, mut width) = columns(&text);
    let mut out: Vec<Chord> = Vec::new();
    let mut padded = 0usize;
    let (chord_cols, _) = columns(chords);
    let chord_chars: Vec<char> = chords.chars().collect();
    let mut k = 0;
    while k < chord_chars.len() {
        if chord_chars[k].is_whitespace() {
            k += 1;
            continue;
        }
        let col = chord_cols[k];
        let mut symbol = String::new();
        while k < chord_chars.len() && !chord_chars[k].is_whitespace() {
            symbol.push(chord_chars[k]);
            k += 1;
        }
        let at = if col < width {
            // The character covering `col` (a tab covers several columns).
            let idx = starts.partition_point(|&s| s <= col) - 1;
            utf16_len(&text.chars().take(idx).collect::<String>())
        } else {
            let pad = col - width;
            text.extend(std::iter::repeat_n(' ', pad));
            padded += pad;
            width = col;
            utf16_len(&text)
        };
        if out.last().is_some_and(|c| c.at == at) {
            p.note("chords_share_position", chord_n, Some(&symbol));
        }
        out.push(Chord { at, symbol });
    }
    if padded > 0 {
        p.notes.push(ImportNote {
            code: "lyric_line_extended",
            line: Some(lyric_n),
            text: None,
            count: Some(u32::try_from(padded).unwrap_or(u32::MAX)),
        });
    }
    let mut line = Line {
        spans: vec![Span {
            text,
            voice: None,
            bold: false,
        }],
        chords: out,
    };
    line.canonicalize();
    line
}

/// What a directive does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Directive {
    Meta(&'static str),
    /// `{meta: name value}`.
    GenericMeta,
    Comment,
    StartSection {
        verbatim: bool,
    },
    EndSection,
    ChorusReference,
    PageBreak,
    /// Known, but nothing on a page corresponds to it.
    NotImported,
}

fn classify(name: &str) -> Option<Directive> {
    use Directive as D;
    Some(match name {
        "title" | "t" => D::Meta("title"),
        "subtitle" | "st" => D::Meta("subtitle"),
        "artist" => D::Meta("artist"),
        "key" => D::Meta("key"),
        "tempo" => D::Meta("tempo"),
        "time" => D::Meta("time"),
        "meta" => D::GenericMeta,
        "comment" | "c" | "comment_italic" | "ci" | "comment_box" | "cb" | "highlight" => {
            D::Comment
        }
        "start_of_tab" | "sot" | "start_of_grid" | "sog" => D::StartSection { verbatim: true },
        "soc" | "sov" | "sob" => D::StartSection { verbatim: false },
        "eoc" | "eov" | "eob" | "eot" | "eog" => D::EndSection,
        "chorus" => D::ChorusReference,
        "new_page" | "np" | "new_physical_page" | "npp" | "column_break" | "colb" => D::PageBreak,
        "sorttitle" | "composer" | "lyricist" | "arranger" | "copyright" | "album" | "year"
        | "duration" | "capo" | "transpose" | "define" | "chord" | "columns" | "col"
        | "pagetype" | "titles" | "grid" | "g" | "no_grid" | "ng" | "image" | "diagrams"
        | "new_song" | "ns" | "textfont" | "tf" | "textsize" | "ts" | "textcolour"
        | "textcolor" | "chordfont" | "cf" | "chordsize" | "cs" | "chordcolour" | "chordcolor"
        | "tabfont" | "tabsize" | "tabcolour" | "tabcolor" | "gridfont" | "gridsize"
        | "gridcolour" | "gridcolor" | "titlefont" | "titlesize" | "titlecolour" | "titlecolor"
        | "footerfont" | "footersize" | "footercolour" | "footercolor" | "tocfont" | "tocsize"
        | "toccolour" | "toccolor" | "labelfont" | "labelsize" | "labelcolour" | "labelcolor" => {
            D::NotImported
        }
        _ if name.starts_with("start_of_") => D::StartSection {
            verbatim: matches!(name, "start_of_abc" | "start_of_ly" | "start_of_svg"),
        },
        _ if name.starts_with("end_of_") => D::EndSection,
        _ if name.starts_with("x_") => D::NotImported,
        _ => return None,
    })
}

/// `{name: value}` / `{name value}` on a line of its own → (name in lower case without a
/// `-selector`, value trimmed).
fn directive(line: &str) -> Option<(String, String)> {
    let inner = line.trim().strip_prefix('{')?.strip_suffix('}')?.trim();
    let end = inner
        .find(|c: char| c == ':' || c.is_whitespace())
        .unwrap_or(inner.len());
    let name = inner[..end].to_lowercase();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || "_-".contains(c))
    {
        return None;
    }
    let rest = inner[end..].trim_start();
    let value = rest.strip_prefix(':').unwrap_or(rest).trim().to_owned();
    // `{textsize-piano: 12}`: the selector limits a directive to an instrument.
    let name = match name.split_once('-') {
        Some((base, _)) => base.to_owned(),
        None => name,
    };
    Some((name, value))
}

/// ChordPro: see the module documentation of `text_import`.
pub(super) fn parse_chordpro(text: &str) -> Parsed {
    let mut section: Option<(u32, bool)> = None;
    let mut parsed = parse_lines(text, |p, line, n| {
        let verbatim = section.is_some_and(|(_, v)| v);
        if let Some((name, value)) = directive(line) {
            match classify(&name) {
                Some(Directive::EndSection) => {
                    p.boundaries.insert(p.lines.len());
                    section = None;
                    return;
                }
                Some(_) if verbatim => {} // literal inside a tab or grid section
                Some(d) => {
                    apply_directive(p, d, &value, line, n, &mut section);
                    return;
                }
                None => {
                    if !verbatim {
                        p.note("unknown_directive", n, Some(line.trim()));
                        return;
                    }
                }
            }
        }
        if verbatim {
            p.push(plain(line, false), n);
        } else if line.trim_start().starts_with('#') {
            p.note("file_comment", n, Some(line.trim()));
        } else {
            let l = chord_line(p, line, n);
            p.push(l, n);
        }
    });
    if let Some((start, _)) = section {
        parsed.note("unclosed_section", start, None);
    }
    parsed
}

fn apply_directive(
    p: &mut Parsed,
    d: Directive,
    value: &str,
    raw: &str,
    n: u32,
    section: &mut Option<(u32, bool)>,
) {
    match d {
        Directive::Meta(field) => {
            if value.is_empty() {
                p.note("directive_not_imported", n, Some(raw.trim()));
            } else {
                p.metadata.push(MetadataSuggestion {
                    field,
                    value: value.to_owned(),
                    line: n,
                });
            }
        }
        Directive::GenericMeta => {
            let (name, v) = value
                .split_once(char::is_whitespace)
                .map_or((value, ""), |(a, b)| (a, b.trim()));
            match classify(&name.to_lowercase()) {
                Some(Directive::Meta(field)) if !v.is_empty() => {
                    p.metadata.push(MetadataSuggestion {
                        field,
                        value: v.to_owned(),
                        line: n,
                    });
                }
                _ => p.note("directive_not_imported", n, Some(raw.trim())),
            }
        }
        Directive::Comment => {
            if value.is_empty() {
                p.note("directive_not_imported", n, Some(raw.trim()));
            } else {
                p.push(plain(value, true), n);
            }
        }
        Directive::StartSection { verbatim } => {
            p.boundaries.insert(p.lines.len());
            *section = Some((n, verbatim));
            if !value.is_empty() {
                p.push(plain(value, true), n);
            }
        }
        Directive::EndSection => {
            p.boundaries.insert(p.lines.len());
            *section = None;
        }
        Directive::ChorusReference => {
            p.boundaries.insert(p.lines.len());
            if value.is_empty() {
                p.note("chorus_reference", n, Some(raw.trim()));
            } else {
                p.push(plain(value, true), n);
            }
        }
        Directive::PageBreak => {
            p.forced.insert(p.lines.len());
        }
        Directive::NotImported => p.note("directive_not_imported", n, Some(raw.trim())),
    }
}

/// Characters a backslash escapes in a ChordPro lyrics line (M3.7a, written by the ChordPro
/// export so text round-trips exactly): `\[` is a literal `[` (no chord), `\{` and `\#` at the
/// start of a line keep the line from being read as a directive or a file comment, `\\` is a
/// backslash. A backslash before any other character is a literal backslash.
pub const CHORDPRO_ESCAPABLE: [char; 6] = ['\\', '[', ']', '{', '}', '#'];

/// A lyrics line with inline `[chords]`: each chord is anchored at the character that
/// follows it (UTF-16 offset in the line without the brackets). Backslash escapes:
/// [`CHORDPRO_ESCAPABLE`] (not inside a chord bracket).
fn chord_line(p: &mut Parsed, line: &str, n: u32) -> Line {
    let mut text = String::new();
    let mut chords: Vec<Chord> = Vec::new();
    let mut units = 0u32;
    let mut rest = line;
    while let Some(open) = rest.find(['[', '\\']) {
        let before = &rest[..open];
        text.push_str(before);
        units += utf16_len(before);
        let after = &rest[open + 1..];
        if rest.as_bytes()[open] == b'\\' {
            match after.chars().next() {
                Some(c) if CHORDPRO_ESCAPABLE.contains(&c) => {
                    text.push(c);
                    units += utf16_len(c.encode_utf8(&mut [0; 4]));
                    rest = &after[c.len_utf8()..];
                }
                _ => {
                    text.push('\\');
                    units += 1;
                    rest = after;
                }
            }
            continue;
        }
        let Some(close) = after.find(']') else {
            // No closing bracket: the `[` is text (and so is every later `[`).
            text.push('[');
            units += 1;
            rest = after;
            continue;
        };
        let symbol = after[..close].trim();
        if symbol.is_empty() || symbol.starts_with('*') || symbol.contains(char::is_whitespace) {
            let kept = &rest[open..open + close + 2];
            p.note("bracket_kept_as_text", n, Some(kept));
            text.push_str(kept);
            units += utf16_len(kept);
        } else {
            if chords.last().is_some_and(|c| c.at == units) {
                p.note("chords_share_position", n, Some(symbol));
            }
            chords.push(Chord {
                at: units,
                symbol: symbol.to_owned(),
            });
        }
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    Line {
        spans: vec![Span {
            text,
            voice: None,
            bold: false,
        }],
        chords,
    }
}

fn utf16_len(s: &str) -> u32 {
    u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// Whether `text` looks like ChordPro: a known directive line, or at least two inline
/// brackets that look like chord symbols (`[Am]`, not `[Chorus]`).
pub(super) fn looks_like_chordpro(text: &str) -> bool {
    let mut chords = 0;
    for (line, _) in physical_lines(text) {
        if directive(&line).is_some_and(|(name, _)| classify(&name).is_some()) {
            return true;
        }
        let mut rest = line.as_str();
        while let Some(open) = rest.find('[') {
            let after = &rest[open + 1..];
            let Some(close) = after.find(']') else { break };
            if looks_like_chord(&after[..close]) {
                chords += 1;
                if chords >= 2 {
                    return true;
                }
            }
            rest = &after[close + 1..];
        }
    }
    false
}

/// A chord symbol in international (or German H) notation: root `A`–`H`, accidental, then
/// digits/signs and quality words (`m`, `maj`, `sus`, `add`, …), optional `/bass`.
fn looks_like_chord(s: &str) -> bool {
    const WORDS: [&str; 14] = [
        "maj", "min", "dim", "aug", "sus", "add", "alt", "omit", "no", "ma", "mi", "m", "b", "o",
    ];
    fn segmentable(word: &str) -> bool {
        word.is_empty()
            || WORDS
                .iter()
                .any(|w| word.strip_prefix(w).is_some_and(segmentable))
    }
    fn root(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> bool {
        if !chars.next().is_some_and(|c| ('A'..='H').contains(&c)) {
            return false;
        }
        if chars.peek().is_some_and(|c| "#b♯♭".contains(*c)) {
            chars.next();
        }
        true
    }
    if s.is_empty() || s.chars().count() > 16 {
        return false;
    }
    let mut chars = s.chars().peekable();
    if !root(&mut chars) {
        return false;
    }
    let mut word = String::new();
    while let Some(c) = chars.next() {
        if c.is_ascii_alphabetic() {
            word.push(c.to_ascii_lowercase());
            continue;
        }
        if !segmentable(&word) {
            return false;
        }
        word.clear();
        if c == '/' {
            if !root(&mut chars) {
                return false;
            }
        } else if !(c.is_ascii_digit() || "+-#♯♭()°øΔ^,.".contains(c)) {
            return false;
        }
    }
    segmentable(&word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(p: &Parsed) -> Vec<String> {
        p.lines.iter().map(Line::text).collect()
    }

    #[test]
    fn line_endings() {
        let p = parse_text("a\r\nb\rc\nd\u{2028}e", false);
        assert_eq!(texts(&p), ["a", "b", "c", "d", "e"]);
        assert_eq!(p.source_lines, [1, 2, 3, 4, 5]);
        let p = parse_text("a\n", false);
        assert_eq!(texts(&p), ["a", ""]);
    }

    #[test]
    fn form_feed_requests_a_page_break() {
        let p = parse_text("a\u{0C}b\nc", false);
        assert_eq!(texts(&p), ["a", "b", "c"]);
        assert_eq!(p.forced.iter().copied().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn controls_are_removed_with_a_note() {
        let p = parse_text("ok\na\u{1}b\u{7}", false);
        assert_eq!(texts(&p), ["ok", "ab"]);
        assert_eq!(p.notes[0].code, "control_characters_removed");
        assert_eq!(p.notes[0].count, Some(2));
        assert_eq!(p.notes[0].line, Some(2));
    }

    #[test]
    fn plain_text_keeps_brackets_and_braces() {
        let p = parse_text("{title: x}\n[Am]Line", false);
        assert_eq!(texts(&p), ["{title: x}", "[Am]Line"]);
        assert!(p.lines.iter().all(|l| l.chords.is_empty()));
    }

    #[test]
    fn inline_chords_anchor_at_the_following_character() {
        let p = parse_chordpro("[Am]Sunny [G/B]day [C]");
        let l = &p.lines[0];
        assert_eq!(l.text(), "Sunny day ");
        let chords: Vec<(u32, &str)> = l.chords.iter().map(|c| (c.at, c.symbol.as_str())).collect();
        assert_eq!(chords, [(0, "Am"), (6, "G/B"), (10, "C")]);
    }

    #[test]
    fn chord_anchors_are_utf16() {
        let p = parse_chordpro("😀[D]x");
        assert_eq!(p.lines[0].chords[0].at, 2);
    }

    #[test]
    fn chords_kept_as_typed() {
        let p = parse_chordpro("[H7]a[Bb]b[cis]c");
        let symbols: Vec<&str> = p.lines[0]
            .chords
            .iter()
            .map(|c| c.symbol.as_str())
            .collect();
        assert_eq!(symbols, ["H7", "Bb", "cis"]);
    }

    #[test]
    fn odd_brackets_stay_text() {
        let p = parse_chordpro("a[*Riff]b[]c[A m]d[open");
        assert_eq!(p.lines[0].text(), "a[*Riff]b[]c[A m]d[open");
        assert!(p.lines[0].chords.is_empty());
        let codes: Vec<_> = p.notes.iter().map(|n| n.code).collect();
        assert_eq!(codes, ["bracket_kept_as_text"; 3]);
    }

    #[test]
    fn backslash_escapes() {
        let p = parse_chordpro("\\[Am]x\\]\n\\{title: y}\n  \\# z\n\\\\[C]a\\b\\\nx [ y \\[");
        assert_eq!(
            texts(&p),
            ["[Am]x]", "{title: y}", "  # z", "\\a\\b\\", "x [ y ["]
        );
        assert!(p.metadata.is_empty() && p.notes.is_empty());
        assert!(p.lines[0].chords.is_empty());
        assert_eq!(chords_of(&p.lines[3]), [(1, "C")]);
    }

    #[test]
    fn chords_on_one_character_are_both_kept_and_noted() {
        let p = parse_chordpro("[Am][G]x");
        assert_eq!(p.lines[0].chords.len(), 2);
        assert_eq!(p.notes[0].code, "chords_share_position");
    }

    #[test]
    fn metadata_is_suggested_not_applied() {
        let p = parse_chordpro(
            "{title: Song A}\n{st: Part two}\n{artist:Band B}\n{key: Am}\n{tempo: 92}\n\
             {time: 3/4}\n{meta: artist Other}\n{t}\nText",
        );
        let m: Vec<(&str, &str, u32)> = p
            .metadata
            .iter()
            .map(|m| (m.field, m.value.as_str(), m.line))
            .collect();
        assert_eq!(
            m,
            [
                ("title", "Song A", 1),
                ("subtitle", "Part two", 2),
                ("artist", "Band B", 3),
                ("key", "Am", 4),
                ("tempo", "92", 5),
                ("time", "3/4", 6),
                ("artist", "Other", 7),
            ]
        );
        assert_eq!(texts(&p), ["Text"]);
        assert_eq!(p.notes[0].code, "directive_not_imported"); // empty {t}
    }

    #[test]
    fn comments_become_bold_lines() {
        let p = parse_chordpro("{c: Solo 2x}\n{comment_italic:Slow}\n{cb}");
        assert_eq!(texts(&p), ["Solo 2x", "Slow"]);
        assert!(p.lines.iter().all(|l| l.spans[0].bold));
        assert_eq!(p.notes.len(), 1);
    }

    #[test]
    fn sections_are_boundaries_and_labels_lines() {
        let p =
            parse_chordpro("a\n{soc: Chorus}\nb\n{eoc}\nc\n{start_of_bridge}\nd\n{end_of_bridge}");
        assert_eq!(texts(&p), ["a", "Chorus", "b", "c", "d"]);
        assert_eq!(
            p.boundaries.iter().copied().collect::<Vec<_>>(),
            [1, 3, 4, 5]
        );
        assert!(p.notes.is_empty());
    }

    #[test]
    fn tab_sections_are_verbatim() {
        let p = parse_chordpro("{sot}\ne|--[0]--|\n{title: x}\n{eot}\n[C]y");
        assert_eq!(texts(&p), ["e|--[0]--|", "{title: x}", "y"]);
        assert!(p.lines[0].chords.is_empty());
        assert!(p.metadata.is_empty());
        assert_eq!(p.lines[2].chords.len(), 1);
    }

    #[test]
    fn page_breaks_unknown_directives_and_file_comments() {
        let p = parse_chordpro("a\n{np}\nb\n{x_custom: 1}\n{foo: bar}\n# note\n{capo: 2}\n{sov}");
        assert_eq!(texts(&p), ["a", "b"]);
        assert_eq!(p.forced.iter().copied().collect::<Vec<_>>(), [1]);
        let notes: Vec<(&str, Option<u32>, Option<&str>)> = p
            .notes
            .iter()
            .map(|n| (n.code, n.line, n.text.as_deref()))
            .collect();
        assert_eq!(
            notes,
            [
                ("directive_not_imported", Some(4), Some("{x_custom: 1}")),
                ("unknown_directive", Some(5), Some("{foo: bar}")),
                ("file_comment", Some(6), Some("# note")),
                ("directive_not_imported", Some(7), Some("{capo: 2}")),
                ("unclosed_section", Some(8), None),
            ]
        );
    }

    #[test]
    fn chorus_reference() {
        let p = parse_chordpro("{chorus}\n{chorus: Chorus 2x}");
        assert_eq!(texts(&p), ["Chorus 2x"]);
        assert_eq!(p.notes[0].code, "chorus_reference");
    }

    #[test]
    fn selector_and_space_syntax() {
        let p = parse_chordpro("{c-guitar: Riff}\n{title Song C}");
        assert_eq!(texts(&p), ["Riff"]);
        assert_eq!(p.metadata[0].value, "Song C");
    }

    fn chords_of(l: &Line) -> Vec<(u32, &str)> {
        l.chords.iter().map(|c| (c.at, c.symbol.as_str())).collect()
    }

    #[test]
    fn chord_lines_above_lyrics_become_chords_by_column() {
        let p = parse_text(
            "Am      G/B\nSunny day in the town\n\nC   N.C.\nHey\nF\n\nDm\n",
            true,
        );
        assert_eq!(
            texts(&p),
            ["Sunny day in the town", "", "Hey ", "F", "", "Dm", ""]
        );
        assert_eq!(chords_of(&p.lines[0]), [(0, "Am"), (8, "G/B")]);
        assert_eq!(p.source_lines[0], 2);
        // "N.C." past the end of "Hey": the line is extended to its column.
        assert_eq!(chords_of(&p.lines[2]), [(0, "C"), (4, "N.C.")]);
        // A chord line followed by a blank line stays text.
        assert!(p.lines[3].chords.is_empty() && p.lines[5].chords.is_empty());
        type NoteView<'a> = (&'a str, Option<u32>, Option<&'a str>, Option<u32>);
        let notes: Vec<NoteView<'_>> = p
            .notes
            .iter()
            .map(|n| (n.code, n.line, n.text.as_deref(), n.count))
            .collect();
        assert_eq!(
            notes,
            [
                ("chord_line_converted", Some(1), Some("Am      G/B"), None),
                ("chord_line_converted", Some(4), Some("C   N.C."), None),
                ("lyric_line_extended", Some(5), None, Some(1)),
            ]
        );
        // Two chord lines in a row: the first stays text, the second is converted.
        let p = parse_text("Am\nG\nla", true);
        assert_eq!(texts(&p), ["Am", "la"]);
        assert_eq!(chords_of(&p.lines[1]), [(0, "G")]);
    }

    #[test]
    fn chord_line_columns_use_tabs_and_utf16() {
        // "D" after a tab is at column 8; the emoji is one column but two UTF-16 units, so
        // column 8 is "y" at UTF-16 offset 9.
        let p = parse_text("C\tD\n😀bcdefgxyz", true);
        assert_eq!(chords_of(&p.lines[0]), [(0, "C"), (9, "D")]);
        // A tab in the lyric line covers columns 0..8: a chord at column 3 sits on it.
        let p = parse_text("   G\n\tword", true);
        assert_eq!(chords_of(&p.lines[0]), [(0, "G")]);
    }

    #[test]
    fn chord_line_conversion_is_off_without_detection_and_respects_breaks() {
        let p = parse_text("Am\nla", false);
        assert_eq!(texts(&p), ["Am", "la"]);
        let p = parse_text("Am\u{0C}la", true);
        assert_eq!(texts(&p), ["Am", "la"]);
        assert_eq!(p.forced.iter().copied().collect::<Vec<_>>(), [1]);
        // A requested break after a converted line moves with it.
        let p = parse_text("Am\nla\u{0C}b", true);
        assert_eq!(texts(&p), ["la", "b"]);
        assert_eq!(p.forced.iter().copied().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn chord_tokens() {
        for yes in [
            "Am7b5", "Csus2", "Gadd9", "Bbmaj7", "F#dim", "Caug", "D/F#", "N.C.", "nc", "E7#9",
            "Cm7", "Gsus4/B",
        ] {
            assert!(is_chord_token(yes), "{yes}");
        }
        assert!(is_chord_line("  Am   G  C  "));
        for no in [
            "", "   ", "Am I", "A man", "Chorus:", "(Am)", "Am | G", "x2",
        ] {
            assert!(!is_chord_line(no), "{no}");
        }
    }

    #[test]
    fn chord_recognition_for_sniffing() {
        for yes in [
            "Am", "C", "G/B", "Bbm7b5", "F#m7", "Cmaj7", "Asus4", "Amadd9", "E7#9", "Hm", "C°",
            "D/F#", "Ebmaj7", "A7(b9)",
        ] {
            assert!(looks_like_chord(yes), "{yes}");
        }
        for no in [
            "Chorus", "Bridge", "Coda", "Ende", "Bass", "x", "", "Am I", "Intro", "1", "Verse 1",
        ] {
            assert!(!looks_like_chord(no), "{no}");
        }
        assert!(looks_like_chordpro("[Am]a [G]b"));
        assert!(looks_like_chordpro("{title: x}\nplain"));
        assert!(!looks_like_chordpro(
            "[Chorus]\nla la\n[Verse 2]\n[Am] once"
        ));
        assert!(!looks_like_chordpro("{not a directive}"));
    }
}
