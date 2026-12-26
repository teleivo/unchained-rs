use join_table::{JoinTable, Match};

use hash::crc_hash;

use crate::tags::{could_contain, tag};

/// The unchained hash table from the paper: a directory of slots pointing into one dense array of
/// tuples, see Section 3.1 and Figure 4.
///
/// A key's slot is the upper bits of its hash. All tuples of a slot are next to each other in the
/// array, so a probe scans one range instead of following a chain.
pub struct UnchainedTable {
    /// One entry per slot: the end of the slot's range in `tuples` in the upper 48 bits and the
    /// slot's Bloom filter in the lower 16. The range starts where the previous entry's ends.
    ///
    /// Entry 0 is a sentinel holding offset 0 and an empty filter, so slot `s` is at index `s + 1`
    /// and its range is `directory[s]..directory[s + 1]`. The first slot needs no special case, see
    /// the paper's `directory[-1]` in Section 3.1.
    directory: Vec<u64>,
    /// The build keys with their rows, grouped by slot.
    tuples: Vec<Tuple>,
}

impl JoinTable for UnchainedTable {
    fn build(keys: &[u64]) -> Self {
        assert!(keys.len() <= u32::MAX as usize, "too many rows for u32");

        // the three passes of Figure 10 in the paper
        let mut directory = count(keys);
        prefix_sum(&mut directory);
        let tuples = copy(keys, &mut directory);

        Self { directory, tuples }
    }

    fn probe(&self, keys: &[u64], out: &mut Vec<Match>) {
        assert!(
            keys.len() <= u32::MAX as usize,
            "too many probe rows for u32"
        );

        out.clear();
        let shift = slot_shift(self.directory.len() - 1);
        for (probe_row, &key) in (0u32..).zip(keys) {
            let hash = crc_hash(key);
            let slot = slot(hash, shift);
            let entry = self.directory[slot + 1];
            if !could_contain(filter(entry), hash) {
                continue;
            }

            let start = offset(self.directory[slot]);
            let end = offset(entry);
            for tuple in &self.tuples[start..end] {
                if key == tuple.key {
                    out.push(Match {
                        probe_row,
                        build_row: tuple.row,
                    });
                }
            }
        }
    }
}

/// A build key and its row, the element of the dense array that the directory's offsets point into.
///
/// Stores the key itself instead of its hash, so the probe can compare keys without looking them up
/// elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tuple {
    pub key: u64,
    /// Position of the key in the keys the table was built from.
    pub row: u32,
}

/// Number of lower bits of a directory entry that hold the slot's Bloom filter. The bits above hold
/// the count or offset.
pub const FILTER_BITS: u32 = u16::BITS;

/// Counts the keys per directory slot, the first pass of the build, see Figure 10 in the paper.
///
/// Each entry holds the number of keys in its slot in the upper 48 bits and the slot's Bloom
/// filter, the OR of its keys' tags, in the lower 16 bits. Duplicate keys are counted each time.
/// Entry 0 is the sentinel, see [`UnchainedTable::directory`], so it stays 0.
fn count(keys: &[u64]) -> Vec<u64> {
    let slots = directory_slots(keys.len());
    let mut result = vec![0u64; slots + 1];
    let shift = slot_shift(slots);

    for &key in keys {
        let hash = crc_hash(key);
        let entry = &mut result[slot(hash, shift) + 1];
        *entry += 1 << FILTER_BITS;
        *entry |= u64::from(tag(hash));
    }

    result
}

/// Turns the counts from [`count`] into start offsets, the second pass of the build, see Figure 10
/// in the paper.
///
/// The upper 48 bits of each entry become the exclusive prefix sum of the counts: the number of
/// keys in all slots before it. This is where the slot's range starts in the dense array of keys.
/// The filters in the lower 16 bits stay the same.
fn prefix_sum(directory: &mut [u64]) {
    let mut start = 0;
    for entry in directory {
        let count = offset(*entry);
        *entry = ((start as u64) << FILTER_BITS) | u64::from(filter(*entry));
        start += count;
    }
}

/// Copies each key with its row to its slot's range, the third and last pass of the build, see
/// Figure 10 in the paper.
///
/// Expects the start offsets from [`prefix_sum`] for the same `keys`. Writing a tuple moves its
/// slot's offset forward by 1, so afterwards each entry holds the end of its slot's range, which is
/// also the start of the next slot's. The filters stay the same.
fn copy(keys: &[u64], directory: &mut [u64]) -> Vec<Tuple> {
    let mut result = vec![Tuple { key: 0, row: 0 }; keys.len()];
    let shift = slot_shift(directory.len() - 1);

    for (row, &key) in (0u32..).zip(keys) {
        let entry = &mut directory[slot(crc_hash(key), shift) + 1];
        result[offset(*entry)] = Tuple { key, row };
        *entry += 1 << FILTER_BITS;
    }
    result
}

/// Returns the number of directory slots for `key_count` keys: 2^⌈log2(1.125 · key_count)⌉, see
/// Figure 7 in the paper.
///
/// The result is a power of two, so a slot is the upper bits of a hash. Rounding up to it puts the
/// load, keys per slot, between 44% and 89%. The paper assumes about 65%.
///
/// Returns 2 for 0 keys, where the formula is undefined. With 1 slot, the shift from hash to slot
/// would be 64, which overflows.
fn directory_slots(key_count: usize) -> usize {
    if key_count == 0 {
        2
    } else {
        (9 * key_count).div_ceil(8).next_power_of_two()
    }
}

/// Returns how far to shift a hash to the right to get its slot in a directory with `slots` slots.
///
/// `slots` must be a power of two and at least 2.
fn slot_shift(slots: usize) -> u32 {
    u64::BITS - slots.trailing_zeros()
}

/// Returns the directory slot of `hash`, its upper bits, given the [`slot_shift`] of the directory.
fn slot(hash: u64, shift: u32) -> usize {
    (hash >> shift) as usize
}

/// Returns the Bloom filter in the lower 16 bits of a directory entry.
fn filter(entry: u64) -> u16 {
    entry as u16
}

/// Returns the count or offset in the upper 48 bits of a directory entry.
fn offset(entry: u64) -> usize {
    (entry >> FILTER_BITS) as usize
}

#[cfg(test)]
mod tests {
    use baselines::assert_matches_oracle;

    use super::*;

    #[test]
    fn probe_finds_every_duplicate_and_skips_misses() {
        let keys = [11; 3];
        let table = UnchainedTable::build(&keys);

        // some stale matches that should get cleared on probe
        let mut out = vec![Match {
            probe_row: 7,
            build_row: 7,
        }];
        // 5 lands in an empty slot, 848 in the slot of the 11s and passes its filter, so only
        // comparing the keys rejects it
        table.probe(&[11, 5, 848], &mut out);

        out.sort_unstable();
        assert_eq!(
            out,
            [
                Match {
                    probe_row: 0,
                    build_row: 0
                },
                Match {
                    probe_row: 0,
                    build_row: 1
                },
                Match {
                    probe_row: 0,
                    build_row: 2
                },
            ]
        );
    }

    #[test]
    fn probe_of_unique_keys_matches_oracle() {
        for (build_size, probe_size, hit_rate) in [
            (100, 100, 0.5),
            (0, 10, 0.0),            // empty build
            (100, 0, 0.5),           // empty probe
            (100, 1000, 0.1),        // mostly misses
            (1000, 100, 1.0),        // only hits
            (100_000, 100_000, 0.5), // large directory
        ] {
            let join_keys = datagen::unique_keys(build_size, probe_size, hit_rate, 26);
            assert_matches_oracle::<UnchainedTable>(&join_keys.build, &join_keys.probe);
        }
    }

    #[test]
    fn probe_of_duplicate_keys_matches_oracle() {
        // keys repeat on both sides, probe keys from 1000 on are misses
        assert_matches_oracle::<UnchainedTable>(
            &(0..10_000).map(|row| row % 1000).collect::<Vec<u64>>(),
            &(0..10_000).map(|row| row % 1500).collect::<Vec<u64>>(),
        );
        // all build keys are the same, so one slot holds every tuple
        assert_matches_oracle::<UnchainedTable>(&[7; 1000], &[7, 8, 7]);
    }

    #[test]
    fn count_of_no_keys_is_an_empty_directory() {
        assert_eq!(count(&[]), [0, 0, 0]);
    }

    #[test]
    fn counts_add_up_to_the_number_of_keys() {
        assert_eq!(
            count(&(0..100_000).collect::<Vec<u64>>())
                .iter()
                .map(|&entry| offset(entry))
                .sum::<usize>(),
            100_000,
            "left is the sum of the counts of all slots, right the number of keys"
        );
    }

    #[test]
    fn count_includes_duplicate_keys() {
        // the upper and lower 2 bits of this key's hash differ, so taking the slot from the wrong
        // end is caught
        let key = 11;
        let keys = &[key; 3];
        // 4 slots and the sentinel
        let mut expected = vec![(0usize, 0u16); 5];
        let hash = crc_hash(key);
        // 4 slots need 2 bits, deliberately not using slot()
        let slot = (hash >> (64 - 2)) as usize;
        expected[slot + 1] = (keys.len(), tag(hash));

        // unpack the entries to make a failure readable
        let actual: Vec<(usize, u16)> = count(keys)
            .into_iter()
            .map(|entry| (offset(entry), filter(entry)))
            .collect();
        assert_eq!(actual, expected, "each slot is (count, filter)");
    }

    #[test]
    fn filters_contain_every_key() {
        let keys: Vec<u64> = (0..100_000).collect();
        let shift = slot_shift(directory_slots(keys.len()));
        let directory = count(&keys);

        assert_eq!(
            keys.into_iter().find(|&key| {
                let hash = crc_hash(key);
                let entry = directory[slot(hash, shift) + 1];
                !could_contain(filter(entry), hash)
            }),
            None,
            "left is the first key its slot's filter does not contain"
        );
    }

    #[test]
    fn filter_false_positive_rate_matches_paper() {
        // the paper expects 1 in 168 lookups of missing keys to pass the filter at 65% load, see
        // Section 3.2 and Figure 7
        let keys: Vec<u64> = (0..681_574).collect();
        let directory = count(&keys);
        let slots = directory.len() - 1; // without the sentinel
        let load = keys.len() as f64 / slots as f64;
        assert!((load - 0.65).abs() < 0.001, "load is {load}, not 65%");
        let shift = slot_shift(slots);

        // none of these keys are in the table, so each one that passes is a false positive
        let probe_keys: Vec<u64> = (681_574..1_681_574).collect();
        let false_positives = probe_keys
            .iter()
            .filter(|&&probe_key| {
                let hash = crc_hash(probe_key);
                let entry = directory[slot(hash, shift) + 1];
                could_contain(filter(entry), hash)
            })
            .count();

        let one_in = probe_keys.len() as f64 / false_positives as f64;
        assert!(
            (one_in - 168.0).abs() < 20.0,
            "1 in {one_in} missing keys passes the filter, not about 1 in 168"
        );
    }

    #[test]
    fn prefix_sum_turns_counts_into_starts_and_keeps_filters() {
        let counts = [(2, 1), (0, 2), (1, 3), (2, 4)];
        let expected = [(0, 1), (2, 2), (2, 3), (3, 4)];
        let mut directory = counts.map(|(count, filter)| (count << FILTER_BITS) | filter);

        prefix_sum(&mut directory);

        assert_eq!(
            directory.map(|entry| (offset(entry), filter(entry))),
            expected,
            "each slot is (start, filter), from (count, filter) {counts:?}"
        );
    }

    #[test]
    fn copy_of_no_keys_is_empty() {
        let keys = [];
        let mut directory = count(&keys);
        prefix_sum(&mut directory);

        assert_eq!(copy(&keys, &mut directory), []);
        assert_eq!(directory, [0, 0, 0]);
    }

    #[test]
    fn copy_keeps_duplicate_keys_in_row_order() {
        let key = 11;
        let keys = [key; 3];
        let mut directory = count(&keys);
        prefix_sum(&mut directory);

        assert_eq!(
            copy(&keys, &mut directory),
            [
                Tuple { key, row: 0 },
                Tuple { key, row: 1 },
                Tuple { key, row: 2 }
            ]
        );
        assert_eq!(
            directory
                .iter()
                .map(|&entry| (offset(entry), filter(entry)))
                .collect::<Vec<_>>(),
            // the sentinel, then 4 slots
            [(0, 0), (0, 0), (0, 0), (0, 0), (3, tag(crc_hash(key)))]
        );
    }

    #[test]
    fn zero_keys() {
        assert_eq!(directory_slots(0), 2);
    }

    #[test]
    fn known_key_counts() {
        assert_eq!(directory_slots(1), 2);
        assert_eq!(directory_slots(7), 8);
        assert_eq!(directory_slots(8), 16);
    }

    #[test]
    fn directory_slots_is_a_power_of_two() {
        assert_eq!(
            (0..100_000)
                .map(directory_slots)
                .position(|slots| !slots.is_power_of_two()),
            None,
            "left is the first key count whose slots are not a power of two"
        );
    }

    #[test]
    fn directory_slots_is_the_smallest_power_of_two_with_room() {
        // 1.125 = 9/8, so multiply both sides by 8 to compare in integers
        assert_eq!(
            (1..100_000)
                .map(|key_count| (key_count, directory_slots(key_count)))
                .find(|&(key_count, slots)| !(8 * slots >= 9 * key_count
                    && 4 * slots < 9 * key_count)),
            None,
            "left is the first (key count, slots) with too few or too many slots"
        );
    }
}
