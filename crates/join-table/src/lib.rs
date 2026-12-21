/// A hash table for joins: built once from the build side's keys, then probed in batches.
///
/// A row number is a key's position in the `keys` slice it was passed in.
pub trait JoinTable {
    /// Builds the table from `keys`, which may contain duplicates.
    ///
    /// # Panics
    ///
    /// If there are more than `u32::MAX` keys.
    fn build(keys: &[u64]) -> Self;

    /// Replaces the contents of `out` with every [`Match`], in no particular order.
    ///
    /// Reuse `out` between calls to avoid allocating.
    ///
    /// # Panics
    ///
    /// If there are more than `u32::MAX` keys.
    fn probe(&self, keys: &[u64], out: &mut Vec<Match>);
}

/// A probe row and a build row with the same key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Match {
    pub probe_row: u32,
    pub build_row: u32,
}
