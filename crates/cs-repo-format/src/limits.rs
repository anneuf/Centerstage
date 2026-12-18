//! Size limits applied when reading a repository (and when hashing existing assets).

use cs_domain::asset::DEFAULT_PDF_LIMIT_BYTES;

/// Largest accepted record file: 1 MiB. A page or personal-content document of a song is a
/// few KiB; 1 MiB leaves two orders of magnitude of headroom while bounding memory use for a
/// hostile repository (every record is held in memory during an import).
pub const MAX_RECORD_BYTES: u64 = 1024 * 1024;

/// Largest accepted `manifest.json`: 64 KiB.
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

/// Largest accepted asset file: the domain's PDF limit (50 MiB, ADR-0007) for every asset
/// type (images and fonts have no own limit in `cs-domain`). Assets are hashed in chunks,
/// never held in memory by the importer.
pub const MAX_ASSET_BYTES: u64 = DEFAULT_PDF_LIMIT_BYTES;

/// Largest number of directory entries an import looks at before giving up (fatal): bounds
/// the work for a hostile repository. 200 000 is far above a band library (P3 sample: 500
/// songs, 2000 pages).
pub const MAX_ENTRIES: usize = 200_000;
