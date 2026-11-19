//! Room variants: alternative versions of a room, painted on top of its base
//! layout (see [`Room::resolve`]).

use super::common::{BaseTile, DoorDir, MapLike, ObjectTemplate, OverlayTile};
use super::room::Room;
use serde::{Deserialize, Serialize};

/// Changes painted on top of a room. Its tile grid can be anywhere relative to
/// the room (also outside it, to grow the room). Every cell is `None` (no
/// change: the base shows through) or a tile that replaces the base one. See
/// [`Room::resolve`] for the rules.
///
/// Coordinates (`x`, `y`, doors, objects) are in the same tile coordinates
/// as the room's own position and its objects, so the offset from the base
/// room is `x - room.x`.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct RoomVariant {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    base: Vec<Option<BaseTile>>,
    overlay: Vec<Option<OverlayTile>>,
    /// Doors to other rooms added by the variant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doors: Vec<VariantDoor>,
    /// Enemies and items added by the variant (world coordinates, like the room's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_templates: Vec<ObjectTemplate>,
}

/// A door added by a variant, in world tile coordinates.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub struct VariantDoor {
    pub x: i32,
    pub y: i32,
    pub dir: DoorDir,
}

impl RoomVariant {
    /// The grid's (x, y, w, h); w and h are 0 when nothing is painted.
    pub fn get_bounds(&self) -> (i32, i32, u32, u32) {
        (self.x, self.y, self.w, self.h)
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let (rx, ry) = (x - self.x, y - self.y);
        if rx < 0 || ry < 0 || rx >= self.w as i32 || ry >= self.h as i32 {
            return None;
        }
        Some((rx + ry * self.w as i32) as usize)
    }

    /// The painted base and overlay tile at (x, y); `None` means no change.
    pub fn get(&self, x: i32, y: i32) -> (Option<BaseTile>, Option<OverlayTile>) {
        match self.index(x, y) {
            Some(i) => (self.base[i], self.overlay[i]),
            None => (None, None),
        }
    }

    /// Whether the variant changes the tile at (x, y) at all.
    pub fn is_painted(&self, x: i32, y: i32) -> bool {
        let (base, overlay) = self.get(x, y);
        base.is_some() || overlay.is_some()
    }

    /// Paints (x, y): the grid grows to fit and shrinks again around the
    /// painted cells, so `(None, None)` erases the cell.
    pub fn set(&mut self, x: i32, y: i32, base: Option<BaseTile>, overlay: Option<OverlayTile>) {
        if base.is_some() || overlay.is_some() {
            self.grow_to_fit(x, y);
        }
        if let Some(i) = self.index(x, y) {
            self.base[i] = base;
            self.overlay[i] = overlay;
        }
        self.shrink();
    }

    fn grow_to_fit(&mut self, x: i32, y: i32) {
        if self.index(x, y).is_some() {
            return;
        }
        let (x0, y0, x1, y1) = if self.w == 0 || self.h == 0 {
            (x, y, x + 1, y + 1)
        } else {
            (
                self.x.min(x),
                self.y.min(y),
                (self.x + self.w as i32).max(x + 1),
                (self.y + self.h as i32).max(y + 1),
            )
        };
        self.copy_to(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32);
    }

    /// Shrinks the grid to the painted cells (to nothing if none are).
    fn shrink(&mut self) {
        let painted: Vec<(i32, i32)> = (0..self.h as i32)
            .flat_map(|ry| (0..self.w as i32).map(move |rx| (rx, ry)))
            .map(|(rx, ry)| (self.x + rx, self.y + ry))
            .filter(|&(x, y)| self.is_painted(x, y))
            .collect();
        let Some(x0) = painted.iter().map(|p| p.0).min() else {
            self.copy_to(self.x, self.y, 0, 0);
            return;
        };
        let y0 = painted.iter().map(|p| p.1).min().unwrap_or(0);
        let x1 = painted.iter().map(|p| p.0).max().unwrap_or(0) + 1;
        let y1 = painted.iter().map(|p| p.1).max().unwrap_or(0) + 1;
        if (x0, y0, x1 - x0, y1 - y0) != (self.x, self.y, self.w as i32, self.h as i32) {
            self.copy_to(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32);
        }
    }

    /// Replaces the grid with one at (x, y, w, h), keeping the cells inside it.
    fn copy_to(&mut self, x: i32, y: i32, w: u32, h: u32) {
        let mut base = vec![None; (w * h) as usize];
        let mut overlay = vec![None; (w * h) as usize];
        for ry in 0..h as i32 {
            for rx in 0..w as i32 {
                let (b, o) = self.get(x + rx, y + ry);
                base[(rx + ry * w as i32) as usize] = b;
                overlay[(rx + ry * w as i32) as usize] = o;
            }
        }
        (self.x, self.y, self.w, self.h) = (x, y, w, h);
        self.base = base;
        self.overlay = overlay;
    }

    /// Adds a door at (x, y), replacing one the variant had there.
    pub fn set_door(&mut self, x: i32, y: i32, dir: DoorDir) {
        self.remove_door(x, y);
        self.doors.push(VariantDoor { x, y, dir });
    }

    /// Removes the variant's door at (x, y) (base doors are removed by painting a tile over them).
    pub fn remove_door(&mut self, x: i32, y: i32) {
        self.doors.retain(|door| (door.x, door.y) != (x, y));
    }

    /// Moves everything by (dx, dy) tiles (when the room is moved).
    pub fn translate(&mut self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
        for door in &mut self.doors {
            door.x += dx;
            door.y += dy;
        }
        for template in &mut self.object_templates {
            template.translate(dx as f32, dy as f32);
        }
    }

    /// Whether a base door at (x, y) is removed: the variant paints a base
    /// tile there, or adds its own door there.
    pub fn removes_base_door(&self, x: i32, y: i32) -> bool {
        self.get(x, y).0.is_some() || self.doors.iter().any(|d| (d.x, d.y) == (x, y))
    }
}

/// Merges a base tile with a variant cell (see [`Room::resolve`]).
pub fn merge_tile(
    (base, overlay): (BaseTile, OverlayTile),
    (variant_base, variant_overlay): (Option<BaseTile>, Option<OverlayTile>),
) -> (BaseTile, OverlayTile) {
    let (base, overlay) = match (variant_base, variant_overlay) {
        // A painted base tile replaces the base overlay too (with the
        // variant's own overlay, if any): Stone over a ladder clears it.
        (Some(b), o) => (b, o.unwrap_or(OverlayTile::None)),
        (None, Some(o)) => (base, o),
        (None, None) => (base, overlay),
    };
    if base == BaseTile::NotPartOfRoom {
        (base, OverlayTile::None)
    } else {
        (base, overlay)
    }
}

impl Room {
    /// The number of versions of the room: the base and its variants.
    pub fn version_count(&self) -> usize {
        1 + self.variants.len()
    }

    /// One version of the room as a plain room without variants: `None` is
    /// the base, `Some(i)` is `variants[i]` (the base if there is no such
    /// variant). The rules:
    /// - Tiles: where the variant has nothing painted, the base tile shows. A
    ///   painted base tile replaces the base tile *and* its overlay (with the
    ///   variant's overlay there, or none). A painted overlay alone replaces
    ///   just the overlay. `Empty` clears a tile, `NotPartOfRoom` cuts it out
    ///   of the room.
    /// - Bounds: the base and variant grids together, shrunk to the tiles
    ///   that are part of the room, so a variant can grow or shrink a room.
    /// - Doors: the base doors, except where the variant paints a base tile
    ///   (or has its own door), plus the variant's doors. Doors that end up
    ///   outside the room are dropped.
    /// - Objects: the base's, then the variant's.
    pub fn resolve(&self, variant: Option<usize>) -> Room {
        let mut resolved = self.clone();
        resolved.variants.clear();
        let Some(variant) = variant.and_then(|i| self.variants.get(i)) else {
            return resolved;
        };

        let (bx, by, bw, bh) = (self.get_pos().0, self.get_pos().1, self.w, self.h);
        let (vx, vy, vw, vh) = variant.get_bounds();
        let (mut x0, mut y0, mut x1, mut y1) = (bx, by, bx + bw as i32, by + bh as i32);
        if vw > 0 && vh > 0 {
            (x0, y0) = (x0.min(vx), y0.min(vy));
            (x1, y1) = (x1.max(vx + vw as i32), y1.max(vy + vh as i32));
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);

        let mut room = Room::new_empty(x0, y0, w, h, BaseTile::NotPartOfRoom, OverlayTile::None);
        let mut any_part_of_room = false;
        for ry in 0..h {
            for rx in 0..w {
                let (x, y) = (x0 + rx as i32, y0 + ry as i32);
                let base = self
                    .get_relative(x, y)
                    .unwrap_or((BaseTile::NotPartOfRoom, OverlayTile::None));
                let (b, o) = merge_tile(base, variant.get(x, y));
                any_part_of_room |= b != BaseTile::NotPartOfRoom;
                room.set_base_absolute(rx, ry, b);
                room.set_overlay_absolute(rx, ry, o);
            }
        }

        let base_doors = self.get_doors().iter().filter_map(|door| {
            let (x, y) = self.rel_to_abs((door.x, door.y));
            (!variant.removes_base_door(x, y)).then_some((x, y, door.dir))
        });
        let variant_doors = variant.doors.iter().map(|door| (door.x, door.y, door.dir));
        for (x, y, dir) in base_doors.chain(variant_doors) {
            if room.get_at(x, y).0 != BaseTile::NotPartOfRoom {
                room.set_door(x, y, dir);
            }
        }

        room.object_templates = self.object_templates.clone();
        room.object_templates
            .extend(variant.object_templates.iter().cloned());
        room.disabled = self.disabled;
        if any_part_of_room {
            room.resize_shrink();
        }
        room.update_overlays_cache();
        room
    }

    /// A uniformly random version of the room (the base or a variant),
    /// resolved. A room without variants uses no random numbers, so maps
    /// from rooms without variants are the same as before variants existed.
    pub fn choose_version(&self, rng: &mut crate::state::update_ctx::GameRng) -> Room {
        use rand::Rng;
        if self.variants.is_empty() {
            return self.resolve(None);
        }
        let version = rng.random_range(0..self.version_count());
        self.resolve(version.checked_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::common::{ObjectTemplateType, RoomDoor};
    use crate::state::update_ctx::GameRng;
    use rand::{Rng, SeedableRng};

    /// A 5x4 room at (10, 20): a ladder at (12, 22), a right door at (14, 21)
    /// and a slime.
    fn base_room() -> Room {
        let mut room = Room::from_ascii(
            10,
            20,
            &[
                "#####", //
                "#.s.>", //
                "#.H.#", //
                "#####", //
            ],
        );
        room.variants.push(RoomVariant::default());
        room
    }

    fn resolved(room: &Room) -> Room {
        room.resolve(Some(0))
    }

    fn variant(room: &mut Room) -> &mut RoomVariant {
        &mut room.variants[0]
    }

    #[test]
    fn an_empty_variant_is_the_base() {
        let room = base_room();
        let r = resolved(&room);
        assert_eq!((r.get_pos(), r.w, r.h), ((10, 20), 5, 4));
        for y in 20..24 {
            for x in 10..15 {
                assert_eq!(
                    format!("{:?}", r.get_at(x, y)),
                    format!("{:?}", room.get_at(x, y))
                );
            }
        }
        assert_eq!(r.get_doors(), room.get_doors());
        assert!(r.variants.is_empty());
    }

    #[test]
    fn null_keeps_and_painted_tiles_replace() {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        variant(&mut room).set(13, 21, Some(BaseTile::Empty), None);
        variant(&mut room).set(10, 21, Some(BaseTile::Empty), None);
        let r = resolved(&room);
        assert_eq!(r.get_at(11, 21).0, BaseTile::Wood);
        assert_eq!(r.get_at(13, 21).0, BaseTile::Empty);
        assert_eq!(r.get_at(10, 21).0, BaseTile::Empty, "Empty clears a wall");
        assert_eq!(r.get_at(12, 21).0, BaseTile::Empty, "unpainted: the base");
        assert_eq!(r.get_at(10, 20).0, BaseTile::Stone, "unpainted: the base");
        assert!(r.is_ladder_at(12, 22));
        // The base room itself is unchanged
        assert_eq!(room.get_at(11, 21).0, BaseTile::Empty);
    }

    #[test]
    fn a_painted_base_tile_clears_the_overlay_unless_the_variant_sets_one() {
        let mut room = base_room();
        variant(&mut room).set(12, 22, Some(BaseTile::Stone), None);
        assert!(!resolved(&room).is_ladder_at(12, 22));
        assert_eq!(resolved(&room).get_at(12, 22).0, BaseTile::Stone);

        variant(&mut room).set(12, 22, Some(BaseTile::Empty), Some(OverlayTile::Platform));
        assert!(resolved(&room).is_platform_at(12, 22));
        assert!(!resolved(&room).is_ladder_at(12, 22));

        // An overlay alone keeps the base tile
        variant(&mut room).set(12, 22, None, Some(OverlayTile::LadderPlatform));
        assert!(resolved(&room).is_platform_at(12, 22));
        assert!(resolved(&room).is_ladder_at(12, 22));
        // ... and `OverlayTile::None` removes the base overlay
        variant(&mut room).set(12, 22, None, Some(OverlayTile::None));
        assert!(!resolved(&room).is_ladder_at(12, 22));
        assert_eq!(resolved(&room).get_at(12, 22).0, BaseTile::Empty);
    }

    #[test]
    fn not_part_of_room_cuts_and_the_room_shrinks() {
        let mut room = base_room();
        // Cut the whole left column out
        for y in 20..24 {
            variant(&mut room).set(10, y, Some(BaseTile::NotPartOfRoom), None);
        }
        let r = resolved(&room);
        assert_eq!((r.get_pos(), r.w, r.h), ((11, 20), 4, 4));
        assert_eq!(r.get_at(10, 21).0, BaseTile::NotPartOfRoom);
        // The door and the ladder keep their world positions
        assert_eq!(r.get_doors()[0].dir, DoorDir::Right);
        assert_eq!(
            r.rel_to_abs((r.get_doors()[0].x, r.get_doors()[0].y)),
            (14, 21)
        );
        assert!(r.is_ladder_at(12, 22));
        // Cutting a single inner tile keeps the size
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::NotPartOfRoom), None);
        let r = resolved(&room);
        assert_eq!((r.get_pos(), r.w, r.h), ((10, 20), 5, 4));
        assert_eq!(r.get_at(11, 21).0, BaseTile::NotPartOfRoom);
    }

    #[test]
    fn a_larger_variant_grows_the_room_also_up_and_left() {
        let mut room = base_room();
        variant(&mut room).set(8, 18, Some(BaseTile::Stone), None);
        variant(&mut room).set(16, 21, Some(BaseTile::Wood), None);
        assert_eq!(room.variants[0].get_bounds(), (8, 18, 9, 4));
        let r = resolved(&room);
        assert_eq!((r.get_pos(), r.w, r.h), ((8, 18), 9, 6));
        assert_eq!(r.get_at(8, 18).0, BaseTile::Stone);
        assert_eq!(r.get_at(16, 21).0, BaseTile::Wood);
        assert_eq!(
            r.get_at(9, 18).0,
            BaseTile::NotPartOfRoom,
            "neither painted"
        );
        assert_eq!(r.get_at(10, 20).0, BaseTile::Stone, "the base");
        assert!(r.is_ladder_at(12, 22));
        assert_eq!(r.get_start_pos(), None);
        let door = &r.get_doors()[0];
        assert_eq!(r.rel_to_abs((door.x, door.y)), (14, 21));
    }

    #[test]
    fn a_painted_tile_removes_a_base_door_and_variant_doors_are_added() {
        let mut room = base_room();
        variant(&mut room).set(14, 21, Some(BaseTile::Stone), None);
        assert!(resolved(&room).get_doors().is_empty());

        variant(&mut room).set_door(12, 23, DoorDir::Down);
        let r = resolved(&room);
        let doors: Vec<(i32, i32, DoorDir)> = r
            .get_doors()
            .iter()
            .map(|d| {
                let (x, y) = r.rel_to_abs((d.x, d.y));
                (x, y, d.dir)
            })
            .collect();
        assert_eq!(doors, vec![(12, 23, DoorDir::Down)]);
        // The base keeps its door
        assert_eq!(
            room.get_doors(),
            &vec![RoomDoor {
                x: 4,
                y: 1,
                dir: DoorDir::Right
            }]
        );
    }

    #[test]
    fn a_variant_door_replaces_a_base_door_at_the_same_place() {
        let mut room = base_room();
        variant(&mut room).set_door(14, 21, DoorDir::Up);
        let r = resolved(&room);
        assert_eq!(r.get_doors().len(), 1);
        assert_eq!(r.get_doors()[0].dir, DoorDir::Up);
    }

    #[test]
    fn variant_objects_are_added_to_the_base_ones() {
        let mut room = base_room();
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(13.0, 21.0, ObjectTemplateType::Crate).with_chance(0.5));
        let r = resolved(&room);
        let types: Vec<ObjectTemplateType> =
            r.object_templates.iter().map(|t| t.object_type()).collect();
        assert_eq!(
            types,
            vec![ObjectTemplateType::Slime, ObjectTemplateType::Crate]
        );
        assert_eq!(r.object_templates[1].chance, 0.5);
        assert_eq!(r.object_templates[1].get_bb().x, 13.0);
        assert_eq!(room.object_templates.len(), 1, "the base is unchanged");
    }

    #[test]
    fn erasing_shrinks_the_variant_grid() {
        let mut room = base_room();
        let v = variant(&mut room);
        v.set(5, 5, Some(BaseTile::Stone), None);
        v.set(7, 6, None, Some(OverlayTile::Ladder));
        assert_eq!(v.get_bounds(), (5, 5, 3, 2));
        v.set(5, 5, None, None);
        assert_eq!(v.get_bounds(), (7, 6, 1, 1));
        assert_eq!(
            v.get(7, 6).1.map(|o| o as u8),
            Some(OverlayTile::Ladder as u8)
        );
        v.set(7, 6, None, None);
        assert_eq!(v.get_bounds().2, 0);
        assert!(!v.is_painted(7, 6));
    }

    #[test]
    fn set_pos_moves_the_variants_too() {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        variant(&mut room).set_door(12, 23, DoorDir::Down);
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(13.0, 21.0, ObjectTemplateType::Coin));
        room.set_pos((0, 0));
        let r = resolved(&room);
        assert_eq!(r.get_pos(), (0, 0));
        assert_eq!(r.get_at(1, 1).0, BaseTile::Wood);
        assert!(r.has_door(DoorDir::Down));
        assert_eq!(r.object_templates[1].get_bb().x, 3.0);
    }

    #[test]
    fn versions_are_chosen_uniformly_and_without_variants_no_random_numbers_are_used() {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        room.variants.push(RoomVariant::default());
        room.variants[1].set(11, 21, Some(BaseTile::Stone), None);

        let mut rng = GameRng::seed_from_u64(1);
        let mut counts = [0; 3];
        for _ in 0..3000 {
            match room.choose_version(&mut rng).get_at(11, 21).0 {
                BaseTile::Empty => counts[0] += 1,
                BaseTile::Wood => counts[1] += 1,
                _ => counts[2] += 1,
            }
        }
        for count in counts {
            assert!((900..=1100).contains(&count), "{counts:?}");
        }

        let plain = Room::from_ascii(0, 0, &["###", "#.>", "###"]);
        let mut rng = GameRng::seed_from_u64(5);
        let _ = plain.choose_version(&mut rng);
        assert_eq!(
            rng.random::<u64>(),
            GameRng::seed_from_u64(5).random::<u64>()
        );
    }

    #[test]
    fn a_room_without_variants_saves_as_before() {
        let room = Room::from_ascii(0, 0, &["###", "#s>", "###"]);
        let json = serde_json::to_string(&room).unwrap();
        assert!(!json.contains("variants"), "{json}");
        let loaded: Room = serde_json::from_str(&json).unwrap();
        assert!(loaded.variants.is_empty());
    }

    #[test]
    fn variants_round_trip_through_json() {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Empty), Some(OverlayTile::Platform));
        variant(&mut room).set(12, 21, None, Some(OverlayTile::Ladder));
        variant(&mut room).set(13, 21, Some(BaseTile::NotPartOfRoom), None);
        variant(&mut room).set_door(12, 23, DoorDir::Down);
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(13.0, 21.0, ObjectTemplateType::Bat).with_chance(0.3));
        let json = serde_json::to_string_pretty(&room).unwrap();
        let loaded: Room = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), json);
        let (a, b) = (resolved(&room), loaded.resolve(Some(0)));
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        // Unpainted cells are null
        assert!(json.contains("null"), "{json}");
    }
}
