//! Over-long plain-text song input for future text/ChordPro import and editor tests (backlog
//! 3.3b, 3.7; ADR-0013: too-long imports become drafts with proposed page breaks).
//!
//! The text deliberately does **not** fit: more lines than any page holds, some lines wider than
//! the 1500 px canvas at 42 px, chord-over-lyrics lines. It is input text, never a library page.

use crate::rng::Rng;
use crate::words::{self, CHORDS, EMOJI, UMLAUT_WORDS, capitalize};

/// Plain text with a title line, section labels, chord lines above lyric lines, and
/// `stanzas` stanzas (LF line endings, one trailing newline).
#[must_use]
pub fn overlong_text(seed: u64, stanzas: usize) -> String {
    let mut rng = Rng::derive(seed, "text-import", 0);
    let mut out = String::new();
    out.push_str(&format!(
        "Synthetic Song {}\n\n",
        words::title_words(&mut rng, 2)
    ));
    for s in 0..stanzas {
        let label = if s % 3 == 2 {
            "Chorus:".to_owned()
        } else {
            format!("Verse {}:", s / 3 * 2 + s % 3 + 1)
        };
        out.push_str(&label);
        out.push('\n');
        let lines = rng.range(4, 8);
        for l in 0..lines {
            // Every fifth line is far too wide (about 120–160 characters).
            let target = if l % 5 == 4 {
                rng.range(120, 160)
            } else {
                rng.range(18, 48)
            };
            let mut lyric = String::new();
            while lyric.chars().count() < target {
                if !lyric.is_empty() {
                    lyric.push(' ');
                }
                let w = match rng.below(20) {
                    0 => (*rng.pick(UMLAUT_WORDS)).to_owned(),
                    1 => (*rng.pick(EMOJI)).to_owned(),
                    _ => words::ascii_word(&mut rng).to_owned(),
                };
                lyric.push_str(&w);
            }
            if l == 0 {
                lyric = capitalize(&lyric);
            }
            if rng.chance(1, 2) {
                // Chord line: symbols at word positions, separated by spaces.
                let mut chord_line = String::new();
                let mut col = 0usize;
                for (i, word) in lyric.split(' ').enumerate() {
                    if i % 2 == 0 && col >= chord_line.chars().count() {
                        while chord_line.chars().count() < col {
                            chord_line.push(' ');
                        }
                        chord_line.push_str(rng.pick(CHORDS));
                        chord_line.push(' ');
                    }
                    col += word.chars().count() + 1;
                }
                out.push_str(chord_line.trim_end());
                out.push('\n');
            }
            out.push_str(&lyric);
            out.push('\n');
        }
        out.push('\n');
    }
    // Exactly one trailing newline.
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_overlong() {
        let t = overlong_text(1, 12);
        assert_eq!(t, overlong_text(1, 12));
        assert_ne!(t, overlong_text(2, 12));
        assert!(t.ends_with('\n') && !t.ends_with("\n\n"));
        assert!(!t.contains('\r'));
        // More lines than a 42 px page holds (21) and at least one line wider than 71 glyphs.
        assert!(t.lines().count() > 21);
        assert!(t.lines().any(|l| l.chars().count() > 71));
    }
}
