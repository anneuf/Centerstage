//! Commit IDs, commit identity and commit metadata.
//!
//! Identity (ADR-0019 §2.2): author = committer = the member's display name and
//! `<member-id>@members.centerstage.invalid` – no personal e-mail address is ever written into
//! band history. Time zone offset is always UTC (+0000): no device time zone leaks into the
//! history, and the same input gives the same commit ID on every device.

use std::fmt;
use std::str::FromStr;

use cs_domain::id::MemberId;

use crate::SyncError;

/// Domain of the member e-mail addresses (RFC 2606 `.invalid`).
pub const MEMBER_EMAIL_DOMAIN: &str = "members.centerstage.invalid";

/// A commit ID (lowercase hex SHA-1, 40 characters).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(String);

impl CommitId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_oid(oid: git2::Oid) -> Self {
        Self(oid.to_string())
    }

    pub(crate) fn oid(&self) -> git2::Oid {
        // Always valid: constructed from an Oid or checked by `from_str`.
        git2::Oid::from_str(&self.0).unwrap_or(git2::Oid::ZERO_SHA1)
    }
}

impl FromStr for CommitId {
    type Err = SyncError;
    fn from_str(s: &str) -> Result<Self, SyncError> {
        if s.len() == 40
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Ok(Self(s.to_owned()))
        } else {
            Err(SyncError::InvalidCommit(format!(
                "not a commit id: {s:?} (40 lowercase hex characters)"
            )))
        }
    }
}

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CommitId({})", self.0)
    }
}

/// Author and committer of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitIdentity {
    name: String,
    email: String,
}

impl CommitIdentity {
    /// The identity of a band member: display name (sanitized: no `<`, `>` or line breaks;
    /// blank → "Centerstage member") and `<member-id>@members.centerstage.invalid`.
    #[must_use]
    pub fn member(member_id: MemberId, display_name: &str) -> Self {
        let cleaned: String = display_name
            .chars()
            .map(|c| {
                if c == '<' || c == '>' || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if name.is_empty() {
            "Centerstage member".to_owned()
        } else {
            name
        };
        Self {
            name,
            email: format!("{member_id}@{MEMBER_EMAIL_DOMAIN}"),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn email(&self) -> &str {
        &self.email
    }
}

/// Metadata of a local commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMeta {
    /// Author and committer.
    pub identity: CommitIdentity,
    /// Short English sentence ("Band library created", "Changes from Alice"); musicians never
    /// see it.
    pub message: String,
    /// Commit time, seconds since the Unix epoch (UTC; the offset is always +0000). The caller
    /// passes the clock; equal inputs give equal commit IDs.
    pub time_unix_s: i64,
    /// Second parent for a merge commit (M4.2b): the remote head the local state was merged
    /// with. A merge commit is created even when the tree equals the local head's.
    pub merge_parent: Option<CommitId>,
}

impl CommitMeta {
    pub(crate) fn validate(&self) -> Result<(), SyncError> {
        let msg = self.message.trim();
        if msg.is_empty() {
            return Err(SyncError::InvalidCommit("empty commit message".into()));
        }
        if self.message.contains('\0') {
            return Err(SyncError::InvalidCommit("NUL in commit message".into()));
        }
        Ok(())
    }

    pub(crate) fn signature(&self) -> Result<git2::Signature<'static>, SyncError> {
        git2::Signature::new(
            &self.identity.name,
            &self.identity.email,
            &git2::Time::new(self.time_unix_s, 0),
        )
        .map_err(|e| SyncError::InvalidCommit(crate::error::redact(e.message())))
    }

    /// The message as stored: trimmed, exactly one trailing newline.
    pub(crate) fn stored_message(&self) -> String {
        format!("{}\n", self.message.trim())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn member() -> MemberId {
        "0193c3f0-0000-7000-8000-00000000000a".parse().unwrap()
    }

    #[test]
    fn member_identity() {
        let id = CommitIdentity::member(member(), "  Alice <a@b.c>\n Smith ");
        assert_eq!(id.name(), "Alice a@b.c Smith");
        assert_eq!(
            id.email(),
            "0193c3f0-0000-7000-8000-00000000000a@members.centerstage.invalid"
        );
        assert_eq!(
            CommitIdentity::member(member(), " \t").name(),
            "Centerstage member"
        );
    }

    #[test]
    fn commit_id_parsing() {
        let s = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(s.parse::<CommitId>().unwrap().as_str(), s);
        assert!("0123".parse::<CommitId>().is_err());
        assert!(
            "0123456789ABCDEF0123456789abcdef01234567"
                .parse::<CommitId>()
                .is_err()
        );
    }

    #[test]
    fn meta_validation() {
        let mut m = CommitMeta {
            identity: CommitIdentity::member(member(), "A"),
            message: "  Changes from A  ".into(),
            time_unix_s: 1_700_000_000,
            merge_parent: None,
        };
        assert!(m.validate().is_ok());
        assert_eq!(m.stored_message(), "Changes from A\n");
        m.message = " \n".into();
        assert!(m.validate().is_err());
    }
}
