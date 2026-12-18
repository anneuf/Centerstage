//! A band's complete library in memory and its cross-record integrity rules (contract
//! invariants 1 and 2):
//!
//! - band isolation: every record's `band_id` is the band's ID;
//! - no duplicate record IDs (asset hashes);
//! - every reference resolves (song ↔ arrangement, pages, set entries, show sets, personal
//!   content, assets used by images and PDF views, voices used by spans);
//! - every page is listed in exactly one arrangement's `page_ids`, and that arrangement is the
//!   page's `arrangement_id`.
//!
//! Page-scoped personal content whose page left the arrangement is **not** an integrity error
//! (ADR-0007, kept on purpose); it is reported by [`BandLibrary::unreferenced_personal_content`].
//! Per-record rules (`Song::validate`, ...) are separate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::arrangement::Arrangement;
use crate::asset::{Asset, AssetHash, AssetMime};
use crate::band::{Band, BandMember, VoiceId};
use crate::document::{ElementKind, PageDocument};
use crate::id::{ArrangementId, BandId, PageId, SongId};
use crate::page::Page;
use crate::personal::{PersonalBody, PersonalContent, is_unreferenced};
use crate::set::Set;
use crate::show::Show;
use crate::song::Song;

/// Record types, used in integrity errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordKind {
    Band,
    Member,
    Song,
    Arrangement,
    Page,
    Set,
    Show,
    PersonalContent,
    Asset,
}

impl fmt::Display for RecordKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RecordKind::Band => "band",
            RecordKind::Member => "member",
            RecordKind::Song => "song",
            RecordKind::Arrangement => "arrangement",
            RecordKind::Page => "page",
            RecordKind::Set => "set",
            RecordKind::Show => "show",
            RecordKind::PersonalContent => "personal content",
            RecordKind::Asset => "asset",
        })
    }
}

/// One violated integrity rule, located as `<collection>[<id>].<field>`, e.g.
/// `songs[0193…].default_arrangement_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityError {
    pub path: String,
    pub kind: IntegrityErrorKind,
}

/// The violated rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrityErrorKind {
    /// Record belongs to another band.
    ForeignBand { expected: BandId, found: BandId },
    /// Two records of the same kind share an ID (or hash).
    DuplicateId { kind: RecordKind, id: String },
    /// Referenced record does not exist in this library.
    UnresolvedReference { kind: RecordKind, id: String },
    /// Arrangement used for a song belongs to a different song.
    ArrangementOfOtherSong {
        arrangement: ArrangementId,
        expected_song: SongId,
        actual_song: SongId,
    },
    /// Page is in no arrangement's `page_ids`.
    PageNotListed,
    /// Page is listed more than once (in one or several arrangements).
    PageListedMoreThanOnce { count: usize },
    /// Page is listed by an arrangement other than its `arrangement_id`.
    PageListedInOtherArrangement { listed_in: ArrangementId },
    /// Asset has the wrong type for its use (images need PNG/JPEG, PDF views need a PDF).
    AssetTypeMismatch {
        asset: AssetHash,
        expected: &'static str,
    },
    /// Span uses a voice that is not in the band palette.
    UnknownVoice { voice: VoiceId },
}

impl fmt::Display for IntegrityErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use IntegrityErrorKind as K;
        match self {
            K::ForeignBand { expected, found } => {
                write!(f, "belongs to band {found}, expected {expected}")
            }
            K::DuplicateId { kind, id } => write!(f, "duplicate {kind} id {id}"),
            K::UnresolvedReference { kind, id } => write!(f, "{kind} {id} does not exist"),
            K::ArrangementOfOtherSong {
                arrangement,
                expected_song,
                actual_song,
            } => write!(
                f,
                "arrangement {arrangement} belongs to song {actual_song}, not {expected_song}"
            ),
            K::PageNotListed => write!(f, "page is not listed in any arrangement"),
            K::PageListedMoreThanOnce { count } => write!(f, "page is listed {count} times"),
            K::PageListedInOtherArrangement { listed_in } => {
                write!(f, "page is listed in another arrangement ({listed_in})")
            }
            K::AssetTypeMismatch { asset, expected } => {
                write!(f, "asset {asset} must be {expected}")
            }
            K::UnknownVoice { voice } => write!(f, "voice {voice} is not in the band palette"),
        }
    }
}

impl fmt::Display for IntegrityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.kind)
    }
}

impl std::error::Error for IntegrityError {}

/// All records of one band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandLibrary {
    pub band: Band,
    pub members: Vec<BandMember>,
    pub songs: Vec<Song>,
    pub arrangements: Vec<Arrangement>,
    pub pages: Vec<Page>,
    pub sets: Vec<Set>,
    pub shows: Vec<Show>,
    pub personal_contents: Vec<PersonalContent>,
    pub assets: Vec<Asset>,
}

struct Check<'a> {
    band: BandId,
    voices: BTreeSet<&'a VoiceId>,
    assets: BTreeMap<AssetHash, &'a Asset>,
    errors: Vec<IntegrityError>,
}

impl<'a> Check<'a> {
    fn push(&mut self, path: String, kind: IntegrityErrorKind) {
        self.errors.push(IntegrityError { path, kind });
    }

    fn band_id(&mut self, path: &str, found: BandId) {
        if found != self.band {
            self.push(
                format!("{path}.band_id"),
                IntegrityErrorKind::ForeignBand {
                    expected: self.band,
                    found,
                },
            );
        }
    }

    fn unresolved(&mut self, path: String, kind: RecordKind, id: impl fmt::Display) {
        self.push(
            path,
            IntegrityErrorKind::UnresolvedReference {
                kind,
                id: id.to_string(),
            },
        );
    }

    /// Builds an index by key and reports duplicates.
    fn index<K: Ord + Clone + fmt::Display, T>(
        &mut self,
        items: &'a [T],
        coll: &str,
        kind: RecordKind,
        key: impl Fn(&T) -> K,
    ) -> BTreeMap<K, &'a T> {
        let mut map = BTreeMap::new();
        for item in items {
            let k = key(item);
            if let std::collections::btree_map::Entry::Vacant(slot) = map.entry(k.clone()) {
                slot.insert(item);
            } else {
                self.push(
                    format!("{coll}[{k}]"),
                    IntegrityErrorKind::DuplicateId {
                        kind,
                        id: k.to_string(),
                    },
                );
            }
        }
        map
    }

    fn asset_use(&mut self, path: String, hash: &AssetHash, want_pdf: bool) {
        match self.assets.get(hash) {
            None => self.unresolved(path, RecordKind::Asset, hash),
            Some(asset) => {
                let ok = if want_pdf {
                    asset.mime == AssetMime::Pdf
                } else {
                    asset.mime.is_image()
                };
                if !ok {
                    self.push(
                        path,
                        IntegrityErrorKind::AssetTypeMismatch {
                            asset: hash.clone(),
                            expected: if want_pdf {
                                "a PDF"
                            } else {
                                "a PNG or JPEG image"
                            },
                        },
                    );
                }
            }
        }
    }

    fn document(&mut self, path: &str, doc: &PageDocument) {
        for block in &doc.blocks {
            if let crate::document::Block::Canvas { elements } = block {
                for el in elements {
                    match &el.kind {
                        ElementKind::Image { asset } => {
                            self.asset_use(format!("{path}.image"), asset, false);
                        }
                        ElementKind::PdfView(v) => {
                            self.asset_use(format!("{path}.pdf_view"), &v.asset, true);
                        }
                        ElementKind::TextBox { .. } => {}
                    }
                }
            }
        }
        for line in doc.lines() {
            for span in &line.spans {
                if let Some(voice) = &span.voice
                    && !self.voices.contains(voice)
                {
                    self.push(
                        format!("{path}.voice"),
                        IntegrityErrorKind::UnknownVoice {
                            voice: voice.clone(),
                        },
                    );
                }
            }
        }
    }
}

impl BandLibrary {
    /// Brings every page and personal-content document into the canonical span form
    /// ([`crate::document::PageDocument::canonicalize`]). Nothing else changes.
    pub fn canonicalize_documents(&mut self) {
        self.pages.iter_mut().for_each(Page::canonicalize);
        self.personal_contents
            .iter_mut()
            .for_each(PersonalContent::canonicalize);
    }

    /// Checks all cross-record rules (see the module documentation) and returns every
    /// violation.
    pub fn validate_integrity(&self) -> Result<(), Vec<IntegrityError>> {
        let mut c = Check {
            band: self.band.id,
            voices: self
                .band
                .settings
                .voice_palette
                .iter()
                .map(|v| &v.id)
                .collect(),
            assets: BTreeMap::new(),
            errors: Vec::new(),
        };
        let members = c.index(&self.members, "members", RecordKind::Member, |m| m.id);
        let songs = c.index(&self.songs, "songs", RecordKind::Song, |s| s.id);
        let arrangements = c.index(
            &self.arrangements,
            "arrangements",
            RecordKind::Arrangement,
            |a| a.id,
        );
        let pages = c.index(&self.pages, "pages", RecordKind::Page, |p| p.id);
        let sets = c.index(&self.sets, "sets", RecordKind::Set, |s| s.id);
        c.index(&self.shows, "shows", RecordKind::Show, |s| s.id);
        c.index(
            &self.personal_contents,
            "personal_contents",
            RecordKind::PersonalContent,
            |p| p.id,
        );
        c.assets = c.index(&self.assets, "assets", RecordKind::Asset, |a| {
            a.hash.clone()
        });

        for m in &self.members {
            c.band_id(&format!("members[{}]", m.id), m.band_id);
        }
        for a in &self.assets {
            c.band_id(&format!("assets[{}]", a.hash), a.band_id);
        }

        for s in &self.songs {
            let p = format!("songs[{}]", s.id);
            c.band_id(&p, s.band_id);
            match arrangements.get(&s.default_arrangement_id) {
                None => c.unresolved(
                    format!("{p}.default_arrangement_id"),
                    RecordKind::Arrangement,
                    s.default_arrangement_id,
                ),
                Some(a) if a.song_id != s.id => c.push(
                    format!("{p}.default_arrangement_id"),
                    IntegrityErrorKind::ArrangementOfOtherSong {
                        arrangement: a.id,
                        expected_song: s.id,
                        actual_song: a.song_id,
                    },
                ),
                Some(_) => {}
            }
        }

        // Where each page is listed (arrangement IDs, with repetitions).
        let mut listed: BTreeMap<PageId, Vec<ArrangementId>> = BTreeMap::new();
        for a in &self.arrangements {
            let p = format!("arrangements[{}]", a.id);
            c.band_id(&p, a.band_id);
            if !songs.contains_key(&a.song_id) {
                c.unresolved(format!("{p}.song_id"), RecordKind::Song, a.song_id);
            }
            for (i, page) in a.page_ids.iter().enumerate() {
                if !pages.contains_key(page) {
                    c.unresolved(format!("{p}.page_ids[{i}]"), RecordKind::Page, page);
                }
                listed.entry(*page).or_default().push(a.id);
            }
        }

        for page in &self.pages {
            let p = format!("pages[{}]", page.id);
            c.band_id(&p, page.band_id);
            if !arrangements.contains_key(&page.arrangement_id) {
                c.unresolved(
                    format!("{p}.arrangement_id"),
                    RecordKind::Arrangement,
                    page.arrangement_id,
                );
            }
            match listed.get(&page.id).map(Vec::as_slice) {
                None | Some([]) => c.push(p.clone(), IntegrityErrorKind::PageNotListed),
                Some([one]) if *one != page.arrangement_id => c.push(
                    p.clone(),
                    IntegrityErrorKind::PageListedInOtherArrangement { listed_in: *one },
                ),
                Some([_]) => {}
                Some(many) => c.push(
                    p.clone(),
                    IntegrityErrorKind::PageListedMoreThanOnce { count: many.len() },
                ),
            }
            c.document(&format!("{p}.document"), &page.document);
        }

        for set in &self.sets {
            let p = format!("sets[{}]", set.id);
            c.band_id(&p, set.band_id);
            for (i, e) in set.entries.iter().enumerate() {
                let ep = format!("{p}.entries[{i}]");
                if !songs.contains_key(&e.song_id) {
                    c.unresolved(format!("{ep}.song_id"), RecordKind::Song, e.song_id);
                }
                if let Some(aid) = e.arrangement_id {
                    match arrangements.get(&aid) {
                        None => c.unresolved(
                            format!("{ep}.arrangement_id"),
                            RecordKind::Arrangement,
                            aid,
                        ),
                        Some(a) if a.song_id != e.song_id => c.push(
                            format!("{ep}.arrangement_id"),
                            IntegrityErrorKind::ArrangementOfOtherSong {
                                arrangement: aid,
                                expected_song: e.song_id,
                                actual_song: a.song_id,
                            },
                        ),
                        Some(_) => {}
                    }
                }
            }
        }

        for show in &self.shows {
            let p = format!("shows[{}]", show.id);
            c.band_id(&p, show.band_id);
            for (i, slot) in show.sets.iter().enumerate() {
                if !sets.contains_key(&slot.set_id) {
                    c.unresolved(
                        format!("{p}.sets[{i}].set_id"),
                        RecordKind::Set,
                        slot.set_id,
                    );
                }
            }
        }

        for pc in &self.personal_contents {
            let p = format!("personal_contents[{}]", pc.id);
            c.band_id(&p, pc.band_id);
            if !members.contains_key(&pc.member_id) {
                c.unresolved(format!("{p}.member_id"), RecordKind::Member, pc.member_id);
            }
            if !arrangements.contains_key(&pc.arrangement_id) {
                c.unresolved(
                    format!("{p}.arrangement_id"),
                    RecordKind::Arrangement,
                    pc.arrangement_id,
                );
            }
            match &pc.body {
                PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => {
                    c.document(&format!("{p}.body"), doc);
                }
                PersonalBody::PdfView(v) => c.asset_use(format!("{p}.body"), &v.asset, true),
                PersonalBody::ChordPro(_) => {}
            }
        }

        if c.errors.is_empty() {
            Ok(())
        } else {
            Err(c.errors)
        }
    }

    /// Page-scoped personal content whose page is no longer in its arrangement (ADR-0007). Kept
    /// on purpose; shown in an "unreferenced content" view. Content whose arrangement does not
    /// exist at all is an integrity error instead and not listed here.
    #[must_use]
    pub fn unreferenced_personal_content(&self) -> Vec<&PersonalContent> {
        self.personal_contents
            .iter()
            .filter(|pc| {
                self.arrangements
                    .iter()
                    .find(|a| a.id == pc.arrangement_id)
                    .is_some_and(|a| is_unreferenced(pc, a))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::tests::{hash, pdf};
    use crate::band::{BandSettings, MemberRole};
    use crate::document::tests::line;
    use crate::document::{Block, Span};
    use crate::page::tests::{canvas_page, element, flow_page};
    use crate::personal::PersonalScope;
    use crate::personal::tests::{content, view};
    use crate::set::SetEntry;
    use crate::show::ShowSetEntry;
    use crate::test_ids::id;
    use IntegrityErrorKind as K;

    /// band 1, member 5, song 30 (default arrangement 20), arrangement 20 with pages 10 (flow)
    /// and 11 (canvas: image asset 'b', PDF view asset 'a'), set 40, show 50, personal content
    /// 100 for page 10.
    fn lib() -> BandLibrary {
        let mut p11 = canvas_page(vec![
            element(0, 0, 100, 100, ElementKind::Image { asset: hash('b') }),
            element(100, 0, 100, 100, ElementKind::PdfView(view(&[1]))),
        ]);
        p11.id = id(11);
        let png = Asset {
            hash: hash('b'),
            mime: AssetMime::Png,
            pdf_page_count: None,
            original_name: "image.png".into(),
            ..pdf(1)
        };
        let mut p10 = flow_page(vec![line("Line of song A", &[(0, "Am")])]);
        if let Block::Lyrics { lines } = &mut p10.document.blocks[0] {
            lines[0].spans[0].voice = Some("voice-2".parse().expect("voice"));
        }
        BandLibrary {
            band: Band {
                id: id(1),
                name: "Band A".into(),
                settings: BandSettings::default(),
            },
            members: vec![BandMember {
                id: id(5),
                band_id: id(1),
                display_name: "Member A".into(),
                instruments: vec![],
                role: MemberRole::Member,
                active: true,
                host_accounts: Vec::new(),
            }],
            songs: vec![Song::new(id(30), id(1), "Song A", id(20))],
            arrangements: vec![Arrangement {
                id: id(20),
                band_id: id(1),
                song_id: id(30),
                name: "Standard".into(),
                page_ids: vec![id(10), id(11)],
                key_override: None,
                bpm_override: None,
                notes: None,
            }],
            pages: vec![p10, p11],
            sets: vec![Set {
                id: id(40),
                band_id: id(1),
                name: "Set A".into(),
                entries: vec![SetEntry {
                    id: id(41),
                    song_id: id(30),
                    arrangement_id: Some(id(20)),
                    key_override: None,
                    bpm_override: None,
                    note: None,
                }],
            }],
            shows: vec![Show {
                id: id(50),
                band_id: id(1),
                name: "Show A".into(),
                date: None,
                venue: None,
                notes: None,
                sets: vec![ShowSetEntry {
                    id: id(51),
                    set_id: id(40),
                    label: Some("Set 1".into()),
                }],
            }],
            personal_contents: vec![content(100, 5, PersonalScope::Page { page_id: id(10) })],
            assets: vec![pdf(3), png],
        }
    }

    /// Second song 31 with arrangement 21 (no pages).
    fn add_song_31(l: &mut BandLibrary) {
        l.songs.push(Song::new(id(31), id(1), "Song B", id(21)));
        l.arrangements.push(Arrangement {
            id: id(21),
            song_id: id(31),
            page_ids: vec![],
            ..l.arrangements[0].clone()
        });
    }

    fn errs(l: &BandLibrary) -> Vec<IntegrityError> {
        l.validate_integrity().expect_err("integrity errors")
    }

    #[test]
    fn valid_library() {
        let l = lib();
        assert_eq!(l.validate_integrity(), Ok(()));
        assert!(l.unreferenced_personal_content().is_empty());
        // Every fixture record is also valid on its own.
        assert!(l.songs[0].validate().is_ok());
        assert!(l.pages.iter().all(|p| p.validate().is_ok()));
    }

    #[test]
    fn foreign_band_records() {
        let mut l = lib();
        l.songs[0].band_id = id(2);
        l.assets[0].band_id = id(2);
        l.personal_contents[0].band_id = id(2);
        let e = errs(&l);
        assert_eq!(e.len(), 3);
        assert!(e.iter().all(|x| matches!(
            x.kind,
            K::ForeignBand { found, .. } if found == id(2)
        )));
        assert!(
            e.iter()
                .any(|x| x.path == format!("songs[{}].band_id", id::<SongId>(30)))
        );
    }

    #[test]
    fn duplicate_ids() {
        let mut l = lib();
        l.sets.push(l.sets[0].clone());
        l.assets.push(l.assets[0].clone());
        let e = errs(&l);
        assert_eq!(e.len(), 2);
        assert!(matches!(
            &e[0].kind,
            K::DuplicateId {
                kind: RecordKind::Set,
                ..
            }
        ));
        assert!(matches!(
            &e[1].kind,
            K::DuplicateId {
                kind: RecordKind::Asset,
                ..
            }
        ));
    }

    fn unresolved_kinds(l: &BandLibrary) -> Vec<RecordKind> {
        errs(l)
            .into_iter()
            .map(|e| match e.kind {
                K::UnresolvedReference { kind, .. } => kind,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    #[test]
    fn unresolved_song_references() {
        let mut l = lib();
        l.songs[0].default_arrangement_id = id(99);
        assert_eq!(unresolved_kinds(&l), [RecordKind::Arrangement]);
        let mut l = lib();
        l.arrangements[0].song_id = id(98);
        let e = errs(&l);
        // Song 30's default arrangement and the set entry now point at an arrangement of
        // another song, too.
        assert_eq!(e.len(), 3);
        assert!(matches!(e[0].kind, K::ArrangementOfOtherSong { .. }));
        assert!(matches!(
            e[1].kind,
            K::UnresolvedReference {
                kind: RecordKind::Song,
                ..
            }
        ));
        assert!(matches!(e[2].kind, K::ArrangementOfOtherSong { .. }));
    }

    #[test]
    fn unresolved_page_references() {
        let mut l = lib();
        l.arrangements[0].page_ids.push(id(97));
        assert_eq!(unresolved_kinds(&l), [RecordKind::Page]);
        let mut l = lib();
        // Page 10 claims a missing arrangement but is listed by 20.
        l.pages[0].arrangement_id = id(96);
        let e = errs(&l);
        assert!(matches!(
            e[0].kind,
            K::UnresolvedReference {
                kind: RecordKind::Arrangement,
                ..
            }
        ));
        assert!(matches!(e[1].kind, K::PageListedInOtherArrangement { .. }));
    }

    #[test]
    fn unresolved_set_and_show_references() {
        let mut l = lib();
        l.sets[0].entries[0].song_id = id(95);
        l.sets[0].entries[0].arrangement_id = Some(id(94));
        l.shows[0].sets[0].set_id = id(93);
        assert_eq!(
            unresolved_kinds(&l),
            [RecordKind::Song, RecordKind::Arrangement, RecordKind::Set]
        );
    }

    #[test]
    fn unresolved_personal_content_references() {
        let mut l = lib();
        l.personal_contents[0].member_id = id(92);
        l.personal_contents[0].arrangement_id = id(91);
        assert_eq!(
            unresolved_kinds(&l),
            [RecordKind::Member, RecordKind::Arrangement]
        );
    }

    #[test]
    fn unresolved_assets() {
        let mut l = lib();
        l.assets.clear();
        let mut pc = content(101, 5, PersonalScope::Song);
        pc.body = PersonalBody::PdfView(view(&[1]));
        l.personal_contents.push(pc);
        assert_eq!(
            unresolved_kinds(&l),
            [RecordKind::Asset, RecordKind::Asset, RecordKind::Asset]
        );
    }

    #[test]
    fn asset_type_mismatch() {
        let mut l = lib();
        // Swap the MIME types: the image now points at a PDF and the PDF view at a PNG.
        l.assets[0].mime = AssetMime::Png;
        l.assets[1].mime = AssetMime::Pdf;
        let e = errs(&l);
        assert_eq!(e.len(), 2);
        assert!(
            e.iter()
                .all(|x| matches!(x.kind, K::AssetTypeMismatch { .. }))
        );
    }

    #[test]
    fn arrangement_of_other_song() {
        let mut l = lib();
        add_song_31(&mut l);
        assert_eq!(l.validate_integrity(), Ok(()));
        l.sets[0].entries[0].arrangement_id = Some(id(21));
        l.songs[0].default_arrangement_id = id(21);
        let e = errs(&l);
        assert_eq!(e.len(), 2);
        assert!(e.iter().all(|x| x.kind
            == K::ArrangementOfOtherSong {
                arrangement: id(21),
                expected_song: id(30),
                actual_song: id(31),
            }));
    }

    #[test]
    fn page_not_listed() {
        let mut l = lib();
        l.arrangements[0].page_ids.retain(|p| *p != id(11));
        let e = errs(&l);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, format!("pages[{}]", id::<PageId>(11)));
        assert_eq!(e[0].kind, K::PageNotListed);
    }

    #[test]
    fn page_listed_more_than_once() {
        let mut l = lib();
        add_song_31(&mut l);
        l.arrangements[1].page_ids.push(id(10));
        assert_eq!(errs(&l)[0].kind, K::PageListedMoreThanOnce { count: 2 });
        // Twice in the same arrangement counts as well.
        let mut l = lib();
        l.arrangements[0].page_ids.push(id(10));
        assert_eq!(errs(&l)[0].kind, K::PageListedMoreThanOnce { count: 2 });
    }

    #[test]
    fn page_listed_in_other_arrangement() {
        let mut l = lib();
        add_song_31(&mut l);
        l.pages[0].arrangement_id = id(21);
        let e = errs(&l);
        assert_eq!(e.len(), 1);
        assert_eq!(
            e[0].kind,
            K::PageListedInOtherArrangement { listed_in: id(20) }
        );
    }

    #[test]
    fn unknown_voice() {
        let mut l = lib();
        if let Block::Lyrics { lines } = &mut l.pages[0].document.blocks[0] {
            lines[0].spans.push(Span {
                text: " more".into(),
                voice: Some("voice-3".parse().expect("voice")),
                bold: false,
            });
        }
        let e = errs(&l);
        assert_eq!(e.len(), 1);
        assert!(matches!(&e[0].kind, K::UnknownVoice { voice } if voice.as_str() == "voice-3"));
    }

    #[test]
    fn unreferenced_personal_content_is_reported_not_an_error() {
        let mut l = lib();
        // Page 10 is deleted: removed from the arrangement and from the pages.
        l.arrangements[0].page_ids.retain(|p| *p != id(10));
        l.pages.retain(|p| p.id != id(10));
        assert_eq!(l.validate_integrity(), Ok(()));
        let unref = l.unreferenced_personal_content();
        assert_eq!(unref.len(), 1);
        assert_eq!(unref[0].id, id(100));
        // The content is still there (never deleted).
        assert_eq!(l.personal_contents.len(), 1);
    }

    #[test]
    fn error_display() {
        let mut l = lib();
        l.shows[0].sets[0].set_id = id(93);
        let msg = errs(&l)[0].to_string();
        assert!(msg.contains(".sets[0].set_id: set "), "{msg}");
        assert!(msg.ends_with("does not exist"), "{msg}");
    }
}
