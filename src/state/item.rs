use crate::physics::integrate_kinematic;
use crate::sound_handler::Sound;
use crate::state::draw::{DrawList, Sprite};
use crate::state::map_like::MapLike;
use crate::state::particles::Effect;
use crate::state::update_ctx::{GameRng, UpdateCtx};
use crate::state::{BoundingBox, Dir, Pos};
use rand::Rng;
use rand::seq::IndexedRandom;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ItemType {
    Coin,
    SmallStone,
    LargeStone,
    // Sack,
    Box,
    // Vase,
    // Arrow,
    GreenProjectile,
}

impl ItemType {
    pub const ALL: [ItemType; 5] = [
        ItemType::Coin,
        ItemType::SmallStone,
        ItemType::LargeStone,
        ItemType::Box,
        ItemType::GreenProjectile,
    ];

    /// The atlas sprite. Items are drawn over their box exactly, so the box
    /// must be as big as the sprite (or its pixels end up a different size).
    pub fn sprite_name(self) -> &'static str {
        match self {
            ItemType::Coin => "coin",
            ItemType::SmallStone => "small_stone",
            ItemType::LargeStone => "large_stone",
            ItemType::Box => "box",
            ItemType::GreenProjectile => "green_projectile",
        }
    }

    /// How heavy the item is (a crate is 2). Decides what happens when items
    /// hit each other (see `Item::knock_other`).
    pub fn mass(self) -> f32 {
        match self {
            ItemType::Coin | ItemType::SmallStone | ItemType::GreenProjectile => 1.0,
            ItemType::Box => 2.0,
            ItemType::LargeStone => 4.0,
        }
    }

    /// How much of the player's own velocity a thrown item gets: a heavy
    /// item isn't flung much further or higher by running or jumping.
    pub fn inherit_factor(self) -> f32 {
        match self {
            ItemType::LargeStone => 0.3,
            _ => 1.0,
        }
    }

    /// How fast the player throws (or the swing knocks) the item, relative to
    /// a crate: light items fly faster and further, heavy ones slower.
    pub fn push_factor(self) -> f32 {
        match self {
            ItemType::SmallStone => 1.2,
            ItemType::LargeStone => 0.6,
            _ => 1.0,
        }
    }
}

/// The first coin from a broken box can be collected this many ticks after it
/// spawns (not before), so the coins visibly pop out first.
pub const SPAWNED_COIN_PICKUP_DELAY: u32 = 8;

/// Each further coin from the same box becomes collectable this many ticks
/// after the previous one, so coins that land on the player are collected one
/// by one (a quick rising run of notes) instead of all at once.
pub const SPAWNED_COIN_PICKUP_STAGGER: u32 = 5;

/// Upward speed range of coins from a broken box (tiles/tick, negative is up).
const COIN_POP_VY: std::ops::Range<f32> = -0.085..-0.05;

/// Speed range of coins from a broken box away from the player (tiles/tick).
const COIN_POP_FORWARD_VX: std::ops::Range<f32> = 0.005..0.06;

/// A swing knocks a stone this fast (tiles per tick), away from the player,
/// times its `ItemType::push_factor`.
pub const ITEM_SWING_KNOCK_VX: f32 = 0.04;
/// The little hop of a knocked item.
pub const ITEM_KNOCK_VY: f32 = -0.04;
/// How bouncy items hitting each other are: 0 means the two move on
/// together, 1 a perfectly elastic collision.
const ITEM_RESTITUTION: f32 = 0.3;
/// An item falling at least this fast (tiles/tick, a fall of about 1.6 tiles)
/// breaks a crate it hits.
const CRATE_BREAK_MIN_FALL_VY: f32 = 0.15;
/// An item flying sideways at least this fast knocks other items.
const ITEM_FLYING_MIN_VX: f32 = 0.05;
/// After being knocked (or knocking), an item can't be knocked again for this
/// long, so one swing or one collision knocks only once.
const ITEM_KNOCK_COOLDOWN_TICKS: u32 = 12;

pub struct Item {
    bb: BoundingBox,
    item_type: ItemType,
    /// Ticks left until the player can collect this item by touching it.
    pickup_delay: u32,
    /// Ticks until the item can be knocked again (see `ITEM_KNOCK_COOLDOWN_TICKS`).
    knock_cooldown: u32,
    /// A crate hit hard by another item: it breaks open on its next update,
    /// with the coins flying this way.
    broken_towards: Option<Dir>,
}

pub enum ItemInteractionResult {
    RemoveItem,
    IncreaseScore, // TODO: Add amount to increase by
    SpawnItem { item: Item },
    PlayerGotHit,
    Effect(Effect),
}

impl Item {
    pub fn slow_down(&mut self, fraction: f32) {
        self.bb.vx *= fraction;
        self.bb.vy *= fraction;
    }

    pub fn can_hit_enemy(&self) -> bool {
        if let ItemType::GreenProjectile = self.item_type {
            return false;
        }
        self.bb.vx.abs() > 0.001 || self.bb.vy.abs() > 0.001
    }

    pub fn randomize_speed(&mut self, rng: &mut GameRng) {
        let min_max_speed = 0.95;

        let speed = rng.random_range(min_max_speed..1.0 / min_max_speed);
        self.bb.vx *= speed;
        self.bb.vy *= speed;
    }

    pub fn randomize_direction(&mut self, rng: &mut GameRng) {
        let min_max_degrees = 5.0_f32;

        let min_max_radians = min_max_degrees.to_radians();
        let angle = rng.random_range(-min_max_radians..min_max_radians);

        // Taylor series of cos and sin. For |angle| <= 5 degrees the error is below
        // 1e-7, and unlike f32::cos/sin this is identical on every platform.
        let angle_sq = angle * angle;
        let cos = 1.0 - angle_sq / 2.0 + angle_sq * angle_sq / 24.0;
        let sin = angle - angle * angle_sq / 6.0 + angle * angle_sq * angle_sq / 120.0;

        let vx = self.bb.vx;
        let vy = self.bb.vy;

        // rotate (vx, vy)
        self.bb.vx = vx * cos - vy * sin;
        self.bb.vy = vx * sin + vy * cos;
    }

    pub fn new_with_velocity(
        center_x: f32,
        center_y: f32,
        vx: f32,
        vy: f32,
        item_type: ItemType,
    ) -> Self {
        let (width_px, height_px) = match item_type {
            ItemType::Coin => (5, 5),
            ItemType::SmallStone => (5, 5),
            ItemType::LargeStone => (8, 8),
            ItemType::Box => (8, 10),
            ItemType::GreenProjectile => (6, 6),
        };

        let width = width_px as f32 / 16.0;
        let height = height_px as f32 / 16.0;

        Item {
            bb: BoundingBox {
                x: center_x - width / 2.0,
                y: center_y - height / 2.0,
                w: width,
                h: height,
                vx,
                vy,
            },
            item_type,
            pickup_delay: 0,
            knock_cooldown: 0,
            broken_towards: None,
        }
    }

    /// Knocks the item to velocity `(vx, vy)`, unless it was knocked just
    /// before or can't be knocked (projectiles). Returns whether it was.
    pub fn knock(&mut self, vx: f32, vy: f32) -> bool {
        if self.knock_cooldown > 0 || self.item_type == ItemType::GreenProjectile {
            return false;
        }
        self.bb.vx = vx;
        self.bb.vy = vy;
        self.knock_cooldown = ITEM_KNOCK_COOLDOWN_TICKS;
        true
    }

    /// The swing knocks stones (boxes break instead, and coins would only be
    /// knocked away from the player who is about to collect them).
    pub fn knocked_by_swing(&self) -> bool {
        matches!(self.item_type, ItemType::SmallStone | ItemType::LargeStone)
    }

    /// Flying sideways fast enough to knock other items (e.g. thrown).
    pub fn is_flying(&self) -> bool {
        self.can_hit_enemy() && self.bb.vx.abs() >= ITEM_FLYING_MIN_VX
    }

    /// Hard enough to break a crate it hits: flying sideways, or falling fast.
    pub fn breaks_crates(&self) -> bool {
        self.is_flying() || (self.can_hit_enemy() && self.bb.vy >= CRATE_BREAK_MIN_FALL_VY)
    }

    /// This item's speed after hitting an item of `other_mass` moving at
    /// `other_v`, and the other item's (a 1D collision, see `ITEM_RESTITUTION`).
    fn collide(&self, v: f32, other_mass: f32, other_v: f32) -> (f32, f32) {
        let m = self.item_type.mass();
        let momentum = m * v + other_mass * other_v;
        let total = m + other_mass;
        let rel = v - other_v;
        (
            (momentum - other_mass * ITEM_RESTITUTION * rel) / total,
            (momentum + m * ITEM_RESTITUTION * rel) / total,
        )
    }

    /// This item, moving, hit `other`. A crate breaks (and a thrown crate
    /// breaks too); other items are knocked sideways, by weight. Returns
    /// whether anything happened.
    pub fn hit_other(&mut self, other: &mut Item) -> bool {
        if other.item_type == ItemType::Box && other.broken_towards.is_none() {
            if !self.breaks_crates() {
                return false;
            }
            let dir = if self.bb.vx < 0.0 {
                Dir::Left
            } else {
                Dir::Right
            };
            other.broken_towards = Some(dir);
            if self.item_type == ItemType::Box {
                self.broken_towards = Some(dir);
            }
            // Breaking the crate takes as much speed as hitting it would.
            let mass = other.item_type.mass();
            self.bb.vx = self.collide(self.bb.vx, mass, 0.0).0;
            self.bb.vy = self.collide(self.bb.vy, mass, 0.0).0;
            return true;
        }
        if !self.is_flying() {
            return false;
        }
        let (vx, other_vx) = self.collide(self.bb.vx, other.item_type.mass(), other.bb.vx);
        if !other.knock(other_vx, ITEM_KNOCK_VY) {
            return false;
        }
        self.bb.vx = vx;
        self.knock_cooldown = ITEM_KNOCK_COOLDOWN_TICKS;
        true
    }

    pub fn item_type(&self) -> ItemType {
        self.item_type
    }

    pub fn bb(&self) -> &BoundingBox {
        &self.bb
    }

    pub fn new(center_x: f32, center_y: f32, item_type: ItemType) -> Self {
        Self::new_with_velocity(center_x, center_y, 0.0, 0.0, item_type)
    }

    /// Draws the item with its top-left at `(x, y)` (e.g. carried by the player).
    pub fn draw_at(&self, out: &mut DrawList, x: f32, y: f32) {
        let name = self.item_type.sprite_name();
        out.sprite(Sprite::new(name, 0, x, y, self.bb.w, self.bb.h));
    }

    pub fn set_v(&mut self, vx: f32, vy: f32) {
        self.bb.vx = vx;
        self.bb.vy = vy;
    }

    pub fn set_xyv(&mut self, x: f32, y: f32, vx: f32, vy: f32) {
        self.bb.x = x;
        self.bb.y = y;
        self.bb.vx = vx;
        self.bb.vy = vy;
    }

    pub fn overlaps(&self, bb: &BoundingBox) -> bool {
        self.bb.overlaps(bb)
    }

    pub fn overlaps_line(&self, a: &Pos, b: &Pos) -> bool {
        self.bb.overlaps_line(a, b)
    }

    pub fn draw(&self, out: &mut DrawList) {
        self.draw_at(out, self.bb.x, self.bb.y);
    }

    pub fn new_random(center_x: f32, center_y: f32, rng: &mut GameRng) -> Self {
        let item_types = [
            ItemType::Coin,
            ItemType::SmallStone,
            ItemType::LargeStone,
            ItemType::Box,
        ];

        let random_type = item_types.choose(rng).unwrap();

        Item::new(center_x, center_y, *random_type)
    }

    /// Breaks the crate if another item hit it hard (see `hit_other`).
    pub fn break_if_hit(&mut self, ctx: &mut UpdateCtx) -> Vec<ItemInteractionResult> {
        match self.broken_towards {
            Some(dir) => self.break_open(dir, ctx),
            None => vec![],
        }
    }

    pub fn update(&mut self, map: &dyn MapLike) -> Vec<ItemInteractionResult> {
        self.pickup_delay = self.pickup_delay.saturating_sub(1);
        self.knock_cooldown = self.knock_cooldown.saturating_sub(1);

        let res = integrate_kinematic(map, &self.bb, true);

        if res.on_something()
            && let ItemType::GreenProjectile = self.item_type
        {
            return vec![ItemInteractionResult::RemoveItem];
        }

        let old_vy = self.bb.vy;
        self.bb = res.new_bb;

        if res.on_left || res.on_right {
            self.bb.vx = 0.0; // On right/left hits stop x movenment
        }
        if res.on_top || res.on_bottom {
            self.bb.vy = -old_vy * 0.4;
            if self.bb.vy.abs() < 0.04 {
                // Bouncing stops if almost stopped
                self.bb.vy = 0.0;
            }
            self.bb.vx *= 0.90; // Slows down on bottom
            if self.bb.vx.abs() < 0.03 {
                self.bb.vx = 0.0;
            }
        }

        vec![]
    }

    pub fn handle_player_touch(&mut self) -> Vec<ItemInteractionResult> {
        match self.item_type {
            ItemType::Coin if self.pickup_delay > 0 => vec![],
            // The coin sound is played by the game, as part of a coin streak.
            ItemType::Coin => {
                vec![
                    ItemInteractionResult::RemoveItem,
                    ItemInteractionResult::IncreaseScore,
                ]
            }
            ItemType::GreenProjectile => {
                vec![
                    ItemInteractionResult::RemoveItem,
                    ItemInteractionResult::PlayerGotHit,
                ]
            }
            _ => vec![],
        }
    }

    /// The item was hit by the player's swing. `dir` is the way the player
    /// faces (and swings).
    pub fn handle_being_swung(
        &mut self,
        dir: Dir,
        ctx: &mut UpdateCtx,
    ) -> Vec<ItemInteractionResult> {
        match self.item_type {
            ItemType::Box => self.break_open(dir, ctx),
            _ => vec![],
        }
    }

    /// Breaks a crate into coins that fly towards `dir`.
    fn break_open(&mut self, dir: Dir, ctx: &mut UpdateCtx) -> Vec<ItemInteractionResult> {
        let mut results = vec![
            ItemInteractionResult::RemoveItem,
            ItemInteractionResult::Effect(Effect::WoodChips {
                x: self.bb.x + self.bb.w * 0.5,
                y: self.bb.y + self.bb.h * 0.5,
            }),
        ];
        let forward = if dir.goes_right() { 1.0 } else { -1.0 };
        for i in 0..ctx.rng.random_range(3..=5) {
            // The coins fly away from the player, mostly sideways, with
            // a small hop of varying height.
            let vy = ctx.rng.random_range(COIN_POP_VY.clone());
            let vx = forward * ctx.rng.random_range(COIN_POP_FORWARD_VX.clone());
            let mut coin = Item::new_with_velocity(
                self.bb.x + self.bb.w * 0.5,
                self.bb.y + self.bb.h * 0.5,
                vx,
                vy,
                ItemType::Coin,
            );
            coin.pickup_delay = SPAWNED_COIN_PICKUP_DELAY + i * SPAWNED_COIN_PICKUP_STAGGER;
            results.push(ItemInteractionResult::SpawnItem { item: coin })
        }
        ctx.sound.play(Sound::Clink);
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas_info::AtlasInfo;
    use crate::state::common::TILE_SIZE;

    #[test]
    fn item_boxes_are_as_big_as_their_sprites() {
        let atlas = AtlasInfo::load_from_file();
        for item_type in ItemType::ALL {
            let item = Item::new(0.0, 0.0, item_type);
            let rect = atlas.get_rect(item_type.sprite_name(), 0);
            let box_px = (item.bb().w * TILE_SIZE, item.bb().h * TILE_SIZE);
            assert_eq!(
                box_px,
                (rect.w as f32, rect.h as f32),
                "{item_type:?}: the box (in px) should match the sprite"
            );
        }
    }
}
