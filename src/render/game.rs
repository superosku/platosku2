//! What the game and the editor draw, on top of the map tiles.

use super::Renderer;
use crate::camera::Camera;
use crate::state::BaseTile;
use crate::state::GameState;
use crate::state::draw::{DrawList, Sprite};
use crate::state::game_state::{Editor, Game, Layer};
use crate::state::map_like::DoorDir;
use crate::state::map_like::connector::{CONNECTOR_TINT, SHOW_CONNECTORS};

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
        }
    }

    fn draw_world(&self, out: &mut DrawList) {
        if SHOW_CONNECTORS {
            for room in self.map.rooms.iter().filter(|room| room.connector) {
                let (x0, y0) = room.get_pos();
                for y in 0..room.h {
                    for x in 0..room.w {
                        if room.get_absolute(x, y).0 == BaseTile::Empty {
                            let (x, y) = ((x0 + x as i32) as f32, (y0 + y as i32) as f32);
                            out.rect(x, y, 1.0, 1.0, CONNECTOR_TINT);
                        }
                    }
                }
            }
        }
        for door in &self.map.doors {
            let (x, y) = door.sprite_pos();
            out.sprite(Sprite::new("door", door.get_atlas_index(), x, y, 1.0, 1.0));
        }
        for item in &self.items {
            item.draw(out);
        }
        for enemy in &self.enemies {
            let start = out.len();
            enemy.draw(out);
            if enemy.feedback().flash_ticks > 0 {
                out.flash_since(start, 1.0);
            }
        }
        self.particles.draw(out);
    }

    fn draw_world_top(&self, out: &mut DrawList) {
        for enemy in &self.enemies {
            let health = enemy.get_health().ratio();
            if health < 1.0 && enemy.should_render_health_bar() && !enemy.should_remove() {
                out.health_bar_above(enemy.bb(), health);
            }
        }
    }

    fn dark_tiles(&self) -> Option<Box<dyn Fn(i32, i32) -> bool + '_>> {
        let (cur_room, prev_room, ratio, door_pos) = self.get_rooms_for_display();

        if ratio == 1.0 || ratio == 0.0 {
            // Everything outside the current room is dark.
            return Some(Box::new(move |x, y| {
                !matches!(
                    cur_room.and_then(|room| room.get_relative(x, y)),
                    Some((base, _)) if base != BaseTile::NotPartOfRoom
                )
            }));
        }

        let (Some(room1), Some(room2)) = (cur_room, prev_room) else {
            return None;
        };
        // Room transition: the dark spreads from the door over the previous
        // room and lifts from the new one.
        Some(Box::new(move |x, y| {
            let dist_to_door =
                ((x - door_pos.0) * (x - door_pos.0) + (y - door_pos.1) * (y - door_pos.1)).isqrt();
            let room_max_dist = room1.h.max(room1.w);
            let distance_ratio = dist_to_door as f32 / room_max_dist as f32;

            if let Some((base, _overlay)) = room1.get_relative(x, y) {
                if (1.0 - distance_ratio) < ratio {
                    return true;
                }
                if base != BaseTile::NotPartOfRoom {
                    return false;
                }
            }
            if let Some((base, _overlay)) = room2.get_relative(x, y) {
                if distance_ratio / 2.0 + 0.5 > ratio {
                    return true;
                }
                if base != BaseTile::NotPartOfRoom {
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
