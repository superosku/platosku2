use super::common::{
    BaseTile, DoorDir, MapLike, OverlayInfo, OverlayTile, RoomDoor, new_tile_revision,
};
use super::room::Room;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::common::BoundingBox;
use crate::state::enemies::Enemy;
use crate::state::update_ctx::GameRng;
use rand::Rng;
use rand::seq::IndexedRandom;
use std::collections::HashSet;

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
            open: false,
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
                y: self.y as f32 + 3.0 / 16.0,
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

    pub fn get_atlas_index(&self) -> u32 {
        self.animation_handler.get_atlas_index()
    }
}

/// How many times [`GameMap::new_random`] tries to attach a room.
const MAX_ATTACH_ATTEMPTS: usize = 1000;

pub struct GameMap {
    pub rooms: Vec<Room>,
    pub doors: Vec<MapDoor>,

    base: Vec<BaseTile>,
    overlay: Vec<OverlayTile>,
    all_overlays: Vec<OverlayInfo>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    /// See [`MapLike::tile_revision`]. Renewed by `rebuild_tile_cache`.
    tile_revision: u64,
}

impl GameMap {
    pub fn player_start_pos(&self) -> (f32, f32) {
        let room = &self.rooms[0];

        let start_pos = room
            .get_start_pos()
            .expect("first room has no start door ('S'); set GameBuilder::player_pos instead");

        (start_pos.0 as f32, start_pos.1 as f32)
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

    pub fn get_enemies_from_templates(&self, rng: &mut GameRng) -> Vec<Box<dyn Enemy>> {
        let mut enemies = Vec::new();

        for room in &self.rooms {
            let mut room_enemies = room.get_enemies_from_template(rng);
            enemies.append(&mut room_enemies)
        }

        enemies
    }

    /// A map that consists of just one room (no doors to other rooms).
    pub fn from_single_room(mut room: Room) -> GameMap {
        room.update_overlays_cache();
        let mut game_map = GameMap {
            rooms: vec![room],
            doors: Vec::new(),
            all_overlays: Vec::new(),
            x: 0,
            y: 0,
            h: 0,
            w: 0,
            overlay: Vec::new(),
            base: Vec::new(),
            tile_revision: 0,
        };
        game_map.rebuild_tile_cache();
        game_map
    }

    /// Generates a random map of about `room_count` rooms from `room_candidates`.
    ///
    /// The first candidate with a start door becomes the first room. Rooms
    /// without a start or exit door are attached to random doors of the rooms
    /// already placed, without overlapping them. If there are rooms with an
    /// exit door, one of them is attached last (and not to the first room, if
    /// possible), so the map has exactly one exit and nothing behind it. The
    /// map can end up smaller if rooms don't fit (at most 1000 attempts).
    /// Disabled rooms ([`Room::disabled`], set in the editor) are never used.
    pub fn new_random(room_candidates: &[Room], rng: &mut GameRng, room_count: usize) -> GameMap {
        let room_candidates: Vec<&Room> = room_candidates
            .iter()
            .filter(|room| !room.disabled)
            .collect();
        let first_room = room_candidates
            .iter()
            .find(|room| room.get_start_pos().is_some())
            .map(|room| (*room).clone())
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

        println!("First room: {:?}", first_room.get_start_pos());

        let mut game_map = GameMap {
            rooms: vec![first_room],
            doors: Vec::new(),
            all_overlays: Vec::new(),
            x: 0,
            y: 0,
            h: 0,
            w: 0,
            overlay: Vec::new(),
            base: Vec::new(),
            tile_revision: 0,
        };

        let normal_count = if exit_rooms.is_empty() {
            room_count
        } else {
            room_count.saturating_sub(1)
        };
        let mut attempts = 0;
        while !normal_rooms.is_empty()
            && game_map.rooms.len() < normal_count
            && attempts < MAX_ATTACH_ATTEMPTS
        {
            println!("Iterating for adding a room {}", attempts);
            attempts += 1;
            game_map.try_attach_room(&normal_rooms, false, rng);
        }
        if !exit_rooms.is_empty() {
            while attempts < MAX_ATTACH_ATTEMPTS {
                println!("Iterating for adding the exit room {}", attempts);
                attempts += 1;
                if game_map.try_attach_room(&exit_rooms, true, rng) {
                    break;
                }
            }
        }

        game_map.rebuild_tile_cache();
        game_map
    }

    /// Tries once to attach a random room from `candidates` to a random door of
    /// a random room already on the map. With `avoid_first`, the first room is
    /// not used (unless it's the only room). Returns whether a room was added.
    fn try_attach_room(
        &mut self,
        candidates: &[Room],
        avoid_first: bool,
        rng: &mut GameRng,
    ) -> bool {
        println!(" a) Choosing a random room to try to connect a room to");
        let lowest_index = if avoid_first && self.rooms.len() > 1 {
            1
        } else {
            0
        };
        let random_existing_room_index = rng.random_range(lowest_index..self.rooms.len());
        let random_existing_room = &self.rooms[random_existing_room_index];
        if random_existing_room.get_doors().is_empty() {
            return false;
        }
        let random_door = random_existing_room.get_doors().choose(rng).unwrap();
        let random_door_x = random_door.x;
        let random_door_y = random_door.y;
        let door_world_pos = random_existing_room.rel_to_abs((random_door.x, random_door.y));

        println!(" b) Choosing a random room to add");
        let Some(new_room) = candidates.choose(rng) else {
            return false;
        };
        let mut random_new_room = new_room.clone();
        println!(" c) Choosing a random door");
        let door_match_candidates: Vec<RoomDoor> = random_new_room
            .get_doors()
            .iter()
            .filter(|door| match door.dir {
                DoorDir::Down => random_door.dir == DoorDir::Up,
                DoorDir::Up => random_door.dir == DoorDir::Down,
                DoorDir::Left => random_door.dir == DoorDir::Right,
                DoorDir::Right => random_door.dir == DoorDir::Left,
            })
            .cloned()
            .collect();

        if door_match_candidates.is_empty() {
            println!(" ERR: Could not find door match from random room");
            return false;
        }

        println!(" d) Checking if room overlaps with any other ones");
        let random_door_where_trying_to_connect = door_match_candidates.choose(rng).unwrap();
        let new_door_world_pos = random_new_room.rel_to_abs((
            random_door_where_trying_to_connect.x,
            random_door_where_trying_to_connect.y,
        ));

        let door_goes_up_down = match random_door_where_trying_to_connect.dir {
            DoorDir::Down => true,
            DoorDir::Up => true,
            DoorDir::Left => false,
            DoorDir::Right => false,
        };

        let random_new_room_new_x =
            random_new_room.get_pos().0 + (-new_door_world_pos.0 + door_world_pos.0);
        let random_new_room_new_y =
            random_new_room.get_pos().1 + (-new_door_world_pos.1 + door_world_pos.1);
        random_new_room.set_pos((random_new_room_new_x, random_new_room_new_y));

        if random_new_room.get_pos().0 == random_existing_room.get_pos().0
            && random_new_room.get_pos().1 == random_existing_room.get_pos().1
        {
            println!(" ERR: Room is a direct copy overlapping maybe");
            return false;
        }

        for x in 0..random_new_room.w {
            for y in 0..random_new_room.h {
                let new_room_tile = random_new_room.get_absolute(x, y).0;
                let (new_room_x, new_room_y) = random_new_room.get_pos();

                for room in &self.rooms {
                    let existing_tile = room.get_at(new_room_x + x as i32, new_room_y + y as i32).0;

                    match (new_room_tile, existing_tile) {
                        (BaseTile::NotPartOfRoom, _) => {}
                        (_, BaseTile::NotPartOfRoom) => {}
                        (tile1, tile2) => {
                            if tile1 != tile2 {
                                println!(
                                    " ERR: Room overlaps with other one {:?} {:?} ({} {})",
                                    tile1, tile2, x, y
                                );
                                return false;
                            }
                        }
                    }
                }
            }
        }

        println!(" e) Adding room and clearing doors");
        random_new_room.set_base_absolute(
            random_door_where_trying_to_connect.x,
            random_door_where_trying_to_connect.y,
            BaseTile::Empty,
        );

        self.rooms[random_existing_room_index].set_base_absolute(
            random_door_x,
            random_door_y,
            BaseTile::Empty,
        );

        random_new_room.update_overlays_cache();

        self.rooms.push(random_new_room);
        self.doors.push(MapDoor::new(
            door_world_pos.0,
            door_world_pos.1,
            door_goes_up_down,
        ));
        true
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
        room_indexes: &HashSet<usize>,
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

    pub fn get_bounds_for_rooms(&self, rooms: &HashSet<usize>) -> (i32, i32, u32, u32) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn disabled(mut room: Room) -> Room {
        room.disabled = true;
        room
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
    #[should_panic(expected = "no enabled room has a start door")]
    fn a_disabled_start_room_is_not_used() {
        let candidates = [
            disabled(Room::from_ascii(0, 0, &["####", "#S.>", "####"])),
            Room::from_ascii(0, 0, &["#####", "<...>", "#####"]),
        ];
        GameMap::new_random(&candidates, &mut GameRng::seed_from_u64(0), 2);
    }
}
