use std::{
    cmp::{max, min},
    collections::HashSet,
};

use rand::{RngExt, SeedableRng, rngs::Xoshiro256PlusPlus, seq::SliceRandom};

/// Keys for both sides of a join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinKeys {
    pub build: Vec<u64>,
    pub probe: Vec<u64>,
}

/// Generates `build_size` build rows in which each of `build_size / fanout` distinct keys appears
/// `fanout` times, and probe keys of which a `hit_rate` share is in the build keys.
///
/// `build_size` counts rows, not distinct keys, so the build side takes the same memory for every
/// `fanout`. A probe hit matches `fanout` build rows. The rows of a key are spread over the build
/// side in random order, not next to each other.
///
/// The keys are those of [`unique_keys`] for `build_size / fanout` build keys, so `fanout` 1 gives
/// the same keys, with the build side in another order. The same arguments always give the same
/// keys.
///
/// # Panics
///
/// If `fanout` is 0, `build_size` is not a multiple of `fanout`, or for the reasons
/// [`unique_keys`] panics.
pub fn fanout_keys(
    build_size: usize,
    fanout: usize,
    probe_size: usize,
    hit_rate: f64,
    seed: u64,
) -> JoinKeys {
    assert!(fanout > 0, "fanout must be at least 1");
    assert!(
        build_size.is_multiple_of(fanout),
        "build_size {build_size} must be a multiple of fanout {fanout}"
    );

    let keys = unique_keys(build_size / fanout, probe_size, hit_rate, seed);
    let mut build: Vec<u64> = keys
        .build
        .into_iter()
        .flat_map(|key| std::iter::repeat_n(key, fanout))
        .collect();
    // a different stream than the one unique_keys draws the keys from for the same seed
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed ^ 0x9E37_79B9_7F4A_7C15);
    build.shuffle(&mut rng);

    JoinKeys {
        build,
        probe: keys.probe,
    }
}

/// Generates unique build keys, and probe keys of which a `hit_rate` share is in the build keys.
///
/// Build keys are random and spread over the whole `u64` range, so DataFusion would hash them
/// instead of using its perfect hash join for dense keys. Misses are never build keys, and fall
/// between the smallest and largest build key, so DataFusion's min/max dynamic filter would not
/// drop them before the join. With fewer than 2 build keys there is no such range, and misses are
/// spread over the whole `u64` range.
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
    let mut build: Vec<u64> = Vec::with_capacity(build_size);
    let mut build_set: HashSet<u64> = HashSet::with_capacity(build_size);
    let mut min_key = u64::MAX;
    let mut max_key = u64::MIN;
    for _ in 0..build_size {
        let key = loop {
            let key = rng.random();
            if build_set.insert(key) {
                break key;
            }
        };
        build.push(key);
        min_key = min(min_key, key);
        max_key = max(max_key, key);
    }

    let mut probe = Vec::with_capacity(probe_size);
    let hits = (probe_size as f64 * hit_rate).round() as usize;
    probe.extend((0..hits).map(|_| build[rng.random_range(0..build_size)]));
    probe.extend((hits..probe_size).map(|_| {
        loop {
            let key = if build_size < 2 {
                rng.random()
            } else {
                rng.random_range(min_key..=max_key)
            };
            if !build_set.contains(&key) {
                break key;
            }
        }
    }));
    probe.shuffle(&mut rng);

    JoinKeys { build, probe }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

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
            (1, 10, 0.5, 5),        // one build key, so misses have no range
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
    fn different_seed_gives_different_keys() {
        let keys1 = unique_keys(1000, 30, 0.1, 12);
        let keys2 = unique_keys(1000, 30, 0.1, 37);

        assert_ne!(keys1.build, keys2.build);
        assert_ne!(keys1.probe, keys2.probe);
    }

    #[test]
    fn build_keys_are_spread_out() {
        // DataFusion uses a perfect hash join instead of its hash table when the build keys are
        // dense: rows / (max - min + 1) above perfect_hash_join_min_key_density, 0.15 by default
        let keys = unique_keys(1000, 0, 0.0, 12);

        let min = *keys.build.iter().min().unwrap();
        let max = *keys.build.iter().max().unwrap();
        let density = keys.build.len() as f64 / ((max - min) as f64 + 1.0);
        assert!(
            density < 1e-6,
            "density of build keys is {density}, min={min} max={max}"
        );
    }

    #[test]
    fn misses_fall_within_build_key_range() {
        // DataFusion's dynamic filter drops probe rows outside the build keys' min and max before
        // the join, so misses outside that range would never reach the hash table
        let keys = unique_keys(1000, 1000, 0.0, 12);

        let min = *keys.build.iter().min().unwrap();
        let max = *keys.build.iter().max().unwrap();
        assert_eq!(
            keys.probe.iter().find(|&&miss| miss < min || miss > max),
            None,
            "left is the first miss outside the build keys' range {min}..={max}"
        );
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

    #[test]
    fn fanout_repeats_every_key_fanout_times() {
        for (build_size, fanout) in [(0, 4), (1000, 1), (1000, 4), (1000, 1000)] {
            let keys = fanout_keys(build_size, fanout, 30, 0.0, 12);
            assert_eq!(keys.build.len(), build_size, "fanout={fanout}");
            let mut counts: HashMap<u64, usize> = HashMap::new();
            for &key in &keys.build {
                *counts.entry(key).or_default() += 1;
            }
            assert_eq!(
                counts.len(),
                build_size / fanout,
                "distinct keys, fanout={fanout}"
            );
            assert_eq!(
                counts.iter().find(|&(_key, &count)| count != fanout),
                None,
                "fanout={fanout}: left is the first (key, count) whose count is not the fanout"
            );
        }
    }

    #[test]
    fn fanout_of_1_is_unique_keys() {
        let fanout = fanout_keys(1000, 1, 30, 0.1, 12);
        let unique = unique_keys(1000, 30, 0.1, 12);
        assert_eq!(fanout.probe, unique.probe);

        let mut fanout_build = fanout.build;
        let mut unique_build = unique.build;
        fanout_build.sort_unstable();
        unique_build.sort_unstable();
        assert_eq!(fanout_build, unique_build);
    }

    #[test]
    fn fanout_probe_keys_are_those_of_unique_keys() {
        assert_eq!(
            fanout_keys(1000, 4, 30, 0.1, 12).probe,
            unique_keys(250, 30, 0.1, 12).probe
        );
    }

    #[test]
    fn fanout_rows_of_a_key_are_not_adjacent() {
        let keys = fanout_keys(1000, 4, 0, 0.0, 12);
        // without the shuffle every key's rows would follow each other: 750 equal neighbors
        let equal_neighbors = keys
            .build
            .windows(2)
            .filter(|pair| pair[0] == pair[1])
            .count();
        assert!(
            equal_neighbors < 50,
            "{equal_neighbors} of 999 neighboring rows have the same key"
        );
    }

    #[test]
    fn fanout_same_seed_gives_same_keys() {
        assert_eq!(
            fanout_keys(1000, 4, 30, 0.1, 12),
            fanout_keys(1000, 4, 30, 0.1, 12)
        );
    }

    #[test]
    #[should_panic(expected = "fanout must be at least 1")]
    fn fanout_panics_when_fanout_is_0() {
        fanout_keys(1000, 0, 30, 0.1, 12);
    }

    #[test]
    #[should_panic(expected = "build_size 1000 must be a multiple of fanout 3")]
    fn fanout_panics_when_build_size_is_not_a_multiple_of_fanout() {
        fanout_keys(1000, 3, 30, 0.1, 12);
    }
}
