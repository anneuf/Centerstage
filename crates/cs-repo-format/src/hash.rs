//! SHA-256 of asset bytes (file names in `assets/`).

use std::io::{self, Read};

use sha2::{Digest, Sha256};

fn hex(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(digest.len() * 2);
    for b in digest {
        s.push(char::from(HEX[usize::from(b >> 4)]));
        s.push(char::from(HEX[usize::from(b & 0xf)]));
    }
    s
}

/// SHA-256 of `bytes` as 64 lowercase hex characters.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Result of hashing a stream with a size limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Hashed {
    /// Hash and size of the whole stream.
    Done { hash: String, size: u64 },
    /// The stream is longer than the limit (not hashed further).
    TooLarge,
}

/// Hashes at most `limit` bytes of `reader` in chunks (never holds the whole file).
pub(crate) fn sha256_reader(reader: impl Read, limit: u64) -> io::Result<Hashed> {
    let mut reader = reader.take(limit.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 64 * 1024];
    let mut size: u64 = 0;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        size += n as u64;
        if size > limit {
            return Ok(Hashed::TooLarge);
        }
        hasher.update(&buf[..n]);
    }
    Ok(Hashed::Done {
        hash: hex(&hasher.finalize()),
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn streaming_matches_and_respects_the_limit() {
        let data = vec![7_u8; 200_000];
        assert_eq!(
            sha256_reader(&data[..], 200_000).expect("hash"),
            Hashed::Done {
                hash: sha256_hex(&data),
                size: 200_000
            }
        );
        assert_eq!(
            sha256_reader(&data[..], 199_999).expect("hash"),
            Hashed::TooLarge
        );
    }
}
