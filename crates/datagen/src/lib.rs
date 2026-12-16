use rand::{RngExt, SeedableRng, rngs::Xoshiro256PlusPlus, seq::SliceRandom};

/// Keys for both sides of a join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinKeys {
    pub build: Vec<u64>,
    pub probe: Vec<u64>,
}

/// Generates unique build keys, and probe keys of which a `hit_rate` share is in the build keys.
///
/// Probe keys may repeat and are shuffled. The same arguments always give the same keys.
///
/// # Panics
///
/// If `hit_rate` is not between 0.0 and 1.0, or is above 0.0 when `build_size` is 0.
pub fn unique_keys(build_size: usize, probe_size: usize, hit_rate: f64, seed: u64) -> JoinKeys {
    assert!(
        (0.0..=1.0).contains(&hit_rate),
        "hit_rate must be between 0.0 and 1.0, got {hit_rate}"
    );
    assert!(
        build_size > 0 || hit_rate == 0.0,
        "hit_rate must be 0.0 when build_size is 0"
    );

    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    let build: Vec<u64> = (0..build_size as u64).collect();
    let mut probe = Vec::with_capacity(probe_size);
    let hits = (probe_size as f64 * hit_rate).round() as usize;
    probe.extend((0..hits).map(|_| build[rng.random_range(0..build_size)]));
    probe.extend((hits..probe_size).map(|i| (i + build_size) as u64));
    probe.shuffle(&mut rng);

    JoinKeys { build, probe }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn sizes_match_request() {
        for (build_size, probe_size) in [(0, 0), (0, 10), (1, 1), (1000, 30)] {
            let keys = unique_keys(build_size, probe_size, 0.0, 12);
            assert_eq!(
                keys.build.len(),
                build_size,
                "build, probe_size={probe_size}"
            );
            assert_eq!(
                keys.probe.len(),
                probe_size,
                "probe, build_size={build_size}"
            );
        }
    }

    #[test]
    fn build_keys_are_unique() {
        let keys = unique_keys(1000, 30, 0.1, 12);

        let mut seen: HashSet<u64> = HashSet::new();
        let dups: Vec<u64> = keys
            .build
            .iter()
            .copied()
            .filter(|&k| !seen.insert(k))
            .collect();
        assert!(dups.is_empty(), "duplicate build keys {dups:?}");
    }

    #[test]
    fn hits_match_hit_rate() {
        for (build_size, probe_size, hit_rate, expected_hits) in [
            (1000, 100, 0.0, 0),    // only misses
            (1000, 100, 1.0, 100),  // only hits
            (1000, 100, 0.5, 50),   // probe smaller than build
            (100, 1000, 0.1, 100),  // probe larger than build
            (1, 10, 0.5, 5),        // the only build key is picked repeatedly
            (1000, 1000, 0.001, 1), // lowest rate in the benchmark plan
            (1000, 16, 0.1, 2),     // 1.6 rounds up
            (1000, 14, 0.1, 1),     // 1.4 rounds down
            (100, 0, 0.5, 0),       // empty probe
        ] {
            let keys = unique_keys(build_size, probe_size, hit_rate, 12);
            let build_keys: HashSet<u64> = keys.build.iter().copied().collect();
            let hits = keys.probe.iter().filter(|p| build_keys.contains(p)).count();

            assert_eq!(
                hits, expected_hits,
                "hits for build_size={build_size}, probe_size={probe_size}, hit_rate={hit_rate}"
            );
            assert_eq!(keys.probe.len(), probe_size);
        }
    }

    #[test]
    fn same_seed_gives_same_keys() {
        let keys1 = unique_keys(1000, 30, 0.1, 12);
        let keys2 = unique_keys(1000, 30, 0.1, 12);

        assert_eq!(keys1, keys2);
    }

    #[test]
    fn different_seed_gives_different_probe_keys() {
        let keys1 = unique_keys(1000, 30, 0.1, 12);
        let keys2 = unique_keys(1000, 30, 0.1, 37);

        assert_ne!(keys1.probe, keys2.probe);
    }

    #[test]
    fn hits_and_misses_are_mixed() {
        let keys = unique_keys(10, 1000, 0.5, 12);

        let is_hit: Vec<bool> = keys.probe.iter().map(|p| keys.build.contains(p)).collect();
        let changes = is_hit.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(
            changes > 100,
            "hits and misses are not mixed, only {changes} changes"
        );
    }

    #[test]
    #[should_panic(expected = "hit_rate must be between 0.0 and 1.0")]
    fn panics_when_hit_rate_above_1() {
        unique_keys(100, 1000, 1.1, 12);
    }

    #[test]
    #[should_panic(expected = "hit_rate must be between 0.0 and 1.0")]
    fn panics_when_hit_rate_negative() {
        unique_keys(100, 1000, -0.3, 12);
    }

    #[test]
    #[should_panic(expected = "hit_rate must be 0.0 when build_size is 0")]
    fn panics_when_hits_requested_from_empty_build() {
        unique_keys(0, 1000, 0.5, 12);
    }
}
