//! What the game and the editor draw, on top of the map tiles.

use super::Renderer;
use crate::camera::Camera;
use crate::state::GameState;
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::snake::path_counts;
use crate::state::game_state::{Editor, Game, Layer};
use crate::state::map_like::{DoorDir, MapLike, ObjectTemplateType};

/// What the HUD shows, besides the player's health bar and the minimap.
#[derive(Default)]
pub struct Hud {
    pub coins: Option<CoinCounter>,
    /// The current floor of the run.
    pub floor: Option<u32>,
    /// Ticks since the game ended (the game over screen fades in), or `None`.
    pub ticks_since_game_over: Option<u32>,
    /// Ticks since the player was hurt (the heart counter pops).
    pub ticks_since_hurt: Option<u32>,
    /// The run's seed, shown on the game over screen.
    pub seed: Option<u64>,
    /// Changing floors: how dark the screen is (0 to 1) and the floor being
    /// entered.
    pub floor_fade: Option<(f32, u32)>,
}

pub struct CoinCounter {
    pub coins: u32,
    /// Ticks since the last coin was collected (`None` if none has been yet);
    /// the counter pops for a few ticks after each one.
    pub ticks_since_coin: Option<u32>,
}

pub trait DrawableGameState: GameState {
    /// World sprites drawn after the tiles and before the player
    /// (doors, items, enemies).
    fn draw_world(&self, out: &mut DrawList);
    /// World sprites drawn after the player (enemy health bars).
    fn draw_world_top(&self, out: &mut DrawList);
    /// Which tiles the dark overlay covers this frame, or `None` for no overlay.
    fn dark_tiles(&self) -> Option<Box<dyn Fn(i32, i32) -> bool + '_>>;
    fn update_and_draw_minimap(&mut self, renderer: &mut Renderer, camera: &Camera, draw_big: bool);
    fn hud(&self) -> Hud {
        Hud::default()
    }
}

impl DrawableGameState for Game {
    fn hud(&self) -> Hud {
        Hud {
            coins: Some(CoinCounter {
                coins: self.coins,
                ticks_since_coin: self.ticks_since_coin(),
            }),
            floor: Some(self.floor),
            ticks_since_game_over: self.ticks_since_game_over(),
            ticks_since_hurt: self.player.ticks_since_hurt,
            seed: Some(self.seed),
            floor_fade: self.floor_fade(),
        }
    }

    fn draw_world(&self, out: &mut DrawList) {
        for door in &self.map.doors {
            let (x, y) = door.sprite_pos();
            out.sprite(Sprite::new("door", door.get_atlas_index(), x, y, 1.0, 1.0));
        }
        for item in &self.items {
            item.draw(out);
        }
        self.particles.draw(out, true);
        for enemy in &self.enemies {
            let start = out.len();
            enemy.draw(out);
            if enemy.feedback().flash_ticks > 0 && enemy.flashes_whole_body() {
                out.flash_since(start, 1.0);
            }
        }
        self.particles.draw(out, false);
    }

    fn draw_world_top(&self, out: &mut DrawList) {
        for enemy in &self.enemies {
            for (bb, ratio) in enemy.health_bars() {
                out.health_bar_above(&bb, ratio);
            }
        }
    }

    fn dark_tiles(&self) -> Option<Box<dyn Fn(i32, i32) -> bool + '_>> {
        let (cur_room, prev_room, ratio, door_pos) = self.get_rooms_for_display();

        if ratio == 1.0 || ratio == 0.0 {
            // Everything outside the current room is dark, its deep walls too.
            return Some(Box::new(move |x, y| {
                !cur_room.is_some_and(|(_, parts)| parts.shows(x, y))
            }));
        }

        let (Some((room1, parts1)), Some((room2, parts2))) = (cur_room, prev_room) else {
            return None;
        };
        // Room transition: the dark spreads from the door over the previous
        // room and lifts from the new one.
        Some(Box::new(move |x, y| {
            let dist_to_door =
                ((x - door_pos.0) * (x - door_pos.0) + (y - door_pos.1) * (y - door_pos.1)).isqrt();
            let room_max_dist = room1.h.max(room1.w);
            let distance_ratio = dist_to_door as f32 / room_max_dist as f32;

            if room1.get_relative(x, y).is_some() {
                if (1.0 - distance_ratio) < ratio {
                    return true;
                }
                if parts1.shows(x, y) {
                    return false;
                }
            }
            if room2.get_relative(x, y).is_some() {
                if distance_ratio / 2.0 + 0.5 > ratio {
                    return true;
                }
                if parts2.shows(x, y) {
                    return false;
                }
            }
            true
        }))
    }

    fn update_and_draw_minimap(
        &mut self,
        renderer: &mut Renderer,
        camera: &Camera,
        draw_big: bool,
    ) {
        if let Some((minimap, input)) = self.minimap_parts() {
            minimap.update_and_draw_minimap(renderer, camera, &input, draw_big)
        }
    }
}

/// How visible the base room's doors and objects are while a variant is edited.
const EDITOR_BASE_ALPHA: f32 = 0.4;
/// The dark drawn over the tiles a variant doesn't change.
const EDITOR_BASE_DIM: [f32; 4] = [0.0, 0.0, 0.0, 0.45];
/// The dot on editor doors that have a layer (added when connected).
const EDITOR_DOOR_LAYER_DOT: [f32; 4] = [1.0, 0.8, 0.2, 1.0];

/// Games the editor plays to show where a snake goes.
const SNAKE_PATH_RUNS: u64 = 20;
const SNAKE_PATH_COLOR: [f32; 4] = [0.95, 0.75, 0.3, 1.0];

/// Where a snake placed at `(x, y)` goes: a line between tile centers, wider
/// (1 to 4 px) where it goes more often.
/// `steps`: tiles each game goes.
fn draw_snake_path(out: &mut DrawList, map: &dyn MapLike, x: f32, y: f32, steps: usize) {
    let counts = path_counts(map, x, y, SNAKE_PATH_RUNS, steps);
    let max = counts.values().copied().max().unwrap_or(1) as f32;
    for (&(a, b), &count) in &counts {
        let w = (1.0 + 3.0 * count as f32 / max) / 16.0;
        let (x0, y0) = (a.0 as f32 + 0.5 - w / 2.0, a.1 as f32 + 0.5 - w / 2.0);
        let (dx, dy) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
        out.rect(x0, y0, w + dx, w + dy, SNAKE_PATH_COLOR);
    }
}

/// The editor's arrow sprite for a room-to-room door.
fn editor_door_sprite(dir: DoorDir, x: i32, y: i32) -> Sprite {
    let frame = match dir {
        DoorDir::Up => 3,
        DoorDir::Right => 4,
        DoorDir::Down => 5,
        DoorDir::Left => 6,
    };
    Sprite::new("tiles", frame, x as f32, y as f32, 1.0, 1.0)
}

impl DrawableGameState for Editor {
    fn draw_world(&self, out: &mut DrawList) {
        let variant = self.current_layer();
        // With a variant or door layer: the tiles are the resolved room; the
        // ones the layer doesn't change (the base) are dimmed
        if let Some(variant) = variant {
            let (x, y, w, h) = self.map().get_bounds();
            for ty in y..y + h as i32 {
                for tx in x..x + w as i32 {
                    if !variant.is_painted(tx, ty) {
                        out.rect(tx as f32, ty as f32, 1.0, 1.0, EDITOR_BASE_DIM);
                    }
                }
            }
        }
        let base_alpha = if variant.is_some() {
            EDITOR_BASE_ALPHA
        } else {
            1.0
        };

        // Doors: faded while a layer is edited, except the door whose layer
        // it is; a dot on the doors that have a layer
        let room_pos = self.room.get_pos();
        for (index, door) in self.room.get_doors().iter().enumerate() {
            let x = room_pos.0 + door.x as i32;
            let y = room_pos.1 + door.y as i32;
            let selected = self.layer() == Some(Layer::Door(index));
            let mut sprite = editor_door_sprite(door.dir, x, y);
            if !selected {
                sprite.alpha = base_alpha;
            }
            out.sprite(sprite);
            if !door.layer.is_empty() {
                let (x, y) = (x as f32 + 0.375, y as f32 + 0.375);
                out.rect(x, y, 0.25, 0.25, EDITOR_DOOR_LAYER_DOT);
            }
        }

        let snake_templates = self
            .room
            .object_templates
            .iter()
            .chain(variant.iter().flat_map(|v| &v.object_templates))
            .filter(|t| t.object_type() == ObjectTemplateType::Snake);
        for template in snake_templates {
            let bb = template.get_bb();
            draw_snake_path(out, self.map(), bb.x, bb.y, self.snake_path_steps);
        }

        // Placed enemies and items: see-through if they may not appear, white
        // while blinking (the one with an open menu); the base's faded while
        // a variant is edited, the variant's on top
        let blinking = self.blinking_object();
        let base_objects = self.room.object_templates.iter().map(|t| (t, false));
        let variant_objects = variant
            .iter()
            .flat_map(|variant| &variant.object_templates)
            .map(|t| (t, true));
        let mut index = (0, 0);
        for (template, in_variant) in base_objects.chain(variant_objects) {
            let i = if in_variant {
                &mut index.1
            } else {
                &mut index.0
            };
            let mut sprite = template.sprite();
            if template.chance < 1.0 {
                sprite.alpha = 0.5;
            }
            if !in_variant {
                sprite.alpha *= base_alpha;
            }
            if blinking.is_some_and(|menu| menu.index == *i && menu.in_variant == in_variant) {
                sprite.flash = 1.0;
            }
            *i += 1;
            out.sprite(sprite);
        }
    }

    fn draw_world_top(&self, _out: &mut DrawList) {}

    fn dark_tiles(&self) -> Option<Box<dyn Fn(i32, i32) -> bool + '_>> {
        None
    }

    fn update_and_draw_minimap(
        &mut self,
        _renderer: &mut Renderer,
        _camera: &Camera,
        _draw_big: bool,
    ) {
    }
}
