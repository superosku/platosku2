use crate::physics::integrate_kinematic;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Health, Pos};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback, line_of_sight,
};
use crate::state::map_like::{GameMap, MapLike};
use crate::state::update_ctx::UpdateCtx;

// A bat that hangs from the ceiling, asleep. When the player passes below it
// (and it can see them), it shivers for a moment (the tell), then swoops down
// in an arc at where the player was when it started shivering, and hangs from
// the first ceiling at its home height that it reaches (often right where the
// arc ends, so it moves around the room).

#[derive(PartialEq)]
enum CeilingBatAnimationState {
    Hanging,
    Waking,
    Flying,
}

impl AnimationConfig for CeilingBatAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            CeilingBatAnimationState::Hanging => AnimationConfigResult::new(0, 1, 40),
            CeilingBatAnimationState::Waking => AnimationConfigResult::new(2, 3, 4),
            CeilingBatAnimationState::Flying => AnimationConfigResult::new(4, 7, 6),
        }
    }
}

/// How far to the side of the bat's center the player's center may be for
/// the bat to notice them below it (tiles).
pub const WAKE_RANGE_X: f32 = 1.5;
/// How far below the bat's center the player's center may be (tiles).
pub const WAKE_RANGE_Y: f32 = 7.0;
/// Ticks the bat shivers before it swoops (the tell).
pub const SHIVER_TICKS: u32 = 30;
/// Ticks from the start of the swoop to its lowest point; the whole arc
/// takes twice this.
pub const SWOOP_HALF_TICKS: u32 = 36;
/// The swoop's fastest sideways speed (tiles per tick): a swoop that goes far
/// sideways (at a player who threw something from afar) takes longer.
const SWOOP_MAX_VX: f32 = 0.08;
/// The swoop goes at least this far sideways to its lowest point (tiles),
/// so a bat right above the player still swoops instead of dropping.
const SWOOP_MIN_DX: f32 = 1.5;
/// The swoop goes at least this deep (tiles).
const SWOOP_MIN_DEPTH: f32 = 1.0;
/// How far above the bat a ceiling may be for it to grab on (tiles).
const CEILING_REACH: f32 = 2.0 / 16.0;
/// Flying back to the ceiling (tiles per tick).
pub const RETURN_SPEED: f32 = 0.04;
/// After this many ticks of trying to fly home, give up and hang from the
/// ceiling straight above instead.
const RETURN_GIVE_UP_TICKS: u32 = 300;
/// Ticks the bat stays asleep after getting back before it can wake again.
pub const REST_TICKS: u32 = 60;
/// Ticks the bat sleeps after first finding its ceiling, before it can wake.
/// Enemies only update while the player is in their room, so this counts from
/// the player coming in: one who comes up through a door right below the bat
/// has time to step out from under it.
pub const FIRST_REST_TICKS: u32 = 90;
/// Ticks of immunity after any hit (swing, stomp or thrown item).
const IMMUNITY_TICKS: u32 = 20;

enum CeilingBatState {
    /// Flying straight up until it touches the ceiling, which becomes home.
    /// Then it hangs, unable to wake for `rest` ticks.
    FindingCeiling { rest: u32 },
    /// Asleep at home. Can't wake for `rest` more ticks.
    Hanging { rest: u32 },
    /// The tell: shivering, about to swoop at `target` (the player's center
    /// when it woke up).
    Waking { ticks_left: u32, target: Pos },
    /// Hit by a thrown item: swoops at the player on its next update (after
    /// the hit's knockback), without the tell.
    Provoked,
    /// Swooping in an arc: the lowest point is `dx` to the side and `depth`
    /// below `start`, reached at tick `half_ticks`.
    Swooping {
        start: Pos,
        dx: f32,
        depth: f32,
        half_ticks: u32,
        tick: u32,
    },
    /// Flying back home, or to the first ceiling at home height on the way.
    Returning { ticks: u32 },
}

pub struct CeilingBat {
    bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    state: CeilingBatState,
    /// Where it hangs (the top left of `bb`): where it first found the
    /// ceiling, then wherever it last hung. Its height stays the same.
    home: Pos,
    facing_right: bool,
    immunity_ticks: u32,
    animation_handler: AnimationHandler<CeilingBatAnimationState>,
}

impl CeilingBat {
    pub fn new(x: f32, y: f32) -> Self {
        CeilingBat {
            bb: BoundingBox {
                x,
                y,
                w: 14.0 / 16.0,
                h: 8.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            health: Health::new(2),
            state: CeilingBatState::FindingCeiling {
                rest: FIRST_REST_TICKS,
            },
            home: Pos::new(x, y),
            facing_right: false,
            immunity_ticks: 0,
            animation_handler: AnimationHandler::new(CeilingBatAnimationState::Hanging),
        }
    }

    pub fn is_hanging(&self) -> bool {
        matches!(self.state, CeilingBatState::Hanging { .. })
    }

    pub fn is_waking(&self) -> bool {
        matches!(self.state, CeilingBatState::Waking { .. })
    }

    pub fn is_swooping(&self) -> bool {
        matches!(self.state, CeilingBatState::Swooping { .. })
    }

    /// Whether the player is below the bat, close enough and in sight.
    fn sees_player_below(&self, map: &GameMap, player: &BoundingBox) -> bool {
        let me = self.bb.center();
        let them = player.center();
        if them.y <= self.bb.y + self.bb.h
            || them.y - me.y > WAKE_RANGE_Y
            || (them.x - me.x).abs() > WAKE_RANGE_X
        {
            return false;
        }
        line_of_sight(map, &me, &them)
    }

    /// Starts a swoop from where the bat is towards `target`.
    fn start_swoop(&mut self, target: Pos) {
        let me = self.bb.center();
        let mut dx = target.x - me.x;
        if dx.abs() < SWOOP_MIN_DX {
            dx = if dx < 0.0 {
                -SWOOP_MIN_DX
            } else {
                SWOOP_MIN_DX
            };
        }
        self.facing_right = dx > 0.0;
        let half_ticks = ((dx.abs() / SWOOP_MAX_VX).ceil() as u32).max(SWOOP_HALF_TICKS);
        self.state = CeilingBatState::Swooping {
            start: Pos::new(self.bb.x, self.bb.y),
            dx,
            depth: (target.y - me.y).max(SWOOP_MIN_DEPTH),
            half_ticks,
            tick: 0,
        };
    }

    fn start_returning(&mut self) {
        self.state = CeilingBatState::Returning { ticks: 0 };
    }

    /// Hangs where it is if a ceiling at exactly home height is just above,
    /// making this spot home. Only that height, so it never settles under a
    /// low overhang where the player couldn't get past it.
    fn hang_if_under_ceiling_at_home_height(&mut self, map: &GameMap) -> bool {
        let b = self.bb;
        if !map.overlaps_solid(b.x, b.y - CEILING_REACH, b.w, CEILING_REACH) {
            return false;
        }
        let reach_up = BoundingBox {
            vx: 0.0,
            vy: -CEILING_REACH,
            ..b
        };
        let at_ceiling = integrate_kinematic(map, &reach_up, false).new_bb;
        if (at_ceiling.y - self.home.y).abs() > 0.01 {
            return false;
        }
        // The sweep stops a hair short of the ceiling.
        self.bb = BoundingBox {
            y: self.home.y,
            vy: 0.0,
            ..at_ceiling
        };
        self.home = Pos::new(self.bb.x, self.bb.y);
        self.state = CeilingBatState::Hanging { rest: REST_TICKS };
        true
    }
}

impl Enemy for CeilingBat {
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

    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);

        match &mut self.state {
            CeilingBatState::FindingCeiling { rest } => {
                let rest = *rest;
                self.bb.vx = 0.0;
                self.bb.vy = -RETURN_SPEED;
                let res = integrate_kinematic(map, &self.bb, false);
                self.bb = res.new_bb;
                if res.on_top {
                    self.bb.vy = 0.0;
                    self.home = Pos::new(self.bb.x, self.bb.y);
                    self.state = CeilingBatState::Hanging { rest };
                }
            }
            CeilingBatState::Hanging { rest } => {
                self.bb.vx = 0.0;
                self.bb.vy = 0.0;
                *rest = rest.saturating_sub(1);
                if *rest == 0 && self.sees_player_below(map, player) {
                    self.state = CeilingBatState::Waking {
                        ticks_left: SHIVER_TICKS,
                        target: player.center(),
                    };
                }
            }
            CeilingBatState::Waking { ticks_left, target } => {
                *ticks_left -= 1;
                if *ticks_left == 0 {
                    // Aim at where the player was when it woke up.
                    let target = *target;
                    self.start_swoop(target);
                }
            }
            CeilingBatState::Provoked => {
                // Straight at the player, wherever they are.
                self.start_swoop(player.center());
            }
            CeilingBatState::Swooping {
                start,
                dx,
                depth,
                half_ticks,
                tick,
            } => {
                *tick += 1;
                // x moves evenly; y is a parabola that is lowest halfway.
                let t = *tick as f32 / *half_ticks as f32;
                let target_x = start.x + *dx * t;
                let u = t - 1.0;
                let target_y = start.y + *depth * (1.0 - u * u);
                self.bb.vx = target_x - self.bb.x;
                self.bb.vy = target_y - self.bb.y;
                let res = integrate_kinematic(map, &self.bb, false);
                self.bb = res.new_bb;
                if (res.on_left
                    || res.on_right
                    || res.on_top
                    || res.on_bottom
                    || *tick >= 2 * *half_ticks)
                    && !self.hang_if_under_ceiling_at_home_height(map)
                {
                    self.start_returning();
                }
            }
            CeilingBatState::Returning { ticks } => {
                *ticks += 1;
                let (dx, dy) = (self.home.x - self.bb.x, self.home.y - self.bb.y);
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= RETURN_SPEED {
                    self.bb.x = self.home.x;
                    self.bb.y = self.home.y;
                    self.bb.vx = 0.0;
                    self.bb.vy = 0.0;
                    self.state = CeilingBatState::Hanging { rest: REST_TICKS };
                } else if *ticks > RETURN_GIVE_UP_TICKS {
                    self.state = CeilingBatState::FindingCeiling { rest: 0 };
                } else {
                    self.bb.vx = dx / dist * RETURN_SPEED;
                    self.bb.vy = dy / dist * RETURN_SPEED;
                    if self.bb.vx != 0.0 {
                        self.facing_right = self.bb.vx > 0.0;
                    }
                    let res = integrate_kinematic(map, &self.bb, false);
                    self.bb = res.new_bb;
                    self.hang_if_under_ceiling_at_home_height(map);
                }
            }
        }

        self.animation_handler.set_state(match self.state {
            CeilingBatState::Hanging { .. } => CeilingBatAnimationState::Hanging,
            CeilingBatState::Waking { .. } => CeilingBatAnimationState::Waking,
            CeilingBatState::FindingCeiling { .. }
            | CeilingBatState::Provoked
            | CeilingBatState::Swooping { .. }
            | CeilingBatState::Returning { .. } => CeilingBatAnimationState::Flying,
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

    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult {
        if self.immunity_ticks > 0 {
            return EnemyHitResult::DidNotHit;
        }
        self.immunity_ticks = IMMUNITY_TICKS;
        self.health.decrease();
        match hit_type {
            // Something thrown at it: it attacks right away.
            EnemyHitType::Projectile => self.state = CeilingBatState::Provoked,
            // Woken up (or stopped mid-swoop): back up to the ceiling.
            EnemyHitType::Swing | EnemyHitType::Stomp => self.start_returning(),
        }
        EnemyHitResult::GotHit
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        Some(1)
    }

    fn draw(&self, out: &mut DrawList) {
        let mut sprite = Sprite::around(
            "ceiling_bat",
            self.animation_handler.get_atlas_index(),
            self.bb(),
        )
        .flipped(self.facing_right);
        if let CeilingBatState::Waking { ticks_left, .. } = self.state {
            // Shiver: one pixel left and right.
            let px = 1.0 / 16.0;
            sprite.x += if (ticks_left / 2) % 2 == 0 { px } else { -px };
        }
        out.sprite(sprite);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_of_sight_is_blocked_by_walls() {
        let room = crate::state::map_like::Room::from_ascii(
            0,
            0,
            &["#######", "#..#..#", "#..#..#", "#######"],
        );
        let map = GameMap::from_single_room(room);
        assert!(line_of_sight(
            &map,
            &Pos::new(1.5, 1.5),
            &Pos::new(2.5, 2.5)
        ));
        assert!(!line_of_sight(
            &map,
            &Pos::new(1.5, 1.5),
            &Pos::new(5.5, 1.5)
        ));
    }
}
