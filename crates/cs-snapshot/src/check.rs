//! Shared helpers: content hash (seal/open) and document reference checks.

use std::collections::BTreeSet;

use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::band::VoiceId;
use cs_domain::document::{Block, ElementKind, PageDocument};
use cs_domain::personal::PdfView;
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::sha256_hex;
use serde::Serialize;
use serde_json::Value;

use crate::error::SnapshotError;
use crate::model::{FORMAT_VERSION, SnapshotAsset};

/// Serializes `body`, computes its content hash and returns `(id, canonical bytes with the id
/// stored under `id_key`)`. The hash covers the canonical bytes of the body alone.
pub(crate) fn seal<T: Serialize>(
    body: &T,
    id_key: &str,
) -> Result<(String, Vec<u8>), SnapshotError> {
    let mut value =
        serde_json::to_value(body).map_err(|e| SnapshotError::Malformed(e.to_string()))?;
    let id = sha256_hex(&to_canonical_bytes(&value));
    let Value::Object(map) = &mut value else {
        return Err(SnapshotError::Malformed("body is not an object".into()));
    };
    map.insert(id_key.to_owned(), Value::String(id.clone()));
    Ok((id, to_canonical_bytes(&value)))
}

/// Parses `bytes`, checks `format` and `format_version` and splits off the stored id.
pub(crate) fn open(
    bytes: &[u8],
    format: &str,
    id_key: &str,
) -> Result<(String, Value), SnapshotError> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|e| SnapshotError::Malformed(e.to_string()))?;
    let Value::Object(map) = &mut value else {
        return Err(SnapshotError::Malformed("not a JSON object".into()));
    };
    match map.get("format") {
        Some(Value::String(f)) if f == format => {}
        Some(Value::String(f)) => return Err(SnapshotError::UnknownFormat(f.clone())),
        _ => return Err(SnapshotError::Malformed("missing format".into())),
    }
    match map.get("format_version").and_then(Value::as_u64) {
        Some(v) if v == u64::from(FORMAT_VERSION) => {}
        Some(v) => return Err(SnapshotError::UnsupportedVersion(v)),
        None => return Err(SnapshotError::Malformed("missing format_version".into())),
    }
    let Some(Value::String(id)) = map.remove(id_key) else {
        return Err(SnapshotError::Malformed(format!("missing {id_key}")));
    };
    Ok((id, value))
}

/// Type and page count of an asset, for reference checks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssetInfo {
    pub mime: AssetMime,
    pub pdf_page_count: Option<u32>,
}

pub(crate) type Lookup<'a> = &'a dyn Fn(&AssetHash) -> Option<AssetInfo>;

/// Checks a PDF view against its asset and records the asset as used.
pub(crate) fn check_pdf_view(
    view: &PdfView,
    lookup: Lookup<'_>,
    used: &mut BTreeSet<AssetHash>,
) -> Result<(), SnapshotError> {
    let info =
        lookup(&view.asset).ok_or_else(|| SnapshotError::UnknownAsset(view.asset.clone()))?;
    if info.mime != AssetMime::Pdf {
        return Err(SnapshotError::AssetTypeMismatch {
            asset: view.asset.clone(),
        });
    }
    let count = info.pdf_page_count.unwrap_or(0);
    if let Some(p) = view.pdf_pages.iter().find(|p| p.get() > count) {
        return Err(SnapshotError::PdfPageOutOfRange {
            asset: view.asset.clone(),
            page: p.get(),
        });
    }
    used.insert(view.asset.clone());
    Ok(())
}

/// Checks the asset and voice references of a document and records used assets.
pub(crate) fn check_document(
    doc: &PageDocument,
    voices: &BTreeSet<&VoiceId>,
    lookup: Lookup<'_>,
    used: &mut BTreeSet<AssetHash>,
) -> Result<(), SnapshotError> {
    for block in &doc.blocks {
        let Block::Canvas { elements } = block else {
            continue;
        };
        for el in elements {
            match &el.kind {
                ElementKind::Image { asset } => {
                    let info =
                        lookup(asset).ok_or_else(|| SnapshotError::UnknownAsset(asset.clone()))?;
                    if !info.mime.is_image() {
                        return Err(SnapshotError::AssetTypeMismatch {
                            asset: asset.clone(),
                        });
                    }
                    used.insert(asset.clone());
                }
                ElementKind::PdfView(v) => check_pdf_view(v, lookup, used)?,
                ElementKind::TextBox { .. } => {}
            }
        }
    }
    for line in doc.lines() {
        for span in &line.spans {
            if let Some(v) = &span.voice
                && !voices.contains(v)
            {
                return Err(SnapshotError::UnknownVoice(v.clone()));
            }
        }
    }
    Ok(())
}

/// The snapshot form of an asset record.
pub(crate) fn snapshot_asset(a: &Asset) -> SnapshotAsset {
    SnapshotAsset {
        hash: a.hash.clone(),
        mime: a.mime,
        size_bytes: a.size_bytes,
        pdf_page_count: a.pdf_page_count,
    }
}

/// Lookup over a hash-sorted asset list.
pub(crate) fn lookup_in(assets: &[SnapshotAsset]) -> impl Fn(&AssetHash) -> Option<AssetInfo> {
    |h| {
        assets
            .binary_search_by(|a| a.hash.cmp(h))
            .ok()
            .map(|i| AssetInfo {
                mime: assets[i].mime,
                pdf_page_count: assets[i].pdf_page_count,
            })
    }
}

/// Checks a loaded asset list: strictly sorted by hash, plausible metadata, and exactly the
/// assets in `used`.
pub(crate) fn check_asset_list(
    assets: &[SnapshotAsset],
    used: &BTreeSet<AssetHash>,
) -> Result<(), SnapshotError> {
    let structure = |m: String| Err(SnapshotError::Structure(m));
    if !assets.windows(2).all(|w| w[0].hash < w[1].hash) {
        return structure("assets are not sorted by hash or not unique".into());
    }
    for a in assets {
        let pdf_ok = match a.mime {
            AssetMime::Pdf => a.pdf_page_count.is_some_and(|n| n >= 1),
            _ => a.pdf_page_count.is_none(),
        };
        if a.size_bytes == 0 || !pdf_ok {
            return structure(format!("asset {} has invalid metadata", a.hash));
        }
        if !used.contains(&a.hash) {
            return structure(format!("asset {} is not referenced", a.hash));
        }
    }
    Ok(())
}
