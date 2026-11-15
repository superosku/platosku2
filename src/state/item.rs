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

pub struct Item {
    bb: BoundingBox,
    item_type: ItemType,
    /// Ticks left until the player can collect this item by touching it.
    pickup_delay: u32,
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
            ItemType::SmallStone => (4, 4),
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
        }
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
        let name = match self.item_type {
            ItemType::Coin => "coin",
            ItemType::SmallStone => "small_stone",
            ItemType::LargeStone => "large_stone",
            ItemType::Box => "box",
            ItemType::GreenProjectile => "green_projectile",
        };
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

    pub fn update(&mut self, map: &dyn MapLike) -> Vec<ItemInteractionResult> {
        self.pickup_delay = self.pickup_delay.saturating_sub(1);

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
            ItemType::Box => {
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
            _ => vec![],
        }
    }
}
