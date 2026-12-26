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
    let counts = vec![fanout; keys.build.len()];
    repeat_and_shuffle(keys, &counts, seed)
}

/// Generates `build_size` build rows over `distinct_keys` keys whose counts follow Zipf's law with
/// `exponent`, and probe keys of which a `hit_rate` share is in the build keys.
///
/// The key of rank `i` (1 for the most frequent) gets 1 row plus a share of the remaining rows in
/// proportion to `i^(−exponent)`. The counts are computed, not sampled, so the hottest key's count
/// does not depend on the seed. Exponent 0 gives every key the same
/// count, the keys of [`fanout_keys`] when `distinct_keys` divides `build_size`.
///
/// As in [`fanout_keys`], `build_size` counts rows, the rows of a key are spread over the build side
/// in random order, and the probe keys are those of [`unique_keys`] for `distinct_keys` build keys:
/// a hit picks a distinct key uniformly, not weighted by its count, so most hits land on rare keys.
/// The same arguments always give the same keys.
///
/// # Panics
///
/// If `exponent` is negative or not finite, `distinct_keys` is above `build_size`, or 0 while
/// `build_size` is not, or for the reasons [`unique_keys`] panics.
pub fn zipf_keys(
    build_size: usize,
    distinct_keys: usize,
    exponent: f64,
    probe_size: usize,
    hit_rate: f64,
    seed: u64,
) -> JoinKeys {
    assert!(
        exponent.is_finite() && exponent >= 0.0,
        "exponent must be finite and at least 0.0, got {exponent}"
    );
    assert!(
        distinct_keys <= build_size,
        "distinct_keys {distinct_keys} must be at most build_size {build_size}"
    );
    assert!(
        distinct_keys > 0 || build_size == 0,
        "distinct_keys must be at least 1 when build_size is not 0"
    );

    let keys = unique_keys(distinct_keys, probe_size, hit_rate, seed);
    let counts = zipf_counts(build_size, distinct_keys, exponent);
    repeat_and_shuffle(keys, &counts, seed)
}

/// Returns the number of rows of each of `distinct_keys` keys, in rank order, summing to
/// `build_size`.
///
/// Every key gets 1 row, and the other `build_size − distinct_keys` rows are split in proportion to
/// `i^(−exponent)` for rank `i`, rounded down. The rows lost to rounding, fewer than
/// `distinct_keys`, go 1 each to the most frequent keys, so the counts never increase with rank.
fn zipf_counts(build_size: usize, distinct_keys: usize, exponent: f64) -> Vec<usize> {
    let rest = build_size - distinct_keys;
    let weights: Vec<f64> = (1..=distinct_keys)
        .map(|rank| (rank as f64).powf(-exponent))
        .collect();
    let total: f64 = weights.iter().sum();

    let mut counts: Vec<usize> = weights
        .iter()
        .map(|weight| 1 + (rest as f64 * weight / total) as usize)
        .collect();
    let assigned: usize = counts.iter().sum();
    assert!(
        assigned <= build_size,
        "rounding assigned {assigned} rows, more than {build_size}"
    );
    for count in counts.iter_mut().take(build_size - assigned) {
        *count += 1;
    }
    counts
}

/// Repeats the build key `keys.build[i]` `counts[i]` times, shuffles the build side and keeps the
/// probe side.
fn repeat_and_shuffle(keys: JoinKeys, counts: &[usize], seed: u64) -> JoinKeys {
    let mut build: Vec<u64> = keys
        .build
        .into_iter()
        .zip(counts)
        .flat_map(|(key, &count)| std::iter::repeat_n(key, count))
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

    #[test]
    fn zipf_counts_sum_to_build_size_and_never_increase() {
        for (build_size, distinct_keys, exponent) in [
            (0, 0, 1.0),
            (10, 10, 1.0),
            (1000, 1, 1.0),
            (100_000, 6250, 0.5),
            (100_000, 6250, 1.0),
            (100_000, 6250, 1.5),
            (100_000, 7, 3.0),
        ] {
            let counts = zipf_counts(build_size, distinct_keys, exponent);
            let case = format!("{build_size} rows, {distinct_keys} keys, exponent {exponent}");
            assert_eq!(counts.len(), distinct_keys, "{case}");
            assert_eq!(counts.iter().sum::<usize>(), build_size, "{case}");
            assert!(counts.iter().all(|&count| count >= 1), "{case}");
            assert_eq!(
                counts.windows(2).position(|pair| pair[0] < pair[1]),
                None,
                "{case}: left is the first rank whose next key has more rows"
            );
        }
    }

    #[test]
    fn zipf_counts_follow_the_formula() {
        // 1 row each, and the other 99_000 rows in proportion to 1 / rank
        let counts = zipf_counts(100_000, 1000, 1.0);
        let harmonic: f64 = (1..=1000).map(|rank| 1.0 / rank as f64).sum();
        for rank in [1, 2, 10, 100, 1000] {
            let expected = 1.0 + 99_000.0 / (rank as f64 * harmonic);
            let actual = counts[rank - 1] as f64;
            assert!(
                (actual - expected).abs() <= 1.0,
                "rank {rank} has {actual} rows, expected about {expected}"
            );
        }
    }

    #[test]
    fn zipf_of_exponent_0_is_fanout_keys() {
        assert_eq!(
            zipf_keys(1000, 250, 0.0, 30, 0.1, 12),
            fanout_keys(1000, 4, 30, 0.1, 12)
        );
    }

    #[test]
    fn zipf_build_keys_have_their_counts() {
        let keys = zipf_keys(10_000, 100, 1.0, 30, 0.1, 12);
        let mut counts: HashMap<u64, usize> = HashMap::new();
        for &key in &keys.build {
            *counts.entry(key).or_default() += 1;
        }
        let distinct = unique_keys(100, 30, 0.1, 12).build;
        assert_eq!(
            distinct.iter().map(|key| counts[key]).collect::<Vec<_>>(),
            zipf_counts(10_000, 100, 1.0),
            "rows per key, in the rank order of unique_keys"
        );
        assert_eq!(keys.probe, unique_keys(100, 30, 0.1, 12).probe);
    }

    #[test]
    fn zipf_same_seed_gives_same_keys() {
        assert_eq!(
            zipf_keys(1000, 100, 1.0, 30, 0.1, 12),
            zipf_keys(1000, 100, 1.0, 30, 0.1, 12)
        );
    }

    #[test]
    #[should_panic(expected = "exponent must be finite and at least 0.0, got -1")]
    fn zipf_panics_when_exponent_negative() {
        zipf_keys(1000, 100, -1.0, 30, 0.1, 12);
    }

    #[test]
    #[should_panic(expected = "distinct_keys 1001 must be at most build_size 1000")]
    fn zipf_panics_when_more_keys_than_rows() {
        zipf_keys(1000, 1001, 1.0, 30, 0.1, 12);
    }

    #[test]
    #[should_panic(expected = "distinct_keys must be at least 1 when build_size is not 0")]
    fn zipf_panics_when_rows_but_no_keys() {
        zipf_keys(1000, 0, 1.0, 30, 0.0, 12);
    }
}
