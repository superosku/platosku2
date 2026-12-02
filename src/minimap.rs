use crate::camera::Camera;
use crate::render::{Renderer, UvRect};
use crate::state::item::{Item, ItemType};
use crate::state::map_like::connector::{CONNECTOR_TINT, SHOW_CONNECTORS};
use crate::state::map_like::{BaseTile, GameMap, MapLike};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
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

/// What one map tile looks like on the minimap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapCell {
    /// Outside every room, or in a room that hasn't been visited.
    Hidden,
    /// A tile of a room's border. Stone unless `wood`.
    Wall { wood: bool },
    /// Inside a room (whatever is there) or a door in its border; `current`
    /// is true in the room the player is in.
    Open { current: bool, overlay: OpenOverlay },
}

/// What is drawn on top of open space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOverlay {
    None,
    /// A door between rooms (an opening in the border). `goes_up_down` for
    /// a door in a floor or ceiling.
    Door {
        goes_up_down: bool,
    },
}

/// A direction on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    Left,
    Right,
    Up,
    Down,
}

impl Heading {
    /// The tile offset one step in this direction.
    fn offset(self) -> (i32, i32) {
        match self {
            Heading::Left => (-1, 0),
            Heading::Right => (1, 0),
            Heading::Up => (0, -1),
            Heading::Down => (0, 1),
        }
    }
}

/// A door from a visited room into one that hasn't been visited yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnexploredDoor {
    /// The door tile.
    pub x: i32,
    pub y: i32,
    /// From the door into the unvisited room.
    pub heading: Heading,
}

/// Every door with a visited room on one side and an unvisited one on the
/// other, in the map's door order. A door with no room behind it (a room
/// played from the editor) has nothing to explore.
pub fn unexplored_doors(map: &GameMap, visited_rooms: &HashSet<usize>) -> Vec<UnexploredDoor> {
    let is_visited = |x, y| {
        map.get_room_at_i(x, y)
            .is_some_and(|(index, _)| visited_rooms.contains(&index))
    };
    let is_unvisited = |x, y| {
        map.get_room_at_i(x, y)
            .is_some_and(|(index, _)| !visited_rooms.contains(&index))
    };
    map.doors
        .iter()
        .filter_map(|door| {
            let headings = if door.goes_up_down {
                [Heading::Up, Heading::Down]
            } else {
                [Heading::Left, Heading::Right]
            };
            let heading = headings.into_iter().find(|heading| {
                let (dx, dy) = heading.offset();
                is_unvisited(door.x + dx, door.y + dy) && is_visited(door.x - dx, door.y - dy)
            })?;
            Some(UnexploredDoor {
                x: door.x,
                y: door.y,
                heading,
            })
        })
        .collect()
}

/// Something in a room, shown as an icon in the room's center on the big map.
/// The order is the order the icons are drawn in, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoomIcon {
    Exit,
    Coin,
    Crate,
}

impl RoomIcon {
    /// Frame of the `minimap_icons` sprite.
    fn frame(self) -> u32 {
        match self {
            RoomIcon::Coin => 0,
            RoomIcon::Crate => 1,
            RoomIcon::Exit => 2,
        }
    }
}

/// The icons of every visited room that has something to show, in room order,
/// one icon per kind: the exit door, and coins and crates lying in the room
/// (an item belongs to the room its center is in; the carried item isn't in
/// `items`).
pub fn room_icons(
    map: &GameMap,
    items: &[Item],
    visited_rooms: &HashSet<usize>,
) -> Vec<(usize, Vec<RoomIcon>)> {
    let mut icons: Vec<Vec<RoomIcon>> = vec![Vec::new(); map.rooms.len()];
    if let Some((x, y)) = map.exit_pos()
        && let Some(index) = map.room_indices_at_i(x, y).next()
    {
        icons[index].push(RoomIcon::Exit);
    }
    for item in items {
        let icon = match item.item_type() {
            ItemType::Coin => RoomIcon::Coin,
            ItemType::Box => RoomIcon::Crate,
            _ => continue,
        };
        let bb = item.bb();
        let (cx, cy) = (bb.x + bb.w * 0.5, bb.y + bb.h * 0.5);
        if let Some(index) = map
            .room_indices_at_i(cx.floor() as i32, cy.floor() as i32)
            .next()
        {
            icons[index].push(icon);
        }
    }
    icons
        .into_iter()
        .enumerate()
        .filter(|(index, icons)| visited_rooms.contains(index) && !icons.is_empty())
        .map(|(index, mut icons)| {
            icons.sort();
            icons.dedup();
            (index, icons)
        })
        .collect()
}

impl MinimapCell {
    fn is_open(self) -> bool {
        matches!(self, MinimapCell::Open { .. })
    }
}

/// Classifies tile `(tx, ty)` for the minimap. Only visited rooms are shown,
/// and only their borders and doors: the inside of a room is plain open space
/// (no inner walls, ladders, platforms or spikes).
/// A wall tile shared by neighbouring rooms shows when any of them is visited,
/// and counts as the current room's when it is one of them.
pub fn minimap_cell(
    map: &GameMap,
    tx: i32,
    ty: i32,
    visited_rooms: &HashSet<usize>,
    current_room_index: usize,
) -> MinimapCell {
    let mut visited_here = map
        .room_indices_at_i(tx, ty)
        .filter(|index| visited_rooms.contains(index))
        .peekable();
    if visited_here.peek().is_none() {
        return MinimapCell::Hidden;
    }
    let visited_here: Vec<usize> = visited_here.collect();
    let current = visited_here.contains(&current_room_index);
    let open = |overlay| MinimapCell::Open { current, overlay };
    if let Some(door) = map.doors.iter().find(|door| door.x == tx && door.y == ty) {
        return open(OpenOverlay::Door {
            goes_up_down: door.goes_up_down,
        });
    }
    let on_border = visited_here
        .iter()
        .any(|&index| map.rooms[index].is_room_border(tx, ty));
    if !on_border {
        return open(OpenOverlay::None);
    }
    match map.get_at(tx, ty).0 {
        BaseTile::Wood => MinimapCell::Wall { wood: true },
        _ => MinimapCell::Wall { wood: false },
    }
}

/// Minimap pixels per map tile.
pub const CELL: usize = 4;

/// The minimap tileset (`assets/minimap_tiles.png`, source `minimap_tiles.aseprite`),
/// 4x4 px cells. Row 0 is stone and row 1 wood: fill, then top, bottom, left and
/// right edge overlays. Row 2: empty (other room), empty (current room), then
/// ladder, platform and start door overlays, and the unexplored door highlight.
/// Rows 3-5, columns 0-2: the "unexplored" patch drawn behind such a door
/// (currently unused). Cell (5, 3): the door arrow, pointing right (mirrored
/// or rotated for the other headings). Cell (3, 4): the spikes overlay. Cell
/// (4, 3): a door between rooms in a side wall (transposed for a floor or
/// ceiling). Row 2's ladder, platform and start door, and the spikes, are
/// unused since the minimap shows only room borders.
struct Tileset {
    image: image::RgbaImage,
}

impl Tileset {
    fn get() -> &'static Tileset {
        static TILESET: OnceLock<Tileset> = OnceLock::new();
        TILESET.get_or_init(|| Tileset {
            image: image::load_from_memory(include_bytes!("../assets/minimap_tiles.png"))
                .expect("decoding minimap_tiles.png")
                .to_rgba8(),
        })
    }

    /// Draws tileset cell `(col, row)` at cell `(cx, cy)` of `pixels` (`width`
    /// cells wide). Transparent tileset pixels keep what is already there.
    fn paint(&self, pixels: &mut [u8], width: usize, cx: usize, cy: usize, col: u32, row: u32) {
        self.paint_turned(pixels, width, (cx, cy), (col, row), Heading::Right);
    }

    /// Like `paint`, but turns a cell drawn pointing right to point `heading`:
    /// left mirrors it, up rotates it and down transposes it, so the light side
    /// stays on top for left and right, and on the left for up and down.
    fn paint_turned(
        &self,
        pixels: &mut [u8],
        width: usize,
        (cx, cy): (usize, usize),
        (col, row): (u32, u32),
        heading: Heading,
    ) {
        let cell = CELL as u32;
        let last = CELL - 1;
        for y in 0..CELL {
            for x in 0..CELL {
                let (sx, sy) = match heading {
                    Heading::Right => (x, y),
                    Heading::Left => (last - x, y),
                    Heading::Down => (y, x),
                    Heading::Up => (last - y, x),
                };
                let src = self
                    .image
                    .get_pixel(col * cell + sx as u32, row * cell + sy as u32)
                    .0;
                if src[3] == 0 {
                    continue;
                }
                let i = ((cy * CELL + y) * width * CELL + cx * CELL + x) * 4;
                pixels[i..i + 4].copy_from_slice(&src);
            }
        }
    }
}

/// Renders a grid of cells (`width` x `height`, row by row) into RGBA pixels,
/// `CELL` pixels per cell. Walls get an edge on each side that faces open space.
fn paint_cells(cells: &[MinimapCell], width: usize, height: usize) -> Vec<u8> {
    let tileset = Tileset::get();
    let mut pixels = vec![0u8; width * height * CELL * CELL * 4];
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            MinimapCell::Hidden
        } else {
            cells[y as usize * width + x as usize]
        }
    };
    for cy in 0..height {
        for cx in 0..width {
            let mut paint = |col, row| tileset.paint(&mut pixels, width, cx, cy, col, row);
            match cells[cy * width + cx] {
                MinimapCell::Hidden => {}
                MinimapCell::Wall { wood } => {
                    let row = if wood { 1 } else { 0 };
                    paint(0, row);
                    let (x, y) = (cx as i32, cy as i32);
                    // (dx, dy, tileset column): top, bottom, left, right
                    for (dx, dy, col) in [(0, -1, 1), (0, 1, 2), (-1, 0, 3), (1, 0, 4)] {
                        if at(x + dx, y + dy).is_open() {
                            paint(col, row);
                        }
                    }
                }
                MinimapCell::Open { current, overlay } => {
                    paint(if current { 1 } else { 0 }, 2);
                    if let OpenOverlay::Door { goes_up_down } = overlay {
                        // The door cell is drawn for a door in a side wall;
                        // transposed, it lies in a floor or ceiling.
                        let heading = if goes_up_down {
                            Heading::Down
                        } else {
                            Heading::Right
                        };
                        tileset.paint_turned(&mut pixels, width, (cx, cy), (4, 3), heading);
                    }
                }
            }
        }
    }
    pixels
}

/// TEMPORARY (see [`SHOW_CONNECTORS`]): blends [`CONNECTOR_TINT`] into the
/// painted pixels of the cells marked in `tinted` (one per cell).
fn tint_cells(pixels: &mut [u8], width: usize, tinted: &[bool]) {
    let [r, g, b, a] = CONNECTOR_TINT;
    let row_bytes = width * CELL * 4;
    for i in (0..tinted.len()).filter(|&i| tinted[i]) {
        let (cx, cy) = (i % width, i / width);
        for py in 0..CELL {
            for px in 0..CELL {
                let at = (cy * CELL + py) * row_bytes + (cx * CELL + px) * 4;
                for (channel, tint) in [r, g, b].into_iter().enumerate() {
                    let old = pixels[at + channel] as f32;
                    pixels[at + channel] = (old + (tint * 255.0 - old) * a).round() as u8;
                }
            }
        }
    }
}

/// Renders the markers for `doors` into RGBA pixels the size of the image
/// `paint_cells` makes from `cells`: an arrow in the tile just behind each
/// door, pointing into the unvisited room. Arrows only cover hidden cells.
/// `origin` is the tile at cell (0, 0).
fn paint_markers(
    cells: &[MinimapCell],
    width: usize,
    height: usize,
    origin: (i32, i32),
    doors: &[UnexploredDoor],
) -> Vec<u8> {
    let tileset = Tileset::get();
    let mut pixels = vec![0u8; width * height * CELL * CELL * 4];
    let cell_index = |tx: i32, ty: i32| {
        let (cx, cy) = (tx - origin.0, ty - origin.1);
        (cx >= 0 && cy >= 0 && cx < width as i32 && cy < height as i32)
            .then_some((cx as usize, cy as usize))
    };
    for door in doors {
        let (dx, dy) = door.heading.offset();
        if let Some((cx, cy)) = cell_index(door.x + dx, door.y + dy)
            && cells[cy * width + cx] == MinimapCell::Hidden
        {
            tileset.paint_turned(&mut pixels, width, (cx, cy), (5, 3), door.heading);
        }
    }
    pixels
}

/// What the minimap reads from the game each frame.
#[derive(Clone, Copy)]
pub struct MinimapInput<'a> {
    pub map: &'a GameMap,
    /// The items lying around, for the room icons.
    pub items: &'a [Item],
    pub current_room_index: usize,
    pub visited_rooms: &'a HashSet<usize>,
    /// The game's tick count, for animation.
    pub ticks: u64,
}

/// Ticks for one fade out and back in of the markers on the big map.
const MARKER_PULSE_TICKS: u64 = 60;
/// The markers' lowest opacity while pulsing.
const MARKER_PULSE_MIN_ALPHA: f32 = 0.25;

/// The markers' opacity `ticks` after the big map was opened: fully visible
/// at first, then fading linearly to `MARKER_PULSE_MIN_ALPHA` and back, once
/// every `MARKER_PULSE_TICKS`.
fn marker_pulse(ticks: u64) -> f32 {
    let half = MARKER_PULSE_TICKS / 2;
    let phase = ticks % MARKER_PULSE_TICKS;
    let fade = phase.min(MARKER_PULSE_TICKS - phase) as f32 / half as f32;
    1.0 - (1.0 - MARKER_PULSE_MIN_ALPHA) * fade
}

pub struct Minimap {
    minimap_smooth_center: Option<(f32, f32)>, // Smooth the transition of the centered room
    visited_rooms: HashSet<usize>, // Copy of the game's visited rooms; defines what rooms to show
    previous_room_index: Option<usize>, // Used for defining when to recreate the minimap texture
    location: Option<MinimapLocation>,
    /// The game's tick count at the last draw.
    ticks: u64,
    /// The tick the big map was opened, while it is open. The markers pulse
    /// from then on.
    big_map_opened_at: Option<u64>,
    /// Where the minimap is heading (`location` moves towards it).
    target_location: Option<MinimapLocation>,
    /// The room icons on the big map; empty while it is closed.
    room_icons: Vec<(usize, Vec<RoomIcon>)>,
    /// The tick the room icons started to fade in, while the big map is open.
    room_icons_shown_at: Option<u64>,
}

/// Tiles shown around the visited rooms on the big map, so the markers behind
/// their doors fit.
const BIG_MAP_MARGIN: u32 = 1;
const MINIMAP_LOCATION_LERP: f32 = 0.13;
/// The room icons appear when the opening big map has grown to this fraction
/// of its final size, so they don't show at the in-between sizes while it grows.
const ROOM_ICONS_SHOW_AT_SIZE: f32 = 0.9;
/// How long the room icons take to fade in (10 ticks: a quick fade, 1/6 s).
const ROOM_ICONS_FADE_TICKS: u64 = 10;
/// Width of a `minimap_icons` frame, in minimap pixels.
const ROOM_ICON_SIZE: f32 = 7.0;
/// Gap between the icons of a room, in minimap pixels.
const ROOM_ICON_GAP: f32 = 1.0;
/// Transparent tiles around the map in the minimap image, so clamped UVs show
/// transparent at the edges.
const IMAGE_PAD: i32 = 1;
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
            ticks: 0,
            big_map_opened_at: None,
            target_location: None,
            room_icons: Vec::new(),
            room_icons_shown_at: None,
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
            // The visited rooms, plus a margin for the markers behind their doors.
            let (view_start_x, view_start_y, view_width, view_height) =
                map.get_bounds_for_rooms(&self.visited_rooms);
            let margin = BIG_MAP_MARGIN as i32;
            let (view_start_x, view_start_y) = (view_start_x - margin, view_start_y - margin);
            let (view_width, view_height) = (
                view_width + 2 * BIG_MAP_MARGIN,
                view_height + 2 * BIG_MAP_MARGIN,
            );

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

            // Snap to a whole number of screen pixels per minimap pixel, so the
            // pixel art stays crisp: about 60% of the screen height, rounded up
            // if that still fits in 80% (and unsnapped if even 1:1 doesn't fit).
            let wanted_size = camera.screen_h * 0.6;
            let image_pixels = (max_dim as usize * CELL) as f32;
            let rounded_up = (wanted_size / image_pixels).ceil() * image_pixels;
            let rounded_down = (wanted_size / image_pixels).floor() * image_pixels;
            let size = if rounded_up <= camera.screen_h * 0.8 {
                rounded_up
            } else if rounded_down > 0.0 {
                rounded_down
            } else {
                wanted_size
            };
            MinimapLocation {
                y: ((camera.screen_h - size) * 0.5).round(),
                x: ((camera.screen_w - size) * 0.5).round(),
                size,
                uv_base,
                uv_scale,
            }
        } else {
            let minimap_show_size = 15; // How many tiles to show in each direction
            // Scroll in whole minimap pixels so the pixel art doesn't shimmer.
            let snap = |v: f32| (v * CELL as f32).round() / CELL as f32;
            let smooth_center = (snap(smooth_center.0), snap(smooth_center.1));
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

        self.target_location = Some(desired_location);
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
        input: &MinimapInput,
        draw_big: bool, // Controls if is drawn into the corner of as big one on the center of the screen
    ) {
        let MinimapInput {
            map,
            items,
            current_room_index,
            visited_rooms,
            ticks,
        } = *input;
        self.visited_rooms.clone_from(visited_rooms);
        self.ticks = ticks;
        self.big_map_opened_at = match (draw_big, self.big_map_opened_at) {
            (true, None) => Some(ticks),
            (true, opened) => opened,
            (false, _) => None,
        };

        let smooth_center = self.update_and_get_minimap_smooth_center(map, current_room_index);

        // Redraw texture only when the current room changes
        if self.previous_room_index.is_none()
            || self.previous_room_index.unwrap() != current_room_index
        {
            self.previous_room_index = Some(current_room_index);
            let (pixels, markers, texture_width, texture_height) =
                self.construct_minimap_image(map, current_room_index);
            renderer.set_minimap_image(&pixels, &markers, texture_width, texture_height);
        }

        // The location math works in tiles; the image has CELL pixels per tile.
        let (image_w, image_h) = renderer.minimap_image_size();
        let current_size = (image_w / CELL as u32, image_h / CELL as u32);

        self.update_minimap_size_and_location(
            map,
            camera,
            draw_big,
            smooth_center,
            current_size.0,
            current_size.1,
        );

        self.room_icons = if draw_big {
            room_icons(map, items, visited_rooms)
        } else {
            Vec::new()
        };
        let grown = match (&self.location, &self.target_location) {
            (Some(location), Some(target)) => {
                location.size >= target.size * ROOM_ICONS_SHOW_AT_SIZE
            }
            _ => false,
        };
        self.room_icons_shown_at = match (draw_big, self.room_icons_shown_at) {
            (false, _) => None,
            (true, None) if grown => Some(ticks),
            (true, shown_at) => shown_at,
        };

        self.draw_minimap(renderer);
        self.draw_room_icons(renderer, map);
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

    /// Builds the minimap image and its marker layer (the same size; see
    /// `paint_markers`). Returns `(pixels, markers, width, height)`.
    pub fn construct_minimap_image(
        &mut self,
        map: &GameMap,
        current_room_index: usize,
    ) -> (Vec<u8>, Vec<u8>, u32, u32) {
        // Construct the minimap image
        let (start_x, start_y, map_width, map_height) = map.get_bounds();

        let map_width = map_width.min(1024);
        let map_height = map_height.min(1024);

        const PAD: i32 = IMAGE_PAD;
        let tex_w_pad = map_width + 2 * PAD;
        let tex_h_pad = map_height + 2 * PAD;

        let mut cells = Vec::with_capacity((tex_w_pad * tex_h_pad) as usize);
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
                cells.push(cell);
            }
        }
        let (width, height) = (tex_w_pad as usize, tex_h_pad as usize);
        let mut pixels = paint_cells(&cells, width, height);
        if SHOW_CONNECTORS {
            // The open cells of connector rooms (not their doors).
            let tinted: Vec<bool> = cells
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let (tx, ty) = (
                        (i % width) as i32 - PAD + start_x,
                        (i / width) as i32 - PAD + start_y,
                    );
                    matches!(
                        cell,
                        MinimapCell::Open {
                            overlay: OpenOverlay::None,
                            ..
                        }
                    ) && map
                        .get_room_at_i(tx, ty)
                        .is_some_and(|(_, room)| room.connector)
                })
                .collect();
            tint_cells(&mut pixels, width, &tinted);
        }
        let doors = unexplored_doors(map, &self.visited_rooms);
        let origin = (start_x - PAD, start_y - PAD);
        let markers = paint_markers(&cells, width, height, origin, &doors);

        let cell = CELL as u32;
        (
            pixels,
            markers,
            tex_w_pad as u32 * cell,
            tex_h_pad as u32 * cell,
        )
    }

    pub fn draw_minimap(&self, renderer: &mut Renderer) {
        if let Some(location) = &self.location {
            let uv = UvRect {
                u0: location.uv_base[0],
                v0: location.uv_base[1],
                u1: location.uv_base[0] + location.uv_scale[0],
                v1: location.uv_base[1] + location.uv_scale[1],
            };
            // A dark panel with a stone-colored frame, so the map stands out from the game.
            const FRAME: f32 = 2.0;
            let rgb = |r: u8, g: u8, b: u8, a: f32| {
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
            };
            let (x, y, size) = (location.x, location.y, location.size);
            renderer.draw_hud_rect(
                x - FRAME,
                y - FRAME,
                size + 2.0 * FRAME,
                size + 2.0 * FRAME,
                rgb(74, 84, 98, 1.0),
            );
            renderer.draw_hud_rect(x, y, size, size, rgb(21, 22, 23, 0.92));
            let markers_alpha = match self.big_map_opened_at {
                Some(opened_at) => marker_pulse(self.ticks.saturating_sub(opened_at)),
                None => 1.0,
            };
            renderer.draw_minimap_image(x, y, size, size, uv, markers_alpha);
        }
    }

    /// Draws the room icons over the big map, centered on their rooms, one
    /// minimap pixel per icon pixel at the map's final size. They follow the
    /// map while it settles and fade in over `ROOM_ICONS_FADE_TICKS`.
    fn draw_room_icons(&self, renderer: &mut Renderer, map: &GameMap) {
        let (Some(shown_at), Some(location), Some(target)) = (
            self.room_icons_shown_at,
            &self.location,
            &self.target_location,
        ) else {
            return;
        };
        let fade = self.ticks.saturating_sub(shown_at) as f32 / ROOM_ICONS_FADE_TICKS as f32;
        let color = [1.0, 1.0, 1.0, fade.min(1.0)];
        let (image_w, image_h) = renderer.minimap_image_size();
        let (image_w, image_h) = (image_w as f32, image_h as f32);
        let (start_x, start_y, _, _) = map.get_bounds();
        let origin = ((start_x - IMAGE_PAD) as f32, (start_y - IMAGE_PAD) as f32);
        // Tile coordinates to the screen, via the image's UVs.
        let to_screen = |tx: f32, ty: f32| {
            let u = (tx - origin.0) * CELL as f32 / image_w;
            let v = (ty - origin.1) * CELL as f32 / image_h;
            (
                location.x + (u - location.uv_base[0]) / location.uv_scale[0] * location.size,
                location.y + (v - location.uv_base[1]) / location.uv_scale[1] * location.size,
            )
        };
        // Screen pixels per minimap pixel once the map has settled (a whole
        // number, see `update_minimap_size_and_location`).
        let scale = target.size / (target.uv_scale[0] * image_w);
        for (index, icons) in &self.room_icons {
            let room = &map.rooms[*index];
            let (x, y) = room.get_pos();
            let (cx, cy) = to_screen(
                x as f32 + room.w as f32 * 0.5,
                y as f32 + room.h as f32 * 0.5,
            );
            let n = icons.len() as f32;
            let width = (n * ROOM_ICON_SIZE + (n - 1.0) * ROOM_ICON_GAP) * scale;
            let left = (cx - width * 0.5).round();
            let top = (cy - ROOM_ICON_SIZE * scale * 0.5).round();
            for (k, icon) in icons.iter().enumerate() {
                let step = (ROOM_ICON_SIZE + ROOM_ICON_GAP) * scale;
                let x = left + k as f32 * step;
                renderer.draw_hud_sprite("minimap_icons", icon.frame(), x, top, scale, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;
    use crate::state::update_ctx::GameRng;
    use rand::SeedableRng;

    fn map() -> GameMap {
        GameMap::from_single_room(Room::from_ascii(
            10,
            20,
            &[
                "#######", //
                "#..H.A#", //
                "#..HWL#", //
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
    fn a_visited_room_shows_only_its_border() {
        let map = map();
        let stone = MinimapCell::Wall { wood: false };
        let inside = MinimapCell::Open {
            current: true,
            overlay: OpenOverlay::None,
        };
        assert_eq!(cell_at(&map, 0, 0, &[0]), stone);
        assert_eq!(cell_at(&map, 6, 4, &[0]), stone);
        assert_eq!(cell_at(&map, 3, 0, &[0]), stone);
        // Everything inside is plain open space: empty, an inner wood wall,
        // a ladder, a platform, the start door, spikes, ladder spikes.
        for (x, y) in [(1, 1), (4, 2), (3, 1), (3, 3), (1, 3), (5, 1), (5, 2)] {
            assert_eq!(cell_at(&map, x, y, &[0]), inside, "({x}, {y})");
        }
    }

    #[test]
    fn border_tiles_keep_their_material() {
        let map = GameMap::from_single_room(Room::from_ascii(0, 0, &["#WW", "#.W", "###"]));
        let visited: HashSet<usize> = [0].into_iter().collect();
        assert_eq!(
            minimap_cell(&map, 1, 0, &visited, 0),
            MinimapCell::Wall { wood: true }
        );
        assert_eq!(
            minimap_cell(&map, 0, 1, &visited, 0),
            MinimapCell::Wall { wood: false }
        );
    }

    #[test]
    fn doors_between_rooms_know_their_direction() {
        let map = three_rooms();
        let visited: HashSet<usize> = [0].into_iter().collect();
        let door = |goes_up_down| MinimapCell::Open {
            current: true,
            overlay: OpenOverlay::Door { goes_up_down },
        };
        // The right door is at (4, 1), the floor door at (2, 2).
        assert_eq!(minimap_cell(&map, 4, 1, &visited, 0), door(false));
        assert_eq!(minimap_cell(&map, 2, 2, &visited, 0), door(true));
    }

    #[test]
    fn other_rooms_are_not_current() {
        let map = map();
        let visited: HashSet<usize> = [0].into_iter().collect();
        assert_eq!(
            minimap_cell(&map, 11, 21, &visited, 1),
            MinimapCell::Open {
                current: false,
                overlay: OpenOverlay::None
            }
        );
    }

    /// RGBA of pixel `(x, y)` in an image `width` cells wide.
    fn pixel(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * width * CELL + x) * 4;
        pixels[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn walls_get_edges_only_towards_open_space() {
        let stone = MinimapCell::Wall { wood: false };
        let empty = MinimapCell::Open {
            current: false,
            overlay: OpenOverlay::None,
        };
        // A stone column: open space above it, hidden below it.
        let cells = [empty, stone, MinimapCell::Hidden];
        let pixels = paint_cells(&cells, 1, 3);
        assert_eq!(pixels.len(), CELL * 3 * CELL * 4);

        let grass = [20, 160, 46, 255];
        let light_stone = [139, 147, 175, 255];
        // Top row of the wall is grass, because open space is above it.
        assert_eq!(pixel(&pixels, 1, 0, CELL), grass);
        // No bottom or side edges: below is hidden, the sides are outside.
        let bottom_row = 2 * CELL - 1;
        assert!((0..CELL).all(|x| pixel(&pixels, 1, x, bottom_row) != light_stone));
        assert_ne!(pixel(&pixels, 1, 0, CELL + 2), light_stone);
        // Hidden stays transparent.
        assert_eq!(pixel(&pixels, 1, 0, 2 * CELL)[3], 0);
    }

    /// Room 0 (start) has a door on its right and one in its floor. Room 1 is
    /// attached on the right, room 2 below.
    fn three_rooms() -> GameMap {
        let start = Room::from_ascii(0, 0, &["#####", "#S..>", "##v##"]);
        let right = Room::from_ascii(0, 0, &["###", "<.#", "###"]);
        let below = Room::from_ascii(0, 0, &["#^#", "#.#", "###"]);
        let mut rng = GameRng::seed_from_u64(1);
        let map = GameMap::new_random(&[start, right, below], &mut rng, 3);
        assert_eq!(map.rooms.len(), 3);
        map
    }

    /// The unexplored doors as `(x, y, heading)`, sorted by position.
    fn doors(map: &GameMap, visited: &[usize]) -> Vec<(i32, i32, Heading)> {
        let visited: HashSet<usize> = visited.iter().copied().collect();
        let mut doors: Vec<_> = unexplored_doors(map, &visited)
            .into_iter()
            .map(|d| (d.x, d.y, d.heading))
            .collect();
        doors.sort_by_key(|&(x, y, _)| (y, x));
        doors
    }

    #[test]
    fn a_door_that_leads_nowhere_gets_no_marker() {
        // A room played from the editor with its right door open: nothing
        // is behind it, so there's nothing to explore (an arrow there would
        // be outside the image and smear across the screen)
        let room = Room::from_ascii(0, 0, &["#####", "#S..>", "#####"]);
        let map = GameMap::from_single_room_with_open_doors(room, &[0]);
        assert_eq!(map.doors.len(), 1);
        assert_eq!(doors(&map, &[0]), vec![]);
    }

    #[test]
    fn shared_walls_show_when_either_room_is_visited() {
        // Rooms share their border tiles. A shared tile belongs to every room
        // that has it, so it shows when any of them is visited.
        let map = three_rooms();
        let right = map.get_room_at_i(5, 1).unwrap().0;
        let below = map.get_room_at_i(2, 3).unwrap().0;
        let stone = MinimapCell::Wall { wood: false };
        let cell = |x, y, visited: &[usize], current| {
            let visited: HashSet<usize> = visited.iter().copied().collect();
            minimap_cell(&map, x, y, &visited, current)
        };
        let side_door = |current| MinimapCell::Open {
            current,
            overlay: OpenOverlay::Door {
                goes_up_down: false,
            },
        };
        let floor_door = MinimapCell::Open {
            current: true,
            overlay: OpenOverlay::Door { goes_up_down: true },
        };
        // The wall between the start room and the right room, with its door.
        assert_eq!(cell(4, 0, &[right], right), stone);
        assert_eq!(cell(4, 2, &[right], right), stone);
        assert_eq!(cell(4, 1, &[right], right), side_door(true));
        // The floor between the start room and the room below, with its door.
        assert_eq!(cell(1, 2, &[below], below), stone);
        assert_eq!(cell(3, 2, &[below], below), stone);
        assert_eq!(cell(2, 2, &[below], below), floor_door);
        // A shared door is part of the current room from either side.
        assert_eq!(cell(4, 1, &[0, right], right), side_door(true));
        assert_eq!(cell(4, 1, &[0, right], 0), side_door(true));
        assert_eq!(cell(4, 1, &[0, right], below), side_door(false));
        // Still hidden when neither room is visited.
        assert_eq!(cell(4, 0, &[below], below), MinimapCell::Hidden);
    }

    fn icons(map: &GameMap, items: &[Item], visited: &[usize]) -> Vec<(usize, Vec<RoomIcon>)> {
        let visited: HashSet<usize> = visited.iter().copied().collect();
        room_icons(map, items, &visited)
    }

    #[test]
    fn room_icons_show_coins_and_crates_once_per_kind() {
        let map = three_rooms();
        let right = map.get_room_at_i(5, 1).unwrap().0;
        let items = [
            Item::new(2.5, 1.5, ItemType::Coin),
            Item::new(3.5, 1.5, ItemType::Coin),
            Item::new(1.5, 1.5, ItemType::Box),
            Item::new(1.5, 1.5, ItemType::SmallStone),
            Item::new(1.5, 1.5, ItemType::LargeStone),
            Item::new(5.5, 1.5, ItemType::Coin),
        ];
        assert_eq!(
            icons(&map, &items, &[0, right]),
            vec![
                (0, vec![RoomIcon::Coin, RoomIcon::Crate]),
                (right, vec![RoomIcon::Coin])
            ]
        );
        // Only stones: nothing to show.
        assert_eq!(icons(&map, &items[3..5], &[0]), vec![]);
        assert_eq!(icons(&map, &[], &[0, right]), vec![]);
    }

    #[test]
    fn room_icons_only_show_in_visited_rooms() {
        let map = three_rooms();
        let right = map.get_room_at_i(5, 1).unwrap().0;
        let items = [
            Item::new(2.5, 1.5, ItemType::Coin),
            Item::new(5.5, 1.5, ItemType::Box),
        ];
        assert_eq!(icons(&map, &items, &[0]), vec![(0, vec![RoomIcon::Coin])]);
        assert_eq!(
            icons(&map, &items, &[right]),
            vec![(right, vec![RoomIcon::Crate])]
        );
        assert_eq!(icons(&map, &items, &[]), vec![]);
    }

    #[test]
    fn the_exit_room_gets_the_exit_icon_first() {
        let start = Room::from_ascii(0, 0, &["#####", "#S..>", "#####"]);
        let exit = Room::from_ascii(0, 0, &["###", "<E#", "###"]);
        let mut rng = GameRng::seed_from_u64(1);
        let map = GameMap::new_random(&[start, exit], &mut rng, 2);
        assert_eq!(map.rooms.len(), 2);
        let exit_room = map.get_room_at_i(5, 1).unwrap().0;
        let coin = [Item::new(5.5, 1.5, ItemType::Coin)];
        assert_eq!(icons(&map, &coin, &[0]), vec![]);
        assert_eq!(
            icons(&map, &coin, &[0, exit_room]),
            vec![(exit_room, vec![RoomIcon::Exit, RoomIcon::Coin])]
        );
    }

    #[test]
    fn unexplored_doors_lead_from_visited_rooms_to_unvisited_ones() {
        let map = three_rooms();
        // The right door is at (4, 1), the floor door at (2, 2).
        assert_eq!(
            doors(&map, &[0]),
            vec![(4, 1, Heading::Right), (2, 2, Heading::Down)]
        );
        let right = map.get_room_at_i(5, 1).unwrap().0;
        let below = map.get_room_at_i(2, 3).unwrap().0;
        assert_eq!(doors(&map, &[0, right]), vec![(2, 2, Heading::Down)]);
        assert_eq!(doors(&map, &[0, right, below]), vec![]);
        // From a visited side room, the way leads back into the unvisited start.
        assert_eq!(doors(&map, &[right]), vec![(4, 1, Heading::Left)]);
        assert_eq!(doors(&map, &[below]), vec![(2, 2, Heading::Up)]);
        assert_eq!(doors(&map, &[]), vec![]);
    }

    /// True if any pixel of cell `(cx, cy)` is not transparent.
    fn cell_painted(pixels: &[u8], width: usize, cx: usize, cy: usize) -> bool {
        (0..CELL)
            .any(|y| (0..CELL).any(|x| pixel(pixels, width, cx * CELL + x, cy * CELL + y)[3] > 0))
    }

    #[test]
    fn arrows_are_drawn_behind_doors_only_over_hidden_cells() {
        // 3x3 cells. A door at (0, 1) leads right, one at (1, 0) leads down
        // into visited space at (1, 1).
        let empty = MinimapCell::Open {
            current: false,
            overlay: OpenOverlay::None,
        };
        let mut cells = vec![MinimapCell::Hidden; 3 * 3];
        cells[3 + 2] = empty;
        let right = UnexploredDoor {
            x: 10,
            y: 21,
            heading: Heading::Right,
        };
        let markers = paint_markers(&cells, 3, 3, (10, 20), &[right]);
        assert!(cell_painted(&markers, 3, 1, 1));
        for (cx, cy) in [
            (0, 0),
            (1, 0),
            (2, 0),
            (0, 1),
            (2, 1),
            (0, 2),
            (1, 2),
            (2, 2),
        ] {
            assert!(!cell_painted(&markers, 3, cx, cy), "cell ({cx}, {cy})");
        }

        let into_visited = UnexploredDoor {
            x: 12,
            y: 20,
            heading: Heading::Down,
        };
        let markers = paint_markers(&cells, 3, 3, (10, 20), &[into_visited]);
        assert!(!cell_painted(&markers, 3, 2, 1));
    }

    #[test]
    fn arrows_are_turned_towards_their_heading() {
        let red = [0xac, 0x32, 0x32, 255];
        let dark_red = [0x87, 0x27, 0x35, 255];
        let paint = |heading: Heading| {
            // The door is next to the middle of a 3x3 grid, so the arrow
            // lands in cell (1, 1).
            let (x, y) = heading.offset();
            let door = UnexploredDoor {
                x: 1 - x,
                y: 1 - y,
                heading,
            };
            paint_markers(&[MinimapCell::Hidden; 9], 3, 3, (0, 0), &[door])
        };
        // Pixel `(x, y)` of the arrow cell.
        let at = |pixels: &[u8], x: usize, y: usize| pixel(pixels, 3, CELL + x, CELL + y);
        // The tip is at the far end, with a barb one pixel behind it.
        let right = paint(Heading::Right);
        assert_eq!(at(&right, 3, 1), red);
        assert_eq!(at(&right, 3, 0)[3], 0);
        assert_eq!(at(&right, 2, 0), red);
        let left = paint(Heading::Left);
        assert_eq!(at(&left, 0, 1), red);
        assert_eq!(at(&left, 1, 0), red);
        let down = paint(Heading::Down);
        assert_eq!(at(&down, 1, 3), red);
        assert_eq!(at(&down, 2, 3), dark_red);
        assert_eq!(at(&down, 0, 3)[3], 0);
        let up = paint(Heading::Up);
        assert_eq!(at(&up, 1, 0), red);
        assert_eq!(at(&up, 2, 0), dark_red);
        assert_eq!(at(&up, 0, 1), red);
    }

    #[test]
    fn the_minimap_image_has_arrows_only_behind_unexplored_doors() {
        let map = three_rooms();
        let mut minimap = Minimap::new();
        minimap.visited_rooms = [0].into_iter().collect();
        let (pixels, markers, w, h) = minimap.construct_minimap_image(&map, 0);
        assert_eq!(pixels.len(), markers.len());
        let width = w as usize / CELL;
        assert_eq!(markers.len(), width * h as usize * CELL * 4);
        let (start_x, start_y, _, _) = map.get_bounds();
        let cell_of = |tx: i32, ty: i32| ((tx - start_x + 1) as usize, (ty - start_y + 1) as usize);
        // Behind the right door (4, 1) and the floor door (2, 2).
        for (tx, ty) in [(5, 1), (2, 3)] {
            let (cx, cy) = cell_of(tx, ty);
            assert!(cell_painted(&markers, width, cx, cy), "tile ({tx}, {ty})");
        }
        // The doors themselves and the visited start room: no markers.
        for (tx, ty) in [(4, 1), (2, 2), (2, 1)] {
            let (cx, cy) = cell_of(tx, ty);
            assert!(!cell_painted(&markers, width, cx, cy), "tile ({tx}, {ty})");
        }
    }

    #[test]
    fn markers_pulse_from_full_to_faint_and_back() {
        assert_eq!(marker_pulse(0), 1.0);
        assert_eq!(marker_pulse(15), 1.0 - (1.0 - MARKER_PULSE_MIN_ALPHA) * 0.5);
        assert_eq!(marker_pulse(30), MARKER_PULSE_MIN_ALPHA);
        assert_eq!(marker_pulse(45), marker_pulse(15));
        assert_eq!(marker_pulse(60), 1.0);
        assert_eq!(marker_pulse(75), marker_pulse(15));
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
