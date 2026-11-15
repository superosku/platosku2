//! What each floor of a run is like.

use std::ops::RangeInclusive;

/// The settings of one floor. Later this can hold the enemy difficulty, the
/// rooms to use, the theme and so on.
#[derive(Debug, Clone, PartialEq)]
pub struct FloorConfig {
    /// How many rooms the map has, including the start and exit rooms. The
    /// generator picks one at random and can end up with fewer if rooms don't fit.
    pub room_count: RangeInclusive<usize>,
}

impl FloorConfig {
    /// Floor 1 has 5-7 rooms, and each floor after it one more, up to 8-10.
    pub fn for_floor(floor: u32) -> FloorConfig {
        let extra = floor.saturating_sub(1).min(3) as usize;
        FloorConfig {
            room_count: 5 + extra..=7 + extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors_grow_until_floor_four() {
        assert_eq!(FloorConfig::for_floor(1).room_count, 5..=7);
        assert_eq!(FloorConfig::for_floor(2).room_count, 6..=8);
        assert_eq!(FloorConfig::for_floor(4).room_count, 8..=10);
        assert_eq!(FloorConfig::for_floor(100).room_count, 8..=10);
    }
}
