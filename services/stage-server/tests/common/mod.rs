//! Shared setup of the stage-server integration tests (synthetic fixture data only).

#![allow(dead_code)] // not every test file uses every helper

pub mod client;

use std::path::{Path, PathBuf};

use cs_domain::id::ShowId;
use cs_fixture_gen::{Spec, generate, write_db};
use cs_stage_server::Config;

pub struct Setup {
    pub config: Config,
    pub config_file: PathBuf,
    pub show: ShowId,
}

/// Data dir `<root>/data` with the small fixture DB and a config file `<root>/config.json`
/// (relative `data_dir`, `http.port` 0 = ephemeral, `http.web_root` = `<root>/web`, foot
/// switch off).
pub fn setup(root: &Path) -> Setup {
    let s = setup_without_db(root);
    let fixture = generate(&Spec::default()).expect("fixture");
    std::fs::create_dir_all(&s.config.data_dir).expect("data dir");
    write_db(&s.config.db_path(), &fixture).expect("fixture db");
    s
}

/// Like [`setup`] but without a stage DB (e.g. for `import`).
pub fn setup_without_db(root: &Path) -> Setup {
    let fixture = generate(&Spec::default()).expect("fixture");
    let lib = &fixture.bands[0].data.library;
    let config_file = root.join("config.json");
    std::fs::write(
        &config_file,
        format!(
            r#"{{"data_dir":"data","band_id":"{}","display_name":"Test stage","http":{{"port":0,"web_root":"web"}},"foot_switch":{{"enabled":false}}}}"#,
            lib.band.id
        ),
    )
    .expect("write config");
    let config = Config::from_file(&config_file).expect("config");
    Setup {
        config,
        config_file,
        show: lib.shows[0].id,
    }
}

/// A lyrics page of a show (first in show order, built from `lib`).
pub struct PageOfShow {
    pub song_title: String,
    pub arrangement_name: String,
    /// 1-based.
    pub number: u32,
    pub id: cs_domain::id::PageId,
}

/// The first lyrics page of `show` in show order.
pub fn first_lyrics_page(lib: &cs_domain::library::BandLibrary, show: ShowId) -> PageOfShow {
    let snap = cs_snapshot::build_snapshot(lib, show, &cs_snapshot::BuildOptions::default())
        .expect("fixture show builds");
    for e in snap.body().sets.iter().flat_map(|s| &s.entries) {
        for (i, pid) in e.page_ids.iter().enumerate() {
            if has_lyrics(snap.page(*pid).expect("page")) {
                return PageOfShow {
                    song_title: e.title.clone(),
                    arrangement_name: e.arrangement_name.clone(),
                    number: u32::try_from(i + 1).expect("number"),
                    id: *pid,
                };
            }
        }
    }
    panic!("show without lyrics pages");
}

fn has_lyrics(page: &cs_domain::page::Page) -> bool {
    page.document
        .blocks
        .iter()
        .any(|b| matches!(b, cs_domain::document::Block::Lyrics { lines } if !lines.is_empty()))
}

/// Appends a line far wider than the stage to the first lyrics block of `page` (structurally
/// valid, fails the fit check: ADR-0013).
pub fn overflow(page: &mut cs_domain::page::Page) {
    use cs_domain::document::{Block, Line, Span};
    for b in &mut page.document.blocks {
        if let Block::Lyrics { lines } = b
            && !lines.is_empty()
        {
            lines.push(Line {
                spans: vec![Span {
                    text: "W".repeat(300),
                    voice: None,
                    bold: false,
                }],
                chords: vec![],
            });
            return;
        }
    }
    panic!("page without lyrics");
}

/// Makes the first lyrics page of `show` in the stage DB overflow (a second connection; the
/// server may be running) and returns it.
pub fn make_unfit_in_db(config: &Config, show: ShowId) -> PageOfShow {
    let store = cs_store::Store::open(config.db_path()).expect("open stage DB");
    let band = config.band_id;
    let lib = store.read(|r| r.load_library(band)).expect("library");
    let target = first_lyrics_page(&lib, show);
    let mut page = lib
        .pages
        .iter()
        .find(|p| p.id == target.id)
        .expect("page")
        .clone();
    overflow(&mut page);
    store
        .write(move |w| w.upsert_page(band, &page))
        .expect("write page");
    store.close().expect("close");
    target
}
