//! Export: band data set → the file set of the layout (pure, no I/O).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use cs_domain::ValidationError;
use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;
use cs_domain::library::IntegrityError;

use crate::canonical::to_canonical_bytes;
use crate::data::{BandData, RecordKey};
use crate::layout::{
    ASSETS_FOLDER, GITATTRIBUTES, GITATTRIBUTES_FILE, GITIGNORE, GITIGNORE_FILE, MANIFEST_FILE,
};
use crate::manifest::{FORMAT_VERSION, MIN_READER_VERSION, Manifest, SUPPORTED_READER_VERSION};
use crate::record::{EncodeError, Record, conflicts_shape_ok, encode};

/// One asset file of an export: `assets/<hash>.<ext>`. The bytes come from an
/// [`AssetSource`](crate::AssetSource) when the file is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetFile {
    pub hash: AssetHash,
    /// Relative path `assets/<hash>.<ext>`.
    pub path: String,
    /// `<hash>.<ext>`.
    pub file_name: String,
    /// Expected size (from the asset record).
    pub size_bytes: u64,
}

/// The complete file set of a band repository for one data set: every text file with its
/// exact bytes, plus the asset files by reference. Only [`export`] creates it, so every path
/// in it is a layout path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFiles {
    band_id: BandId,
    files: BTreeMap<String, Vec<u8>>,
    assets: Vec<AssetFile>,
}

impl ExportFiles {
    /// The band the files belong to.
    #[must_use]
    pub fn band_id(&self) -> BandId {
        self.band_id
    }

    /// Text files (manifest, band, records, generated Git files) by relative path.
    #[must_use]
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }

    /// Asset files, ordered by hash.
    #[must_use]
    pub fn assets(&self) -> &[AssetFile] {
        &self.assets
    }

    /// Whether `path` is one of the files of this export (text or asset).
    #[must_use]
    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path) || self.assets.iter().any(|a| a.path == path)
    }

    /// The whole file set in memory, asset bytes included (read from `source` and checked
    /// against their hash and size). For tests and for building a Git tree without a working
    /// directory.
    pub fn to_file_map(
        &self,
        source: &dyn crate::AssetSource,
    ) -> Result<BTreeMap<String, Vec<u8>>, crate::WriteError> {
        let mut map = self.files.clone();
        for asset in &self.assets {
            let bytes = crate::write::read_source(source, asset)?;
            map.insert(asset.path.clone(), bytes);
        }
        Ok(map)
    }
}

/// Validation errors of one record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordErrors {
    pub key: RecordKey,
    pub errors: Vec<ValidationError>,
}

/// Why a data set cannot be exported. Nothing invalid is ever written to a band repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Records fail their own validation.
    Validation(Vec<RecordErrors>),
    /// Cross-record rules fail (references, band isolation, duplicate IDs, page listing).
    Integrity(Vec<IntegrityError>),
    /// Preserved fields for a record that is not in the library (they would be lost).
    PreservedForMissingRecord(RecordKey),
    /// A preserved field has the name of a domain field (or `schema`/`id`/`band_id`).
    PreservedFieldCollision {
        key: Option<RecordKey>,
        field: String,
    },
    /// A preserved `_conflicts` is not an array of objects.
    InvalidConflicts(RecordKey),
    /// The data set requires a newer reader than this app (read-only repository).
    NewerFormat { min_reader_version: u32 },
    /// A record did not serialize (not expected for the domain types).
    Serialize(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Validation(list) => {
                write!(f, "{} record(s) are invalid", list.len())?;
                if let Some(first) = list.first()
                    && let Some(e) = first.errors.first()
                {
                    write!(f, " (first: {}: {e})", first.key)?;
                }
                Ok(())
            }
            ExportError::Integrity(list) => {
                write!(f, "{} integrity error(s)", list.len())?;
                if let Some(e) = list.first() {
                    write!(f, " (first: {e})")?;
                }
                Ok(())
            }
            ExportError::PreservedForMissingRecord(key) => {
                write!(f, "preserved fields for {key}, which is not in the library")
            }
            ExportError::PreservedFieldCollision { key, field } => match key {
                Some(key) => write!(
                    f,
                    "preserved field {field:?} of {key} collides with a known field"
                ),
                None => write!(
                    f,
                    "preserved manifest field {field:?} collides with a known field"
                ),
            },
            ExportError::InvalidConflicts(key) => {
                write!(f, "_conflicts of {key} must be an array of objects")
            }
            ExportError::NewerFormat { min_reader_version } => write!(
                f,
                "the repository requires reader version {min_reader_version}, this app supports {SUPPORTED_READER_VERSION}: update the app"
            ),
            ExportError::Serialize(m) => write!(f, "record serialization failed: {m}"),
        }
    }
}

impl std::error::Error for ExportError {}

struct Builder<'a> {
    data: &'a BandData,
    files: BTreeMap<String, Vec<u8>>,
    used_preserved: BTreeSet<RecordKey>,
    validation: Vec<RecordErrors>,
}

impl Builder<'_> {
    fn add<R: Record>(&mut self, rec: &R) -> Result<(), ExportError> {
        let key = rec.key();
        if let Err(errors) = rec.validate_record() {
            self.validation.push(RecordErrors {
                key: key.clone(),
                errors,
            });
        }
        let preserved = self.data.preserved.get(&key);
        if let Some(fields) = preserved {
            if !conflicts_shape_ok(fields) {
                return Err(ExportError::InvalidConflicts(key));
            }
            self.used_preserved.insert(key.clone());
        }
        // Documents are written in the canonical span form (same meaning, ADR-0013).
        let canonical = rec.canonical();
        let value = encode(canonical.as_ref().unwrap_or(rec), preserved).map_err(|e| match e {
            EncodeError::Serialize(m) => ExportError::Serialize(m),
            EncodeError::Collision(field) => ExportError::PreservedFieldCollision {
                key: Some(key.clone()),
                field,
            },
        })?;
        self.files.insert(rec.path(), to_canonical_bytes(&value));
        Ok(())
    }
}

/// Turns a data set into the repository file set.
///
/// Refuses invalid data (record validation and `validate_integrity`), preserved fields that
/// would be lost or collide, and data sets that require a newer reader. The output depends
/// only on the data (not on the order of the library's vectors). Page and personal-content
/// documents are written in the canonical span form (`cs_domain::document`, ADR-0013), so
/// data sets that differ only in how lines are split into spans give the same files.
pub fn export(data: &BandData) -> Result<ExportFiles, ExportError> {
    let lib = &data.library;
    let min_reader_version = data.repo.min_reader_version.max(MIN_READER_VERSION);
    if min_reader_version > SUPPORTED_READER_VERSION {
        return Err(ExportError::NewerFormat { min_reader_version });
    }
    let mut b = Builder {
        data,
        files: BTreeMap::new(),
        used_preserved: BTreeSet::new(),
        validation: Vec::new(),
    };
    b.add(&lib.band)?;
    for r in &lib.members {
        b.add(r)?;
    }
    for r in &lib.songs {
        b.add(r)?;
    }
    for r in &lib.arrangements {
        b.add(r)?;
    }
    for r in &lib.pages {
        b.add(r)?;
    }
    for r in &lib.sets {
        b.add(r)?;
    }
    for r in &lib.shows {
        b.add(r)?;
    }
    for r in &lib.personal_contents {
        b.add(r)?;
    }
    for r in &lib.assets {
        b.add(r)?;
    }
    if !b.validation.is_empty() {
        return Err(ExportError::Validation(b.validation));
    }
    lib.validate_integrity().map_err(ExportError::Integrity)?;
    if let Some((key, _)) = data
        .preserved
        .iter()
        .find(|(k, fields)| !fields.is_empty() && !b.used_preserved.contains(*k))
    {
        return Err(ExportError::PreservedForMissingRecord(key.clone()));
    }

    let manifest = Manifest {
        band_id: lib.band.id,
        band_name: lib.band.name.clone(),
        created_by: data.repo.created_by.clone(),
        format_version: data.repo.format_version.max(FORMAT_VERSION),
        min_reader_version,
        preserved: data.repo.preserved.clone(),
    };
    let manifest_value = manifest
        .to_value()
        .map_err(|field| ExportError::PreservedFieldCollision { key: None, field })?;
    let mut files = b.files;
    files.insert(MANIFEST_FILE.into(), to_canonical_bytes(&manifest_value));
    files.insert(GITIGNORE_FILE.into(), GITIGNORE.as_bytes().to_vec());
    files.insert(GITATTRIBUTES_FILE.into(), GITATTRIBUTES.as_bytes().to_vec());

    let mut assets: Vec<AssetFile> = lib
        .assets
        .iter()
        .map(|a| AssetFile {
            hash: a.hash.clone(),
            path: format!("{ASSETS_FOLDER}/{}", a.file_name()),
            file_name: a.file_name(),
            size_bytes: a.size_bytes,
        })
        .collect();
    assets.sort_by(|a, b| a.hash.cmp(&b.hash));
    Ok(ExportFiles {
        band_id: lib.band.id,
        files,
        assets,
    })
}
