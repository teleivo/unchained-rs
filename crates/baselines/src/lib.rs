use std::collections::HashMap;

use join_table::{JoinTable, Match};

/// Simple, obviously correct table that the other tables are tested against.
pub struct Oracle {
    rows_by_key: HashMap<u64, Vec<u32>>,
}

impl JoinTable for Oracle {
    fn build(keys: &[u64]) -> Self {
        assert!(keys.len() <= u32::MAX as usize, "too many rows for u32");

        let mut table: HashMap<u64, Vec<u32>> = HashMap::with_capacity(keys.len());
        for (build_row, build_key) in (0u32..).zip(keys) {
            table.entry(*build_key).or_default().push(build_row);
        }

        Self { rows_by_key: table }
    }

    fn probe(&self, keys: &[u64], out: &mut Vec<Match>) {
        out.clear();

        for (probe_row, probe_key) in (0u32..).zip(keys) {
            if let Some(build_rows) = self.rows_by_key.get(probe_key) {
                out.extend(build_rows.iter().map(|&build_row| Match {
                    probe_row,
                    build_row,
                }));
            }
        }
    }
}

/// Asserts that `T` finds the same matches as [`Oracle`], in any order.
///
/// # Panics
///
/// If the matches differ.
#[track_caller]
pub fn assert_matches_oracle<T: JoinTable>(build_keys: &[u64], probe_keys: &[u64]) {
    let oracle = Oracle::build(build_keys);
    let table = T::build(build_keys);
    let mut expected = Vec::new();
    oracle.probe(probe_keys, &mut expected);
    let mut actual = Vec::new();
    table.probe(probe_keys, &mut actual);
    // order is not guaranteed
    expected.sort();
    actual.sort();
    assert_eq!(actual, expected);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_keys_in_build() {
        assert_eq!(
            join_sorted(&[10, 20], &[20, 99]),
            vec![Match {
                probe_row: 0,
                build_row: 1
            }]
        )
    }

    #[test]
    fn no_matches() {
        assert!(join_sorted(&[10, 20], &[30, 40]).is_empty());
    }

    #[test]
    fn duplicate_build_keys() {
        assert_eq!(
            join_sorted(&[10, 20, 10], &[10]),
            vec![
                Match {
                    probe_row: 0,
                    build_row: 0,
                },
                Match {
                    probe_row: 0,
                    build_row: 2
                }
            ]
        )
    }

    #[test]
    fn duplicate_probe_keys() {
        assert_eq!(
            join_sorted(&[10], &[10, 10]),
            vec![
                Match {
                    probe_row: 0,
                    build_row: 0,
                },
                Match {
                    probe_row: 1,
                    build_row: 0
                }
            ]
        )
    }

    #[test]
    fn duplicate_keys_on_both_sides() {
        assert_eq!(
            join_sorted(&[10, 10], &[10, 10, 10]),
            vec![
                Match {
                    probe_row: 0,
                    build_row: 0,
                },
                Match {
                    probe_row: 0,
                    build_row: 1,
                },
                Match {
                    probe_row: 1,
                    build_row: 0,
                },
                Match {
                    probe_row: 1,
                    build_row: 1,
                },
                Match {
                    probe_row: 2,
                    build_row: 0,
                },
                Match {
                    probe_row: 2,
                    build_row: 1,
                },
            ]
        )
    }

    #[test]
    fn empty_build() {
        assert!(join_sorted(&[], &[10]).is_empty());
    }

    #[test]
    fn empty_probe() {
        assert!(join_sorted(&[10], &[]).is_empty());
    }

    #[test]
    fn extreme_keys() {
        assert_eq!(
            join_sorted(&[0, u64::MAX], &[u64::MAX, 0]),
            vec![
                Match {
                    probe_row: 0,
                    build_row: 1,
                },
                Match {
                    probe_row: 1,
                    build_row: 0
                }
            ]
        )
    }

    #[test]
    fn probe_replaces_out() {
        let table = Oracle::build(&[20, 10]);
        let mut result: Vec<Match> = Vec::new();

        table.probe(&[10], &mut result);
        assert_eq!(
            result,
            vec![Match {
                probe_row: 0,
                build_row: 1,
            }]
        );

        table.probe(&[20], &mut result);
        assert_eq!(
            result,
            vec![Match {
                probe_row: 0,
                build_row: 0,
            }]
        );
    }

    #[test]
    fn oracle_matches_itself() {
        for (build_size, probe_size, hit_rate) in [
            (100, 100, 0.5),
            (0, 10, 0.0),     // empty build
            (100, 0, 0.5),    // empty probe
            (100, 1000, 0.1), // mostly misses
            (1000, 100, 1.0), // only hits
        ] {
            let join_keys = datagen::unique_keys(build_size, probe_size, hit_rate, 26);
            assert_matches_oracle::<Oracle>(&join_keys.build, &join_keys.probe);
        }
    }

    #[test]
    fn ignores_match_order() {
        let join_keys = datagen::unique_keys(10, 5, 0.5, 26);
        assert_matches_oracle::<Reversed>(&join_keys.build, &join_keys.probe);
    }

    #[test]
    #[should_panic(expected = "left == right")]
    fn panics_when_matches_differ() {
        let join_keys = datagen::unique_keys(10, 5, 0.5, 26);
        assert_matches_oracle::<Empty>(&join_keys.build, &join_keys.probe);
    }

    /// Never finds a match.
    struct Empty;

    impl JoinTable for Empty {
        fn build(_keys: &[u64]) -> Self {
            Self
        }

        fn probe(&self, _keys: &[u64], out: &mut Vec<Match>) {
            out.clear();
        }
    }

    /// Finds the same matches as [`Oracle`] in reverse order.
    struct Reversed(Oracle);

    impl JoinTable for Reversed {
        fn build(keys: &[u64]) -> Self {
            Reversed(Oracle::build(keys))
        }

        fn probe(&self, keys: &[u64], out: &mut Vec<Match>) {
            self.0.probe(keys, out);
            out.reverse();
        }
    }

    fn join_sorted(build_keys: &[u64], probe_keys: &[u64]) -> Vec<Match> {
        let table = Oracle::build(build_keys);
        let mut result: Vec<Match> = Vec::new();
        table.probe(probe_keys, &mut result);
        result.sort(); // probe guarantees no order
        result
    }
}
