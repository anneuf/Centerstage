//! Band, band settings (voice palette, locale, key notation), band members, and the [`Rgb`] / [`VoiceId`]
//! value types.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Errors, ParseError, ValidationError, ValidationErrorKind};
use crate::id::{BandId, MemberId};
use crate::key::KeyNotation;

/// Maximum length of a [`VoiceId`].
pub const MAX_VOICE_ID_LEN: usize = 32;

/// An sRGB colour. Parses `#RRGGBB` (hex digits case-insensitive); prints uppercase
/// (`#FF8888`), which is also the serialized form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// `#000000`.
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    /// `#FFFFFF`.
    pub const WHITE: Rgb = Rgb::new(0xFF, 0xFF, 0xFF);

    /// Creates a colour from its components.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        let err = || ParseError::new("colour", s, "expected #RRGGBB");
        let hex = s.strip_prefix('#').ok_or_else(err)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(err());
        }
        let c = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| err());
        Ok(Self::new(c(0)?, c(2)?, c(4)?))
    }
}

crate::error::serde_as_string!(Rgb, "a colour in the form #RRGGBB");

/// Stable identifier of a voice in the band palette: slug `[a-z0-9-]`, 1–32 characters.
/// Page spans refer to voices by this ID, so renaming or recolouring a voice keeps pages intact.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VoiceId(String);

impl VoiceId {
    /// The slug.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for VoiceId {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, ParseError> {
        if s.is_empty() || s.len() > MAX_VOICE_ID_LEN {
            return Err(ParseError::new("voice id", s, "must be 1 to 32 characters"));
        }
        if !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(ParseError::new(
                "voice id",
                s,
                "only lowercase letters a-z, digits and '-' are allowed",
            ));
        }
        Ok(Self(s.to_owned()))
    }
}

crate::error::serde_as_string!(VoiceId, "a voice id slug [a-z0-9-]");

/// One voice of the palette (a singer/part), shown as a text colour on pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Voice {
    pub id: VoiceId,
    pub name: String,
    pub color: Rgb,
}

/// Default UI language for new devices of the band (ADR-0016). Serialized as the lowercase
/// ISO 639-1 code. `fr`, `it` and `es` were added after `en`/`de`; readers that only know
/// `en`/`de` reject them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    En,
    De,
    Fr,
    It,
    Es,
}

impl Locale {
    /// All locales, in contract order.
    pub const ALL: [Locale; 5] = [Locale::En, Locale::De, Locale::Fr, Locale::It, Locale::Es];
}

/// Band-wide settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct BandSettings {
    pub voice_palette: Vec<Voice>,
    pub locale: Locale,
    /// How keys are shown and typed on the band's devices, incl. the stage display (ADR-0018).
    /// Keys are stored in English notation regardless. **Omitted when `english`** and read as
    /// `english` when missing, so records, repositories and snapshots written before ADR-0018
    /// keep their bytes and content hashes.
    #[serde(default, skip_serializing_if = "KeyNotation::is_english")]
    pub key_notation: KeyNotation,
}

impl Default for BandSettings {
    /// Legacy voice palette ([`default_voice_palette`]), English locale and key notation.
    fn default() -> Self {
        Self {
            voice_palette: default_voice_palette(),
            locale: Locale::En,
            key_notation: KeyNotation::English,
        }
    }
}

/// The legacy MK1.5 voice colours (docs/development/legacy-stage-layout.md) with neutral names.
#[must_use]
pub fn default_voice_palette() -> Vec<Voice> {
    const VOICES: [(&str, &str, Rgb); 8] = [
        ("voice-1", "Voice 1", Rgb::new(0xFF, 0xFF, 0xFF)),
        ("voice-2", "Voice 2", Rgb::new(0xFF, 0xFF, 0x00)),
        ("voice-1-2", "Voice 1+2", Rgb::new(0x88, 0xFF, 0x88)),
        ("voice-4", "Voice 4", Rgb::new(0xFF, 0x00, 0xFF)),
        ("voice-5", "Voice 5", Rgb::new(0x00, 0xFF, 0xFF)),
        ("voice-6", "Voice 6", Rgb::new(0xFF, 0x88, 0x88)),
        ("voice-7", "Voice 7", Rgb::new(0x88, 0x88, 0xFF)),
        ("voice-8", "Voice 8", Rgb::new(0x88, 0x88, 0x88)),
    ];
    VOICES
        .iter()
        .map(|&(id, name, color)| Voice {
            id: VoiceId(id.to_owned()),
            name: name.to_owned(),
            color,
        })
        .collect()
}

/// A band (record `band/1`; the root of a band-data repository).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Band {
    pub id: BandId,
    pub name: String,
    pub settings: BandSettings,
}

impl Band {
    /// Checks the band name and the palette (unique voice IDs, non-empty voice names).
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("band.name", &self.name, None);
        let mut seen = BTreeSet::new();
        for (i, voice) in self.settings.voice_palette.iter().enumerate() {
            e.required_text(
                &format!("band.settings.voice_palette[{i}].name"),
                &voice.name,
                None,
            );
            if !seen.insert(&voice.id) {
                e.push(
                    format!("band.settings.voice_palette[{i}].id"),
                    ValidationErrorKind::Duplicate {
                        value: voice.id.to_string(),
                    },
                );
            }
        }
        e.finish()
    }

    /// Looks up a voice of the palette.
    #[must_use]
    pub fn voice(&self, id: &VoiceId) -> Option<&Voice> {
        self.settings.voice_palette.iter().find(|v| &v.id == id)
    }
}

/// Band-level permission of a member in the apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MemberRole {
    Admin,
    Editor,
    Member,
}

/// A band member (record `member/1`). Leaving members stay (`active = false`) and keep their
/// content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct BandMember {
    pub id: MemberId,
    pub band_id: BandId,
    pub display_name: String,
    /// Free text, e.g. "Bass", "Vocals".
    pub instruments: Vec<String>,
    /// Exactly one band-level role per member (owner decision, 2026-11-29).
    pub role: MemberRole,
    pub active: bool,
    /// The member's accounts at Git hosts (ADR-0019 §3.4): which host account is this member.
    /// Visible to all band members. **Omitted when empty** and read as empty when missing, so
    /// records written before M4.4 keep their bytes (an additive field under `cs-repo v1`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_accounts: Vec<HostAccount>,
}

/// Maximum length of [`HostAccount::host`] and [`HostAccount::login`].
pub const MAX_HOST_ACCOUNT_TEXT: usize = 200;

/// The form of [`HostAccount::host`] (JSON schema pattern; [`is_host_address`] is the
/// authority): `https://`, a lowercase host name (or a bracketed IPv6 literal), an optional
/// port, optional path segments, no trailing slash, no user info, query or fragment.
pub const HOST_ADDRESS_PATTERN: &str =
    r"^https://([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?(/[^/\s?#@\\]+)*$";
/// The form of [`HostAccount::login`]: no line break, not only whitespace.
pub const HOST_LOGIN_PATTERN: &str = r"^[^\r\n]*\S[^\r\n]*$";

/// One account of a member at a Git host (ADR-0019 §3.4). `user_id` is authoritative (logins
/// can be renamed); `login` is the name at the time it was recorded. Each `(host, user_id)`
/// appears at most once per member.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct HostAccount {
    /// Normalised host address, e.g. `https://git.example.org` (`https://`, lowercase host,
    /// no trailing slash).
    #[cfg_attr(
        feature = "json-schema",
        schemars(length(max = MAX_HOST_ACCOUNT_TEXT), regex(pattern = HOST_ADDRESS_PATTERN))
    )]
    pub host: String,
    /// The account's numeric ID at the host.
    pub user_id: u64,
    /// The account's login (user name) at the host.
    #[cfg_attr(
        feature = "json-schema",
        schemars(length(min = 1, max = MAX_HOST_ACCOUNT_TEXT), regex(pattern = HOST_LOGIN_PATTERN))
    )]
    pub login: String,
}

/// Whether `s` is a normalised `https://` host address as the Git host client writes it
/// ([`HOST_ADDRESS_PATTERN`]; also no `.`/`..` path segments).
#[must_use]
pub fn is_host_address(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let (authority, path) = rest
        .split_once('/')
        .map_or((rest, None), |(a, p)| (a, Some(p)));
    let (name, port) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((addr, after)) = v6.split_once(']') else {
            return false;
        };
        let v6_char = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b':' | b'.');
        if addr.is_empty() || !addr.bytes().all(v6_char) {
            return false;
        }
        match after {
            "" => ("[v6]", None),
            p => match p.strip_prefix(':') {
                Some(port) => ("[v6]", Some(port)),
                None => return false,
            },
        }
    } else {
        match authority.split_once(':') {
            Some((n, p)) => (n, Some(p)),
            None => (authority, None),
        }
    };
    let name_ok = name == "[v6]"
        || (!name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'));
    let port_ok =
        port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    let path_ok = path.is_none_or(|p| {
        p.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && !seg
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '?' | '#' | '@' | '\\'))
        })
    });
    name_ok && port_ok && path_ok
}

impl BandMember {
    /// Checks the display name (non-empty) and the host accounts (host and login non-empty,
    /// no line breaks, at most [`MAX_HOST_ACCOUNT_TEXT`] characters; the host a normalised
    /// `https://` address ([`is_host_address`]); each `(host, user_id)` at most once). The
    /// single `role` is valid by construction.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        e.required_text("member.display_name", &self.display_name, None);
        let mut seen = BTreeSet::new();
        for (i, a) in self.host_accounts.iter().enumerate() {
            let p = format!("member.host_accounts[{i}]");
            e.required_text(&format!("{p}.host"), &a.host, Some(MAX_HOST_ACCOUNT_TEXT));
            e.required_text(&format!("{p}.login"), &a.login, Some(MAX_HOST_ACCOUNT_TEXT));
            for (field, text) in [("host", &a.host), ("login", &a.login)] {
                if text.contains(['\n', '\r']) {
                    e.push(
                        format!("{p}.{field}"),
                        ValidationErrorKind::ContainsLineBreak,
                    );
                }
            }
            if !a.host.trim().is_empty() && !is_host_address(&a.host) {
                e.push(format!("{p}.host"), ValidationErrorKind::NotAHostAddress);
            }
            if !seen.insert((a.host.as_str(), a.user_id)) {
                e.push(
                    format!("{p}.user_id"),
                    ValidationErrorKind::Duplicate {
                        value: format!("{} {}", a.host, a.user_id),
                    },
                );
            }
        }
        e.finish()
    }

    /// The account of this member at `host` (normalised address), if recorded.
    #[must_use]
    pub fn host_account(&self, host: &str) -> Option<&HostAccount> {
        self.host_accounts.iter().find(|a| a.host == host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ValidationErrorKind as K;
    use crate::test_ids::id;

    #[test]
    fn locale_serde_round_trip_all_five() {
        let codes = ["\"en\"", "\"de\"", "\"fr\"", "\"it\"", "\"es\""];
        for (locale, code) in Locale::ALL.into_iter().zip(codes) {
            assert_eq!(serde_json::to_string(&locale).expect("ser"), code);
            assert_eq!(serde_json::from_str::<Locale>(code).expect("de"), locale);
        }
        for bad in ["\"pt\"", "\"EN\"", "\"Fr\"", "\"de-DE\"", "\"\""] {
            assert!(serde_json::from_str::<Locale>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rgb_parse_and_canonical_display() {
        let c: Rgb = "#ff8888".parse().expect("lower");
        assert_eq!(c, Rgb::new(0xFF, 0x88, 0x88));
        assert_eq!(c.to_string(), "#FF8888");
        assert_eq!("#Ff8888".parse::<Rgb>().expect("mixed"), c);
        for bad in [
            "FF8888", "#FF888", "#FF88888", "#GG8888", "#ff 888", "", "#+F8888",
        ] {
            assert!(bad.parse::<Rgb>().is_err(), "{bad}");
        }
        assert_eq!(serde_json::to_string(&c).expect("ser"), "\"#FF8888\"");
    }

    #[test]
    fn voice_id_rules() {
        assert!("voice-1-2".parse::<VoiceId>().is_ok());
        assert!("a".repeat(32).parse::<VoiceId>().is_ok());
        for bad in [
            "",
            "Voice-1",
            "voice_1",
            "voice 1",
            "stimme-ä",
            &"a".repeat(33),
        ] {
            assert!(bad.parse::<VoiceId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn default_palette_matches_legacy_colours() {
        let p = default_voice_palette();
        let got: Vec<(String, String)> = p
            .iter()
            .map(|v| (v.id.to_string(), v.color.to_string()))
            .collect();
        let want = [
            ("voice-1", "#FFFFFF"),
            ("voice-2", "#FFFF00"),
            ("voice-1-2", "#88FF88"),
            ("voice-4", "#FF00FF"),
            ("voice-5", "#00FFFF"),
            ("voice-6", "#FF8888"),
            ("voice-7", "#8888FF"),
            ("voice-8", "#888888"),
        ];
        assert_eq!(got.len(), want.len());
        for ((gi, gc), (wi, wc)) in got.iter().zip(want) {
            assert_eq!((gi.as_str(), gc.as_str()), (wi, wc));
        }
        assert_eq!(p[2].name, "Voice 1+2");
        // Every default id is a valid slug.
        for v in &p {
            assert!(v.id.as_str().parse::<VoiceId>().is_ok());
        }
    }

    fn band() -> Band {
        Band {
            id: id(1),
            name: "Band A".into(),
            settings: BandSettings::default(),
        }
    }

    #[test]
    fn band_validation() {
        assert!(band().validate().is_ok());
        let mut b = band();
        b.name = " ".into();
        b.settings.voice_palette[1].name = String::new();
        b.settings.voice_palette[3].id = "voice-1".parse().expect("slug");
        let e = b.validate().expect_err("invalid");
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].path, "band.name");
        assert_eq!(e[1].path, "band.settings.voice_palette[1].name");
        assert_eq!(e[2].path, "band.settings.voice_palette[3].id");
        assert!(matches!(e[2].kind, K::Duplicate { .. }));
    }

    #[test]
    fn voice_lookup() {
        let b = band();
        let v = b.voice(&"voice-2".parse().expect("slug")).expect("present");
        assert_eq!(v.color, Rgb::new(0xFF, 0xFF, 0x00));
        assert!(b.voice(&"voice-3".parse().expect("slug")).is_none());
    }

    fn member() -> BandMember {
        BandMember {
            id: id(2),
            band_id: id(1),
            display_name: "Member A".into(),
            instruments: vec!["Bass".into()],
            role: MemberRole::Member,
            active: true,
            host_accounts: Vec::new(),
        }
    }

    #[test]
    fn member_validation() {
        assert!(member().validate().is_ok());
        let mut m = member();
        m.display_name = String::new();
        let e = m.validate().expect_err("invalid");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, "member.display_name");
        assert_eq!(e[0].kind, K::Empty);
    }

    #[test]
    fn member_host_accounts() {
        let acc = |host: &str, user_id, login: &str| HostAccount {
            host: host.into(),
            user_id,
            login: login.into(),
        };
        let mut m = member();
        // Omitted when empty, read as empty when missing.
        let v = serde_json::to_value(&m).expect("ser");
        assert!(v.get("host_accounts").is_none());
        m.host_accounts = vec![
            acc("https://git.example.org", 7, "bob"),
            acc("https://other.example.org", 7, "bob"),
        ];
        assert!(m.validate().is_ok());
        let v = serde_json::to_value(&m).expect("ser");
        assert_eq!(v["host_accounts"][0]["user_id"], 7);
        assert_eq!(serde_json::from_value::<BandMember>(v).expect("de"), m);
        assert_eq!(
            m.host_account("https://other.example.org")
                .map(|a| a.user_id),
            Some(7)
        );

        m.host_accounts = vec![
            acc("https://git.example.org", 7, "bob"),
            acc("https://git.example.org", 7, "bobby"),
            acc("", 8, "x\ny"),
        ];
        let e = m.validate().expect_err("invalid");
        let paths: Vec<_> = e.iter().map(|e| (e.path.as_str(), &e.kind)).collect();
        assert!(paths.contains(&(
            "member.host_accounts[1].user_id",
            &K::Duplicate {
                value: "https://git.example.org 7".into()
            }
        )));
        assert!(paths.contains(&("member.host_accounts[2].host", &K::Empty)));
        assert!(paths.contains(&("member.host_accounts[2].login", &K::ContainsLineBreak)));
    }

    #[test]
    fn host_account_hosts_are_normalised_https_addresses() {
        for good in [
            "https://git.example.org",
            "https://git.example.test:8443/gitea",
            "https://[::1]:8443",
            "https://xn--mnchen-3ya.example/a/b",
        ] {
            assert!(is_host_address(good), "{good}");
        }
        for bad in [
            "http://git.example.org",
            "https://git.example.org/",
            "https://Git.Example.org",
            "https://",
            "https://user@git.example.org",
            "https://git.example.org?x=1",
            "https://git.example.org#x",
            "https://git.example.org//x",
            "https://git.example.org/../x",
            "https://git.example.org:",
            "https://git.example.org:123456",
            "https://git.example.org/a b",
            "https://[::1",
            "git.example.org",
        ] {
            assert!(!is_host_address(bad), "{bad}");
        }
        let mut m = member();
        m.host_accounts = vec![HostAccount {
            host: "https://git.example.org/".into(),
            user_id: 1,
            login: "bob".into(),
        }];
        let e = m.validate().expect_err("trailing slash");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, "member.host_accounts[0].host");
        assert_eq!(e[0].kind, K::NotAHostAddress);
    }

    #[test]
    fn serde_round_trip() {
        let b = band();
        let v = serde_json::to_value(&b).expect("ser");
        assert_eq!(v["settings"]["locale"], "en");
        assert_eq!(v["settings"]["voice_palette"][0]["color"], "#FFFFFF");
        assert!(
            v["settings"].get("key_notation").is_none(),
            "english is omitted"
        );
        assert_eq!(serde_json::from_value::<Band>(v).expect("de"), b);
        let m = member();
        let v = serde_json::to_value(&m).expect("ser");
        assert_eq!(v["role"], "member");
        assert_eq!(serde_json::from_value::<BandMember>(v).expect("de"), m);
    }

    #[test]
    fn key_notation_serde() {
        for (n, code) in KeyNotation::ALL
            .into_iter()
            .zip(["\"english\"", "\"german\""])
        {
            assert_eq!(serde_json::to_string(&n).expect("ser"), code);
            assert_eq!(serde_json::from_str::<KeyNotation>(code).expect("de"), n);
        }
        for bad in ["\"English\"", "\"de\"", "\"\"", "null"] {
            assert!(serde_json::from_str::<KeyNotation>(bad).is_err(), "{bad}");
        }
        assert_eq!(KeyNotation::default(), KeyNotation::English);
    }

    #[test]
    fn key_notation_setting_round_trip_and_default() {
        // Written before ADR-0018: no field → english.
        let mut v = serde_json::to_value(band()).expect("ser");
        v["settings"]
            .as_object_mut()
            .expect("object")
            .remove("key_notation");
        let old: Band = serde_json::from_value(v).expect("old band");
        assert_eq!(old.settings.key_notation, KeyNotation::English);

        // German is written and read back.
        let mut b = band();
        b.settings.key_notation = KeyNotation::German;
        let v = serde_json::to_value(&b).expect("ser");
        assert_eq!(v["settings"]["key_notation"], "german");
        assert_eq!(serde_json::from_value::<Band>(v).expect("de"), b);

        // An explicit "english" is accepted (and omitted again on write).
        let mut v = serde_json::to_value(band()).expect("ser");
        v["settings"]["key_notation"] = "english".into();
        let explicit: Band = serde_json::from_value(v).expect("explicit english");
        assert_eq!(explicit, band());

        // Unknown values are rejected.
        let mut v = serde_json::to_value(band()).expect("ser");
        v["settings"]["key_notation"] = "solfege".into();
        assert!(serde_json::from_value::<Band>(v).is_err());
    }
}
