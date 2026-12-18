/// Returns the number of directory slots for `key_count` keys: 2^⌈log2(1.125 · key_count)⌉, as
/// in the paper (§3.1, Figure 7).
///
/// The result is a power of two, so a slot is the upper bits of a hash, and the load is about 65%.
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

#[cfg(test)]
mod tests {
    use super::*;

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
