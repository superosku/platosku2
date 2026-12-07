use crate::state::common::BoundingBox;
use crate::state::draw::Sprite;
use crate::state::enemies::Enemy;
use crate::state::enemies::registry::{EnemyKind, enemy_kind};
use crate::state::item::{Item, ItemType};
use crate::state::map_like::{Room, RoomVariant};
use crate::state::update_ctx::GameRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TILE_REVISION: AtomicU64 = AtomicU64::new(1);

/// A fresh value for [`MapLike::tile_revision`], unique within this process.
/// It only tells the renderer when to rebuild its cached tile meshes and never
/// affects game logic, so it doesn't break determinism.
pub fn new_tile_revision() -> u64 {
    NEXT_TILE_REVISION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Serialize, Deserialize, Eq, PartialEq, Clone, Copy, Debug)]
pub enum BaseTile {
    NotPartOfRoom = 0,
    Empty = 1,
    Stone = 2,
    Wood = 3,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayTile {
    None = 0,
    Ladder = 1,
    Platform = 2,
    LadderPlatform = 3,
    StartDoor = 4,
    /// Leads to the next floor (press up in front of it).
    ExitDoor = 5,
    /// Spikes in the lower half of the tile (not solid). Landing on them
    /// kills; see `state::spikes`.
    Spikes = 6,
    /// A ladder and spikes on the same tile.
    LadderSpikes = 7,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct OverlayInfo {
    pub tile: OverlayTile,
    pub x: i32,
    pub y: i32,
}

pub trait MapLike {
    /// Returns (origin_x, origin_y, width, height) in tile coordinates for the map bounds.
    fn get_bounds(&self) -> (i32, i32, u32, u32);
    fn get_at(&self, tx: i32, ty: i32) -> (BaseTile, OverlayTile);
    fn set_base(&mut self, x: i32, y: i32, tile: BaseTile);
    fn set_overlay(&mut self, x: i32, y: i32, tile: OverlayTile);
    fn get_overlays(&self) -> &Vec<OverlayInfo>;
    /// Changes whenever the tiles change. Two maps with the same revision have
    /// the same tiles (a clone keeps the revision of the original).
    fn tile_revision(&self) -> u64;
    fn overlaps_solid(&self, x: f32, y: f32, w: f32, h: f32) -> bool;

    fn is_ladder_at(&self, tx: i32, ty: i32) -> bool {
        matches!(
            self.get_at(tx, ty),
            (_, OverlayTile::Ladder)
                | (_, OverlayTile::LadderPlatform)
                | (_, OverlayTile::LadderSpikes)
        )
    }
    fn is_spikes_at(&self, tx: i32, ty: i32) -> bool {
        matches!(
            self.get_at(tx, ty),
            (_, OverlayTile::Spikes) | (_, OverlayTile::LadderSpikes)
        )
    }
    fn is_platform_at(&self, tx: i32, ty: i32) -> bool {
        matches!(
            self.get_at(tx, ty),
            (_, OverlayTile::Platform) | (_, OverlayTile::LadderPlatform)
        )
    }
    fn is_solid_at_tile(&self, tx: i32, ty: i32) -> bool {
        let (base, _overlay) = self.get_at(tx, ty);
        match base {
            BaseTile::NotPartOfRoom => true,
            BaseTile::Empty => false,
            BaseTile::Stone => true,
            BaseTile::Wood => true,
        }
    }
    fn _overlaps_solid_tile(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self._is_solid_at_f_tile(x, y)
            || self._is_solid_at_f_tile(x + w, y)
            || self._is_solid_at_f_tile(x + w, y + h)
            || self._is_solid_at_f_tile(x, y + h)
    }

    fn _is_solid_at_f_tile(&self, tx: f32, ty: f32) -> bool {
        self.is_solid_at_tile(tx.floor() as i32, ty.floor() as i32)
    }

    fn is_room_border(&self, tx: i32, ty: i32) -> bool;
    fn get_room_at_i(&self, x: i32, y: i32) -> Option<(usize, &Room)>;
    fn is_door_at_i(&self, x: i32, y: i32) -> bool;
}

#[derive(Serialize, Deserialize, Clone, Copy, Eq, PartialEq, Debug)]
pub enum DoorDir {
    Left,
    Right,
    Up,
    Down,
}

impl DoorDir {
    /// The direction a door must face to connect to this one.
    pub fn opposite(self) -> DoorDir {
        match self {
            DoorDir::Left => DoorDir::Right,
            DoorDir::Right => DoorDir::Left,
            DoorDir::Up => DoorDir::Down,
            DoorDir::Down => DoorDir::Up,
        }
    }
}

/// A door slot of a room: where the map generator may connect another room
/// (`x`, `y` relative to the room's top-left). Unconnected doors stay walls.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RoomDoor {
    pub x: u32,
    pub y: u32,
    pub dir: DoorDir,
    /// Tiles and objects added to the room only when this door is connected
    /// (e.g. the ladder up to a top door; see [`Room::apply_door_layers`]).
    /// Not saved when empty, so doors without one look as they always did.
    #[serde(default, skip_serializing_if = "RoomVariant::is_empty")]
    pub layer: RoomVariant,
}

impl RoomDoor {
    pub fn new(x: u32, y: u32, dir: DoorDir) -> RoomDoor {
        RoomDoor {
            x,
            y,
            dir,
            layer: RoomVariant::default(),
        }
    }
}

/// What a room's object template spawns: an enemy or an item. New
/// variants go at the end (room files store the names, but keep the order).
/// An enemy also needs its row in `enemies::registry::ENEMIES`; an item, its
/// arm in [`ObjectTemplateType::item_type`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectTemplateType {
    Bat = 0,
    Slime = 1,
    Worm = 2,
    Burrower = 3,
    CeilingBat = 4,
    Crate = 5,
    SmallStone = 6,
    LargeStone = 7,
    Coin = 8,
    /// The test dummy (`enemies::dummy`): only for automated tests (ASCII
    /// `d`), not in the editor. A high number keeps the enemies' numbers free.
    Dummy = 100,
    Spitter = 13,
    Mimic = 12,
    Snake = 14,
}

impl ObjectTemplateType {
    /// The item this template places, or `None` for an enemy.
    pub fn item_type(self) -> Option<ItemType> {
        match self {
            ObjectTemplateType::Crate => Some(ItemType::Box),
            ObjectTemplateType::SmallStone => Some(ItemType::SmallStone),
            ObjectTemplateType::LargeStone => Some(ItemType::LargeStone),
            ObjectTemplateType::Coin => Some(ItemType::Coin),
            _ => None,
        }
    }
}

/// What an object template spawns (see [`ObjectTemplate::spawn`]).
pub enum Spawn {
    Enemy(Box<dyn Enemy>),
    Item(Item),
}

fn full_chance() -> f32 {
    1.0
}

fn is_full_chance(chance: &f32) -> bool {
    *chance >= 1.0
}

/// An enemy or item placed in a room (in the editor). `(x, y)` is the top-left
/// of its bounding box, in world tiles.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ObjectTemplate {
    x: f32,
    y: f32,
    object_type: ObjectTemplateType,
    /// How likely it is to appear in a game, 0..=1 (rolled once when the map
    /// is made). Missing in room files means 1, and 1 isn't saved.
    #[serde(default = "full_chance", skip_serializing_if = "is_full_chance")]
    pub chance: f32,
    /// In a flipped room (see `Room::flipped`): an enemy spawns facing the
    /// other way. Not saved: room files are never flipped.
    #[serde(skip, default)]
    flipped: bool,
}

impl ObjectTemplate {
    pub fn new(x: f32, y: f32, object_type: ObjectTemplateType) -> ObjectTemplate {
        ObjectTemplate {
            x,
            y,
            object_type,
            chance: 1.0,
            flipped: false,
        }
    }

    pub fn with_chance(self, chance: f32) -> ObjectTemplate {
        ObjectTemplate { chance, ..self }
    }

    pub fn object_type(&self) -> ObjectTemplateType {
        self.object_type
    }

    pub(super) fn toggle_flipped(&mut self) {
        self.flipped = !self.flipped;
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
    }

    pub fn get_bb(&self) -> BoundingBox {
        // Only used in the editor, so a throwaway RNG is fine.
        match self.spawn(&mut GameRng::seed_from_u64(0)) {
            Spawn::Enemy(enemy) => *enemy.bb(),
            Spawn::Item(item) => *item.bb(),
        }
    }

    /// The template as the editor draws it.
    pub fn sprite(&self) -> Sprite {
        let bb = self.get_bb();
        match self.object_type.item_type() {
            Some(item_type) => Sprite::new(item_type.sprite_name(), 0, bb.x, bb.y, bb.w, bb.h),
            None => Sprite::around(self.enemy_kind().sprite, 0, &bb),
        }
    }

    /// Rolls the template's chance: whether it appears in this game. A
    /// template at 100 % doesn't use the random generator, so rooms without
    /// chances make the same games as before chances existed.
    pub fn roll(&self, rng: &mut GameRng) -> bool {
        self.chance >= 1.0 || rng.random::<f32>() < self.chance
    }

    pub fn spawn(&self, rng: &mut GameRng) -> Spawn {
        let (x, y) = (self.x, self.y);
        match self.object_type.item_type() {
            Some(item_type) => {
                let (w, h) = item_type.size();
                Spawn::Item(Item::new(x + w / 2.0, y + h / 2.0, item_type))
            }
            None => {
                let mut enemy = (self.enemy_kind().spawn)(x, y, rng);
                if self.flipped {
                    enemy.flip_facing();
                }
                Spawn::Enemy(enemy)
            }
        }
    }

    /// The enemy this template spawns (it isn't an item).
    fn enemy_kind(&self) -> &'static EnemyKind {
        enemy_kind(self.object_type).unwrap_or_else(|| {
            panic!(
                "{:?} is neither an item nor in enemies::registry::ENEMIES",
                self.object_type
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many of `runs` games (seeds 0..runs) spawn the template.
    fn spawned_in(template: &ObjectTemplate, runs: u64) -> u64 {
        (0..runs)
            .filter(|&seed| template.roll(&mut GameRng::seed_from_u64(seed)))
            .count() as u64
    }

    #[test]
    fn the_chance_decides_how_often_an_object_spawns() {
        let crate_at =
            |chance| ObjectTemplate::new(1.0, 1.0, ObjectTemplateType::Crate).with_chance(chance);
        assert_eq!(spawned_in(&crate_at(0.0), 1000), 0);
        assert_eq!(spawned_in(&crate_at(1.0), 1000), 1000);
        let half = spawned_in(&crate_at(0.5), 1000);
        assert!((450..=550).contains(&half), "{half} of 1000 at 50 %");
        let tenth = spawned_in(&crate_at(0.1), 1000);
        assert!((70..=130).contains(&tenth), "{tenth} of 1000 at 10 %");
    }

    #[test]
    fn a_full_chance_uses_no_random_numbers() {
        // So rooms without chances make the same games as before.
        let template = ObjectTemplate::new(1.0, 1.0, ObjectTemplateType::Slime);
        let mut rng = GameRng::seed_from_u64(5);
        assert!(template.roll(&mut rng));
        assert_eq!(
            rng.random::<u64>(),
            GameRng::seed_from_u64(5).random::<u64>()
        );
    }

    #[test]
    fn a_template_without_a_chance_loads_at_100_percent() {
        let json = r#"{"x": 2.0, "y": 3.0, "object_type": "Bat"}"#;
        let template: ObjectTemplate = serde_json::from_str(json).unwrap();
        assert_eq!(template.chance, 1.0);
        // ... and a full chance isn't written, so saved rooms stay as they were
        let saved = serde_json::to_string(&template).unwrap();
        assert!(!saved.contains("chance"), "{saved}");
    }

    #[test]
    fn the_chance_is_saved() {
        let template = ObjectTemplate::new(2.0, 3.0, ObjectTemplateType::Coin).with_chance(0.25);
        let saved = serde_json::to_string(&template).unwrap();
        let loaded: ObjectTemplate = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.chance, 0.25);
        assert_eq!(loaded.object_type(), ObjectTemplateType::Coin);
    }

    #[test]
    fn an_item_template_spawns_an_item_with_its_top_left_at_the_template() {
        let template = ObjectTemplate::new(2.0, 3.0, ObjectTemplateType::LargeStone);
        let Spawn::Item(item) = template.spawn(&mut GameRng::seed_from_u64(0)) else {
            panic!("a large stone should be an item");
        };
        assert_eq!(item.item_type(), ItemType::LargeStone);
        assert_eq!((item.bb().x, item.bb().y), (2.0, 3.0));
        let enemy = ObjectTemplate::new(2.0, 3.0, ObjectTemplateType::Worm);
        assert!(matches!(
            enemy.spawn(&mut GameRng::seed_from_u64(0)),
            Spawn::Enemy(_)
        ));
    }
}
