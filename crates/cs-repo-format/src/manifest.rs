//! `manifest.json`: format identification and the reader-version gate (ADR-0011).

use std::fmt;
use std::str::FromStr;

use cs_domain::id::BandId;
use serde_json::{Map, Value};

use crate::data::Fields;

/// `format` value of every band repository.
pub const FORMAT: &str = "cs-repo";
/// The format version this crate writes.
pub const FORMAT_VERSION: u32 = 1;
/// The `min_reader_version` this crate writes into new repositories.
pub const MIN_READER_VERSION: u32 = 1;
/// The highest `min_reader_version` this crate can read **and write**. A repository that
/// requires more is opened read-only and is never written.
pub const SUPPORTED_READER_VERSION: u32 = 1;

/// Known manifest keys (everything else is preserved verbatim).
const KNOWN_KEYS: [&str; 6] = [
    "band_id",
    "band_name",
    "created_by",
    "format",
    "format_version",
    "min_reader_version",
];

/// A parsed `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub band_id: BandId,
    /// Informational copy of the band name (authoritative: `band.json`).
    pub band_name: String,
    pub created_by: String,
    pub format_version: u32,
    pub min_reader_version: u32,
    /// Unknown top-level fields.
    pub preserved: Fields,
}

impl Manifest {
    /// Whether this app may write to the repository (`min_reader_version` ≤
    /// [`SUPPORTED_READER_VERSION`]). If not, the app shows "update the app" and syncs
    /// read-only.
    #[must_use]
    pub fn is_writable(&self) -> bool {
        self.min_reader_version <= SUPPORTED_READER_VERSION
    }

    /// The manifest JSON; `Err(field)` if a preserved field has a known name.
    pub(crate) fn to_value(&self) -> Result<Value, String> {
        let mut obj = Map::new();
        for (k, v) in &self.preserved {
            if KNOWN_KEYS.contains(&k.as_str()) {
                return Err(k.clone());
            }
            obj.insert(k.clone(), v.clone());
        }
        obj.insert("band_id".into(), Value::String(self.band_id.to_string()));
        obj.insert("band_name".into(), Value::String(self.band_name.clone()));
        obj.insert("created_by".into(), Value::String(self.created_by.clone()));
        obj.insert("format".into(), Value::String(FORMAT.into()));
        obj.insert("format_version".into(), Value::from(self.format_version));
        obj.insert(
            "min_reader_version".into(),
            Value::from(self.min_reader_version),
        );
        Ok(Value::Object(obj))
    }
}

/// Why a manifest could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// Not valid JSON or a required field is missing / has the wrong type.
    Invalid(String),
    /// `format` is not `"cs-repo"`: not a band repository.
    NotABandRepository { format: String },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Invalid(why) => write!(f, "invalid manifest.json: {why}"),
            ManifestError::NotABandRepository { format } => write!(
                f,
                "manifest.json has format {format:?}, expected {FORMAT:?}: not a band repository"
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

fn invalid(why: impl Into<String>) -> ManifestError {
    ManifestError::Invalid(why.into())
}

fn string_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, ManifestError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("{key:?} must be a string")))
}

fn version_field(obj: &Map<String, Value>, key: &str) -> Result<u32, ManifestError> {
    obj.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v >= 1)
        .ok_or_else(|| invalid(format!("{key:?} must be an integer >= 1")))
}

/// Parses `manifest.json` bytes. A BOM or invalid UTF-8 is invalid JSON.
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, ManifestError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    crate::canonical::check_no_duplicate_keys(bytes).map_err(invalid)?;
    let Value::Object(obj) = value else {
        return Err(invalid("not a JSON object"));
    };
    let format = obj
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("\"format\" must be a string"))?;
    if format != FORMAT {
        return Err(ManifestError::NotABandRepository {
            format: format.to_owned(),
        });
    }
    let band_id =
        BandId::from_str(string_field(&obj, "band_id")?).map_err(|e| invalid(e.to_string()))?;
    let format_version = version_field(&obj, "format_version")?;
    let min_reader_version = version_field(&obj, "min_reader_version")?;
    if min_reader_version > format_version {
        return Err(invalid(
            "\"min_reader_version\" is greater than \"format_version\"",
        ));
    }
    let preserved = obj
        .iter()
        .filter(|(k, _)| !KNOWN_KEYS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Ok(Manifest {
        band_id,
        band_name: string_field(&obj, "band_name")?.to_owned(),
        created_by: string_field(&obj, "created_by")?.to_owned(),
        format_version,
        min_reader_version,
        preserved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BAND: &str = "0193c3f0-0000-7000-8000-000000000001";

    fn bytes(v: &Value) -> Vec<u8> {
        serde_json::to_vec(v).expect("json")
    }

    fn base() -> Value {
        json!({
            "band_id": BAND, "band_name": "Example Band", "format": "cs-repo",
            "format_version": 1, "min_reader_version": 1, "created_by": "centerstage-mk4/0.1.0"
        })
    }

    #[test]
    fn parses_the_contract_example() {
        let m = parse_manifest(&bytes(&base())).expect("manifest");
        assert_eq!(m.band_id.to_string(), BAND);
        assert!(m.is_writable());
        assert!(m.preserved.is_empty());
        let back = m.to_value().expect("value");
        assert_eq!(back, base());
    }

    #[test]
    fn newer_reader_version_is_not_writable_and_unknown_fields_are_kept() {
        let mut v = base();
        v["format_version"] = json!(3);
        v["min_reader_version"] = json!(2);
        v["future"] = json!({"x": 1});
        let m = parse_manifest(&bytes(&v)).expect("manifest");
        assert!(!m.is_writable());
        assert_eq!(m.preserved.get("future"), Some(&json!({"x": 1})));
        assert_eq!(m.to_value().expect("value"), v);
    }

    #[test]
    fn rejects_invalid_manifests() {
        assert!(matches!(
            parse_manifest(b"not json"),
            Err(ManifestError::Invalid(_))
        ));
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend(bytes(&base()));
        assert!(matches!(
            parse_manifest(&bom),
            Err(ManifestError::Invalid(_))
        ));
        let mut v = base();
        v["format"] = json!("something-else");
        assert!(matches!(
            parse_manifest(&bytes(&v)),
            Err(ManifestError::NotABandRepository { .. })
        ));
        for (key, bad) in [
            ("band_id", json!("0193C3F0-0000-7000-8000-000000000001")),
            ("format_version", json!(0)),
            ("min_reader_version", json!("1")),
            ("min_reader_version", json!(2)),
            ("created_by", json!(null)),
        ] {
            let mut v = base();
            v[key] = bad;
            assert!(
                matches!(parse_manifest(&bytes(&v)), Err(ManifestError::Invalid(_))),
                "{key}"
            );
        }
    }
}
