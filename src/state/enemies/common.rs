use crate::sound_handler::Sound;
use crate::state::common::{BoundingBox, Health};
use crate::state::draw::DrawList;
use crate::state::item::Item;
use crate::state::map_like::GameMap;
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
}

/// Enemies only hurt the player with their body minus this much on every
/// side (2 px), so just touching an enemy's outline doesn't hurt.
pub const ENEMY_DAMAGE_INSET: f32 = 2.0 / 16.0;

pub trait Enemy {
    fn bb(&self) -> &BoundingBox;

    /// The part of the enemy that hurts the player on contact. Stomps and
    /// player attacks use the full `bb`.
    fn damage_box(&self) -> BoundingBox {
        self.bb().inset(ENEMY_DAMAGE_INSET)
    }
    fn update(&mut self, map: &GameMap, ctx: &mut UpdateCtx) -> Vec<EnemyUpdateResult>;

    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult;
    fn maybe_damage_player(&self) -> Option<u32>;
    fn draw(&self, out: &mut DrawList);

    fn should_remove(&self) -> bool;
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
