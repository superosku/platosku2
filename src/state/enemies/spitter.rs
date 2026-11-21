use crate::physics::EPS;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::item::{Item, ItemType};
use crate::state::map_like::{GameMap, MapLike};
use crate::state::particles::SPITTER_COLORS;
use crate::state::update_ctx::UpdateCtx;

// The wall spitter (a plant growing out of a wall) asks for timing, or for
// an item used as a shield. It never moves. On a steady beat it swells up
// (the tell) and spits a seed straight ahead, which flies until it hits
// something. A carried item blocks seeds (a crate breaks doing it).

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
/// it can be seen coming and jumped.
pub const SEED_SPEED: f32 = 0.07;
/// Ticks of immunity after a hit, so one swing hits once.
const IMMUNITY_TICKS: u32 = 20;

const SPITTER_W: f32 = 10.0 / 16.0;
const SPITTER_H: f32 = 10.0 / 16.0;

pub struct Spitter {
    bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    dir: Dir,
    /// False until its first update, which puts it against its wall.
    placed: bool,
    /// Ticks since the last spit.
    ticks: u32,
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
            health: Health::new(2),
            dir: Dir::Left,
            placed: false,
            ticks: 0,
            immunity_ticks: 0,
            animation_handler: AnimationHandler::new(SpitterAnimationState::Idle),
        }
    }

    /// Puts it against the wall next to its tile (right first), facing away
    /// from it, centered in the tile vertically. With no wall on either side
    /// it faces the player where it is.
    fn place(&mut self, map: &GameMap, player: &BoundingBox) {
        let c = self.bb.center();
        let (tx, ty) = (c.x.floor() as i32, c.y.floor() as i32);
        self.bb.y = ty as f32 + (1.0 - self.bb.h) / 2.0;
        if map.is_solid_at_tile(tx + 1, ty) {
            self.bb.x = (tx + 1) as f32 - self.bb.w - EPS;
            self.dir = Dir::Left;
        } else if map.is_solid_at_tile(tx - 1, ty) {
            self.bb.x = tx as f32 + EPS;
            self.dir = Dir::Right;
        } else if player.center().x > c.x {
            self.dir = Dir::Right;
        }
    }

    fn mouth(&self) -> (f32, f32) {
        let y = self.bb.center().y;
        if self.dir.goes_right() {
            (self.bb.x + self.bb.w + 0.15, y)
        } else {
            (self.bb.x - 0.15, y)
        }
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

    /// Rooted in its wall.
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
            self.place(map, player);
        }
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);
        self.bb.vx = 0.0;
        self.bb.vy = 0.0;

        self.ticks += 1;
        if self.ticks >= SPIT_EVERY_TICKS {
            self.ticks = 0;
            let (x, y) = self.mouth();
            let vx = if self.dir.goes_right() {
                SEED_SPEED
            } else {
                -SEED_SPEED
            };
            results.push(EnemyUpdateResult::ThrowItem {
                item: Item::new_with_velocity(x, y, vx, 0.0, ItemType::Seed),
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
            .flipped(self.dir.goes_right()),
        );
    }
}
