use crate::sound_handler::Sound;
use crate::state::common::{BoundingBox, Health};
use crate::state::draw::DrawList;
use crate::state::item::Item;
use crate::state::map_like::GameMap;
use crate::state::particles::Effect;
use crate::state::update_ctx::UpdateCtx;

pub enum EnemyHitType {
    Swing,
    Stomp,
    Projectile,
}

pub enum EnemyHitResult {
    GotHit,
    DidNotHit,
}

pub enum EnemyUpdateResult {
    // Spawn an item that will be thrown towards the player (with gravity and such)
    SpawnItemThrowTowardsPlayer { item: Item },
    Effect(Effect),
}

/// Ticks the attacker and the enemy freeze when a hit lands ("hitstop").
/// Only those two freeze; everything else keeps moving. 0 turns it off.
pub const HITSTOP_TICKS: u32 = 3;
/// Ticks an enemy is drawn white after being hit.
pub const HIT_FLASH_TICKS: u32 = 8;
/// Knockback after a hit: ticks, start speed (tiles per tick, sideways and
/// up) and how much of the sideways speed is left after each tick.
pub const KNOCKBACK_TICKS: u32 = 10;
pub const KNOCKBACK_VX: f32 = 0.12;
pub const KNOCKBACK_VY: f32 = -0.08;
pub const KNOCKBACK_FRICTION: f32 = 0.8;

/// Starts the hit reactions of `enemy`: hitstop and flash, and knockback in
/// direction `knock_dir` (-1 left, 1 right) if given and the enemy allows it.
pub fn react_to_hit(enemy: &mut dyn Enemy, knock_dir: Option<f32>) {
    let knockback = knock_dir.filter(|_| enemy.can_be_knocked_back());
    let feedback = enemy.feedback_mut();
    feedback.hitstop_ticks = HITSTOP_TICKS;
    feedback.flash_ticks = HIT_FLASH_TICKS;
    if let Some(dir) = knockback {
        feedback.knockback_ticks = KNOCKBACK_TICKS;
        let bb = enemy.bb_mut();
        bb.vx = dir * KNOCKBACK_VX;
        bb.vy = KNOCKBACK_VY;
    }
}

/// Short-lived reactions to being hit, counted in ticks. `Game` runs them
/// (the enemy's own update is skipped meanwhile); the renderer draws the flash.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct HitFeedback {
    /// The enemy is frozen in place.
    pub hitstop_ticks: u32,
    /// The enemy is drawn white.
    pub flash_ticks: u32,
    /// The enemy flies back (after the hitstop): physics only, no AI.
    pub knockback_ticks: u32,
}

/// Enemies only hurt the player with their body minus this much on every
/// side (2 px), so just touching an enemy's outline doesn't hurt.
pub const ENEMY_DAMAGE_INSET: f32 = 2.0 / 16.0;

pub trait Enemy {
    fn bb(&self) -> &BoundingBox;
    fn bb_mut(&mut self) -> &mut BoundingBox;
    fn feedback(&self) -> &HitFeedback;
    fn feedback_mut(&mut self) -> &mut HitFeedback;
    /// The colors of the particle burst when the enemy dies.
    fn particle_colors(&self) -> &'static [[f32; 4]];
    /// Whether hits push the enemy back.
    fn can_be_knocked_back(&self) -> bool {
        true
    }

    /// The part of the enemy that hurts the player on contact. Stomps and
    /// player attacks use the full `bb`.
    fn damage_box(&self) -> BoundingBox {
        self.bb().inset(ENEMY_DAMAGE_INSET)
    }
    /// `player` is the player's bounding box, for enemies that react to the player.
    fn update(
        &mut self,
        map: &GameMap,
        player: &BoundingBox,
        ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult>;

    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult;
    fn maybe_damage_player(&self) -> Option<u32>;
    fn draw(&self, out: &mut DrawList);

    fn should_remove(&self) -> bool;
    /// Dies at once, whatever its health (e.g. on spikes). `Game` removes it
    /// with a burst of particles.
    fn kill(&mut self);
    fn get_health(&self) -> Health;

    fn should_render_health_bar(&self) -> bool {
        true
    }
    fn maybe_got_hit_with_sound(
        &mut self,
        hit_type: EnemyHitType,
        ctx: &mut UpdateCtx,
    ) -> EnemyHitResult {
        match self.maybe_got_hit(hit_type) {
            EnemyHitResult::DidNotHit => EnemyHitResult::DidNotHit,
            EnemyHitResult::GotHit => {
                ctx.sound.play(Sound::EnemyHit);
                EnemyHitResult::GotHit
            }
        }
    }
}
