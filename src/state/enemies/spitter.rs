use crate::physics::EPS;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::item::{Item, ItemType};
use crate::state::map_like::{GameMap, MapLike};
use crate::state::particles::SPITTER_COLORS;
use crate::state::update_ctx::UpdateCtx;

// The ceiling spitter (a plant hanging from the ceiling) asks the player to
// watch above and not stand still under it. It never moves. On a steady beat
// it swells up (the tell) and spits a seed down, aimed at where the player
// is when the swell starts (within a cone around straight down), so moving
// during the swell dodges it. The seed flies until it hits something.

#[derive(PartialEq)]
enum SpitterAnimationState {
    Idle,
    Swelling,
    Spitting,
}

impl AnimationConfig for SpitterAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            SpitterAnimationState::Idle => AnimationConfigResult::new(0, 1, 30),
            SpitterAnimationState::Swelling => {
                AnimationConfigResult::new_no_loop(2, 3, SWELL_TICKS / 2)
            }
            SpitterAnimationState::Spitting => AnimationConfigResult::new(4, 4, 60),
        }
    }
}

/// It spits once every this many ticks (2 s): a steady beat to time.
pub const SPIT_EVERY_TICKS: u32 = 120;
/// The last this many ticks before each spit it swells up (the tell).
pub const SWELL_TICKS: u32 = 30;
/// Ticks it shows the spitting frame after a spit.
const SPIT_FRAME_TICKS: u32 = 10;
/// The seed's speed (tiles per tick): about the player's walking speed, so
/// it can be seen coming and dodged.
pub const SEED_SPEED: f32 = 0.07;
/// How far from straight down it aims, as sideways distance per distance
/// down: tan 20 degrees. A player further out gets the seed at the edge of
/// this cone. (A constant instead of trigonometry: that isn't deterministic
/// across platforms.)
pub const MAX_AIM_SLOPE: f32 = 0.364;
/// Ticks of immunity after any hit (swing, stomp or thrown item).
const IMMUNITY_TICKS: u32 = 20;

/// How many tiles up it looks for its ceiling.
const CEILING_SEARCH: i32 = 8;

const SPITTER_W: f32 = 10.0 / 16.0;
const SPITTER_H: f32 = 10.0 / 16.0;

pub struct Spitter {
    bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    /// False until its first update, which hangs it from the ceiling.
    placed: bool,
    /// Ticks since the last spit.
    ticks: u32,
    /// The direction of the next seed (a unit vector, y down), fixed when
    /// the swell starts.
    aim: (f32, f32),
    immunity_ticks: u32,
    animation_handler: AnimationHandler<SpitterAnimationState>,
}

impl Spitter {
    pub fn new(x: f32, y: f32) -> Self {
        Spitter {
            bb: BoundingBox {
                x,
                y,
                w: SPITTER_W,
                h: SPITTER_H,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            health: Health::new(3),
            placed: false,
            ticks: 0,
            aim: (0.0, 1.0),
            immunity_ticks: 0,
            animation_handler: AnimationHandler::new(SpitterAnimationState::Idle),
        }
    }

    /// Hangs it from the first ceiling above its tile (within `CEILING_SEARCH`
    /// tiles), centered in the tile. With no ceiling it stays where it is.
    fn place(&mut self, map: &GameMap) {
        let c = self.bb.center();
        let (tx, ty) = (c.x.floor() as i32, c.y.floor() as i32);
        self.bb.x = tx as f32 + (1.0 - self.bb.w) / 2.0;
        for up in 0..=CEILING_SEARCH {
            if map.is_solid_at_tile(tx, ty - up) {
                self.bb.y = (ty - up + 1) as f32 + EPS;
                return;
            }
        }
    }

    /// Straight down, turned towards the player by at most `MAX_AIM_SLOPE`.
    /// A player level with or above it gets straight down.
    fn aim_at(&self, player: &BoundingBox) -> (f32, f32) {
        let (c, p) = (self.bb.center(), player.center());
        let down = p.y - c.y;
        let slope = if down > 0.0 {
            ((p.x - c.x) / down).clamp(-MAX_AIM_SLOPE, MAX_AIM_SLOPE)
        } else {
            0.0
        };
        let len = (1.0 + slope * slope).sqrt();
        (slope / len, 1.0 / len)
    }

    /// Where a seed starts: just under it, centered.
    fn mouth(&self) -> (f32, f32) {
        (self.bb.center().x, self.bb.y + self.bb.h + 0.15)
    }
}

impl Enemy for Spitter {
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
        SPITTER_COLORS
    }

    /// Rooted in its ceiling.
    fn can_be_knocked_back(&self) -> bool {
        false
    }

    fn debug_state(&self) -> &'static str {
        if self.ticks + SWELL_TICKS >= SPIT_EVERY_TICKS {
            "swelling"
        } else {
            "idle"
        }
    }

    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        let mut results = Vec::new();
        if !self.placed {
            self.placed = true;
            self.place(map);
        }
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);
        self.bb.vx = 0.0;
        self.bb.vy = 0.0;

        self.ticks += 1;
        if self.ticks == SPIT_EVERY_TICKS - SWELL_TICKS {
            self.aim = self.aim_at(player);
        }
        if self.ticks >= SPIT_EVERY_TICKS {
            self.ticks = 0;
            let (x, y) = self.mouth();
            results.push(EnemyUpdateResult::ThrowItem {
                item: Item::new_with_velocity(
                    x,
                    y,
                    self.aim.0 * SEED_SPEED,
                    self.aim.1 * SEED_SPEED,
                    ItemType::Seed,
                ),
            });
        }

        self.animation_handler
            .set_state(if self.ticks < SPIT_FRAME_TICKS {
                SpitterAnimationState::Spitting
            } else if self.ticks + SWELL_TICKS >= SPIT_EVERY_TICKS {
                SpitterAnimationState::Swelling
            } else {
                SpitterAnimationState::Idle
            });
        self.animation_handler.increment_frame();
        results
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
        if self.immunity_ticks > 0 {
            return EnemyHitResult::DidNotHit;
        }
        self.immunity_ticks = IMMUNITY_TICKS;
        self.health.decrease();
        EnemyHitResult::GotHit
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        Some(1)
    }

    fn draw(&self, out: &mut DrawList) {
        out.sprite(
            Sprite::around(
                "spitter",
                self.animation_handler.get_atlas_index(),
                self.bb(),
            )
            // The art faces left; a quarter turn counter-clockwise points it down.
            .turned(3),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_three_hits() {
        assert_eq!(Spitter::new(0.0, 0.0).get_health().current, 3);
    }
}
