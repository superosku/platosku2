use crate::physics::{GRAVITY, integrate_kinematic};
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    EnemyHitResult, EnemyHitType, EnemyUpdateResult, HITSTOP_TICKS, HitFeedback, KNOCKBACK_TICKS,
    hop_lands_safely,
};
use crate::state::map_like::GameMap;
use crate::state::update_ctx::UpdateCtx;

// The slime teaches timing. It sits still for a while, then crouches (the
// tell: it squashes down, leaning back, eyes on the way it will go) and
// makes a quick low hop, always the same, two tiles towards the player. A
// hop that hits the player bounces a little back off them. From the
// crouch to the landing it shrugs off swings and stomps, but thrown items
// still hit it; sitting, every swing hits it, and hits don't hold off its
// next attack. A player far away it approaches with casual little steps.
// Jump over it, hit it again and again, or throw things at it. It doesn't
// hop where it would land in spikes or fall far.

#[derive(PartialEq)]
enum SlimeAnimationState {
    Idle,
    Crouching,
    Hopping,
}

impl AnimationConfig for SlimeAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            SlimeAnimationState::Idle => AnimationConfigResult::new(0, 1, 40),
            SlimeAnimationState::Crouching => {
                AnimationConfigResult::new_no_loop(2, 4, CROUCH_TICKS / 3 + 1)
            }
            SlimeAnimationState::Hopping => AnimationConfigResult::new(5, 5, 40),
        }
    }
}

/// Hits it takes.
pub const HEALTH: u32 = 3;
/// Ticks a new slime sits still before its first hop (tests rely on it
/// standing still at first).
pub const FIRST_IDLE_TICKS: u32 = 100;
/// Ticks it sits still between hops (2 s).
pub const IDLE_TICKS: u32 = 120;
/// Ticks it crouches before a hop (the tell, its "charge"): a slow wind-up.
pub const CROUCH_TICKS: u32 = 40;
/// The hop's start speed up (tiles per tick): always the same small hop,
/// about 5 px high (v² / 2g), in the air for `HOP_AIR_TICKS`.
const HOP_VY: f32 = -0.066;
const HOP_AIR_TICKS: f32 = 2.0 * -HOP_VY / GRAVITY;
/// How far a hop goes sideways (tiles), always, towards the player (a quick
/// lunge)...
pub const HOP_DISTANCE: f32 = 2.0;
/// ... at this steady speed (tiles per tick).
const HOP_VX: f32 = HOP_DISTANCE / HOP_AIR_TICKS;
/// It attacks (crouch, then the hop) when the player's center is at most
/// this far to the side of its own (tiles). Further away it steps closer.
pub const ATTACK_RANGE_X: f32 = 4.0;
/// A casual step towards a player who is far away: a little hop, no tell,
/// about 2 px high and half a tile forward...
const STEP_VY: f32 = -0.045;
const STEP_AIR_TICKS: f32 = 2.0 * -STEP_VY / GRAVITY;
pub const STEP_DISTANCE: f32 = 0.5;
const STEP_VX: f32 = STEP_DISTANCE / STEP_AIR_TICKS;
/// ... with this many ticks of sitting between steps.
pub const STEP_IDLE_TICKS: u32 = 30;
/// Bouncing back off the player it hopped into: the hop's arc, at this
/// share of the hop's forward speed (about a tile back).
const BOUNCE_SPEED: f32 = 0.5;
/// It only hops where it lands at most this many tiles lower.
const SAFE_DROP: i32 = 4;
/// Ticks of immunity after a hit, against thrown items (which overlap it
/// for several ticks); swings always hit (once each).
const IMMUNITY_TICKS: u32 = 30;
/// Ticks a hit freezes it (hitstop, then knockback), during which its own
/// update doesn't run. Its wait for the next hop is shortened by this
/// much, so hitting it again and again doesn't hold off its attack.
const HIT_FROZEN_TICKS: u32 = HITSTOP_TICKS + KNOCKBACK_TICKS;

pub enum SlimeState {
    Idle {
        ticks_left: u32,
    },
    /// About to hop (the landing was checked to be safe).
    Crouching {
        ticks_left: u32,
    },
    /// In the air, attacking; `dir` is the way it hops.
    Hopping,
    /// In the air, a casual step towards a player far away.
    Stepping,
    /// In the air, bouncing back off the player it hit.
    Bouncing,
}

pub struct Slime {
    pub bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    immunity_frames: u32,
    dir: Dir,
    animation_handler: AnimationHandler<SlimeAnimationState>,
    state: SlimeState,
}

impl Slime {
    pub fn new(x: f32, y: f32) -> Self {
        Slime {
            bb: BoundingBox {
                x,
                y,
                w: 10.0 / 16.0,
                h: 10.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            health: Health::new(HEALTH),
            immunity_frames: 0,
            dir: Dir::Right,
            animation_handler: AnimationHandler::new(SlimeAnimationState::Idle),
            state: SlimeState::Idle {
                ticks_left: FIRST_IDLE_TICKS,
            },
        }
    }
}

impl Slime {
    fn dir_to(&self, player: &BoundingBox) -> Dir {
        if player.center().x < self.bb.center().x {
            Dir::Left
        } else {
            Dir::Right
        }
    }
}

impl Enemy for Slime {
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

    fn debug_state(&self) -> &'static str {
        match self.state {
            SlimeState::Idle { .. } => "idle",
            SlimeState::Crouching { .. } => "crouching",
            SlimeState::Hopping => "hopping",
            SlimeState::Bouncing => "bouncing",
            SlimeState::Stepping => "stepping",
        }
    }

    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        self.immunity_frames = self.immunity_frames.saturating_sub(1);

        // A hop to the player from here: which way, and whether it lands
        // safely.
        let toward = self.dir_to(player);
        let toward_sign = toward.sign();
        let safe_now = hop_lands_safely(map, &self.bb, toward_sign, HOP_DISTANCE, SAFE_DROP);
        let in_range = (player.center().x - self.bb.center().x).abs() <= ATTACK_RANGE_X;
        let step_safe = hop_lands_safely(map, &self.bb, toward_sign, STEP_DISTANCE, SAFE_DROP);

        match &mut self.state {
            SlimeState::Idle { ticks_left } => {
                self.bb.vx = 0.0;
                // Keeps looking at the player.
                self.dir = toward;
                *ticks_left = ticks_left.saturating_sub(1);
                if *ticks_left == 0 {
                    // Close: crouches to attack. Far: steps closer. Unless
                    // the hop would end in spikes or off a big drop: then
                    // it waits.
                    if in_range && safe_now {
                        self.state = SlimeState::Crouching {
                            ticks_left: CROUCH_TICKS,
                        };
                    } else if !in_range && step_safe {
                        self.bb.vy = STEP_VY;
                        self.bb.vx = toward_sign * STEP_VX;
                        self.state = SlimeState::Stepping;
                    } else if in_range {
                        *ticks_left = IDLE_TICKS;
                    } else {
                        *ticks_left = STEP_IDLE_TICKS;
                    }
                }
            }
            SlimeState::Crouching { ticks_left } => {
                self.bb.vx = 0.0;
                *ticks_left -= 1;
                if *ticks_left == 0 {
                    // The way it faces (it turned before crouching, and
                    // checked the landing then).
                    let sign = self.dir.sign();
                    self.bb.vy = HOP_VY;
                    self.bb.vx = sign * HOP_VX;
                    self.state = SlimeState::Hopping;
                }
            }
            // Keeps its speed through the air.
            SlimeState::Hopping | SlimeState::Bouncing | SlimeState::Stepping => {}
        }

        let result = integrate_kinematic(map, &self.bb, true);
        self.bb = result.new_bb;
        if result.on_bottom {
            let rest = match self.state {
                SlimeState::Hopping | SlimeState::Bouncing => Some(IDLE_TICKS),
                SlimeState::Stepping => Some(STEP_IDLE_TICKS),
                _ => None,
            };
            if let Some(ticks_left) = rest {
                self.bb.vx = 0.0;
                self.state = SlimeState::Idle { ticks_left };
            }
        }

        self.animation_handler.set_state(match self.state {
            SlimeState::Idle { .. } => SlimeAnimationState::Idle,
            SlimeState::Crouching { .. } => SlimeAnimationState::Crouching,
            SlimeState::Hopping | SlimeState::Bouncing | SlimeState::Stepping => {
                SlimeAnimationState::Hopping
            }
        });
        self.animation_handler.increment_frame();

        vec![]
    }

    fn kill(&mut self) {
        self.health.current = 0;
    }

    fn should_remove(&self) -> bool {
        self.health.current == 0
    }

    fn get_health(&self) -> Health {
        self.health
    }

    /// Crouching (winding up its attack) and in the air attacking, it
    /// shrugs off swings and stomps: no damage, no knockback, and the hop
    /// goes on. Thrown items still hit it.
    fn blocks_hit(&self, hit_type: &EnemyHitType, _from_x: f32) -> bool {
        !matches!(hit_type, EnemyHitType::Projectile)
            && matches!(
                self.state,
                SlimeState::Crouching { .. } | SlimeState::Hopping | SlimeState::Bouncing
            )
    }

    /// Every swing hits (`Game` lets a swing hit once); the immunity is for
    /// thrown items, which overlap it for several ticks.
    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult {
        if self.immunity_frames > 0 && !matches!(hit_type, EnemyHitType::Swing) {
            return EnemyHitResult::DidNotHit;
        }
        self.health.decrease();
        self.immunity_frames = IMMUNITY_TICKS;
        // Sitting, it keeps counting down to its next hop through the
        // freeze (see `HIT_FROZEN_TICKS`).
        if let SlimeState::Idle { ticks_left } = &mut self.state {
            *ticks_left = ticks_left.saturating_sub(HIT_FROZEN_TICKS);
        }
        EnemyHitResult::GotHit
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        Some(1)
    }

    /// A hop into the player bounces back off them.
    fn hit_player(&mut self, player: &BoundingBox) {
        if matches!(self.state, SlimeState::Hopping) {
            let away = if player.center().x < self.bb.center().x {
                1.0
            } else {
                -1.0
            };
            self.bb.vx = away * HOP_VX * BOUNCE_SPEED;
            self.bb.vy = HOP_VY;
            self.state = SlimeState::Bouncing;
        }
    }

    fn flip_facing(&mut self) {
        self.dir = self.dir.opposite();
    }

    fn draw(&self, out: &mut DrawList) {
        out.sprite(
            Sprite::around("slime", self.animation_handler.get_atlas_index(), self.bb())
                .flipped(self.dir.goes_right()),
        );
    }
}
