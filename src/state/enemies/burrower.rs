use crate::physics::EPS;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::item::{Item, ItemType};
use crate::state::map_like::{BaseTile, GameMap, MapLike};
use crate::state::particles::{BURROWER_COLORS, Effect};
use crate::state::update_ctx::{GameRng, UpdateCtx};
use rand::Rng;

#[derive(PartialEq, Debug)]
enum BurrowerAnimationState {
    Wiggling,
    Burbing,
    BurrowingUp,
    BurrowingDown,
    Digging,
    Hidden,
}

impl AnimationConfig for BurrowerAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            BurrowerAnimationState::Wiggling => AnimationConfigResult::new(0, 3, 10),
            BurrowerAnimationState::Burbing => AnimationConfigResult::new_no_loop(4, 6, 8),
            BurrowerAnimationState::BurrowingUp => {
                AnimationConfigResult::new_reverse_no_loop(7, 12, COMING_UP_TICKS / 6)
            }
            BurrowerAnimationState::BurrowingDown => AnimationConfigResult::new_no_loop(7, 12, 6),
            BurrowerAnimationState::Digging => AnimationConfigResult::new(13, 16, 6),
            BurrowerAnimationState::Hidden => AnimationConfigResult::new(0, 1, 10), // Should not be drawn
        }
    }
}

pub struct Burrower {
    bb: BoundingBox,
    feedback: HitFeedback,
    animation_handler: AnimationHandler<BurrowerAnimationState>,
    frames_remaining: u32,
    health: Health,
    immunity_frames: u32,
}

// The burrower asks the player to keep an eye on the ground. It digs under
// the floor (dirt flies: the tell), comes up quickly a few tiles from the
// player (never where it went down), spits at them, wiggles for a while and
// goes back down. It can only be hit while it is out.

const BURROWING_DOWN_FRAMES: u32 = 30;
/// How often a digging burrower throws up dirt.
const DIRT_EVERY_TICKS: u32 = 6;
/// Ticks it digs before coming up the first time, at its own spot.
const FIRST_DIGGING_TICKS: u32 = 100;
/// Ticks it digs (the tell, dirt flying) before coming up again.
pub const DIGGING_TICKS: u32 = 50;
/// Ticks it takes to come up out of the ground (its animation: 6 frames).
pub const COMING_UP_TICKS: u32 = 18;
/// Ticks it stays out wiggling after spitting: a moment, then it goes down.
pub const WIGGLE_TICKS: u32 = 50;
/// Hits it takes (only while it is out).
pub const HEALTH: u32 = 4;
/// Ticks it stays hidden underground (nothing to see) before it moves.
pub const HIDDEN_TICKS: u32 = 15;
/// It comes up at least this far (tiles, sideways) from where it went down.
pub const MIN_MOVE: f32 = 2.5;
/// It comes up at least this far (tiles, sideways) from the player's center,
/// so never right under them...
pub const SURFACE_MIN_DX: f32 = 2.0;
/// ... and at most this far, so the player can't wait it out far away.
pub const SURFACE_MAX_DX: f32 = 4.5;
/// Free tiles it needs above the tile it comes up in (not under a low
/// ceiling).
pub const SURFACE_HEADROOM: i32 = 2;
/// It comes up on about the player's level: at most this far above or below
/// the player's feet (tiles).
const SURFACE_MAX_DY: f32 = 1.5;

impl Burrower {
    pub fn new(x: f32, y: f32) -> Self {
        Burrower {
            bb: BoundingBox {
                x,
                y,
                w: 8.0 / 16.0,
                h: 10.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            frames_remaining: FIRST_DIGGING_TICKS,
            animation_handler: AnimationHandler::new(BurrowerAnimationState::Digging),
            health: Health::new(HEALTH),
            immunity_frames: 0,
        }
    }
}

fn find_random_close_floor_pos_at_room_here(
    current_pos: &BoundingBox,
    map: &GameMap,
    rng: &mut GameRng,
) -> Option<BoundingBox> {
    let center = current_pos.get_center();

    let current_room = map.get_room_at(center.x, center.y)?;

    let current_x = center.x.floor() as i32;
    let current_y = center.y.floor() as i32;

    for _ in 0..50 {
        let x_diff = rng.random_range(-10..10);
        let y_diff = rng.random_range(-10..10);

        let new_x = current_x + x_diff;
        let new_y = current_y + y_diff;

        if let Some(new_room) = map.get_room_at(new_x as f32 + 0.5, new_y as f32 + 0.5) {
            if new_room.0 != current_room.0 {
                continue;
            }
        } else {
            continue;
        }

        if !is_floor_spot(map, new_x, new_y) || (new_x as f32 + 0.5 - center.x).abs() < MIN_MOVE {
            continue;
        }

        let mut new_bounding_box = *current_pos;
        new_bounding_box.x =
            new_x as f32 + EPS + rng.random_range(0.0..1.0 - new_bounding_box.w - 2.0 * EPS);
        new_bounding_box.y = new_y as f32 - EPS + (1.0 - new_bounding_box.h);

        return Some(new_bounding_box);
    }

    None
}

/// Whether the burrower can come up at tile `(x, y)`: an empty tile with
/// `SURFACE_HEADROOM` free tiles above it (one-way platforms are fine: its
/// shots go through them), on stone (it digs through dirt and stone, not
/// wooden floors), without spikes (it never falls, so they wouldn't hurt it,
/// but it would look wrong).
fn is_floor_spot(map: &GameMap, x: i32, y: i32) -> bool {
    !map.is_solid_at_tile(x, y)
        && (1..=SURFACE_HEADROOM).all(|up| !map.is_solid_at_tile(x, y - up))
        && map.get_at(x, y + 1).0 == BaseTile::Stone
        && !map.is_spikes_at(x, y)
}

/// A random floor spot in the burrower's room, `SURFACE_MIN_DX` to
/// `SURFACE_MAX_DX` to the side of the player and about on their level, at
/// least `MIN_MOVE` from where it is now. If there is none that close to
/// the player, one of the closest further away.
fn floor_pos_near_player(
    current_pos: &BoundingBox,
    player: &BoundingBox,
    map: &GameMap,
    rng: &mut GameRng,
) -> Option<BoundingBox> {
    let center = current_pos.get_center();
    let (room_index, room) = map.get_room_at(center.x, center.y)?;
    let (rx, ry) = room.get_pos();
    let them = player.center();
    let feet = player.y + player.h;
    // (x, y, sideways distance from the player in whole tiles)
    let mut spots = Vec::new();
    for y in ry..ry + room.h as i32 {
        for x in rx..rx + room.w as i32 {
            let dx = (x as f32 + 0.5 - them.x).abs();
            let dy = (y as f32 + 1.0 - feet).abs();
            let moved = (x as f32 + 0.5 - center.x).abs();
            if dx >= SURFACE_MIN_DX
                && moved >= MIN_MOVE
                && dy <= SURFACE_MAX_DY
                && is_floor_spot(map, x, y)
                && map
                    .get_room_at(x as f32 + 0.5, y as f32 + 0.5)
                    .is_some_and(|(i, _)| i == room_index)
            {
                spots.push((x, y, (dx - SURFACE_MAX_DX).max(0.0).ceil() as i32));
            }
        }
    }
    let closest = spots.iter().map(|s| s.2).min()?;
    spots.retain(|s| s.2 == closest);
    let (x, y, _) = spots[rng.random_range(0..spots.len())];
    let mut bb = *current_pos;
    bb.x = x as f32 + (1.0 - bb.w) / 2.0;
    bb.y = y as f32 - EPS + (1.0 - bb.h);
    Some(bb)
}

impl Enemy for Burrower {
    fn bb(&self) -> &BoundingBox {
        &self.bb
    }

    fn bb_mut(&mut self) -> &mut BoundingBox {
        &mut self.bb
    }

    fn feedback(&self) -> &HitFeedback {
        &self.feedback
    }

    fn feedback_mut(&mut self) -> &mut HitFeedback {
        &mut self.feedback
    }

    fn particle_colors(&self) -> &'static [[f32; 4]] {
        BURROWER_COLORS
    }

    /// It sits in its hole.
    fn can_be_knocked_back(&self) -> bool {
        false
    }

    fn debug_state(&self) -> &'static str {
        match self.animation_handler.current_state() {
            BurrowerAnimationState::Wiggling => "wiggling",
            BurrowerAnimationState::Burbing => "spitting",
            BurrowerAnimationState::BurrowingUp => "coming_up",
            BurrowerAnimationState::BurrowingDown => "going_down",
            BurrowerAnimationState::Digging => "digging",
            BurrowerAnimationState::Hidden => "hidden",
        }
    }

    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        let mut update_results = Vec::new();
        self.immunity_frames = self.immunity_frames.saturating_sub(1);

        if self.frames_remaining == 0 {
            match self.animation_handler.current_state() {
                BurrowerAnimationState::BurrowingUp => {
                    self.frames_remaining = 30;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::Burbing);
                }
                BurrowerAnimationState::Burbing => {
                    let projectile = Item::new(
                        self.bb.x + self.bb.w / 2.0,
                        self.bb.y + self.bb.w / 2.0, // Use the w (not h) here to center at "head circle"
                        ItemType::GreenProjectile,
                    );

                    update_results
                        .push(EnemyUpdateResult::SpawnItemThrowTowardsPlayer { item: projectile });

                    self.frames_remaining = WIGGLE_TICKS;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::Wiggling);
                }
                BurrowerAnimationState::Wiggling => {
                    self.frames_remaining = BURROWING_DOWN_FRAMES;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::BurrowingDown);
                }
                BurrowerAnimationState::BurrowingDown => {
                    self.frames_remaining = HIDDEN_TICKS;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::Hidden);
                }
                BurrowerAnimationState::Hidden => {
                    // Moves underground to a spot near the player (or, if
                    // there is none, somewhere else nearby).
                    if let Some(new_bb) = floor_pos_near_player(&self.bb, player, map, ctx.rng)
                        .or_else(|| {
                            find_random_close_floor_pos_at_room_here(&self.bb, map, ctx.rng)
                        })
                    {
                        self.bb = new_bb;
                    }

                    self.frames_remaining = DIGGING_TICKS;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::Digging);
                }
                BurrowerAnimationState::Digging => {
                    self.frames_remaining = COMING_UP_TICKS;
                    self.animation_handler
                        .set_state(BurrowerAnimationState::BurrowingUp);
                }
            }
        }

        // Dirt flies while it digs underground and while it comes up. Going
        // down needs no digging: it goes back into the hole it came out of.
        let digging = matches!(
            self.animation_handler.current_state(),
            BurrowerAnimationState::Digging | BurrowerAnimationState::BurrowingUp
        );
        if digging && self.frames_remaining.is_multiple_of(DIRT_EVERY_TICKS) {
            update_results.push(EnemyUpdateResult::Effect(Effect::Dirt {
                x: self.bb.x + self.bb.w * 0.5,
                y: self.bb.y + self.bb.h,
            }));
        }

        self.frames_remaining -= 1;

        self.animation_handler.increment_frame();

        update_results
    }

    fn kill(&mut self) {
        self.health.current = 0;
    }

    fn should_remove(&self) -> bool {
        self.health.is_empty()
    }

    fn get_health(&self) -> Health {
        self.health
    }

    fn maybe_got_hit(&mut self, _hit_type: EnemyHitType) -> EnemyHitResult {
        if self.immunity_frames > 0 {
            return EnemyHitResult::DidNotHit;
        }
        match self.animation_handler.current_state() {
            BurrowerAnimationState::Hidden | BurrowerAnimationState::Digging => {
                EnemyHitResult::DidNotHit
            }
            _ => {
                self.frames_remaining = BURROWING_DOWN_FRAMES;
                self.animation_handler
                    .set_state(BurrowerAnimationState::BurrowingDown);
                self.health.decrease();
                self.immunity_frames = 90;
                EnemyHitResult::GotHit
            }
        }
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        match self.animation_handler.current_state() {
            BurrowerAnimationState::Hidden
            | BurrowerAnimationState::Digging
            | BurrowerAnimationState::BurrowingDown
            | BurrowerAnimationState::BurrowingUp => None,
            _ => Some(1),
        }
    }

    fn draw(&self, out: &mut DrawList) {
        if matches!(
            self.animation_handler.current_state(),
            BurrowerAnimationState::Hidden
        ) {
            return;
        }

        out.sprite(
            Sprite::around(
                "burrower",
                self.animation_handler.get_atlas_index(),
                self.bb(),
            )
            .flipped(true),
        );
    }

    fn should_render_health_bar(&self) -> bool {
        !matches!(
            self.animation_handler.current_state(),
            BurrowerAnimationState::Hidden | BurrowerAnimationState::Digging
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_handler::NullSound;
    use crate::state::map_like::Room;
    use rand::SeedableRng;

    #[test]
    fn dirt_flies_when_digging_and_coming_up_but_not_going_down() {
        let room = Room::from_ascii(0, 0, &["##########", "#........#", "##########"]);
        let map = GameMap::from_single_room(room);
        let mut rng = crate::state::GameRng::seed_from_u64(0);
        let mut burrower = Burrower::new(4.0, 2.0 - 12.0 / 16.0);
        let player = BoundingBox {
            x: 1.0,
            y: 1.0,
            w: 0.5,
            h: 0.9,
            vx: 0.0,
            vy: 0.0,
        };
        let mut dirt_in = Vec::new();
        // A full cycle: digging, up, spitting, wiggling, down, hidden, ...
        for _ in 0..1000 {
            let mut ctx = UpdateCtx {
                sound: &NullSound,
                rng: &mut rng,
            };
            let results = burrower.update(&map, &player, &mut ctx);
            // The state the dirt was made in (an update can switch state first).
            let state = format!("{:?}", burrower.animation_handler.current_state());
            if results
                .iter()
                .any(|r| matches!(r, EnemyUpdateResult::Effect(Effect::Dirt { .. })))
            {
                dirt_in.push(state);
            }
        }
        for state in ["Digging", "BurrowingUp"] {
            assert!(dirt_in.iter().any(|s| s == state), "dirt while {state}");
        }
        assert!(
            dirt_in.iter().all(|s| s == "Digging" || s == "BurrowingUp"),
            "dirt only while digging or coming up: {dirt_in:?}"
        );
    }
}
