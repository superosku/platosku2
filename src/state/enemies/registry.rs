//! Every enemy type in one table. Spawning, the sprite name, the ASCII
//! letter of test rooms and the editor's enemy tools all read from it, so a
//! new enemy is one row here (plus its `ObjectTemplateType` variant, its
//! module and its sprite).

use crate::state::enemies::{
    Bat, Burrower, CeilingBat, Dummy, Enemy, Mimic, Slime, Snake, Spitter, Worm,
};
use crate::state::map_like::ObjectTemplateType;
use crate::state::update_ctx::GameRng;

/// One enemy type.
pub struct EnemyKind {
    /// What room files store for it.
    pub object_type: ObjectTemplateType,
    /// Its character in `Room::from_ascii` rooms (tests).
    pub letter: char,
    /// Its atlas sprite; frame 0 is also its editor icon.
    pub sprite: &'static str,
    /// Placeable in the editor (and in its level list and filter).
    pub in_editor: bool,
    /// Makes one with its bounding box's top-left at `(x, y)`.
    pub spawn: fn(f32, f32, &mut GameRng) -> Box<dyn Enemy>,
}

/// All enemies, in the editor's order.
pub static ENEMIES: &[EnemyKind] = &[
    EnemyKind {
        object_type: ObjectTemplateType::Bat,
        letter: 'b',
        sprite: "bat",
        in_editor: true,
        spawn: |x, y, rng| Box::new(Bat::new(x, y, rng)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Slime,
        letter: 's',
        sprite: "slime",
        in_editor: true,
        spawn: |x, y, _| Box::new(Slime::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Worm,
        letter: 'w',
        sprite: "worm",
        in_editor: true,
        spawn: |x, y, _| Box::new(Worm::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Burrower,
        letter: 'u',
        sprite: "burrower",
        in_editor: true,
        spawn: |x, y, _| Box::new(Burrower::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::CeilingBat,
        letter: 'c',
        sprite: "ceiling_bat",
        in_editor: true,
        spawn: |x, y, _| Box::new(CeilingBat::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Spitter,
        letter: 'p',
        sprite: "spitter",
        in_editor: true,
        spawn: |x, y, _| Box::new(Spitter::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Mimic,
        letter: 'm',
        sprite: "mimic",
        in_editor: true,
        spawn: |x, y, _| Box::new(Mimic::new(x, y)),
    },
    EnemyKind {
        object_type: ObjectTemplateType::Snake,
        letter: 'n',
        sprite: "snake_head",
        in_editor: true,
        spawn: |x, y, _| Box::new(Snake::new(x, y)),
    },
    // Only for automated tests; it draws itself as a box (no sprite).
    EnemyKind {
        object_type: ObjectTemplateType::Dummy,
        letter: 'd',
        sprite: "dummy",
        in_editor: false,
        spawn: |x, y, _| Box::new(Dummy::new(x, y)),
    },
];

/// The enemy a template type spawns, or `None` for an item.
pub fn enemy_kind(object_type: ObjectTemplateType) -> Option<&'static EnemyKind> {
    ENEMIES.iter().find(|k| k.object_type == object_type)
}

/// The enemy with this ASCII letter.
pub fn enemy_by_letter(letter: char) -> Option<&'static EnemyKind> {
    ENEMIES.iter().find(|k| k.letter == letter)
}

/// The enemies placeable in the editor, in order.
pub fn editor_enemies() -> impl Iterator<Item = &'static EnemyKind> {
    ENEMIES.iter().filter(|k| k.in_editor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas_info::AtlasInfo;

    #[test]
    fn every_enemy_is_listed_once_with_its_own_letter() {
        for (i, a) in ENEMIES.iter().enumerate() {
            for b in &ENEMIES[i + 1..] {
                assert_ne!(a.object_type, b.object_type);
                assert_ne!(
                    a.letter, b.letter,
                    "{:?} {:?}",
                    a.object_type, b.object_type
                );
            }
            assert_eq!(a.object_type.item_type(), None, "{:?}", a.object_type);
        }
    }

    #[test]
    fn enemy_letters_are_free_in_ascii_rooms() {
        // The characters `Room::from_ascii` uses for tiles, doors and items.
        let taken = "#W. H-+SEAL<>^vxoO$";
        for kind in ENEMIES {
            assert!(!taken.contains(kind.letter), "{:?}", kind.object_type);
        }
    }

    #[test]
    fn every_editor_enemy_has_a_sprite() {
        let atlas = AtlasInfo::load_from_file();
        let sprites = atlas.sprites();
        for kind in editor_enemies() {
            assert!(
                sprites.get(kind.sprite).is_some_and(|f| f.contains(&0)),
                "{} has no frame 0 in the atlas",
                kind.sprite
            );
        }
    }
}
