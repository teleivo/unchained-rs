const K: u32 = 4;
const TAG_COUNT: usize = 1820;

/// All `u16` with 4 bits set, ascending, computed at compile time.
pub static TAGS_K4: [u16; TAG_COUNT] = generate_tags_k4();

const fn generate_tags_k4() -> [u16; TAG_COUNT] {
    let mut result = [0u16; TAG_COUNT];
    let mut candidate: u16 = 0;
    let mut i = 0;
    loop {
        if candidate.count_ones() == K {
            result[i] = candidate;
            i += 1;
        }
        if candidate == u16::MAX {
            break;
        }
        candidate += 1;
    }
    assert!(i == TAG_COUNT, "TAG_COUNT must equal C(16,K)");
    result
}

/// Returns all `u16` with `k` bits set, ascending.
///
/// # Panics
///
/// If `k > 16`.
pub fn generate_tags(k: u32) -> Vec<u16> {
    assert!(k <= u16::BITS, "k must be <= 16 got {k}");
    (0u16..=u16::MAX).filter(|i| i.count_ones() == k).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn tags_k4_matches_generate_tags() {
        assert_eq!(TAGS_K4.as_slice(), generate_tags(K));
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
            let invalid: Vec<u16> = result
                .iter()
                .copied()
                .filter(|n| n.count_ones() != k)
                .collect();
            assert!(
                invalid.is_empty(),
                "k={k}: tags without exactly k bits set {invalid:?}"
            );
            let mut seen: HashSet<u16> = HashSet::new();
            let dups: Vec<u16> = result
                .iter()
                .copied()
                .filter(|n| !seen.insert(*n))
                .collect();
            assert!(dups.is_empty(), "k={k}: duplicate tags {dups:?}");
            assert_eq!(
                result.len(),
                count,
                "k={k}: expected C(16,{k}) = {count} tags"
            );
        }
    }
}
