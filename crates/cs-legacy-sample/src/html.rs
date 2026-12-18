//! Legacy page HTML → `cs.page/1` lines.
//!
//! A small, lossy tokenizer for the legacy editor output (`<br>`, coloured `<span>`/`<font>`,
//! `<strong>`; see docs/development/legacy-stage-layout.md). The HTML is never executed or kept:
//! the output is plain text spans with an optional voice and a bold flag.
//!
//! - `<br>` ends the line (also an empty one); block tags (`p`, `div`, `li`, ...) end the line
//!   when it has text.
//! - `script`, `style`, `head`, `title`, `iframe`, `object`, `noscript`, `template`,
//!   `textarea`: removed with their content. Comments and declarations are removed.
//! - `<strong>`/`<b>` and `font-weight: bold` → bold; `<font color>` and `style="color:…"` →
//!   the nearest voice of the palette (exact or nearest, counted); every other tag is stripped.
//! - Entities: a small named table plus numeric forms; unknown ones stay literal (counted).
//! - Whitespace (incl. `&nbsp;`) collapses to single spaces; lines are trimmed; leading and
//!   trailing empty lines of a page are dropped.

use cs_domain::band::{Rgb, Voice, VoiceId};
use cs_domain::document::{Line, Span};

/// What the conversion removed or approximated (counts only).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlStats {
    /// `<script>`, `<style>` and similar elements removed with their content.
    pub active_content_removed: u64,
    /// Comments and declarations (`<!-- -->`, `<!DOCTYPE>`, `<?…?>`).
    pub comments_removed: u64,
    /// Tags other than line breaks, blocks, bold and colour (formatting lost).
    pub other_tags_stripped: u64,
    /// `&name;` / `&#…;` that could not be decoded (kept literally).
    pub unknown_entities: u64,
    /// Colours equal to a palette colour.
    pub colors_exact: u64,
    /// Colours mapped to the nearest palette colour.
    pub colors_nearest: u64,
    /// Colour values that could not be parsed (span keeps the inherited colour).
    pub colors_dropped: u64,
}

impl HtmlStats {
    /// Adds `other` to `self`.
    pub fn add(&mut self, other: &HtmlStats) {
        self.active_content_removed += other.active_content_removed;
        self.comments_removed += other.comments_removed;
        self.other_tags_stripped += other.other_tags_stripped;
        self.unknown_entities += other.unknown_entities;
        self.colors_exact += other.colors_exact;
        self.colors_nearest += other.colors_nearest;
        self.colors_dropped += other.colors_dropped;
    }
}

/// Elements removed together with their content.
const RAW_TEXT: [&str; 9] = [
    "script", "style", "head", "title", "iframe", "object", "noscript", "template", "textarea",
];
/// Elements that start/end a line when the current line has text.
const BLOCKS: [&str; 18] = [
    "p",
    "div",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "blockquote",
    "pre",
    "section",
    "article",
    "center",
];

/// Converts one page of legacy HTML into lines (voices from `palette`).
#[must_use]
pub fn html_to_lines(html: &str, palette: &[Voice]) -> (Vec<Line>, HtmlStats) {
    let lower = html.to_ascii_lowercase();
    let mut b = Builder {
        palette,
        lines: Vec::new(),
        cur: Vec::new(),
        stack: Vec::new(),
        stats: HtmlStats::default(),
    };
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with("<!--") {
            b.stats.comments_removed += 1;
            i = lower[i + 4..]
                .find("-->")
                .map_or(html.len(), |p| i + 4 + p + 3);
            continue;
        }
        if rest.starts_with('<')
            && let Some(tag) = parse_tag(rest)
        {
            i += tag.len;
            if tag.declaration {
                b.stats.comments_removed += 1;
            } else if !tag.closing && RAW_TEXT.contains(&tag.name.as_str()) {
                b.stats.active_content_removed += 1;
                let close = format!("</{}", tag.name);
                i = match lower[i..].find(&close) {
                    Some(p) => {
                        let after = i + p;
                        lower[after..]
                            .find('>')
                            .map_or(html.len(), |q| after + q + 1)
                    }
                    None => html.len(),
                };
            } else {
                b.tag(&tag);
            }
            continue;
        }
        if rest.starts_with('&') {
            let (decoded, used) = decode_entity(rest, &mut b.stats);
            for c in decoded.chars() {
                b.push_char(c);
            }
            i += used;
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        b.push_char(c);
        i += c.len_utf8();
    }
    b.finish()
}

struct Tag {
    name: String,
    closing: bool,
    declaration: bool,
    attrs: String,
    len: usize,
}

/// Parses a tag at the start of `s` (`s` starts with `<`); `None` = a literal `<`.
fn parse_tag(s: &str) -> Option<Tag> {
    let body = &s[1..];
    let (closing, declaration, name_start) = match body.chars().next()? {
        '/' => (true, false, 1),
        '!' | '?' => (false, true, 1),
        c if c.is_ascii_alphabetic() => (false, false, 0),
        _ => return None,
    };
    // Find the closing '>' outside quotes.
    let mut quote: Option<char> = None;
    let mut end = None;
    for (k, c) in body.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => {
                end = Some(k);
                break;
            }
            None => {}
        }
    }
    let end = end?;
    let inner = &body[name_start..end];
    let name_len = inner
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(inner.len());
    let name = inner[..name_len].to_ascii_lowercase();
    if name.is_empty() && !declaration {
        return None;
    }
    Some(Tag {
        name,
        closing,
        declaration,
        attrs: inner[name_len..].to_owned(),
        len: 1 + end + 1,
    })
}

/// `(name, value)` pairs of a tag's attribute text; names lowercased.
fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], '=' | '/') {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect::<String>().to_lowercase();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() && matches!(chars[i], '"' | '\'') {
                let q = chars[i];
                i += 1;
                while i < chars.len() && chars[i] != q {
                    value.push(chars[i]);
                    i += 1;
                }
                i += 1;
            } else {
                while i < chars.len() && !chars[i].is_whitespace() {
                    value.push(chars[i]);
                    i += 1;
                }
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        } else if i == start {
            i += 1;
        }
    }
    out
}

/// An open inline element that changes the style.
struct Frame {
    tag: String,
    voice: Option<VoiceId>,
    bold: Option<bool>,
}

struct Builder<'p> {
    palette: &'p [Voice],
    lines: Vec<Line>,
    cur: Vec<Span>,
    stack: Vec<Frame>,
    stats: HtmlStats,
}

impl Builder<'_> {
    fn style(&self) -> (Option<VoiceId>, bool) {
        let voice = self.stack.iter().rev().find_map(|f| f.voice.clone());
        let bold = self
            .stack
            .iter()
            .rev()
            .find_map(|f| f.bold)
            .unwrap_or(false);
        (voice, bold)
    }

    fn line_is_empty_or_ends_with_space(&self) -> bool {
        self.cur
            .last()
            .and_then(|s| s.text.chars().last())
            .is_none_or(|c| c == ' ')
    }

    fn push_char(&mut self, c: char) {
        let c = if c.is_whitespace() {
            if self.line_is_empty_or_ends_with_space() {
                return;
            }
            ' '
        } else if c.is_control() || is_invisible(c) {
            return;
        } else {
            c
        };
        let (voice, bold) = self.style();
        match self.cur.last_mut() {
            Some(s) if s.voice == voice && s.bold == bold => s.text.push(c),
            _ => self.cur.push(Span {
                text: c.to_string(),
                voice,
                bold,
            }),
        }
    }

    fn end_line(&mut self) {
        while let Some(last) = self.cur.last_mut() {
            let keep = last.text.trim_end_matches(' ').len();
            last.text.truncate(keep);
            if last.text.is_empty() {
                self.cur.pop();
            } else {
                break;
            }
        }
        self.lines.push(Line {
            spans: std::mem::take(&mut self.cur),
            chords: Vec::new(),
        });
    }

    fn soft_break(&mut self) {
        if !self.cur.is_empty() {
            self.end_line();
        }
    }

    fn tag(&mut self, tag: &Tag) {
        let name = tag.name.as_str();
        match name {
            "br" => self.end_line(),
            _ if BLOCKS.contains(&name) => self.soft_break(),
            "strong" | "b" | "span" | "font" => {
                if tag.closing {
                    if let Some(pos) = self.stack.iter().rposition(|f| f.tag == name) {
                        self.stack.truncate(pos);
                    }
                } else {
                    let frame = self.frame(name, &tag.attrs);
                    self.stack.push(frame);
                }
            }
            _ => self.stats.other_tags_stripped += 1,
        }
    }

    fn frame(&mut self, name: &str, attrs: &str) -> Frame {
        let mut color: Option<String> = None;
        let mut bold = matches!(name, "strong" | "b").then_some(true);
        for (attr, value) in parse_attrs(attrs) {
            match attr.as_str() {
                "color" => color = Some(value),
                "style" => {
                    for decl in value.split(';') {
                        let Some((prop, val)) = decl.split_once(':') else {
                            continue;
                        };
                        let val = val.trim().to_ascii_lowercase();
                        match prop.trim().to_ascii_lowercase().as_str() {
                            "color" => color = Some(val),
                            "font-weight" => {
                                let heavy = val.contains("bold")
                                    || val.parse::<u32>().is_ok_and(|w| w >= 600);
                                bold = Some(heavy);
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        let voice = color.and_then(|c| match parse_color(&c) {
            Some(rgb) => self.nearest_voice(rgb),
            None => {
                self.stats.colors_dropped += 1;
                None
            }
        });
        Frame {
            tag: name.to_owned(),
            voice,
            bold,
        }
    }

    fn nearest_voice(&mut self, rgb: Rgb) -> Option<VoiceId> {
        let dist = |c: Rgb| {
            let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
            d(c.r, rgb.r) + d(c.g, rgb.g) + d(c.b, rgb.b)
        };
        let best = self.palette.iter().min_by_key(|v| dist(v.color))?;
        if best.color == rgb {
            self.stats.colors_exact += 1;
        } else {
            self.stats.colors_nearest += 1;
        }
        Some(best.id.clone())
    }

    fn finish(mut self) -> (Vec<Line>, HtmlStats) {
        if !self.cur.is_empty() {
            self.end_line();
        }
        let first = self.lines.iter().position(|l| !l.spans.is_empty());
        let lines = match first {
            None => Vec::new(),
            Some(first) => {
                let last = self
                    .lines
                    .iter()
                    .rposition(|l| !l.spans.is_empty())
                    .unwrap_or(first);
                self.lines.drain(first..=last).collect()
            }
        };
        (lines, self.stats)
    }
}

/// Zero-width and soft-hyphen characters that carry no visible text.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'
    )
}

/// Parses `#rgb`, `#rrggbb`, `rgb(r, g, b)` and a few colour names.
fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = |h: &str| u8::from_str_radix(h, 16).ok();
        return match hex.len() {
            3 => {
                let d = |k: usize| v(&hex[k..=k]).map(|x| x * 17);
                Some(Rgb::new(d(0)?, d(1)?, d(2)?))
            }
            6 => Some(Rgb::new(v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?)),
            _ => None,
        };
    }
    if let Some(args) = s.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<u8> = args
            .split(',')
            .map(|p| p.trim().parse::<u8>())
            .collect::<Result<_, _>>()
            .ok()?;
        return match parts[..] {
            [r, g, b] => Some(Rgb::new(r, g, b)),
            _ => None,
        };
    }
    let (r, g, b) = match s.as_str() {
        "white" => (255, 255, 255),
        "black" => (0, 0, 0),
        "yellow" => (255, 255, 0),
        "red" => (255, 0, 0),
        "lime" => (0, 255, 0),
        "green" => (0, 128, 0),
        "lightgreen" => (144, 238, 144),
        "blue" => (0, 0, 255),
        "lightblue" => (173, 216, 230),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "orange" => (255, 165, 0),
        "pink" => (255, 192, 203),
        "purple" => (128, 0, 128),
        _ => return None,
    };
    Some(Rgb::new(r, g, b))
}

/// Named entities (lowercase names are case-sensitive in HTML; both cases listed where used).
const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{00A0}'),
    ("auml", 'ä'),
    ("ouml", 'ö'),
    ("uuml", 'ü'),
    ("Auml", 'Ä'),
    ("Ouml", 'Ö'),
    ("Uuml", 'Ü'),
    ("szlig", 'ß'),
    ("euml", 'ë'),
    ("iuml", 'ï'),
    ("aacute", 'á'),
    ("eacute", 'é'),
    ("iacute", 'í'),
    ("oacute", 'ó'),
    ("uacute", 'ú'),
    ("Eacute", 'É'),
    ("agrave", 'à'),
    ("egrave", 'è'),
    ("ograve", 'ò'),
    ("acirc", 'â'),
    ("ecirc", 'ê'),
    ("icirc", 'î'),
    ("ocirc", 'ô'),
    ("ucirc", 'û'),
    ("ccedil", 'ç'),
    ("ntilde", 'ñ'),
    ("aring", 'å'),
    ("aelig", 'æ'),
    ("oslash", 'ø'),
    ("euro", '€'),
    ("hellip", '…'),
    ("ndash", '–'),
    ("mdash", '—'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("deg", '°'),
    ("middot", '·'),
    ("bull", '•'),
    ("times", '×'),
    ("shy", '\u{00AD}'),
    ("iexcl", '¡'),
    ("iquest", '¿'),
    ("sect", '§'),
    ("para", '¶'),
    ("frac12", '½'),
    ("frac14", '¼'),
    ("frac34", '¾'),
    ("sup2", '²'),
    ("sup3", '³'),
];

/// Decodes the entity at the start of `s` (`s` starts with `&`). Returns the text and the
/// number of bytes consumed; anything undecodable is a literal `&`.
fn decode_entity(s: &str, stats: &mut HtmlStats) -> (String, usize) {
    let literal = ("&".to_owned(), 1);
    let Some(semi) = s[1..].find(';').filter(|&p| (1..=32).contains(&p)) else {
        return literal;
    };
    let name = &s[1..=semi];
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#') {
        return literal;
    }
    let decoded = if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => num.parse::<u32>().ok(),
        };
        code.filter(|&c| c != 0).and_then(char::from_u32)
    } else {
        ENTITIES
            .iter()
            .find(|(n, _)| *n == name)
            .or_else(|| {
                // Tolerate wrong case for the ASCII-only entities (`&NBSP;`, `&AMP;`).
                ENTITIES.iter().find(|(n, c)| {
                    (c.is_ascii() || *c == '\u{00A0}') && n.eq_ignore_ascii_case(name)
                })
            })
            .map(|&(_, c)| c)
    };
    match decoded {
        Some(c) => (c.to_string(), semi + 2),
        None => {
            stats.unknown_entities += 1;
            literal
        }
    }
}

/// Whether a line looks like a line of chord symbols only (`Am  G/B  Cmaj7`); counted, the text
/// is kept as text.
#[must_use]
pub fn looks_like_chord_line(line: &Line) -> bool {
    let text = line.text();
    let mut tokens = text.split_whitespace().peekable();
    tokens.peek().is_some() && tokens.all(is_chord)
}

fn is_chord(token: &str) -> bool {
    let (main, bass) = match token.split_once('/') {
        Some((m, b)) => (m, Some(b)),
        None => (token, None),
    };
    let note_rest = |s: &str| -> Option<String> {
        let mut chars = s.chars();
        if !matches!(chars.next()?, 'A'..='H') {
            return None;
        }
        let rest = chars.as_str();
        Some(
            rest.strip_prefix(['#', 'b', '♯', '♭'])
                .unwrap_or(rest)
                .to_owned(),
        )
    };
    let Some(mut rest) = note_rest(main) else {
        return false;
    };
    const SUFFIXES: [&str; 14] = [
        "maj", "min", "dim", "aug", "sus", "add", "m", "M", "+", "-", "°", "ø", "(", ")",
    ];
    while !rest.is_empty() {
        if let Some(s) = SUFFIXES.iter().find(|s| rest.starts_with(**s)) {
            rest = rest[s.len()..].to_owned();
        } else if rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '#' | 'b')) {
            rest = rest[1..].to_owned();
        } else {
            return false;
        }
    }
    bass.is_none_or(|b| note_rest(b).is_some_and(|r| r.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::band::default_voice_palette;

    fn texts(html: &str) -> Vec<String> {
        html_to_lines(html, &default_voice_palette())
            .0
            .iter()
            .map(Line::text)
            .collect()
    }

    #[test]
    fn breaks_blocks_and_whitespace() {
        assert_eq!(
            texts("  <p>one  two</p><div>three<br>\n<br>four </div>\t"),
            ["one two", "three", "", "four"]
        );
        assert_eq!(texts("<br><br>x<br><br>"), ["x"]);
        assert!(texts("<p> &nbsp; </p>").is_empty());
    }

    #[test]
    fn entities() {
        assert_eq!(
            texts("a &amp; b &lt;i&gt; &auml;&#252;&#xDF; &bogus; &NBSP;c &"),
            ["a & b <i> äüß &bogus; c &"]
        );
        let (_, stats) = html_to_lines("&bogus;&#0;", &default_voice_palette());
        assert_eq!(stats.unknown_entities, 2);
    }

    #[test]
    fn active_content_and_comments_vanish() {
        let html = "x<script type=\"text/javascript\">alert('<b>')</script>y<!-- c --><STYLE>p{}</STYLE>z<!DOCTYPE html>";
        assert_eq!(texts(html), ["xyz"]);
        let (_, stats) = html_to_lines(html, &default_voice_palette());
        assert_eq!(stats.active_content_removed, 2);
        assert_eq!(stats.comments_removed, 2);
        // Unterminated script swallows the rest.
        assert_eq!(texts("a<script>b"), ["a"]);
    }

    #[test]
    fn colours_and_bold() {
        let palette = default_voice_palette();
        let html = "<span style=\"color: #ffff00\">ye<strong>ll</strong></span>\
                    <font color=\"#80ff80\">gr</font><span style='color:nonsense'>n</span>\
                    <span style=\"font-weight:700\">b</span>";
        let (lines, stats) = html_to_lines(html, &palette);
        let spans = &lines[0].spans;
        let summary: Vec<(&str, Option<&str>, bool)> = spans
            .iter()
            .map(|s| {
                (
                    s.text.as_str(),
                    s.voice.as_ref().map(VoiceId::as_str),
                    s.bold,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("ye", Some("voice-2"), false),
                ("ll", Some("voice-2"), true),
                ("gr", Some("voice-1-2"), false),
                ("n", None, false),
                ("b", None, true),
            ]
        );
        assert_eq!(
            (
                stats.colors_exact,
                stats.colors_nearest,
                stats.colors_dropped
            ),
            (1, 1, 1)
        );
    }

    #[test]
    fn nested_unknown_tags_and_literal_lt() {
        assert_eq!(
            texts("<em><u>a</u></em> < b <a href='x>y'>c</a>"),
            ["a < b c"]
        );
    }

    #[test]
    fn chord_lines() {
        let line = |t: &str| Line {
            spans: vec![Span {
                text: t.into(),
                voice: None,
                bold: false,
            }],
            chords: vec![],
        };
        assert!(looks_like_chord_line(&line("Am  G/B Cmaj7 F#m7 Dsus4 Hm")));
        assert!(!looks_like_chord_line(&line("Bad Am")));
        assert!(!looks_like_chord_line(&line("")));
    }
}
