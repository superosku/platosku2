//! Connector rooms: small generated rooms that join free doors of two or more
//! rooms already on a map, so the map gets loops (see
//! `GameMap::add_connectors` and `docs/mechanics.md`).
//!
//! A connector is found as a narrow (one tile wide) path of empty tiles
//! between its doors; the one that is used then grows into the space around
//! it ([`grow`]), with a one tile stone wall around its open area and a
//! ladder up to each door in its ceiling. Every other tile of its bounding
//! box is not part of the room.

use super::common::{BaseTile, DoorDir, OverlayTile};
use super::room::Room;

/// The smallest window (width and height, in tiles, walls included) searched
/// for a connector: doors on its edges, the path inside.
pub const CONNECTOR_MIN_SIZE: u32 = 4;
/// The largest window, so connectors stay about room sized (no long corridors
/// around the map).
pub const CONNECTOR_MAX_SIZE: u32 = 7;

/// TEMPORARY, for spotting connectors while they are being tuned: their open
/// tiles get a purple tint in the game view and on the minimap.
pub const SHOW_CONNECTORS: bool = true;
/// The tint of [`SHOW_CONNECTORS`] (RGBA, drawn over the background).
pub const CONNECTOR_TINT: [f32; 4] = [0.55, 0.15, 0.75, 0.35];

/// A connector joins at least two rooms that are at least this many doors
/// apart on the map (its other doors may lead to neighbours of those, so 3-
/// and 4-way connectors happen). It has one door into each room it joins. That loop has one room more
/// than this, plus the connector (2: not next-door neighbours, so at least 4
/// rooms, like filling the hole in the corner of an L of three rooms).
pub const CONNECTOR_MIN_ROOM_DISTANCE: usize = 2;

/// A door of a room on the map that doesn't lead anywhere yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeDoor {
    /// World tile position.
    pub pos: (i32, i32),
    /// The way it faces, out of its room (a `Right` door is on the right wall).
    pub dir: DoorDir,
    /// The index of its room on the map.
    pub room: usize,
}

impl FreeDoor {
    /// The tile next to the door, outside its room: the first tile of a
    /// connector's path.
    pub fn outside(&self) -> (i32, i32) {
        let (dx, dy) = step(self.dir);
        (self.pos.0 + dx, self.pos.1 + dy)
    }
}

fn step(dir: DoorDir) -> (i32, i32) {
    match dir {
        DoorDir::Left => (-1, 0),
        DoorDir::Right => (1, 0),
        DoorDir::Up => (0, -1),
        DoorDir::Down => (0, 1),
    }
}

/// A window `(x, y, w, h)` in world tiles.
pub type Window = (i32, i32, u32, u32);

/// Whether `door` is on an edge of `window` (not a corner) and faces into it,
/// so a connector in the window can use it.
pub fn door_on_edge(window: Window, door: &FreeDoor) -> bool {
    let (x, y, w, h) = window;
    let (right, bottom) = (x + w as i32 - 1, y + h as i32 - 1);
    let (dx, dy) = door.pos;
    let inside_x = x < dx && dx < right;
    let inside_y = y < dy && dy < bottom;
    match door.dir {
        DoorDir::Right => dx == x && inside_y,
        DoorDir::Left => dx == right && inside_y,
        DoorDir::Down => dy == y && inside_x,
        DoorDir::Up => dy == bottom && inside_x,
    }
}

/// Every window that has `door` on an edge facing into it, smallest first.
pub fn windows_for(door: &FreeDoor) -> Vec<Window> {
    let mut windows = Vec::new();
    let (dx, dy) = door.pos;
    for w in CONNECTOR_MIN_SIZE..=CONNECTOR_MAX_SIZE {
        for h in CONNECTOR_MIN_SIZE..=CONNECTOR_MAX_SIZE {
            let (wi, hi) = (w as i32, h as i32);
            match door.dir {
                DoorDir::Right | DoorDir::Left => {
                    let x = if door.dir == DoorDir::Right {
                        dx
                    } else {
                        dx - (wi - 1)
                    };
                    for y in dy - (hi - 2)..=dy - 1 {
                        windows.push((x, y, w, h));
                    }
                }
                DoorDir::Down | DoorDir::Up => {
                    let y = if door.dir == DoorDir::Down {
                        dy
                    } else {
                        dy - (hi - 1)
                    };
                    for x in dx - (wi - 2)..=dx - 1 {
                        windows.push((x, y, w, h));
                    }
                }
            }
        }
    }
    windows
}

/// The path tiles (world positions, no duplicates, in a fixed order) of a
/// connector joining `doors`: each door tile, the tile outside it, and from
/// there a line with at most one bend to a hub. From a side door the line
/// goes sideways first, from a floor or ceiling door up or down first, so it
/// leaves the door straight.
///
/// The hub is below the highest door's outside tile, on the row of the
/// lowest one. So the low part of the path is a floor to walk on, and the
/// vertical part (which gets a ladder) is at the highest door, the one that
/// is hard to reach; it doesn't matter which side that door is on (mirrored
/// doors give a mirrored connector). With several doors equally high, the
/// middle one of them (the median x).
pub fn connector_path(doors: &[FreeDoor]) -> Vec<(i32, i32)> {
    let outsides: Vec<(i32, i32)> = doors.iter().map(FreeDoor::outside).collect();
    let top = outsides.iter().map(|p| p.1).min().unwrap();
    let bottom = outsides.iter().map(|p| p.1).max().unwrap();
    let mut top_xs: Vec<i32> = outsides
        .iter()
        .filter(|p| p.1 == top)
        .map(|p| p.0)
        .collect();
    top_xs.sort_unstable();
    let hub = (top_xs[top_xs.len() / 2], bottom);

    let mut path = Vec::new();
    let mut add = |p: (i32, i32)| {
        if !path.contains(&p) {
            path.push(p);
        }
    };
    for (door, &start) in doors.iter().zip(&outsides) {
        add(door.pos);
        let sideways_first = matches!(door.dir, DoorDir::Left | DoorDir::Right);
        let corner = if sideways_first {
            (hub.0, start.1)
        } else {
            (start.0, hub.1)
        };
        for (from, to) in [(start, corner), (corner, hub)] {
            let (sx, sy) = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
            let mut p = from;
            add(p);
            while p != to {
                p = (p.0 + sx, p.1 + sy);
                add(p);
            }
        }
    }
    path
}

/// The eight tiles around `(x, y)`.
fn around((x, y): (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1)
        .flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
        .filter(move |&p| p != (x, y))
}

/// How many tiles a connector's path widens by towards its inside (see
/// [`grow`]): 2 makes a 1 tile corridor up to 3 wide.
pub const CONNECTOR_WIDEN: i32 = 2;

/// The path tiles that aren't doors.
fn inner_path(path: &[(i32, i32)], doors: &[FreeDoor]) -> Vec<(i32, i32)> {
    path.iter()
        .copied()
        .filter(|p| !doors.iter().any(|door| door.pos == *p))
        .collect()
}

/// The connector's open tiles: `path` widened towards its inside, the middle
/// (average position) of its tiles that aren't doors. A tile in a horizontal
/// stretch of the path widens up or down towards the middle, one in a
/// vertical stretch left or right, by up to [`CONNECTOR_WIDEN`] tiles,
/// stopping at the first tile `can_open` doesn't allow (it and the wall
/// around it must fit on the map). So an L fills its inner corner and a U
/// between its arms; a straight path stays thin. In a fixed order.
pub fn grow(
    path: &[(i32, i32)],
    doors: &[FreeDoor],
    can_open: impl Fn((i32, i32)) -> bool,
) -> Vec<(i32, i32)> {
    let inner = inner_path(path, doors);
    let n = inner.len() as f32;
    let middle_x = inner.iter().map(|p| p.0 as f32).sum::<f32>() / n;
    let middle_y = inner.iter().map(|p| p.1 as f32).sum::<f32>() / n;
    let towards = |from: i32, to: f32| match to - from as f32 {
        d if d >= 0.5 => 1,
        d if d <= -0.5 => -1,
        _ => 0,
    };
    let mut open = path.to_vec();
    for &(x, y) in &inner {
        let horizontal = path.contains(&(x - 1, y)) || path.contains(&(x + 1, y));
        let vertical = path.contains(&(x, y - 1)) || path.contains(&(x, y + 1));
        let mut ways = Vec::new();
        if horizontal {
            ways.push((0, towards(y, middle_y)));
        }
        if vertical {
            ways.push((towards(x, middle_x), 0));
        }
        for (dx, dy) in ways.into_iter().filter(|&w| w != (0, 0)) {
            for k in 1..=CONNECTOR_WIDEN {
                let tile = (x + k * dx, y + k * dy);
                if open.contains(&tile) {
                    continue;
                }
                if !can_open(tile) {
                    break;
                }
                open.push(tile);
            }
        }
    }
    open
}

/// Builds the connector room for `doors` with its thin path
/// ([`connector_path`]) as the open area. See [`build_connector_from`].
pub fn build_connector(doors: &[FreeDoor]) -> Room {
    let path = connector_path(doors);
    build_connector_from(&path, &path, doors)
}

/// Builds the connector room for `doors` with `open` as its empty tiles
/// (including the door tiles): stone on every tile around them (diagonals
/// too), except around the door tiles, whose neighbours belong to the rooms
/// of `doors`; `NotPartOfRoom` elsewhere in its bounding box. Its doors face
/// back into those rooms. Ladders: from the top of each vertical stretch of
/// `path` (its tiles that aren't doors), and from below each door in its
/// ceiling, down to the bottom of the open area (not onto a door), so the
/// player can climb up to a side door above (a C shape) or to a ceiling door
/// (and jump through, like a ladder up to a door in a hand-made room).
pub fn build_connector_from(path: &[(i32, i32)], open: &[(i32, i32)], doors: &[FreeDoor]) -> Room {
    let is_door = |p: (i32, i32)| doors.iter().any(|door| door.pos == p);
    let mut walls = Vec::new();
    for &p in open.iter().filter(|&&p| !is_door(p)) {
        for n in around(p) {
            if !open.contains(&n) && !walls.contains(&n) {
                walls.push(n);
            }
        }
    }

    let tiles = open.iter().chain(&walls);
    let min_x = tiles.clone().map(|p| p.0).min().unwrap();
    let min_y = tiles.clone().map(|p| p.1).min().unwrap();
    let max_x = tiles.clone().map(|p| p.0).max().unwrap();
    let max_y = tiles.map(|p| p.1).max().unwrap();
    let mut room = Room::new_empty(
        min_x,
        min_y,
        (max_x - min_x + 1) as u32,
        (max_y - min_y + 1) as u32,
        BaseTile::NotPartOfRoom,
        OverlayTile::None,
    );
    let rel = |(x, y): (i32, i32)| ((x - min_x) as u32, (y - min_y) as u32);
    for &p in open {
        let (rx, ry) = rel(p);
        room.set_base_absolute(rx, ry, BaseTile::Empty);
    }
    for &p in &walls {
        let (rx, ry) = rel(p);
        room.set_base_absolute(rx, ry, BaseTile::Stone);
    }
    for door in doors {
        room.set_door(door.pos.0, door.pos.1, door.dir.opposite());
    }
    // Ladder tops: below a ceiling door (a `Down` door of the room above),
    // and the top of each vertical stretch of the path.
    let inner = inner_path(path, doors);
    let mut tops: Vec<(i32, i32)> = doors
        .iter()
        .filter(|door| door.dir == DoorDir::Down)
        .map(FreeDoor::outside)
        .collect();
    for &(x, y) in &inner {
        if inner.contains(&(x, y + 1)) && !inner.contains(&(x, y - 1)) && !tops.contains(&(x, y)) {
            tops.push((x, y));
        }
    }
    for mut p in tops {
        while open.contains(&p) && !is_door(p) {
            let (rx, ry) = rel(p);
            room.set_overlay_absolute(rx, ry, OverlayTile::Ladder);
            p.1 += 1;
        }
    }
    room.connector = true;
    room.update_overlays_cache();
    room
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::common::MapLike;

    fn door(x: i32, y: i32, dir: DoorDir, room: usize) -> FreeDoor {
        FreeDoor {
            pos: (x, y),
            dir,
            room,
        }
    }

    /// The connector's tiles as ASCII, like `Room::from_ascii` (doors as `D`).
    fn ascii(room: &Room) -> Vec<String> {
        let (x0, y0) = room.get_pos();
        (0..room.h as i32)
            .map(|y| {
                (0..room.w as i32)
                    .map(|x| {
                        let (x, y) = (x0 + x, y0 + y);
                        let is_door = room
                            .get_doors()
                            .iter()
                            .any(|d| room.rel_to_abs((d.x, d.y)) == (x, y));
                        match room.get_at(x, y) {
                            _ if is_door => 'D',
                            (_, OverlayTile::Ladder) => 'H',
                            (BaseTile::Empty, _) => '.',
                            (BaseTile::NotPartOfRoom, _) => ' ',
                            _ => '#',
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_door_is_on_the_edge_it_faces_into_but_not_on_a_corner() {
        let window = (0, 0, 5, 5);
        assert!(door_on_edge(window, &door(0, 2, DoorDir::Right, 0)));
        assert!(!door_on_edge(window, &door(0, 2, DoorDir::Left, 0)));
        assert!(!door_on_edge(window, &door(0, 0, DoorDir::Right, 0)));
        assert!(!door_on_edge(window, &door(0, 4, DoorDir::Right, 0)));
        assert!(door_on_edge(window, &door(4, 1, DoorDir::Left, 0)));
        assert!(door_on_edge(window, &door(3, 0, DoorDir::Down, 0)));
        assert!(door_on_edge(window, &door(1, 4, DoorDir::Up, 0)));
        assert!(!door_on_edge(window, &door(2, 2, DoorDir::Up, 0)));
    }

    #[test]
    fn every_window_of_a_door_has_it_on_an_edge() {
        for dir in [DoorDir::Left, DoorDir::Right, DoorDir::Up, DoorDir::Down] {
            let d = door(10, 20, dir, 0);
            let windows = windows_for(&d);
            assert!(!windows.is_empty());
            for window in windows {
                assert!(door_on_edge(window, &d), "{dir:?} {window:?}");
            }
        }
    }

    #[test]
    fn an_l_connector_joins_a_side_door_and_a_floor_door() {
        // A room's right door at (0, 2) and, below and to the right, a
        // room's up door at (3, 5): the hole in the corner of an L of rooms.
        let doors = [door(0, 2, DoorDir::Right, 0), door(3, 5, DoorDir::Up, 1)];
        let room = build_connector(&doors);
        assert_eq!(
            ascii(&room),
            [
                "###  ", //
                "DH#  ", //
                "#H###", //
                "#H..#", //
                "###D#",
            ]
        );
        assert_eq!(room.get_pos(), (0, 1));
        let dirs: Vec<DoorDir> = room.get_doors().iter().map(|d| d.dir).collect();
        assert_eq!(dirs, vec![DoorDir::Left, DoorDir::Down]);
    }

    #[test]
    fn a_straight_connector_joins_facing_doors() {
        let doors = [door(0, 2, DoorDir::Right, 0), door(4, 2, DoorDir::Left, 1)];
        let room = build_connector(&doors);
        assert_eq!(ascii(&room), ["#####", "D...D", "#####"]);
    }

    #[test]
    fn a_t_connector_joins_three_doors() {
        let doors = [
            door(0, 2, DoorDir::Right, 0),
            door(6, 2, DoorDir::Left, 1),
            door(3, 0, DoorDir::Down, 2),
        ];
        let room = build_connector(&doors);
        assert_eq!(ascii(&room), ["  #D#  ", "###H###", "D..H..D", "#######"]);
    }

    /// The connector for `doors`, widened (with room for it everywhere).
    fn widened(doors: &[FreeDoor]) -> Vec<String> {
        let path = connector_path(doors);
        let open = grow(&path, doors, |_| true);
        ascii(&build_connector_from(&path, &open, doors))
    }

    #[test]
    fn an_l_connector_climbs_at_its_high_door_and_walks_along_the_bottom() {
        // A side door high on the left, a floor door low on the right: the
        // ladder is next to the side door, the floor runs along the bottom,
        // and it widens into the inside of the L (up and right of the corner).
        let doors = [door(0, 1, DoorDir::Right, 0), door(6, 7, DoorDir::Up, 1)];
        assert_eq!(
            widened(&doors),
            [
                "#####   ", //
                "DH..#   ", //
                "#H..#   ", //
                "#H..####", //
                "#H.....#", //
                "#H.....#", //
                "#H.....#", //
                "######D#",
            ]
        );
    }

    #[test]
    fn mirrored_doors_give_a_mirrored_connector() {
        let mirror = |rows: Vec<String>| -> Vec<String> {
            rows.iter().map(|row| row.chars().rev().collect()).collect()
        };
        let cases = [
            // A high side door and a floor door.
            vec![door(0, 1, DoorDir::Right, 0), door(6, 7, DoorDir::Up, 1)],
            // A ceiling door and a low side door.
            vec![door(1, 0, DoorDir::Down, 0), door(6, 5, DoorDir::Left, 1)],
            // Two side doors at different heights, facing each other.
            vec![door(0, 1, DoorDir::Right, 0), door(6, 5, DoorDir::Left, 1)],
        ];
        for doors in cases {
            let mirrored: Vec<FreeDoor> = doors
                .iter()
                .map(|d| {
                    let dir = match d.dir {
                        DoorDir::Left => DoorDir::Right,
                        DoorDir::Right => DoorDir::Left,
                        dir => dir,
                    };
                    door(-d.pos.0, d.pos.1, dir, d.room)
                })
                .collect();
            assert_eq!(widened(&mirrored), mirror(widened(&doors)), "{doors:?}");
        }
    }

    #[test]
    fn a_c_connector_gets_a_ladder_up_to_its_upper_side_door() {
        let doors = [door(4, 1, DoorDir::Left, 0), door(4, 5, DoorDir::Left, 1)];
        let path = connector_path(&doors);
        let open = grow(&path, &doors, |_| true);
        let room = build_connector_from(&path, &open, &doors);
        assert_eq!(
            ascii(&room),
            ["###", "#HD", "#H#", "#H#", "#H#", "#HD", "###"]
        );
    }

    #[test]
    fn a_straight_connector_stays_thin() {
        let doors = [door(0, 2, DoorDir::Right, 0), door(6, 2, DoorDir::Left, 1)];
        let path = connector_path(&doors);
        assert_eq!(grow(&path, &doors, |_| true), path);
    }
}
