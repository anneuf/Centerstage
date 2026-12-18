//! Hand-written [`JsonSchema`] impls for the value types whose serde representation is
//! hand-written (feature `json-schema`, M1.3).
//!
//! Each schema describes exactly what the type's `Serialize` produces and its `Deserialize`
//! accepts. Where serde accepts more than it produces (e.g. `Rgb` accepts lowercase hex but
//! prints uppercase), the schema describes the accepted set, so every serialized value is valid
//! and every valid value deserializes. Rules that a regular expression cannot express exactly
//! (e.g. the day must exist in the month for [`ShowDate`]) are noted in the description; the
//! domain parser stays the authority. The schema-vs-serde tests live in `cs-schema-export`.
//!
//! All value types are named definitions (`$ref`), so the generated TypeScript gets one alias per
//! type (`type BandId = string`) instead of anonymous strings.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use crate::asset::AssetHash;
use crate::band::{MAX_VOICE_ID_LEN, Rgb, VoiceId};
use crate::id::{
    ArrangementId, BandId, MemberId, PageId, PersonalContentId, SetEntryId, SetId, ShowId,
    ShowSetEntryId, SongId,
};
use crate::key::Note;
use crate::personal::Rotation;
use crate::show::ShowDate;
use crate::song::{Bpm, TimeSignature};

/// Canonical lowercase hyphenated UUID (the only form `id::parse_canonical` accepts).
pub const UUID_PATTERN: &str = "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";
/// `Note` input: letter A–G plus optional accidental (`#`/`♯` sharp, `b`/`♭` flat).
pub const NOTE_PATTERN: &str = "^[A-G](#|♯|b|♭)?$";
/// `TimeSignature`: beats 1–32 without leading zeros, note value 1, 2, 4, 8, 16 or 32.
pub const TIME_SIGNATURE_PATTERN: &str = "^([1-9]|[12][0-9]|3[0-2])/(1|2|4|8|16|32)$";
/// `Rgb` input: `#RRGGBB`, hex digits case-insensitive (output is uppercase).
pub const RGB_PATTERN: &str = "^#[0-9A-Fa-f]{6}$";
/// `VoiceId`: slug of lowercase letters, digits and `-`.
pub const VOICE_ID_PATTERN: &str = "^[a-z0-9-]+$";
/// `AssetHash`: SHA-256 as 64 lowercase hex characters.
pub const ASSET_HASH_PATTERN: &str = "^[0-9a-f]{64}$";
/// `ShowDate` shape `YYYY-MM-DD` (existence of the day is checked by the parser).
pub const SHOW_DATE_PATTERN: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}$";

macro_rules! id_schema {
    ($($name:ident),+ $(,)?) => {
        $(
            impl JsonSchema for $name {
                fn schema_name() -> Cow<'static, str> {
                    stringify!($name).into()
                }

                fn schema_id() -> Cow<'static, str> {
                    concat!("cs_domain::id::", stringify!($name)).into()
                }

                fn json_schema(_: &mut SchemaGenerator) -> Schema {
                    json_schema!({
                        "description": concat!(
                            stringify!($name),
                            ": UUID (v7 for new records) in canonical lowercase hyphenated form."
                        ),
                        "type": "string",
                        "format": "uuid",
                        "pattern": UUID_PATTERN,
                    })
                }
            }
        )+
    };
}

id_schema!(
    BandId,
    MemberId,
    SongId,
    ArrangementId,
    PageId,
    SetId,
    SetEntryId,
    ShowId,
    ShowSetEntryId,
    PersonalContentId,
);

/// Implements `schema_name`/`schema_id` and a fixed schema for a named value type.
macro_rules! value_schema {
    ($name:ident, $schema:tt) => {
        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn schema_id() -> Cow<'static, str> {
                concat!("cs_domain::", stringify!($name)).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!($schema)
            }
        }
    };
}

value_schema!(Note, {
    "description": "A note spelled as letter + accidental. Output is always English with `#` \
        or `b` (`C`, `F#`, `Bb`); input also accepts `♯`/`♭`. German `H` is converted on input \
        parsing, never stored.",
    "type": "string",
    "pattern": NOTE_PATTERN,
});

value_schema!(Bpm, {
    "description": "Tempo in beats per minute, 20-400 with at most two fractional digits \
        (stored exactly as hundredths). Whole values are written as integers (`128`), others as \
        decimals (`92.5`).",
    "type": "number",
    "minimum": 20,
    "maximum": 400,
    "multipleOf": 0.01,
});

value_schema!(TimeSignature, {
    "description": "Time signature `n/m`: beats 1-32, note value 1, 2, 4, 8, 16 or 32, no \
        leading zeros or spaces.",
    "type": "string",
    "pattern": TIME_SIGNATURE_PATTERN,
});

value_schema!(Rgb, {
    "description": "sRGB colour `#RRGGBB`. Written uppercase; input hex digits are \
        case-insensitive.",
    "type": "string",
    "pattern": RGB_PATTERN,
});

value_schema!(VoiceId, {
    "description": "Stable voice slug from the band palette: 1-32 characters a-z, 0-9, `-`.",
    "type": "string",
    "minLength": 1,
    "maxLength": MAX_VOICE_ID_LEN,
    "pattern": VOICE_ID_PATTERN,
});

value_schema!(AssetHash, {
    "description": "SHA-256 of the asset bytes as 64 lowercase hex characters.",
    "type": "string",
    "pattern": ASSET_HASH_PATTERN,
});

value_schema!(ShowDate, {
    "description": "Calendar date `YYYY-MM-DD`, years 0001-9999; the day must exist in the \
        month.",
    "type": "string",
    "format": "date",
    "pattern": SHOW_DATE_PATTERN,
});

value_schema!(Rotation, {
    "description": "Clockwise rotation of a PDF view in degrees.",
    "type": "integer",
    "enum": [0, 90, 180, 270],
});
