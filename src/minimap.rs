use crate::camera::Camera;
use crate::render::{Renderer, UvRect};
use crate::state::map_like::{BaseTile, GameMap, MapLike, OverlayTile};
use std::collections::HashSet;

struct MinimapLocation {
    // top left in pixels
    x: f32,
    y: f32,
    // h and w in pixels
    size: f32,
    // What to show from the map
    uv_base: [f32; 4],
    uv_scale: [f32; 4],
}

fn minimap_location_mix(
    first: &MinimapLocation,
    second: &MinimapLocation,
    mix: f32,
) -> MinimapLocation {
    MinimapLocation {
        x: (first.x * mix + second.x * (1.0 - mix)),
        y: (first.y * mix + second.y * (1.0 - mix)),
        size: (first.size * mix + second.size * (1.0 - mix)),
        uv_base: [
            first.uv_base[0] * mix + second.uv_base[0] * (1.0 - mix),
            first.uv_base[1] * mix + second.uv_base[1] * (1.0 - mix),
            first.uv_base[2] * mix + second.uv_base[2] * (1.0 - mix),
            first.uv_base[3] * mix + second.uv_base[3] * (1.0 - mix),
        ],
        uv_scale: [
            first.uv_scale[0] * mix + second.uv_scale[0] * (1.0 - mix),
            first.uv_scale[1] * mix + second.uv_scale[1] * (1.0 - mix),
            first.uv_scale[2] * mix + second.uv_scale[2] * (1.0 - mix),
            first.uv_scale[3] * mix + second.uv_scale[3] * (1.0 - mix),
        ],
    }
}

/// What one map tile looks like on the minimap (one pixel per tile).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapCell {
    /// Outside every room, or in a room that hasn't been visited.
    Hidden,
    /// The outermost ring of a visited room.
    Border,
    /// A door between rooms (an opening in the border).
    Door,
    /// A solid tile inside a room.
    Wall,
    /// Open space; `current` is true in the room the player is in.
    Empty {
        current: bool,
    },
    Ladder,
    Platform,
    StartDoor,
}

/// Classifies tile `(tx, ty)` for the minimap. Only visited rooms are shown.
pub fn minimap_cell(
    map: &GameMap,
    tx: i32,
    ty: i32,
    visited_rooms: &HashSet<usize>,
    current_room_index: usize,
) -> MinimapCell {
    let Some((index, _room)) = map.get_room_at_i(tx, ty) else {
        return MinimapCell::Hidden;
    };
    if !visited_rooms.contains(&index) {
        return MinimapCell::Hidden;
    }
    if map.is_door_at_i(tx, ty) {
        return MinimapCell::Door;
    }
    if map.is_room_border_for_some_room(tx, ty, visited_rooms) {
        return MinimapCell::Border;
    }
    let (base, overlay) = map.get_at(tx, ty);
    match overlay {
        OverlayTile::Ladder | OverlayTile::LadderPlatform => return MinimapCell::Ladder,
        OverlayTile::Platform => return MinimapCell::Platform,
        OverlayTile::StartDoor => return MinimapCell::StartDoor,
        OverlayTile::None => {}
    }
    match base {
        BaseTile::Empty => MinimapCell::Empty {
            current: index == current_room_index,
        },
        _ => MinimapCell::Wall,
    }
}

/// RGBA colour of a minimap cell.
pub fn cell_color(cell: MinimapCell) -> [u8; 4] {
    match cell {
        MinimapCell::Hidden => [0, 0, 0, 0],
        MinimapCell::Border => [255, 255, 255, 255],
        MinimapCell::Door => [200, 200, 205, 255],
        MinimapCell::Wall => [92, 100, 122, 255],
        MinimapCell::Empty { current: true } => [173, 216, 230, 255],
        MinimapCell::Empty { current: false } => [200, 200, 205, 255],
        MinimapCell::Ladder => [150, 98, 58, 255],
        MinimapCell::Platform => [196, 146, 92, 255],
        MinimapCell::StartDoor => [240, 200, 60, 255],
    }
}

pub struct Minimap {
    minimap_smooth_center: Option<(f32, f32)>, // Smooth the transition of the centered room
    visited_rooms: HashSet<usize>, // Copy of the game's visited rooms; defines what rooms to show
    previous_room_index: Option<usize>, // Used for defining when to recreate the minimap texture
    location: Option<MinimapLocation>,
}

const MINIMAP_LOCATION_LERP: f32 = 0.13;
const MINIMAP_CENTER_LERP: f32 = 0.13;

impl Minimap {
    pub fn new() -> Minimap {
        let visited_rooms = HashSet::new();
        // for i in 0..100 {
        //     visited_rooms.insert(i);
        // }
        Minimap {
            minimap_smooth_center: None,
            visited_rooms,
            previous_room_index: None,
            location: None,
        }
    }

    fn update_minimap_size_and_location(
        &mut self,
        map: &GameMap,
        camera: &Camera,
        draw_big: bool,
        smooth_center: (f32, f32),
        texture_width: u32,
        texture_height: u32,
    ) {
        let (start_x, start_y, _map_width, _map_height) = map.get_bounds();
        let desired_location = if draw_big {
            let (view_start_x, view_start_y, view_width, view_height) =
                map.get_bounds_for_rooms(&self.visited_rooms);

            // Scale the map so that the currently visible part fits the screen
            let max_dim = view_width.max(view_height);
            let scale_x = max_dim as f32 / texture_width as f32;
            let scale_y = max_dim as f32 / texture_height as f32;

            // Make the map start at the currently visible parts top left
            let base_view_x = (view_start_x - start_x + 1) as f32 / texture_width as f32;
            let base_view_y = (view_start_y - start_y + 1) as f32 / texture_height as f32;

            // Offset a bit so that the visible map area is at the center of the screen
            let base_offset_x = (view_width as f32 / texture_width as f32 - scale_x) * 0.5;
            let base_offset_y = (view_height as f32 / texture_height as f32 - scale_y) * 0.5;

            let uv_base = [
                base_view_x + base_offset_x,
                base_view_y + base_offset_y,
                0.0,
                0.0,
            ];
            let uv_scale = [scale_x, scale_y, 0.0, 0.0];

            let size = camera.screen_h * 0.6;
            MinimapLocation {
                y: (camera.screen_h - size) * 0.5,
                x: (camera.screen_w - size) * 0.5,
                size,
                uv_base,
                uv_scale,
            }
        } else {
            let minimap_show_size = 15; // How many tiles to show in each direction
            let uv_base = [
                (smooth_center.0 - start_x as f32 - minimap_show_size as f32)
                    / texture_width as f32,
                (smooth_center.1 - start_y as f32 - minimap_show_size as f32)
                    / texture_height as f32,
                0.0,
                0.0,
            ];
            let uv_scale = [
                minimap_show_size as f32 * 2.0 / texture_width as f32,
                minimap_show_size as f32 * 2.0 / texture_height as f32,
                0.0,
                0.0,
            ];

            let size = camera.screen_h * 0.2;
            MinimapLocation {
                y: 40.0,
                x: camera.screen_w - size - 20.0,
                size,
                uv_base,
                uv_scale,
            }
        };

        self.location = Some(if let Some(location) = &self.location {
            minimap_location_mix(location, &desired_location, 1.0 - MINIMAP_LOCATION_LERP)
        } else {
            desired_location
        })
    }

    pub fn update_and_draw_minimap(
        &mut self,
        renderer: &mut Renderer,
        camera: &Camera,
        map: &GameMap,
        current_room_index: usize,
        visited_rooms: &HashSet<usize>,
        draw_big: bool, // Controls if is drawn into the corner of as big one on the center of the screen
    ) {
        self.visited_rooms.clone_from(visited_rooms);

        let smooth_center = self.update_and_get_minimap_smooth_center(map, current_room_index);

        // Redraw texture only when the current room changes
        if self.previous_room_index.is_none()
            || self.previous_room_index.unwrap() != current_room_index
        {
            self.previous_room_index = Some(current_room_index);
            let (pixels, texture_width, texture_height) =
                self.construct_minimap_image(map, current_room_index);
            renderer.set_minimap_image(&pixels, texture_width, texture_height);
        }

        let current_size = renderer.minimap_image_size();

        self.update_minimap_size_and_location(
            map,
            camera,
            draw_big,
            smooth_center,
            current_size.0,
            current_size.1,
        );

        self.draw_minimap(renderer);
    }

    pub fn update_and_get_minimap_smooth_center(
        &mut self,
        map: &GameMap,
        current_room_index: usize,
    ) -> (f32, f32) {
        // Smoothing the current room center
        let room = &map.rooms[current_room_index];
        let (x, y) = room.get_pos();
        let cx = x as f32 + room.w as f32 / 2.0;
        let cy = y as f32 + room.h as f32 / 2.0;
        let desired_minimap_center = (cx, cy);

        let smooth_center = match self.minimap_smooth_center {
            None => desired_minimap_center,
            Some(sc) => (
                sc.0 + (desired_minimap_center.0 - sc.0) * MINIMAP_CENTER_LERP,
                sc.1 + (desired_minimap_center.1 - sc.1) * MINIMAP_CENTER_LERP,
            ),
        };
        self.minimap_smooth_center = Some(smooth_center);
        smooth_center
    }

    pub fn construct_minimap_image(
        &mut self,
        map: &GameMap,
        current_room_index: usize,
    ) -> (Vec<u8>, u32, u32) {
        // Construct the minimap image
        let (start_x, start_y, map_width, map_height) = map.get_bounds();

        let map_width = map_width.min(1024);
        let map_height = map_height.min(1024);

        // One pixel transparent padding around the map so clamped UVs show transparent at edges
        const PAD: i32 = 1;
        let tex_w_pad = map_width + 2 * PAD;
        let tex_h_pad = map_height + 2 * PAD;

        let mut pixels: Vec<u8> = Vec::with_capacity((tex_w_pad * tex_h_pad * 4) as usize);

        for py_pad in 0..tex_h_pad {
            for px_pad in 0..tex_w_pad {
                let cell = if px_pad < PAD
                    || px_pad >= map_width + PAD
                    || py_pad < PAD
                    || py_pad >= map_height + PAD
                {
                    MinimapCell::Hidden
                } else {
                    let tx = (px_pad - PAD) + start_x;
                    let ty = (py_pad - PAD) + start_y;
                    minimap_cell(map, tx, ty, &self.visited_rooms, current_room_index)
                };
                pixels.extend_from_slice(&cell_color(cell));
            }
        }

        (pixels, tex_w_pad as u32, tex_h_pad as u32)
    }

    pub fn draw_minimap(&self, renderer: &mut Renderer) {
        if let Some(location) = &self.location {
            let uv = UvRect {
                u0: location.uv_base[0],
                v0: location.uv_base[1],
                u1: location.uv_base[0] + location.uv_scale[0],
                v1: location.uv_base[1] + location.uv_scale[1],
            };
            renderer.draw_minimap_image(location.x, location.y, location.size, location.size, uv);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;

    fn map() -> GameMap {
        GameMap::from_single_room(Room::from_ascii(
            10,
            20,
            &[
                "#######", //
                "#..H..#", //
                "#..H#.#", //
                "#S.--.#", //
                "#######",
            ],
        ))
    }

    fn cell_at(map: &GameMap, x: i32, y: i32, visited: &[usize]) -> MinimapCell {
        let visited: HashSet<usize> = visited.iter().copied().collect();
        minimap_cell(map, 10 + x, 20 + y, &visited, 0)
    }

    #[test]
    fn classifies_tiles_of_a_visited_room() {
        let map = map();
        assert_eq!(cell_at(&map, 0, 0, &[0]), MinimapCell::Border);
        assert_eq!(cell_at(&map, 6, 4, &[0]), MinimapCell::Border);
        assert_eq!(
            cell_at(&map, 1, 1, &[0]),
            MinimapCell::Empty { current: true }
        );
        assert_eq!(cell_at(&map, 3, 1, &[0]), MinimapCell::Ladder);
        assert_eq!(cell_at(&map, 4, 2, &[0]), MinimapCell::Wall);
        assert_eq!(cell_at(&map, 3, 3, &[0]), MinimapCell::Platform);
        assert_eq!(cell_at(&map, 1, 3, &[0]), MinimapCell::StartDoor);
    }

    #[test]
    fn other_rooms_are_not_current() {
        let map = map();
        let visited: HashSet<usize> = [0].into_iter().collect();
        assert_eq!(
            minimap_cell(&map, 11, 21, &visited, 1),
            MinimapCell::Empty { current: false }
        );
    }

    #[test]
    fn unvisited_rooms_and_outside_are_hidden() {
        let map = map();
        assert_eq!(cell_at(&map, 1, 1, &[]), MinimapCell::Hidden);
        assert_eq!(cell_at(&map, 0, 0, &[]), MinimapCell::Hidden);
        assert_eq!(cell_at(&map, -1, 0, &[0]), MinimapCell::Hidden);
        assert_eq!(cell_at(&map, 7, 2, &[0]), MinimapCell::Hidden);
    }
}
