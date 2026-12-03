use crate::physics::integrate_kinematic;
use crate::sound_handler::Sound;
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::map_like::MapLike;
use crate::state::particles::Effect;
use crate::state::update_ctx::{GameRng, UpdateCtx};
use crate::state::{BoundingBox, Dir, Pos};
use rand::Rng;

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
    /// The wall spitter's shot: flies straight (no gravity) until it hits
    /// something.
    Seed,
}

impl ItemType {
    pub const ALL: [ItemType; 6] = [
        ItemType::Coin,
        ItemType::SmallStone,
        ItemType::LargeStone,
        ItemType::Box,
        ItemType::GreenProjectile,
        ItemType::Seed,
    ];

    /// An enemy's shot: it hurts the player on touch (through the hurtbox),
    /// disappears when it hits anything, and isn't knocked or thrown.
    pub fn is_projectile(self) -> bool {
        matches!(self, ItemType::GreenProjectile | ItemType::Seed)
    }

    /// Whether gravity pulls the item down.
    pub fn falls(self) -> bool {
        self != ItemType::Seed
    }

    /// The atlas sprite. Items are drawn over their box exactly, so the box
    /// must be as big as the sprite (or its pixels end up a different size).
    pub fn sprite_name(self) -> &'static str {
        match self {
            ItemType::Coin => "coin",
            ItemType::SmallStone => "small_stone",
            ItemType::LargeStone => "large_stone",
            ItemType::Box => "box",
            ItemType::GreenProjectile => "green_projectile",
            ItemType::Seed => "seed",
        }
    }

    /// Width and height of the item's box, in tiles.
    pub fn size(self) -> (f32, f32) {
        let (width_px, height_px) = match self {
            ItemType::Coin => (5, 5),
            ItemType::SmallStone => (5, 5),
            ItemType::LargeStone => (8, 8),
            ItemType::Box => (8, 10),
            ItemType::GreenProjectile => (6, 6),
            ItemType::Seed => (4, 4),
        };
        (width_px as f32 / 16.0, height_px as f32 / 16.0)
    }

    /// How heavy the item is (a crate is 2). Decides what happens when items
    /// hit each other (see `Item::knock_other`).
    pub fn mass(self) -> f32 {
        match self {
            ItemType::Coin | ItemType::SmallStone | ItemType::GreenProjectile | ItemType::Seed => {
                1.0
            }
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
/// A hard item (stone, crate) falling at least this fast (tiles/tick) hurts
/// the player it lands on: a drop of about 1-1.2 tiles onto the head (its
/// center must still be above the hurtbox's middle). Flying sideways it hurts
/// at `ITEM_FLYING_MIN_VX`.
pub const ITEM_HURT_MIN_FALL_VY: f32 = 0.15;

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
    /// False for an item the player just threw or dropped, or that was
    /// knocked while touching the player, until it has stopped touching the
    /// player: it can't hurt the player (or hit other items, if thrown)
    /// before that.
    clear_of_player: bool,
    /// Stops dead on its next landing instead of bouncing and sliding (a
    /// stone thrown by an enemy: it lands where it was aimed).
    stops_on_landing: bool,
}

pub enum ItemInteractionResult {
    RemoveItem,
    IncreaseScore, // TODO: Add amount to increase by
    SpawnItem {
        item: Item,
    },
    /// The item turns into this enemy (e.g. a curled-up enemy uncurling).
    SpawnEnemy(Box<dyn Enemy>),
    PlayerGotHit,
    Effect(Effect),
}

impl Item {
    pub fn slow_down(&mut self, fraction: f32) {
        self.bb.vx *= fraction;
        self.bb.vy *= fraction;
    }

    pub fn can_hit_enemy(&self) -> bool {
        // Enemy shots, and stones an enemy threw (until they land), don't
        // hit enemies: the thrower would hit itself.
        if self.item_type.is_projectile() || self.stops_on_landing {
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
        let (width, height) = item_type.size();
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
            clear_of_player: true,
            stops_on_landing: false,
        }
    }

    /// Knocks the item to velocity `(vx, vy)`, unless it was knocked just
    /// before or can't be knocked (projectiles). Returns whether it was.
    ///
    /// A knocked item can't hurt the player until it has stopped touching
    /// them, like a thrown one: the caller follows a knock with
    /// `update_clear_of`, which clears it again at once if it isn't touching.
    pub fn knock(&mut self, vx: f32, vy: f32) -> bool {
        if self.knock_cooldown > 0 || self.item_type.is_projectile() {
            return false;
        }
        self.bb.vx = vx;
        self.bb.vy = vy;
        self.knock_cooldown = ITEM_KNOCK_COOLDOWN_TICKS;
        self.clear_of_player = false;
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

    /// The `index`th coin popping out of something (a crate, a dead mimic)
    /// at `(x, y)` with velocity `(vx, vy)`: collectable after
    /// `SPAWNED_COIN_PICKUP_DELAY`, each further one a little later.
    pub fn popped_coin(x: f32, y: f32, vx: f32, vy: f32, index: u32) -> Item {
        let mut coin = Item::new_with_velocity(x, y, vx, vy, ItemType::Coin);
        coin.pickup_delay = SPAWNED_COIN_PICKUP_DELAY + index * SPAWNED_COIN_PICKUP_STAGGER;
        coin
    }

    /// The item stops dead when it next lands (see `stops_on_landing`).
    pub fn stop_on_landing(mut self) -> Self {
        self.stops_on_landing = true;
        self
    }

    /// The player just threw or dropped this item: it can't hurt them until
    /// it has stopped touching them (see `update_clear_of`).
    pub fn leave_thrower(&mut self) {
        self.clear_of_player = false;
    }

    /// Notes when the item no longer touches the player's box `bb`.
    pub fn update_clear_of(&mut self, bb: &BoundingBox) {
        if !self.clear_of_player && !self.overlaps(bb) {
            self.clear_of_player = true;
        }
    }

    /// Whether this item would hurt something at `target` (overlap not
    /// checked): a stone or crate that has left its thrower, falling fast
    /// onto the target or flying fast sideways towards it.
    pub fn hurts(&self, target: &BoundingBox) -> bool {
        let hard = matches!(
            self.item_type,
            ItemType::SmallStone | ItemType::LargeStone | ItemType::Box
        );
        if !hard || !self.clear_of_player {
            return false;
        }
        let me = self.bb.center();
        let it = target.center();
        let falling_onto = self.bb.vy >= ITEM_HURT_MIN_FALL_VY && me.y < it.y;
        let flying_at = self.bb.vx.abs() >= ITEM_FLYING_MIN_VX && (it.x - me.x) * self.bb.vx > 0.0;
        falling_onto || flying_at
    }

    /// The item hurt the player (at `target`): it bounces off them, and a
    /// crate breaks open (on its next update, coins flying the way it went).
    pub fn bounce_off_player(&mut self, target: &BoundingBox) {
        let me = self.bb.center();
        let it = target.center();
        if self.bb.vy >= ITEM_HURT_MIN_FALL_VY && me.y < it.y {
            self.bb.vy = -self.bb.vy * 0.4;
            self.bb.vx *= 0.5;
        } else {
            self.bb.vx = -self.bb.vx * 0.3;
        }
        if self.item_type == ItemType::Box && self.broken_towards.is_none() {
            let dir = if me.x < it.x { Dir::Left } else { Dir::Right };
            self.broken_towards = Some(dir);
        }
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
    /// whether anything happened. An item that hasn't left its thrower yet
    /// hits nothing: a collision inside the player (e.g. with a stone they
    /// stand on) could stop a throw there and drop it back on their head.
    pub fn hit_other(&mut self, other: &mut Item) -> bool {
        if !self.clear_of_player {
            return false;
        }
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

        let res = integrate_kinematic(map, &self.bb, self.item_type.falls());

        if res.on_something() && self.item_type.is_projectile() {
            return vec![ItemInteractionResult::RemoveItem];
        }

        let old_vy = self.bb.vy;
        self.bb = res.new_bb;

        if res.on_left || res.on_right {
            self.bb.vx = 0.0; // On right/left hits stop x movenment
        }
        if res.on_bottom && self.stops_on_landing {
            self.stops_on_landing = false;
            self.bb.vx = 0.0;
            self.bb.vy = 0.0;
        } else if res.on_top || res.on_bottom {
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
            ItemType::GreenProjectile | ItemType::Seed => {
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
            ItemInteractionResult::Effect({
                let mut drawn = DrawList::new();
                self.draw(&mut drawn);
                Effect::shatter(&drawn, self.bb.vx, self.bb.vy)
            }),
        ];
        let forward = dir.sign();
        for i in 0..ctx.rng.random_range(3..=5) {
            // The coins fly away from the player, mostly sideways, with
            // a small hop of varying height.
            let vy = ctx.rng.random_range(COIN_POP_VY.clone());
            let vx = forward * ctx.rng.random_range(COIN_POP_FORWARD_VX.clone());
            let coin = Item::popped_coin(
                self.bb.x + self.bb.w * 0.5,
                self.bb.y + self.bb.h * 0.5,
                vx,
                vy,
                i,
            );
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

    /// A player-sized box with its center at (10, 10).
    fn target() -> BoundingBox {
        BoundingBox {
            x: 10.0 - 0.25,
            y: 10.0 - 0.4,
            w: 0.5,
            h: 0.8,
            vx: 0.0,
            vy: 0.0,
        }
    }

    /// An item centered at (x, y) moving at (vx, vy).
    fn item(item_type: ItemType, x: f32, y: f32, vx: f32, vy: f32) -> Item {
        Item::new_with_velocity(x, y, vx, vy, item_type)
    }

    #[test]
    fn a_hard_item_flying_sideways_at_the_target_hurts() {
        for item_type in [ItemType::SmallStone, ItemType::LargeStone, ItemType::Box] {
            let v = ITEM_FLYING_MIN_VX;
            assert!(
                item(item_type, 9.8, 10.0, v, 0.0).hurts(&target()),
                "{item_type:?} from the left"
            );
            assert!(
                item(item_type, 10.2, 10.0, -v, 0.0).hurts(&target()),
                "{item_type:?} from the right"
            );
            // Away from the target, or too slow.
            assert!(
                !item(item_type, 10.2, 10.0, v, 0.0).hurts(&target()),
                "{item_type:?} going away right"
            );
            assert!(
                !item(item_type, 9.8, 10.0, -v, 0.0).hurts(&target()),
                "{item_type:?} going away left"
            );
            let slow = v - 0.001;
            assert!(
                !item(item_type, 9.8, 10.0, slow, 0.0).hurts(&target()),
                "{item_type:?} slow from the left"
            );
            assert!(
                !item(item_type, 10.2, 10.0, -slow, 0.0).hurts(&target()),
                "{item_type:?} slow from the right"
            );
        }
    }

    #[test]
    fn a_hard_item_falling_onto_the_target_hurts() {
        let v = ITEM_HURT_MIN_FALL_VY;
        assert!(item(ItemType::SmallStone, 10.0, 9.7, 0.0, v).hurts(&target()));
        assert!(
            !item(ItemType::SmallStone, 10.0, 9.7, 0.0, v - 0.001).hurts(&target()),
            "too slow"
        );
        // Already below the middle of the target (e.g. the player jumped onto it).
        assert!(!item(ItemType::SmallStone, 10.0, 10.2, 0.0, v).hurts(&target()));
        // Rising into the target doesn't hurt either.
        assert!(!item(ItemType::SmallStone, 10.0, 10.2, 0.0, -v).hurts(&target()));
    }

    #[test]
    fn coins_and_projectiles_never_hurt_this_way() {
        // (The burrower's projectile hurts through `handle_player_touch`.)
        for item_type in [ItemType::Coin, ItemType::GreenProjectile, ItemType::Seed] {
            assert!(
                !item(item_type, 9.8, 10.0, 0.3, 0.0).hurts(&target()),
                "{item_type:?}"
            );
            assert!(
                !item(item_type, 10.0, 9.7, 0.0, 0.3).hurts(&target()),
                "{item_type:?}"
            );
        }
    }

    #[test]
    fn a_thrown_item_hurts_only_after_leaving_the_thrower() {
        let mut stone = item(ItemType::SmallStone, 9.8, 10.0, 0.2, 0.0);
        stone.leave_thrower();
        assert!(!stone.hurts(&target()), "just thrown");
        stone.update_clear_of(&target());
        assert!(!stone.hurts(&target()), "still touching the thrower");
        let far = BoundingBox {
            x: 20.0,
            ..target()
        };
        stone.update_clear_of(&far);
        assert!(stone.hurts(&target()), "has left the thrower once");
    }

    #[test]
    fn an_item_knocked_while_touching_the_player_hurts_only_after_leaving_them() {
        let far = BoundingBox {
            x: 20.0,
            ..target()
        };
        // Knocked inside the player, towards their center.
        let mut stone = item(ItemType::LargeStone, 9.8, 10.0, 0.0, 0.0);
        assert!(stone.knock(0.2, 0.0));
        stone.update_clear_of(&target());
        assert!(!stone.hurts(&target()), "started moving inside the player");
        stone.update_clear_of(&far);
        assert!(stone.hurts(&target()), "has left the player once");

        // Knocked while not touching the player: it can hurt at once.
        let mut stone = item(ItemType::LargeStone, 9.0, 10.0, 0.0, 0.0);
        assert!(stone.knock(0.2, 0.0));
        stone.update_clear_of(&target());
        assert!(
            stone.hurts(&target()),
            "started moving away from the player"
        );
    }

    #[test]
    fn a_thrown_item_hits_other_items_only_after_leaving_the_thrower() {
        for other_type in [ItemType::LargeStone, ItemType::Box] {
            let mut stone = item(ItemType::SmallStone, 10.0, 10.0, 0.2, -0.2);
            let mut other = item(other_type, 10.0, 10.0, 0.0, 0.0);
            stone.leave_thrower();
            assert!(!stone.hit_other(&mut other), "{other_type:?}: just thrown");
            assert_eq!(
                (stone.bb().vx, stone.bb().vy),
                (0.2, -0.2),
                "{other_type:?}"
            );
            assert_eq!(other.bb().vx, 0.0, "{other_type:?}");
            assert!(other.broken_towards.is_none(), "{other_type:?}");
            let far = BoundingBox {
                x: 20.0,
                ..target()
            };
            stone.update_clear_of(&far);
            assert!(stone.hit_other(&mut other), "{other_type:?}: has left");
        }
    }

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
