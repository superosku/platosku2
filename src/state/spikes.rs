//! Spikes (`OverlayTile::Spikes` and `LadderSpikes`): the rule for when they
//! kill. The player and enemies use the same rule; `Game::update` applies it.

use crate::state::common::BoundingBox;
use crate::state::map_like::MapLike;

/// The spikes fill the lower half of their tile (8 px): the tips are this far
/// below the top of the tile.
pub const SPIKE_TOP: f32 = 0.5;
/// A creature's box must reach this far into a spike tile sideways (1 px)
/// to land on its spikes, so a box that only touches the tile's edge is safe.
pub const SPIKE_SIDE_MARGIN: f32 = 1.0 / 16.0;

/// The deadly part of the spike tile `(tx, ty)`: its lower half.
pub fn spike_box(tx: i32, ty: i32) -> BoundingBox {
    BoundingBox {
        x: tx as f32,
        y: ty as f32 + SPIKE_TOP,
        w: 1.0,
        h: 1.0 - SPIKE_TOP,
        vx: 0.0,
        vy: 0.0,
    }
}

/// **The spike rule:** whether a creature that moved from `before` to `after`
/// this tick landed on spikes (and dies).
///
/// - It must be **falling**: `before.vy > 0`, the speed it had going into the
///   tick, before this tick's physics (which zeroes `vy` on landing).
/// - Its feet (the bottom of its box) went down **into a spike box** during the
///   tick: from above the box's bottom to below the spike tips, so a fall faster
///   than the spikes are high (terminal velocity is 0.9 tiles per tick) can't
///   skip them.
/// - Sideways, its box after the move overlaps the spike tile by more than
///   [`SPIKE_SIDE_MARGIN`].
///
/// So standing, walking or crouching in spikes (`vy == 0`), and jumping up out
/// of them, are safe; landing on them from a jump or a fall isn't. Callers
/// decide who can fall at all (the player on a ladder can't).
pub fn lands_on_spikes(map: &dyn MapLike, before: &BoundingBox, after: &BoundingBox) -> bool {
    if before.vy <= 0.0 {
        return false;
    }
    let old_feet = before.y + before.h;
    let new_feet = after.y + after.h;
    if new_feet <= old_feet {
        return false;
    }
    let left = after.x + SPIKE_SIDE_MARGIN;
    let right = after.x + after.w - SPIKE_SIDE_MARGIN;
    if right <= left {
        return false;
    }
    // Every tile the feet passed through (or touched) this tick.
    let (tx0, tx1) = (left.floor() as i32, right.floor() as i32);
    let (ty0, ty1) = (old_feet.floor() as i32, new_feet.floor() as i32);
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            if !map.is_spikes_at(tx, ty) {
                continue;
            }
            let spikes = spike_box(tx, ty);
            let overlaps_sideways = left < spikes.x + spikes.w && right > spikes.x;
            let feet_reached = new_feet > spikes.y && old_feet < spikes.y + spikes.h;
            if overlaps_sideways && feet_reached {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;

    /// Spikes in a one-tile pit at (2, 2); the floor is at y = 2.
    fn pit() -> Room {
        Room::from_ascii(
            0,
            0,
            &[
                "#####", //
                "#...#", //
                "##A##", //
                "#####",
            ],
        )
    }

    fn bb(x: f32, feet: f32, vy: f32) -> BoundingBox {
        let h = 13.0 / 16.0;
        BoundingBox {
            x,
            y: feet - h,
            w: 9.0 / 16.0,
            h,
            vx: 0.0,
            vy,
        }
    }

    #[test]
    fn falling_into_the_spikes_kills() {
        let map = pit();
        assert!(lands_on_spikes(
            &map,
            &bb(2.2, 2.45, 0.1),
            &bb(2.2, 2.55, 0.1)
        ));
    }

    #[test]
    fn a_fall_through_the_whole_spike_box_in_one_tick_kills() {
        let map = pit();
        // From above the floor to the bottom of the pit.
        assert!(lands_on_spikes(
            &map,
            &bb(2.2, 1.9, 0.9),
            &bb(2.2, 2.999, 0.0)
        ));
    }

    #[test]
    fn feet_above_the_tips_are_safe() {
        let map = pit();
        assert!(!lands_on_spikes(
            &map,
            &bb(2.2, 2.4, 0.1),
            &bb(2.2, 2.5, 0.1)
        ));
    }

    #[test]
    fn standing_or_rising_in_the_spikes_is_safe() {
        let map = pit();
        assert!(!lands_on_spikes(
            &map,
            &bb(2.2, 2.999, 0.0),
            &bb(2.3, 2.999, 0.0)
        ));
        assert!(!lands_on_spikes(
            &map,
            &bb(2.2, 2.9, -0.1),
            &bb(2.2, 2.8, -0.1)
        ));
    }

    #[test]
    fn the_side_margin_is_one_pixel() {
        let map = pit();
        let px = 1.0 / 16.0;
        let w = 9.0 / 16.0;
        // Right edge 1 px into the spike tile: safe; 2 px: dies.
        let x = 2.0 - w + px;
        assert!(!lands_on_spikes(&map, &bb(x, 2.4, 0.2), &bb(x, 2.6, 0.2)));
        let x = 2.0 - w + 2.0 * px;
        assert!(lands_on_spikes(&map, &bb(x, 2.4, 0.2), &bb(x, 2.6, 0.2)));
    }
}
