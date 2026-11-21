use crate::physics::integrate_kinematic;
use crate::state::common::{BoundingBox, Health};
use crate::state::draw::DrawList;
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback};
use crate::state::map_like::GameMap;
use crate::state::update_ctx::UpdateCtx;

// A test dummy, only for automated tests (ASCII `d`; not in the editor or
// any room): tests that need *an* enemy to hit, stomp or kill use it, so a
// real enemy's design changes don't break them. It falls to the floor and
// stands still, isn't knocked back, hurts on touch and takes `HEALTH` hits.

/// Hits it takes.
pub const HEALTH: u32 = 2;
/// Ticks of immunity after a thrown item hits it (an item overlaps it for
/// several ticks). Swings always hit, once each.
const IMMUNITY_TICKS: u32 = 20;
/// Grey, drawn as a plain box (no sprite).
const COLOR: [f32; 4] = [0.6, 0.6, 0.6, 1.0];
const COLORS: &[[f32; 4]] = &[COLOR];

pub struct Dummy {
    bb: BoundingBox,
    feedback: HitFeedback,
    health: Health,
    immunity_ticks: u32,
}

impl Dummy {
    pub fn new(x: f32, y: f32) -> Self {
        Dummy {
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
            immunity_ticks: 0,
        }
    }
}

impl Enemy for Dummy {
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
        COLORS
    }

    fn can_be_knocked_back(&self) -> bool {
        false
    }

    fn debug_state(&self) -> &'static str {
        "standing"
    }

    fn update(
        &mut self,
        map: &GameMap,
        _player: &BoundingBox,
        _ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);
        self.bb.vx = 0.0;
        self.bb = integrate_kinematic(map, &self.bb, true).new_bb;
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
        if self.immunity_ticks > 0 && !matches!(hit_type, EnemyHitType::Swing) {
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
        let b = &self.bb;
        out.rect(b.x, b.y, b.w, b.h, COLOR);
    }
}
