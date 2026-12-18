//! The built-in synthetic vocabulary. Every human-readable text the generator produces is built
//! from these lists (plus digits, punctuation and spaces), so a test can prove that no real
//! lyrics, titles, artists or band names slip in ([`is_known_token`]).
//!
//! The nonsense words were invented for this crate; they are not taken from any song.

use crate::rng::Rng;

/// ASCII nonsense words, grouped by length so lines of an exact width can be composed
/// (`ASCII_BY_LEN[n - 1]` = words with `n` letters, `n` = 1..=12).
pub const ASCII_BY_LEN: [&[&str]; 12] = [
    &["o"],
    &["lu", "mo", "ka", "ri", "zo", "ve"],
    &["lor", "mib", "tav", "zun", "kel", "rao", "nup", "qim"],
    &[
        "dral", "vemo", "kisu", "talo", "nirb", "osku", "pelu", "zarn",
    ],
    &[
        "lorav", "mintu", "quorl", "velis", "brano", "tukam", "jarvo", "nilox",
    ],
    &[
        "velosa", "quorin", "tamelu", "orvane", "kibalo", "sundra", "melvok", "zarito",
    ],
    &[
        "lumerin", "kastavo", "orbelin", "navuska", "telmora", "vindoro",
    ],
    &["solvarin", "trelanka", "mirovask", "palundro", "ostavine"],
    &["karvelino", "lumitrova", "zendorima", "ovaskerin"],
    &["talvorinus", "miskadorel", "venkaralis"],
    &["orbelanduro", "kistavelmor"],
    &["lumivarskoan", "telmorandiku"],
];

/// Nonsense words with umlauts and ß (never ß at the start: upper-casing it changes the length).
pub const UMLAUT_WORDS: &[&str] = &[
    "lüvora",
    "mößalin",
    "krötavi",
    "änsulo",
    "ölmira",
    "drußel",
    "täsemo",
    "büliran",
];

/// Right-to-left nonsense words (Hebrew and Arabic letters, no combining marks).
pub const RTL_WORDS: &[&str] = &["לורב", "מינטו", "וליס", "קורין", "لوراف", "مينتو", "فيليس"];

/// Emoji used in titles, notes and lines (non-BMP ones are UTF-16 surrogate pairs).
pub const EMOJI: &[&str] = &["🎸", "🎤", "🥁", "🎶", "✨"];

/// Template words used by titles, labels, names, instructions and tags (compared
/// case-insensitively by [`is_known_token`]).
pub const TEMPLATE_WORDS: &[&str] = &[
    "synthetic",
    "song",
    "band",
    "twin",
    "set",
    "show",
    "member",
    "artist",
    "venue",
    "hall",
    "stage",
    "encore",
    "zugabe",
    "standard",
    "acoustic",
    "short",
    "kurz",
    "live",
    "vocals",
    "guitar",
    "bass",
    "drums",
    "keys",
    "saxophone",
    "choir",
    "voice",
    "chart",
    "page",
    "pages",
    "pdf",
    "png",
    "of",
    "note",
    "capo",
    "source",
    "opener",
    "ballad",
    "rock",
    "slow",
    "fast",
    "closer",
    "medley",
    "title",
    "comment",
    "soc",
    "eoc",
    "intro",
    "verse",
    "chorus",
    "bridge",
    "outro",
    "repeat",
    "count",
    "in",
    "tempo",
    "removed",
    "spare",
    "rehearsal",
    "fixture",
    "gen",
    "image",
    "notes",
    "test",
    "many",
    "arrangements",
];

/// Chord symbols (English and German notation, slash chords, extensions).
pub const CHORDS: &[&str] = &[
    "C", "Am", "G", "F", "Dm", "Em", "E", "A", "D", "G/B", "C/E", "F#m7", "Bb", "Ebmaj7", "C#m",
    "Ab", "Hm", "H7", "Dsus4", "Cadd9", "E7#9", "Gm7", "Bbm", "F#", "N.C.",
];

/// Short chord symbols (used where space is tight).
pub const SHORT_CHORDS: &[&str] = &["C", "G", "D", "A", "E", "F", "H"];

/// Free-text instrument names.
pub const INSTRUMENTS: &[&str] = &[
    "Vocals",
    "Guitar",
    "Bass",
    "Drums",
    "Keys",
    "Saxophone",
    "Choir",
];

/// Tags (no two differ only in case within one song; across songs "Rock"/"rock" both appear).
pub const TAGS: &[&str] = &[
    "opener", "ballad", "encore", "rock", "slow", "fast", "acoustic", "closer", "medley",
];

/// Any ASCII nonsense word.
pub fn ascii_word(rng: &mut Rng) -> &'static str {
    let len = rng.range(2, 9);
    rng.pick(ASCII_BY_LEN[len - 1])
}

/// An ASCII nonsense word with exactly `len` letters (1..=12).
pub fn ascii_word_of_len(rng: &mut Rng, len: usize) -> &'static str {
    let len = len.clamp(1, ASCII_BY_LEN.len());
    rng.pick(ASCII_BY_LEN[len - 1])
}

/// First letter upper-cased (only if that keeps it a single character).
#[must_use]
pub fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => {
            let mut up = first.to_uppercase();
            match (up.next(), up.next()) {
                (Some(u), None) => std::iter::once(u).chain(chars).collect(),
                _ => word.to_owned(),
            }
        }
        None => String::new(),
    }
}

/// `n` capitalized ASCII words joined by spaces.
pub fn title_words(rng: &mut Rng, n: usize) -> String {
    (0..n)
        .map(|_| capitalize(ascii_word(rng)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A short nonsense sentence (3–8 words, first capitalized, ends with a period).
pub fn sentence(rng: &mut Rng) -> String {
    let n = rng.range(3, 8);
    let mut words: Vec<String> = (0..n).map(|_| ascii_word(rng).to_owned()).collect();
    if rng.chance(1, 4) {
        let i = rng.below(words.len());
        words[i] = (*rng.pick(UMLAUT_WORDS)).to_owned();
    }
    if let Some(first) = words.first_mut() {
        *first = capitalize(first);
    }
    format!("{}.", words.join(" "))
}

/// Whether `token` (a maximal run of alphabetic characters) belongs to the vocabulary.
/// Case-insensitive.
#[must_use]
pub fn is_known_token(token: &str) -> bool {
    let lower = token.to_lowercase();
    ASCII_BY_LEN
        .iter()
        .any(|list| list.contains(&lower.as_str()))
        || UMLAUT_WORDS.contains(&lower.as_str())
        || RTL_WORDS.contains(&lower.as_str())
        || TEMPLATE_WORDS.contains(&lower.as_str())
        || INSTRUMENTS.iter().any(|w| w.to_lowercase() == lower)
        || TAGS.contains(&lower.as_str())
}

/// Splits `text` into maximal runs of alphabetic characters (digits, punctuation, emoji and
/// whitespace separate tokens).
pub fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_length_list_matches_its_length() {
        for (i, list) in ASCII_BY_LEN.iter().enumerate() {
            assert!(!list.is_empty());
            for w in *list {
                assert_eq!(w.chars().count(), i + 1, "{w}");
                assert!(w.bytes().all(|b| b.is_ascii_lowercase()), "{w}");
            }
        }
    }

    #[test]
    fn vocabulary_tokens_are_known() {
        for w in UMLAUT_WORDS.iter().chain(RTL_WORDS) {
            assert!(is_known_token(w), "{w}");
            assert!(!w.starts_with('ß'));
        }
        assert!(is_known_token("Lorav"));
        assert!(is_known_token("SYNTHETIC"));
        assert!(!is_known_token("love"));
        assert!(!is_known_token("yesterday"));
    }

    #[test]
    fn capitalize_keeps_single_char() {
        assert_eq!(capitalize("lorav"), "Lorav");
        assert_eq!(capitalize("ölmira"), "Ölmira");
        assert_eq!(capitalize("ßa"), "ßa");
    }

    #[test]
    fn chords_have_no_whitespace() {
        for c in CHORDS.iter().chain(SHORT_CHORDS) {
            assert!(!c.is_empty() && !c.chars().any(char::is_whitespace));
        }
    }
}
