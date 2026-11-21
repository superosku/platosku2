use crate::physics::integrate_kinematic;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback, hop_lands_safely,
};
use crate::state::item::Item;
use crate::state::map_like::{GameMap, MapLike};
use crate::state::particles::MIMIC_COLORS;
use crate::state::update_ctx::UpdateCtx;

// The mimic asks the player to look before they grab. It sits among the
// crates looking just like one, but every few seconds it twitches (the
// tell: its lid lifts and two eyes peek out). It doesn't hurt and doesn't
// close the doors while it pretends. When the player comes close (or hits
// it) it opens up, which closes the doors, and then hops after the player,
// biting. Killed, it spills a lot of coins.

#[derive(PartialEq)]
enum MimicAnimationState {
    Disguised,
    Twitching,
    Awake,
}

impl AnimationConfig for MimicAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            MimicAnimationState::Disguised => AnimationConfigResult::new(0, 0, 60),
            MimicAnimationState::Twitching => AnimationConfigResult::new(1, 1, 60),
            MimicAnimationState::Awake => AnimationConfigResult::new(2, 3, 8),
        }
    }
}

/// While disguised it twitches once every this many ticks (3 s)...
pub const TWITCH_EVERY_TICKS: u32 = 180;
/// ... for this many ticks.
pub const TWITCH_TICKS: u32 = 12;
/// It wakes when the player's center comes this close sideways (tiles)...
pub const WAKE_RANGE_X: f32 = 1.5;
/// ... and at most this far above or below its center.
const WAKE_RANGE_Y: f32 = 1.0;
/// Ticks it shakes open before the first hop.
pub const OPENING_TICKS: u32 = 20;
/// Ticks it sits between hops.
const HOP_PAUSE_TICKS: u32 = 30;
/// A hop's start speed up and sideways (tiles per tick): short and low.
const HOP_VY: f32 = -0.12;
const HOP_VX: f32 = 0.06;
/// The taller hop up onto a step one tile high (tiles per tick): a rise of
/// about 1.4 tiles, so it clears the step with room to spare.
const HOP_UP_VY: f32 = -0.14;
/// A step counts as ahead when its face is within this far (tiles) of the
/// mimic's front.
const STEP_REACH: f32 = 0.5;
/// It takes the taller hop only when the player's feet are at least this
/// much higher (tiles) than its own.
const PLAYER_HIGHER_BY: f32 = 0.5;
/// About how far a hop goes sideways (tiles), for checking where it lands.
const HOP_DISTANCE: f32 = 2.0;
/// It only hops where it lands at most this many tiles lower.
const SAFE_DROP: i32 = 4;
/// Coins it spills when it dies.
pub const COINS: u32 = 8;
/// Ticks of immunity after a hit, so one swing hits once.
const IMMUNITY_TICKS: u32 = 20;

/// Whether a one-tile step stands right ahead of `bb` (`sign` -1 left, 1
/// right): solid at its height, and free above it to stand on.
fn step_ahead(map: &GameMap, bb: &BoundingBox, sign: f32) -> bool {
    let x = (bb.center().x + sign * (bb.w / 2.0 + STEP_REACH)).floor() as i32;
    let row = (bb.y + bb.h - 0.5).floor() as i32;
    map.is_solid_at_tile(x, row)
        && !map.is_solid_at_tile(x, row - 1)
        && !map.is_solid_at_tile(x, row - 2)
}

enum MimicState {
    /// Pretending to be a crate; counts ticks for the twitch.
    Disguised {
        ticks: u32,
    },
    Opening {
        ticks_left: u32,
    },
    /// Sitting between hops.
    Waiting {
        ticks_left: u32,
    },
    Hopping,
}

pub struct Mimic {
    bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    state: MimicState,
    dir: Dir,
    immunity_ticks: u32,
    /// Coins to hand to `Game` (`take_dropped_items`) once it is dead.
    coins_dropped: bool,
    animation_handler: AnimationHandler<MimicAnimationState>,
}

impl Mimic {
    pub fn new(x: f32, y: f32) -> Self {
        Mimic {
            // The crate's size, so it looks exactly like one.
            bb: BoundingBox {
                x,
                y,
                w: 8.0 / 16.0,
                h: 10.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            health: Health::new(3),
            state: MimicState::Disguised { ticks: 0 },
            dir: Dir::Left,
            immunity_ticks: 0,
            coins_dropped: false,
            animation_handler: AnimationHandler::new(MimicAnimationState::Disguised),
        }
    }

    fn is_disguised(&self) -> bool {
        matches!(self.state, MimicState::Disguised { .. })
    }

    fn is_twitching(&self) -> bool {
        matches!(self.state, MimicState::Disguised { ticks }
            if ticks % TWITCH_EVERY_TICKS >= TWITCH_EVERY_TICKS - TWITCH_TICKS)
    }

    fn wake(&mut self) {
        self.state = MimicState::Opening {
            ticks_left: OPENING_TICKS,
        };
    }
}

impl Enemy for Mimic {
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
        MIMIC_COLORS
    }

    fn debug_state(&self) -> &'static str {
        match self.state {
            MimicState::Disguised { .. } if self.is_twitching() => "twitching",
            MimicState::Disguised { .. } => "disguised",
            MimicState::Opening { .. } => "opening",
            MimicState::Waiting { .. } => "waiting",
            MimicState::Hopping => "hopping",
        }
    }

    /// A crate doesn't close doors.
    fn keeps_doors_closed(&self) -> bool {
        !self.is_disguised()
    }

    /// Like a crate, it isn't pushed around while pretending.
    fn can_be_knocked_back(&self) -> bool {
        !self.is_disguised()
    }

    fn should_render_health_bar(&self) -> bool {
        !self.is_disguised()
    }

    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);
        let me = self.bb.center();
        let them = player.center();
        let toward_player = if them.x < me.x { Dir::Left } else { Dir::Right };

        match &mut self.state {
            MimicState::Disguised { ticks } => {
                *ticks += 1;
                self.bb.vx = 0.0;
                if (them.x - me.x).abs() <= WAKE_RANGE_X && (them.y - me.y).abs() <= WAKE_RANGE_Y {
                    self.dir = toward_player;
                    self.wake();
                }
            }
            MimicState::Opening { ticks_left } => {
                *ticks_left -= 1;
                if *ticks_left == 0 {
                    self.state = MimicState::Waiting { ticks_left: 1 };
                }
            }
            MimicState::Waiting { ticks_left } => {
                self.bb.vx = 0.0;
                *ticks_left -= 1;
                if *ticks_left == 0 {
                    self.dir = toward_player;
                    // Not into spikes or off a big drop: then it waits.
                    let sign = if self.dir.goes_right() { 1.0 } else { -1.0 };
                    // A player standing higher, behind a step: hop up it
                    // (checked as a hop from one tile higher).
                    let player_higher =
                        player.y + player.h < self.bb.y + self.bb.h - PLAYER_HIGHER_BY;
                    let mut raised = self.bb;
                    raised.y -= 1.0;
                    if player_higher
                        && step_ahead(map, &self.bb, sign)
                        && hop_lands_safely(map, &raised, sign, HOP_DISTANCE, SAFE_DROP)
                    {
                        self.bb.vy = HOP_UP_VY;
                        self.state = MimicState::Hopping;
                    } else if hop_lands_safely(map, &self.bb, sign, HOP_DISTANCE, SAFE_DROP) {
                        self.bb.vy = HOP_VY;
                        self.state = MimicState::Hopping;
                    } else {
                        *ticks_left = HOP_PAUSE_TICKS;
                    }
                }
            }
            MimicState::Hopping => {
                self.bb.vx = if self.dir.goes_right() {
                    HOP_VX
                } else {
                    -HOP_VX
                };
            }
        }

        let res = integrate_kinematic(map, &self.bb, true);
        self.bb = res.new_bb;
        if matches!(self.state, MimicState::Hopping) && res.on_bottom {
            self.bb.vx = 0.0;
            self.state = MimicState::Waiting {
                ticks_left: HOP_PAUSE_TICKS,
            };
        }

        self.animation_handler.set_state(if self.is_twitching() {
            MimicAnimationState::Twitching
        } else if self.is_disguised() {
            MimicAnimationState::Disguised
        } else {
            MimicAnimationState::Awake
        });
        self.animation_handler.increment_frame();
        vec![]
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
        if self.is_disguised() {
            self.wake();
        }
        EnemyHitResult::GotHit
    }

    fn take_dropped_items(&mut self) -> Vec<Item> {
        if !self.health.is_empty() || self.coins_dropped {
            return vec![];
        }
        self.coins_dropped = true;
        // A fan of coins, fixed (no randomness needed).
        let c = self.bb.center();
        (0..COINS)
            .map(|i| {
                let t = i as f32 / (COINS - 1) as f32 * 2.0 - 1.0;
                let vx = t * 0.06;
                let vy = -0.09 + 0.03 * t * t;
                Item::popped_coin(c.x, c.y, vx, vy, i)
            })
            .collect()
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        if self.is_disguised() { None } else { Some(1) }
    }

    fn draw(&self, out: &mut DrawList) {
        let mut sprite =
            Sprite::around("mimic", self.animation_handler.get_atlas_index(), self.bb())
                .flipped(self.dir.goes_right());
        if let MimicState::Opening { ticks_left } = self.state {
            let px = 1.0 / 16.0;
            sprite.x += if (ticks_left / 2).is_multiple_of(2) {
                px
            } else {
                -px
            };
        }
        out.sprite(sprite);
    }
}
