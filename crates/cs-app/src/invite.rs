//! Band invites (contract `cs-invite v1`, ADR-0019 §3.2): the link a leader sends to a member
//! and the short code.
//!
//! ```text
//! centerstage:join?v=1&host=https%3A%2F%2Fgit.example.org&repo=alice%2Fcenterstage-the-band
//!   &band=<band uuid>&member=<member uuid>&login=bob&name=The%20Band&from=Alice
//!   [&issued=2026-12-17][&uid=1002][&client_id=…]
//! ```
//!
//! - **No secret:** access is bound to the member's host account; an intercepted invite is
//!   useless to anybody else. The payload never expires.
//! - **Strict reading:** `v` must be `1`; `host` must be a normalised `https://` address
//!   ([`HostAddress`]); `repo` is `owner/name` checked like the host API does; `band` and
//!   `member` are UUIDs; `login` is a host user name; `name` and `from` are non-empty display
//!   texts without control characters (at most [`MAX_TEXT_CHARS`]); `client_id` is optional
//!   (own servers; only used for exactly that host). Optional, added in M4.5a without a
//!   version change (older links stay valid): `issued`, the UTC date the invite was made
//!   (`YYYY-MM-DD`; the app warns when it is older than [`INVITE_OLD_AFTER_DAYS`],
//!   [`Invite::is_old`]), and `uid`, the invitee's numeric account ID at the host (the join
//!   compares it instead of the login, which can be renamed). A parameter given twice is refused;
//!   unknown parameters are ignored (a newer app may add some). Links longer than
//!   [`MAX_LINK_CHARS`] are refused.
//! - **Pasted messages:** [`Invite::find_in`] takes the first `centerstage:join?` link out of
//!   a pasted message (up to the next whitespace).
//! - **Short code** ([`InviteCode`]): `XXXXX-XXXXX`, Crockford base32 of the first 50 bits of
//!   SHA-256(`"cs-invite/1"` ‖ band ID in canonical text form). Read case-insensitively,
//!   `I`/`L` as `1`, `O` as `0`, hyphens and spaces ignored. With only the code the member
//!   chooses the host and signs in; the app then finds the library whose band ID matches.

use std::collections::BTreeMap;
use std::fmt;

use cs_domain::id::{BandId, MemberId};
use cs_domain::show::ShowDate;
use cs_host::api::{check_login, check_repo_name};
use cs_host::{HostAddress, RepoRef};
use sha2::{Digest, Sha256};

/// Scheme and path of an invite link.
pub const INVITE_PREFIX: &str = "centerstage:join?";
/// The only supported payload version.
pub const INVITE_VERSION: u32 = 1;
/// Longest accepted link.
pub const MAX_LINK_CHARS: usize = 2000;
/// Longest band or inviter name.
pub const MAX_TEXT_CHARS: usize = 200;
/// An invite issued more than this many days ago gets a warning ("ask for a new one if it
/// does not work"); it is still accepted.
pub const INVITE_OLD_AFTER_DAYS: i64 = 30;

/// Why an invite could not be read. `field` names the parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteError {
    pub field: &'static str,
    pub problem: String,
}

impl fmt::Display for InviteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid invitation ({}): {}", self.field, self.problem)
    }
}

impl std::error::Error for InviteError {}

fn bad(field: &'static str, problem: impl Into<String>) -> InviteError {
    InviteError {
        field,
        problem: problem.into(),
    }
}

/// A `cs-invite v1` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    /// Host address (`https://…`, normalised).
    pub host: HostAddress,
    /// The band library at the host.
    pub repo: RepoRef,
    pub band_id: BandId,
    /// The member record created for the invitee.
    pub member_id: MemberId,
    /// The invitee's expected login at the host.
    pub login: String,
    /// Band display name.
    pub band_name: String,
    /// Inviter's display name.
    pub from: String,
    /// Public OAuth client ID for own servers (not a secret); only for this exact host.
    pub client_id: Option<String>,
    /// UTC date the invite was made (`issued`; missing in links made before M4.5a).
    pub issued: Option<ShowDate>,
    /// The invitee's account ID at the host (`uid`; missing in links made before M4.5a).
    pub user_id: Option<u64>,
}

impl Invite {
    /// The link (`centerstage:join?v=1&…`).
    #[must_use]
    pub fn to_link(&self) -> String {
        let mut out = format!("{INVITE_PREFIX}v={INVITE_VERSION}");
        let mut push = |k: &str, v: &str| {
            out.push('&');
            out.push_str(k);
            out.push('=');
            out.push_str(&percent_encode(v));
        };
        push("host", &self.host.base_url());
        push("repo", &self.repo.full_name());
        push("band", &self.band_id.to_string());
        push("member", &self.member_id.to_string());
        push("login", &self.login);
        push("name", &self.band_name);
        push("from", &self.from);
        if let Some(d) = self.issued {
            push("issued", &d.to_string());
        }
        if let Some(u) = self.user_id {
            push("uid", &u.to_string());
        }
        if let Some(c) = &self.client_id {
            push("client_id", c);
        }
        out
    }

    /// Days since the invite was issued (UTC dates; negative if the clock of either device
    /// is off). `None` for links without `issued`.
    #[must_use]
    pub fn age_days(&self, now_unix_s: i64) -> Option<i64> {
        self.issued
            .map(|d| days_from_civil(utc_date(now_unix_s)) - days_from_civil(d))
    }

    /// Whether the invite is older than [`INVITE_OLD_AFTER_DAYS`] (warn, still accept).
    /// `false` for links without `issued`.
    #[must_use]
    pub fn is_old(&self, now_unix_s: i64) -> bool {
        self.age_days(now_unix_s)
            .is_some_and(|d| d > INVITE_OLD_AFTER_DAYS)
    }

    /// The short code of this invite's band.
    #[must_use]
    pub fn code(&self) -> InviteCode {
        InviteCode::for_band(self.band_id)
    }

    /// Reads the first invite link in a pasted message (or a bare link).
    pub fn find_in(message: &str) -> Result<Self, InviteError> {
        let start = message
            .find(INVITE_PREFIX)
            .ok_or_else(|| bad("link", "no centerstage:join link found"))?;
        let link = message[start..]
            .split(char::is_whitespace)
            .next()
            .unwrap_or_default();
        Self::parse(link)
    }

    /// Reads exactly one link (see the module documentation for the rules).
    pub fn parse(link: &str) -> Result<Self, InviteError> {
        if link.chars().count() > MAX_LINK_CHARS {
            return Err(bad("link", "the link is too long"));
        }
        let query = link
            .strip_prefix(INVITE_PREFIX)
            .ok_or_else(|| bad("link", "not a centerstage:join link"))?;
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let k = percent_decode(k).map_err(|e| bad("link", e))?;
            let v = percent_decode(v).map_err(|e| bad("link", e))?;
            if params.insert(k.clone(), v).is_some() {
                return Err(bad("link", format!("parameter {k:?} given twice")));
            }
        }
        let get = |field: &'static str| -> Result<&str, InviteError> {
            params
                .get(field)
                .map(String::as_str)
                .ok_or_else(|| bad(field, "missing"))
        };
        if get("v")? != INVITE_VERSION.to_string() {
            return Err(bad(
                "v",
                "this invitation needs a newer version of Centerstage",
            ));
        }
        let host_text = get("host")?;
        let host = HostAddress::parse(host_text).map_err(|e| bad("host", e.to_string()))?;
        if host.base_url() != host_text {
            return Err(bad("host", "not a normalised https:// address"));
        }
        let (owner, name) = get("repo")?
            .split_once('/')
            .ok_or_else(|| bad("repo", "expected owner/name"))?;
        let repo = RepoRef::new(owner, name).map_err(|e| bad("repo", e.to_string()))?;
        let band_id: BandId = get("band")?
            .parse()
            .map_err(|_| bad("band", "not a band ID"))?;
        let member_id: MemberId = get("member")?
            .parse()
            .map_err(|_| bad("member", "not a member ID"))?;
        let login = get("login")?.to_owned();
        check_login(&login).map_err(|e| bad("login", e.to_string()))?;
        let band_name = display_text("name", get("name")?)?;
        let from = display_text("from", get("from")?)?;
        let client_id = match params.get("client_id") {
            None => None,
            Some(c)
                if c.is_empty() || c.len() > MAX_TEXT_CHARS || c.chars().any(char::is_control) =>
            {
                return Err(bad("client_id", "not a client ID"));
            }
            Some(c) => Some(c.clone()),
        };
        let issued = params
            .get("issued")
            .map(|d| {
                d.parse::<ShowDate>()
                    .map_err(|_| bad("issued", "not a date YYYY-MM-DD"))
            })
            .transpose()?;
        let user_id = params
            .get("uid")
            .map(|u| {
                u.parse::<u64>()
                    .ok()
                    .filter(|_| !u.starts_with('+') && !(u.len() > 1 && u.starts_with('0')))
                    .ok_or_else(|| bad("uid", "not an account ID"))
            })
            .transpose()?;
        // Repository names are checked by `RepoRef::new`; keep the check explicit for docs.
        check_repo_name(repo.name()).map_err(|e| bad("repo", e.to_string()))?;
        Ok(Self {
            host,
            repo,
            band_id,
            member_id,
            login,
            band_name,
            from,
            client_id,
            issued,
            user_id,
        })
    }
}

/// The UTC calendar date of a Unix time (seconds). Clamped to the years 1970–9999.
#[must_use]
pub fn utc_date(unix_s: i64) -> ShowDate {
    let days = unix_s.div_euclid(86_400).clamp(0, 2_932_896); // 9999-12-31
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (Ok(y), Ok(m), Ok(d)) = (u16::try_from(year), u8::try_from(month), u8::try_from(day))
    else {
        unreachable!("clamped to 1970-01-01..=9999-12-31")
    };
    match ShowDate::new(y, m, d) {
        Ok(date) => date,
        Err(_) => unreachable!("civil_from_days yields existing dates"),
    }
}

/// Days since 1970-01-01 (Howard Hinnant's days_from_civil).
fn days_from_civil(d: ShowDate) -> i64 {
    let m = i64::from(d.month());
    let y = i64::from(d.year()) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d.day()) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn display_text(field: &'static str, s: &str) -> Result<String, InviteError> {
    let t = s.trim();
    if t.is_empty() {
        return Err(bad(field, "empty"));
    }
    if t.chars().count() > MAX_TEXT_CHARS {
        return Err(bad(field, "too long"));
    }
    if t.chars().any(char::is_control) {
        return Err(bad(field, "contains control characters"));
    }
    Ok(t.to_owned())
}

/// Percent-encodes everything except RFC 3986 unreserved characters.
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Decodes `%XX` escapes (a `+` stays a `+`); the result must be UTF-8.
fn percent_decode(s: &str) -> Result<String, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| "broken %-escape".to_owned())?;
            out.push(hex);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "not UTF-8".to_owned())
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The short code of a band (`XXXXX-XXXXX`, 50 bits; see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InviteCode(u64);

impl InviteCode {
    /// The code of `band`.
    #[must_use]
    pub fn for_band(band: BandId) -> Self {
        let mut h = Sha256::new();
        h.update(b"cs-invite/1");
        h.update(band.to_string().as_bytes());
        let d = h.finalize();
        let mut first = [0u8; 8];
        first.copy_from_slice(&d[..8]);
        Self(u64::from_be_bytes(first) >> 14)
    }

    /// Whether this is the code of `band`.
    #[must_use]
    pub fn matches(self, band: BandId) -> bool {
        Self::for_band(band) == self
    }

    /// Reads a typed code (case-insensitive; `I`/`L` → `1`, `O` → `0`; hyphens and spaces
    /// ignored). Exactly 10 symbols.
    pub fn parse(s: &str) -> Result<Self, InviteError> {
        let mut v: u64 = 0;
        let mut n = 0;
        for c in s.chars().filter(|c| !matches!(c, '-' | ' ')) {
            let c = match c.to_ascii_uppercase() {
                'I' | 'L' => '1',
                'O' => '0',
                other => other,
            };
            let digit = CROCKFORD
                .iter()
                .position(|&d| char::from(d) == c)
                .ok_or_else(|| bad("code", format!("{c:?} is not a code character")))?;
            n += 1;
            if n > 10 {
                return Err(bad("code", "a code has 10 characters"));
            }
            v = (v << 5) | u64::try_from(digit).unwrap_or(0);
        }
        if n != 10 {
            return Err(bad("code", "a code has 10 characters"));
        }
        Ok(Self(v))
    }
}

impl fmt::Display for InviteCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for i in 0..10 {
            if i == 5 {
                f.write_str("-")?;
            }
            let shift = 5 * (9 - i);
            let idx = usize::try_from((self.0 >> shift) & 31).unwrap_or(0);
            write!(f, "{}", char::from(CROCKFORD[idx]))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_round_trip() {
        for s in ["The Band", "a&b=c", "Ünïcödé €", "+%/?#", ""] {
            assert_eq!(percent_decode(&percent_encode(s)).expect("decode"), s);
        }
        assert!(percent_decode("%zz").is_err());
        assert!(percent_decode("%c3").is_err(), "not UTF-8");
        assert_eq!(percent_decode("a+b").expect("plus"), "a+b");
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc_date(0).to_string(), "1970-01-01");
        assert_eq!(utc_date(-5).to_string(), "1970-01-01");
        assert_eq!(utc_date(951_782_400).to_string(), "2000-02-29");
        assert_eq!(utc_date(1_797_465_599).to_string(), "2026-12-16");
        assert_eq!(utc_date(1_797_465_600).to_string(), "2026-12-17");
        assert_eq!(utc_date(i64::MAX).to_string(), "9999-12-31");
        for s in [0, 951_782_400, 1_797_465_600, 4_102_444_800] {
            assert_eq!(days_from_civil(utc_date(s)), s / 86_400);
        }
    }
}
