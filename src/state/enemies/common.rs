use crate::physics::integrate_kinematic;
use crate::sound_handler::Sound;
use crate::state::common::{BoundingBox, Health, Pos};
use crate::state::draw::DrawList;
use crate::state::item::{Item, ItemType};
use crate::state::map_like::{GameMap, MapLike};
use crate::state::particles::Effect;
use crate::state::update_ctx::UpdateCtx;

pub enum EnemyHitType {
    Swing,
    Stomp,
    Projectile,
}

pub enum EnemyHitResult {
    GotHit,
    DidNotHit,
}

pub enum EnemyUpdateResult {
    // Spawn an item that will be thrown towards the player (with gravity and such)
    SpawnItemThrowTowardsPlayer {
        item: Item,
    },
    /// Spawn this enemy, unless the room already has `max_in_room` enemies
    /// (counting the one asking).
    SpawnEnemy {
        enemy: Box<dyn Enemy>,
        max_in_room: usize,
    },
    /// Throw this item (its velocity already set).
    ThrowItem {
        item: Item,
    },
    /// Pick up an item it overlaps: `Game` removes the first one of these
    /// types and hands it over with `Enemy::take_item`.
    PickUpItem {
        types: &'static [ItemType],
    },
    Effect(Effect),
}

/// Ticks the attacker and the enemy freeze when a hit lands ("hitstop").
/// Only those two freeze; everything else keeps moving. 0 turns it off.
pub const HITSTOP_TICKS: u32 = 3;
/// Ticks an enemy is drawn white after being hit.
pub const HIT_FLASH_TICKS: u32 = 8;
/// Knockback after a hit: ticks, start speed (tiles per tick, sideways and
/// up) and how much of the sideways speed is left after each tick.
pub const KNOCKBACK_TICKS: u32 = 10;
pub const KNOCKBACK_VX: f32 = 0.12;
pub const KNOCKBACK_VY: f32 = -0.08;
pub const KNOCKBACK_FRICTION: f32 = 0.8;

/// Starts the hit reactions of `enemy`: hitstop and flash, and knockback in
/// direction `knock_dir` (-1 left, 1 right) if given and the enemy allows it.
pub fn react_to_hit(enemy: &mut dyn Enemy, knock_dir: Option<f32>) {
    let knockback = knock_dir.filter(|_| enemy.can_be_knocked_back());
    let feedback = enemy.feedback_mut();
    feedback.hitstop_ticks = HITSTOP_TICKS;
    feedback.flash_ticks = HIT_FLASH_TICKS;
    if let Some(dir) = knockback {
        feedback.knockback_ticks = KNOCKBACK_TICKS;
        let bb = enemy.bb_mut();
        bb.vx = dir * KNOCKBACK_VX;
        bb.vy = KNOCKBACK_VY;
    }
}

/// Runs a tick of the hitstop or knockback started by `react_to_hit`.
/// Returns true while they last: the enemy's own update is skipped, and
/// knockback moves it by physics alone.
pub fn frozen_by_hit(enemy: &mut dyn Enemy, map: &GameMap) -> bool {
    let feedback = enemy.feedback_mut();
    if feedback.hitstop_ticks > 0 {
        feedback.hitstop_ticks -= 1;
        return true;
    }
    if feedback.knockback_ticks > 0 {
        feedback.knockback_ticks -= 1;
        let res = integrate_kinematic(map, enemy.bb(), true);
        let bb = enemy.bb_mut();
        *bb = res.new_bb;
        bb.vx *= KNOCKBACK_FRICTION;
        return true;
    }
    false
}

/// Short-lived reactions to being hit, counted in ticks. `Game` runs them
/// (the enemy's own update is skipped meanwhile); the renderer draws the flash.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct HitFeedback {
    /// The enemy is frozen in place.
    pub hitstop_ticks: u32,
    /// The enemy is drawn white.
    pub flash_ticks: u32,
    /// The enemy flies back (after the hitstop): physics only, no AI.
    pub knockback_ticks: u32,
    /// The number (`Player::swing_count`) of the last swing that hit it: a
    /// swing overlaps it for several ticks but hits it once.
    pub hit_by_swing: Option<u32>,
}

/// Whether no solid tile is in the way on the segment from `a` to `b`.
pub fn line_of_sight(map: &GameMap, a: &Pos, b: &Pos) -> bool {
    const STEP: f32 = 0.25;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let steps = ((dx * dx + dy * dy).sqrt() / STEP).ceil().max(1.0) as i32;
    (0..=steps).all(|i| {
        let t = i as f32 / steps as f32;
        let (x, y) = (a.x + dx * t, a.y + dy * t);
        !map.is_solid_at_tile(x.floor() as i32, y.floor() as i32)
    })
}

/// Whether there is no ground (solid or a platform) just ahead of a box
/// walking `step` tiles a tick towards the right (`goes_right`) or left:
/// a walker that turns there never walks off a ledge.
pub fn ledge_ahead(map: &GameMap, bb: &BoundingBox, goes_right: bool, step: f32) -> bool {
    let front = if goes_right {
        bb.x + bb.w + step
    } else {
        bb.x - step
    };
    let tx = front.floor() as i32;
    let below = (bb.y + bb.h + 0.01).floor() as i32;
    !map.is_solid_at_tile(tx, below) && !map.is_platform_at(tx, below)
}

/// Whether something landing around column `x` (tiles), coming down from
/// feet height `feet_y`, lands safely: on solid ground or a platform within
/// `max_drop` tiles below, with no spikes there. A hopping enemy checks this
/// first, so it never hops into a spike pit or off a big drop.
pub fn safe_landing(map: &GameMap, x: f32, feet_y: f32, max_drop: i32) -> bool {
    let tx = x.floor() as i32;
    let start = (feet_y - 0.5).floor() as i32;
    for ty in start..=start + max_drop {
        if map.is_solid_at_tile(tx, ty) {
            // Landed on top of this tile (unless it is the start row: a wall).
            return ty > start && !map.is_spikes_at(tx, ty - 1);
        }
        if map.is_platform_at(tx, ty) && ty > start {
            return !map.is_spikes_at(tx, ty - 1);
        }
    }
    false
}

/// Whether a hop of `bb` about `distance` tiles sideways (`sign` -1 left,
/// 1 right) lands safely (see `safe_landing`, at most `max_drop` lower). A
/// wall in the way cuts the hop short: it lands at the wall's foot.
pub fn hop_lands_safely(
    map: &GameMap,
    bb: &BoundingBox,
    sign: f32,
    distance: f32,
    max_drop: i32,
) -> bool {
    let row = (bb.y + bb.h - 0.5).floor() as i32;
    let start = bb.center().x;
    let mut end = start + sign * distance;
    // Stop before the first wall on the way (checked a tile at a time).
    let mut x = start;
    while (end - x) * sign > 0.0 {
        let next = x + sign * 0.5_f32.min((end - x).abs());
        if map.is_solid_at_tile((next + sign * bb.w / 2.0).floor() as i32, row) {
            end = x;
            break;
        }
        x = next;
    }
    let feet = bb.y + bb.h;
    let half = bb.w / 2.0 - 0.01;
    safe_landing(map, end - half, feet, max_drop) && safe_landing(map, end + half, feet, max_drop)
}

/// Whether the floor is solid (or a platform) and free of spikes all the way
/// between columns `from_x` and `to_x` (tiles) under feet height `feet_y`:
/// a charge along it won't fall or end on spikes before reaching `to_x`.
pub fn floor_continues(map: &GameMap, from_x: f32, to_x: f32, feet_y: f32) -> bool {
    let below = (feet_y + 0.01).floor() as i32;
    let row = below - 1;
    let (a, b) = (
        from_x.min(to_x).floor() as i32,
        from_x.max(to_x).floor() as i32,
    );
    (a..=b).all(|tx| {
        (map.is_solid_at_tile(tx, below) || map.is_platform_at(tx, below))
            && !map.is_spikes_at(tx, row)
    })
}

/// Enemies only hurt the player with their body minus this much on every
/// side (2 px), so just touching an enemy's outline doesn't hurt.
pub const ENEMY_DAMAGE_INSET: f32 = 2.0 / 16.0;

pub trait Enemy {
    fn bb(&self) -> &BoundingBox;
    fn bb_mut(&mut self) -> &mut BoundingBox;
    fn feedback(&self) -> &HitFeedback;
    fn feedback_mut(&mut self) -> &mut HitFeedback;
    /// Whether hits push the enemy back.
    fn can_be_knocked_back(&self) -> bool {
        true
    }

    /// The part of the enemy that hurts the player on contact. Stomps and
    /// player attacks use the full `bb`.
    fn damage_box(&self) -> BoundingBox {
        self.bb().inset(ENEMY_DAMAGE_INSET)
    }

    /// The boxes swings and thrown items hit, for an enemy made of several
    /// parts that each take their own hits (`maybe_got_hit_at` says which).
    /// `bb` is still the enemy's position (its room, the stomp).
    fn parts(&self) -> Vec<BoundingBox> {
        vec![*self.bb()]
    }
    /// The boxes that hurt the player on contact.
    fn damage_boxes(&self) -> Vec<BoundingBox> {
        vec![self.damage_box()]
    }
    /// A hit on part `part` (an index into `parts`).
    fn maybe_got_hit_at(&mut self, _part: usize, hit_type: EnemyHitType) -> EnemyHitResult {
        self.maybe_got_hit(hit_type)
    }
    /// Whether the whole enemy flashes white when hit. One made of parts may
    /// flash only the part that was hit.
    fn flashes_whole_body(&self) -> bool {
        true
    }
    /// `player` is the player's bounding box, for enemies that react to the player.
    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult>;

    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult;
    fn maybe_damage_player(&self) -> Option<u32>;
    /// Called when the enemy's touch has just hurt the player (`player`:
    /// their box), e.g. to bounce off them.
    fn hit_player(&mut self, _player: &BoundingBox) {}
    fn draw(&self, out: &mut DrawList);

    fn should_remove(&self) -> bool;
    /// Dies at once, whatever its health (e.g. on spikes). `Game` removes it
    /// with a burst of particles.
    fn kill(&mut self);
    fn get_health(&self) -> Health;

    /// Whether the enemy shrugs off this hit from something at `from_x` (the
    /// attacker's center), e.g. an armored front. `Game` then plays a clink:
    /// a blocked stomp still bounces the player, without hurting them.
    fn blocks_hit(&self, _hit_type: &EnemyHitType, _from_x: f32) -> bool {
        false
    }

    /// Called before `update` with the items lying around, for enemies that
    /// use them.
    fn notice_items(&mut self, _items: &[Item]) {}

    /// Receives an item it asked for with `EnemyUpdateResult::PickUpItem`.
    fn take_item(&mut self, _item: Item) {}

    /// Items the enemy lets go of (e.g. one it carried when hit, or coins
    /// when it dies). `Game` asks every tick, after the hits, and also
    /// before removing a dead enemy.
    fn take_dropped_items(&mut self) -> Vec<Item> {
        vec![]
    }

    /// Whether the enemy keeps its room's doors closed. A disguised enemy
    /// doesn't (closing doors would give it away).
    fn keeps_doors_closed(&self) -> bool {
        true
    }

    /// A short name of the enemy's current state, for tests and debugging
    /// (e.g. "crouching"). Empty if the enemy doesn't say.
    fn debug_state(&self) -> &'static str {
        ""
    }

    /// Spawned in a flipped room (`Room::flipped`): one that starts facing
    /// or walking one way turns the other way, so the room plays mirrored.
    fn flip_facing(&mut self) {}

    /// An enemy that turns into an item (e.g. curling up when stomped)
    /// returns it here; `Game` then replaces the enemy with the item
    /// (no death burst). Called once per tick, after the hits.
    fn take_item_form(&mut self) -> Option<Item> {
        None
    }

    /// The item the enemy becomes when the player picks it up (Down + X
    /// while touching it), if it can be picked up now (e.g. a helpless
    /// one). `Game` then removes the enemy and hands the item over.
    fn carried_form(&self) -> Option<Item> {
        None
    }

    fn should_render_health_bar(&self) -> bool {
        true
    }
    /// Health bars to draw: each a box to draw it above and how full it is.
    fn health_bars(&self) -> Vec<(BoundingBox, f32)> {
        let health = self.get_health().ratio();
        if health < 1.0 && self.should_render_health_bar() && !self.should_remove() {
            vec![(*self.bb(), health)]
        } else {
            vec![]
        }
    }
    fn maybe_got_hit_with_sound(
        &mut self,
        part: usize,
        hit_type: EnemyHitType,
        ctx: &mut UpdateCtx,
    ) -> EnemyHitResult {
        match self.maybe_got_hit_at(part, hit_type) {
            EnemyHitResult::DidNotHit => EnemyHitResult::DidNotHit,
            EnemyHitResult::GotHit => {
                ctx.sound.play(Sound::EnemyHit);
                EnemyHitResult::GotHit
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;

    fn map(rows: &[&str]) -> GameMap {
        GameMap::from_single_room(Room::from_ascii(0, 0, rows))
    }

    /// A 10 px box standing on the floor at y 4 with its center at `x`.
    fn standing_at(x: f32) -> BoundingBox {
        let w = 10.0 / 16.0;
        BoundingBox {
            x: x - w / 2.0,
            y: 4.0 - w,
            w,
            h: w,
            vx: 0.0,
            vy: 0.0,
        }
    }

    const ROOM: &[&str] = &[
        "################",
        "#..............#",
        "#..............#",
        "#..............#",
        "######AA###..###",
        "################",
        "################",
    ];

    #[test]
    fn a_hop_onto_floor_is_safe_but_not_into_spikes() {
        let m = map(ROOM);
        // From x 2.5 three tiles right: x 5.5, floor.
        assert!(hop_lands_safely(&m, &standing_at(2.5), 1.0, 3.0, 4));
        // From x 3.5 three and a half right: x 7, the spikes at 6-7.
        assert!(!hop_lands_safely(&m, &standing_at(3.5), 1.0, 3.5, 4));
        // Into the pit at 11-12 (a drop of 2 onto stone): safe within 4,
        // not within 1.
        assert!(hop_lands_safely(&m, &standing_at(9.0), 1.0, 3.0, 4));
        assert!(!hop_lands_safely(&m, &standing_at(9.0), 1.0, 3.0, 1));
    }

    #[test]
    fn a_hop_stops_at_a_wall() {
        let m = map(ROOM);
        // From x 13.5 right: the wall at 15 stops it on the floor.
        assert!(hop_lands_safely(&m, &standing_at(13.5), 1.0, 3.4, 4));
        // From x 2 left: the wall at 0.
        assert!(hop_lands_safely(&m, &standing_at(2.0), -1.0, 3.4, 4));
    }

    #[test]
    fn the_floor_continues_unless_there_is_a_gap_or_spikes() {
        let m = map(ROOM);
        assert!(floor_continues(&m, 1.5, 5.5, 4.0));
        assert!(!floor_continues(&m, 1.5, 8.5, 4.0), "spikes");
        assert!(!floor_continues(&m, 9.5, 13.5, 4.0), "a gap");
    }
}
