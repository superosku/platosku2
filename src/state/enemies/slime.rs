use crate::physics::integrate_kinematic;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::map_like::GameMap;
use crate::state::particles::SLIME_COLORS;
use crate::state::update_ctx::UpdateCtx;
use rand::prelude::IndexedRandom;

// Slime bounces around
#[derive(PartialEq)]
enum SlimeAnimationState {
    Idle,
    Jumping,
}

impl AnimationConfig for SlimeAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            SlimeAnimationState::Idle => AnimationConfigResult::new(0, 1, 40),
            SlimeAnimationState::Jumping => AnimationConfigResult::new_no_loop(2, 5, 40),
        }
    }
}

pub enum SlimeState {
    Idle { frames_remaining: u32 },
    Jumping { frames_remaining: u32 },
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
                vx: 0.02,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            health: Health::new(2),
            immunity_frames: 0,
            dir: Dir::Right,
            animation_handler: AnimationHandler::new(SlimeAnimationState::Idle),
            state: SlimeState::Idle {
                frames_remaining: 100,
            },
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

    fn particle_colors(&self) -> &'static [[f32; 4]] {
        SLIME_COLORS
    }

    fn update(
        &mut self,
        map: &GameMap,
        _player: &BoundingBox,
        ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        let result = integrate_kinematic(map, &self.bb, true);
        self.bb = result.new_bb;
        self.immunity_frames = self.immunity_frames.saturating_sub(1);

        let jump_total_frames = 8 * 40;
        let jump_before_jump = 4 * 30;
        let idling_frames = 60 * 5;

        match self.state {
            SlimeState::Idle { frames_remaining } => {
                self.animation_handler.set_state(SlimeAnimationState::Idle);
                self.bb.vx = 0.0;
                if frames_remaining == 0 {
                    self.state = SlimeState::Jumping {
                        frames_remaining: jump_total_frames,
                    };
                    self.dir = *[Dir::Left, Dir::Right].choose(ctx.rng).unwrap();
                } else {
                    self.state = SlimeState::Idle {
                        frames_remaining: frames_remaining - 1,
                    }
                }
            }
            SlimeState::Jumping { frames_remaining } => {
                self.animation_handler
                    .set_state(SlimeAnimationState::Jumping);
                if frames_remaining == jump_total_frames - jump_before_jump {
                    self.bb.vy = -0.2;
                }
                if frames_remaining <= jump_total_frames - jump_before_jump {
                    self.bb.vx = 0.06
                        * match self.dir {
                            Dir::Right => 1.0,
                            Dir::Left => -1.0,
                        };
                }

                if frames_remaining == 0
                    || (result.on_bottom
                        && frames_remaining < jump_total_frames - jump_before_jump - 1)
                {
                    self.state = SlimeState::Idle {
                        frames_remaining: idling_frames,
                    }
                } else {
                    self.state = SlimeState::Jumping {
                        frames_remaining: frames_remaining - 1,
                    }
                }
            }
        }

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

    fn maybe_got_hit(&mut self, _hit_type: EnemyHitType) -> EnemyHitResult {
        if self.immunity_frames == 0 {
            self.health.decrease();

            self.immunity_frames = 30;
            self.state = SlimeState::Idle {
                frames_remaining: 50,
            };

            EnemyHitResult::GotHit
        } else {
            EnemyHitResult::DidNotHit
        }
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        if matches!(self.state, SlimeState::Jumping { .. }) {
            Some(2)
        } else {
            Some(1)
        }
    }

    fn draw(&self, out: &mut DrawList) {
        out.sprite(
            Sprite::around("slime", self.animation_handler.get_atlas_index(), self.bb())
                .flipped(self.dir.goes_right()),
        );
    }
}
