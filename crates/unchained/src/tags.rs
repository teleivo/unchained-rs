const TAG_BITS_SET: u32 = 4;
pub(crate) const TAG_INDEX_BITS: u32 = 11;
const TAG_COUNT: usize = 1 << TAG_INDEX_BITS;
const TAG_COUNT_UNIQUE: usize = 1820;
const TAG_PADDING_STRIDE: usize = 8;

/// Returns whether `filter` has every bit of the tag of `hash` set, see Figure 6 in the paper.
///
/// `false` means no hash with this tag was added. `true` means one may have been.
pub(crate) fn could_contain(filter: u16, hash: u64) -> bool {
    (tag(hash) & !filter) == 0
}

/// Returns the Bloom filter tag for `hash`.
pub(crate) fn tag(hash: u64) -> u16 {
    TAGS[tag_index(hash)]
}

/// Returns the index into [`TAGS`] for `hash`: the upper 11 of its lower 32 bits.
pub(crate) fn tag_index(hash: u64) -> usize {
    ((hash as u32) >> (32 - TAG_INDEX_BITS)) as usize
}

/// Bloom filter tags with 4 of 16 bits set, indexed by 11 hash bits.
///
/// All 1820 unique tags, then every 8th one again to fill 2048 slots. The paper pads with random
/// tags; an even spread gives about the same false-positive rate without a PRNG.
static TAGS: [u16; TAG_COUNT] = tags_padded();

/// All `u16` with 4 bits set, ascending, computed at compile time.
static TAGS_UNIQUE: [u16; TAG_COUNT_UNIQUE] = tags_unique();

const fn tags_padded() -> [u16; TAG_COUNT] {
    let mut result = [0u16; TAG_COUNT];
    let mut i = 0;
    while i < TAG_COUNT_UNIQUE {
        result[i] = TAGS_UNIQUE[i];
        i += 1;
    }
    let mut j = 0;
    while i < TAG_COUNT {
        result[i] = TAGS_UNIQUE[j];
        i += 1;
        j += TAG_PADDING_STRIDE;
    }
    result
}

const fn tags_unique() -> [u16; TAG_COUNT_UNIQUE] {
    let mut result = [0u16; TAG_COUNT_UNIQUE];
    let mut candidate: u16 = 0;
    let mut i = 0;
    loop {
        if candidate.count_ones() == TAG_BITS_SET {
            result[i] = candidate;
            i += 1;
        }
        if candidate == u16::MAX {
            break;
        }
        candidate += 1;
    }
    assert!(
        i == TAG_COUNT_UNIQUE,
        "TAG_COUNT_UNIQUE must equal C(16,TAG_BITS_SET)"
    );
    result
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use hash::crc_hash;

    use super::*;

    #[test]
    fn empty_filter_contains_nothing() {
        assert_eq!(
            (0..100_000u64)
                .map(crc_hash)
                .position(|hash| could_contain(0, hash)),
            None,
            "left is the first key whose hash an empty filter contains"
        );
    }

    #[test]
    fn filter_of_one_hash_contains_it() {
        assert_eq!(
            (0..100_000u64)
                .map(crc_hash)
                .position(|hash| !could_contain(tag(hash), hash)),
            None,
            "left is the first key whose hash a filter of its own tag does not contain"
        );
    }

    #[test]
    fn filter_contains_every_hash_added() {
        let hashes = (0..100_000u64).map(crc_hash).collect::<Vec<u64>>();
        let mut pairs = hashes.chunks(4).flat_map(|chunk| {
            let filter = chunk.iter().fold(0u16, |acc, &hash| acc | tag(hash));
            chunk.iter().map(move |&hash| (filter, hash))
        });

        assert_eq!(
            pairs.position(|(filter, hash)| !could_contain(filter, hash)),
            None,
            "left is the first key whose hash the filter of its 4-hash chunk does not contain"
        );
    }

    #[test]
    fn filter_missing_one_tag_bit_does_not_contain() {
        assert_eq!(
            (0..100_000u64)
                .map(crc_hash)
                .flat_map(|hash| {
                    let tag = tag(hash);
                    let mut missing_filters = Vec::with_capacity(TAG_BITS_SET as usize);
                    let mut rest = tag;
                    while rest > 0 {
                        let bit = 1 << rest.trailing_zeros();
                        let missing = tag ^ bit;
                        rest ^= bit;
                        missing_filters.push(missing);
                    }
                    missing_filters
                        .into_iter()
                        .map(move |filter| (filter, hash))
                })
                .position(|(filter, hash)| could_contain(filter, hash)),
            None,
            "left / TAG_BITS_SET is the first key accepted by a filter missing one of its tag bits"
        );
    }

    #[test]
    fn pads_unique_tags_to_2048() {
        let result = &TAGS;
        assert_eq!(TAGS_UNIQUE.as_slice(), &result[..TAG_COUNT_UNIQUE]);
        let dups = duplicates(&result[TAG_COUNT_UNIQUE..]);
        assert!(
            dups.is_empty(),
            "duplicate tags in remaining elements {dups:?}"
        );
        let invalid: Vec<u16> = result[TAG_COUNT_UNIQUE..]
            .iter()
            .copied()
            .filter(|i| !TAGS_UNIQUE.contains(i))
            .collect();
        assert!(
            invalid.is_empty(),
            "extra tags are not tags from the 1820 base {invalid:?}"
        );
    }

    fn duplicates(tags: &[u16]) -> Vec<u16> {
        let mut seen: HashSet<u16> = HashSet::new();
        tags.iter().copied().filter(|n| !seen.insert(*n)).collect()
    }

    #[test]
    fn unique_tags_match_generate_tags() {
        assert_eq!(TAGS_UNIQUE.as_slice(), generate_tags(TAG_BITS_SET));
    }

    /// Returns all `u16` with `k` bits set, ascending.
    ///
    /// # Panics
    ///
    /// If `k > 16`.
    fn generate_tags(k: u32) -> Vec<u16> {
        assert!(k <= u16::BITS, "k must be <= 16 got {k}");
        (0u16..=u16::MAX).filter(|i| i.count_ones() == k).collect()
    }

    #[test]
    #[should_panic(expected = "k must be <= 16 got 17")]
    fn panics_when_k_exceeds_16() {
        generate_tags(17);
    }

    #[test]
    fn generates_all_u16_with_k_bits_set() {
        // Binomial coefficients C(16,k) for k in 0..=16
        let expected_counts: [usize; 17] = [
            1, 16, 120, 560, 1820, 4368, 8008, 11440, 12870, 11440, 8008, 4368, 1820, 560, 120, 16,
            1,
        ];
        assert_eq!(
            expected_counts.iter().sum::<usize>(),
            1 << 16,
            "each u16 has some k, so counts must sum to 2^16"
        );
        // For every k in 0..=16: tags have k bits set, are unique, and number C(16,k).
        // Together this proves the result is exactly all u16 with k bits set.
        for (k, &count) in (0u32..).zip(&expected_counts) {
            let result = generate_tags(k);
            let invalid = without_k_bits(k, &result);
            assert!(
                invalid.is_empty(),
                "k={k}: tags without exactly k bits set {invalid:?}"
            );
            let dups = duplicates(&result);
            assert!(dups.is_empty(), "k={k}: duplicate tags {dups:?}");
            assert_eq!(
                result.len(),
                count,
                "k={k}: expected C(16,{k}) = {count} tags"
            );
        }
    }

    fn without_k_bits(k: u32, result: &[u16]) -> Vec<u16> {
        result
            .iter()
            .copied()
            .filter(|n| n.count_ones() != k)
            .collect()
    }

    #[test]
    fn sequential_keys_spread_over_tags() {
        for key_shift in [0, 32] {
            let mut tags = [0usize; 1 << TAG_INDEX_BITS];
            (0..100_000u64)
                .map(|i| crc_hash(i << key_shift))
                .map(tag_index)
                .for_each(|index| tags[index] += 1);
            assert_eq!(
                tags.iter().position(|count| *count == 0),
                None,
                "key_shift={key_shift}: left is the first unused tag index"
            );
            let average = tags.iter().sum::<usize>() / tags.len();
            assert_eq!(
                tags.iter()
                    .enumerate()
                    .find(|(_i, count)| **count > 2 * average),
                None,
                "key_shift={key_shift}: left is the first (tag index, count) with more than twice \
                 the average count"
            );
        }
    }
}
