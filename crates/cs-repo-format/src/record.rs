//! Record files: domain record ⇄ JSON object with `schema`, `id`, `band_id` and preserved
//! fields.

use std::str::FromStr;

use cs_domain::ValidationError;
use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, DEFAULT_PDF_LIMIT_BYTES};
use cs_domain::band::{Band, BandMember};
use cs_domain::id::BandId;
use cs_domain::library::RecordKind;
use cs_domain::page::Page;
use cs_domain::personal::PersonalContent;
use cs_domain::set::Set;
use cs_domain::show::Show;
use cs_domain::song::Song;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::canonical::equivalent;
use crate::data::{CONFLICTS_FIELD, Fields, RecordKey};
use crate::import::IssueKind;
use crate::layout::{BAND_FILE, schema_name};

/// A domain record type stored as one file.
pub(crate) trait Record: Serialize + DeserializeOwned {
    const KIND: RecordKind;
    fn key(&self) -> RecordKey;
    /// The `id` written to the file (and the file stem).
    fn file_id(&self) -> String;
    fn record_band(&self) -> BandId;
    /// Folder ID for nested records (pages: arrangement, personal content: member).
    fn parent_id(&self) -> Option<String> {
        None
    }
    /// Relative path in the layout.
    fn path(&self) -> String;
    fn validate_record(&self) -> Result<(), Vec<ValidationError>>;
    /// Removes from a record file's JSON what the writer leaves out because it equals the
    /// default, before the lossless check (so such a value is not reported as lost).
    fn drop_written_defaults(_file: &mut Value) {}
    /// The record in the form the writer stores, if that differs from `self`: documents in the
    /// canonical span form (`cs_domain::document`, ADR-0013). Same meaning; `None` = already
    /// canonical (or a record type without documents). Applied by [`crate::export`] only: the
    /// importer's lossless check compares a file with the record as read, so a non-canonical
    /// file is not reported as [`IssueKind::WouldLoseData`].
    fn canonical(&self) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

macro_rules! flat_record {
    ($ty:ty, $kind:ident, $folder:literal) => {
        impl Record for $ty {
            const KIND: RecordKind = RecordKind::$kind;
            fn key(&self) -> RecordKey {
                RecordKey::$kind(self.id)
            }
            fn file_id(&self) -> String {
                self.id.to_string()
            }
            fn record_band(&self) -> BandId {
                self.band_id
            }
            fn path(&self) -> String {
                format!(concat!($folder, "/{}.json"), self.id)
            }
            fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
                self.validate()
            }
        }
    };
}

impl Record for BandMember {
    const KIND: RecordKind = RecordKind::Member;
    fn key(&self) -> RecordKey {
        RecordKey::Member(self.id)
    }
    fn file_id(&self) -> String {
        self.id.to_string()
    }
    fn record_band(&self) -> BandId {
        self.band_id
    }
    fn path(&self) -> String {
        format!("members/{}.json", self.id)
    }
    fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
        self.validate()
    }
    /// `host_accounts` (ADR-0019 §3.4, an additive `cs-repo v1` field) is written only when
    /// not empty; an explicit `[]` means the same and is not data loss.
    fn drop_written_defaults(file: &mut Value) {
        if let Some(obj) = file.as_object_mut()
            && obj
                .get("host_accounts")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
        {
            obj.remove("host_accounts");
        }
    }
}
flat_record!(Song, Song, "songs");
flat_record!(Arrangement, Arrangement, "arrangements");
flat_record!(Set, Set, "sets");
flat_record!(Show, Show, "shows");

impl Record for Band {
    const KIND: RecordKind = RecordKind::Band;
    fn key(&self) -> RecordKey {
        RecordKey::Band
    }
    fn file_id(&self) -> String {
        self.id.to_string()
    }
    fn record_band(&self) -> BandId {
        self.id
    }
    fn path(&self) -> String {
        BAND_FILE.to_owned()
    }
    fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
        self.validate()
    }
    /// `settings.key_notation` (ADR-0018) is written only when it is not `"english"`; an
    /// explicit `"english"` (e.g. edited by hand) means the same and is not data loss.
    fn drop_written_defaults(file: &mut Value) {
        if let Some(settings) = file.get_mut("settings").and_then(Value::as_object_mut)
            && settings.get("key_notation").and_then(Value::as_str) == Some("english")
        {
            settings.remove("key_notation");
        }
    }
}

impl Record for Page {
    const KIND: RecordKind = RecordKind::Page;
    fn key(&self) -> RecordKey {
        RecordKey::Page(self.id)
    }
    fn file_id(&self) -> String {
        self.id.to_string()
    }
    fn record_band(&self) -> BandId {
        self.band_id
    }
    fn parent_id(&self) -> Option<String> {
        Some(self.arrangement_id.to_string())
    }
    fn path(&self) -> String {
        format!("pages/{}/{}.json", self.arrangement_id, self.id)
    }
    fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
        self.validate()
    }
    fn canonical(&self) -> Option<Self> {
        (!self.document.is_canonical()).then(|| {
            let mut page = self.clone();
            page.canonicalize();
            page
        })
    }
}

impl Record for PersonalContent {
    const KIND: RecordKind = RecordKind::PersonalContent;
    fn key(&self) -> RecordKey {
        RecordKey::PersonalContent(self.id)
    }
    fn file_id(&self) -> String {
        self.id.to_string()
    }
    fn record_band(&self) -> BandId {
        self.band_id
    }
    fn parent_id(&self) -> Option<String> {
        Some(self.member_id.to_string())
    }
    fn path(&self) -> String {
        format!("personal-content/{}/{}.json", self.member_id, self.id)
    }
    fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
        self.validate()
    }
    fn canonical(&self) -> Option<Self> {
        (!self.is_canonical()).then(|| {
            let mut content = self.clone();
            content.canonicalize();
            content
        })
    }
}

impl Record for Asset {
    const KIND: RecordKind = RecordKind::Asset;
    fn key(&self) -> RecordKey {
        RecordKey::Asset(self.hash.clone())
    }
    fn file_id(&self) -> String {
        self.hash.to_string()
    }
    fn record_band(&self) -> BandId {
        self.band_id
    }
    fn path(&self) -> String {
        format!("asset-meta/{}.json", self.hash)
    }
    fn validate_record(&self) -> Result<(), Vec<ValidationError>> {
        self.validate(DEFAULT_PDF_LIMIT_BYTES)
    }
}

/// Checks the shape of a preserved `_conflicts` field: an array of objects (entries are kept
/// verbatim, whatever they contain).
pub(crate) fn conflicts_shape_ok(fields: &Fields) -> bool {
    match fields.get(CONFLICTS_FIELD) {
        None => true,
        Some(Value::Array(items)) => items.iter().all(Value::is_object),
        Some(_) => false,
    }
}

/// Why a record could not be encoded.
#[derive(Debug)]
pub(crate) enum EncodeError {
    Serialize(String),
    Collision(String),
}

/// The JSON object of a record file: the serialized domain record plus `schema`, `id` and
/// `band_id` (added where the domain type has no such field) and the preserved fields.
pub(crate) fn encode<R: Record>(rec: &R, preserved: Option<&Fields>) -> Result<Value, EncodeError> {
    let value = serde_json::to_value(rec).map_err(|e| EncodeError::Serialize(e.to_string()))?;
    let Value::Object(mut obj) = value else {
        return Err(EncodeError::Serialize(
            "record does not serialize to an object".into(),
        ));
    };
    if obj.contains_key("schema") {
        return Err(EncodeError::Collision("schema".into()));
    }
    obj.insert("schema".into(), Value::String(schema_name(R::KIND).into()));
    obj.entry("id")
        .or_insert_with(|| Value::String(rec.file_id()));
    obj.entry("band_id")
        .or_insert_with(|| Value::String(rec.record_band().to_string()));
    if let Some(fields) = preserved {
        for (k, v) in fields {
            if obj.contains_key(k) {
                return Err(EncodeError::Collision(k.clone()));
            }
            obj.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(obj))
}

/// A successfully decoded record.
pub(crate) struct Decoded<R> {
    pub(crate) rec: R,
    pub(crate) preserved: Fields,
    /// Rewriting the record would drop or change data (e.g. an unknown nested field written
    /// by a newer app): the record is usable, but the repository must not be written.
    pub(crate) lossy: bool,
}

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

/// Decodes a record file. `file_id` / `parent` come from the path; `band` from the manifest.
pub(crate) fn decode<R: Record>(
    bytes: &[u8],
    file_id: &str,
    parent: Option<&str>,
    band: BandId,
) -> Result<Decoded<R>, IssueKind> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(IssueKind::InvalidJson(
            "starts with a byte order mark".into(),
        ));
    }
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| IssueKind::InvalidJson(e.to_string()))?;
    crate::canonical::check_no_duplicate_keys(bytes).map_err(IssueKind::InvalidJson)?;
    let Value::Object(obj) = &value else {
        return Err(IssueKind::InvalidRecord("not a JSON object".into()));
    };
    let expected_schema = schema_name(R::KIND);
    match str_field(obj, "schema") {
        Some(s) if s == expected_schema => {}
        Some(s) if s.split('/').next() == expected_schema.split('/').next() => {
            return Err(IssueKind::UnsupportedSchema {
                found: s.to_owned(),
                expected: expected_schema,
            });
        }
        _ => {
            return Err(IssueKind::InvalidRecord(format!(
                "\"schema\" must be {expected_schema:?}"
            )));
        }
    }
    match str_field(obj, "id") {
        Some(id) if id == file_id => {}
        found => {
            return Err(IssueKind::IdMismatch {
                file: file_id.to_owned(),
                record: found.unwrap_or_default().to_owned(),
            });
        }
    }
    let record_band = str_field(obj, "band_id")
        .and_then(|s| BandId::from_str(s).ok())
        .ok_or_else(|| IssueKind::InvalidRecord("\"band_id\" must be a band ID".into()))?;
    if record_band != band {
        return Err(IssueKind::WrongBand {
            expected: band,
            found: record_band,
        });
    }
    let rec: R = serde_json::from_value(value.clone())
        .map_err(|e| IssueKind::InvalidRecord(e.to_string()))?;
    if rec.file_id() != file_id {
        return Err(IssueKind::IdMismatch {
            file: file_id.to_owned(),
            record: rec.file_id(),
        });
    }
    if let (Some(folder), Some(field)) = (parent, rec.parent_id())
        && folder != field
    {
        return Err(IssueKind::FolderMismatch {
            folder: folder.to_owned(),
            record: field,
        });
    }
    let known = encode(&rec, None).map_err(|e| match e {
        EncodeError::Serialize(m) | EncodeError::Collision(m) => IssueKind::InvalidRecord(m),
    })?;
    // Written defaults (e.g. an explicit empty `host_accounts`) are domain fields, never
    // preserved ones.
    let mut file = value.clone();
    R::drop_written_defaults(&mut file);
    let preserved: Fields = file
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| known.get(k.as_str()).is_none())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if !conflicts_shape_ok(&preserved) {
        return Err(IssueKind::InvalidRecord(format!(
            "{CONFLICTS_FIELD:?} must be an array of objects"
        )));
    }
    rec.validate_record().map_err(IssueKind::Validation)?;
    let rebuilt = encode(&rec, Some(&preserved)).map_err(|e| match e {
        EncodeError::Serialize(m) | EncodeError::Collision(m) => IssueKind::InvalidRecord(m),
    })?;
    let lossy = !equivalent(&file, &rebuilt);
    Ok(Decoded {
        rec,
        preserved,
        lossy,
    })
}
