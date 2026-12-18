//! The band builder: turns a [`Spec`](crate::Spec) into libraries, asset bytes and landmarks.
//!
//! Determinism: three independent [`Rng`] streams per band – IDs, content, band ID – all derived
//! from the spec seed and profile; only `Vec`/`BTreeMap`; integer geometry ([`Units`]).

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::band::{Band, BandMember, BandSettings, Locale, MemberRole, Rgb, Voice, VoiceId};
use cs_domain::document::{Block, CanvasElement, Chord, ElementKind, Line, PageDocument, Span};
use cs_domain::id::{
    ArrangementId, BandId, MemberId, PageId, PersonalContentId, SetId, ShowId, SongId,
};
use cs_domain::key::{Accidental, KeyNotation, Letter, Mode, MusicalKey, Note};
use cs_domain::library::BandLibrary;
use cs_domain::page::{CanvasSize, DEFAULT_FONT_FAMILY, Layout, Page, PageStyle};
use cs_domain::personal::{
    PdfFit, PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation,
};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use cs_domain::song::{Bpm, Song, TimeSignature};
use cs_repo_format::{BandData, RepoMeta, sha256_hex};
use uuid::Uuid;

use cs_domain::fit::{CHORD_FONT_SIZE_FACTOR, TextMetrics};
use cs_domain::metrics::ArimoMetrics;

use crate::metrics::Units;
use crate::rng::Rng;
use crate::words::{
    self, CHORDS, EMOJI, INSTRUMENTS, RTL_WORDS, SHORT_CHORDS, TAGS, UMLAUT_WORDS, capitalize,
};
use crate::{GenError, GeneratedBand, Landmarks, Profile, Spec};

type R<T> = Result<T, GenError>;

/// `created_by` written into every generated manifest (stable across crate versions).
pub const CREATED_BY: &str = "centerstage-mk4/fixture-gen";

fn inv(what: impl std::fmt::Display) -> GenError {
    GenError::Invariant(what.to_string())
}

fn nz(n: u32) -> R<NonZeroU32> {
    NonZeroU32::new(n).ok_or_else(|| inv("PDF page number 0"))
}

fn bpm(hundredths: u32) -> R<Bpm> {
    Bpm::from_hundredths(hundredths).map_err(inv)
}

fn german(key: &str) -> R<MusicalKey> {
    MusicalKey::parse(key, KeyNotation::German).map_err(inv)
}

fn english(key: &str) -> R<MusicalKey> {
    MusicalKey::parse(key, KeyNotation::English).map_err(inv)
}

/// IDs: UUID-v7-shaped (version and variant bits set), all other bits from the ID stream.
struct Ids(Rng);

impl Ids {
    fn next<T: From<Uuid>>(&mut self) -> T {
        let mut b = self.0.next_u128();
        b = (b & !(0xF_u128 << 76)) | (0x7_u128 << 76);
        b = (b & !(0x3_u128 << 62)) | (0x2_u128 << 62);
        T::from(Uuid::from_u128(b))
    }
}

/// Profile parameters.
#[derive(Debug, Clone)]
struct Shape {
    /// Includes the edge-case songs when `edge` is set.
    songs: usize,
    members: usize,
    /// Entries per set (the edge sets come first).
    set_sizes: Vec<usize>,
    /// Also add an empty set (in no show).
    empty_set: bool,
    shows: usize,
    /// Page counts of the PDF assets.
    pdf_pages: Vec<u32>,
    /// Page count of the "many pages" song.
    max_pages: usize,
    /// Pages per regular arrangement.
    regular_pages: (usize, usize),
    /// Lines per regular page (capped by the fit rule).
    regular_lines: (usize, usize),
    /// Line fill in percent of the width.
    fill: (usize, usize),
    /// Percent of regular songs with a second arrangement.
    second_arrangement_pct: usize,
    /// Members that get personal content of every kind.
    personal_members: usize,
    edge: bool,
    locale: Locale,
    custom_voice: bool,
}

fn shape(profile: Profile) -> Shape {
    match profile {
        Profile::Small => Shape {
            songs: 11,
            members: 4,
            set_sizes: vec![8, 7],
            empty_set: true,
            shows: 2,
            pdf_pages: vec![4, 1],
            max_pages: 12,
            regular_pages: (1, 3),
            regular_lines: (3, 8),
            fill: (30, 90),
            second_arrangement_pct: 50,
            personal_members: 3,
            edge: true,
            locale: Locale::De,
            custom_voice: true,
        },
        Profile::Medium => Shape {
            songs: 40,
            members: 5,
            set_sizes: vec![14, 13, 7],
            empty_set: false,
            shows: 2,
            pdf_pages: vec![4, 1, 6],
            max_pages: 16,
            regular_pages: (1, 5),
            regular_lines: (4, 10),
            fill: (30, 90),
            second_arrangement_pct: 25,
            personal_members: 4,
            edge: true,
            locale: Locale::En,
            custom_voice: false,
        },
        Profile::TwoBands => Shape {
            songs: 6,
            members: 3,
            set_sizes: vec![4, 3],
            empty_set: false,
            shows: 1,
            pdf_pages: vec![2],
            max_pages: 0,
            regular_pages: (1, 3),
            regular_lines: (2, 6),
            fill: (30, 80),
            second_arrangement_pct: 30,
            personal_members: 2,
            edge: false,
            locale: Locale::En,
            custom_voice: false,
        },
        Profile::Stress => Shape {
            songs: 400,
            members: 8,
            set_sizes: vec![60, 60, 60, 60],
            empty_set: true,
            shows: 3,
            pdf_pages: vec![4, 1, 12, 40],
            max_pages: 60,
            regular_pages: (1, 12),
            regular_lines: (8, 30),
            fill: (60, 100),
            second_arrangement_pct: 30,
            personal_members: 8,
            edge: true,
            locale: Locale::En,
            custom_voice: true,
        },
    }
}

fn profile_index(p: Profile) -> u64 {
    match p {
        Profile::Small => 1,
        Profile::Medium => 2,
        Profile::TwoBands => 3,
        Profile::Stress => 4,
    }
}

fn style(font_size_px: u32, line_height_px: Option<u32>) -> PageStyle {
    PageStyle {
        background: Rgb::BLACK,
        font_family: DEFAULT_FONT_FAMILY.to_owned(),
        font_size_px,
        line_height_px,
    }
}

/// Left inset of flow lines in whole px (cs-domain `fit::FLOW_INSET_X_PX` = 3.0).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
const FLOW_INSET_PX: u32 = cs_domain::fit::FLOW_INSET_X_PX as u32;

/// Width available to line text and chord labels in an area `avail` wide (hundredths of a px):
/// minus the flow inset, applied to text boxes too (conservative there).
fn usable(avail: u64) -> u64 {
    avail.saturating_sub(Units::px(FLOW_INSET_PX))
}

/// Width under [`ArimoMetrics`] of the line text before UTF-16 offset `at`, computed like
/// `cs_domain::fit` (per span, prefix of the span text).
fn arimo_prefix(line: &Line, at: usize, font_px: f32) -> f32 {
    let mut remaining = at;
    let mut width = 0.0;
    for s in &line.spans {
        let mut end = 0;
        let mut used = 0;
        for ch in s.text.chars() {
            if used + ch.len_utf16() > remaining {
                break;
            }
            used += ch.len_utf16();
            end += ch.len_utf8();
        }
        width += ArimoMetrics.text_width(&s.text[..end], s.bold, font_px);
        if end < s.text.len() {
            break;
        }
        remaining -= used;
    }
    width
}

/// Exactly `len` ASCII characters of whole vocabulary words separated by single spaces, without
/// random draws (first word of each length).
fn fixed_ascii(len: usize) -> String {
    let mut out = String::new();
    while out.len() < len {
        let sep = usize::from(!out.is_empty());
        let rest = len - out.len() - sep;
        // A 12-letter word must leave room for a space and at least one letter.
        let n = if rest <= 12 {
            rest
        } else if rest >= 14 {
            12
        } else {
            10
        };
        if sep == 1 {
            out.push(' ');
        }
        out.push_str(words::ASCII_BY_LEN[n - 1][0]);
    }
    out
}

fn span(text: impl Into<String>, voice: Option<VoiceId>, bold: bool) -> Span {
    Span {
        text: text.into(),
        voice,
        bold,
    }
}

/// An empty line in the canonical span form: zero spans (`cs_domain::document`).
fn empty_line() -> Line {
    Line::default()
}

/// How a line gets chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chords {
    None,
    /// About half the lines, about half the word starts.
    Sometimes,
    /// As many short chords as fit (labels may touch).
    Dense,
    /// A chord at the line start and one at the line end (anchor = line length).
    StartEnd,
    /// Every line has a few chords.
    Always,
}

/// Which words a line uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Ascii,
    Mixed,
    Unicode,
}

/// The edge-case songs (index into the song list when `Shape::edge`).
mod edge {
    pub const MANY_PAGES: usize = 0;
    pub const ONE_PAGE: usize = 1;
    pub const FIT_LIMIT: usize = 2;
    pub const SPARSE: usize = 3;
    pub const UNICODE: usize = 4;
    pub const CHORDS: usize = 5;
    pub const PDF: usize = 6;
    pub const ARRANGEMENTS: usize = 7;
    pub const REMOVED_PAGE: usize = 8;
    pub const COUNT: usize = 9;
}

struct SongInfo {
    id: SongId,
    default_arrangement: ArrangementId,
    /// All arrangements of the song (default first) with their page IDs.
    arrangements: Vec<(ArrangementId, Vec<PageId>)>,
}

struct Builder {
    shape: Shape,
    band: BandId,
    ids: Ids,
    rng: Rng,
    voices: Vec<VoiceId>,
    lib: BandLibrary,
    assets: BTreeMap<AssetHash, Vec<u8>>,
    /// (hash, page count) of the PDF assets.
    pdfs: Vec<(AssetHash, u32)>,
    png: Option<AssetHash>,
    songs: Vec<SongInfo>,
    set_ids: Vec<SetId>,
    show_ids: Vec<ShowId>,
    landmarks: Landmarks,
}

/// Generates the bands of a spec.
pub fn generate(spec: &Spec) -> R<Vec<GeneratedBand>> {
    let p = profile_index(spec.profile);
    let shape = shape(spec.profile);
    match spec.profile {
        Profile::TwoBands => {
            // Both bands share the ID stream (members, songs, default arrangements, sets and
            // shows get the same IDs) but have their own band ID and content.
            let mut a = Builder::new(shape.clone(), spec.seed, p, 0, 0)?;
            a.build("Synthetic Band Twin", "twin")?;
            let mut b = Builder::new(shape, spec.seed, p, 0, 1)?;
            b.build("SYNTHETIC BAND TWIN", "twin")?;
            // Confusing titles: band B's song i has band A's title of song n-1-i, and song 0
            // has the same title in both bands.
            let n = a.lib.songs.len();
            for i in 1..n {
                b.lib.songs[i].title = a.lib.songs[n - i].title.clone();
            }
            b.lib.songs[0].title = a.lib.songs[0].title.clone();
            // Same member names for the same member IDs.
            for (mb, ma) in b.lib.members.iter_mut().zip(&a.lib.members) {
                mb.display_name = ma.display_name.clone();
            }
            Ok(vec![a.finish("band-a"), b.finish("band-b")])
        }
        _ => {
            let mut b = Builder::new(shape, spec.seed, p, 0, 0)?;
            let mut name_rng = Rng::derive(spec.seed, "band-name", p);
            let name = match spec.profile {
                Profile::Small => format!(
                    "Synthetic Band {} ✨",
                    capitalize(name_rng.pick(UMLAUT_WORDS))
                ),
                _ => format!(
                    "Synthetic Band {}",
                    capitalize(words::ascii_word(&mut name_rng))
                ),
            };
            b.build(&name, "single")?;
            let dir = match spec.profile {
                Profile::Small => "small",
                Profile::Medium => "medium",
                _ => "stress",
            };
            Ok(vec![b.finish(dir)])
        }
    }
}

impl Builder {
    fn new(shape: Shape, seed: u64, profile: u64, id_stream: u64, band_index: u64) -> R<Self> {
        let mut band_ids = Ids(Rng::derive(seed, "band-id", profile * 16 + band_index));
        let band: BandId = band_ids.next();
        let ids = Ids(Rng::derive(seed, "ids", profile * 16 + id_stream));
        let rng = Rng::derive(seed, "content", profile * 16 + band_index);
        let mut palette = cs_domain::band::default_voice_palette();
        if shape.custom_voice {
            palette.push(Voice {
                id: "choir".parse().map_err(inv)?,
                name: "Choir".into(),
                color: Rgb::new(0xFF, 0xA5, 0x00),
            });
        }
        let voices = palette.iter().map(|v| v.id.clone()).collect();
        let lib = BandLibrary {
            band: Band {
                id: band,
                name: String::new(),
                settings: BandSettings {
                    voice_palette: palette,
                    locale: shape.locale,
                    key_notation: KeyNotation::English,
                },
            },
            members: vec![],
            songs: vec![],
            arrangements: vec![],
            pages: vec![],
            sets: vec![],
            shows: vec![],
            personal_contents: vec![],
            assets: vec![],
        };
        Ok(Self {
            shape,
            band,
            ids,
            rng,
            voices,
            lib,
            assets: BTreeMap::new(),
            pdfs: vec![],
            png: None,
            songs: vec![],
            set_ids: vec![],
            show_ids: vec![],
            landmarks: Landmarks::default(),
        })
    }

    fn finish(mut self, dir: &str) -> GeneratedBand {
        // Writers store documents in the canonical span form (cs_domain::document, ADR-0013);
        // the generated data set is canonical too, so it equals its own import.
        self.lib.canonicalize_documents();
        let mut data = BandData {
            library: self.lib,
            repo: RepoMeta {
                created_by: CREATED_BY.to_owned(),
                ..RepoMeta::default()
            },
            preserved: BTreeMap::new(),
        };
        data.normalize();
        GeneratedBand {
            dir_name: dir.to_owned(),
            data,
            assets: self.assets,
            landmarks: self.landmarks,
        }
    }

    fn build(&mut self, band_name: &str, pdf_namespace: &str) -> R<()> {
        self.lib.band.name = band_name.to_owned();
        // IDs allocated up front, in a fixed order (the two-bands profile relies on it).
        let member_ids: Vec<MemberId> = (0..self.shape.members).map(|_| self.ids.next()).collect();
        for _ in 0..self.shape.songs {
            let id = self.ids.next();
            let default_arrangement = self.ids.next();
            self.songs.push(SongInfo {
                id,
                default_arrangement,
                arrangements: vec![],
            });
        }
        let set_count = self.shape.set_sizes.len() + usize::from(self.shape.empty_set);
        self.set_ids = (0..set_count).map(|_| self.ids.next()).collect();
        self.show_ids = (0..self.shape.shows).map(|_| self.ids.next()).collect();

        self.members(&member_ids);
        self.assets(pdf_namespace)?;
        for i in 0..self.shape.songs {
            if self.shape.edge && i < edge::COUNT {
                self.edge_song(i)?;
            } else {
                self.regular_song(i)?;
            }
        }
        self.sets()?;
        self.shows()?;
        self.personal_contents(&member_ids)?;
        Ok(())
    }

    // ----- members and assets -----

    fn members(&mut self, ids: &[MemberId]) {
        let n = ids.len();
        for (i, &id) in ids.iter().enumerate() {
            let name = if i == 1 {
                format!("Member {}", capitalize(self.rng.pick(UMLAUT_WORDS)))
            } else {
                format!("Member {}", capitalize(words::ascii_word(&mut self.rng)))
            };
            let k = self.rng.below(3);
            let mut instruments: Vec<String> = Vec::new();
            for _ in 0..k {
                let inst = (*self.rng.pick(INSTRUMENTS)).to_owned();
                if !instruments.contains(&inst) {
                    instruments.push(inst);
                }
            }
            let role = match i {
                0 => MemberRole::Admin,
                1 => MemberRole::Editor,
                _ => MemberRole::Member,
            };
            self.lib.members.push(BandMember {
                id,
                band_id: self.band,
                display_name: name,
                instruments,
                role,
                // The last member left the band but keeps their content.
                active: !(n >= 3 && i == n - 1),
                host_accounts: Vec::new(),
            });
        }
    }

    fn assets(&mut self, namespace: &str) -> R<()> {
        let pdf_pages = self.shape.pdf_pages.clone();
        for (i, pages) in pdf_pages.into_iter().enumerate() {
            let word = if namespace == "twin" {
                "twin".to_owned()
            } else {
                words::ascii_word(&mut self.rng).to_owned()
            };
            let title = format!("Synthetic chart {word} {}", i + 1);
            let bytes = crate::pdf::synthetic_pdf(&title, pages);
            let hash = self.add_asset(
                bytes,
                AssetMime::Pdf,
                format!("chart-{word}-{}.pdf", i + 1),
                Some(pages),
            )?;
            self.pdfs.push((hash, pages));
        }
        if self.shape.edge {
            let shade = u8::try_from(self.rng.below(200)).unwrap_or(0);
            let bytes = crate::png::synthetic_png(16, shade);
            let word = words::ascii_word(&mut self.rng);
            let hash = self.add_asset(bytes, AssetMime::Png, format!("image-{word}.png"), None)?;
            self.png = Some(hash);
        }
        Ok(())
    }

    fn add_asset(
        &mut self,
        bytes: Vec<u8>,
        mime: AssetMime,
        original_name: String,
        pdf_page_count: Option<u32>,
    ) -> R<AssetHash> {
        let hash: AssetHash = sha256_hex(&bytes).parse().map_err(inv)?;
        self.lib.assets.push(Asset {
            hash: hash.clone(),
            band_id: self.band,
            mime,
            size_bytes: bytes.len() as u64,
            original_name,
            pdf_page_count,
        });
        self.assets.insert(hash.clone(), bytes);
        Ok(hash)
    }

    // ----- songs -----

    fn random_key(&mut self) -> R<MusicalKey> {
        const KEYS: &[(Letter, Accidental, Mode)] = &[
            (Letter::C, Accidental::Natural, Mode::Major),
            (Letter::A, Accidental::Natural, Mode::Minor),
            (Letter::G, Accidental::Natural, Mode::Major),
            (Letter::E, Accidental::Natural, Mode::Minor),
            (Letter::D, Accidental::Natural, Mode::Major),
            (Letter::F, Accidental::Sharp, Mode::Major),
            (Letter::C, Accidental::Sharp, Mode::Minor),
            (Letter::E, Accidental::Flat, Mode::Major),
            (Letter::B, Accidental::Flat, Mode::Minor),
            (Letter::A, Accidental::Flat, Mode::Major),
            (Letter::G, Accidental::Sharp, Mode::Minor),
            (Letter::B, Accidental::Natural, Mode::Major),
            (Letter::B, Accidental::Natural, Mode::Minor),
            (Letter::B, Accidental::Flat, Mode::Major),
        ];
        let &(letter, accidental, mode) = self.rng.pick(KEYS);
        Ok(MusicalKey {
            tonic: Note { letter, accidental },
            mode,
        })
    }

    fn random_bpm(&mut self) -> R<Bpm> {
        let mut h = u32::try_from(self.rng.range(60, 180)).unwrap_or(120) * 100;
        if self.rng.chance(15, 100) {
            h += 50;
        } else if self.rng.chance(5, 100) {
            h += 25;
        }
        bpm(h)
    }

    fn random_time_signature(&mut self) -> R<TimeSignature> {
        const SIGS: &[(u8, u8)] = &[
            (4, 4),
            (4, 4),
            (3, 4),
            (6, 8),
            (12, 8),
            (7, 8),
            (2, 2),
            (5, 4),
        ];
        let &(n, m) = self.rng.pick(SIGS);
        TimeSignature::new(n, m).map_err(inv)
    }

    fn random_tags(&mut self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        for _ in 0..self.rng.below(4) {
            let t = (*self.rng.pick(TAGS)).to_owned();
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                tags.push(t);
            }
        }
        tags
    }

    fn base_song(&mut self, i: usize) -> R<Song> {
        let info = &self.songs[i];
        let (id, default_arrangement) = (info.id, info.default_arrangement);
        let title = if self.rng.chance(1, 3) {
            format!("Synthetic Song {}", i + 1)
        } else {
            let n = self.rng.range(1, 3);
            words::title_words(&mut self.rng, n)
        };
        let mut song = Song::new(id, self.band, title, default_arrangement);
        song.artist = match self.rng.below(10) {
            0..=3 => Some(format!("Synthetic Artist {}", self.rng.range(1, 9))),
            4 => Some(String::new()),
            _ => None,
        };
        if self.rng.chance(7, 10) {
            song.duration_s = Some(u32::try_from(self.rng.range(90, 420)).unwrap_or(200));
        }
        if self.rng.chance(8, 10) {
            song.key = Some(self.random_key()?);
        }
        if self.rng.chance(8, 10) {
            song.bpm = Some(self.random_bpm()?);
        }
        if self.rng.chance(6, 10) {
            song.time_signature = Some(self.random_time_signature()?);
        }
        song.tags = self.random_tags();
        if self.rng.chance(4, 10) {
            song.notes = Some(if self.rng.chance(1, 2) {
                words::sentence(&mut self.rng)
            } else {
                format!(
                    "{}\n{}",
                    words::sentence(&mut self.rng),
                    words::sentence(&mut self.rng)
                )
            });
        }
        if self.rng.chance(2, 10) {
            song.extra
                .insert("capo".into(), self.rng.range(1, 5).to_string());
        }
        if self.rng.chance(1, 10) {
            song.extra.insert("source".into(), "fixture gen".into());
        }
        Ok(song)
    }

    fn arrangement(
        &mut self,
        song_index: usize,
        id: ArrangementId,
        name: &str,
        pages: Vec<Page>,
    ) -> ArrangementId {
        let song_id = self.songs[song_index].id;
        let page_ids: Vec<PageId> = pages.iter().map(|p| p.id).collect();
        self.lib.arrangements.push(Arrangement {
            id,
            band_id: self.band,
            song_id,
            name: name.to_owned(),
            page_ids: page_ids.clone(),
            key_override: None,
            bpm_override: None,
            notes: None,
        });
        self.lib.pages.extend(pages);
        self.songs[song_index].arrangements.push((id, page_ids));
        id
    }

    fn regular_pages(&mut self, arrangement: ArrangementId, count: usize) -> Vec<Page> {
        (0..count)
            .map(|_| {
                let (lo, hi) = self.shape.regular_lines;
                let lines = self.rng.range(lo, hi);
                let font = *self.rng.pick(&[42, 42, 42, 36, 50]);
                let script = if self.rng.chance(1, 5) {
                    Script::Mixed
                } else {
                    Script::Ascii
                };
                let fill = self.shape.fill;
                self.flow_page(
                    arrangement,
                    font,
                    None,
                    lines,
                    Chords::Sometimes,
                    script,
                    fill,
                )
            })
            .collect()
    }

    fn regular_song(&mut self, i: usize) -> R<()> {
        let song = self.base_song(i)?;
        self.lib.songs.push(song);
        let default = self.songs[i].default_arrangement;
        let (lo, hi) = self.shape.regular_pages;
        let n = self.rng.range(lo, hi);
        let pages = self.regular_pages(default, n);
        self.arrangement(i, default, "Standard", pages);
        if self.rng.chance(self.shape.second_arrangement_pct, 100) {
            let id: ArrangementId = self.ids.next();
            let name = *self.rng.pick(&["Acoustic", "Short", "Live", "Kurz"]);
            let n = self.rng.range(1, hi.min(4));
            let pages = self.regular_pages(id, n);
            self.arrangement(i, id, name, pages);
            if self.rng.chance(1, 2) {
                let key = self.random_key()?;
                let bpm = self.random_bpm()?;
                if let Some(a) = self.lib.arrangements.last_mut() {
                    a.key_override = Some(key);
                    a.bpm_override = Some(bpm);
                    a.notes = Some("Capo 2".into());
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn edge_song(&mut self, i: usize) -> R<()> {
        let mut song = self.base_song(i)?;
        let default = self.songs[i].default_arrangement;
        match i {
            edge::MANY_PAGES => {
                song.title = format!("Synthetic Song {} (many pages)", i + 1);
                let n = self.shape.max_pages;
                let pages = (0..n)
                    .map(|k| {
                        // Every third page is filled to the height limit.
                        let lines = if k % 3 == 2 {
                            40
                        } else {
                            self.rng.range(4, 12)
                        };
                        let fill = self.shape.fill;
                        self.flow_page(
                            default,
                            42,
                            None,
                            lines,
                            Chords::Sometimes,
                            Script::Ascii,
                            fill,
                        )
                    })
                    .collect();
                self.arrangement(i, default, "Standard", pages);
                self.landmarks.many_pages_song = Some(song.id);
            }
            edge::ONE_PAGE => {
                song.key = Some(german("H")?); // German H = B major
                song.tags = vec!["Rock".into(), "opener".into()]; // "rock" is used elsewhere
                let fill = self.shape.fill;
                let page =
                    self.flow_page(default, 42, None, 6, Chords::Sometimes, Script::Ascii, fill);
                self.arrangement(i, default, "Standard", vec![page]);
                self.landmarks.one_page_song = Some(song.id);
            }
            edge::FIT_LIMIT => {
                song.key = Some(german("Bm")?); // German B = B flat → Bb minor
                song.bpm = Some(bpm(9250)?);
                let pages = self.fit_limit_pages(default)?;
                self.landmarks
                    .fit_limit_pages
                    .extend(pages.iter().map(|p| p.id));
                self.arrangement(i, default, "Standard", pages);
            }
            edge::SPARSE => {
                song.title = "O".into(); // one-character title
                song.artist = Some(String::new());
                let pages = self.sparse_pages(default);
                self.landmarks
                    .sparse_pages
                    .extend(pages.iter().map(|p| p.id));
                self.arrangement(i, default, "Standard", pages);
            }
            edge::UNICODE => {
                song.title = format!(
                    "{} {} {}-{} {} \"{}\" \\ {}",
                    EMOJI[0],
                    capitalize(UMLAUT_WORDS[1]),
                    UMLAUT_WORDS[5],
                    UMLAUT_WORDS[4],
                    RTL_WORDS[0],
                    capitalize(words::ascii_word(&mut self.rng)),
                    RTL_WORDS[4]
                );
                song.key = Some(english("F♯m")?);
                song.notes = Some(format!(
                    "{} {} {}\n{} {}",
                    capitalize(UMLAUT_WORDS[2]),
                    RTL_WORDS[1],
                    EMOJI[3],
                    RTL_WORDS[5],
                    UMLAUT_WORDS[6]
                ));
                song.tags = vec!["ballad".into(), "acoustic".into()];
                let fill = self.shape.fill;
                let p1 =
                    self.flow_page(default, 42, None, 8, Chords::Always, Script::Unicode, fill);
                let p2 = self.emoji_anchor_page(default);
                self.arrangement(i, default, "Standard", vec![p1, p2]);
                self.landmarks.unicode_song = Some(song.id);
            }
            edge::CHORDS => {
                song.key = Some(german("Hm")?); // German Hm = B minor
                song.title = self.max_title();
                song.tags = vec!["rock".into(), "fast".into()]; // "Rock" is on ONE_PAGE
                let p1 = self.flow_page(
                    default,
                    42,
                    None,
                    8,
                    Chords::Dense,
                    Script::Ascii,
                    (50, 100),
                );
                let p2 = self.flow_page(
                    default,
                    50,
                    None,
                    8,
                    Chords::StartEnd,
                    Script::Ascii,
                    (40, 70),
                );
                self.landmarks.dense_chord_pages.push(p1.id);
                self.landmarks.dense_chord_pages.push(p2.id);
                self.arrangement(i, default, "Standard", vec![p1, p2]);
            }
            edge::PDF => {
                song.key = Some(german("B")?); // German B = B flat major
                song.title = format!("Synthetic Song {} (PDF)", i + 1);
                let pages = self.pdf_song_pages(default)?;
                self.arrangement(i, default, "Standard", pages);
            }
            edge::ARRANGEMENTS => {
                song.title = format!("Synthetic Song {} (arrangements)", i + 1);
                let pages = self.regular_pages(default, 3);
                self.arrangement(i, default, "Standard", pages);
                let acoustic: ArrangementId = self.ids.next();
                let pages = self.regular_pages(acoustic, 2);
                self.arrangement(i, acoustic, "Acoustic", pages);
                if let Some(a) = self.lib.arrangements.last_mut() {
                    a.key_override = Some(german("Hm")?);
                    a.bpm_override = Some(bpm(7225)?);
                    a.notes = Some(String::new());
                }
                let empty: ArrangementId = self.ids.next();
                self.arrangement(i, empty, "Kurz", vec![]);
                self.landmarks.empty_arrangements.push(empty);
            }
            edge::REMOVED_PAGE => {
                song.title = format!("Synthetic Song {} (page removed)", i + 1);
                let pages = self.regular_pages(default, 2);
                self.arrangement(i, default, "Standard", pages);
                // A page that existed once (personal content still points at it).
                let removed: PageId = self.ids.next();
                self.landmarks.removed_pages.push(removed);
            }
            _ => return Err(inv(format!("no edge song {i}"))),
        }
        self.lib.songs.push(song);
        Ok(())
    }

    /// A title of exactly 200 characters (the maximum), from whole vocabulary words.
    fn max_title(&mut self) -> String {
        let len = cs_domain::song::MAX_TITLE_CHARS;
        let mut out = String::from("Synthetic Song");
        while len - out.chars().count() > 13 {
            out.push(' ');
            out.push_str(&capitalize(words::ascii_word_of_len(&mut self.rng, 8)));
        }
        let remaining = len - out.chars().count();
        if remaining >= 2 {
            out.push(' ');
            out.push_str(words::ascii_word_of_len(&mut self.rng, remaining - 1));
        }
        out
    }

    // ----- pages -----

    fn new_page(
        &mut self,
        arrangement: ArrangementId,
        layout: Layout,
        style: PageStyle,
        blocks: Vec<Block>,
    ) -> Page {
        Page {
            id: self.ids.next(),
            band_id: self.band,
            arrangement_id: arrangement,
            layout,
            design: CanvasSize::default(),
            style,
            document: PageDocument::new(blocks),
        }
    }

    fn pick_word(&mut self, script: Script) -> String {
        let r = self.rng.below(100);
        let w: &str = match script {
            Script::Ascii => words::ascii_word(&mut self.rng),
            Script::Mixed => match r {
                0..=84 => words::ascii_word(&mut self.rng),
                85..=91 => self.rng.pick(UMLAUT_WORDS),
                92..=95 => self.rng.pick(RTL_WORDS),
                _ => self.rng.pick(EMOJI),
            },
            Script::Unicode => match r {
                0..=39 => words::ascii_word(&mut self.rng),
                40..=64 => self.rng.pick(UMLAUT_WORDS),
                65..=84 => self.rng.pick(RTL_WORDS),
                _ => self.rng.pick(EMOJI),
            },
        };
        w.to_owned()
    }

    fn voice(&mut self) -> Option<VoiceId> {
        if self.rng.chance(1, 2) {
            None
        } else {
            let v = self.rng.pick(&self.voices).clone();
            Some(v)
        }
    }

    /// One line whose text (measured bold, the widest style) fills `fill` percent of `avail`
    /// (hundredths of a pixel), with chords placed so labels never overlap and never pass the
    /// right edge.
    fn make_line(
        &mut self,
        u: Units,
        avail: u64,
        chords: Chords,
        script: Script,
        fill: (usize, usize),
    ) -> Line {
        let pct = self.rng.range(fill.0, fill.1) as u64;
        // Never wider than the usable flow width (`avail` minus the flow inset); the fill share
        // stays relative to `avail`, so the random draws do not depend on the inset.
        let target = (avail * pct / 100).min(usable(avail));
        let mut text_words: Vec<String> = Vec::new();
        let mut joined = String::new();
        for _ in 0..40 {
            let w = self.pick_word(script);
            let candidate = if joined.is_empty() {
                w.clone()
            } else {
                format!("{joined} {w}")
            };
            if u.text(&candidate, true) > target {
                break;
            }
            joined = candidate;
            text_words.push(w);
        }
        if text_words.is_empty() {
            text_words.push(words::ascii_word_of_len(&mut self.rng, 2).to_owned());
        }
        // Spans at word boundaries.
        let n = text_words.len();
        let span_count = self.rng.range(1, n.min(3));
        let mut cuts: Vec<usize> = (1..n).collect();
        self.rng.shuffle(&mut cuts);
        let mut cuts: Vec<usize> = cuts.into_iter().take(span_count - 1).collect();
        cuts.sort_unstable();
        cuts.push(n);
        let mut spans = Vec::new();
        let mut start = 0;
        for (k, &end) in cuts.iter().enumerate() {
            let mut text = text_words[start..end].join(" ");
            if k + 1 < cuts.len() {
                text.push(' ');
            }
            let voice = self.voice();
            let bold = self.rng.chance(1, 5);
            spans.push(span(text, voice, bold));
            start = end;
        }
        let mut line = Line {
            spans,
            chords: vec![],
        };
        self.place_chords(&mut line, u, avail, chords);
        line
    }

    /// Chord placement on an existing line (see [`Chords`]). A chord is accepted only if its
    /// label neither overlaps the previous one nor passes the right edge, under
    /// [`crate::metrics::FixtureMetrics`], under the domain test fake **and** under the
    /// production stage metrics ([`ArimoMetrics`], measured exactly like `check_fit`): bold
    /// Arimo chord glyphs (`m`, `M`) are wider than the fixture model, so labels placed under
    /// it alone overlap on stage (found by the M3.3e snapshot check).
    fn place_chords(&mut self, line: &mut Line, u: Units, avail: u64, mode: Chords) {
        if mode == Chords::None || (mode == Chords::Sometimes && self.rng.chance(1, 2)) {
            return;
        }
        // Every char boundary: (UTF-16 offset, x, x under the domain fake, is word start).
        let mut bounds: Vec<(u32, u64, u64, bool)> = Vec::new();
        let (mut off, mut x, mut xm) = (0u32, 0u64, 0u64);
        let mut prev_space = true;
        for s in &line.spans {
            for ch in s.text.chars() {
                bounds.push((off, x, xm, prev_space && ch != ' '));
                prev_space = ch == ' ';
                off += u32::try_from(ch.len_utf16()).unwrap_or(1);
                let mut buf = [0; 4];
                let c = ch.encode_utf8(&mut buf);
                x += u.text(c, s.bold);
                xm += u.mono_text(c, s.bold);
            }
        }
        bounds.push((off, x, xm, false));
        let end = off;
        let candidates: Vec<(u32, u64, u64)> = match mode {
            Chords::Dense => bounds.iter().map(|&(o, x, xm, _)| (o, x, xm)).collect(),
            Chords::StartEnd => {
                let mut c = vec![(0, 0, 0)];
                c.extend(
                    bounds
                        .iter()
                        .filter(|b| b.3 && b.0 != 0 && self.rng.chance(1, 3))
                        .map(|&(o, x, xm, _)| (o, x, xm)),
                );
                c.push((end, x, xm));
                c
            }
            _ => bounds
                .iter()
                .filter(|b| b.3)
                .map(|&(o, x, xm, _)| (o, x, xm))
                .collect(),
        };
        let (mut right, mut right_m) = (0u64, 0u64);
        // Arimo: f32 like `check_fit` (no tolerance here: strictly not overlapping).
        #[allow(clippy::cast_precision_loss)]
        let font_px = u.font_size_px() as f32;
        #[allow(clippy::cast_precision_loss)]
        let usable_a = usable(avail) as f32 / 100.0;
        let mut right_a = 0f32;
        let mut chords: Vec<Chord> = Vec::new();
        for (at, x, xm) in candidates {
            let symbol = match mode {
                Chords::Dense => *self.rng.pick(SHORT_CHORDS),
                Chords::StartEnd if at == end => *self.rng.pick(SHORT_CHORDS),
                _ => {
                    if (mode == Chords::Sometimes || mode == Chords::Always)
                        && at != 0
                        && self.rng.chance(1, 2)
                    {
                        continue;
                    }
                    *self.rng.pick(CHORDS)
                }
            };
            let (w, wm) = (u.chord(symbol), u.mono_chord(symbol));
            let xa = arimo_prefix(line, at as usize, font_px);
            let wa = ArimoMetrics.text_width(symbol, true, font_px * CHORD_FONT_SIZE_FACTOR);
            if x >= right
                && xm >= right_m
                && xa >= right_a
                && x + w <= usable(avail)
                && xa + wa <= usable_a
                && chords.last().is_none_or(|c| c.at < at)
            {
                chords.push(Chord {
                    at,
                    symbol: symbol.to_owned(),
                });
                right = x + w;
                right_m = xm + wm;
                right_a = xa + wa;
            }
        }
        line.chords = chords;
    }

    /// Lyrics lines that fit `avail_w` × `avail_h` (pixels), at most `max_lines`; stanza gaps
    /// as empty lines when chords are "sometimes".
    #[allow(clippy::too_many_arguments)]
    fn lyric_lines(
        &mut self,
        u: Units,
        avail_w: u32,
        avail_h: u32,
        max_lines: usize,
        chords: Chords,
        script: Script,
        fill: (usize, usize),
    ) -> Vec<Line> {
        let (aw, ah) = (Units::px(avail_w), Units::px(avail_h));
        let mut used = 0u64;
        let mut lines = Vec::new();
        let stanza = self.rng.range(3, 5);
        while lines.len() < max_lines {
            let line = if chords == Chords::Sometimes && lines.len() % (stanza + 1) == stanza {
                empty_line()
            } else {
                self.make_line(u, aw, chords, script, fill)
            };
            let h = if line.chords.is_empty() {
                u.plain_line()
            } else {
                u.chord_line()
            };
            if used + h > ah {
                break;
            }
            used += h;
            lines.push(line);
        }
        lines
    }

    #[allow(clippy::too_many_arguments)]
    fn flow_page(
        &mut self,
        arrangement: ArrangementId,
        font: u32,
        line_height: Option<u32>,
        max_lines: usize,
        chords: Chords,
        script: Script,
        fill: (usize, usize),
    ) -> Page {
        let u = Units::new(font, line_height);
        let canvas = CanvasSize::default();
        let lines = self.lyric_lines(
            u,
            canvas.width,
            canvas.height,
            max_lines,
            chords,
            script,
            fill,
        );
        // Sometimes split into two blocks (verse / chorus); both share the canvas height.
        let blocks = if lines.len() >= 4 && self.rng.chance(1, 4) {
            let mid = lines.len() / 2;
            let (a, b) = lines.split_at(mid);
            vec![
                Block::Lyrics { lines: a.to_vec() },
                Block::Lyrics { lines: b.to_vec() },
            ]
        } else {
            vec![Block::Lyrics { lines }]
        };
        let bg = if self.rng.chance(1, 10) {
            Rgb::new(0x00, 0x00, 0x33)
        } else {
            Rgb::BLACK
        };
        let mut st = style(font, line_height);
        st.background = bg;
        self.new_page(arrangement, Layout::Flow, st, blocks)
    }

    /// Pages exactly at the fit limit (under [`crate::metrics::FixtureMetrics`]).
    fn fit_limit_pages(&mut self, arr: ArrangementId) -> R<Vec<Page>> {
        let mut pages = Vec::new();
        // (1) Height: explicit line height 108 px × 10 plain lines = 1080 px.
        let u = Units::new(42, Some(108));
        let lines: Vec<Line> = (0..10)
            .map(|_| self.make_line(u, Units::px(1500), Chords::None, Script::Ascii, (50, 90)))
            .collect();
        pages.push(self.new_page(
            arr,
            Layout::Flow,
            style(42, Some(108)),
            vec![Block::Lyrics { lines }],
        ));
        // (2) Height with chord rows: 60 px × 1.8 × 10 lines = 1080 px.
        let u = Units::new(42, Some(60));
        let lines: Vec<Line> = (0..10)
            .map(|_| {
                let mut l =
                    self.make_line(u, Units::px(1500), Chords::None, Script::Ascii, (40, 80));
                l.chords = vec![Chord {
                    at: 0,
                    symbol: (*self.rng.pick(CHORDS)).to_owned(),
                }];
                l
            })
            .collect();
        pages.push(self.new_page(
            arr,
            Layout::Flow,
            style(42, Some(60)),
            vec![Block::Lyrics { lines }],
        ));
        // (3) Width at 30 px, exactly the usable flow width 1497 px (canvas 1500 − 3 px inset,
        // cs-domain FLOW_INSET_X_PX): 75 regular glyphs × 18 px + 7 bold × 21 px = 1497 px; and
        // 75 regular + 3 bold glyphs + chord "Dsus4" at the line end: 1350 + 63 + 5 × 16.8 =
        // 1497 px. The random draws are the same as for the former 1500 px version (50 px), so
        // only this page changes; the extra words are fixed (`fixed_ascii`).
        let full = self.exact_ascii(50);
        let lead = self.exact_ascii(42);
        let bold_word = words::ascii_word_of_len(&mut self.rng, 2);
        let lines = vec![
            Line {
                spans: vec![
                    span(format!("{full} {} ", fixed_ascii(23)), None, false),
                    span(format!("{bold_word} dral"), None, true),
                ],
                chords: vec![],
            },
            Line {
                spans: vec![
                    span(format!("{lead} {} ", fixed_ascii(31)), self.voice(), false),
                    span("lor", None, true),
                ],
                chords: vec![
                    Chord {
                        at: 0,
                        symbol: "C".into(),
                    },
                    Chord {
                        at: 78,
                        symbol: "Dsus4".into(),
                    },
                ],
            },
            empty_line(),
        ];
        pages.push(self.new_page(
            arr,
            Layout::Flow,
            style(30, None),
            vec![Block::Lyrics { lines }],
        ));
        // (4) Natural line height at 42 px: 21 plain lines (1058.4 px; 22 would not fit).
        let u = Units::new(42, None);
        let lines: Vec<Line> = (0..21)
            .map(|_| self.make_line(u, Units::px(1500), Chords::None, Script::Mixed, (20, 95)))
            .collect();
        pages.push(self.new_page(
            arr,
            Layout::Flow,
            style(42, None),
            vec![Block::Lyrics { lines }],
        ));
        Ok(pages)
    }

    /// Exactly `len` ASCII characters of whole words separated by single spaces.
    fn exact_ascii(&mut self, len: usize) -> String {
        let mut out = String::new();
        loop {
            let used = out.chars().count();
            let sep = usize::from(!out.is_empty());
            let remaining = len - used;
            if remaining <= 13 {
                // Last word fills the rest exactly (1..=12 letters after the separator).
                let need = remaining - sep;
                if need >= 1 {
                    if sep == 1 {
                        out.push(' ');
                    }
                    out.push_str(words::ascii_word_of_len(&mut self.rng, need));
                }
                break;
            }
            if sep == 1 {
                out.push(' ');
            }
            let n = self.rng.range(3, 7);
            let w = words::ascii_word_of_len(&mut self.rng, n);
            out.push_str(w);
        }
        out
    }

    /// No blocks; a block with two empty lines (zero spans, the canonical form); a single line.
    fn sparse_pages(&mut self, arr: ArrangementId) -> Vec<Page> {
        let empty = self.new_page(arr, Layout::Flow, style(42, None), vec![]);
        let blank = self.new_page(
            arr,
            Layout::Flow,
            style(42, None),
            vec![Block::Lyrics {
                lines: vec![
                    empty_line(),
                    Line {
                        spans: vec![],
                        chords: vec![],
                    },
                ],
            }],
        );
        let word = capitalize(words::ascii_word(&mut self.rng));
        let single = self.new_page(
            arr,
            Layout::Flow,
            style(60, None),
            vec![Block::Lyrics {
                lines: vec![Line {
                    spans: vec![span(word, None, true)],
                    chords: vec![Chord {
                        at: 0,
                        symbol: "N.C.".into(),
                    }],
                }],
            }],
        );
        vec![empty, blank, single]
    }

    /// Chords anchored right after emoji (surrogate pairs) and on RTL words.
    fn emoji_anchor_page(&mut self, arr: ArrangementId) -> Page {
        let a = words::ascii_word(&mut self.rng);
        // "🎸 lorav ✨ לורב": 🎸 = 2 UTF-16 units, ✨ = 1.
        let text1 = format!("{} {a} {} {}", EMOJI[0], EMOJI[4], RTL_WORDS[0]);
        let a_at = 3;
        let sparkle_at = 3 + u32::try_from(a.len()).unwrap_or(0) + 1;
        let rtl_at = sparkle_at + 2;
        let text2 = format!("{}{} {}", EMOJI[1], EMOJI[2], UMLAUT_WORDS[3]);
        let lines = vec![
            Line {
                spans: vec![span(text1, None, false)],
                chords: vec![
                    Chord {
                        at: 0,
                        symbol: "Em".into(),
                    },
                    Chord {
                        at: a_at,
                        symbol: "G".into(),
                    },
                    Chord {
                        at: sparkle_at,
                        symbol: "D".into(),
                    },
                    Chord {
                        at: rtl_at,
                        symbol: "C".into(),
                    },
                ],
            },
            Line {
                spans: vec![span(text2, Some(self.voices[1].clone()), false)],
                // After two surrogate pairs (offset 4) and at the very end.
                chords: vec![
                    Chord {
                        at: 4,
                        symbol: "A".into(),
                    },
                    Chord {
                        at: 4 + 1 + u32::try_from(UMLAUT_WORDS[3].chars().count()).unwrap_or(0),
                        symbol: "E".into(),
                    },
                ],
            },
        ];
        self.new_page(
            arr,
            Layout::Flow,
            style(42, None),
            vec![Block::Lyrics { lines }],
        )
    }

    fn pdf_view(
        &self,
        pdf: usize,
        pages: &[u32],
        rotation: Rotation,
        fit: PdfFit,
        zoom: u16,
    ) -> R<PdfView> {
        let (hash, count) = self.pdfs.get(pdf).ok_or_else(|| inv("missing PDF asset"))?;
        let pdf_pages = pages
            .iter()
            .map(|&p| nz(p.min(*count)))
            .collect::<R<Vec<_>>>()?;
        Ok(PdfView {
            asset: hash.clone(),
            pdf_pages,
            rotation,
            fit,
            zoom_percent: zoom,
        })
    }

    fn canvas_page(&mut self, arr: ArrangementId, elements: Vec<CanvasElement>) -> Page {
        self.new_page(
            arr,
            Layout::Canvas,
            style(42, None),
            vec![Block::Canvas { elements }],
        )
    }

    /// ADR-0007 mapping on shared pages: stage pages 1–3 show PDF page 1, page 4 shows PDF pages
    /// 2 and 3 (local sub-navigation), page 5 a text box, an image and a single-page PDF.
    fn pdf_song_pages(&mut self, arr: ArrangementId) -> R<Vec<Page>> {
        let mut pages = Vec::new();
        for k in 0..3 {
            let rotation = if k == 1 { Rotation::R90 } else { Rotation::R0 };
            let view = self.pdf_view(0, &[1], rotation, PdfFit::Page, 100)?;
            pages.push(self.canvas_page(
                arr,
                vec![CanvasElement {
                    x: 0,
                    y: 0,
                    w: 1500,
                    h: 1080,
                    z: 0,
                    kind: ElementKind::PdfView(view),
                }],
            ));
        }
        let view = self.pdf_view(0, &[2, 3], Rotation::R0, PdfFit::Width, 150)?;
        pages.push(self.canvas_page(
            arr,
            vec![CanvasElement {
                x: 100,
                y: 0,
                w: 1300,
                h: 1080,
                z: 0,
                kind: ElementKind::PdfView(view),
            }],
        ));
        let u = Units::new(42, None);
        let box_lines = self.lyric_lines(u, 900, 300, 4, Chords::Always, Script::Mixed, (40, 95));
        let last_pdf = self.pdfs.len().saturating_sub(1);
        let single = self.pdf_view(last_pdf, &[1], Rotation::R270, PdfFit::Page, 25)?;
        let mut elements = vec![
            CanvasElement {
                x: 40,
                y: 40,
                w: 900,
                h: 300,
                z: 2,
                kind: ElementKind::TextBox { lines: box_lines },
            },
            CanvasElement {
                x: 1000,
                y: 680,
                w: 500,
                h: 400,
                z: 1,
                kind: ElementKind::PdfView(single),
            },
        ];
        if let Some(png) = self.png.clone() {
            elements.push(CanvasElement {
                x: 1000,
                y: 40,
                w: 400,
                h: 400,
                z: -1,
                kind: ElementKind::Image { asset: png },
            });
        }
        let p5 = self.canvas_page(arr, elements);
        self.landmarks.image_pages.push(p5.id);
        pages.push(p5);
        self.landmarks.pdf_pages.extend(pages.iter().map(|p| p.id));
        Ok(pages)
    }

    // ----- sets and shows -----

    fn entry(&mut self, song: usize) -> R<SetEntry> {
        let info = &self.songs[song];
        let song_id = info.id;
        let arrs: Vec<ArrangementId> = info
            .arrangements
            .iter()
            .filter(|(_, pages)| !pages.is_empty())
            .map(|(a, _)| *a)
            .collect();
        let default = info.default_arrangement;
        let arrangement_id = match self.rng.below(10) {
            0..=5 => None,
            6 | 7 => Some(default),
            _ => arrs.last().copied().or(Some(default)),
        };
        let key_override = if self.rng.chance(1, 10) {
            Some(german(self.rng.pick(&["H", "B", "Hm", "Bm", "C#m"]))?)
        } else {
            None
        };
        let bpm_override = if self.rng.chance(1, 10) {
            Some(bpm(u32::try_from(self.rng.range(80, 160)).unwrap_or(100)
                * 100
                + 50)?)
        } else {
            None
        };
        let note = match self.rng.below(10) {
            0 => Some(words::sentence(&mut self.rng)),
            1 => Some("Count in 4".into()),
            2 => Some(String::new()),
            _ => None,
        };
        Ok(SetEntry {
            id: self.ids.next(),
            song_id,
            arrangement_id,
            key_override,
            bpm_override,
            note,
        })
    }

    fn sets(&mut self) -> R<()> {
        let regular: Vec<usize> = if self.shape.edge {
            (edge::COUNT..self.shape.songs).collect()
        } else {
            (0..self.shape.songs).collect()
        };
        let mut pool = regular.clone();
        self.rng.shuffle(&mut pool);
        let mut next = 0usize;
        let mut take_regular = |rng: &mut Rng| -> Option<usize> {
            if pool.is_empty() {
                return None;
            }
            if next >= pool.len() {
                next = 0;
                rng.shuffle(&mut pool);
            }
            next += 1;
            Some(pool[next - 1])
        };
        let sizes = self.shape.set_sizes.clone();
        for (k, size) in sizes.iter().copied().enumerate() {
            let mut songs: Vec<usize> = Vec::new();
            let (head, tail): (Vec<usize>, Vec<usize>) = match (self.shape.edge, k) {
                (true, 0) => (
                    vec![
                        edge::MANY_PAGES,
                        edge::ONE_PAGE,
                        edge::FIT_LIMIT,
                        edge::UNICODE,
                        edge::ONE_PAGE,
                        edge::SPARSE,
                    ],
                    vec![edge::CHORDS],
                ),
                (true, 1) => (
                    vec![
                        edge::CHORDS,
                        edge::PDF,
                        edge::ARRANGEMENTS,
                        edge::REMOVED_PAGE,
                    ],
                    vec![edge::ONE_PAGE],
                ),
                _ => (vec![], vec![]),
            };
            songs.extend(&head);
            while songs.len() + tail.len() < size {
                match take_regular(&mut self.rng) {
                    Some(s) => songs.push(s),
                    None => break,
                }
            }
            songs.extend(&tail);
            let mut entries = Vec::new();
            for &s in &songs {
                entries.push(self.entry(s)?);
            }
            // Every kind of entry override at least once: the ONE_PAGE song in set 1 with a
            // German key, a decimal BPM and a note; the FIT_LIMIT song with its default
            // arrangement named explicitly.
            if self.shape.edge && k == 0 {
                if let Some(e) = entries.get_mut(1) {
                    e.key_override = Some(german("B")?);
                    e.bpm_override = Some(bpm(9950)?);
                    e.note = Some("Count in 4".into());
                }
                let default = self.songs[edge::FIT_LIMIT].default_arrangement;
                if let Some(e) = entries.get_mut(2) {
                    e.arrangement_id = Some(default);
                }
            }
            // The ARRANGEMENTS song is played in its acoustic version.
            if self.shape.edge && k == 1 {
                let acoustic = self.songs[edge::ARRANGEMENTS]
                    .arrangements
                    .get(1)
                    .map(|a| a.0);
                if let Some(e) = entries.get_mut(2) {
                    e.arrangement_id = acoustic;
                }
            }
            let name = match k {
                0 => format!("Set 1 {}", capitalize(words::ascii_word(&mut self.rng))),
                _ => format!(
                    "Set {} {}",
                    k + 1,
                    capitalize(words::ascii_word(&mut self.rng))
                ),
            };
            self.lib.sets.push(Set {
                id: self.set_ids[k],
                band_id: self.band,
                name,
                entries,
            });
        }
        if self.shape.edge {
            self.landmarks.repeated_song = Some(self.songs[edge::ONE_PAGE].id);
            self.landmarks.boundary_song = Some(self.songs[edge::CHORDS].id);
        }
        if self.shape.empty_set {
            let id = self.set_ids[sizes.len()];
            self.lib.sets.push(Set {
                id,
                band_id: self.band,
                name: "Spare Set".into(),
                entries: vec![],
            });
            self.landmarks.empty_set = Some(id);
        }
        Ok(())
    }

    fn shows(&mut self) -> R<()> {
        let n_sets = self.shape.set_sizes.len();
        for k in 0..self.shape.shows {
            let id = self.show_ids[k];
            let slot = |b: &mut Self, set: usize, label: Option<&str>| ShowSetEntry {
                id: b.ids.next(),
                set_id: b.set_ids[set],
                label: label.map(str::to_owned),
            };
            let (sets, date, venue, notes) = if k == 0 {
                // All sets in order, then the second set again as the encore.
                let mut sets: Vec<ShowSetEntry> = (0..n_sets)
                    .map(|s| slot(self, s, Some(format!("Set {}", s + 1).as_str())))
                    .collect();
                sets.push(slot(self, 1.min(n_sets - 1), Some("Zugabe")));
                let month = u8::try_from(self.rng.range(1, 12)).unwrap_or(1);
                let day = u8::try_from(self.rng.range(1, 28)).unwrap_or(1);
                (
                    sets,
                    Some(ShowDate::new(2027, month, day).map_err(inv)?),
                    Some(format!("{} Hall", capitalize(self.rng.pick(UMLAUT_WORDS)))),
                    Some(format!("{}\n{}", words::sentence(&mut self.rng), EMOJI[2])),
                )
            } else {
                // Minimal show: reversed order, an empty label and no label.
                let mut sets = vec![slot(self, 1.min(n_sets - 1), Some(""))];
                sets.push(slot(self, 0, None));
                (sets, None, None, None)
            };
            let name = format!(
                "Show {} {}",
                k + 1,
                capitalize(words::ascii_word(&mut self.rng))
            );
            self.lib.shows.push(Show {
                id,
                band_id: self.band,
                name,
                date,
                venue,
                notes,
                sets,
            });
        }
        Ok(())
    }

    // ----- personal content -----

    fn personal(
        &mut self,
        member: MemberId,
        arrangement_id: ArrangementId,
        scope: PersonalScope,
        body: PersonalBody,
    ) -> PersonalContentId {
        let id = self.ids.next();
        self.lib.personal_contents.push(PersonalContent {
            id,
            band_id: self.band,
            member_id: member,
            arrangement_id,
            scope,
            body,
        });
        id
    }

    fn rich_text(&mut self) -> PageDocument {
        let u = Units::new(42, None);
        let lines = self.lyric_lines(u, 1500, 1080, 4, Chords::Sometimes, Script::Mixed, (30, 80));
        PageDocument::new(vec![Block::Lyrics { lines }])
    }

    fn chordpro(&mut self) -> String {
        let mut w = || words::ascii_word(&mut self.rng).to_owned();
        let title = format!("{} {}", capitalize(&w()), capitalize(&w()));
        let (a, b, c, d, e, f) = (w(), w(), w(), w(), w(), w());
        format!(
            "{{title: {title}}}\n{{comment: Verse}}\n[Am]{a} {b} [G]{c}\n{d} [F]{e} [H7]{f}\n\n{{soc}}\n[C]{a} {c}\n{{eoc}}\n"
        )
    }

    fn canvas_doc(&mut self) -> PageDocument {
        let u = Units::new(42, None);
        let lines = self.lyric_lines(u, 800, 200, 3, Chords::None, Script::Mixed, (30, 90));
        PageDocument::new(vec![Block::Canvas {
            elements: vec![CanvasElement {
                x: 100,
                y: 100,
                w: 800,
                h: 200,
                z: 0,
                kind: ElementKind::TextBox { lines },
            }],
        }])
    }

    /// A random (arrangement, page) with at least one page.
    fn random_page(&mut self) -> (ArrangementId, PageId) {
        let with_pages: Vec<(ArrangementId, PageId)> = self
            .songs
            .iter()
            .flat_map(|s| s.arrangements.iter())
            .filter_map(|(a, pages)| pages.first().map(|p| (*a, *p)))
            .collect();
        let &(a, first) = self.rng.pick(&with_pages);
        // Prefer a random page of that arrangement.
        let pages = self
            .songs
            .iter()
            .flat_map(|s| s.arrangements.iter())
            .find(|(id, _)| *id == a)
            .map(|(_, p)| p.clone())
            .unwrap_or_default();
        let page = if pages.is_empty() {
            first
        } else {
            *self.rng.pick(&pages)
        };
        (a, page)
    }

    fn personal_contents(&mut self, members: &[MemberId]) -> R<()> {
        let k = self.shape.personal_members.min(members.len());
        for (m, &member) in members.iter().enumerate().take(k) {
            // Every kind once per member.
            let (a, p) = self.random_page();
            let body = PersonalBody::RichText(self.rich_text());
            self.personal(member, a, PersonalScope::Page { page_id: p }, body);
            let song = self.rng.below(self.songs.len());
            let a = self.songs[song].default_arrangement;
            let body = PersonalBody::ChordPro(self.chordpro());
            self.personal(member, a, PersonalScope::Song, body);
            let (a, p) = self.random_page();
            let body = PersonalBody::Canvas(self.canvas_doc());
            self.personal(member, a, PersonalScope::Page { page_id: p }, body);
            let (a, p) = self.random_page();
            let pdf = m % self.pdfs.len().max(1);
            let view = self.pdf_view(pdf, &[1], Rotation::R0, PdfFit::Width, 100)?;
            self.personal(
                member,
                a,
                PersonalScope::Page { page_id: p },
                PersonalBody::PdfView(view),
            );
        }
        if !self.shape.edge {
            return Ok(());
        }
        // ADR-0007 example for member 1: stage pages 1–3 → PDF page 1, page 4 → PDF page 2.
        let many = &self.songs[edge::MANY_PAGES];
        let (arr, pages) = many.arrangements[0].clone();
        let mapper = members[1.min(members.len() - 1)];
        for (n, page) in pages.iter().take(4).enumerate() {
            let pdf_page = if n < 3 { 1 } else { 2 };
            let view = self.pdf_view(0, &[pdf_page], Rotation::R0, PdfFit::Width, 100)?;
            self.personal(
                mapper,
                arr,
                PersonalScope::Page { page_id: *page },
                PersonalBody::PdfView(view),
            );
        }
        // Unreferenced content (ADR-0007): page-scoped content on the removed page, from the
        // first member and from the inactive member.
        let removed_song = &self.songs[edge::REMOVED_PAGE];
        let arr = removed_song.default_arrangement;
        let removed = self
            .landmarks
            .removed_pages
            .first()
            .copied()
            .ok_or_else(|| inv("no removed page"))?;
        let body = PersonalBody::RichText(self.rich_text());
        let id = self.personal(
            members[0],
            arr,
            PersonalScope::Page { page_id: removed },
            body,
        );
        self.landmarks.unreferenced_contents.push(id);
        if let Some(&inactive) = members.last() {
            let body = PersonalBody::Canvas(self.canvas_doc());
            let id = self.personal(
                inactive,
                arr,
                PersonalScope::Page { page_id: removed },
                body,
            );
            self.landmarks.unreferenced_contents.push(id);
        }
        Ok(())
    }
}
