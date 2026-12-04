use crate::physics::{check_and_snap_platforms, integrate_kinematic};
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::{BoundingBox, Dir, Health};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback, ledge_ahead,
};
use crate::state::map_like::GameMap;
use crate::state::update_ctx::UpdateCtx;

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
    on_ground: bool,
    is_dead: bool,
}

const SPEED: f32 = 0.01;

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
            on_ground: false,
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

    fn flip_facing(&mut self) {
        self.dir = self.dir.opposite();
    }

    fn update(
        &mut self,
        map: &GameMap,
        _player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        // Only on the ground: a worm knocked off or dropped still falls.
        if self.on_ground && ledge_ahead(map, &self.bb, self.dir.goes_right(), SPEED) {
            self.dir = self.dir.opposite();
        }
        self.bb.vx = if self.dir.goes_right() { SPEED } else { -SPEED };

        let res = integrate_kinematic(map, &self.bb, true);
        let mut new_bb = res.new_bb;
        self.on_ground = res.on_bottom | check_and_snap_platforms(&self.bb, &mut new_bb, map);
        self.bb = new_bb;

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
