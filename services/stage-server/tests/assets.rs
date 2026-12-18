//! Asset bytes on the stage box (M2.9): `import` copies verified asset files into
//! `<data_dir>/assets/<sha256>`; `GET /api/v1/assets/{hash}` serves them verified, with the
//! MIME type from the stage DB and an immutable cache header. Synthetic fixture data only.

mod common;

use std::path::{Path, PathBuf};

use common::client::{get, http};
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_fixture_gen::{GeneratedBand, Spec, generate};
use cs_live::{Action, Phase};
use cs_stage_server::import::{EXIT_REFUSED, ImportFailure, import_repository};
use cs_stage_server::loopback::{Service, ServiceOptions};
use cs_stage_server::{StageServer, assets};
use cs_store::Store;

fn band() -> GeneratedBand {
    generate(&Spec::default())
        .expect("fixture")
        .bands
        .into_iter()
        .next()
        .expect("a band")
}

fn stored_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    files
}

/// The repository file of asset `hash`.
fn repo_asset(repo: &Path, hash: &AssetHash) -> PathBuf {
    std::fs::read_dir(repo.join("assets"))
        .expect("assets dir")
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s == hash.as_str())
        })
        .expect("asset file in the repository")
}

fn flip_last_byte(path: &Path) {
    let mut bytes = std::fs::read(path).expect("read");
    let last = bytes.last_mut().expect("non-empty");
    *last ^= 0x01;
    std::fs::write(path, bytes).expect("write");
}

#[test]
fn import_copies_verified_asset_bytes_and_skips_or_repairs_stored_ones() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup_without_db(tmp.path());
    let band = band();
    assert!(!band.assets.is_empty(), "the fixture has PDFs and images");
    let repo = tmp.path().join("repo");
    band.write_repo(&repo).expect("repo");
    let dir = s.config.asset_dir();

    let first = import_repository(&s.config, &repo).expect("import");
    assert_eq!(first.asset_files_copied, band.assets.len());
    assert_eq!(first.asset_files_present, 0);
    assert_eq!(first.asset_files_repaired, 0);
    assert_eq!(stored_files(&dir).len(), band.assets.len(), "no temp files");
    for (hash, bytes) in &band.assets {
        let stored = std::fs::read(assets::path_for(&dir, hash)).expect("stored");
        assert_eq!(&stored, bytes, "{hash}");
    }

    // Identical files are skipped.
    let second = import_repository(&s.config, &repo).expect("import again");
    assert_eq!(second.asset_files_copied, 0);
    assert_eq!(second.asset_files_present, band.assets.len());

    // A damaged stored file is replaced by the verified copy.
    let (hash, bytes) = band.assets.iter().next().expect("an asset");
    flip_last_byte(&assets::path_for(&dir, hash));
    let third = import_repository(&s.config, &repo).expect("import repairs");
    assert_eq!(third.asset_files_repaired, 1);
    assert_eq!(third.asset_files_copied, 0);
    assert_eq!(
        &std::fs::read(assets::path_for(&dir, hash)).expect("read"),
        bytes
    );
    assert!(third.to_string().contains("1 repaired"), "{third}");
}

#[test]
fn corrupt_or_missing_repository_assets_refuse_the_import() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup_without_db(tmp.path());
    let band = band();
    let hash = band.assets.keys().next().expect("an asset").clone();

    // Same size, different bytes.
    let repo = tmp.path().join("corrupt");
    band.write_repo(&repo).expect("repo");
    flip_last_byte(&repo_asset(&repo, &hash));
    let err = import_repository(&s.config, &repo).expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_REFUSED, "{err}");
    assert!(matches!(err, ImportFailure::Refused(_)));
    assert!(!s.config.db_path().exists(), "no stage DB written");
    assert!(stored_files(&s.config.asset_dir()).is_empty(), "no bytes");

    // Missing file.
    let repo = tmp.path().join("missing");
    band.write_repo(&repo).expect("repo");
    std::fs::remove_file(repo_asset(&repo, &hash)).expect("remove");
    let err = import_repository(&s.config, &repo).expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_REFUSED, "{err}");
    assert!(!s.config.db_path().exists(), "no stage DB written");
    assert!(stored_files(&s.config.asset_dir()).is_empty(), "no bytes");
}

#[test]
fn an_import_refused_by_the_live_session_writes_no_asset_bytes() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let s = common::setup(tmp.path());
    let repo = tmp.path().join("repo");
    band().write_repo(&repo).expect("repo");
    {
        let mut server = StageServer::open(s.config.clone()).expect("open");
        server.load_show(s.show).expect("load");
        let start = server.local_command(Action::NextPage);
        server.apply(&start).expect("start");
        assert_eq!(server.state().phase, Phase::Live);
        server.close().expect("close");
    }
    let err = import_repository(&s.config, &repo).expect_err("refused");
    assert_eq!(err.exit_code(), EXIT_REFUSED, "{err}");
    assert!(stored_files(&s.config.asset_dir()).is_empty());
}

/// Imported band data + a running service.
struct Rig {
    _tmp: tempfile::TempDir,
    setup: common::Setup,
    band: GeneratedBand,
    service: Option<Service>,
}

impl Rig {
    /// `extra`: runs after the import, before the server starts.
    fn new(extra: impl FnOnce(&common::Setup)) -> Rig {
        let tmp = tempfile::tempdir().expect("temp dir");
        let setup = common::setup_without_db(tmp.path());
        let band = band();
        let repo = tmp.path().join("repo");
        band.write_repo(&repo).expect("repo");
        import_repository(&setup.config, &repo).expect("import");
        extra(&setup);
        let server = StageServer::open(setup.config.clone()).expect("open");
        let service =
            Service::start(server, ServiceOptions::from_config(&setup.config)).expect("start");
        Rig {
            _tmp: tmp,
            setup,
            band,
            service: Some(service),
        }
    }

    fn port(&self) -> u16 {
        self.service.as_ref().expect("running").port()
    }

    fn dir(&self) -> PathBuf {
        self.setup.config.asset_dir()
    }

    fn mime(&self, hash: &AssetHash) -> &'static str {
        self.band
            .data
            .library
            .assets
            .iter()
            .find(|a| &a.hash == hash)
            .expect("asset record")
            .mime
            .mime_type()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(s) = self.service.take() {
            let _ = s.shutdown();
        }
    }
}

#[test]
fn asset_endpoint_serves_the_exact_bytes_with_the_stored_mime_type() {
    let rig = Rig::new(|_| {});
    let port = rig.port();
    let mut mimes = Vec::new();
    for (hash, bytes) in &rig.band.assets {
        let r = get(port, &format!("/api/v1/assets/{hash}"));
        assert_eq!(r.status, 200, "{hash}: {}", r.text());
        assert_eq!(&r.body, bytes, "{hash}: byte for byte");
        let mime = rig.mime(hash);
        mimes.push(mime);
        assert_eq!(
            r.headers.get("content-type").map(String::as_str),
            Some(mime)
        );
        assert_eq!(
            r.headers.get("content-length").map(String::as_str),
            Some(bytes.len().to_string().as_str())
        );
        assert_eq!(
            r.headers.get("cache-control").map(String::as_str),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(
            r.headers.get("x-content-type-options").map(String::as_str),
            Some("nosniff")
        );
    }
    assert!(mimes.contains(&"application/pdf"), "{mimes:?}");
    assert!(mimes.contains(&"image/png"), "{mimes:?}");
}

#[test]
fn large_assets_are_streamed_completely() {
    // 3 MiB synthetic PNG metadata + bytes (well over one 64 KiB chunk and the channel).
    let data: Vec<u8> = (0..3 * 1024 * 1024_u32)
        .map(|i| u8::try_from(i % 241).expect("byte"))
        .collect();
    let hash: AssetHash = cs_repo_format::sha256_hex(&data).parse().expect("hash");
    let rig = {
        let (data, hash) = (data.clone(), hash.clone());
        Rig::new(move |setup| {
            let src = setup.config.data_dir.join("big.png");
            std::fs::write(&src, &data).expect("src");
            let staged =
                assets::stage_copy(&setup.config.asset_dir(), &hash, data.len() as u64, &src)
                    .expect("stage");
            staged.commit().expect("commit");
            std::fs::remove_file(&src).expect("cleanup");
            let band = setup.config.band_id;
            let asset = Asset {
                hash,
                band_id: band,
                mime: AssetMime::Png,
                size_bytes: data.len() as u64,
                original_name: "big.png".into(),
                pdf_page_count: None,
            };
            let store = Store::open(setup.config.db_path()).expect("db");
            store
                .write(move |w| w.upsert_asset(band, &asset))
                .expect("asset row");
            store.close().expect("close");
        })
    };
    let r = get(rig.port(), &format!("/api/v1/assets/{hash}"));
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.body.len(), data.len());
    assert!(r.body == data, "byte for byte");
    assert_eq!(
        r.headers.get("content-type").map(String::as_str),
        Some("image/png")
    );
}

#[test]
fn asset_endpoint_status_codes_host_check_and_no_traversal() {
    let rig = Rig::new(|_| {});
    let port = rig.port();
    let (hash, _) = rig.band.assets.iter().next().expect("an asset");

    // Unknown hash, and a valid file the stage DB does not know (not served).
    assert_eq!(
        get(port, &format!("/api/v1/assets/{}", "0".repeat(64))).status,
        404
    );
    let orphan = b"orphan bytes";
    let orphan_hash: AssetHash = cs_repo_format::sha256_hex(orphan).parse().expect("hash");
    std::fs::write(assets::path_for(&rig.dir(), &orphan_hash), orphan).expect("orphan");
    assert_eq!(
        get(port, &format!("/api/v1/assets/{orphan_hash}")).status,
        404
    );

    for bad in [
        "abc".to_owned(),
        hash.as_str().to_uppercase(),
        format!("{hash}0"),
        format!("{hash}.pdf"),
        "..%2F..%2Fconfig.json".to_owned(),
        "..%5C..%5Cconfig.json".to_owned(),
        "%2e%2e".to_owned(),
    ] {
        assert_eq!(
            get(port, &format!("/api/v1/assets/{bad}")).status,
            400,
            "{bad}"
        );
    }
    // Unnormalized paths never reach a file outside the store.
    for raw in [
        "/api/v1/assets/../../config.json",
        "/api/v1/assets/../../../config.json",
        "/api/v1/assets/%2e%2e/%2e%2e/config.json",
        "/api/v1/assets/",
    ] {
        let r = get(port, raw);
        assert_ne!(r.status, 200, "{raw}");
        assert!(!r.text().contains("band_id"), "{raw}: {}", r.text());
    }

    // Host check.
    let target = format!("/api/v1/assets/{hash}");
    assert_eq!(http(port, "GET", &target, "evil.example").status, 403);
    assert_eq!(
        http(port, "GET", &target, &format!("192.168.1.5:{port}")).status,
        403
    );
    assert_eq!(
        http(port, "GET", &target, &format!("localhost:{port}")).status,
        200
    );
    // Read-only.
    assert_eq!(
        http(port, "POST", &target, &format!("127.0.0.1:{port}")).status,
        405
    );
}

#[test]
fn tampered_or_missing_stored_bytes_are_never_served() {
    let rig = Rig::new(|_| {});
    let port = rig.port();
    let mut it = rig.band.assets.iter();
    let (flipped, _) = it.next().expect("asset 1");
    let (truncated, _) = it.next().expect("asset 2");
    let (removed, _) = it.next().expect("asset 3");

    flip_last_byte(&assets::path_for(&rig.dir(), flipped));
    let r = get(port, &format!("/api/v1/assets/{flipped}"));
    assert_eq!(r.status, 500);
    assert!(r.text().contains("damaged"), "{}", r.text());

    let path = assets::path_for(&rig.dir(), truncated);
    let bytes = std::fs::read(&path).expect("read");
    std::fs::write(&path, &bytes[..bytes.len() - 1]).expect("truncate");
    assert_eq!(
        get(port, &format!("/api/v1/assets/{truncated}")).status,
        500
    );
    let mut longer = bytes.clone();
    longer.push(0);
    std::fs::write(&path, &longer).expect("extend");
    assert_eq!(
        get(port, &format!("/api/v1/assets/{truncated}")).status,
        500
    );

    // Metadata imported, bytes gone (e.g. a stage DB imported before M2.9).
    std::fs::remove_file(assets::path_for(&rig.dir(), removed)).expect("remove");
    assert_eq!(get(port, &format!("/api/v1/assets/{removed}")).status, 404);
}
