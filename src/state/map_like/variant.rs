//! Room variants and door layers: changes painted on top of a room's base
//! layout. A variant is a change to the room's inside that is there half the
//! time, independently of the other variants (see [`Room::resolve`]); a door
//! layer is added when its door is connected (see
//! [`Room::apply_door_layers`]). Neither changes the room's outside: its size,
//! shape and doors stay the same, so the map generator can rely on them.

use super::common::{BaseTile, ObjectTemplate, OverlayTile};
use super::room::Room;
use serde::{Deserialize, Serialize};

/// Changes painted on top of a room: a variant or a door layer. Its tile
/// grid covers just the painted cells. Every cell is `None` (no change: the
/// base shows through) or a tile that replaces the base one. Cells outside
/// the room are ignored, so the room never grows. See [`merge_tile`] for the
/// rules.
///
/// Coordinates (`x`, `y`, objects) are in the same tile coordinates as the
/// room's own position and its objects, so the offset from the base room is
/// `x - room.x`.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct RoomVariant {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    base: Vec<Option<BaseTile>>,
    overlay: Vec<Option<OverlayTile>>,
    /// Enemies and items added (world coordinates, like the room's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_templates: Vec<ObjectTemplate>,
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

    /// Moves everything by (dx, dy) tiles (when the room is moved).
    pub fn translate(&mut self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
        for template in &mut self.object_templates {
            template.translate(dx as f32, dy as f32);
        }
    }

    /// Whether it changes nothing: no painted tiles and no objects.
    pub fn is_empty(&self) -> bool {
        (self.w == 0 || self.h == 0) && self.object_templates.is_empty()
    }

    /// The painted cells (x, y), row by row.
    pub fn painted_cells(&self) -> Vec<(i32, i32)> {
        (0..self.h as i32)
            .flat_map(|ry| (0..self.w as i32).map(move |rx| (rx, ry)))
            .map(|(rx, ry)| (self.x + rx, self.y + ry))
            .filter(|&(x, y)| self.is_painted(x, y))
            .collect()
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
    /// Every combination of the room's variants, each as the indices of the
    /// variants that are on: the base (none on) first.
    pub fn variant_combinations(&self) -> Vec<Vec<usize>> {
        let n = self.variants.len();
        (0..1usize << n)
            .map(|bits| (0..n).filter(|i| bits & (1 << i) != 0).collect())
            .collect()
    }

    /// The room with the variants in `on` (indices in `variants`; others are
    /// ignored) painted over the base, in the variants' order, as a room
    /// without variants. The rules:
    /// - Tiles: where no variant has painted, the base tile shows. A painted
    ///   base tile replaces the base tile *and* its overlay (with the
    ///   variant's overlay there, or none). A painted overlay alone replaces
    ///   just the overlay. `Empty` clears a tile. Where variants overlap, the
    ///   later one wins.
    /// - The room keeps its position, size and doors (with their layers);
    ///   cells painted outside the room are ignored.
    /// - Objects: the base's, then each variant's.
    pub fn resolve(&self, on: &[usize]) -> Room {
        let mut resolved = self.clone();
        resolved.variants.clear();
        for (i, variant) in self.variants.iter().enumerate() {
            if on.contains(&i) {
                resolved.paint(variant);
            }
        }
        resolved
    }

    /// Paints a variant or door layer over the room (see [`Room::resolve`]).
    fn paint(&mut self, layer: &RoomVariant) {
        for (x, y) in layer.painted_cells() {
            if let Some(base) = self.get_relative(x, y) {
                let (b, o) = merge_tile(base, layer.get(x, y));
                let (rx, ry) = ((x - self.get_pos().0) as u32, (y - self.get_pos().1) as u32);
                self.set_base_absolute(rx, ry, b);
                self.set_overlay_absolute(rx, ry, o);
            }
        }
        self.object_templates
            .extend(layer.object_templates.iter().cloned());
        self.update_overlays_cache();
    }

    /// Paints the layers of the doors `connected` says yes to (by index in
    /// [`Room::get_doors`]), in the doors' order, and then drops every
    /// door's layer: the map generator calls it once the room's connections
    /// are final.
    pub fn apply_door_layers(&mut self, connected: impl Fn(usize) -> bool) {
        let layers: Vec<RoomVariant> = self
            .get_doors()
            .iter()
            .map(|door| door.layer.clone())
            .collect();
        for (index, layer) in layers.iter().enumerate() {
            if connected(index) {
                self.paint(layer);
            }
            if let Some(layer) = self.door_layer_mut(index) {
                *layer = RoomVariant::default();
            }
        }
    }

    /// Which variants are on: each half the time, rolled on its own, so
    /// every combination is equally likely.
    pub fn roll_variants(&self, rng: &mut crate::state::update_ctx::GameRng) -> Vec<usize> {
        use rand::Rng;
        (0..self.variants.len())
            .filter(|_| rng.random_bool(0.5))
            .collect()
    }

    /// A random version of the room (see [`Room::roll_variants`]), resolved,
    /// and a flippable room flipped half the time. A room without variants
    /// or the flip uses no random numbers, so maps from such rooms are the
    /// same as before variants and flips existed.
    pub fn choose_version(&self, rng: &mut crate::state::update_ctx::GameRng) -> Room {
        use rand::Rng;
        let room = self.resolve(&self.roll_variants(rng));
        if self.flippable && rng.random_bool(0.5) {
            room.flipped()
        } else {
            room
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::common::{DoorDir, MapLike, ObjectTemplateType};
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
        room.resolve(&[0])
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
    fn a_variant_never_changes_the_size_or_the_doors() {
        let mut room = base_room();
        // Painted outside the room: ignored
        variant(&mut room).set(8, 18, Some(BaseTile::Stone), None);
        variant(&mut room).set(16, 21, Some(BaseTile::Wood), None);
        // Painted over the door: the tile changes, the door stays
        variant(&mut room).set(14, 21, Some(BaseTile::Wood), None);
        let r = resolved(&room);
        assert_eq!((r.get_pos(), r.w, r.h), ((10, 20), 5, 4));
        assert_eq!(r.get_at(14, 21).0, BaseTile::Wood);
        assert_eq!(r.get_doors(), room.get_doors());
        assert!(r.is_ladder_at(12, 22));
    }

    /// The base room with an up door at (12, 20) whose layer is a ladder
    /// at (13, 21), and the right door's layer a crate.
    fn room_with_door_layers() -> Room {
        let mut room = base_room();
        room.set_door(12, 20, DoorDir::Up);
        let up = room.door_at(12, 20).unwrap();
        room.door_layer_mut(up)
            .unwrap()
            .set(13, 21, None, Some(OverlayTile::Ladder));
        let right = room.door_at(14, 21).unwrap();
        room.door_layer_mut(right)
            .unwrap()
            .object_templates
            .push(ObjectTemplate::new(13.0, 22.0, ObjectTemplateType::Crate));
        room
    }

    #[test]
    fn door_layers_are_painted_only_for_connected_doors() {
        let room = room_with_door_layers();
        let up = room.door_at(12, 20).unwrap();
        let right = room.door_at(14, 21).unwrap();
        let has_crate = |r: &Room| r.has_enemy(ObjectTemplateType::Crate);

        let mut none = room.clone();
        none.apply_door_layers(|_| false);
        assert!(!none.is_ladder_at(13, 21));
        assert!(!has_crate(&none));

        let mut only_up = room.clone();
        only_up.apply_door_layers(|i| i == up);
        assert!(only_up.is_ladder_at(13, 21));
        assert!(!has_crate(&only_up));

        let mut only_right = room.clone();
        only_right.apply_door_layers(|i| i == right);
        assert!(!only_right.is_ladder_at(13, 21));
        assert!(has_crate(&only_right));

        // The doors and the size stay; the layers are dropped once applied
        for r in [&none, &only_up, &only_right] {
            assert_eq!((r.get_pos(), r.w, r.h), ((10, 20), 5, 4));
            assert_eq!(r.get_doors().len(), 2);
            assert!(r.get_doors().iter().all(|d| d.layer.is_empty()));
        }
        // The room itself still has them
        assert!(!room.get_doors()[up].layer.is_empty());
    }

    #[test]
    fn door_layers_survive_resolving_a_variant() {
        let mut room = room_with_door_layers();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        let mut r = resolved(&room);
        r.apply_door_layers(|_| true);
        assert_eq!(r.get_at(11, 21).0, BaseTile::Wood);
        assert!(r.is_ladder_at(13, 21));
    }

    #[test]
    fn placing_a_door_again_keeps_its_layer() {
        let mut room = room_with_door_layers();
        room.set_door(12, 20, DoorDir::Left);
        let up = room.door_at(12, 20).unwrap();
        assert_eq!(room.get_doors()[up].dir, DoorDir::Left);
        assert!(!room.get_doors()[up].layer.is_empty());
        room.remove_door(12, 20);
        assert_eq!(room.door_at(12, 20), None);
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
    fn set_pos_moves_the_variants_and_door_layers_too() {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(13.0, 21.0, ObjectTemplateType::Coin));
        let right = room.door_at(14, 21).unwrap();
        room.door_layer_mut(right)
            .unwrap()
            .set(13, 22, None, Some(OverlayTile::Platform));
        room.set_pos((0, 0));
        let mut r = resolved(&room);
        r.apply_door_layers(|_| true);
        assert_eq!(r.get_pos(), (0, 0));
        assert_eq!(r.get_at(1, 1).0, BaseTile::Wood);
        assert!(r.is_platform_at(3, 2), "the door layer moved too");
        assert_eq!(r.object_templates[1].get_bb().x, 3.0);
    }

    /// The base room with two variants: wood at (11, 21) and a crate in the
    /// first, wood at (13, 21) in the second.
    fn room_with_two_variants() -> Room {
        let mut room = base_room();
        variant(&mut room).set(11, 21, Some(BaseTile::Wood), None);
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(12.0, 21.0, ObjectTemplateType::Crate));
        room.variants.push(RoomVariant::default());
        room.variants[1].set(13, 21, Some(BaseTile::Wood), None);
        room
    }

    #[test]
    fn variants_are_painted_together() {
        let room = room_with_two_variants();
        let wood = |r: &Room| [11, 13].map(|x| r.get_at(x, 21).0 == BaseTile::Wood);
        assert_eq!(wood(&room.resolve(&[])), [false, false]);
        assert_eq!(wood(&room.resolve(&[0])), [true, false]);
        assert_eq!(wood(&room.resolve(&[1])), [false, true]);
        let both = room.resolve(&[0, 1]);
        assert_eq!(wood(&both), [true, true]);
        assert!(both.has_enemy(ObjectTemplateType::Crate));
        assert!(both.variants.is_empty());
        assert_eq!(
            wood(&room.resolve(&[1, 0, 5])),
            [true, true],
            "order and unknown indices don't matter"
        );
    }

    #[test]
    fn where_variants_overlap_the_later_one_wins() {
        let mut room = room_with_two_variants();
        room.variants[1].set(11, 21, Some(BaseTile::Stone), None);
        assert_eq!(room.resolve(&[0, 1]).get_at(11, 21).0, BaseTile::Stone);
        assert_eq!(room.resolve(&[1, 0]).get_at(11, 21).0, BaseTile::Stone);
    }

    #[test]
    fn variant_combinations_are_every_subset() {
        let mut room = room_with_two_variants();
        assert_eq!(
            room.variant_combinations(),
            vec![vec![], vec![0], vec![1], vec![0, 1]]
        );
        room.variants.clear();
        assert_eq!(room.variant_combinations(), vec![Vec::<usize>::new()]);
    }

    #[test]
    fn every_combination_of_variants_is_equally_likely() {
        let room = room_with_two_variants();
        let mut rng = GameRng::seed_from_u64(1);
        let mut counts = [0; 4];
        for _ in 0..4000 {
            let r = room.choose_version(&mut rng);
            let on = [11, 13].map(|x| r.get_at(x, 21).0 == BaseTile::Wood);
            counts[usize::from(on[0]) + 2 * usize::from(on[1])] += 1;
        }
        for count in counts {
            assert!((900..=1100).contains(&count), "{counts:?}");
        }
    }

    #[test]
    fn without_variants_no_random_numbers_are_used() {
        let plain = Room::from_ascii(0, 0, &["###", "#.>", "###"]);
        let mut rng = GameRng::seed_from_u64(5);
        let _ = plain.choose_version(&mut rng);
        assert_eq!(
            rng.random::<u64>(),
            GameRng::seed_from_u64(5).random::<u64>()
        );
    }

    #[test]
    fn a_room_without_variants_or_door_layers_saves_as_before() {
        let room = Room::from_ascii(0, 0, &["###", "#s>", "###"]);
        let json = serde_json::to_string(&room).unwrap();
        assert!(!json.contains("variants"), "{json}");
        assert!(!json.contains("layer"), "{json}");
        let loaded: Room = serde_json::from_str(&json).unwrap();
        assert!(loaded.variants.is_empty());
    }

    #[test]
    fn variants_and_door_layers_round_trip_through_json() {
        let mut room = room_with_door_layers();
        variant(&mut room).set(11, 21, Some(BaseTile::Empty), Some(OverlayTile::Platform));
        variant(&mut room).set(12, 21, None, Some(OverlayTile::Ladder));
        variant(&mut room).set(13, 21, Some(BaseTile::Wood), None);
        variant(&mut room)
            .object_templates
            .push(ObjectTemplate::new(13.0, 21.0, ObjectTemplateType::Bat).with_chance(0.3));
        let json = serde_json::to_string_pretty(&room).unwrap();
        let loaded: Room = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), json);
        let (a, b) = (resolved(&room), loaded.resolve(&[0]));
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        // Unpainted cells are null
        assert!(json.contains("null"), "{json}");
        assert!(json.contains("layer"), "{json}");
        let (mut a, mut b) = (a, b);
        a.apply_door_layers(|_| true);
        b.apply_door_layers(|_| true);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
    }
}
