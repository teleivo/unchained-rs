use std::hash::BuildHasher;
use std::marker::PhantomData;

use foldhash::fast::FixedState;
use hash::crc_hash;
use hashbrown::HashTable;
use join_table::{JoinTable, Match};

/// [`HashbrownCsr`] hashing with [`crc_hash`], the hash every table in the benches shares.
pub type HashbrownCsrTable = HashbrownCsr<Crc>;

/// [`HashbrownCsr`] hashing with foldhash as DataFusion's hash join does, to compare the designs as
/// they would ship.
pub type HashbrownCsrFoldhashTable = HashbrownCsr<Foldhash>;

/// [`HashbrownCsrTable`] with room for twice the build rows, so half the load factor for twice the
/// memory of the index.
pub type HashbrownCsrHalfLoadTable = HashbrownCsr<Crc, 2>;

/// Hashes a build or probe key for [`HashbrownCsr`].
pub trait KeyHash {
    fn hash(key: u64) -> u64;
}

/// [`crc_hash`].
pub struct Crc;

impl KeyHash for Crc {
    #[inline]
    fn hash(key: u64) -> u64 {
        crc_hash(key)
    }
}

/// foldhash's fast hash with the seed of DataFusion's hash join, `HASH_JOIN_SEED` in
/// `datafusion/physical-plan/src/joins/hash_join/exec.rs`, which hashes an integer key with
/// `hash_one`.
pub struct Foldhash;

impl KeyHash for Foldhash {
    #[inline]
    fn hash(key: u64) -> u64 {
        const STATE: FixedState = FixedState::with_seed(12210250226015887276);
        STATE.hash_one(key)
    }
}

/// A SwissTable of the distinct build keys, with the rows of duplicate keys stored contiguously
/// (CSR), hashing keys with `H`.
///
/// The index is allocated for `CAPACITY_FACTOR` times the build rows. DataFusion uses 1, which
/// gives a load factor of 44% to 87.5% for unique keys, as hashbrown rounds the number of buckets up
/// to a power of two.
///
/// Follows the integer-key path of DataFusion's `JoinIndexMap`, see `IntegerDirectory` and
/// `MatchedGroups` in `datafusion/physical-plan/src/joins/join_index/`. Leaves out its batched
/// lookup, its dense directory for narrow key ranges, other key types, nulls and memory accounting.
pub struct HashbrownCsr<H: KeyHash, const CAPACITY_FACTOR: usize = 1> {
    /// One entry per distinct build key.
    index: HashTable<KeyEntry>,
    /// The rows of group `g` are `rows[offsets[g]..offsets[g + 1]]`, so there is one entry more
    /// than there are groups: `[0]` if no key repeats.
    offsets: Vec<u32>,
    /// The rows of all keys seen more than once, grouped by key. Empty if no key repeats.
    rows: Vec<u32>,
    hash: PhantomData<H>,
}

/// A distinct build key and where to find its rows, the element of [`HashbrownCsr::index`].
///
/// A key seen once needs no group, so a hit on it reads only this entry.
#[derive(Debug, Clone, Copy)]
struct KeyEntry {
    key: u64,
    /// The key's first build row. For a key seen once, this is its only row; for a key with a
    /// group, the group holds this row too, so the probe does not read it.
    first_row: u32,
    /// 0 for a key seen once, otherwise its group plus 1. Its rows then end at
    /// `offsets[group_plus_one]` and start at the entry before.
    group_plus_one: u32,
}

impl<H: KeyHash, const CAPACITY_FACTOR: usize> JoinTable for HashbrownCsr<H, CAPACITY_FACTOR> {
    fn build(keys: &[u64]) -> Self {
        assert!(keys.len() <= u32::MAX as usize, "too many rows for u32");

        let mut index = HashTable::with_capacity(CAPACITY_FACTOR * keys.len());
        let mut offsets = vec![0];
        let mut pending: Vec<(u32, u32)> = Vec::new();

        // index and count
        for (row, &key) in (0u32..).zip(keys) {
            index
                .entry(
                    H::hash(key),
                    |entry: &KeyEntry| entry.key == key,
                    |&entry| H::hash(entry.key),
                )
                .and_modify(|entry| {
                    if entry.group_plus_one == 0 {
                        // the first row and this one; the leading 0 in offsets shifts groups by
                        // 1, so the new group's count is at the last index
                        offsets.push(2);
                        let group_plus_one = offsets.len() as u32 - 1;
                        entry.group_plus_one = group_plus_one;
                        pending.push((group_plus_one, entry.first_row));
                        pending.push((group_plus_one, row));
                    } else {
                        offsets[entry.group_plus_one as usize] += 1;
                        pending.push((entry.group_plus_one, row));
                    }
                })
                .or_insert(KeyEntry {
                    key,
                    first_row: row,
                    group_plus_one: 0,
                });
        }
        // exclusive prefix sum
        let mut start = 0u32;
        for offset in &mut offsets {
            let count = *offset;
            *offset = start;
            start += count;
        }
        let mut rows = vec![0u32; start as usize];
        // copy
        for (group_plus_one, row) in pending {
            let offset = &mut offsets[group_plus_one as usize];
            rows[*offset as usize] = row;
            *offset += 1;
        }

        let groups = offsets.len() - 1;
        debug_assert_eq!(
            index.len() - groups + rows.len(),
            keys.len(),
            "every build row is either a key seen once or in a group"
        );
        // a key seen once in a group would cost the probe two extra accesses per hit
        debug_assert!(
            offsets.windows(2).all(|pair| pair[1] - pair[0] >= 2),
            "a group has fewer than 2 rows"
        );

        Self {
            index,
            offsets,
            rows,
            hash: PhantomData,
        }
    }

    fn probe(&self, keys: &[u64], out: &mut Vec<Match>) {
        out.clear();

        for (probe_row, &probe_key) in (0u32..).zip(keys) {
            let Some(entry) = self.index.find(H::hash(probe_key), |entry: &KeyEntry| {
                entry.key == probe_key
            }) else {
                continue;
            };

            if entry.group_plus_one == 0 {
                out.push(Match {
                    probe_row,
                    build_row: entry.first_row,
                });
            } else {
                let group_plus_one = entry.group_plus_one as usize;
                let start = self.offsets[group_plus_one - 1] as usize;
                let end = self.offsets[group_plus_one] as usize;
                out.extend(self.rows[start..end].iter().map(|&build_row| Match {
                    probe_row,
                    build_row,
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::assert_matches_oracle;

    use super::*;

    #[test]
    fn probe_finds_unique_and_duplicate_keys_and_skips_misses() {
        // 20 and 30 are seen once, 10 three times
        let table = HashbrownCsrTable::build(&[10, 20, 10, 30, 10]);

        // some stale matches that should get cleared on probe
        let mut out = vec![Match {
            probe_row: 7,
            build_row: 7,
        }];
        table.probe(&[10, 99, 30], &mut out);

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
                    build_row: 2
                },
                Match {
                    probe_row: 0,
                    build_row: 4
                },
                Match {
                    probe_row: 2,
                    build_row: 3
                },
            ]
        );
    }

    #[test]
    fn probe_replaces_out() {
        let table = HashbrownCsrTable::build(&[20, 10]);
        let mut out = Vec::new();

        table.probe(&[10], &mut out);
        assert_eq!(
            out,
            [Match {
                probe_row: 0,
                build_row: 1,
            }]
        );

        table.probe(&[20], &mut out);
        assert_eq!(
            out,
            [Match {
                probe_row: 0,
                build_row: 0,
            }]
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
            (100_000, 100_000, 0.5), // map grows during build
        ] {
            let join_keys = datagen::unique_keys(build_size, probe_size, hit_rate, 26);
            assert_matches_oracle::<HashbrownCsrTable>(&join_keys.build, &join_keys.probe);
        }
    }

    #[test]
    fn probe_of_duplicate_keys_matches_oracle() {
        // keys repeat on both sides, probe keys from 1000 on are misses
        assert_matches_oracle::<HashbrownCsrTable>(
            &(0..10_000).map(|row| row % 1000).collect::<Vec<u64>>(),
            &(0..10_000).map(|row| row % 1500).collect::<Vec<u64>>(),
        );
        // all build keys are the same, so one group holds every row
        assert_matches_oracle::<HashbrownCsrTable>(&[7; 1000], &[7, 8, 7]);
    }

    #[test]
    fn probe_of_unique_and_duplicate_keys_matches_oracle() {
        // keys below 1000 are seen twice, the rest once, so groups and single rows interleave
        let build_keys: Vec<u64> = (0..1000).flat_map(|key| [key, key + 1000, key]).collect();
        let probe_keys: Vec<u64> = (0..3000).collect();
        assert_matches_oracle::<HashbrownCsrTable>(&build_keys, &probe_keys);
    }

    #[test]
    fn probe_of_extreme_keys_matches_oracle() {
        assert_matches_oracle::<HashbrownCsrTable>(
            &[0, u64::MAX, 0],
            &[u64::MAX, 0, 1, u64::MAX - 1],
        );
    }

    #[test]
    fn foldhash_probe_matches_oracle() {
        // only the hash differs, so the oracle tests above cover the rest
        let join_keys = datagen::unique_keys(100_000, 100_000, 0.5, 26);
        assert_matches_oracle::<HashbrownCsrFoldhashTable>(&join_keys.build, &join_keys.probe);
        let join_keys = datagen::zipf_keys(100_000, 6250, 1.0, 100_000, 0.5, 26);
        assert_matches_oracle::<HashbrownCsrFoldhashTable>(&join_keys.build, &join_keys.probe);
    }

    #[test]
    fn half_load_probe_matches_oracle() {
        // only the capacity differs, so the oracle tests above cover the rest
        let join_keys = datagen::unique_keys(100_000, 100_000, 0.5, 26);
        assert_matches_oracle::<HashbrownCsrHalfLoadTable>(&join_keys.build, &join_keys.probe);
        let join_keys = datagen::zipf_keys(100_000, 6250, 1.0, 100_000, 0.5, 26);
        assert_matches_oracle::<HashbrownCsrHalfLoadTable>(&join_keys.build, &join_keys.probe);
    }

    #[test]
    fn half_load_table_has_twice_the_buckets() {
        let keys = datagen::unique_keys(100_000, 0, 0.0, 26).build;
        let table = HashbrownCsrTable::build(&keys);
        let half_load = HashbrownCsrHalfLoadTable::build(&keys);
        assert_eq!(table.index.num_buckets(), 131_072);
        assert_eq!(half_load.index.num_buckets(), 262_144);
    }
}
