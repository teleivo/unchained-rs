use std::arch::x86_64::_mm_crc32_u64;

#[cfg(not(target_feature = "sse4.2"))]
compile_error!("unchained needs SSE4.2, enable it with -C target-feature=+sse4.2");

/// Hashes a 64-bit key using two CRC32 instructions and a multiplication, see Figure 8 in the
/// paper.
///
/// The upper bits select the directory slot, the upper 11 of the lower 32 bits select the Bloom
/// filter tag.
///
/// Different keys can have the same hash, so always compare the keys too. There are only 2^32
/// distinct hashes, not 2^64: the two CRCs of a key always differ by the same constant (XOR), so
/// the second one adds no information.
pub(crate) fn hash64(key: u64) -> u64 {
    // Arbitrary but different, the paper gives no values. SEED1 is the usual CRC32 start value,
    // SEED2 is the one used in https://github.com/TimoKersten/db-engine-paradigms.
    const SEED1: u32 = 0xFFFF_FFFF;
    const SEED2: u32 = 0x04C1_1DB7;
    const K: u64 = 0x2545F4914F6CDD1D; // mixing constant
    // SAFETY: the compile_error above rejects builds without SSE4.2.
    let (crc1, crc2) = unsafe {
        (
            _mm_crc32_u64(u64::from(SEED1), key),
            _mm_crc32_u64(u64::from(SEED2), key),
        )
    };
    let upper = crc2 << 32;
    let combined = crc1 | upper;
    combined.wrapping_mul(K)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::tags::{TAG_INDEX_BITS, tag_index};

    use super::*;

    #[test]
    fn sequential_keys_have_unique_hashes() {
        let mut seen = HashSet::new();
        assert_eq!(
            (0..100_000u64).find(|k| !seen.insert(hash64(*k))),
            None,
            "left is the first key whose hash was already seen"
        );
    }

    #[test]
    fn sequential_keys_spread_over_slots() {
        let mut slots = [0usize; 1 << 10];
        (0..100_000u64)
            .map(hash64)
            .map(|h| h >> 54)
            .for_each(|slot| slots[slot as usize] += 1);
        assert_eq!(
            slots.iter().position(|count| *count == 0),
            None,
            "left is the first empty slot"
        );
        let average = slots.iter().sum::<usize>() / slots.len();
        assert_eq!(
            slots
                .iter()
                .enumerate()
                .find(|(_i, count)| **count > 2 * average),
            None,
            "left is the first (slot, count) with more than twice the average count"
        );
    }

    #[test]
    fn sequential_keys_spread_over_tags() {
        let mut tags = [0usize; 1 << TAG_INDEX_BITS];
        (0..100_000u64)
            .map(hash64)
            .map(tag_index)
            .for_each(|index| tags[index] += 1);
        assert_eq!(
            tags.iter().position(|count| *count == 0),
            None,
            "left is the first unused tag index"
        );
        let average = tags.iter().sum::<usize>() / tags.len();
        assert_eq!(
            tags.iter()
                .enumerate()
                .find(|(_i, count)| **count > 2 * average),
            None,
            "left is the first (tag index, count) with more than twice the average count"
        );
    }
}
