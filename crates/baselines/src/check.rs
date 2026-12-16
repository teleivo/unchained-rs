use join_table::JoinTable;

use crate::Oracle;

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
    use join_table::Match;

    use super::*;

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
}
