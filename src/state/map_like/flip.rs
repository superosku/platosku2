//! Flipping rooms left-right (`Room::flippable`): the map generator plays a
//! flippable room mirrored half the time, for variety at no design cost. Only
//! sideways: gravity, ladders and ceilings make up and down too different.

use super::common::{DoorDir, ObjectTemplate, RoomDoor};
use super::room::Room;
use super::variant::RoomVariant;

/// Mirrors the world column `x` within the columns `left..left + width`.
fn flip_column(x: i32, left: i32, width: u32) -> i32 {
    2 * left + width as i32 - 1 - x
}

impl Room {
    /// The room mirrored left-right in place (same position and size):
    /// tiles, doors and their layers, variants and objects. Flipping twice
    /// gives the room back.
    pub fn flipped(&self) -> Room {
        let mut room = self.clone();
        let (left, width) = (self.get_pos().0, self.w);
        for y in 0..self.h {
            for x in 0..self.w {
                let (base, overlay) = self.get_absolute(self.w - 1 - x, y);
                room.set_base_absolute(x, y, base);
                room.set_overlay_absolute(x, y, overlay);
            }
        }
        for door in room.doors_mut() {
            *door = door.flipped(left, width);
        }
        for template in &mut room.object_templates {
            *template = template.flipped(left, width);
        }
        for variant in &mut room.variants {
            *variant = variant.flipped(left, width);
        }
        room.update_overlays_cache();
        room
    }
}

impl RoomDoor {
    /// The door of a room mirrored within `left..left + width` (world
    /// columns, for its layer): its own `x` is relative to the room.
    fn flipped(&self, left: i32, width: u32) -> RoomDoor {
        RoomDoor {
            x: width - 1 - self.x,
            y: self.y,
            dir: match self.dir {
                DoorDir::Left => DoorDir::Right,
                DoorDir::Right => DoorDir::Left,
                vertical => vertical,
            },
            layer: self.layer.flipped(left, width),
        }
    }
}

impl RoomVariant {
    /// The variant mirrored within the world columns `left..left + width`.
    pub fn flipped(&self, left: i32, width: u32) -> RoomVariant {
        let mut flipped = RoomVariant::default();
        flipped.object_templates = (self.object_templates.iter())
            .map(|template| template.flipped(left, width))
            .collect();
        for (x, y) in self.painted_cells() {
            let (base, overlay) = self.get(x, y);
            flipped.set(flip_column(x, left, width), y, base, overlay);
        }
        flipped
    }
}

impl ObjectTemplate {
    /// The template mirrored within the world columns `left..left + width`:
    /// its bounding box lands mirrored, and an enemy spawns facing the other
    /// way (see `Enemy::flip_facing`).
    pub fn flipped(&self, left: i32, width: u32) -> ObjectTemplate {
        let bb = self.get_bb();
        let mut flipped = self.clone();
        let x = (2 * left + width as i32) as f32 - bb.x - bb.w;
        flipped.translate(x - bb.x, 0.0);
        flipped.toggle_flipped();
        flipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::common::{BaseTile, MapLike, ObjectTemplateType, OverlayTile};
    use crate::state::update_ctx::GameRng;
    use rand::{Rng, SeedableRng};

    /// A 6x4 room at (10, 20), different on each side: a ladder on the left,
    /// a slime and a right door, a crate, and a variant and a door layer
    /// painted on the left.
    fn room() -> Room {
        let mut room = Room::from_ascii(
            10,
            20,
            &[
                "######", //
                "#H.s.>", //
                "#H..x#", //
                "######", //
            ],
        );
        let mut variant = RoomVariant::default();
        variant.set(12, 21, Some(BaseTile::Wood), None);
        variant
            .object_templates
            .push(ObjectTemplate::new(13.0, 22.25, ObjectTemplateType::Coin));
        room.variants.push(variant);
        room.door_layer_mut(0).expect("the right door").set(
            14,
            22,
            None,
            Some(OverlayTile::Platform),
        );
        room
    }

    fn rows(room: &Room) -> Vec<String> {
        let (x0, y0) = room.get_pos();
        (0..room.h as i32)
            .map(|y| {
                (0..room.w as i32)
                    .map(|x| match room.get_at(x0 + x, y0 + y) {
                        (_, OverlayTile::Ladder) => 'H',
                        (_, OverlayTile::Platform) => '-',
                        (BaseTile::Stone, _) => '#',
                        (BaseTile::Wood, _) => 'W',
                        _ => '.',
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn tiles_are_mirrored_in_place() {
        let flipped = room().flipped();
        assert_eq!((flipped.get_pos(), flipped.w, flipped.h), ((10, 20), 6, 4));
        assert_eq!(rows(&flipped), ["######", "#...H#", "#...H#", "######"]);
        assert!(flipped.is_ladder_at(14, 21), "the overlay cache follows");
    }

    #[test]
    fn doors_swap_sides_and_keep_their_layer() {
        let flipped = room().flipped();
        let door = &flipped.get_doors()[0];
        assert_eq!((door.x, door.y, door.dir), (0, 1, DoorDir::Left));
        assert_eq!(door.layer.painted_cells(), [(11, 22)]);
        let mut with_layer = flipped.clone();
        with_layer.apply_door_layers(|_| true);
        assert!(with_layer.is_platform_at(11, 22));
    }

    #[test]
    fn objects_keep_their_distance_from_the_other_wall() {
        let original = room();
        let flipped = original.flipped();
        let (left, right) = (10.0, 16.0);
        for (a, b) in original
            .object_templates
            .iter()
            .zip(&flipped.object_templates)
        {
            let (a, b) = (a.get_bb(), b.get_bb());
            assert_eq!(b.x - left, right - (a.x + a.w), "{a:?} -> {b:?}");
            assert_eq!((b.y, b.w), (a.y, a.w));
        }
    }

    #[test]
    fn variants_are_mirrored_too() {
        let resolved = room().flipped().resolve(Some(0));
        assert_eq!(resolved.get_at(13, 21).0, BaseTile::Wood);
        let coin = resolved
            .object_templates
            .last()
            .expect("the variant's coin");
        assert_eq!(coin.get_bb().x + coin.get_bb().w, 16.0 - 3.0);
    }

    #[test]
    fn flipping_twice_gives_the_room_back() {
        let original = room();
        assert!(original.flipped().flipped().same_content(&original));
        assert!(!original.flipped().same_content(&original));
    }

    #[test]
    fn a_flippable_room_is_flipped_half_the_time_independent_of_its_version() {
        let mut room = room();
        room.flippable = true;
        let mut rng = GameRng::seed_from_u64(1);
        // [version][flipped]: the ladder is on the left unless flipped, the
        // variant's wood is at 12 or (flipped) 13.
        let mut counts = [[0; 2]; 2];
        for _ in 0..4000 {
            let chosen = room.choose_version(&mut rng);
            let flipped = chosen.is_ladder_at(14, 21);
            let is_variant = chosen.get_at(if flipped { 13 } else { 12 }, 21).0 == BaseTile::Wood;
            counts[usize::from(is_variant)][usize::from(flipped)] += 1;
        }
        for count in counts.iter().flatten() {
            assert!((900..=1100).contains(count), "{counts:?}");
        }
    }

    #[test]
    fn a_room_that_cant_flip_never_does_and_uses_no_random_numbers() {
        let plain = Room::from_ascii(0, 0, &["####", "#H.>", "####"]);
        let mut rng = GameRng::seed_from_u64(5);
        for _ in 0..100 {
            assert!(plain.choose_version(&mut rng).is_ladder_at(1, 1));
        }
        assert_eq!(
            rng.random::<u64>(),
            GameRng::seed_from_u64(5).random::<u64>()
        );
    }

    #[test]
    fn flippable_is_saved_only_when_on() {
        let mut room = Room::from_ascii(0, 0, &["###", "#.>", "###"]);
        assert!(!serde_json::to_string(&room).unwrap().contains("flippable"));
        room.flippable = true;
        let json = serde_json::to_string(&room).unwrap();
        assert!(
            serde_json::from_str::<Room>(&json).unwrap().flippable,
            "{json}"
        );
    }
}
