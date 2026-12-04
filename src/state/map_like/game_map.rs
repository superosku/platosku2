use super::common::{BaseTile, DoorDir, MapLike, OverlayInfo, OverlayTile, new_tile_revision};
use super::connector::{
    CONNECTOR_MIN_ROOM_DISTANCE, FreeDoor, build_connector, build_connector_from, connector_path,
    door_on_edge, grow, windows_for,
};
use super::room::Room;
use super::room_parts::RoomParts;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::BoundingBox;
use crate::state::enemies::Enemy;
use crate::state::item::Item;
use crate::state::update_ctx::GameRng;
use rand::Rng;
use rand::seq::IndexedRandom;
use std::collections::{BTreeSet, VecDeque};

#[derive(PartialEq)]
enum DoorAnimationState {
    ClosedUpDown,
    OpenUpDown,
    ClosedSide,
    OpenSide,
}

impl AnimationConfig for DoorAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            DoorAnimationState::OpenSide => AnimationConfigResult::new_no_loop(0, 7 - 1, 4),
            DoorAnimationState::ClosedSide => AnimationConfigResult::new_no_loop(7, 7 * 2 - 1, 4),
            DoorAnimationState::ClosedUpDown => {
                AnimationConfigResult::new_no_loop(7 * 2, 7 * 3 - 1, 4)
            }
            DoorAnimationState::OpenUpDown => {
                AnimationConfigResult::new_no_loop(7 * 3, 7 * 4 - 1, 4)
            }
        }
    }
}

/// How far a floor door's (up/down) sprite is drawn above its tile: 2 px puts
/// the top of the closed sprite (2 px down in its frame) level with the floor
/// around it. Its solid box starts at the top of the tile too, so the player
/// walks over a closed one like over the floor.
pub const FLOOR_DOOR_RAISE: f32 = 2.0 / 16.0;

pub struct MapDoor {
    pub x: i32,
    pub y: i32,
    pub goes_up_down: bool,
    open: bool,
    closed_frames: i32,
    animation_handler: AnimationHandler<DoorAnimationState>,
}

impl MapDoor {
    pub fn is_open(&self) -> bool {
        self.open && self.closed_frames == 0
    }

    pub fn new(x: i32, y: i32, goes_up_down: bool) -> MapDoor {
        MapDoor {
            x,
            y,
            goes_up_down,
            // Open until `Game::update` says otherwise (it closes the doors
            // while the player's room has enemies).
            open: true,
            closed_frames: 0,
            animation_handler: AnimationHandler::new(if goes_up_down {
                DoorAnimationState::OpenUpDown
            } else {
                DoorAnimationState::OpenSide
            }),
        }
    }

    pub fn update(&mut self, is_open: bool) {
        self.open = is_open;
        self.closed_frames = 0.max(self.closed_frames - 1);
        match (self.goes_up_down, self.is_open()) {
            (true, true) => self
                .animation_handler
                .set_state(DoorAnimationState::OpenUpDown),
            (false, true) => self
                .animation_handler
                .set_state(DoorAnimationState::OpenSide),
            (true, false) => self
                .animation_handler
                .set_state(DoorAnimationState::ClosedUpDown),
            (false, false) => self
                .animation_handler
                .set_state(DoorAnimationState::ClosedSide),
        }
        self.animation_handler.increment_frame();
    }

    pub fn set_closed_for_frames(&mut self, n: u32) {
        self.closed_frames = n as i32
    }

    pub fn bb(&self) -> BoundingBox {
        match self.goes_up_down {
            true => BoundingBox {
                x: self.x as f32,
                // Level with the floor (see FLOOR_DOOR_RAISE)
                y: self.y as f32,
                w: 1.0,
                h: 1.0 - 6.0 / 16.0,
                vy: 0.0,
                vx: 0.0,
            },
            false => BoundingBox {
                x: self.x as f32 + 3.0 / 16.0,
                y: self.y as f32,
                w: 1.0 - 6.0 / 16.0,
                h: 1.0,
                vy: 0.0,
                vx: 0.0,
            },
        }
    }

    /// The top-left corner of the door's sprite (one tile).
    pub fn sprite_pos(&self) -> (f32, f32) {
        let raise = if self.goes_up_down {
            FLOOR_DOOR_RAISE
        } else {
            0.0
        };
        (self.x as f32, self.y as f32 - raise)
    }

    pub fn get_atlas_index(&self) -> u32 {
        self.animation_handler.get_atlas_index()
    }
}

/// How many times [`GameMap::new_random`] tries to attach a room.
const MAX_ATTACH_ATTEMPTS: usize = 1000;

/// The widest aspect ratio (long side / short side) of the map's bounding box
/// that costs nothing in [`placement_cost`].
const ASPECT_LIMIT: f32 = 2.0;
/// The cost of each unit of aspect ratio beyond [`ASPECT_LIMIT`], in units of
/// the map's area (1.0 = doubling the area).
const ASPECT_PENALTY: f32 = 5.0;
/// Placements that cost at most this much more than the cheapest are equally
/// good: one of them is picked at random, for variety (0.05 = 5 % more area).
const PLACEMENT_COST_TOLERANCE: f32 = 0.05;

/// How bad it is for the map's bounding box to grow from `old_size` to
/// `new_size` (width, height in tiles) by adding a room; lower is better.
///
/// The main cost is the growth of the area, relative to the old area, so a room
/// placed inside the current bounding box costs nothing. The aspect ratio of
/// the new bounding box doesn't matter between 1:2 and 2:1; beyond that, every
/// unit of aspect ratio costs [`ASPECT_PENALTY`] times the old area, so a
/// narrow map would rather grow a lot in its short direction than a little in
/// its long one.
fn placement_cost(old_size: (u32, u32), new_size: (u32, u32)) -> f32 {
    let old_area = (old_size.0 * old_size.1) as f32;
    let new_area = (new_size.0 * new_size.1) as f32;
    let growth = (new_area - old_area) / old_area;
    let (long, short) = (
        new_size.0.max(new_size.1) as f32,
        new_size.0.min(new_size.1) as f32,
    );
    let aspect = long / short;
    growth + ASPECT_PENALTY * (aspect - ASPECT_LIMIT).max(0.0)
}

/// One way to attach a room to the map (see [`GameMap::placements_for`]).
struct Placement {
    /// Index of the room on the map it connects to.
    existing_room: usize,
    /// The door of that room, relative to it.
    existing_door: (u32, u32),
    /// The door of the new room, relative to it.
    new_door: (u32, u32),
    /// Where the new room goes.
    pos: (i32, i32),
    goes_up_down: bool,
    /// See [`placement_cost`].
    cost: f32,
}

pub struct GameMap {
    pub rooms: Vec<Room>,
    pub doors: Vec<MapDoor>,
    /// The two rooms (indices into `rooms`) each door of `doors` joins.
    pub links: Vec<(usize, usize)>,

    base: Vec<BaseTile>,
    overlay: Vec<OverlayTile>,
    all_overlays: Vec<OverlayInfo>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    /// See [`MapLike::tile_revision`]. Renewed by `rebuild_tile_cache`.
    tile_revision: u64,
    /// The parts of each room of `rooms`, made by `rebuild_tile_cache`.
    room_parts: Vec<RoomParts>,
}

impl GameMap {
    pub fn player_start_pos(&self) -> (f32, f32) {
        self.start_door_pos()
            .expect("first room has no start door ('S'); set GameBuilder::player_pos instead")
    }

    /// The start door of the first room, if it has one.
    pub fn start_door_pos(&self) -> Option<(f32, f32)> {
        let (x, y) = self.rooms[0].get_start_pos()?;
        Some((x as f32, y as f32))
    }

    pub fn get_bounds(&self) -> (i32, i32, i32, i32) {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for room in &self.rooms {
            let (rx, ry) = room.get_pos();
            min_x = rx.min(min_x);
            min_y = ry.min(min_y);
            max_x = (rx + room.w as i32).max(max_x);
            max_y = (ry + room.h as i32).max(max_y);
        }

        (min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn get_room_at(&self, x: f32, y: f32) -> Option<(usize, &Room)> {
        for (room_index, room) in self.rooms.iter().enumerate() {
            let cent = room.get_relative(x.floor() as i32, y.floor() as i32);
            let a = room.get_relative((x - 0.5).floor() as i32, y.floor() as i32);
            let b = room.get_relative((x + 0.5).floor() as i32, y.floor() as i32);
            let c = room.get_relative(x.floor() as i32, (y - 0.5).floor() as i32);
            let d = room.get_relative(x.floor() as i32, (y + 0.5).floor() as i32);
            let is_in_this_room = match (cent, a, b, c, d) {
                (None, _, _, _, _) => false,
                (_, None, _, _, _) => false,
                (_, _, None, _, _) => false,
                (_, _, _, None, _) => false,
                (_, _, _, _, None) => false,
                (Some((BaseTile::NotPartOfRoom, _)), _, _, _, _) => false,
                (_, Some((BaseTile::NotPartOfRoom, _)), _, _, _) => false,
                (_, _, Some((BaseTile::NotPartOfRoom, _)), _, _) => false,
                (_, _, _, Some((BaseTile::NotPartOfRoom, _)), _) => false,
                (_, _, _, _, Some((BaseTile::NotPartOfRoom, _))) => false,
                (_, _, _, _, _) => true,
            };

            if is_in_this_room {
                return Some((room_index, room));
            }
        }

        None
    }

    /// Which way (a unit step: down, up, right or left) leads `bb` out of
    /// the closed doors it overlaps into room `room_index` soonest: the
    /// nearest free spot (in steps of 0.1 tiles, at most 2 tiles away) whose
    /// middle is in that room. Down is tried first, then up, right and left.
    pub fn way_out_of_door(&self, bb: &BoundingBox, room_index: usize) -> Option<(i32, i32)> {
        for step in 0..20 {
            for dir in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                let x = bb.x + step as f32 * 0.1 * dir.0 as f32;
                let y = bb.y + step as f32 * 0.1 * dir.1 as f32;
                if self.overlaps_solid(x, y, bb.w, bb.h) {
                    continue;
                }
                if let Some((index, _)) = self.get_room_at(x + bb.w * 0.5, y + bb.h * 0.5)
                    && index == room_index
                {
                    return Some(dir);
                }
            }
        }
        None
    }

    /// The enemies and items placed in the map's rooms (rolled in room order,
    /// see [`Room::spawn_objects`]).
    pub fn spawn_objects(&self, rng: &mut GameRng) -> (Vec<Box<dyn Enemy>>, Vec<Item>) {
        let (mut enemies, mut items) = (Vec::new(), Vec::new());
        for room in &self.rooms {
            let (mut room_enemies, mut room_items) = room.spawn_objects(rng);
            enemies.append(&mut room_enemies);
            items.append(&mut room_items);
        }
        (enemies, items)
    }

    /// A map that consists of just one room (no doors to other rooms).
    pub fn from_single_room(room: Room) -> GameMap {
        GameMap::from_single_room_with_open_doors(room, &[])
    }

    /// A map of one room whose doors `open_doors` (indexes in its doors) are
    /// open as if they led to other rooms: an empty tile with a map door
    /// (which closes while the room has enemies) and the door's layer, like
    /// a connected door on a generated map. The doorway leads nowhere.
    pub fn from_single_room_with_open_doors(mut room: Room, open_doors: &[usize]) -> GameMap {
        let mut doors = Vec::new();
        for &index in open_doors {
            let Some(door) = room.get_doors().get(index) else {
                continue;
            };
            let (rx, ry, dir) = (door.x, door.y, door.dir);
            room.set_base_absolute(rx, ry, BaseTile::Empty);
            let (x, y) = room.rel_to_abs((rx, ry));
            doors.push(MapDoor::new(
                x,
                y,
                matches!(dir, DoorDir::Up | DoorDir::Down),
            ));
        }
        room.update_overlays_cache();
        let mut game_map = GameMap {
            rooms: vec![room],
            doors,
            links: Vec::new(),
            all_overlays: Vec::new(),
            x: 0,
            y: 0,
            h: 0,
            w: 0,
            overlay: Vec::new(),
            base: Vec::new(),
            tile_revision: 0,
            room_parts: Vec::new(),
        };
        game_map.apply_door_layers();
        game_map.rebuild_tile_cache();
        game_map
    }

    /// Generates a random map of about `room_count` rooms from `room_candidates`.
    ///
    /// The first candidate with a start door becomes the first room. Rooms
    /// without a start or exit door are picked at random and attached to doors
    /// of the rooms already placed, without overlapping them, where they keep
    /// the map compact and roughly square (see [`placement_cost`]). If there
    /// are rooms with an exit door, one of them is attached last (and not to
    /// the first room, if possible), so the map has exactly one exit and
    /// nothing behind it. The map can end up smaller if rooms don't fit (at
    /// most 1000 attempts).
    /// Disabled rooms ([`Room::disabled`], set in the editor) are never used.
    /// Each time a room is picked, one of its versions (the base or a
    /// variant) is picked uniformly; rooms are classified (start, exit or
    /// normal) by their base, and every version must keep that (content test).
    /// After each room added, connector rooms make loops where they fit (see
    /// [`GameMap::add_connectors`]); they don't count towards `room_count`.
    /// When the map is done, the layers of the connected doors are painted.
    pub fn new_random(room_candidates: &[Room], rng: &mut GameRng, room_count: usize) -> GameMap {
        let room_candidates: Vec<&Room> = room_candidates
            .iter()
            .filter(|room| !room.disabled)
            .collect();
        let first_room = room_candidates
            .iter()
            .find(|room| room.get_start_pos().is_some())
            .map(|room| room.choose_version(rng))
            .expect("no enabled room has a start door");
        let exit_rooms: Vec<Room> = room_candidates
            .iter()
            .filter(|room| room.get_start_pos().is_none() && room.get_exit_pos().is_some())
            .map(|room| (*room).clone())
            .collect();
        let normal_rooms: Vec<Room> = room_candidates
            .iter()
            .filter(|room| room.get_start_pos().is_none() && room.get_exit_pos().is_none())
            .map(|room| (*room).clone())
            .collect();

        let mut game_map = GameMap {
            rooms: vec![first_room],
            doors: Vec::new(),
            links: Vec::new(),
            all_overlays: Vec::new(),
            x: 0,
            y: 0,
            h: 0,
            w: 0,
            overlay: Vec::new(),
            base: Vec::new(),
            tile_revision: 0,
            room_parts: Vec::new(),
        };

        let normal_count = if exit_rooms.is_empty() {
            room_count
        } else {
            room_count.saturating_sub(1)
        };
        let mut attempts = 0;
        let mut failed = vec![false; normal_rooms.len()];
        while !normal_rooms.is_empty()
            && game_map.room_count_without_connectors() < normal_count
            && attempts < MAX_ATTACH_ATTEMPTS
            && !failed.iter().all(|&f| f)
        {
            attempts += 1;
            if game_map.try_attach_room(&normal_rooms, false, &mut failed, rng) {
                game_map.add_connectors(3, rng);
            }
        }
        let mut failed = vec![false; exit_rooms.len()];
        while !exit_rooms.is_empty() && attempts < MAX_ATTACH_ATTEMPTS && !failed.iter().all(|&f| f)
        {
            attempts += 1;
            if game_map.try_attach_room(&exit_rooms, true, &mut failed, rng) {
                break;
            }
        }
        game_map.add_connectors(2, rng);

        game_map.apply_door_layers();
        game_map.rebuild_tile_cache();
        game_map
    }

    /// Paints each room's door layers for the doors that lead to another
    /// room (see [`Room::apply_door_layers`]). Called once the map's
    /// connections are final; the rooms' outsides don't change, so this
    /// can't affect the placement.
    fn apply_door_layers(&mut self) {
        for index in 0..self.rooms.len() {
            let room = &self.rooms[index];
            let connected: Vec<bool> = room
                .get_doors()
                .iter()
                .map(|door| {
                    let (x, y) = room.rel_to_abs((door.x, door.y));
                    self.is_door_at_i(x, y)
                })
                .collect();
            self.rooms[index].apply_door_layers(|door| connected[door]);
        }
    }

    /// Tries once to attach a room to the map: picks a room from `candidates`
    /// at random (uniformly, so no kind of room is favoured), then finds every
    /// valid placement for it (a free door of a room already on the map, a
    /// matching door of the new room, and no overlap) and uses one of the
    /// cheapest by [`placement_cost`], so the map stays compact and roughly
    /// square. With `avoid_first`, the first room is not used (unless it's the
    /// only room). Returns whether a room was added; it fails if the chosen
    /// room fits nowhere, and then marks it in `failed` (which is cleared when
    /// a room is added, since a new room brings new doors).
    fn try_attach_room(
        &mut self,
        candidates: &[Room],
        avoid_first: bool,
        failed: &mut [bool],
        rng: &mut GameRng,
    ) -> bool {
        if candidates.is_empty() {
            return false;
        }
        let index = rng.random_range(0..candidates.len());
        // The base or one of its variants, uniformly (see `Room::choose_version`)
        let new_room = candidates[index].choose_version(rng);
        let placements = self.placements_for(&new_room, avoid_first);
        let Some(best) = placements
            .iter()
            .map(|p| p.cost)
            .min_by(|a, b| a.total_cmp(b))
        else {
            failed[index] = true;
            return false;
        };
        failed.fill(false);
        let near_best: Vec<&Placement> = placements
            .iter()
            .filter(|p| p.cost <= best + PLACEMENT_COST_TOLERANCE)
            .collect();
        let placement = near_best.choose(rng).unwrap();

        let mut new_room = new_room;
        new_room.set_pos(placement.pos);
        new_room.set_base_absolute(placement.new_door.0, placement.new_door.1, BaseTile::Empty);
        new_room.update_overlays_cache();
        let existing = &mut self.rooms[placement.existing_room];
        existing.set_base_absolute(
            placement.existing_door.0,
            placement.existing_door.1,
            BaseTile::Empty,
        );
        let door_world_pos = existing.rel_to_abs(placement.existing_door);

        self.links.push((placement.existing_room, self.rooms.len()));
        self.rooms.push(new_room);
        self.doors.push(MapDoor::new(
            door_world_pos.0,
            door_world_pos.1,
            placement.goes_up_down,
        ));
        true
    }

    /// Every valid way to attach `new_room` to the map, in a fixed order, with
    /// its cost. A placement connects a door of a room on the map that isn't
    /// used yet with an opposite door of `new_room`, and the new room may not
    /// overlap the others (they may share wall tiles that are the same).
    fn placements_for(&self, new_room: &Room, avoid_first: bool) -> Vec<Placement> {
        let lowest_index = if avoid_first && self.rooms.len() > 1 {
            1
        } else {
            0
        };
        let (bx, by, bw, bh) = self.get_bounds();
        let mut placements = Vec::new();

        for (existing_index, existing) in self.rooms.iter().enumerate().skip(lowest_index) {
            for door in existing.get_doors() {
                let door_world_pos = existing.rel_to_abs((door.x, door.y));
                if self.is_door_at_i(door_world_pos.0, door_world_pos.1) {
                    continue; // already leads to another room
                }
                if self.covered_by_another_room(door_world_pos, existing_index) {
                    continue; // its wall would stay in the doorway
                }
                for new_door in new_room.get_doors() {
                    if new_door.dir != door.dir.opposite() {
                        continue;
                    }
                    let pos = (
                        door_world_pos.0 - new_door.x as i32,
                        door_world_pos.1 - new_door.y as i32,
                    );
                    if pos == existing.get_pos() || !self.fits(new_room, pos) {
                        continue;
                    }
                    let min_x = bx.min(pos.0);
                    let min_y = by.min(pos.1);
                    let max_x = (bx + bw).max(pos.0 + new_room.w as i32);
                    let max_y = (by + bh).max(pos.1 + new_room.h as i32);
                    placements.push(Placement {
                        existing_room: existing_index,
                        existing_door: (door.x, door.y),
                        new_door: (new_door.x, new_door.y),
                        pos,
                        goes_up_down: matches!(new_door.dir, DoorDir::Up | DoorDir::Down),
                        cost: placement_cost(
                            (bw as u32, bh as u32),
                            ((max_x - min_x) as u32, (max_y - min_y) as u32),
                        ),
                    });
                }
            }
        }
        placements
    }

    /// Whether a room on the map other than `room` has a tile at `pos` (walls
    /// can be shared, so a door can lie under another room's wall).
    fn covered_by_another_room(&self, pos: (i32, i32), room: usize) -> bool {
        (self.rooms.iter().enumerate())
            .filter(|&(index, _)| index != room)
            .any(|(_, other)| {
                matches!(other.get_relative(pos.0, pos.1), Some((tile, _)) if tile != BaseTile::NotPartOfRoom)
            })
    }

    /// Whether `room`, moved to `pos`, overlaps no room on the map. Tiles
    /// outside a room are fine, and so are shared walls: tiles that are the
    /// same in both rooms and on the outer edge of both. A tile deeper in a
    /// thick wall can't be shared, because a door layer may open it, and the
    /// other room's wall would then still fill the doorway.
    fn fits(&self, room: &Room, pos: (i32, i32)) -> bool {
        let (room_x, room_y) = room.get_pos();
        let on_new_room_edge =
            |x: i32, y: i32| room.is_room_border(x - pos.0 + room_x, y - pos.1 + room_y);
        for existing in &self.rooms {
            let (ex, ey) = existing.get_pos();
            let overlap_x = ex.max(pos.0)..(ex + existing.w as i32).min(pos.0 + room.w as i32);
            let overlap_y = ey.max(pos.1)..(ey + existing.h as i32).min(pos.1 + room.h as i32);
            for x in overlap_x {
                for y in overlap_y.clone() {
                    let new_tile = room.get_absolute((x - pos.0) as u32, (y - pos.1) as u32).0;
                    let existing_tile = existing.get_at(x, y).0;
                    match (new_tile, existing_tile) {
                        (BaseTile::NotPartOfRoom, _) | (_, BaseTile::NotPartOfRoom) => {}
                        (a, b)
                            if a == b
                                && on_new_room_edge(x, y)
                                && existing.is_room_border(x, y) => {}
                        _ => return false,
                    }
                }
            }
        }
        true
    }

    /// How many rooms on the map aren't connectors (the floor's room count).
    pub fn room_count_without_connectors(&self) -> usize {
        self.rooms.iter().filter(|room| !room.connector).count()
    }

    /// How many independent loops the map has: doors - rooms + 1, as the
    /// rooms are all connected (0 for a map without loops).
    pub fn loop_count(&self) -> usize {
        (self.doors.len() + 1).saturating_sub(self.rooms.len())
    }

    /// The doors of the rooms on the map that don't lead anywhere yet and
    /// aren't under another room's wall, in room and door order.
    fn free_doors(&self) -> Vec<FreeDoor> {
        let mut doors = Vec::new();
        for (index, room) in self.rooms.iter().enumerate() {
            for door in room.get_doors() {
                let pos = room.rel_to_abs((door.x, door.y));
                if !self.is_door_at_i(pos.0, pos.1) && !self.covered_by_another_room(pos, index) {
                    doors.push(FreeDoor {
                        pos,
                        dir: door.dir,
                        room: index,
                    });
                }
            }
        }
        doors
    }

    /// How many doors it takes to get from room `from` to each room
    /// (`usize::MAX` for rooms it can't reach).
    fn room_distances(&self, from: usize) -> Vec<usize> {
        let mut distances = vec![usize::MAX; self.rooms.len()];
        distances[from] = 0;
        let mut queue = VecDeque::from([from]);
        while let Some(room) = queue.pop_front() {
            for &(a, b) in &self.links {
                let next = match room {
                    _ if a == room => b,
                    _ if b == room => a,
                    _ => continue,
                };
                if distances[next] == usize::MAX {
                    distances[next] = distances[room] + 1;
                    queue.push_back(next);
                }
            }
        }
        distances
    }

    /// Whether `connector`, joining `doors`, can go on the map: its door
    /// tiles are those doors; its path is outside every room; its walls are
    /// outside every room or on a solid tile of one (a shared wall); and it
    /// covers none of the other `free` doors, except those of rooms it joins.
    fn connector_fits(&self, connector: &Room, doors: &[FreeDoor], free: &[FreeDoor]) -> bool {
        let (cx, cy) = connector.get_pos();
        for ry in 0..connector.h {
            for rx in 0..connector.w {
                let (tile, _) = connector.get_absolute(rx, ry);
                if tile == BaseTile::NotPartOfRoom {
                    continue;
                }
                let pos = (cx + rx as i32, cy + ry as i32);
                if doors.iter().any(|door| door.pos == pos) {
                    continue;
                }
                // Another free door under the connector's wall stays a wall;
                // fine for a room the connector joins anyway (it has its one
                // door into it), not for other rooms (keep their doors free).
                if free
                    .iter()
                    .any(|door| door.pos == pos && doors.iter().all(|d| d.room != door.room))
                {
                    return false;
                }
                for room in &self.rooms {
                    match room.get_relative(pos.0, pos.1) {
                        None | Some((BaseTile::NotPartOfRoom, _)) => {}
                        Some((existing, _)) => {
                            if tile == BaseTile::Empty || existing == BaseTile::Empty {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// Every connector that could go on the map now, with the doors it
    /// joins: for each window (see `connector::windows_for`) of each free
    /// door, the connector joining the free doors on the window's edges, if
    /// there are at least two, two of their rooms are at least
    /// [`CONNECTOR_MIN_ROOM_DISTANCE`] doors apart and it fits. Each set of
    /// doors is tried once. A connector has at most one door into each room
    /// (only one door between two rooms): from a window with several doors of
    /// one room, each of them is tried.
    fn connector_options(&self) -> Vec<(Room, Vec<FreeDoor>)> {
        let free = self.free_doors();
        let distances: Vec<Vec<usize>> = (0..self.rooms.len())
            .map(|room| self.room_distances(room))
            .collect();
        let mut tried: Vec<Vec<FreeDoor>> = Vec::new();
        let mut options = Vec::new();
        for anchor in &free {
            for window in windows_for(anchor) {
                let on_edge: Vec<FreeDoor> = free
                    .iter()
                    .filter(|door| door_on_edge(window, door))
                    .copied()
                    .collect();
                for doors in one_door_per_room(&on_edge) {
                    if doors.len() < 2 || tried.contains(&doors) {
                        continue;
                    }
                    tried.push(doors.clone());
                    // At least one pair far apart: a real loop. Other pairs of
                    // a 3- or 4-way connector may be neighbours.
                    let far_apart = doors.iter().enumerate().any(|(i, a)| {
                        doors[i + 1..]
                            .iter()
                            .any(|b| distances[a.room][b.room] >= CONNECTOR_MIN_ROOM_DISTANCE)
                    });
                    if !far_apart {
                        continue;
                    }
                    // The other doors on the window's edges stay free; the
                    // connector must not cover them (`connector_fits`).
                    let connector = build_connector(&doors);
                    if self.connector_fits(&connector, &doors, &free) {
                        options.push((connector, doors));
                    }
                }
            }
        }
        options
    }

    /// Adds connector rooms (see `map_like::connector`) with at least
    /// `min_doors` doors as long as one fits, each making a loop. While the
    /// map is built only 3- and 4-way ones are added (after every room), so
    /// a 2-way one doesn't take the hole first; 2-way ones come at the end. The ones joining the most doors are preferred,
    /// then the shortest thin paths; one of the best is picked at random and
    /// then widens towards its inside (`connector::grow`).
    fn add_connectors(&mut self, min_doors: usize, rng: &mut GameRng) {
        loop {
            let mut options = self.connector_options();
            options.retain(|(_, doors)| doors.len() >= min_doors);
            let path_len = |room: &Room| {
                let tiles = (0..room.h).flat_map(|y| (0..room.w).map(move |x| (x, y)));
                tiles
                    .filter(|&(x, y)| room.get_absolute(x, y).0 == BaseTile::Empty)
                    .count()
            };
            let key =
                |(room, doors): &(Room, Vec<FreeDoor>)| (doors.len(), usize::MAX - path_len(room));
            let Some(best) = options.iter().map(key).max() else {
                return;
            };
            let best: Vec<&(Room, Vec<FreeDoor>)> = options
                .iter()
                .filter(|option| key(option) == best)
                .collect();
            let (_, doors) = best.choose(rng).unwrap();
            let free = self.free_doors();
            let path = connector_path(doors);
            let open = grow(&path, doors, |tile| {
                self.connector_can_open(tile, doors, &free)
            });
            let connector = build_connector_from(&path, &open, doors);
            debug_assert!(self.connector_fits(&connector, doors, &free));
            self.add_connector(connector, &doors.clone());
        }
    }

    /// Whether a connector joining `doors` may grow onto `tile` (see
    /// `connector::grow`): the tile is outside every room, and each tile
    /// around it (its wall, or more open area) is outside every room or a
    /// solid tile of one (a shared wall), and isn't one of the other `free`
    /// doors. So it never opens into a room or walls up a door.
    fn connector_can_open(&self, tile: (i32, i32), doors: &[FreeDoor], free: &[FreeDoor]) -> bool {
        let in_a_room = |(x, y): (i32, i32)| {
            self.rooms
                .iter()
                .filter_map(move |room| match room.get_relative(x, y) {
                    Some((BaseTile::NotPartOfRoom, _)) | None => None,
                    Some((base, _)) => Some(base),
                })
        };
        if in_a_room(tile).next().is_some() {
            return false;
        }
        (-1..=1)
            .flat_map(|dy| (-1..=1).map(move |dx| (tile.0 + dx, tile.1 + dy)))
            .all(|n| {
                doors.iter().any(|door| door.pos == n)
                    || (!free.iter().any(|door| door.pos == n)
                        && in_a_room(n).all(|base| base != BaseTile::Empty))
            })
    }

    /// Puts `connector` on the map and opens `doors` into it.
    fn add_connector(&mut self, connector: Room, doors: &[FreeDoor]) {
        let index = self.rooms.len();
        for door in doors {
            let room = &mut self.rooms[door.room];
            let (rx, ry) = room.get_pos();
            let rel = ((door.pos.0 - rx) as u32, (door.pos.1 - ry) as u32);
            room.set_base_absolute(rel.0, rel.1, BaseTile::Empty);
            self.doors.push(MapDoor::new(
                door.pos.0,
                door.pos.1,
                matches!(door.dir, DoorDir::Up | DoorDir::Down),
            ));
            self.links.push((door.room, index));
        }
        self.rooms.push(connector);
    }

    /// The exit door (to the next floor), in absolute tile coordinates.
    pub fn exit_pos(&self) -> Option<(i32, i32)> {
        self.rooms.iter().find_map(|room| room.get_exit_pos())
    }

    /// Flattens the rooms into one tile grid covering the whole map.
    fn rebuild_tile_cache(&mut self) {
        let (x, y, w, h) = self.get_bounds();

        self.x = x;
        self.y = y;
        self.w = w as u32;
        self.h = h as u32;

        self.overlay = vec![OverlayTile::None; (w * h) as usize];
        self.base = vec![BaseTile::Stone; (w * h) as usize];
        self.tile_revision = new_tile_revision();

        for xx in 0..w {
            for yy in 0..h {
                let (base, overlay) = self.get_at_from_room(x + xx, y + yy);

                self.overlay[(xx + yy * w) as usize] = overlay;
                self.base[(xx + yy * w) as usize] = base;
            }
        }

        self.all_overlays = self
            .rooms
            .iter()
            .flat_map(|room| room.get_overlays().clone())
            .collect();
        self.room_parts = self.rooms.iter().map(RoomParts::of).collect();
    }

    /// Which tiles of room `index` are its wall, border and inside (see
    /// [`RoomParts`]).
    pub fn room_parts(&self, index: usize) -> &RoomParts {
        &self.room_parts[index]
    }

    fn get_at_from_room(&self, tx: i32, ty: i32) -> (BaseTile, OverlayTile) {
        for room in &self.rooms {
            match room.get_relative(tx, ty) {
                None => {}
                Some((BaseTile::NotPartOfRoom, _)) => {}
                Some(res) => return res,
            }
        }

        (BaseTile::Stone, OverlayTile::None)
    }

    pub fn is_room_border_for_some_room(
        &self,
        x: i32,
        y: i32,
        room_indexes: &BTreeSet<usize>,
    ) -> bool {
        for room_index in 0..self.rooms.len() {
            if !room_indexes.contains(&room_index) {
                continue;
            }
            let room = &self.rooms[room_index];
            if let Some((base, _)) = room.get_relative(x, y)
                && base != BaseTile::NotPartOfRoom
                && let Some(room) = self.get_room_at_i(x, y)
            {
                return room.1.is_room_border(x, y);
            }
        }
        false
    }

    /// The indices of every room that has tile `(x, y)`. Usually at most one,
    /// but neighbouring rooms share the wall tiles between them (see
    /// `MapLike::get_room_at_i`, which only gives the first).
    pub fn room_indices_at_i(&self, x: i32, y: i32) -> impl Iterator<Item = usize> + '_ {
        self.rooms
            .iter()
            .enumerate()
            .filter_map(move |(index, room)| {
                room.get_relative(x, y)
                    .is_some_and(|(base, _)| base != BaseTile::NotPartOfRoom)
                    .then_some(index)
            })
    }

    pub fn get_bounds_for_rooms(&self, rooms: &BTreeSet<usize>) -> (i32, i32, u32, u32) {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for (index, room) in self.rooms.iter().enumerate() {
            if !rooms.contains(&index) {
                continue;
            }
            let (room_x, room_y, room_w, room_h) = room.get_bounds();
            min_x = room_x.min(min_x);
            min_y = room_y.min(min_y);
            max_x = (room_x + room_w as i32).max(max_x);
            max_y = (room_y + room_h as i32).max(max_y);
        }
        let w = max_x - min_x;
        let h = max_y - min_y;
        assert!(w > 0 && h > 0);

        (min_x, min_y, w as u32, h as u32)
    }
}

impl MapLike for GameMap {
    fn get_bounds(&self) -> (i32, i32, u32, u32) {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for room in &self.rooms {
            let (room_x, room_y, room_w, room_h) = room.get_bounds();
            min_x = room_x.min(min_x);
            min_y = room_y.min(min_y);
            max_x = (room_x + room_w as i32).max(max_x);
            max_y = (room_y + room_h as i32).max(max_y);
        }
        let w = max_x - min_x;
        let h = max_y - min_y;
        assert!(w > 0 && h > 0);

        (min_x, min_y, w as u32, h as u32)
    }

    fn overlaps_solid(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if self._overlaps_solid_tile(x, y, w, h) {
            return true;
        }
        for door in &self.doors {
            if !door.is_open()
                && door.bb().overlaps(&BoundingBox {
                    x,
                    y,
                    w,
                    h,
                    vx: 0.0,
                    vy: 0.0,
                })
            {
                return true;
            }
        }
        false
    }

    fn get_at(&self, tx: i32, ty: i32) -> (BaseTile, OverlayTile) {
        if tx < self.x
            || ty < self.y
            || tx >= self.x + self.w as i32
            || ty >= self.y + self.h as i32
        {
            return (BaseTile::Stone, OverlayTile::None);
        }
        let index = ((tx - self.x) + (ty - self.y) * self.w as i32) as usize;
        (self.base[index], self.overlay[index])
    }

    fn tile_revision(&self) -> u64 {
        self.tile_revision
    }

    fn get_overlays(&self) -> &Vec<OverlayInfo> {
        &self.all_overlays
    }

    fn set_base(&mut self, _x: i32, _y: i32, _tile: BaseTile) {
        todo!()
    }

    fn set_overlay(&mut self, _x: i32, _y: i32, _tile: OverlayTile) {
        todo!()
    }

    fn is_room_border(&self, tx: i32, ty: i32) -> bool {
        if let Some(room) = self.get_room_at_i(tx, ty) {
            return room.1.is_room_border(tx, ty);
        }
        false
    }

    fn get_room_at_i(&self, x: i32, y: i32) -> Option<(usize, &Room)> {
        for (room_index, room) in self.rooms.iter().enumerate() {
            if let Some((base, _)) = room.get_relative(x, y)
                && base != BaseTile::NotPartOfRoom
            {
                return Some((room_index, room));
            }
        }
        None
    }

    fn is_door_at_i(&self, x: i32, y: i32) -> bool {
        for door in &self.doors {
            if door.x == x && door.y == y {
                return true;
            }
        }
        false
    }
}

/// Every way to pick one door per room from `doors` (in `doors`' order).
fn one_door_per_room(doors: &[FreeDoor]) -> Vec<Vec<FreeDoor>> {
    let mut rooms: Vec<usize> = doors.iter().map(|door| door.room).collect();
    rooms.sort_unstable();
    rooms.dedup();
    let mut choices: Vec<Vec<FreeDoor>> = vec![Vec::new()];
    for room in rooms {
        let of_room: Vec<FreeDoor> = doors.iter().filter(|d| d.room == room).copied().collect();
        choices = choices
            .into_iter()
            .flat_map(|choice| {
                of_room.iter().map(move |&door| {
                    let mut next = choice.clone();
                    next.push(door);
                    next
                })
            })
            .collect();
    }
    for choice in &mut choices {
        choice.sort_by_key(|door| doors.iter().position(|d| d == door));
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn disabled(mut room: Room) -> Room {
        room.disabled = true;
        room
    }

    #[test]
    fn a_connector_gets_one_door_per_room() {
        let door = |x, room| FreeDoor {
            pos: (x, 0),
            dir: DoorDir::Down,
            room,
        };
        // Room 1 has two doors on the window's edges: one choice with each.
        let doors = [door(0, 0), door(1, 1), door(2, 2), door(3, 1)];
        assert_eq!(
            one_door_per_room(&doors),
            [
                vec![door(0, 0), door(1, 1), door(2, 2)],
                vec![door(0, 0), door(2, 2), door(3, 1)],
            ]
        );
    }

    #[test]
    fn a_door_under_a_third_rooms_wall_is_not_used() {
        // B's corner covers A's door: a room attached through it would get a
        // doorway that B's wall still fills.
        let a = Room::from_ascii(0, 0, &["#####", "#...#", "##v##"]);
        let b = Room::from_ascii(-2, 2, &["#####", "#...#", "#####"]);
        let c = Room::from_ascii(0, 0, &["^####", "#...#", "#####"]);
        let mut map = GameMap::from_single_room(a);
        map.rooms.push(b);
        let placements = map.placements_for(&c, false);
        assert!(
            placements.iter().all(|p| p.existing_door != (2, 2)),
            "attached at {:?}",
            placements.iter().map(|p| p.pos).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rooms_share_only_the_outer_edge_of_their_walls() {
        // A's tile (1, 1) is inside its thick wall, where a door layer could
        // open it.
        let a = Room::from_ascii(0, 0, &["#####", "##..#", "#...#", "#####"]);
        let b = Room::from_ascii(0, 0, &["###", "###", "###"]);
        let map = GameMap::from_single_room(a);
        assert!(map.fits(&b, (-2, -2)), "sharing A's corner (0, 0)");
        assert!(
            !map.fits(&b, (-1, -1)),
            "sharing A's inner wall tile (1, 1)"
        );
    }

    #[test]
    fn disabled_rooms_are_not_used() {
        let candidates = [
            disabled(Room::from_ascii(0, 0, &["####", "#S.>", "####"])),
            Room::from_ascii(0, 0, &["#####", "#.S.>", "#####"]),
            disabled(Room::from_ascii(0, 0, &["####", "<..#", "####"])),
            Room::from_ascii(0, 0, &["#####", "<...>", "#####"]),
            disabled(Room::from_ascii(0, 0, &["####", "<.E#", "####"])),
            Room::from_ascii(0, 0, &["#####", "<..E#", "#####"]),
        ];
        for seed in 0..20 {
            let mut rng = GameRng::seed_from_u64(seed);
            let map = GameMap::new_random(&candidates, &mut rng, 4);
            assert_eq!(map.rooms.len(), 4, "seed {seed}");
            // Every enabled room is 5 wide, every disabled one 4.
            for room in &map.rooms {
                assert_eq!(room.w, 5, "seed {seed}: a disabled room was used");
            }
        }
    }

    #[test]
    fn filling_the_bounding_box_beats_a_squarer_but_bigger_map() {
        // A 3:2 map: staying the same size, or growing slightly, is much
        // better than becoming 1:1 by growing.
        let no_growth = placement_cost((30, 20), (30, 20));
        let slight_growth = placement_cost((30, 20), (31, 20));
        let square = placement_cost((30, 20), (30, 30));
        assert_eq!(no_growth, 0.0);
        assert!(slight_growth < 0.1, "{slight_growth}");
        assert!(no_growth < slight_growth && slight_growth < square);
        assert!(square > 5.0 * slight_growth, "{square} vs {slight_growth}");
    }

    #[test]
    fn a_narrow_map_would_rather_grow_in_both_directions() {
        // 1000x10 growing into 2000x20 is better than into 1010x10.
        let both = placement_cost((1000, 10), (2000, 20));
        let narrower = placement_cost((1000, 10), (1010, 10));
        assert!(both < narrower, "{both} vs {narrower}");
    }

    #[test]
    fn aspect_ratio_does_not_matter_between_1_2_and_2_1() {
        // The same area growth costs the same, whatever the shape in range.
        let wide = placement_cost((20, 20), (40, 20));
        let tall = placement_cost((20, 20), (20, 40));
        let square = placement_cost((20, 20), (28, 28)); // 784 tiles, 800 above
        assert_eq!(wide, 1.0);
        assert_eq!(tall, 1.0);
        assert!(square < wide);
        // Making a 2:1 map 1:1 doesn't help if it costs more area.
        assert!(placement_cost((40, 20), (41, 20)) < placement_cost((40, 20), (40, 40)));
        // Just beyond 2:1 costs more than the area alone.
        let beyond = placement_cost((40, 20), (44, 20));
        assert!(beyond > 0.1 + 0.5, "{beyond}");
    }

    #[test]
    fn room_versions_are_chosen_uniformly() {
        use crate::state::map_like::RoomVariant;
        let mut normal = Room::from_ascii(0, 0, &["#####", "<...>", "#####"]);
        // Variant 1: wood in the middle, variant 2: a ladder there
        for (base, overlay) in [
            (Some(BaseTile::Wood), None),
            (None, Some(OverlayTile::Ladder)),
        ] {
            let mut variant = RoomVariant::default();
            variant.set(2, 1, base, overlay);
            normal.variants.push(variant);
        }
        let candidates = [Room::from_ascii(0, 0, &["####", "#S.>", "####"]), normal];
        let mut counts = [0; 3];
        for seed in 0..300 {
            let map = GameMap::new_random(&candidates, &mut GameRng::seed_from_u64(seed), 4);
            for room in &map.rooms[1..] {
                assert!(room.variants.is_empty(), "rooms on the map are resolved");
                let (x, y) = room.get_pos();
                let version = match room.get_at(x + 2, y + 1) {
                    (BaseTile::Wood, _) => 1,
                    (_, OverlayTile::Ladder) => 2,
                    _ => 0,
                };
                counts[version] += 1;
            }
        }
        let total: i32 = counts.iter().sum();
        for count in counts {
            let share = count as f32 / total as f32;
            assert!((0.29..0.38).contains(&share), "{counts:?}");
        }
    }

    #[test]
    #[ignore = "known bug: the exit room sometimes fits nowhere (about 1 map in 12 with 6 rooms)"]
    fn every_map_has_an_exit() {
        let rooms: Vec<Room> = Room::load_rooms_from_folder()
            .into_iter()
            .map(|(_, room)| room)
            .collect();
        let missing: Vec<u64> = (0..300)
            .filter(|&seed| {
                GameMap::new_random(&rooms, &mut GameRng::seed_from_u64(seed), 6)
                    .exit_pos()
                    .is_none()
            })
            .collect();
        assert!(missing.is_empty(), "no exit with seeds {missing:?}");
    }

    #[test]
    fn only_connected_doors_get_their_layers() {
        // The start room's up door can't connect (no room has a down door);
        // its right door always does
        let mut start = Room::from_ascii(
            0,
            0,
            &[
                "##^##", //
                "#...#", //
                "#S..>", //
                "#####", //
            ],
        );
        let up = start.door_at(2, 0).unwrap();
        let right = start.door_at(4, 2).unwrap();
        start
            .door_layer_mut(up)
            .unwrap()
            .set(2, 1, None, Some(OverlayTile::Ladder));
        start
            .door_layer_mut(right)
            .unwrap()
            .set(3, 1, None, Some(OverlayTile::Platform));
        let candidates = [start, Room::from_ascii(0, 0, &["#####", "<...>", "#####"])];
        for seed in 0..20 {
            let map = GameMap::new_random(&candidates, &mut GameRng::seed_from_u64(seed), 3);
            let first = &map.rooms[0];
            let (x, y) = first.get_pos();
            assert!(first.is_platform_at(x + 3, y + 1), "seed {seed}");
            assert!(!first.is_ladder_at(x + 2, y + 1), "seed {seed}");
            assert!(
                map.is_platform_at(x + 3, y + 1),
                "in the flattened tiles too"
            );
            assert!(first.get_doors().iter().all(|d| d.layer.is_empty()));
        }
    }

    #[test]
    #[should_panic(expected = "no enabled room has a start door")]
    fn a_disabled_start_room_is_not_used() {
        let candidates = [
            disabled(Room::from_ascii(0, 0, &["####", "#S.>", "####"])),
            Room::from_ascii(0, 0, &["#####", "<...>", "#####"]),
        ];
        GameMap::new_random(&candidates, &mut GameRng::seed_from_u64(0), 2);
    }
}
