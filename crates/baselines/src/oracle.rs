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

    fn join_sorted(build_keys: &[u64], probe_keys: &[u64]) -> Vec<Match> {
        let table = Oracle::build(build_keys);
        let mut result: Vec<Match> = Vec::new();
        table.probe(probe_keys, &mut result);
        result.sort(); // probe guarantees no order
        result
    }
}
