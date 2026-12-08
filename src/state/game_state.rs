use super::edit_history::{EditHistory, Snapshot};
use super::map_like::room_parts::RoomParts;
use super::map_like::{
    BaseTile, GameMap, MapLike, ObjectTemplate, ObjectTemplateType, OverlayTile, Room, RoomVariant,
};
use super::snake_layout::{Grid, optimize};

/// A room of the map with its parts.
pub type RoomView<'a> = (&'a Room, &'a RoomParts);
use super::player::{Player, PlayerState, PlayerUpdateResult};
use crate::camera::Camera;
use crate::minimap::{Minimap, MinimapInput};
use crate::sound_handler::{Sound, SoundPlayer};
use crate::state::BoundingBox;
use crate::state::Dir;
use crate::state::common::Pos;
use crate::state::draw::DrawList;
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    EnemyHitResult, EnemyHitType, EnemyUpdateResult, HITSTOP_TICKS, frozen_by_hit, react_to_hit,
};
use crate::state::floor::FloorConfig;
use crate::state::item::{
    ITEM_KNOCK_VY, ITEM_SWING_KNOCK_VX, Item, ItemInteractionResult, ItemType,
};
use crate::state::particles::{Effect, Particles};
use crate::state::spikes::lands_on_spikes;
use crate::state::update_ctx::{GameRng, UpdateCtx};
use rand::{Rng, SeedableRng};
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct InputState {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,

    pub show_map: bool,

    pub swing_pressed: bool,
    pub jump_pressed: bool,
    pub swing_held: bool,
    pub jump_held: bool,
}

pub trait GameState {
    fn update(&mut self, input: &InputState, sound: &dyn SoundPlayer);
    fn update_camera(&mut self, camera: &mut Camera, zoom_show_all: bool);
    fn player(&self) -> &Player;
    fn player_mut(&mut self) -> &mut Player;
    fn map_mut(&mut self) -> &mut dyn MapLike;
    fn map(&self) -> &dyn MapLike;
    /// Whether the run is over (the player has died). `Stage` then restarts
    /// with a new game when jump is pressed.
    fn is_game_over(&self) -> bool {
        false
    }
}

pub struct Editor {
    player: Player,
    pub room: Room,
    rng: GameRng,
    /// The object whose right-click menu is open (it blinks).
    pub object_menu: Option<ObjectMenu>,
    /// Ticks since the editor opened, for the blinking.
    ticks: u32,
    /// The variant or door layer being edited, or `None` for the base.
    layer: Option<Layer>,
    /// With a layer selected: the room with it applied, which the test
    /// player walks in and the tiles are drawn from.
    view: Option<Room>,
    /// Undo and redo (Cmd+Z, Cmd+Shift+Z) of the open room's edits.
    history: EditHistory,
    /// How many tiles ahead the snake path preview looks (0: off).
    pub snake_path_steps: usize,
}

/// What the editor paints into besides the base room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// `room.variants[i]`.
    Variant(usize),
    /// The layer of the room's door `i` (added when the door is connected).
    Door(usize),
}

/// The editor's right-click menu of a placed object.
#[derive(Clone, Copy)]
pub struct ObjectMenu {
    /// Index in the room's `object_templates`, or the selected layer's
    /// with `in_variant`.
    pub index: usize,
    pub in_variant: bool,
    /// Where the menu opens, in screen pixels.
    pub screen_pos: (f32, f32),
}

impl Editor {
    pub fn new() -> Editor {
        let room = Room::new_boxed(0, 0, 5, 5);
        let player = Player::new(2.0, 2.0);

        Editor {
            player,
            history: EditHistory::new(&room, None),
            room,
            rng: GameRng::seed_from_u64(0),
            object_menu: None,
            ticks: 0,
            layer: None,
            view: None,
            snake_path_steps: 500,
        }
    }

    /// Opens `room` for editing: the base selected, the test player in the
    /// room's center, and a new undo history.
    pub fn load_room(&mut self, room: Room) {
        self.room = room;
        self.select_layer(None);
        let (x, y) = self.room.get_center();
        self.player.bb.x = x;
        self.player.bb.y = y;
        self.history = EditHistory::new(&self.room, None);
    }

    /// The object with an open menu, on the ticks it's drawn highlighted.
    pub fn blinking_object(&self) -> Option<ObjectMenu> {
        let menu = self.object_menu?;
        (self.ticks / 10).is_multiple_of(2).then_some(menu)
    }

    /// The selected variant or door layer, or `None` for the base.
    pub fn layer(&self) -> Option<Layer> {
        self.layer
    }

    /// The selected variant (index in `room.variants`), if a variant is selected.
    pub fn variant(&self) -> Option<usize> {
        match self.layer? {
            Layer::Variant(i) => Some(i),
            Layer::Door(_) => None,
        }
    }

    /// Selects a variant or door layer to edit (`None`: the base). One that
    /// doesn't exist selects the base.
    pub fn select_layer(&mut self, layer: Option<Layer>) {
        self.layer = layer.filter(|&layer| match layer {
            Layer::Variant(i) => i < self.room.variants.len(),
            Layer::Door(i) => i < self.room.get_doors().len(),
        });
        self.object_menu = None;
        self.refresh_view();
    }

    /// Starts editing door `index`'s layer, or stops (back to the base) if
    /// it's already being edited: what right-clicking a door does.
    pub fn toggle_door_layer(&mut self, index: usize) {
        let door = Some(Layer::Door(index));
        self.select_layer(if self.layer == door { None } else { door });
    }

    /// Selects a variant to edit (`None`: the base).
    pub fn select_variant(&mut self, variant: Option<usize>) {
        self.select_layer(variant.map(Layer::Variant));
    }

    /// The selected variant or door layer, if any.
    pub fn current_layer(&self) -> Option<&RoomVariant> {
        match self.layer? {
            Layer::Variant(i) => self.room.variants.get(i),
            Layer::Door(i) => self.room.get_doors().get(i).map(|door| &door.layer),
        }
    }

    fn current_layer_mut(&mut self) -> Option<&mut RoomVariant> {
        match self.layer? {
            Layer::Variant(i) => self.room.variants.get_mut(i),
            Layer::Door(i) => self.room.door_layer_mut(i),
        }
    }

    /// The objects of the selected layer, if one is selected.
    pub fn layer_objects_mut(&mut self) -> Option<&mut Vec<ObjectTemplate>> {
        self.current_layer_mut()
            .map(|layer| &mut layer.object_templates)
    }

    /// Changes the selected layer (if one is selected) and updates the view.
    pub fn edit_layer(&mut self, edit: impl FnOnce(&mut RoomVariant)) {
        if let Some(layer) = self.current_layer_mut() {
            edit(layer);
        }
        self.refresh_view();
    }

    /// Commits the edits made since the last call as one undo step (if the
    /// room changed). Called once a frame while no mouse button is held, so a
    /// paint stroke or a slider drag is one step.
    pub fn checkpoint(&mut self) {
        self.history.checkpoint(&self.room, self.layer);
    }

    /// Undoes the last edit (finishing the current one first) and selects
    /// the variant it was made in. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.checkpoint();
        let snapshot = self.history.undo().cloned();
        self.restore(snapshot)
    }

    /// Redoes the last undone edit. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.checkpoint();
        let snapshot = self.history.redo().cloned();
        self.restore(snapshot)
    }

    fn restore(&mut self, snapshot: Option<Snapshot>) -> bool {
        let Some(snapshot) = snapshot else {
            return false;
        };
        // The level list's checkbox isn't undone
        let disabled = self.room.disabled;
        self.room = snapshot.room;
        self.room.disabled = disabled;
        self.room.renew_tile_revision();
        // Also closes the object menu, whose object may be gone
        self.select_layer(snapshot.layer);
        true
    }

    /// Turns background tiles into wood and wood into background, in the
    /// selected layer (or the base), so the snakes placed there go over the
    /// room more evenly (`snake_layout`). Tiles with an overlay, under a
    /// placed object or next to a door stay as they are. Each call goes on
    /// from the last.
    pub fn optimize_for_snakes(&mut self, seed: u64, tries: u32) {
        let objects: Vec<ObjectTemplate> = self
            .room
            .object_templates
            .iter()
            .chain(
                self.current_layer()
                    .iter()
                    .flat_map(|l| &l.object_templates),
            )
            .cloned()
            .collect();
        let snakes: Vec<(f32, f32)> = objects
            .iter()
            .filter(|t| t.object_type() == ObjectTemplateType::Snake)
            .map(|t| {
                let bb = t.get_bb();
                (bb.x, bb.y)
            })
            .collect();
        let boxes: Vec<BoundingBox> = objects.iter().map(|t| t.get_bb()).collect();
        let map = self.map();
        let (x, y, w, h) = map.get_bounds();
        let mut grid = Grid::new(x, y, w, h, |(tx, ty)| map.is_solid_at_tile(tx, ty));
        let under_an_object = |(tx, ty): (i32, i32)| {
            let tile = BoundingBox {
                x: tx as f32,
                y: ty as f32,
                w: 1.0,
                h: 1.0,
                vx: 0.0,
                vy: 0.0,
            };
            boxes.iter().any(|bb| bb.inset(0.01).overlaps(&tile))
        };
        // A wall right inside a door would block the doorway.
        let doors: Vec<(i32, i32)> = self
            .room
            .get_doors()
            .iter()
            .map(|d| self.room.rel_to_abs((d.x, d.y)))
            .collect();
        let next_to_a_door = |(tx, ty): (i32, i32)| {
            doors
                .iter()
                .any(|&(dx, dy)| (tx - dx).abs() + (ty - dy).abs() <= 1)
        };
        let changeable: Vec<(i32, i32)> = (y..y + h as i32)
            .flat_map(|ty| (x..x + w as i32).map(move |tx| (tx, ty)))
            .filter(|&(tx, ty)| {
                let (base, overlay) = map.get_at(tx, ty);
                overlay == OverlayTile::None
                    && matches!(base, BaseTile::Empty | BaseTile::Wood)
                    && !under_an_object((tx, ty))
                    && !next_to_a_door((tx, ty))
            })
            .collect();
        let steps = match self.snake_path_steps {
            0 => 500,
            steps => steps,
        };
        let mut rng = GameRng::seed_from_u64(seed);
        let changed = optimize(&mut grid, &snakes, &changeable, steps, tries, &mut rng);
        for ((tx, ty), solid) in changed {
            let tile = if solid {
                BaseTile::Wood
            } else {
                BaseTile::Empty
            };
            if self.layer.is_none() {
                self.room.set_base(tx, ty, tile);
                continue;
            }
            // A layer only keeps what differs from the base.
            let base_tile = self.room.get_at(tx, ty).0;
            self.edit_layer(|layer| {
                let overlay = layer.get(tx, ty).1;
                if tile == base_tile && overlay.is_none() {
                    layer.set(tx, ty, None, None);
                } else {
                    layer.set(tx, ty, Some(tile), overlay);
                }
            });
        }
    }

    /// Rebuilds the view of the selected layer (call after edits): a
    /// variant painted over the base, or the base with just this door's
    /// layer.
    pub fn refresh_view(&mut self) {
        self.view = self.layer.map(|layer| match layer {
            Layer::Variant(i) => self.room.resolve(&[i]),
            Layer::Door(door) => {
                let mut room = self.room.resolve(&[]);
                room.apply_door_layers(|i| i == door);
                room
            }
        });
    }
}

impl GameState for Editor {
    fn update(&mut self, input: &InputState, sound: &dyn SoundPlayer) {
        let mut ctx = UpdateCtx {
            sound,
            rng: &mut self.rng,
        };
        let map = self.view.as_ref().unwrap_or(&self.room);
        self.player.update(input, map, &mut ctx);
        self.ticks = self.ticks.wrapping_add(1);
    }

    fn update_camera(&mut self, camera: &mut Camera, _zoom_show_all: bool) {
        camera.shake = (0.0, 0.0);
        // The room, or the selected variant (which can be bigger)
        let (x, y, w, h) = self.map().get_bounds();
        let camera_x = x as f32 + w as f32 * 0.5 - 3.0;
        let camera_y = y as f32 + h as f32 * 0.5;

        let camera_zoom = camera
            .zoom_to_fit_horizontal_tiles(w + 10)
            .min(camera.zoom_to_fit_vertical_tiles(h + 4));

        camera.slowly_follow(camera_x, camera_y, camera_zoom);
    }

    fn player(&self) -> &Player {
        &self.player
    }

    fn player_mut(&mut self) -> &mut Player {
        &mut self.player
    }

    /// The room, or with a variant selected, the room with the variant applied.
    fn map(&self) -> &dyn MapLike {
        self.view.as_ref().unwrap_or(&self.room)
    }

    /// The base room (variants and door layers are edited with [`Editor::edit_layer`]).
    fn map_mut(&mut self) -> &mut dyn MapLike {
        &mut self.room
    }
}

pub struct Game {
    pub player: Player,
    pub map: GameMap,
    pub items: Vec<Item>,
    pub enemies: Vec<Box<dyn Enemy>>,

    cur_room_index: Option<usize>,
    prev_room_index: Option<usize>,
    prev_room_show_frames: i32,
    room_change_position: (i32, i32),

    /// Rooms the player has been in (shown on the minimap).
    pub visited_rooms: BTreeSet<usize>,

    minimap: Minimap,
    rng: GameRng,

    coin_streak: CoinStreak,
    /// Coins collected in this run.
    pub coins: u32,
    /// The current floor, starting from 1.
    pub floor: u32,
    /// How the maps of the next floors are made.
    map_setup: MapSetup,
    /// Where the player started on the first floor. A later floor without a
    /// start door (a single room played from the editor) starts here too.
    start_pos: (f32, f32),
    /// Ticks since the player died (0 while alive).
    death_ticks: u32,
    /// Jump and swing presses during the player's hitstop, applied when it
    /// ends so they aren't lost.
    buffered_jump: bool,
    buffered_swing: bool,
    /// Ticks since the game started. Only for presentation (the minimap's
    /// pulsing markers); game logic counts its own ticks.
    ticks: u64,
    /// The seed the run started with (shown on the game over screen, so the
    /// run can be reproduced with [`Game::new_with_seed`]). Each floor after
    /// the first is generated from it.
    pub seed: u64,
    /// Cosmetic particles, with their own random generator.
    pub particles: Particles,
    /// Going through the exit door to the next floor, if under way.
    floor_transition: Option<FloorTransition>,
    /// The floor changed: the camera jumps to the new room instead of
    /// sliding there across the map.
    camera_jump: bool,
}

/// Going to the next floor: the player walks into the exit door
/// (`DOOR_WALK_TICKS`), the screen fades to black (`FLOOR_FADE_TICKS`), the
/// floor changes, and the screen fades back in. The player can move again
/// as soon as the fade-in starts.
#[derive(Clone, Copy, Debug)]
enum FloorTransition {
    /// Ticks since the player started walking into the door.
    Entering { ticks: u32 },
    /// Ticks since the new floor started.
    FadingIn { ticks: u32 },
}

/// How long the player walks into the exit door before the screen starts
/// to fade out.
pub const DOOR_WALK_TICKS: u32 = 15;
/// How long the screen takes to fade to black, and back in, between floors.
pub const FLOOR_FADE_TICKS: u32 = 30;

const ROOM_TRANSITION_FRAMES: i32 = 30;

/// Mixed into the game seed for the particles' own random generator.
const PARTICLE_SEED_SALT: u64 = 0x5041_5254_4943_4c45;

/// Screen shake when the player gets hurt: how long, and how far at first
/// (world pixels). It fades out over the ticks.
pub const SHAKE_TICKS: u32 = 12;
const SHAKE_PX: f32 = 2.5;

/// The game is over this many ticks after the player dies (the dying
/// animation takes 40).
pub const GAME_OVER_DELAY_TICKS: u32 = 60;

/// A coin collected within this many ticks of the previous one continues the
/// streak, so its sound plays one note higher.
pub const COIN_STREAK_TICKS: u32 = 30;

/// How fast (tiles per tick) a door that closed on the player pushes them
/// sideways out of the doorway, into the room they entered: a little slower
/// than walking, so getting out of a side door takes about 12 ticks. Up and
/// down doors push at the player's own vertical speed, at least this fast.
/// Items in a closed door are pushed into the player's room at this speed.
const DOOR_PUSH_SPEED: f32 = 0.05;
/// A thrown item hitting armor (`Enemy::blocks_hit`) bounces back off it
/// with this much of its sideways speed.
const BLOCKED_ITEM_BOUNCE: f32 = 0.4;

/// Coins collected in quick succession. Each one plays the next note of a
/// rising scale (see `SoundPlayer::play_note`).
#[derive(Default)]
struct CoinStreak {
    /// Coins in the current streak.
    length: u32,
    ticks_since_last: u32,
}

impl CoinStreak {
    fn tick(&mut self) {
        self.ticks_since_last = self.ticks_since_last.saturating_add(1);
    }

    /// Records a collected coin and returns its note (0 = first of a streak).
    fn collect(&mut self) -> u32 {
        if self.length > 0 && self.ticks_since_last <= COIN_STREAK_TICKS {
            self.length += 1;
        } else {
            self.length = 1;
        }
        self.ticks_since_last = 0;
        self.length - 1
    }
}

/// How the map of a [`Game`] is created.
#[derive(Clone)]
pub enum MapSetup {
    /// Random map from the rooms in the `rooms/` folder (the normal game).
    RandomFromFolder,
    /// Random map from the given rooms.
    Random(Vec<Room>),
    /// Just this one room.
    SingleRoom(Box<Room>),
    /// One room whose doors with these indexes are open, as if connected
    /// (see [`GameMap::from_single_room_with_open_doors`]): a room played
    /// from the editor.
    SingleRoomWithOpenDoors(Box<Room>, Vec<usize>),
}

/// See [`Game::builder`].
#[derive(Clone)]
pub struct GameBuilder {
    seed: u64,
    map: MapSetup,
    player_pos: Option<(f32, f32)>,
    /// Items placed on the first floor: (type, center x, center y).
    items: Vec<(ItemType, f32, f32)>,
    /// What the player starts carrying: `None` (unset) a crate,
    /// `Some(None)` nothing.
    carried_item: Option<Option<ItemType>>,
}

impl GameBuilder {
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    pub fn map(mut self, map: MapSetup) -> Self {
        self.map = map;
        self
    }

    /// Shorthand for `map(MapSetup::SingleRoom(..))`.
    pub fn single_room(self, room: Room) -> Self {
        self.map(MapSetup::SingleRoom(Box::new(room)))
    }

    /// Player start position (top-left of the bounding box). Defaults to the
    /// start door of the first room.
    pub fn player_pos(mut self, x: f32, y: f32) -> Self {
        self.player_pos = Some((x, y));
        self
    }

    /// Places an item (centered at `(x, y)`, in tiles) on the first floor.
    pub fn item(mut self, item_type: ItemType, x: f32, y: f32) -> Self {
        self.items.push((item_type, x, y));
        self
    }

    /// The item the player starts with (normally a crate), e.g. a stone to
    /// throw in a test.
    pub fn carried_item(mut self, item_type: ItemType) -> Self {
        self.carried_item = Some(Some(item_type));
        self
    }

    /// The player starts carrying nothing.
    pub fn empty_handed(mut self) -> Self {
        self.carried_item = Some(None);
        self
    }

    pub fn build(self) -> Game {
        Game::from_builder(self)
    }
}

impl Game {
    /// Creates a new game with a random seed. The seed is printed so that a run
    /// can be reproduced with [`Game::new_with_seed`].
    pub fn new() -> Game {
        let seed: u64 = rand::rng().random();
        println!("Game seed: {}", seed);
        Game::new_with_seed(seed)
    }

    /// The normal game (random map from the `rooms/` folder) with a fixed seed.
    pub fn new_with_seed(seed: u64) -> Game {
        Game::builder().seed(seed).build()
    }

    /// Builder for setting up a specific game, e.g. a single room in a test.
    pub fn builder() -> GameBuilder {
        GameBuilder {
            seed: 0,
            map: MapSetup::RandomFromFolder,
            player_pos: None,
            items: Vec::new(),
            carried_item: None,
        }
    }

    fn from_builder(builder: GameBuilder) -> Game {
        let mut rng = GameRng::seed_from_u64(builder.seed);
        // Load the rooms once for the whole run.
        let map_setup = match builder.map {
            MapSetup::RandomFromFolder => MapSetup::Random(
                Room::load_rooms_from_folder()
                    .into_iter()
                    .map(|(_, room)| room)
                    .collect(),
            ),
            setup => setup,
        };
        let floor = 1;
        let map = Self::make_map(&map_setup, floor, &mut rng);
        let pos = builder.player_pos.unwrap_or_else(|| map.player_start_pos());
        let mut player = Player::new(pos.0, pos.1);
        match builder.carried_item {
            Some(Some(item_type)) => player.set_item(Item::new(0.0, 0.0, item_type)),
            Some(None) => player.clear_item(),
            None => {}
        }
        let (enemies, mut items) = map.spawn_objects(&mut rng);
        for &(item_type, x, y) in &builder.items {
            items.push(Item::new(x, y, item_type));
        }

        Game {
            player,
            map,
            items,
            enemies,
            cur_room_index: None,
            prev_room_index: None,
            prev_room_show_frames: 0,
            room_change_position: (0, 0),
            visited_rooms: BTreeSet::new(),
            minimap: Minimap::new(),
            rng,
            coin_streak: CoinStreak::default(),
            coins: 0,
            floor,
            map_setup,
            start_pos: pos,
            death_ticks: 0,
            buffered_jump: false,
            buffered_swing: false,
            particles: Particles::new(builder.seed ^ PARTICLE_SEED_SALT),
            ticks: 0,
            seed: builder.seed,
            floor_transition: None,
            camera_jump: false,
        }
    }

    fn make_map(setup: &MapSetup, floor: u32, rng: &mut GameRng) -> GameMap {
        match setup {
            MapSetup::RandomFromFolder => unreachable!("resolved in from_builder"),
            MapSetup::Random(rooms) => {
                let room_count = rng.random_range(FloorConfig::for_floor(floor).room_count);
                GameMap::new_random(rooms, rng, room_count)
            }
            MapSetup::SingleRoom(room) => GameMap::from_single_room((**room).clone()),
            MapSetup::SingleRoomWithOpenDoors(room, open_doors) => {
                GameMap::from_single_room_with_open_doors((**room).clone(), open_doors)
            }
        }
    }

    /// Moves on to the next floor: a new map, enemies and items. The player
    /// keeps their health, coins and carried item.
    fn next_floor(&mut self) {
        self.floor += 1;
        // Its own generator, so the floor depends only on the seed: play on
        // the earlier floors draws from `self.rng` in ways no seed can repeat.
        let mut floor_rng = GameRng::seed_from_u64(self.seed);
        floor_rng.set_stream(self.floor.into());
        self.map = Self::make_map(&self.map_setup, self.floor, &mut floor_rng);
        let (enemies, items) = self.map.spawn_objects(&mut floor_rng);
        self.enemies = enemies;
        self.items = items;
        let (x, y) = self.map.start_door_pos().unwrap_or(self.start_pos);
        self.player.enter_floor_at(x, y);
        self.cur_room_index = None;
        self.prev_room_index = None;
        self.prev_room_show_frames = 0;
        self.visited_rooms.clear();
        self.minimap = Minimap::new();
        self.particles.clear();
        self.camera_jump = true;
    }

    /// Marks every room as visited, so the minimap shows the whole map (a
    /// debug view for looking at generated maps).
    pub fn reveal_map(&mut self) {
        if self.visited_rooms.len() < self.map.rooms.len() {
            self.visited_rooms.extend(0..self.map.rooms.len());
            self.minimap = Minimap::new();
        }
    }

    /// How dark the screen is while changing floors (0 to 1), and the floor
    /// being entered (the HUD shows it on the black screen), or `None`.
    pub fn floor_fade(&self) -> Option<(f32, u32)> {
        let fade = |ticks: u32| (ticks as f32 / FLOOR_FADE_TICKS as f32).min(1.0);
        match self.floor_transition? {
            FloorTransition::Entering { ticks } => {
                let darkness = fade(ticks.saturating_sub(DOOR_WALK_TICKS));
                Some((darkness, self.floor + 1))
            }
            FloorTransition::FadingIn { ticks } => Some((1.0 - fade(ticks), self.floor)),
        }
    }

    /// Whether the player is walking into the exit door.
    pub fn is_entering_exit(&self) -> bool {
        matches!(
            self.floor_transition,
            Some(FloorTransition::Entering { .. })
        )
    }

    /// Whether the player stands on the ground in front of the exit door.
    fn player_is_at_exit(&self) -> bool {
        let Some((ex, ey)) = self.map.exit_pos() else {
            return false;
        };
        let center = self.player.bb.get_center();
        center.x.floor() as i32 == ex
            && center.y.floor() as i32 == ey
            && self.player.is_on_ground()
            && matches!(self.player.state(), PlayerState::Normal)
    }

    /// Ticks since the last coin was collected (0 on the tick it was), or
    /// `None` if no coin has been collected yet. The HUD uses it to make the
    /// coin counter pop.
    pub fn ticks_since_coin(&self) -> Option<u32> {
        (self.coins > 0).then_some(self.coin_streak.ticks_since_last)
    }

    /// Ticks since the game ended (0 on the first tick of the game over), or
    /// `None` while the run goes on. The HUD fades the game over screen in.
    pub fn ticks_since_game_over(&self) -> Option<u32> {
        self.death_ticks.checked_sub(GAME_OVER_DELAY_TICKS)
    }

    /// The camera offset (world pixels) of the screen shake after the player
    /// got hurt: alternating directions, fading out over `SHAKE_TICKS`.
    pub fn camera_shake(&self) -> (f32, f32) {
        match self.player.ticks_since_hurt {
            Some(t) if t < SHAKE_TICKS => {
                let amount = SHAKE_PX * (1.0 - t as f32 / SHAKE_TICKS as f32);
                let sx = if t % 2 == 0 { 1.0 } else { -1.0 };
                let sy = if (t / 2) % 2 == 0 { 1.0 } else { -1.0 };
                (sx * amount, sy * amount * 0.5)
            }
            _ => (0.0, 0.0),
        }
    }

    pub fn current_room_index(&self) -> Option<usize> {
        self.cur_room_index
    }

    /// What the renderer needs for drawing the minimap: the minimap's own
    /// presentation state, the map, the items (for the room icons), the current
    /// room, the visited rooms and the tick count (for animation). `None` before the player has entered any
    /// room.
    pub fn minimap_parts(&mut self) -> Option<(&mut Minimap, MinimapInput<'_>)> {
        let current_room_index = self.cur_room_index?;
        Some((
            &mut self.minimap,
            MinimapInput {
                map: &self.map,
                items: &self.items,
                current_room_index,
                visited_rooms: &self.visited_rooms,
                ticks: self.ticks,
            },
        ))
    }

    /// The current room and the previous one (while the dark moves over it
    /// in a room transition), each with its parts; how far the transition
    /// is (1.0 at its start, 0.0 when done) and where it started.
    pub fn get_rooms_for_display(
        &self,
    ) -> (Option<RoomView<'_>>, Option<RoomView<'_>>, f32, (i32, i32)) {
        let view = |index: usize| (&self.map.rooms[index], self.map.room_parts(index));
        let cur_room = self.cur_room_index.map(view);
        let mut prev_room = self.prev_room_index.map(view);
        if self.prev_room_show_frames == 0 {
            prev_room = None
        }
        (
            cur_room,
            prev_room,
            self.prev_room_show_frames as f32 / ROOM_TRANSITION_FRAMES as f32,
            self.room_change_position,
        )
    }
}

/// Whether the center of `bb` is in room `room` (never when `room` is `None`).
fn is_in_room(map: &GameMap, bb: &BoundingBox, room: Option<usize>) -> bool {
    let c = bb.center();
    room.is_some() && map.get_room_at(c.x, c.y).map(|(i, _)| i) == room
}

/// The index of the enemy's part (`Enemy::parts`) nearest to `from` among
/// those `hits`: something reaching several parts at once hits only one.
fn nearest_part(
    enemy: &dyn Enemy,
    from: &Pos,
    hits: impl Fn(&BoundingBox) -> bool,
) -> Option<usize> {
    let dist = |p: &BoundingBox| {
        let c = p.center();
        (c.x - from.x) * (c.x - from.x) + (c.y - from.y) * (c.y - from.y)
    };
    let parts = enemy.parts();
    (0..parts.len())
        .filter(|&i| hits(&parts[i]))
        .min_by(|&a, &b| dist(&parts[a]).total_cmp(&dist(&parts[b])))
}

/// An enemy overlapping the player: a stomp, a bounce off its armor, or
/// contact damage.
fn player_touches_enemy(player: &mut Player, enemy: &mut dyn Enemy, ctx: &mut UpdateCtx) {
    let player_x = player.bb.get_center().x;
    let mut should_hit_player = false;
    if player.check_if_could_stomp(enemy.bb()) && enemy.blocks_hit(&EnemyHitType::Stomp, player_x) {
        // An armored back: the player bounces off unhurt.
        player.apply_stomping(enemy.bb().y);
        ctx.sound.play(Sound::Clink);
    } else if player.check_if_could_stomp(enemy.bb()) {
        match enemy.maybe_got_hit_with_sound(0, EnemyHitType::Stomp, ctx) {
            EnemyHitResult::DidNotHit => {
                should_hit_player = true;
            }
            EnemyHitResult::GotHit => {
                react_to_hit(enemy, None);
                player.apply_stomping(enemy.bb().y);
                ctx.sound.play(Sound::Clink);
            }
        }
    } else {
        should_hit_player = true;
    }
    // Contact damage needs a real overlap, not just touching edges.
    if should_hit_player
        && enemy
            .damage_boxes()
            .iter()
            .any(|b| b.overlaps(&player.hurtbox()))
        && let Some(contact_damage) = enemy.maybe_damage_player()
        && player.can_be_hit()
    {
        ctx.sound.play(Sound::PlayerHit);
        player.got_hit(contact_damage);
        enemy.hit_player(&player.bb);
    }
}

/// The player's swing reaching an enemy: a clink off armor, or a hit (once
/// per swing).
fn swing_at_enemy(player: &mut Player, enemy: &mut dyn Enemy, ctx: &mut UpdateCtx) {
    let Some(swing_info) = player.get_swing_info() else {
        return;
    };
    let player_center = player.bb.get_center();
    let Some(part) = nearest_part(enemy, &player_center, |p| {
        p.overlaps_line(&swing_info.pivot, &swing_info.end)
    }) else {
        return;
    };
    let player_x = player_center.x;
    if enemy.blocks_hit(&EnemyHitType::Swing, player_x) {
        // Clinks off armor: once per swing (the swing would overlap for
        // several ticks).
        if !player.swing_was_blocked {
            player.swing_was_blocked = true;
            ctx.sound.play(Sound::Clink);
        }
    } else if enemy.feedback().hit_by_swing != Some(player.swing_count)
        && let EnemyHitResult::GotHit =
            enemy.maybe_got_hit_with_sound(part, EnemyHitType::Swing, ctx)
    {
        enemy.feedback_mut().hit_by_swing = Some(player.swing_count);
        // Knocked away from the player; the swing also hits behind, so it's
        // not just the way the player faces.
        let dx = enemy.bb().center().x - player_x;
        let dir = if dx < 0.0 { -1.0 } else { 1.0 };
        react_to_hit(enemy, Some(dir));
        player.hitstop_ticks = HITSTOP_TICKS;
        ctx.sound.play(Sound::Clink);
        // TODO: Maybe play a different sound here than what the stomp plays?
    }
}

/// A flying item hitting the enemies it overlaps; armor bounces it back.
fn item_hits_enemies(item: &mut Item, enemies: &mut [Box<dyn Enemy>], ctx: &mut UpdateCtx) {
    for enemy in enemies {
        if enemy.should_remove() {
            continue;
        }
        let Some(part) = nearest_part(enemy.as_ref(), &item.bb().center(), |p| {
            p.overlaps(item.bb())
        }) else {
            continue;
        };
        if enemy.blocks_hit(&EnemyHitType::Projectile, item.bb().center().x) {
            // Armor: the item bounces off it (once: then it moves away).
            let towards = enemy.bb().center().x - item.bb().center().x;
            if item.bb().vx * towards > 0.0 {
                let (vx, vy) = (item.bb().vx, item.bb().vy);
                item.set_v(-vx * BLOCKED_ITEM_BOUNCE, vy);
                ctx.sound.play(Sound::Clink);
            }
        } else if let EnemyHitResult::GotHit =
            enemy.maybe_got_hit_with_sound(part, EnemyHitType::Projectile, ctx)
        {
            let dir = if item.bb().vx < 0.0 { -1.0 } else { 1.0 };
            react_to_hit(enemy.as_mut(), Some(dir));
            item.slow_down(0.5);
        }
    }
}

impl Game {
    /// The boxes of the closed doors. The player and items inside one are
    /// pushed out into the player's room.
    fn closed_door_boxes(&self) -> Vec<BoundingBox> {
        self.map
            .doors
            .iter()
            .filter(|door| !door.is_open())
            .map(|door| door.bb())
            .collect()
    }

    /// Pushes the player, a tick at a time, out of the closed door they are
    /// in and into the current room.
    fn push_player_out_of_door(&mut self) {
        let push_dir = self
            .cur_room_index
            .and_then(|room| self.map.way_out_of_door(&self.player.bb, room));
        if push_dir == Some((0, -1)) {
            // Going up: a little bit of "jump", to land on the door.
            self.player.bb.vy = -0.1;
        }
        if let Some(push_dir) = push_dir {
            if push_dir.1 != 0 {
                // Up or down: keep the vertical speed (a fall goes on
                // falling, going up got its boost above), but never stall.
                let vy = self.player.bb.vy;
                self.player.bb.y += push_dir.1 as f32 * vy.abs().max(DOOR_PUSH_SPEED);
            } else {
                self.player.bb.x += push_dir.0 as f32 * DOOR_PUSH_SPEED;
            }
        }
        // With no free spot in the current room nearby, the player stays
        // put; it doesn't happen with the doors rooms have.
    }

    /// The player's own update, unless a closed door pushes them out or a
    /// hit of their own freezes them.
    fn update_player(
        &mut self,
        input: &InputState,
        door_bbs: &[BoundingBox],
        sound: &dyn SoundPlayer,
    ) {
        if door_bbs.iter().any(|bb| self.player.bb.overlaps(bb)) {
            self.push_player_out_of_door();
            return;
        }
        if self.player.hitstop_ticks > 0 {
            // Frozen by a hit; remember presses for when it ends.
            self.player.hitstop_ticks -= 1;
            self.buffered_jump |= input.jump_pressed;
            self.buffered_swing |= input.swing_pressed;
            return;
        }
        let mut player_input = input.clone();
        player_input.jump_pressed |= std::mem::take(&mut self.buffered_jump);
        player_input.swing_pressed |= std::mem::take(&mut self.buffered_swing);
        let mut ctx = UpdateCtx {
            sound,
            rng: &mut self.rng,
        };
        let update_results = self.player.update(&player_input, &self.map, &mut ctx);
        for result in update_results {
            match result {
                PlayerUpdateResult::AddItem { mut item } => {
                    item.leave_thrower();
                    self.items.push(item);
                }
                PlayerUpdateResult::Effect(effect) => self.particles.emit(&effect, &self.map),
                PlayerUpdateResult::PickUpItem => self.pick_up_item(),
            }
        }
    }

    /// Picks up the item or carriable enemy under the player; with both, the
    /// one closer to their center.
    fn pick_up_item(&mut self) {
        let player_x = self.player.bb.get_center().x;
        let item_index = self
            .items
            .iter()
            .position(|item| item.overlaps(&self.player.bb));
        // An enemy that can be carried now.
        let enemy_pick = self.enemies.iter().enumerate().find_map(|(i, enemy)| {
            let touching = !enemy.should_remove() && enemy.bb().overlaps(&self.player.bb);
            touching
                .then(|| enemy.carried_form())
                .flatten()
                .map(|item| (i, item))
        });
        let dist = |bb: &BoundingBox| (bb.center().x - player_x).abs();
        let take_enemy = match (item_index, &enemy_pick) {
            (Some(i), Some((e, _))) => dist(self.enemies[*e].bb()) < dist(self.items[i].bb()),
            (None, Some(_)) => true,
            _ => false,
        };
        if take_enemy && let Some((index, item)) = enemy_pick {
            self.enemies.remove(index);
            self.player.set_item(item);
        } else if let Some(index) = item_index {
            let item = self.items.remove(index);
            self.player.set_item(item);
        }
    }

    /// Flying (e.g. thrown) items knock the items they hit, and fast ones
    /// (also falling) break crates.
    fn knock_items_into_each_other(&mut self) {
        for i in 0..self.items.len() {
            if !self.items[i].breaks_crates() {
                continue;
            }
            for j in 0..self.items.len() {
                if i == j || self.items[j].is_flying() {
                    continue;
                }
                if self.items[i].bb().overlaps(self.items[j].bb()) {
                    let (a, b) = if i < j {
                        let (left, right) = self.items.split_at_mut(j);
                        (&mut left[i], &mut right[0])
                    } else {
                        let (left, right) = self.items.split_at_mut(i);
                        (&mut right[0], &mut left[j])
                    };
                    if a.hit_other(b) {
                        // A knocked item can't hurt the player if it started
                        // moving inside them (see `Item::knock`).
                        b.update_clear_of(&self.player.bb);
                    }
                }
            }
        }
    }

    /// Moves the items and lets them meet the player (pickups, hurting,
    /// shields, swings) and the enemies.
    fn update_items(&mut self, door_bbs: &[BoundingBox], sound: &dyn SoundPlayer) {
        let mut ctx = UpdateCtx {
            sound,
            rng: &mut self.rng,
        };
        let mut new_items = Vec::new();
        let mut new_enemies: Vec<Box<dyn Enemy>> = Vec::new();
        self.items.retain_mut(|item| {
            // An enemy's shot hitting the carried item is blocked: the item
            // is a shield. A crate breaks doing it.
            if item.item_type().is_projectile()
                && let Some(shield) = self.player.held_item_box()
                && item.overlaps(&shield)
            {
                sound.play(Sound::Clink);
                if self.player.item().map(|i| i.item_type()) == Some(ItemType::Box)
                    && let Some(mut held) = self.player.take_item()
                {
                    held.set_xyv(shield.x, shield.y, 0.0, 0.0);
                    let dir = if item.bb().vx < 0.0 {
                        Dir::Left
                    } else {
                        Dir::Right
                    };
                    for result in held.handle_being_swung(dir, &mut ctx) {
                        match result {
                            ItemInteractionResult::SpawnItem { item } => new_items.push(item),
                            ItemInteractionResult::Effect(effect) => {
                                self.particles.emit(&effect, &self.map)
                            }
                            _ => {}
                        }
                    }
                }
                return false;
            }
            let mut keep_item = true;
            let mut player_damage = 0;
            let mut hit_by_item = false;

            let mut handle_item_results = |results: Vec<ItemInteractionResult>| {
                for result in results {
                    match result {
                        ItemInteractionResult::RemoveItem => {
                            keep_item = false;
                        }
                        ItemInteractionResult::IncreaseScore => {
                            self.coins += 1;
                            let note = self.coin_streak.collect();
                            sound.play_note(Sound::CollectCoin, note);
                        }
                        ItemInteractionResult::SpawnItem { item } => {
                            new_items.push(item);
                        }
                        ItemInteractionResult::SpawnEnemy(enemy) => {
                            new_enemies.push(enemy);
                        }
                        ItemInteractionResult::Effect(effect) => {
                            self.particles.emit(&effect, &self.map)
                        }
                        ItemInteractionResult::PlayerGotHit => {
                            if self.player.can_be_hit() {
                                sound.play(Sound::PlayerHit);
                                player_damage += 1;
                            }
                        }
                    }
                }
            };

            // A crate hit hard by another item breaks.
            let break_results = item.break_if_hit(&mut ctx);
            if !break_results.is_empty() {
                handle_item_results(break_results);
                return false;
            }

            // An item in a closed door is pushed out into the player's room,
            // like the player; otherwise gravity etc.
            let push_dir = if door_bbs.iter().any(|bb| item.overlaps(bb)) {
                self.cur_room_index
                    .and_then(|room| self.map.way_out_of_door(item.bb(), room))
            } else {
                None
            };
            if let Some((dx, dy)) = push_dir {
                let bb = *item.bb();
                item.set_xyv(
                    bb.x + dx as f32 * DOOR_PUSH_SPEED,
                    bb.y + dy as f32 * DOOR_PUSH_SPEED,
                    0.0,
                    0.0,
                );
            } else {
                handle_item_results(item.update(&self.map));
            }

            // Player collecting items (and getting hit by projectiles, which
            // need to reach the smaller hurtbox)
            let touch_box = if item.item_type().is_projectile() {
                self.player.hurtbox()
            } else {
                self.player.bb
            };
            if item.overlaps(&touch_box) {
                let results = item.handle_player_touch();
                handle_item_results(results);
            }

            // Hard items falling or flying at the player hurt them, once
            // they have left the player who threw them.
            item.update_clear_of(&self.player.bb);
            let hurtbox = self.player.hurtbox();
            if self.player.can_be_hit() && item.overlaps(&hurtbox) && item.hurts(&hurtbox) {
                item.bounce_off_player(&hurtbox);
                sound.play(Sound::PlayerHit);
                hit_by_item = true;
            }

            // Player hitting / swinging items
            if let Some(swing_info) = self.player.get_swing_info()
                && item.overlaps_line(&swing_info.pivot, &swing_info.end)
            {
                let results = item.handle_being_swung(self.player.dir, &mut ctx);
                handle_item_results(results);
                if item.knocked_by_swing() {
                    // Away from the player (the swing also hits behind).
                    let dx = item.bb().center().x - self.player.bb.get_center().x;
                    let dir = if dx < 0.0 { -1.0 } else { 1.0 };
                    let vx = dir * ITEM_SWING_KNOCK_VX * item.item_type().push_factor();
                    if item.knock(vx, ITEM_KNOCK_VY) {
                        item.update_clear_of(&self.player.bb);
                    }
                }
            }

            if item.can_hit_enemy() {
                item_hits_enemies(item, &mut self.enemies, &mut ctx);
            }

            // Player damage from items
            if hit_by_item {
                player_damage += 1;
            }
            if player_damage > 0 {
                self.player.got_hit(player_damage);
            }

            keep_item
        });
        self.items.extend(new_items);
        self.enemies.extend(new_enemies);
    }

    /// Updates the enemies in the player's room and their meetings with the
    /// player, then removes the dead ones (with a burst) and those that
    /// turned into items.
    fn update_enemies(&mut self, sound: &dyn SoundPlayer) {
        let mut ctx = UpdateCtx {
            sound,
            rng: &mut self.rng,
        };
        // Enemies in the player's room (for `EnemyUpdateResult::SpawnEnemy`).
        let mut room_enemies = self
            .enemies
            .iter()
            .filter(|e| is_in_room(&self.map, e.bb(), self.cur_room_index))
            .count();
        let mut spawned_enemies: Vec<Box<dyn Enemy>> = Vec::new();
        for enemy in &mut self.enemies {
            if !is_in_room(&self.map, enemy.bb(), self.cur_room_index) {
                continue;
            }

            let feedback = enemy.feedback_mut();
            feedback.flash_ticks = feedback.flash_ticks.saturating_sub(1);
            if enemy.should_remove() {
                // Dead; removed (with a burst) at the end of this update.
                continue;
            }
            let enemy_before = *enemy.bb();
            let results = if frozen_by_hit(enemy.as_mut(), &self.map) {
                vec![]
            } else {
                enemy.notice_items(&self.items);
                enemy.update(&self.map, &self.player.bb, &mut ctx)
            };
            for result in results {
                match result {
                    EnemyUpdateResult::SpawnItemThrowTowardsPlayer { mut item } => {
                        let x_diff = (self.player.bb.x - item.bb().x).clamp(-4.0, 4.0);

                        item.set_v(x_diff * 0.025, -0.15);

                        item.randomize_direction(ctx.rng);
                        item.randomize_speed(ctx.rng);

                        self.items.push(item);
                    }
                    EnemyUpdateResult::ThrowItem { item } => self.items.push(item),
                    EnemyUpdateResult::SpawnEnemy { enemy, max_in_room } => {
                        if room_enemies < max_in_room {
                            room_enemies += 1;
                            spawned_enemies.push(enemy);
                        }
                    }
                    EnemyUpdateResult::PickUpItem { types } => {
                        let bb = *enemy.bb();
                        if let Some(index) = self.items.iter().position(|item| {
                            types.contains(&item.item_type()) && item.overlaps(&bb)
                        }) {
                            enemy.take_item(self.items.remove(index));
                        }
                    }
                    EnemyUpdateResult::Effect(effect) => self.particles.emit(&effect, &self.map),
                }
            }

            // Enemies die on spikes by the same rule as the player.
            if lands_on_spikes(&self.map, &enemy_before, enemy.bb()) {
                sound.play(Sound::EnemyHit);
                enemy.kill();
                // Removed (with a burst) at the end of this update.
                continue;
            }

            if enemy.parts().iter().any(|p| p.overlaps(&self.player.bb)) {
                player_touches_enemy(&mut self.player, enemy.as_mut(), &mut ctx);
            }
            swing_at_enemy(&mut self.player, enemy.as_mut(), &mut ctx);
        }
        self.enemies.extend(spawned_enemies);
        // Dead enemies burst into particles right away; enemies that turned
        // into items are replaced by them.
        let particles = &mut self.particles;
        let items = &mut self.items;
        let map = &self.map;
        self.enemies.retain_mut(|e| {
            items.extend(e.take_dropped_items());
            if let Some(item) = e.take_item_form() {
                items.push(item);
                return false;
            }
            let keep = !e.should_remove();
            if !keep {
                let mut drawn = DrawList::new();
                e.draw(&mut drawn);
                let bb = e.bb();
                particles.emit(&Effect::shatter(&drawn, bb.vx, bb.vy), map);
            }
            keep
        });
    }

    /// Tracks the room the player is in, and the previous one for the
    /// camera and the dark transition between them.
    fn update_current_room(&mut self) {
        let player_center = self.player.bb.get_center();
        if let Some((room_index, _room)) = self.map.get_room_at(player_center.x, player_center.y)
            && self.cur_room_index != Some(room_index)
        {
            self.prev_room_index = self.cur_room_index;
            self.cur_room_index = Some(room_index);
            self.visited_rooms.insert(room_index);
            // Animate the transition only when coming from another room. Entering
            // the first room at the start of the game has nothing to transition
            // from (and the renderer would draw no darkness at all meanwhile).
            self.prev_room_show_frames = if self.prev_room_index.is_some() {
                ROOM_TRANSITION_FRAMES
            } else {
                0
            };
            self.room_change_position = (
                player_center.x.floor() as i32,
                player_center.y.floor() as i32,
            );

            // Set the door closed here if the player is moving up and the door
            // type is up down. This helps in going to a room above
            for door in &mut self.map.doors {
                if door.goes_up_down
                    && self.player.bb.vy < 0.0
                    && self.player.bb.overlaps(&door.bb())
                {
                    door.set_closed_for_frames(120)
                }
            }
        }
        self.prev_room_show_frames = 0.max(self.prev_room_show_frames - 1);
    }

    /// The doors close while the player's room has an enemy that keeps them
    /// closed.
    fn update_doors(&mut self) {
        let room_has_enemies = self.enemies.iter().any(|enemy| {
            enemy.keeps_doors_closed() && is_in_room(&self.map, enemy.bb(), self.cur_room_index)
        });
        for door in &mut self.map.doors {
            door.update(!room_has_enemies);
        }
    }
}

impl GameState for Game {
    fn update(&mut self, input: &InputState, sound: &dyn SoundPlayer) {
        self.ticks += 1;
        self.coin_streak.tick();
        if matches!(self.player.state(), PlayerState::Dead) {
            self.death_ticks = self.death_ticks.saturating_add(1);
        }
        if let Some(t) = &mut self.player.ticks_since_hurt {
            *t = t.saturating_add(1);
        }
        // Up in front of the exit door: walk in, on to the next floor.
        if self.floor_transition.is_none() && input.up && self.player_is_at_exit() {
            self.floor_transition = Some(FloorTransition::Entering { ticks: 0 });
        }
        match &mut self.floor_transition {
            Some(FloorTransition::Entering { ticks }) => {
                *ticks += 1;
                if *ticks >= DOOR_WALK_TICKS + FLOOR_FADE_TICKS {
                    self.next_floor();
                    self.update_current_room();
                    self.floor_transition = Some(FloorTransition::FadingIn { ticks: 0 });
                    return;
                }
            }
            Some(FloorTransition::FadingIn { ticks }) => {
                *ticks += 1;
                if *ticks >= FLOOR_FADE_TICKS {
                    self.floor_transition = None;
                }
            }
            None => {}
        }

        let door_bbs = self.closed_door_boxes();
        if self.is_entering_exit() {
            let (exit_x, _) = self.map.exit_pos().expect("entering an exit door");
            self.player.walk_into_door(exit_x as f32 + 0.5);
        } else {
            // For the spike rule: where the player was and how fast it fell.
            let player_before = self.player.bb;
            let player_can_fall_onto_spikes = self.player.can_fall_onto_spikes();

            self.update_player(input, &door_bbs, sound);

            // Landing on spikes kills, even through immunity.
            if player_can_fall_onto_spikes
                && lands_on_spikes(&self.map, &player_before, &self.player.bb)
            {
                sound.play(Sound::PlayerHit);
                self.player.kill();
            }
        }

        self.knock_items_into_each_other();
        self.update_items(&door_bbs, sound);
        self.update_enemies(sound);
        self.particles.update(&self.map);
        self.update_current_room();
        self.update_doors();
    }
    fn update_camera(&mut self, camera: &mut Camera, zoom_show_all: bool) {
        camera.shake = self.camera_shake();
        let jump = std::mem::take(&mut self.camera_jump);
        if zoom_show_all {
            let (x, y, w, h) = self.map.get_bounds();

            let camera_x = x as f32 + w as f32 * 0.5;
            let camera_y = y as f32 + h as f32 * 0.5;

            let camera_zoom = camera
                .zoom_to_fit_horizontal_tiles(w as u32)
                .min(camera.zoom_to_fit_vertical_tiles(h as u32));

            camera.slowly_follow(camera_x, camera_y, camera_zoom);
        } else {
            let rooms = self.get_rooms_for_display();
            if let Some((room, _)) = rooms.0 {
                let room_pos = room.get_pos();
                let camera_x = room_pos.0 as f32 + room.w as f32 * 0.5;
                let camera_y = room_pos.1 as f32 + room.h as f32 * 0.5;

                let camera_zoom = camera
                    .zoom_to_fit_horizontal_tiles(room.w)
                    .min(camera.zoom_to_fit_vertical_tiles(room.h));

                if jump {
                    camera.jump_to(camera_x, camera_y, camera_zoom);
                } else {
                    camera.slowly_follow(camera_x, camera_y, camera_zoom);
                }
            }
        }
    }

    fn player(&self) -> &Player {
        &self.player
    }

    fn player_mut(&mut self) -> &mut Player {
        &mut self.player
    }

    fn map(&self) -> &dyn MapLike {
        &self.map
    }

    fn map_mut(&mut self) -> &mut dyn MapLike {
        &mut self.map
    }

    fn is_game_over(&self) -> bool {
        self.ticks_since_game_over().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_handler::NullSound;

    #[test]
    fn the_editor_shows_and_edits_the_selected_variant() {
        use crate::state::BaseTile;
        let mut editor = Editor::new();
        editor.room = Room::from_ascii(0, 0, &["#####", "#...#", "#####"]);
        editor.select_variant(Some(0));
        assert_eq!(editor.variant(), None, "no such variant");

        editor.room.variants.push(RoomVariant::default());
        editor.select_variant(Some(0));
        editor.edit_layer(|variant| variant.set(2, 1, Some(BaseTile::Wood), None));
        assert_eq!(editor.map().get_at(2, 1).0, BaseTile::Wood, "the view");
        assert_eq!(editor.room.get_at(2, 1).0, BaseTile::Empty, "the base");

        editor.select_variant(None);
        assert_eq!(editor.map().get_at(2, 1).0, BaseTile::Empty);
    }

    #[test]
    fn the_editor_shows_and_edits_a_door_layer() {
        use crate::state::OverlayTile;
        let mut editor = editor_with(&["##^##", "#...#", "#####"]);
        editor.room.variants.push(RoomVariant::default());
        editor.edit_layer(|_| panic!("nothing selected: nothing to edit"));
        let door = editor.room.door_at(2, 0).unwrap();
        editor.select_layer(Some(Layer::Door(door)));
        assert_eq!(editor.variant(), None, "a door layer isn't a variant");
        editor.edit_layer(|layer| layer.set(2, 1, None, Some(OverlayTile::Ladder)));
        assert!(editor.map().is_ladder_at(2, 1), "the view shows the layer");
        assert!(!editor.room.is_ladder_at(2, 1), "the base doesn't");
        assert!(!editor.room.get_doors()[door].layer.is_empty());

        // A variant's view doesn't show the door layers
        editor.select_layer(Some(Layer::Variant(0)));
        assert!(!editor.map().is_ladder_at(2, 1));
        // A door that doesn't exist selects the base
        editor.select_layer(Some(Layer::Door(5)));
        assert_eq!(editor.layer(), None);
        // Right-clicking the door starts editing its layer, again stops
        editor.toggle_door_layer(door);
        assert_eq!(editor.layer(), Some(Layer::Door(door)));
        editor.toggle_door_layer(door);
        assert_eq!(editor.layer(), None);
        // ... and from a variant, it switches to the door
        editor.select_variant(Some(0));
        editor.toggle_door_layer(door);
        assert_eq!(editor.layer(), Some(Layer::Door(door)));
    }

    #[test]
    fn undo_goes_back_to_the_door_layer_it_was_made_in() {
        use crate::state::OverlayTile;
        let mut editor = editor_with(&["##^##", "#...#", "#####"]);
        editor.checkpoint();
        editor.select_layer(Some(Layer::Door(0)));
        editor.checkpoint();
        editor.edit_layer(|layer| layer.set(2, 1, None, Some(OverlayTile::Ladder)));
        editor.checkpoint();
        editor.select_layer(None);
        editor.checkpoint();

        assert!(editor.undo());
        assert_eq!(editor.layer(), Some(Layer::Door(0)));
        assert!(editor.room.get_doors()[0].layer.is_empty());
        assert!(editor.redo());
        assert!(editor.map().is_ladder_at(2, 1));
    }

    fn editor_with(rows: &[&str]) -> Editor {
        let mut editor = Editor::new();
        editor.load_room(Room::from_ascii(0, 0, rows));
        editor
    }

    fn base_at(editor: &Editor, x: i32, y: i32) -> crate::state::BaseTile {
        editor.room.get_at(x, y).0
    }

    #[test]
    fn undo_and_redo_an_edit() {
        use crate::state::BaseTile::{Empty, Stone};
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        assert!(!editor.undo(), "nothing to undo after opening a room");

        editor.map_mut().set_base(2, 1, Stone);
        editor.checkpoint();
        assert!(editor.undo());
        assert_eq!(base_at(&editor, 2, 1), Empty);
        assert!(!editor.undo(), "only one step");
        assert!(editor.redo());
        assert_eq!(base_at(&editor, 2, 1), Stone);
        assert!(!editor.redo());
    }

    #[test]
    fn edits_between_checkpoints_are_one_step() {
        use crate::state::BaseTile::{Empty, Stone};
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        // A paint stroke: no checkpoint while the mouse button is held
        for x in 1..4 {
            editor.map_mut().set_base(x, 1, Stone);
        }
        editor.checkpoint();
        editor.checkpoint(); // nothing changed: no new step
        assert!(editor.undo());
        assert!((1..4).all(|x| base_at(&editor, x, 1) == Empty));
        assert!(!editor.undo());
    }

    #[test]
    fn undo_finishes_the_edit_in_progress_first() {
        use crate::state::BaseTile::{Empty, Stone};
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.map_mut().set_base(1, 1, Stone);
        editor.checkpoint();
        editor.map_mut().set_base(2, 1, Stone);
        // Undo before the frame's checkpoint undoes the newest edit
        assert!(editor.undo());
        assert_eq!(base_at(&editor, 1, 1), Stone);
        assert_eq!(base_at(&editor, 2, 1), Empty);
    }

    #[test]
    fn a_new_edit_drops_the_redo() {
        use crate::state::BaseTile::{Stone, Wood};
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.map_mut().set_base(1, 1, Stone);
        editor.checkpoint();
        editor.undo();
        editor.map_mut().set_base(2, 1, Wood);
        editor.checkpoint();
        assert!(!editor.redo());
    }

    #[test]
    fn selecting_a_variant_is_not_an_edit_but_undo_goes_back_to_it() {
        use crate::state::BaseTile::{Empty, Stone, Wood};
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.room.variants.push(RoomVariant::default());
        editor.checkpoint();
        // A checkpoint runs every frame, so also between selecting and painting
        editor.select_variant(Some(0));
        editor.checkpoint();
        editor.edit_layer(|v| v.set(2, 1, Some(Wood), None));
        editor.checkpoint();
        editor.select_variant(None);
        editor.checkpoint();
        editor.map_mut().set_base(1, 1, Stone);
        editor.checkpoint();

        // Undo the base edit: back to the base, where it was made
        assert!(editor.undo());
        assert_eq!(editor.variant(), None);
        assert_eq!(base_at(&editor, 1, 1), Empty);
        // Undo the variant's edit: V1 selected again, without its tile
        assert!(editor.undo());
        assert_eq!(editor.variant(), Some(0));
        assert_eq!(editor.map().get_at(2, 1).0, Empty);
        // Redo shows it again in V1
        assert!(editor.redo());
        assert_eq!(editor.variant(), Some(0));
        assert_eq!(editor.map().get_at(2, 1).0, Wood, "the view is rebuilt");
    }

    #[test]
    fn undoing_a_new_variant_selects_the_one_before() {
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.room.variants.push(RoomVariant::default());
        editor.checkpoint();
        editor.select_variant(Some(0));
        editor.checkpoint();
        // Duplicate V1 (the editor selects the copy)
        let copy = editor.room.variants[0].clone();
        editor.room.variants.push(copy);
        editor.select_variant(Some(1));
        editor.checkpoint();

        assert!(editor.undo());
        assert_eq!(editor.room.variants.len(), 1);
        assert_eq!(editor.variant(), Some(0));
        assert!(editor.redo());
        assert_eq!(editor.room.variants.len(), 2);
        assert_eq!(editor.variant(), Some(1));
    }

    #[test]
    fn the_disabled_flag_is_not_undone() {
        use crate::state::BaseTile::Stone;
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.room.disabled = true;
        editor.checkpoint();
        assert!(!editor.undo(), "toggling the flag isn't an edit");

        editor.map_mut().set_base(1, 1, Stone);
        editor.checkpoint();
        editor.room.disabled = false;
        assert!(editor.undo());
        assert!(!editor.room.disabled, "undo keeps the flag as it is");
    }

    #[test]
    fn opening_a_room_starts_a_new_history() {
        use crate::state::BaseTile::Stone;
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        editor.map_mut().set_base(1, 1, Stone);
        editor.checkpoint();
        editor.load_room(Room::from_ascii(0, 0, &["####", "#..#", "####"]));
        editor.checkpoint();
        assert!(!editor.undo());
        assert_eq!(editor.room.w, 4);
    }

    #[test]
    fn the_history_keeps_the_last_max_undo_steps() {
        use crate::state::BaseTile::{Empty, Stone};
        use crate::state::edit_history::MAX_UNDO;
        let mut editor = editor_with(&["#####", "#...#", "#####"]);
        for i in 0..=MAX_UNDO {
            let tile = if i % 2 == 0 { Stone } else { Empty };
            editor.map_mut().set_base(1, 1, tile);
            editor.checkpoint();
        }
        let mut undone = 0;
        while editor.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert_eq!(base_at(&editor, 1, 1), Stone, "the very first edit stays");
    }

    /// A compact summary of the game state, used to compare two runs.
    fn snapshot(game: &Game) -> Vec<(i32, i32)> {
        let mut out: Vec<(i32, i32)> = game.map.rooms.iter().map(|r| r.get_pos()).collect();
        out.extend(
            game.items
                .iter()
                .map(|i| ((i.bb().x * 1000.0) as i32, (i.bb().y * 1000.0) as i32)),
        );
        out.extend(
            game.enemies
                .iter()
                .map(|e| ((e.bb().x * 1000.0) as i32, (e.bb().y * 1000.0) as i32)),
        );
        out
    }

    #[test]
    fn same_seed_gives_same_game() {
        let mut a = Game::new_with_seed(42);
        let mut b = Game::new_with_seed(42);
        assert_eq!(snapshot(&a), snapshot(&b));

        let input = InputState::default();
        for _ in 0..600 {
            a.update(&input, &NullSound);
            b.update(&input, &NullSound);
        }
        assert_eq!(snapshot(&a), snapshot(&b));
    }

    #[test]
    fn single_room_game_player_lands_on_floor() {
        let room = Room::from_ascii(
            0,
            0,
            &[
                "#####", //
                "#.S.#", //
                "#...#", //
                "#...#", //
                "#####", //
            ],
        );
        let mut game = Game::builder().single_room(room).build();
        assert_eq!(game.map.rooms.len(), 1);
        assert!(game.items.is_empty());
        assert_eq!(game.player.bb.y, 1.0);

        let input = InputState::default();
        for _ in 0..120 {
            game.update(&input, &NullSound);
        }
        // The floor is the row y = 4, so the player's feet should rest just above it.
        let feet = game.player.bb.y + game.player.bb.h;
        assert!((feet - 4.0).abs() < 0.01, "feet at {feet}");
        assert_eq!(game.player.bb.vy, 0.0);

        // Room tracking happens in the game logic, without any rendering.
        assert_eq!(game.current_room_index(), Some(0));
        assert!(game.visited_rooms.contains(&0));
    }

    #[test]
    fn entering_the_first_room_has_no_transition() {
        let room = Room::from_ascii(0, 0, &["#####", "#.S.#", "#####"]);
        let mut game = Game::builder().single_room(room).build();
        game.update(&InputState::default(), &NullSound);
        let (cur, prev, ratio, _) = game.get_rooms_for_display();
        assert!(cur.is_some());
        assert!(prev.is_none());
        // Ratio 0 means "no transition": the renderer darkens around the room.
        assert_eq!(ratio, 0.0);
    }

    /// Asserts the map has a room count in `rooms` and an exit, except for a
    /// known bug (`every_map_has_an_exit` in game_map.rs): sometimes the exit
    /// room fits nowhere, and the map is one room short without it.
    fn assert_map_size(game: &Game, rooms: std::ops::RangeInclusive<usize>, seed: u64) {
        // Connectors come on top of the floor's room count.
        let count = game.map.room_count_without_connectors();
        let has_exit = game.map.exit_pos().is_some();
        let no_exit_bug = !has_exit && count + 1 >= *rooms.start() && count < *rooms.end();
        assert!(
            (rooms.contains(&count) && has_exit) || no_exit_bug,
            "seed {seed}: {count} rooms, exit: {has_exit}"
        );
    }

    #[test]
    fn the_next_floor_is_a_new_bigger_map_and_the_coins_stay() {
        for seed in 0..20 {
            let mut game = Game::new_with_seed(seed);
            assert_eq!(game.floor, 1);
            assert_map_size(&game, 5..=7, seed);
            game.coins = 7;
            let floor_1 = snapshot(&game);

            game.next_floor();
            assert_eq!(game.floor, 2);
            assert_map_size(&game, 6..=8, seed);
            assert_eq!(game.coins, 7);
            assert_ne!(snapshot(&game), floor_1, "seed {seed}");

            // The same seed gives the same second floor.
            let mut again = Game::new_with_seed(seed);
            again.next_floor();
            assert_eq!(snapshot(&again), snapshot(&game), "seed {seed}");
        }
    }

    #[test]
    fn later_floors_depend_only_on_the_seed_not_on_play() {
        for seed in 0..20 {
            let mut fresh = Game::new_with_seed(seed);
            let mut played = Game::new_with_seed(seed);
            // Enemies and items draw from the game's generator while playing.
            for _ in 0..1000 {
                let _: u32 = played.rng.random();
            }
            for floor in 2..=4 {
                fresh.next_floor();
                played.next_floor();
                assert_eq!(
                    snapshot(&played),
                    snapshot(&fresh),
                    "seed {seed} floor {floor}"
                );
            }
        }
    }

    #[test]
    fn different_seeds_give_different_games() {
        let a = Game::new_with_seed(1);
        let b = Game::new_with_seed(2);
        assert_ne!(snapshot(&a), snapshot(&b));
    }

    /// Collects a coin after `gap` ticks of a running streak, returning its note.
    fn note_after_gap(gap: u32) -> u32 {
        let mut streak = CoinStreak::default();
        assert_eq!(streak.collect(), 0);
        assert_eq!(streak.collect(), 1, "same tick continues the streak");
        for _ in 0..gap {
            streak.tick();
        }
        streak.collect()
    }

    #[test]
    fn coin_streak_continues_up_to_the_window_and_resets_after() {
        assert_eq!(note_after_gap(1), 2);
        assert_eq!(
            note_after_gap(COIN_STREAK_TICKS),
            2,
            "last tick that continues"
        );
        assert_eq!(
            note_after_gap(COIN_STREAK_TICKS + 1),
            0,
            "first tick that resets"
        );
    }

    #[test]
    fn coin_streak_starts_at_zero_even_after_a_long_time() {
        let mut streak = CoinStreak::default();
        for _ in 0..1000 {
            streak.tick();
        }
        assert_eq!(streak.collect(), 0);
        assert_eq!(streak.collect(), 1);
    }

    const SNAKE_ROOM: [&str; 7] = [
        "############",
        "#....H.....#",
        "#....H..x..#",
        "#WWW.H.....#",
        "#..........#",
        "#.....n....#",
        "############",
    ];

    #[test]
    fn the_snake_optimizer_turns_only_background_and_wood_and_undoes_in_one_step() {
        use crate::state::BaseTile::{Empty, Wood};
        let mut editor = editor_with(&SNAKE_ROOM);
        let before = editor.room.clone();
        editor.optimize_for_snakes(1, 300);
        let mut changed = 0;
        for (y, row) in SNAKE_ROOM.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let (x, y) = (x as i32, y as i32);
                let (was, now) = (before.get_at(x, y).0, base_at(&editor, x, y));
                if was == now {
                    continue;
                }
                changed += 1;
                assert!(matches!(c, '.' | 'W'), "{c} at {x}, {y} became {now:?}");
                assert!(matches!(now, Empty | Wood));
            }
        }
        assert!(changed > 0);
        editor.checkpoint();
        assert!(editor.undo());
        assert!(editor.room.same_content(&before));
    }

    #[test]
    fn the_snake_optimizer_leaves_the_tile_inside_a_door_open() {
        use crate::state::BaseTile::Empty;
        let rows = ["######", "#....#", "#....#", "<....>", "#.n..#", "######"];
        for seed in 0..5 {
            let mut editor = editor_with(&rows);
            editor.optimize_for_snakes(seed, 100);
            assert_eq!(base_at(&editor, 1, 3), Empty, "seed {seed}");
            assert_eq!(base_at(&editor, 4, 3), Empty, "seed {seed}");
        }
    }

    #[test]
    fn the_snake_optimizer_changes_only_the_selected_layer() {
        let mut editor = editor_with(&SNAKE_ROOM);
        editor.room.variants.push(RoomVariant::default());
        editor.select_variant(Some(0));
        let before = editor.room.clone();
        editor.optimize_for_snakes(1, 300);
        let variant = &editor.room.variants[0];
        assert!(!variant.is_empty());
        for (x, y) in variant.painted_cells() {
            let (base, overlay) = variant.get(x, y);
            assert_eq!(overlay, None);
            assert_ne!(
                base,
                Some(before.get_at(x, y).0),
                "{x}, {y} paints the base's tile"
            );
        }
        editor.room.variants.clear();
        assert!(editor.room.same_content(&{
            let mut b = before;
            b.variants.clear();
            b
        }));
    }
}
