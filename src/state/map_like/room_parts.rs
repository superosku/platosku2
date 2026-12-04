//! The inside of a room as the player sees it. Rooms often have walls thicker
//! than one tile so that door layers can open a passage through them; the
//! minimap and the dark overlay show the room up to the inner face of such a
//! wall, not its outer edge.

use super::common::{BaseTile, MapLike};
use super::room::Room;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoomPart {
    /// Not a tile of the room.
    Outside,
    /// Outer wall that doesn't touch the inside: hidden on the minimap and
    /// dark even in the current room.
    DeepWall,
    /// Outer wall touching the inside (diagonals included).
    Border,
    /// Open space, and solid tiles not joined to the outer wall (an inner
    /// wall or a floating block).
    Inside,
}

/// [`RoomPart`] of every tile of a room, in the map's tile coordinates.
///
/// The outer wall is every solid tile joined (side by side, not diagonally)
/// through solid tiles to the room's outer edge. A ledge or pillar standing on
/// the outer wall can't be told apart from a thicker wall, so it counts as wall.
#[derive(Clone, Debug)]
pub struct RoomParts {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parts: Vec<RoomPart>,
}

impl RoomParts {
    pub fn of(room: &Room) -> RoomParts {
        let (x, y) = room.get_pos();
        let (w, h) = (room.w as i32, room.h as i32);
        let index = |rx: i32, ry: i32| (rx + ry * w) as usize;
        let base = |rx: i32, ry: i32| room.get_at(x + rx, y + ry).0;
        let solid =
            |rx: i32, ry: i32| !matches!(base(rx, ry), BaseTile::Empty | BaseTile::NotPartOfRoom);

        let mut parts = vec![RoomPart::Inside; (w * h) as usize];
        let mut stack = Vec::new();
        for ry in 0..h {
            for rx in 0..w {
                if base(rx, ry) == BaseTile::NotPartOfRoom {
                    parts[index(rx, ry)] = RoomPart::Outside;
                } else if solid(rx, ry) && room.is_room_border(x + rx, y + ry) {
                    parts[index(rx, ry)] = RoomPart::DeepWall;
                    stack.push((rx, ry));
                }
            }
        }
        while let Some((rx, ry)) = stack.pop() {
            for (nx, ny) in [(rx - 1, ry), (rx + 1, ry), (rx, ry - 1), (rx, ry + 1)] {
                if (0..w).contains(&nx)
                    && (0..h).contains(&ny)
                    && solid(nx, ny)
                    && parts[index(nx, ny)] == RoomPart::Inside
                {
                    parts[index(nx, ny)] = RoomPart::DeepWall;
                    stack.push((nx, ny));
                }
            }
        }

        let inside = |parts: &[RoomPart], rx: i32, ry: i32| {
            (0..w).contains(&rx) && (0..h).contains(&ry) && parts[index(rx, ry)] == RoomPart::Inside
        };
        let mut borders = Vec::new();
        for ry in 0..h {
            for rx in 0..w {
                if parts[index(rx, ry)] == RoomPart::DeepWall
                    && (-1..=1).any(|dy| (-1..=1).any(|dx| inside(&parts, rx + dx, ry + dy)))
                {
                    borders.push(index(rx, ry));
                }
            }
        }
        for i in borders {
            parts[i] = RoomPart::Border;
        }
        RoomParts { x, y, w, h, parts }
    }

    /// The part at map tile `(x, y)`; `Outside` beyond the room's grid.
    pub fn at(&self, x: i32, y: i32) -> RoomPart {
        let (rx, ry) = (x - self.x, y - self.y);
        if (0..self.w).contains(&rx) && (0..self.h).contains(&ry) {
            self.parts[(rx + ry * self.w) as usize]
        } else {
            RoomPart::Outside
        }
    }

    /// Whether the tile is shown as part of the room: its inside and border.
    pub fn shows(&self, x: i32, y: i32) -> bool {
        matches!(self.at(x, y), RoomPart::Border | RoomPart::Inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One character per tile: `.` outside, `d` deep wall, `b` border,
    /// `i` inside.
    fn parts_of(rows: &[&str]) -> Vec<String> {
        let room = Room::from_ascii(5, 7, rows);
        let parts = RoomParts::of(&room);
        (0..rows.len() as i32)
            .map(|y| {
                (0..rows[0].len() as i32)
                    .map(|x| match parts.at(5 + x, 7 + y) {
                        RoomPart::Outside => '.',
                        RoomPart::DeepWall => 'd',
                        RoomPart::Border => 'b',
                        RoomPart::Inside => 'i',
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_thin_wall_is_all_border() {
        assert_eq!(
            parts_of(&["####", "#..#", "####"]),
            ["bbbb", "biib", "bbbb"]
        );
    }

    #[test]
    fn a_thick_wall_shows_only_its_inner_face() {
        assert_eq!(
            parts_of(&[
                "#######", "###..##", "#.....#", "##...##", "#######", "#######"
            ]),
            [
                "ddbbbbd", "bbbiibb", "biiiiib", "bbiiibb", "dbbbbbd", "ddddddd"
            ]
        );
    }

    #[test]
    fn inner_walls_not_joined_to_the_outer_wall_are_inside() {
        // The free-standing block is inside; the one standing in the corner
        // is part of the wall.
        assert_eq!(
            parts_of(&["######", "#....#", "#.W..#", "#...W#", "######"]),
            ["bbbbbb", "biiiib", "biiiib", "biiibb", "bbbbbd"]
        );
    }

    #[test]
    fn tiles_outside_the_room_are_outside() {
        assert_eq!(
            parts_of(&["   ###", "####.#", "#....#", "######"]),
            ["...bbb", "bbbbib", "biiiib", "bbbbbb"]
        );
        let parts = RoomParts::of(&Room::from_ascii(5, 7, &["###", "#.#", "###"]));
        assert_eq!(parts.at(4, 7), RoomPart::Outside);
        assert_eq!(parts.at(5, 10), RoomPart::Outside);
    }
}
