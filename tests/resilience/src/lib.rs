//! Recovery test suite (`cs-resilience`, M1.8): shared helpers for the child process
//! (`src/bin/child.rs`) and the integration tests (`tests/`).
//!
//! Synthetic data only: the data sets come from `cs-fixture-gen`, the extra records written by
//! the kill tests are numbered members (`Member <n>`).

use std::collections::BTreeMap;

use cs_domain::asset::AssetHash;
use cs_domain::band::{BandMember, MemberRole};
use cs_domain::id::{BandId, MemberId};
use cs_fixture_gen::{GenError, Profile, Spec, generate};
use cs_repo_format::BandData;
use uuid::Uuid;

/// Environment variable that overrides the default iteration count of the kill tests.
pub const ITERATIONS_ENV: &str = "CS_RESILIENCE_ITERATIONS";

/// High bits of the member IDs written by the kill tests; the low 48 bits are the number.
const MEMBER_ID_BASE: u128 = 0x0193_c3f0_0000_7000_8000_0000_0000_0000;
const MEMBER_NUMBER_MASK: u128 = 0xffff_ffff_ffff;

/// Iterations for a kill test: `CS_RESILIENCE_ITERATIONS` if set and valid, else `default`.
#[must_use]
pub fn iterations(default: usize) -> usize {
    std::env::var(ITERATIONS_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(default)
}

/// Numbered synthetic member `n` of `band` (ID encodes the low 48 bits of `n`).
#[must_use]
pub fn member(band: BandId, n: u64) -> BandMember {
    BandMember {
        id: MemberId::from_uuid(Uuid::from_u128(
            MEMBER_ID_BASE | (u128::from(n) & MEMBER_NUMBER_MASK),
        )),
        band_id: band,
        display_name: format!("Member {n}"),
        instruments: vec![format!("Instrument {}", n % 7); 3],
        role: MemberRole::Member,
        active: !n.is_multiple_of(3),
        host_accounts: Vec::new(),
    }
}

/// The number of a member written by [`member`], `None` for other members.
#[must_use]
pub fn member_number(id: &MemberId) -> Option<u64> {
    let v = id.as_uuid().as_u128();
    (v & !MEMBER_NUMBER_MASK == MEMBER_ID_BASE)
        .then(|| u64::try_from(v & MEMBER_NUMBER_MASK).ok())
        .flatten()
}

/// Band that commit `n` of the store kill test writes to (alternates between two bands).
#[must_use]
pub fn band_for(bands: [BandId; 2], n: u64) -> BandId {
    bands[usize::from(n % 2 == 1)]
}

/// Two versions of one band repository for the writer kill tests: `a` is the small fixture
/// (seed 1), `b` the same band with changed band, member and song names, so most record files
/// differ between them while the file set stays the same.
pub struct Variants {
    pub a: BandData,
    pub b: BandData,
    pub assets: BTreeMap<AssetHash, Vec<u8>>,
}

/// Builds [`Variants`].
pub fn variants() -> Result<Variants, GenError> {
    let fixture = generate(&Spec {
        seed: 1,
        profile: Profile::Small,
    })?;
    let band = fixture
        .bands
        .into_iter()
        .next()
        .ok_or_else(|| GenError::Invariant("fixture has no band".into()))?;
    let a = band.data;
    let mut b = a.clone();
    b.library.band.name.push_str(" (B)");
    for m in &mut b.library.members {
        m.display_name.push_str(" B");
    }
    for (i, s) in b.library.songs.iter_mut().enumerate() {
        s.title = format!("Song {i} version B");
    }
    Ok(Variants {
        a,
        b,
        assets: band.assets,
    })
}
