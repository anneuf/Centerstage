//! Schema-vs-serde guard: records serialized by the Rust domain types must validate against the
//! exported JSON Schemas, and documents that serde rejects (invalid IDs, colours, rotations,
//! unknown tags, ...) must be rejected by the schemas too. Synthetic data only.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::band::{Band, BandMember, BandSettings, Locale, MemberRole, Rgb, Voice};
use cs_domain::document::{Block, CanvasElement, Chord, ElementKind, Line, PageDocument, Span};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::personal::{
    PdfFit, PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation,
};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowSetEntry};
use cs_domain::song::{Bpm, Song, TimeSignature};
use cs_schema_export::{ROOT_TYPES, root_type};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

// ---------------------------------------------------------------- helpers

/// A synthetic ID string `0193c3f0-0000-7000-8000-<n as 12 hex digits>`.
fn sid(n: u64) -> String {
    format!("0193c3f0-0000-7000-8000-{n:012x}")
}

/// Any typed ID from a small number.
fn id<T: std::str::FromStr>(n: u64) -> T
where
    T::Err: std::fmt::Debug,
{
    sid(n).parse().expect("synthetic id")
}

fn hash(c: char) -> AssetHash {
    std::iter::repeat_n(c, 64)
        .collect::<String>()
        .parse()
        .expect("synthetic hash")
}

fn validator(schema: &Value) -> jsonschema::Validator {
    jsonschema::options()
        .should_validate_formats(true)
        .build(schema)
        .expect("schema compiles")
}

fn root_validator(name: &str) -> jsonschema::Validator {
    validator(&root_type(name).expect("root type").schema())
}

fn type_validator<T: JsonSchema>() -> jsonschema::Validator {
    let schema = SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>();
    validator(&schema.to_value())
}

fn errors(v: &jsonschema::Validator, doc: &Value) -> Vec<String> {
    v.iter_errors(doc)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect()
}

/// Serializes `record`, validates it against the `name` schema and checks the serde round trip.
fn assert_valid<T>(name: &str, record: &T)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let doc = serde_json::to_value(record).expect("serialize");
    let errs = errors(&root_validator(name), &doc);
    assert!(
        errs.is_empty(),
        "{name} rejected by its schema: {errs:#?}\n{doc:#}"
    );
    let back: T = serde_json::from_value(doc).expect("round trip");
    assert_eq!(&back, record, "{name} round trip");
}

/// `doc` must be rejected by the `name` schema **and** by serde (`T`).
fn assert_rejected<T: DeserializeOwned + std::fmt::Debug>(name: &str, what: &str, doc: &Value) {
    assert!(
        !root_validator(name).is_valid(doc),
        "{name} schema accepted {what}: {doc:#}"
    );
    assert!(
        serde_json::from_value::<T>(doc.clone()).is_err(),
        "serde accepted {what} (test premise wrong)"
    );
}

// ---------------------------------------------------------------- synthetic records

fn band(locale: Locale) -> Band {
    let mut settings = BandSettings {
        locale,
        ..BandSettings::default()
    };
    settings.voice_palette.push(Voice {
        id: "lead-2".parse().expect("voice id"),
        name: "Lead 2".to_owned(),
        color: "#a0b1c2".parse().expect("lowercase colour input"),
    });
    Band {
        id: id(1),
        name: "Synthetic Band".to_owned(),
        settings,
    }
}

fn member(n: u64, role: MemberRole, active: bool) -> BandMember {
    BandMember {
        id: id(100 + n),
        band_id: id(1),
        display_name: format!("Member {n}"),
        instruments: vec!["Bass".to_owned(), "Vocals".to_owned()],
        role,
        active,
        host_accounts: Vec::new(),
    }
}

fn full_song() -> Song {
    let mut song = Song::new(id(200), id(1), "Synthetic Song", id(300));
    song.artist = Some("Nobody".to_owned());
    song.duration_s = Some(245);
    // German legacy notation: "Hm" = B minor.
    song.key = Some(MusicalKey::parse("Hm", KeyNotation::German).expect("key"));
    song.bpm = Some("92.25".parse::<Bpm>().expect("bpm"));
    song.time_signature = Some("7/8".parse::<TimeSignature>().expect("time signature"));
    song.tags = vec!["Rock".to_owned(), "Ballad".to_owned()];
    song.notes = Some(String::new());
    song.extra = BTreeMap::from([("capo".to_owned(), "2".to_owned())]);
    song
}

fn arrangement() -> Arrangement {
    Arrangement {
        id: id(300),
        band_id: id(1),
        song_id: id(200),
        name: "Standard".to_owned(),
        page_ids: vec![id(400), id(401)],
        // German "B" = B flat; stored canonically as "Bb".
        key_override: Some(MusicalKey::parse("B", KeyNotation::German).expect("key")),
        bpm_override: Some("128".parse().expect("bpm")),
        notes: None,
    }
}

fn line() -> Line {
    Line {
        spans: vec![
            Span {
                text: "Hello ".to_owned(),
                voice: None,
                bold: false,
            },
            Span {
                text: "wörld ♪".to_owned(),
                voice: Some("voice-2".parse().expect("voice")),
                bold: true,
            },
        ],
        chords: vec![
            Chord {
                at: 0,
                symbol: "Am7".to_owned(),
            },
            Chord {
                at: 6,
                symbol: "G/B".to_owned(),
            },
        ],
    }
}

fn pdf_view(rotation: Rotation, fit: PdfFit) -> PdfView {
    PdfView {
        asset: hash('a'),
        pdf_pages: vec![NonZeroU32::MIN, NonZeroU32::new(3).expect("non-zero")],
        rotation,
        fit,
        zoom_percent: 100,
    }
}

fn flow_page() -> Page {
    Page {
        id: id(400),
        band_id: id(1),
        arrangement_id: id(300),
        layout: Layout::Flow,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document: PageDocument::new(vec![Block::Lyrics {
            lines: vec![line(), Line::default()],
        }]),
    }
}

fn canvas_document() -> PageDocument {
    let el = |z, kind| CanvasElement {
        x: 10,
        y: 20,
        w: 300,
        h: 200,
        z,
        kind,
    };
    PageDocument::new(vec![Block::Canvas {
        elements: vec![
            el(
                -1,
                ElementKind::TextBox {
                    lines: vec![line()],
                },
            ),
            el(0, ElementKind::Image { asset: hash('b') }),
            el(
                1,
                ElementKind::PdfView(pdf_view(Rotation::R90, PdfFit::Page)),
            ),
            el(
                2,
                ElementKind::PdfView(pdf_view(Rotation::R270, PdfFit::Width)),
            ),
        ],
    }])
}

fn canvas_page() -> Page {
    Page {
        id: id(401),
        band_id: id(1),
        arrangement_id: id(300),
        layout: Layout::Canvas,
        design: CanvasSize {
            width: 1920,
            height: 1080,
        },
        style: PageStyle {
            background: Rgb::new(0x12, 0x34, 0x56),
            font_family: "Arimo".to_owned(),
            font_size_px: 36,
            line_height_px: Some(44),
        },
        document: canvas_document(),
    }
}

fn set() -> Set {
    let entry = |n: u64, arrangement_id, key_override, bpm_override, note| SetEntry {
        id: id(600 + n),
        song_id: id(200),
        arrangement_id,
        key_override,
        bpm_override,
        note,
    };
    Set {
        id: id(500),
        band_id: id(1),
        name: "Main set".to_owned(),
        entries: vec![
            entry(0, None, None, None, None),
            // The same song again, with overrides.
            entry(
                1,
                Some(id(300)),
                Some(MusicalKey::parse("F#m", KeyNotation::English).expect("key")),
                Some("140.5".parse().expect("bpm")),
                Some("slower ending".to_owned()),
            ),
        ],
    }
}

fn show() -> Show {
    Show {
        id: id(700),
        band_id: id(1),
        name: "Synthetic Show".to_owned(),
        date: Some("2024-02-29".parse().expect("leap day")),
        venue: Some("Hall".to_owned()),
        notes: None,
        sets: vec![
            ShowSetEntry {
                id: id(800),
                set_id: id(500),
                label: Some("Set 1".to_owned()),
            },
            ShowSetEntry {
                id: id(801),
                set_id: id(500),
                label: None,
            },
        ],
    }
}

fn personal(n: u64, scope: PersonalScope, body: PersonalBody) -> PersonalContent {
    PersonalContent {
        id: id(900 + n),
        band_id: id(1),
        member_id: id(101),
        arrangement_id: id(300),
        scope,
        body,
    }
}

fn personal_contents() -> Vec<PersonalContent> {
    let page = PersonalScope::Page { page_id: id(400) };
    let song = PersonalScope::Song;
    let flow = PageDocument::new(vec![Block::Lyrics {
        lines: vec![line()],
    }]);
    vec![
        personal(0, page, PersonalBody::RichText(flow.clone())),
        personal(1, song, PersonalBody::RichText(flow)),
        personal(
            2,
            page,
            PersonalBody::ChordPro("{title: X}\n[C]la".to_owned()),
        ),
        personal(3, song, PersonalBody::ChordPro("[G]la".to_owned())),
        personal(4, page, PersonalBody::Canvas(canvas_document())),
        personal(5, song, PersonalBody::Canvas(canvas_document())),
        personal(
            6,
            page,
            PersonalBody::PdfView(pdf_view(Rotation::R0, PdfFit::Width)),
        ),
        personal(
            7,
            song,
            PersonalBody::PdfView(pdf_view(Rotation::R180, PdfFit::Page)),
        ),
    ]
}

fn assets() -> Vec<Asset> {
    let asset = |c, mime, pdf_page_count| Asset {
        hash: hash(c),
        band_id: id(1),
        mime,
        size_bytes: 1234,
        original_name: "file".to_owned(),
        pdf_page_count,
    };
    vec![
        asset('a', AssetMime::Pdf, Some(3)),
        asset('b', AssetMime::Png, None),
        asset('c', AssetMime::Jpeg, None),
        asset('d', AssetMime::Woff2, None),
    ]
}

// ---------------------------------------------------------------- valid records

#[test]
fn synthetic_records_are_domain_valid() {
    // Premise of the schema tests: the fixtures are realistic, i.e. pass domain validation.
    band(Locale::De).validate().expect("band");
    member(1, MemberRole::Admin, true)
        .validate()
        .expect("member");
    full_song().validate().expect("song");
    arrangement().validate().expect("arrangement");
    flow_page().validate().expect("flow page");
    canvas_page().validate().expect("canvas page");
    set().validate().expect("set");
    show().validate().expect("show");
    for p in personal_contents() {
        p.validate().expect("personal content");
    }
    for a in assets() {
        a.validate(cs_domain::asset::DEFAULT_PDF_LIMIT_BYTES)
            .expect("asset");
    }
}

#[test]
fn bands_validate() {
    for locale in Locale::ALL {
        assert_valid("band", &band(locale));
    }
    for notation in KeyNotation::ALL {
        let mut b = band(Locale::De);
        b.settings.key_notation = notation;
        assert_valid("band", &b);
    }
}

#[test]
fn unknown_key_notation_is_rejected() {
    let mut doc = serde_json::to_value(band(Locale::En)).expect("serialize");
    doc["settings"]["key_notation"] = json!("solfege");
    assert_rejected::<Band>("band", "key notation solfege", &doc);
}

#[test]
fn members_validate() {
    assert_valid("member", &member(1, MemberRole::Admin, true));
    assert_valid("member", &member(2, MemberRole::Editor, true));
    assert_valid("member", &member(3, MemberRole::Member, false));
}

#[test]
fn songs_validate() {
    assert_valid("song", &full_song());
    // Only required fields; unknown metadata serialized as null.
    assert_valid("song", &Song::new(id(201), id(1), "Bare", id(301)));
}

#[test]
fn arrangements_validate() {
    assert_valid("arrangement", &arrangement());
}

#[test]
fn pages_validate() {
    assert_valid("page", &flow_page());
    assert_valid("page", &canvas_page());
}

#[test]
fn sets_and_shows_validate() {
    assert_valid("set", &set());
    assert_valid("show", &show());
    let mut no_date = show();
    no_date.date = None;
    assert_valid("show", &no_date);
}

#[test]
fn personal_content_validates_for_every_scope_and_body() {
    for p in personal_contents() {
        assert_valid("personal-content", &p);
    }
}

#[test]
fn assets_validate_for_every_mime_type() {
    for a in assets() {
        assert_valid("asset", &a);
    }
}

#[test]
fn every_root_type_is_covered_by_a_test() {
    let covered = [
        "band",
        "member",
        "song",
        "arrangement",
        "page",
        "set",
        "show",
        "personal-content",
        "asset",
    ];
    let names: Vec<&str> = ROOT_TYPES.iter().map(|t| t.name).collect();
    assert_eq!(
        names, covered,
        "a new root type needs fixtures in this file"
    );
}

#[test]
fn optional_fields_may_be_omitted() {
    // serde treats a missing `Option` field as `None`; the schema must not require it.
    let doc = json!({
        "id": sid(202),
        "band_id": sid(1),
        "title": "Omitted",
        "tags": [],
        "default_arrangement_id": sid(300),
        "extra": {}
    });
    assert!(root_validator("song").is_valid(&doc));
    assert!(serde_json::from_value::<Song>(doc).is_ok());
}

// ---------------------------------------------------------------- value types, exhaustively

#[test]
fn every_bpm_value_serializes_schema_valid() {
    let v = type_validator::<Bpm>();
    for h in Bpm::MIN_HUNDREDTHS..=Bpm::MAX_HUNDREDTHS {
        let bpm = Bpm::from_hundredths(h).expect("in range");
        let doc = serde_json::to_value(bpm).expect("serialize");
        assert!(v.is_valid(&doc), "{bpm} serialized as {doc} is rejected");
    }
    for bad in [
        json!(19.99),
        json!(400.01),
        json!(92.255),
        json!("120"),
        json!(-120),
    ] {
        assert!(!v.is_valid(&bad), "schema accepted bpm {bad}");
        assert!(serde_json::from_value::<Bpm>(bad).is_err());
    }
}

#[test]
fn rotation_schema_matches_serde() {
    let v = type_validator::<Rotation>();
    for d in 0..=360u16 {
        let doc = json!(d);
        let serde_ok = serde_json::from_value::<Rotation>(doc.clone()).is_ok();
        assert_eq!(v.is_valid(&doc), serde_ok, "rotation {d}");
    }
}

#[test]
fn string_value_schemas_match_serde() {
    fn agree<T: JsonSchema + DeserializeOwned>(inputs: &[&str]) {
        let v = type_validator::<T>();
        for s in inputs {
            let doc = json!(s);
            let serde_ok = serde_json::from_value::<T>(doc.clone()).is_ok();
            assert_eq!(
                v.is_valid(&doc),
                serde_ok,
                "{} {s:?}: schema and serde disagree",
                T::schema_name()
            );
        }
    }
    agree::<cs_domain::id::SongId>(&[
        &sid(1),
        "0193C3F0-0000-7000-8000-000000000001",
        "{0193c3f0-0000-7000-8000-000000000001}",
        "0193c3f000007000800000000000001",
        "",
    ]);
    agree::<Rgb>(&[
        "#FF8800", "#ff8800", "#FF880", "FF8800", "#GG0000", "#FF88001",
    ]);
    agree::<cs_domain::band::VoiceId>(&[
        "voice-1",
        "a",
        "Voice-1",
        "voice_1",
        "",
        &"a".repeat(32),
        &"a".repeat(33),
    ]);
    agree::<AssetHash>(&[&"0".repeat(64), &"A".repeat(64), &"0".repeat(63), "xyz"]);
    agree::<TimeSignature>(&[
        "4/4", "7/8", "32/32", "1/1", "33/4", "4/5", "04/4", "0/4", "4/ 4", "4/64", "12/16",
    ]);
    agree::<cs_domain::key::Note>(&["C", "F#", "Bb", "F♯", "B♭", "H", "c", "C##", "Cm", "", "E#"]);
    agree::<cs_domain::show::ShowDate>(&[
        "2026-11-29",
        "2024-02-29",
        "2026-02-29",
        "2026-13-01",
        "2026-1-01",
        "20261129",
    ]);
}

// ---------------------------------------------------------------- invalid documents

fn song_doc() -> Value {
    serde_json::to_value(full_song()).expect("serialize")
}

#[test]
fn uppercase_id_is_rejected() {
    let mut doc = song_doc();
    doc["id"] = json!("0193C3F0-0000-7000-8000-0000000000C8");
    assert_rejected::<Song>("song", "an uppercase id", &doc);
}

#[test]
fn bad_colour_is_rejected() {
    let mut doc = serde_json::to_value(band(Locale::En)).expect("serialize");
    doc["settings"]["voice_palette"][0]["color"] = json!("#GG0000");
    assert_rejected::<Band>("band", "colour #GG0000", &doc);
    doc["settings"]["voice_palette"][0]["color"] = json!("red");
    assert_rejected::<Band>("band", "colour red", &doc);
}

#[test]
fn rotation_45_is_rejected() {
    let mut doc = serde_json::to_value(canvas_page()).expect("serialize");
    let kind = &mut doc["document"]["blocks"][0]["elements"][2]["kind"];
    assert_eq!(kind["type"], "pdf_view");
    kind["rotation"] = json!(45);
    assert_rejected::<Page>("page", "rotation 45", &doc);
}

#[test]
fn unknown_enum_tags_are_rejected() {
    let mut doc = serde_json::to_value(flow_page()).expect("serialize");
    doc["document"]["blocks"][0]["type"] = json!("video");
    assert_rejected::<Page>("page", "block type video", &doc);

    let mut doc = serde_json::to_value(canvas_page()).expect("serialize");
    doc["document"]["blocks"][0]["elements"][0]["kind"]["type"] = json!("html");
    assert_rejected::<Page>("page", "element type html", &doc);

    let mut doc = serde_json::to_value(flow_page()).expect("serialize");
    doc["layout"] = json!("grid");
    assert_rejected::<Page>("page", "layout grid", &doc);

    let mut doc = serde_json::to_value(&personal_contents()[0]).expect("serialize");
    doc["scope"] = json!({"type": "show"});
    assert_rejected::<PersonalContent>("personal-content", "scope show", &doc);

    let mut doc = serde_json::to_value(&personal_contents()[2]).expect("serialize");
    doc["body"]["type"] = json!("html");
    assert_rejected::<PersonalContent>("personal-content", "body type html", &doc);

    let mut doc = serde_json::to_value(&assets()[0]).expect("serialize");
    doc["mime"] = json!("image/gif");
    assert_rejected::<Asset>("asset", "mime image/gif", &doc);

    let mut doc = serde_json::to_value(member(1, MemberRole::Admin, true)).expect("serialize");
    doc["role"] = json!("owner");
    assert_rejected::<BandMember>("member", "role owner", &doc);
}

#[test]
fn other_invalid_values_are_rejected() {
    let mut doc = song_doc();
    doc["bpm"] = json!(92.255);
    assert_rejected::<Song>("song", "bpm with three decimals", &doc);

    let mut doc = song_doc();
    doc["time_signature"] = json!("4/5");
    assert_rejected::<Song>("song", "time signature 4/5", &doc);

    let mut doc = song_doc();
    doc["key"] = json!({"tonic": "H", "mode": "minor"});
    assert_rejected::<Song>("song", "German H stored as tonic", &doc);

    let mut doc = song_doc();
    doc.as_object_mut().expect("object").remove("title");
    assert_rejected::<Song>("song", "a missing title", &doc);

    let mut doc = serde_json::to_value(show()).expect("serialize");
    doc["date"] = json!("2026-13-01");
    assert_rejected::<Show>("show", "date 2026-13-01", &doc);

    let mut doc = serde_json::to_value(canvas_page()).expect("serialize");
    doc["document"]["blocks"][0]["elements"][2]["kind"]["pdf_pages"] = json!([0]);
    assert_rejected::<Page>("page", "PDF page 0", &doc);
}
