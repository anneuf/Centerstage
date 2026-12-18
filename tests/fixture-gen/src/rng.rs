//! A tiny deterministic PRNG (SplitMix64). Same seed → same sequence on every platform: only
//! integer arithmetic, no system randomness, no floating point.

/// SplitMix64 (Steele, Lea, Flood 2014). Not cryptographic; good enough for fixtures.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

/// FNV-1a 64 of a label, used to derive independent streams from one seed.
fn fnv1a(label: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in label.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl Rng {
    /// A generator seeded directly.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// An independent stream for `(seed, label, index)`, e.g. `("ids", band 0)`.
    #[must_use]
    pub fn derive(seed: u64, label: &str, index: u64) -> Self {
        let mut r = Self::new(seed ^ fnv1a(label));
        r.state ^= r
            .next_u64()
            .wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        // Discard one output so nearby indices diverge immediately.
        r.next_u64();
        r
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`; returns 0 for `n == 0`). Multiply-high reduction.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let n64 = n as u64;
        let r = (u128::from(self.next_u64()) * u128::from(n64)) >> 64;
        // r < n ≤ usize::MAX, so the conversion cannot fail.
        usize::try_from(r).unwrap_or(0)
    }

    /// Uniform in `lo..=hi` (`lo ≤ hi`).
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        if hi <= lo {
            return lo;
        }
        lo + self.below(hi - lo + 1)
    }

    /// `true` with probability `num / den`.
    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }

    /// A random element (`items` must be non-empty; returns the first otherwise).
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let i = self.below(items.len());
        &items[i.min(items.len().saturating_sub(1))]
    }

    /// Fisher–Yates shuffle.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }

    /// 128 random bits.
    pub fn next_u128(&mut self) -> u128 {
        (u128::from(self.next_u64()) << 64) | u128::from(self.next_u64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sequence() {
        // Reference values of SplitMix64 for seed 0 (same constants as the reference code).
        let mut r = Rng::new(0);
        assert_eq!(r.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(r.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    }

    #[test]
    fn derived_streams_differ() {
        let a = Rng::derive(1, "ids", 0).next_u64();
        let b = Rng::derive(1, "ids", 1).next_u64();
        let c = Rng::derive(1, "text", 0).next_u64();
        let d = Rng::derive(2, "ids", 0).next_u64();
        assert!(a != b && a != c && a != d && b != c);
        assert_eq!(a, Rng::derive(1, "ids", 0).next_u64());
    }

    #[test]
    fn below_stays_in_range() {
        let mut r = Rng::new(7);
        for n in 1..50 {
            for _ in 0..20 {
                assert!(r.below(n) < n);
            }
        }
        assert_eq!(r.below(0), 0);
        assert_eq!(r.range(5, 5), 5);
    }
}
