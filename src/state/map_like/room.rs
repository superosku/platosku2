use super::common::{
    BaseTile, DoorDir, MapLike, ObjectTemplate, ObjectTemplateType, OverlayInfo, OverlayTile,
    RoomDoor, Spawn, new_tile_revision,
};
use super::variant::RoomVariant;
use crate::state::enemies::Enemy;
use crate::state::enemies::registry::enemy_by_letter;
use crate::state::item::Item;
use crate::state::update_ctx::GameRng;
use serde::{Deserialize, Serialize};
use std::fs::DirEntry;
use std::{fs, io, path::Path};

#[derive(Serialize, Deserialize, Clone)]
pub struct Room {
    base: Vec<BaseTile>,
    overlay: Vec<OverlayTile>,
    x: i32,
    y: i32,
    pub h: u32,
    pub w: u32,
    doors: Vec<RoomDoor>,
    pub object_templates: Vec<ObjectTemplate>,
    #[serde(default = "std::default::Default::default")]
    pub disabled: bool,
    /// The map generator may play the room mirrored left-right (half the
    /// time; see `Room::choose_version`). Not saved when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flippable: bool,
    /// Alternative versions of the room (see [`Room::resolve`]). Not saved
    /// when there are none, so room files without variants stay as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<RoomVariant>,
    /// A generated connector room (see `map_like::connector`), only on a
    /// generated map. Not saved.
    #[serde(skip, default)]
    pub connector: bool,

    #[serde(skip, default)]
    all_overlays: Vec<OverlayInfo>,
    /// See [`MapLike::tile_revision`]. Renew it whenever tiles, size or position change.
    #[serde(skip, default = "new_tile_revision")]
    tile_revision: u64,
}

impl Room {
    pub fn get_pos(&self) -> (i32, i32) {
        (self.x, self.y)
    }

    pub fn get_doors(&self) -> &Vec<RoomDoor> {
        &self.doors
    }

    pub fn set_pos(&mut self, pos: (i32, i32)) {
        let diff_x = self.x - pos.0;
        let diff_y = self.y - pos.1;

        for t in &mut self.object_templates {
            t.translate(-diff_x as f32, -diff_y as f32);
        }
        for variant in &mut self.variants {
            variant.translate(-diff_x, -diff_y);
        }
        for door in &mut self.doors {
            door.layer.translate(-diff_x, -diff_y);
        }

        self.x = pos.0;
        self.y = pos.1;
        self.tile_revision = new_tile_revision();
    }

    /// Whether two rooms hold the same content: tiles, position, size, doors,
    /// objects, variants and whether it can be flipped. The `disabled` flag (the level list's checkbox,
    /// not an edit) and the caches are left out. The editor's undo uses it.
    pub fn same_content(&self, other: &Room) -> bool {
        self.base == other.base
            && self.overlay == other.overlay
            && (self.x, self.y, self.w, self.h) == (other.x, other.y, other.w, other.h)
            && self.doors == other.doors
            && self.object_templates == other.object_templates
            && self.variants == other.variants
            && self.flippable == other.flippable
    }

    /// Renews the tile revision, so the renderer rebuilds its tile mesh (e.g.
    /// after the room was replaced by an older copy of itself).
    pub fn renew_tile_revision(&mut self) {
        self.tile_revision = new_tile_revision();
    }

    pub fn new_empty(x: i32, y: i32, w: u32, h: u32, base: BaseTile, overlay: OverlayTile) -> Room {
        let base = vec![base; (h * w) as usize];
        let overlay = vec![overlay; (h * w) as usize];

        Room {
            x,
            y,
            h,
            w,
            base,
            overlay,
            doors: Vec::new(),
            object_templates: Vec::new(),
            all_overlays: Vec::new(),
            disabled: false,
            flippable: false,
            variants: Vec::new(),
            connector: false,
            tile_revision: new_tile_revision(),
        }
    }

    /// Builds a room from ASCII art, mainly for tests. `(x, y)` is the world
    /// position of the top-left character. All rows must be equally long.
    ///
    /// | char | tile |
    /// |------|------|
    /// | `#` | Stone |
    /// | `W` | Wood |
    /// | `.` | Empty |
    /// | ` ` | NotPartOfRoom |
    /// | `H` | Ladder |
    /// | `-` | Platform |
    /// | `+` | Ladder + platform |
    /// | `S` | Start door (player start position) |
    /// | `E` | Exit door (to the next floor) |
    /// | `A` | Spikes (in the lower half of an empty tile) |
    /// | `L` | Ladder + spikes |
    /// | `<` `>` `^` `v` | Door (left/right/up/down) on a stone tile, like the editor makes them |
    /// | an enemy's letter (`enemies::registry`: `b` bat, `s` slime, `w` worm, `u` burrower, `c` ceiling bat, `d` test dummy, ...) | Empty tile with that enemy spawning centered in it sideways, at its top |
    /// | `x` `o` `O` `$` | Empty tile with a crate / small stone / large stone / coin standing on its bottom, centered |
    pub fn from_ascii(x: i32, y: i32, rows: &[&str]) -> Room {
        let h = rows.len() as u32;
        let w = rows.first().map_or(0, |r| r.chars().count()) as u32;
        let mut room = Room::new_empty(x, y, w, h, BaseTile::Empty, OverlayTile::None);

        for (ry, row) in rows.iter().enumerate() {
            assert_eq!(
                row.chars().count() as u32,
                w,
                "row {ry} has a different length than the first row"
            );
            for (rx, c) in row.chars().enumerate() {
                let (rx, ry) = (rx as u32, ry as u32);
                let (base, overlay) = match c {
                    '#' => (BaseTile::Stone, OverlayTile::None),
                    'W' => (BaseTile::Wood, OverlayTile::None),
                    '.' => (BaseTile::Empty, OverlayTile::None),
                    ' ' => (BaseTile::NotPartOfRoom, OverlayTile::None),
                    'H' => (BaseTile::Empty, OverlayTile::Ladder),
                    '-' => (BaseTile::Empty, OverlayTile::Platform),
                    '+' => (BaseTile::Empty, OverlayTile::LadderPlatform),
                    'S' => (BaseTile::Empty, OverlayTile::StartDoor),
                    'E' => (BaseTile::Empty, OverlayTile::ExitDoor),
                    'A' => (BaseTile::Empty, OverlayTile::Spikes),
                    'L' => (BaseTile::Empty, OverlayTile::LadderSpikes),
                    '<' | '>' | '^' | 'v' => {
                        let dir = match c {
                            '<' => DoorDir::Left,
                            '>' => DoorDir::Right,
                            '^' => DoorDir::Up,
                            _ => DoorDir::Down,
                        };
                        room.doors.push(RoomDoor::new(rx, ry, dir));
                        (BaseTile::Stone, OverlayTile::None)
                    }
                    c if enemy_by_letter(c).is_some() => {
                        let object_type = enemy_by_letter(c).expect("an enemy").object_type;
                        // Centered in the tile sideways (so a mirrored room
                        // mirrors it exactly), at the tile's top.
                        let mut template = ObjectTemplate::new(
                            (x + rx as i32) as f32,
                            (y + ry as i32) as f32,
                            object_type,
                        );
                        let w = template.get_bb().w;
                        template.translate((1.0 - w) / 2.0, 0.0);
                        room.object_templates.push(template);
                        (BaseTile::Empty, OverlayTile::None)
                    }
                    'x' | 'o' | 'O' | '$' => {
                        let object_type = match c {
                            'x' => ObjectTemplateType::Crate,
                            'o' => ObjectTemplateType::SmallStone,
                            'O' => ObjectTemplateType::LargeStone,
                            _ => ObjectTemplateType::Coin,
                        };
                        let item_type = object_type.item_type().expect("an item");
                        let (w, h) = item_type.size();
                        room.object_templates.push(ObjectTemplate::new(
                            (x + rx as i32) as f32 + (1.0 - w) / 2.0,
                            (y + ry as i32) as f32 + 1.0 - h,
                            object_type,
                        ));
                        (BaseTile::Empty, OverlayTile::None)
                    }
                    other => panic!("unknown room character {other:?}"),
                };
                room.set_base_absolute(rx, ry, base);
                room.set_overlay_absolute(rx, ry, overlay);
            }
        }

        room.update_overlays_cache();
        room
    }

    /// The room's enemies and items for a game: each template is rolled
    /// (see [`ObjectTemplate::roll`]) in the room's order.
    pub fn spawn_objects(&self, rng: &mut GameRng) -> (Vec<Box<dyn Enemy>>, Vec<Item>) {
        let (mut enemies, mut items) = (Vec::new(), Vec::new());
        for template in &self.object_templates {
            if !template.roll(rng) {
                continue;
            }
            match template.spawn(rng) {
                Spawn::Enemy(enemy) => enemies.push(enemy),
                Spawn::Item(item) => items.push(item),
            }
        }
        (enemies, items)
    }

    pub fn add_object_template(&mut self, template: ObjectTemplate) {
        self.object_templates.push(template)
    }

    pub fn get_center(&self) -> (f32, f32) {
        (
            self.x as f32 + self.w as f32 / 2.0,
            self.y as f32 + self.h as f32 / 2.0,
        )
    }

    pub fn new_boxed(x: i32, y: i32, w: u32, h: u32) -> Room {
        let mut room = Room::new_empty(x, y, w, h, BaseTile::Empty, OverlayTile::None);

        for xx in 0..w {
            room.set_base_absolute(xx, 0, BaseTile::Wood);
            room.set_base_absolute(xx, room.h - 1, BaseTile::Wood);
        }
        for yy in 0..h {
            room.set_base_absolute(0, yy, BaseTile::Wood);
            room.set_base_absolute(room.w - 1, yy, BaseTile::Wood);
        }

        room
    }

    pub fn save_json(&self, path: impl AsRef<Path>) {
        let s = serde_json::to_string_pretty(self).unwrap();
        fs::write(path, s).unwrap();
    }

    /// Saves the room like `save_json`, but only if the file doesn't already
    /// hold this room (so unchanged rooms are never rewritten). The rooms are
    /// compared, not the text, so a file in an older format (other field
    /// order, missing defaults) counts as unchanged. Returns whether it wrote
    /// the file.
    pub fn save_json_if_changed(&self, path: impl AsRef<Path>) -> io::Result<bool> {
        let s = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        let unchanged = Room::load_json(&path)
            .ok()
            .and_then(|old| serde_json::to_string_pretty(&old).ok())
            .is_some_and(|old| old == s);
        if unchanged {
            return Ok(false);
        }
        fs::write(path, s)?;
        Ok(true)
    }

    pub fn load_json(path: impl AsRef<Path>) -> io::Result<Self> {
        let s = fs::read_to_string(path)?;
        let room =
            serde_json::from_str(&s).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(room)
    }

    fn get_dir_entries() -> Vec<DirEntry> {
        let read_dir = match fs::read_dir("rooms") {
            Ok(rd) => rd,
            Err(_) => return Vec::new(),
        };

        let mut entries: Vec<fs::DirEntry> = read_dir
            .filter_map(|res| res.ok())
            .filter(|e| {
                let path = e.path();
                path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("json")
            })
            .collect();

        entries.sort_by_key(|a| a.file_name());

        entries
    }

    /// Path for a new room in `rooms/`: `r_NNN.json`, one more than the highest number there.
    pub fn next_available_file_name() -> String {
        let names: Vec<String> = Room::get_dir_entries()
            .iter()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        format!(
            "rooms/{}",
            next_room_file_name(names.iter().map(String::as_str))
        )
    }

    pub fn load_rooms_from_folder() -> Vec<(String, Self)> {
        let entries = Room::get_dir_entries();

        let mut rooms: Vec<(String, Self)> = Vec::new();
        for entry in entries {
            let path = entry.path();

            let mut room = Self::load_json(&path).unwrap();
            room.update_overlays_cache();

            rooms.push((
                String::from(path.file_name().unwrap().to_str().unwrap_or("<ERROR>")),
                room,
            ));
        }

        rooms
    }

    pub fn rel_to_abs(&self, xy: (u32, u32)) -> (i32, i32) {
        (self.x + xy.0 as i32, self.y + xy.1 as i32)
    }

    fn abs_to_rel(&self, xy: (i32, i32)) -> Option<(u32, u32)> {
        let rel_x = xy.0 - self.x;
        let rel_y = xy.1 - self.y;
        if rel_x < 0 || rel_y < 0 {
            return None;
        }
        if rel_x >= self.w as i32 || rel_y >= self.h as i32 {
            return None;
        }
        Some((rel_x as u32, rel_y as u32))
    }

    pub fn set_base_absolute(&mut self, x: u32, y: u32, tile: BaseTile) {
        self.base[(x + self.w * y) as usize] = tile;
        self.tile_revision = new_tile_revision();
    }

    pub fn set_overlay_absolute(&mut self, x: u32, y: u32, tile: OverlayTile) {
        self.overlay[(x + self.w * y) as usize] = tile;
        self.tile_revision = new_tile_revision();
    }

    pub fn get_absolute(&self, x: u32, y: u32) -> (BaseTile, OverlayTile) {
        (
            self.base[(x + self.w * y) as usize],
            self.overlay[(x + self.w * y) as usize],
        )
    }

    pub fn get_relative(&self, x: i32, y: i32) -> Option<(BaseTile, OverlayTile)> {
        if let Some(rel) = self.abs_to_rel((x, y)) {
            return Some(self.get_absolute(rel.0, rel.1));
        }
        None
    }

    pub fn resize_to_fit(&mut self, x: i32, y: i32) {
        let cols_to_add_left = (self.x - x).max(0);
        let rows_to_add_top = (self.y - y).max(0);
        let cols_to_add_right = (x - (self.x + self.w as i32) + 1).max(0);
        let rows_to_add_bottom = (y - (self.y + self.h as i32) + 1).max(0);

        let new_h = self.h + rows_to_add_bottom as u32 + rows_to_add_top as u32;
        let new_w = self.w + cols_to_add_left as u32 + cols_to_add_right as u32;
        let new_size = new_h * new_w;

        let mut new_base = vec![BaseTile::NotPartOfRoom; new_size as usize];
        let mut new_overlay = vec![OverlayTile::None; new_size as usize];

        for xx in 0..self.w {
            for yy in 0..self.h {
                new_base[((xx as i32 + cols_to_add_left)
                    + new_w as i32 * (yy as i32 + rows_to_add_top))
                    as usize] = self.base[(xx + self.w * yy) as usize];
                new_overlay[((xx as i32 + cols_to_add_left)
                    + new_w as i32 * (yy as i32 + rows_to_add_top))
                    as usize] = self.overlay[(xx + self.w * yy) as usize];
            }
        }

        self.x = self.x.min(x);
        self.y = self.y.min(y);
        self.h = new_h;
        self.w = new_w;
        self.overlay = new_overlay;
        self.base = new_base;
        self.tile_revision = new_tile_revision();
        for door in &mut self.doors {
            door.x += cols_to_add_left as u32;
            door.y += rows_to_add_top as u32;
        }
    }

    pub fn resize_shrink(&mut self) {
        let mut cols_to_remove_left = 0;
        let mut rows_to_remove_top = 0;
        let mut cols_to_remove_right = 0;
        let mut rows_to_remove_bottom = 0;

        let mut still_doing_left = true;
        let mut still_doing_right = true;

        for xx in 0..self.w {
            for yy in 0..self.h {
                match self.get_absolute(xx, yy) {
                    (BaseTile::NotPartOfRoom, OverlayTile::None) => {}
                    (_, _) => {
                        still_doing_left = false;
                    }
                }
                match self.get_absolute(self.w - xx - 1, yy) {
                    (BaseTile::NotPartOfRoom, OverlayTile::None) => {}
                    (_, _) => {
                        still_doing_right = false;
                    }
                }
            }
            if !still_doing_left && !still_doing_right {
                break;
            }
            if still_doing_left {
                cols_to_remove_left += 1;
            }
            if still_doing_right {
                cols_to_remove_right += 1;
            }
        }

        let mut still_doing_top = true;
        let mut still_doing_bottom = true;
        for yy in 0..self.h {
            for xx in 0..self.w {
                match self.get_absolute(xx, yy) {
                    (BaseTile::NotPartOfRoom, OverlayTile::None) => {}
                    (_, _) => {
                        still_doing_top = false;
                    }
                }
                match self.get_absolute(xx, self.h - yy - 1) {
                    (BaseTile::NotPartOfRoom, OverlayTile::None) => {}
                    (_, _) => {
                        still_doing_bottom = false;
                    }
                }
            }
            if !still_doing_top && !still_doing_bottom {
                break;
            }
            if still_doing_top {
                rows_to_remove_top += 1;
            }
            if still_doing_bottom {
                rows_to_remove_bottom += 1;
            }
        }

        let new_h = self.h - rows_to_remove_bottom as u32 - rows_to_remove_top;
        let new_w = self.w - cols_to_remove_left - cols_to_remove_right as u32;
        let new_size = new_h * new_w;

        let mut new_base = vec![BaseTile::Empty; new_size as usize];
        let mut new_overlay = vec![OverlayTile::None; new_size as usize];

        for xx in 0..new_w {
            for yy in 0..new_h {
                new_base[(xx + yy * new_w) as usize] = self.base
                    [((xx + cols_to_remove_left) + self.w * (yy + rows_to_remove_top)) as usize];
                new_overlay[(xx + yy * new_w) as usize] = self.overlay
                    [((xx + cols_to_remove_left) + self.w * (yy + rows_to_remove_top)) as usize];
            }
        }

        self.x += cols_to_remove_left as i32;
        self.y += rows_to_remove_top as i32;
        self.h = new_h;
        self.w = new_w;
        self.overlay = new_overlay;
        self.base = new_base;
        self.tile_revision = new_tile_revision();

        for door in &mut self.doors {
            door.x = (door.x as i32 - cols_to_remove_left as i32)
                .max(0)
                .min(self.w as i32 - 1) as u32;
            door.y = (door.y as i32 - rows_to_remove_top as i32)
                .max(0)
                .min(self.h as i32 - 1) as u32;
        }
    }

    /// Places a door at (x, y). A door already there gets the new direction
    /// and keeps its layer.
    pub fn set_door(&mut self, x: i32, y: i32, dir: DoorDir) {
        if let Some(rel_pos) = self.abs_to_rel((x, y)) {
            match self.doors.iter_mut().find(|d| (d.x, d.y) == rel_pos) {
                Some(door) => door.dir = dir,
                None => self.doors.push(RoomDoor::new(rel_pos.0, rel_pos.1, dir)),
            }
        }
    }

    /// The index (in [`Room::get_doors`]) of the door at (x, y), if any.
    pub fn door_at(&self, x: i32, y: i32) -> Option<usize> {
        let rel_pos = self.abs_to_rel((x, y))?;
        self.doors.iter().position(|d| (d.x, d.y) == rel_pos)
    }

    /// The layer of door `index` (see [`RoomDoor::layer`]).
    pub(super) fn doors_mut(&mut self) -> &mut Vec<RoomDoor> {
        &mut self.doors
    }

    pub fn door_layer_mut(&mut self, index: usize) -> Option<&mut RoomVariant> {
        self.doors.get_mut(index).map(|door| &mut door.layer)
    }

    pub fn remove_door(&mut self, x: i32, y: i32) {
        if let Some(rel_pos) = self.abs_to_rel((x, y)) {
            self.doors
                .retain(|door| !(door.x == rel_pos.0 && door.y == rel_pos.1))
        }
    }

    pub fn get_start_pos(&self) -> Option<(i32, i32)> {
        for overlay in self.get_overlays() {
            if let OverlayTile::StartDoor = overlay.tile {
                return Some((overlay.x, overlay.y));
            }
        }
        None
    }

    /// The exit door (to the next floor), in absolute tile coordinates.
    pub fn get_exit_pos(&self) -> Option<(i32, i32)> {
        self.get_overlays()
            .iter()
            .find(|overlay| matches!(overlay.tile, OverlayTile::ExitDoor))
            .map(|overlay| (overlay.x, overlay.y))
    }

    pub fn update_overlays_cache(&mut self) {
        let mut all_overlays = Vec::new();

        for x in 0..self.w {
            for y in 0..self.h {
                let (_base, overlay) = self.get_absolute(x, y);
                match overlay {
                    OverlayTile::None => {}
                    tile => all_overlays.push(OverlayInfo {
                        x: x as i32 + self.x,
                        y: y as i32 + self.y,
                        tile,
                    }),
                }
            }
        }

        self.all_overlays = all_overlays;
    }

    /// Whether an object of this type (enemy or item) is placed in the room.
    pub fn has_enemy(&self, object_type: ObjectTemplateType) -> bool {
        self.object_templates
            .iter()
            .any(|t| t.object_type() == object_type)
    }

    /// Whether the room has a door to another room on this side.
    pub fn has_door(&self, dir: DoorDir) -> bool {
        self.doors.iter().any(|door| door.dir == dir)
    }

    pub fn has_start_door(&self) -> bool {
        self.all_overlays
            .iter()
            .filter(|o| matches!(o.tile, OverlayTile::StartDoor))
            .count()
            > 0
    }
}

impl MapLike for Room {
    fn get_bounds(&self) -> (i32, i32, u32, u32) {
        let (x, y) = self.get_pos();
        (x, y, self.w, self.h)
    }

    fn overlaps_solid(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self._overlaps_solid_tile(x, y, w, h)
    }

    fn get_at(&self, tx: i32, ty: i32) -> (BaseTile, OverlayTile) {
        self.get_relative(tx, ty)
            .unwrap_or((BaseTile::NotPartOfRoom, OverlayTile::None))
    }

    fn get_overlays(&self) -> &Vec<OverlayInfo> {
        &self.all_overlays
    }

    fn tile_revision(&self) -> u64 {
        self.tile_revision
    }

    fn set_base(&mut self, x: i32, y: i32, tile: BaseTile) {
        if let Some(rel) = self.abs_to_rel((x, y)) {
            self.set_base_absolute(rel.0, rel.1, tile);
        } else {
            self.resize_to_fit(x, y);
            if let Some(rel) = self.abs_to_rel((x, y)) {
                self.set_base_absolute(rel.0, rel.1, tile);
            }
        }
        self.resize_shrink();
        self.update_overlays_cache();
    }

    fn set_overlay(&mut self, x: i32, y: i32, tile: OverlayTile) {
        if let Some(rel) = self.abs_to_rel((x, y)) {
            self.set_overlay_absolute(rel.0, rel.1, tile);
        } else {
            self.resize_to_fit(x, y);
            if let Some(rel) = self.abs_to_rel((x, y)) {
                self.set_overlay_absolute(rel.0, rel.1, tile);
            }
        }
        self.resize_shrink();
        self.update_overlays_cache();
    }

    fn is_room_border(&self, tx: i32, ty: i32) -> bool {
        let (base, _) = self.get_at(tx, ty);
        if matches!(base, BaseTile::NotPartOfRoom) {
            return false;
        }
        let not_part = BaseTile::NotPartOfRoom;
        self.get_at(tx - 1, ty).0 == not_part
            || self.get_at(tx + 1, ty).0 == not_part
            || self.get_at(tx, ty - 1).0 == not_part
            || self.get_at(tx, ty + 1).0 == not_part
            || self.get_at(tx + 1, ty + 1).0 == not_part
            || self.get_at(tx - 1, ty + 1).0 == not_part
            || self.get_at(tx + 1, ty - 1).0 == not_part
            || self.get_at(tx - 1, ty - 1).0 == not_part
    }

    fn get_room_at_i(&self, _x: i32, _y: i32) -> Option<(usize, &Room)> {
        Some((0_usize, self))
    }

    fn is_door_at_i(&self, _x: i32, _y: i32) -> bool {
        false
    }
}

/// Prefix of room file names (`r_NNN.json`).
const ROOM_FILE_PREFIX: &str = "r_";

/// The room file name after the highest-numbered `r_NNN.json` in `names`
/// (at least 3 digits; other files are ignored).
fn next_room_file_name<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let max_index = names
        .filter_map(|name| name.strip_prefix(ROOM_FILE_PREFIX)?.strip_suffix(".json"))
        .filter_map(|digits| digits.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{ROOM_FILE_PREFIX}{:03}.json", max_index + 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn save_json_if_changed_writes_only_changes() {
        use super::{BaseTile, Room};
        let dir = std::env::temp_dir().join(format!("platosku_room_save_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r_001.json");
        let _ = std::fs::remove_file(&path);

        let mut room = Room::new_boxed(0, 0, 5, 5);
        // A missing file is written
        assert!(room.save_json_if_changed(&path).unwrap());
        // The same room again: nothing to write
        assert!(!room.save_json_if_changed(&path).unwrap());
        // A changed room is written, and loads back as it was saved
        room.set_base_absolute(2, 2, BaseTile::Stone);
        assert!(room.save_json_if_changed(&path).unwrap());
        assert!(!room.save_json_if_changed(&path).unwrap());
        let loaded = Room::load_json(&path).unwrap();
        assert!(!loaded.save_json_if_changed(&path).unwrap());
        // An older format of the same room (other field order, no `disabled`)
        // counts as unchanged and isn't rewritten
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut fields = json.as_object().unwrap().clone();
        fields.remove("disabled");
        let reordered: serde_json::Map<_, _> = fields.into_iter().rev().collect();
        let older = serde_json::to_string(&reordered).unwrap();
        std::fs::write(&path, &older).unwrap();
        assert!(!loaded.save_json_if_changed(&path).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), older);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn next_room_file_name_follows_the_highest_number() {
        use super::next_room_file_name;
        assert_eq!(next_room_file_name([].into_iter()), "r_001.json");
        assert_eq!(
            next_room_file_name(["r_002.json", "r_010.json", "r_007.json"].into_iter()),
            "r_011.json"
        );
        // Other names are ignored
        assert_eq!(
            next_room_file_name(
                ["room_0050.json", "r_x.json", "r_003.txt", "r_004.json"].into_iter()
            ),
            "r_005.json"
        );
        assert_eq!(
            next_room_file_name(["r_999.json"].into_iter()),
            "r_1000.json"
        );
    }

    use super::super::common::{BaseTile, DoorDir, OverlayTile, RoomDoor};
    use super::*;

    #[test]
    fn tile_edits_renew_the_tile_revision() {
        let mut room = Room::from_ascii(0, 0, &["###", "#S#", "###"]);
        let copy = room.clone();
        assert_eq!(copy.tile_revision(), room.tile_revision());

        let before = room.tile_revision();
        room.set_base(1, 1, BaseTile::Wood);
        assert_ne!(room.tile_revision(), before, "set_base");

        let before = room.tile_revision();
        room.set_overlay(1, 1, OverlayTile::Ladder);
        assert_ne!(room.tile_revision(), before, "set_overlay");

        let before = room.tile_revision();
        room.set_pos((5, 5));
        assert_ne!(room.tile_revision(), before, "set_pos");

        // Growing the room (painting outside it) also renews it.
        let before = room.tile_revision();
        room.set_base(20, 5, BaseTile::Stone);
        assert_ne!(room.tile_revision(), before, "resize");
        assert_ne!(copy.tile_revision(), room.tile_revision());
    }

    #[test]
    fn from_ascii_builds_tiles_doors_and_enemies() {
        let room = Room::from_ascii(
            10,
            20,
            &[
                "##^##", //
                "<.s.>", //
                "#H-S#", //
                " #v# ", //
            ],
        );
        assert_eq!((room.w, room.h), (5, 4));
        assert_eq!(room.get_pos(), (10, 20));
        assert_eq!(room.get_absolute(0, 0).0, BaseTile::Stone);
        assert_eq!(room.get_absolute(0, 3).0, BaseTile::NotPartOfRoom);
        assert!(room.is_ladder_at(11, 22));
        assert!(room.is_platform_at(12, 22));
        assert_eq!(room.get_start_pos(), Some((13, 22)));
        assert_eq!(room.get_doors().len(), 4);
        assert_eq!(room.object_templates.len(), 1);
        // Centered in its tile (x 12) sideways, at the tile's top.
        let bb = room.object_templates[0].get_bb();
        assert_eq!(bb.x + bb.w / 2.0, 12.5);
        assert_eq!(bb.y, 21.0);
    }

    #[test]
    fn test_resize_shrink_all() {
        let mut room = Room::new_empty(-1, -1, 10, 10, BaseTile::NotPartOfRoom, OverlayTile::None);
        room.set_base_absolute(1, 2, BaseTile::Stone);
        room.set_base_absolute(5, 5, BaseTile::Stone);
        println!(
            "Room before: ({} {}) ({} {})",
            room.get_pos().0,
            room.get_pos().1,
            room.w,
            room.h
        );
        room.resize_shrink();
        println!(
            "Room after: ({} {}) ({} {})",
            room.get_pos().0,
            room.get_pos().1,
            room.w,
            room.h
        );

        assert_eq!(room.get_pos().0, 0);
        assert_eq!(room.get_pos().1, 1);
        assert_eq!(room.w, 5);
        assert_eq!(room.h, 4);

        assert_eq!(room.get_absolute(0, 0).0, BaseTile::Stone);
        assert_eq!(room.get_absolute(4, 3).0, BaseTile::Stone);
    }

    #[test]
    fn test_resize_shrink_left() {
        let mut room = Room::new_empty(-2, -2, 5, 5, BaseTile::NotPartOfRoom, OverlayTile::None);
        room.set_base_absolute(2, 0, BaseTile::Stone);
        room.set_base_absolute(4, 4, BaseTile::Stone);
        println!(
            "Room before: ({} {}) ({} {})",
            room.get_pos().0,
            room.get_pos().1,
            room.w,
            room.h
        );
        room.resize_shrink();
        println!(
            "Room after: ({} {}) ({} {})",
            room.get_pos().0,
            room.get_pos().1,
            room.w,
            room.h
        );

        assert_eq!(room.get_pos().0, 0);
        assert_eq!(room.get_pos().1, -2);
        assert_eq!(room.w, 3);
        assert_eq!(room.h, 5);

        assert_eq!(room.get_absolute(0, 0).0, BaseTile::Stone);
        assert_eq!(room.get_absolute(2, 4).0, BaseTile::Stone);
    }

    #[test]
    fn test_resize_shrink_when_shrink_not_needed() {
        let mut room = Room::new_empty(-2, -2, 5, 5, BaseTile::NotPartOfRoom, OverlayTile::None);
        room.set_base_absolute(0, 0, BaseTile::Stone);
        room.set_base_absolute(4, 4, BaseTile::Stone);
        room.resize_shrink();

        assert_eq!(room.get_pos().0, -2);
        assert_eq!(room.get_pos().1, -2);
        assert_eq!(room.w, 5);
        assert_eq!(room.h, 5);

        assert_eq!(room.get_absolute(0, 0).0, BaseTile::Stone);
        assert_eq!(room.get_absolute(4, 4).0, BaseTile::Stone);
    }

    #[test]
    fn test_shrink_from_left_with_doors() {
        let mut room = Room::new_boxed(0, 0, 5, 5);
        room.set_base(-1, 1, BaseTile::Stone);
        room.set_door(-1, 1, DoorDir::Left);
        room.set_base(-1, 1, BaseTile::NotPartOfRoom);
        room.resize_shrink();

        println!("Doors: {:?}", room.get_doors());
        assert_eq!(
            room.get_doors()[0].clone(),
            RoomDoor::new(0, 1, DoorDir::Left)
        );
    }
}
