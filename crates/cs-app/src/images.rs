//! Images in the desktop library (M3.6a, canvas pages): adding a PNG or JPEG file to the
//! band's assets so canvas pages can show it in an image element. The UI follows separately.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::add_image_file`] / [`Library::add_image_bytes`] | checks a PNG/JPEG and adds it to the band's assets (file + record) |
//!
//! The pixel size of a stored image is in every [`AssetSummary`] that
//! [`Library::asset_list`] and [`Library::asset`] return (read from the file header).
//!
//! # Rules
//!
//! - **Checks before anything is stored** ([`crate::image::inspect`]): PNG or JPEG signature,
//!   not empty, at most 20 MiB, readable header with the pixel size (at most 16 384 px per side
//!   and 50 megapixels), a complete PNG; no decoding. Refusals are
//!   [`LibraryError::ImageRejected`] with the reason as the error code.
//! - **Same storage rules as PDFs** ([`crate::pdfs`]): content-addressed and deduplicated per
//!   band (`alreadyPresent`, the first file name stays), the file first (atomic), then the
//!   record with its outbox row (`asset`/`upsert`) and an undo entry (`add_image`) in one
//!   transaction; the import lock is held. Undo removes the record (never the file) while
//!   nothing uses the image. Asset files are never deleted automatically.
//! - **Pixel size is not stored** in the asset record (no contract or schema change): it is
//!   read from the header of the stored file when a summary is built, so it is also there for
//!   images that came with a band repository. A missing file gives no size (`null`).

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use cs_domain::asset::{Asset, AssetHash};
use cs_domain::id::BandId;
use serde::Serialize;

use crate::assets;
use crate::edit::{EditAction, Edited};
use crate::image::{self, ImageInfo, ImageProblem, MAX_IMAGE_BYTES};
use crate::library::{Library, LibraryError};
use crate::pdfs::{AssetSummary, original_name};

/// Bytes of a stored image read first to find its pixel size (the whole file is read only if
/// the size information comes later, e.g. a JPEG behind large metadata segments).
const HEADER_READ_BYTES: u64 = 64 * 1024;

/// Result of [`Library::add_image_file`] / [`Library::add_image_bytes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageAdded {
    /// With `pixelWidth`/`pixelHeight` (always set here).
    pub asset: AssetSummary,
    /// The band already had this image (same bytes): nothing was added (`undo: null`); the
    /// record keeps its first file name.
    pub already_present: bool,
    /// The stored file was missing or damaged and was written again.
    pub file_repaired: bool,
}

impl Library {
    /// Adds the image at `path` (chosen on the Rust side, e.g. by a file dialog) to `band`'s
    /// assets; see [`Library::add_image_bytes`]. Refused from the file size before reading if
    /// it is larger than 20 MiB. The file name becomes the display name.
    pub fn add_image_file(
        &self,
        band: BandId,
        path: &Path,
    ) -> Result<Edited<ImageAdded>, LibraryError> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cannot_read =
            |e: io::Error| LibraryError::Failed(format!("cannot read {}: {e}", path.display()));
        let file = fs::File::open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                LibraryError::NotFound(format!("the file {} does not exist", path.display()))
            } else {
                cannot_read(e)
            }
        })?;
        let meta = file.metadata().map_err(cannot_read)?;
        if !meta.is_file() {
            return Err(LibraryError::InvalidArgument(format!(
                "{} is not a file",
                path.display()
            )));
        }
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(LibraryError::ImageRejected(ImageProblem::TooLarge {
                size: meta.len(),
                limit: MAX_IMAGE_BYTES,
            }));
        }
        let mut bytes = Vec::new();
        file.take(MAX_IMAGE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(cannot_read)?;
        self.add_image_bytes(band, &bytes, &name)
    }

    /// Checks `bytes` as a PNG or JPEG ([`crate::image::inspect`]) and adds it to `band`'s
    /// assets: the file to the band's asset store (atomic), then the asset record with an
    /// outbox row and an undo entry (`add_image`) in one transaction. An image the band
    /// already has is not added again (`alreadyPresent`). `file_name`: display name (a path
    /// is cut to its last part; blank → `invalid_argument`). The result carries the pixel
    /// size so the UI can place the image at its aspect ratio.
    pub fn add_image_bytes(
        &self,
        band: BandId,
        bytes: &[u8],
        file_name: &str,
    ) -> Result<Edited<ImageAdded>, LibraryError> {
        let name = original_name(file_name)?;
        let info = image::inspect(bytes).map_err(LibraryError::ImageRejected)?;
        let hash: AssetHash = cs_repo_format::sha256_hex(bytes)
            .parse()
            .map_err(|_| LibraryError::Failed("cannot hash the image".into()))?;
        let asset = Asset {
            hash,
            band_id: band,
            mime: info.mime,
            size_bytes: bytes.len() as u64,
            original_name: name,
            pdf_page_count: None,
        };
        let added = self.add_asset(band, asset, bytes, EditAction::AddImage)?;
        let mut summary = AssetSummary::from(&added.asset);
        // The bytes just checked are the file's bytes (same hash).
        summary.pixel_width = Some(info.width);
        summary.pixel_height = Some(info.height);
        Ok(Edited {
            value: ImageAdded {
                asset: summary,
                already_present: added.undo.is_none(),
                file_repaired: added.file_repaired,
            },
            undo: added.undo,
        })
    }
}

/// The pixel size of the stored image `hash` in the band asset folder `dir`, read from its
/// header (first [`HEADER_READ_BYTES`], the whole file only if needed). `None` if the file is
/// missing, has another size than the record (`expected_size`) or its header is unreadable.
/// The hash is not verified (display hint only; the renderer gets verified bytes).
#[must_use]
pub fn stored_image_size(dir: &Path, hash: &AssetHash, expected_size: u64) -> Option<ImageInfo> {
    let file = fs::File::open(assets::path_for(dir, hash)).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() != expected_size || expected_size > assets::MAX_ASSET_BYTES {
        return None;
    }
    let mut prefix = Vec::new();
    let mut reader = file.take(HEADER_READ_BYTES);
    reader.read_to_end(&mut prefix).ok()?;
    match image::dimensions(&prefix) {
        Ok(Some(info)) => return Some(info),
        Err(_) => return None,
        Ok(None) => {}
    }
    if (prefix.len() as u64) < HEADER_READ_BYTES {
        return None; // the whole file was read
    }
    let mut file = reader.into_inner();
    file.read_to_end(&mut prefix).ok()?;
    image::dimensions(&prefix).ok().flatten()
}
