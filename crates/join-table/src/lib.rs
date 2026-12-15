/// A hash table for joins: built once from the build side's keys, then probed in batches.
///
/// A row number is a key's position in the `keys` slice it was passed in.
pub trait JoinTable {
    /// Builds the table from `keys`, which may contain duplicates.
    fn build(keys: &[u64]) -> Self;

    /// Appends a `(probe row, build row)` pair to `out` for every match, in no particular order.
    fn probe(&self, keys: &[u64], out: &mut Vec<(u32, u32)>);
}
