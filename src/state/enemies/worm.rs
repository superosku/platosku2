use crate::physics::integrate_kinematic;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::map_like::GameMap;
use crate::state::particles::WORM_COLORS;
use crate::state::update_ctx::UpdateCtx;

// Worm moves back and fort
#[derive(PartialEq)]
enum WormAnimationState {
    Moving,
}

impl AnimationConfig for WormAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            WormAnimationState::Moving => AnimationConfigResult::new(0, 5, 10),
        }
    }
}

pub struct Worm {
    bb: BoundingBox,
    feedback: HitFeedback,
    animation_handler: AnimationHandler<WormAnimationState>,
    dir: Dir,
    is_dead: bool,
}

impl Worm {
    pub fn new(x: f32, y: f32) -> Self {
        Worm {
            bb: BoundingBox {
                x,
                y,
                w: 14.0 / 16.0,
                h: 6.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            feedback: HitFeedback::default(),
            animation_handler: AnimationHandler::new(WormAnimationState::Moving),
            dir: Dir::Left,
            is_dead: false,
        }
    }
}

impl Enemy for Worm {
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
        WORM_COLORS
    }

    fn update(
        &mut self,
        map: &GameMap,
        _player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        match self.dir {
            Dir::Left => {
                self.bb.vx = -0.01;
            }
            Dir::Right => {
                self.bb.vx = 0.01;
            }
        }

        let res = integrate_kinematic(map, &self.bb, true);
        self.bb = res.new_bb;

        if res.on_right {
            self.dir = Dir::Left
        };
        if res.on_left {
            self.dir = Dir::Right
        };

        self.animation_handler.set_state(WormAnimationState::Moving);

        self.animation_handler.increment_frame();

        vec![]
    }

    fn kill(&mut self) {
        self.is_dead = true;
    }

    fn should_remove(&self) -> bool {
        self.is_dead
    }

    fn get_health(&self) -> Health {
        Health::new(1)
    }

    fn maybe_got_hit(&mut self, _hit_type: EnemyHitType) -> EnemyHitResult {
        self.is_dead = true;
        EnemyHitResult::GotHit
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        Some(1)
    }

    fn draw(&self, out: &mut DrawList) {
        out.sprite(
            Sprite::around("worm", self.animation_handler.get_atlas_index(), self.bb())
                .flipped(self.dir.goes_right()),
        );
    }
}
