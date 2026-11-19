# Platosku 2

A 2D platformer prototype written in Rust (edition 2024). It is a hobby project, somewhere between tinkering for fun and a small finished game. The game is built on **miniquad** (window, GL and input), with **egui** via egui-miniquad for the debug and editor UI and **quad-snd** for audio.

## Commands

```sh
cargo run                                   # run the game (800x600 window); must run from repo root (assets are loaded by relative path)
cargo test --all-targets                    # tests
cargo fmt --all -- --check                  # CI checks formatting
cargo clippy --all-targets -- -D warnings   # CI fails on ANY clippy warning
```

CI (`.github/workflows/`) runs check, fmt, clippy (with `-D warnings`) and test on Ubuntu. Before you finish a change, run fmt, clippy and test the same way CI does.

The game prints `Game seed: N` at startup and FPS and UPS every second. That output is normal. Use `Game::new_with_seed(N)` to reproduce a run.

Put temporary files (logs, screenshots, scripts) in `target/claude/`, which is gitignored.

## Project layout
- `src/main.rs`: the game binary (window, input, debug UI). Everything else is in the library (`src/lib.rs`), so tests and tools can use it.
- `src/state/`: game logic (player, enemies, items, map, rooms). Must stay deterministic and free of rendering (see Determinism).
- `src/physics.rs`, `src/render/` (renderer, see Rendering), `src/minimap.rs`, `src/camera.rs`, `src/sound_handler.rs`, `src/atlas_info.rs`, `src/debug_menu/` (egui editor and debug UI).
- `src/sim.rs` (headless simulation for tests), `src/script.rs` (input scripts), `src/watch.rs` (replay window for gameplay tests).
- `tests/`: gameplay, content and script tests (see Testing). `examples/`: `run_script`, `capture`, `sprite_sheet`, `map_stats` (see Tools).
- `docs/handoff/`: handoff notes between sessions. **Start with `roadmap.md`** (game direction, what's done, what's next) and the file for the step you're working on (e.g. `enemy-rework.md`).
- `rooms/*.json`: room content (made with the in-game editor). `scripts/*.txt`: example input scripts. `assets/`: sprites, atlas, sounds.

## Architecture

### Main loop (`src/main.rs`)
- `Stage` implements miniquad's `EventHandler`. It owns `state: Box<dyn FullGameState>` (`Game` or `Editor`), `InputState`, `Renderer`, `Camera`, `SoundHandler` and `DebugMenu`.
- **Fixed timestep:** `update()` accumulates real time and runs `state.update(...)` plus `state.update_camera(...)` at exactly 1/60 s per tick. Frame time is capped at 0.1 s. Rendering is uncapped and separate (`draw()`).
- `InputState` is a plain struct with booleans. Key events set `left/right/up/down/*_held`. The edge-triggered `jump_pressed` and `swing_pressed` are set on key-down and **cleared after each tick**.
- Keys: arrows move, **Z** jumps, **X** swings, throws or picks up (with Down: drop, throw down or pick up), **M** shows the big map, **Up** in front of the exit door goes to the next floor.
- The egui "Debug" window switches between Game and Editor. Switching to Game calls `Game::new()`, which regenerates the map.
- **Playing a room from the editor:** the editor's **Play** button puts a `RoomPlay` (`debug_menu/play.rs`: the room as it is now, unsaved edits included, the test player's position and a random seed) in `DebugMenu::play_request`. `Stage` takes it, builds the game (`RoomPlay::build_game`: a `SingleRoom` game with all the rules, enemies from the room's templates, `random_items(false)`, the player at that position) and keeps the `Editor` in `Stage::playing` meanwhile. The Debug window then shows only **Edit** (back to the same editor, room and `current_room_file` unchanged) and **Restart (R)**. **R** (only while playing a room) and Z after game over rebuild the same game (same seed).

### State (`src/state/`)
- `GameState` trait (`game_state.rs`): `update(input, &dyn SoundPlayer)`, `update_camera`, accessors for player and map. It has no rendering dependencies. `FullGameState` = `GameState + DrawableGameState (render/game.rs, including the minimap) + GameStateDebugMenu (debug_menu/)`.
- **`UpdateCtx`** (`update_ctx.rs`): `{ sound: &dyn SoundPlayer, rng: &mut GameRng }`, passed to every entity update (player, enemies, item interactions). Add new cross-cutting services here instead of new parameters.
- **Constructing games:** `Game::new()` (random seed, printed), `Game::new_with_seed(seed)`, or `Game::builder().seed(..).single_room(room).player_pos(x, y).random_items(false).item(ItemType::LargeStone, x, y).carried_item(ItemType::SmallStone).build()` (`item` places an item on the first floor, `carried_item` replaces the crate the player starts with; for tests). `MapSetup` = `RandomFromFolder` | `Random(Vec<Room>)` | `SingleRoom(..)` (`RandomFromFolder` is loaded once into `Random` for the whole run).
- **Floors:** a run is a series of floors in one `Game` (`Game::floor`, from 1, endless for now). Holding **Up** while standing in front of the exit door (`OverlayTile::ExitDoor`, on the ground, `PlayerState::Normal`) calls `Game::next_floor()` at the start of the tick: a new map, enemies and items from the same `GameRng` (so runs stay deterministic). The player keeps health, coins and the carried item (`Player::enter_floor_at`); room tracking and the minimap reset. `FloorConfig::for_floor(n)` (`state/floor.rs`) sets the room count: 5-7 on floor 1, one more per floor up to 8-10. With `SingleRoom`, the next floor is the same room again. A floor without a start door starts the player where the first floor did (`Game::start_pos`, e.g. the `player_pos` of a room played from the editor).
- **Game over:** `GAME_OVER_DELAY_TICKS` (60) after the player dies, `GameState::is_game_over()` turns true and the HUD fades in the game over screen (floor, coins and the run's seed, `Game::seed`, in small grey text, so a run can be replayed with `Game::new_with_seed`). `Stage` (`main.rs`) then starts a new run with `Game::new()` when jump (Z) is pressed (when playing a room from the editor: that room again). The restart is outside the game logic, so `Sim` never sees it.
- `Game`: player, `GameMap`, `items: Vec<Item>`, `enemies: Vec<Box<dyn Enemy>>`, current and previous room index (for camera and room-transition "dark" effect), `visited_rooms`, `Minimap` (presentation state only, no GPU resources), and the `GameRng`. `Game::update` does all the interactions: door push-out, player update, items (physics, pickup, swing hits, projectile hits on enemies), enemies (only those in the current room are updated), stomp and contact damage, room change detection, doors.
- `Editor`: a single `Room` plus a player for testing the room. Its UI (`debug_menu/editor.rs`) shows three tool rows (Tiles, Enemies, Doors; clicking an icon picks the tool), the level table, then the open room's Save / Del / New room / Play (see Main loop). The editor's own test player only moves around the room (no enemies, items or damage); Play runs the room as a real game.
- **Result-enum pattern:** entities don't mutate the world directly. They return `Vec<...Result>` (`PlayerUpdateResult`, `EnemyUpdateResult`, `ItemInteractionResult`) and `Game::update` applies them. Follow this pattern for new interactions.
- `player.rs`: `PlayerState` state machine (`Normal`, `Swinging`, `Hanging`, `OnLadder`, `Dead`). It includes coyote time (`safe_edge_frames`), variable jump hold (`max_jump_frames`), ledge hang, ladders and drop-through platforms (down+jump). `Health` + `immunity_frames`. A swing lasts `SWING_TICKS` (12) and sweeps half a circle from behind the player, over the head, to forward.
- **Damage boxes (forgiving):** contact damage needs `Enemy::damage_box()` (the bb minus `ENEMY_DAMAGE_INSET`, 2 px per side) to overlap `Player::hurtbox()` (minus `PLAYER_HURTBOX_INSET`, 1 px), so about 4 px of real overlap; projectiles also use the hurtbox. Stomps, the swing and item pickups use the full boxes, so they stay generous.
- **Hit feedback** (`enemies/common.rs`): every enemy carries a `HitFeedback` (tick counters; `Enemy::feedback/feedback_mut/bb_mut`), started by `react_to_hit`. On a swing hit, the player and the enemy freeze for `HITSTOP_TICKS` (3; **per entity**, so it would work in multiplayer); the player's jump and swing presses meanwhile are buffered in `Game` and applied when it ends, and the player can't be hurt while frozen. The enemy flashes white for `HIT_FLASH_TICKS` (8) and is knocked away from the player (`KNOCKBACK_*`: physics only, its AI is skipped; not burrowers, `can_be_knocked_back`). Stomps give hitstop and flash, thrown items all three. A dead enemy is removed on the tick it dies, bursting into particles (no flash delay).
- **Item weights** (`item.rs`): `ItemType::mass()` (small stone and coin 1, crate 2, large stone 4) and `push_factor()` (small stone 1.2, crate 1, large stone 0.6). The push factor scales the throw speed and the swing knock; `inherit_factor()` (large stone 0.3, others 1) is how much of the player's own velocity a thrown item gets (all throws, also down), so running or jumping adds little to a large stone (thrown up while jumping it rises 1.5 tiles, a crate 7.1), so a small stone flies about 5.2 tiles, a crate 3.7 and a large stone 1.9 (holding Up: 11.9 / 8.4 / 3.2).
- **Held item and dropping:** the carried item is drawn in front of the player (`Player::held_item_pos`, mirrored when they turn): its back edge (nearest the player) `HELD_ITEM_BACK_PX` (3) behind the player's front edge, the same for every item, so wider items stick out further (a small stone 2 px past the player's front edge, a large stone or a crate 5 px); its bottom `HELD_ITEM_BOTTOM_PX` (8) below the player's top, the same line for every item (the crate's top is then 2 px above the player's), 2 px lower while crouching. Facing a wall it overlaps the wall by those 2-5 px (drawing only). A drop (Down + X on the ground, `Player::drop_position`) starts exactly there, so it doesn't jump (at a wall it steps back out of the wall a pixel at a time, `DROP_STEP`; no ceiling check is needed, since standing on a tile edge leaves at least 3 px above the player), with a little push forward, `DROP_FORWARD_VX` (0.02; no air friction, and landing zeroes it, so it only moves while falling to the floor; no sound). Crouched first, every item lands 2.24 px ahead of where it was held (they all fall equally far). Over a 4-tile fall it drifts about 11 px. At a ledge (the same both ways) every item goes over with the player's front edge 1 px out over it (of their 9). Throws still start from their own spot (centered 5 px from the player's left, 5 px down, whichever way they face). Tests that need the crate behind the player's middle use `drop_and_step_onto_it` (`tests/gameplay/common.rs`); `swing_at_slime` (`combat.rs`) drops it facing away.
- **Item knockback** (`item.rs`): the swing knocks stones (`Item::knocked_by_swing`; boxes break, coins are left alone) away from the player at `ITEM_SWING_KNOCK_VX` times the push factor, with a small hop. An item flying sideways (`is_flying`, at least 0.05 tiles/tick, e.g. thrown) knocks the items it overlaps (`hit_other`): a 1D collision with the two masses and `ITEM_RESTITUTION` (0.3), so a large stone sends a small one off and keeps going, and a small stone barely moves a large one and nearly stops. `knock_cooldown` (12 ticks) makes one swing or collision knock only once.
- **Crates broken by items:** an item flying sideways or falling at `CRATE_BREAK_MIN_FALL_VY` (0.15, a fall of about 1.7 tiles) breaks a crate it overlaps (`breaks_crates`, `hit_other`); a thrown crate breaks too. The crate is marked (`broken_towards`) and breaks at the start of its update in `Game::update` (`break_if_hit`, the same `break_open` as a swing: coins fly the way the item was going). The hitting item loses the speed a collision with the crate would take.
- **Items hurting the player** (`Item::hurts`, `bounce_off_player`): a stone or crate hurts the player (1 damage, through the hurtbox) when it falls onto them at `ITEM_HURT_MIN_FALL_VY` (0.15; its center still above the hurtbox's middle, so a drop of about 1-1.2 tiles onto the head) or flies sideways towards them at `ITEM_FLYING_MIN_VX` (0.05). Coins never do (the burrower's projectile hurts through `handle_player_touch`). An item that starts moving while touching the player can't hurt them until it has stopped touching them once (`clear_of_player`): a thrown or dropped item (`leave_thrower`) and an item knocked by a swing or another item (`Item::knock`; `Game` then calls `update_clear_of` at once, so an item knocked while not touching the player can hurt right away). So throws never hit the thrower right away, but one that comes back down (e.g. off a wall and ceiling) does. A thrown item also doesn't hit other items (`hit_other`) until it has left the thrower: otherwise a stone thrown up while standing on a large stone hit it at once, lost its sideways speed and fell straight back on the thrower's head. The item bounces off the player; a crate also breaks open.
- **Getting hurt:** `Player::got_hit` sets `ticks_since_hurt` (advanced by `Game` each tick). `Game::camera_shake()` gives a fading, alternating offset for `SHAKE_TICKS` (12), which `update_camera` puts in `Camera::shake` (world pixels added to the view only). The HUD heart pops on the hurt tick. The player is **not** knocked back (tried in f685c4e, removed after play-testing: it felt bad).
- **Particles** (`state/particles.rs`): single-pixel squares with gravity that bounce off tiles and disappear all at once (no alpha fade: pixel art). Kept few and low (play-testing said more looked like fireworks). `Game::particles` updates them every tick and `draw_world` draws them after the enemies. They have **their own RNG** (game seed ^ `PARTICLE_SEED_SALT`), so cosmetic particles never change the game's random numbers. Entities return an `Effect` (`WoodChips`, `LandingDust`, `Dirt`, `Burst`) in their result enum (`PlayerUpdateResult::Effect`, `ItemInteractionResult::Effect`, `EnemyUpdateResult::Effect`) and `Game` emits it. Uses: a broken crate, landing at `LANDING_DUST_MIN_VY` (0.19, a fall of 3+ tiles; a full jump lands at 0.17), a burrower digging underground or coming up, not going back down its hole (every `DIRT_EVERY_TICKS`), and a burst in `Enemy::particle_colors()` when an enemy dies. Colors come from the sprites.
- **Sprite flash:** `Sprite::flash` (0..1) makes a sprite white; `DrawList::flash_since(start, f)` flashes everything an entity drew. The renderer passes it as vertex RGB above 1, which the sprite shader mixes towards white (values up to 1 multiply as before, so normal drawing is unchanged).
- `enemies/`: the `Enemy` trait (`common.rs`) and `Bat`, `Slime`, `Worm`, `Burrower`, `CeilingBat`. Each has its own state enum and an `AnimationHandler`. `Enemy::update` gets the player's bounding box, for enemies that react to the player. To add an enemy: implement `Enemy`, add a variant to `ObjectTemplateType` and `ObjectTemplate::as_object/get_texture_index` (`map_like/common.rs`), and add a sprite plus a UI icon (`ui_sprite_creator.py`) in the editor's `enemy_icons()` (`debug_menu/editor.rs`; the tool and the level table's column both use it).
- **Ceiling bat** (`enemies/ceiling_bat.rs`, 2 health, ASCII `c`): first flies straight up to the ceiling, which becomes its home, and hangs there asleep. When the player's center is below it, within `WAKE_RANGE_X` (1.5 tiles) sideways and `WAKE_RANGE_Y` (7) down, with a clear line of sight (no solid tiles in between), it shivers for `SHIVER_TICKS` (30; the tell: eyes open and a 1 px jitter), then swoops in a parabola: lowest at the player's position when it **started shivering** (at least `SWOOP_MIN_DX` sideways), after `SWOOP_HALF_TICKS` (36), back up at the same height on the other side. Any collision ends the swoop. It then flies home at `RETURN_SPEED` and rests for `REST_TICKS` (60) before it can wake again. A player who keeps walking gets away; one who stands still gets hit. A swing or stomp sends it home; a **thrown item** makes it swoop at the player at once (`Provoked`: after the hit's knockback, no tell, no range or sight check; long swoops are slowed to `SWOOP_MAX_VX`). 20 immunity ticks after a hit. Contact damage 1, also while hanging.
- `item.rs`: `Item` + `ItemType` (Coin, stones, Box, GreenProjectile). Boxes break into 3-5 coins when swung (or hit hard by another item). The coins fly away from the player (the way they face, `handle_being_swung(dir, ..)`), mostly sideways, landing from the player's feet up to about 1.6 tiles ahead, with a hop of up to about half a tile (`COIN_POP_VY`, `COIN_POP_FORWARD_VX`); the first can be collected after `SPAWNED_COIN_PICKUP_DELAY` (8) ticks and each further one `SPAWNED_COIN_PICKUP_STAGGER` (5) ticks later, so they're collected one by one. GreenProjectile is the burrower's attack (it spits one towards the player).
- `animation_handler.rs`: generic `AnimationHandler<T: AnimationConfig>`. A state maps to (start frame, end frame, ticks per frame, loop, reverse) in the atlas.
- `common.rs`: `BoundingBox` (position, size **and velocity** `vx/vy`), `Pos`, `Dir`, `Health`.

### Map (`src/state/map_like/`)
- `MapLike` trait: tile queries (`get_at`, `is_solid_at_tile`, `is_ladder_at`, `is_platform_at`, `overlaps_solid`, …). It is implemented by `Room` and `GameMap`.
- Tiles: `BaseTile` (NotPartOfRoom, Empty, Stone, Wood; everything except Empty is solid) + `OverlayTile` (Ladder, Platform, LadderPlatform, StartDoor, ExitDoor).
- `Room` (`room.rs`): serde JSON in `rooms/r_NNN.json` (new rooms get the next free number). It holds base and overlay tiles, its position, `doors: Vec<RoomDoor>`, `object_templates` (enemy spawns) and `disabled`. `Room::load_rooms_from_folder()` reads `rooms/`. The editor saves here too. **Disabled rooms are skipped by the map generator**; the checkbox in the editor's level list toggles the flag (it saves only the flag to that room's file, never the edited room). The level list is a table (`egui_extras::TableBuilder`) with one column each for the start and exit door and every enemy type, plus a "Doors" column (one 16 px square with a small arrow on each side that has a room-to-room door; sorts by how many sides), so similar rooms line up; clicking a column header sorts by it (again: reversed); only the sorted column shows an arrow, drawn over the header so column widths never change. `DebugMenu` tracks the open room by file name (`current_room_file`), so sorting doesn't change it.
- `Room::from_ascii(x, y, &[rows])` builds a room from ASCII art (see its doc comment for the characters). Use it in tests.
- `GameMap::new_random(&rooms, rng, room_count)` (`game_map.rs`): ignores disabled rooms, starts from the **first** room that has a StartDoor, then attaches rooms without a start or exit door, door to door, until there are `room_count - 1`. Then it attaches one **exit room** (a room with an ExitDoor, e.g. `r_011.json`) **last**, and not to the start room, so it is a dead end with nothing behind it (the future boss room). **Compact maps:** each attempt (`try_attach_room`) picks the room to add **uniformly at random** (so no room or kind of room is favoured), then lists all its valid placements (`placements_for`: a not yet used door of a placed room, an opposite door of the new room, no overlap; rooms may share identical wall tiles) and scores each with `placement_cost(old_size, new_size)` on the map's bounding box: the relative area growth (a room inside the bounding box costs 0) plus `ASPECT_PENALTY` (5) per unit of aspect ratio beyond `ASPECT_LIMIT` (2:1; inside 1:2..2:1 only the area counts). It picks randomly among the placements within `PLACEMENT_COST_TOLERANCE` (0.05) of the cheapest, for variety. The exit room is placed the same way. A room with no valid placement is a failed attempt; when every candidate has failed since the last added room, the generator stops early (else max 1000 attempts in total). `cargo run --example map_stats` prints size, aspect, fill and room usage over many seeds (`-- --show N` draws game seed N's map as ASCII); `tests/content.rs` checks that rooms are used about equally and maps stay roughly square. Unused doors of a room stay walls. `GameMap::exit_pos()` finds the exit. It then flattens everything into one tile grid (`rebuild_tile_cache`). `GameMap::from_single_room(room)` makes a one-room map. `MapDoor` is a door between rooms, with animation and temporary closing. Doors are currently **always open** (see the `TODO: TEMP` in `Game::update`).
- Coordinates: world units are **tiles** (1.0 = one tile = 16 px, `state::common::TILE_SIZE`). Positions are f32, tile indices i32, and y grows downward.

### Physics (`src/physics.rs`)
- `integrate_kinematic(map, bb, gravity)`: per-axis sweep (X then Y) with bisection against `overlaps_solid`. Returns a new bb plus `on_bottom/top/left/right`. GRAVITY = 0.007 tiles/tick², terminal velocity 0.9.
- `check_and_snap_platforms` (one-way platforms) and `check_and_snap_hang` (ledge grab).

### Rendering (`src/render/`, `src/minimap.rs`, `src/camera.rs`)
- **Game state describes, the renderer draws.** Entities fill a `DrawList` (`state/draw.rs`: `Sprite`, rectangles, rotated rectangles, health bars; coordinates in tiles) in their `draw(&self, out: &mut DrawList)` methods. Nothing in `state/` imports `render`. Use `Sprite::around(name, frame, &bb)` for the usual sprite with a 1 px border around a bounding box.
- `DrawableGameState` (`render/game.rs`): `draw_world` (doors, items, enemies; before the player), `draw_world_top` (after the player: enemy health bars), `dark_tiles` (which tiles the dark overlay covers), `update_and_draw_minimap` and `hud` (a `Hud` description: coin counter, floor, game over; the renderer lays it out).
- `Renderer::draw` (`render/mod.rs`) fixes the frame order: tiles, then the world `DrawList` (overlay tiles, `draw_world`, player, `draw_world_top`), then the dark overlay, then the HUD (health and coin counters and the floor in the top left, minimap, game over screen). Everything in one stage is drawn **in submission order**, so later items are on top.
- `QuadBatch` (`render/batch.rs`) collects quads with per-vertex color and splits them into texture segments (one draw call per texture change). Colored rectangles use a 1x1 white texture. Indices are `u32`. `GpuMesh` grows (and frees) its buffers as needed; each buffer is uploaded at most once per frame.
- Two shaders (`render/shaders.rs`): **sprite** (texture times vertex color; also rectangles and the HUD) and **tile** (magenta pixels in `tilemap16.png` show a repeating 64x64 region of `tile_backgrounds.png`, anchored to the world). The atlas has no magenta pixels.
- Tiles use a **dual-grid** autotiling system (`render/tiles.rs`: `TileMesh::push_layer`, `DUAL_GRID_UV_TABLE`). All layers (`TileLayer`: background, not-part-of-room, stone, wood) go into one mesh, which is **cached**: it covers the visible area plus `CACHE_MARGIN` cells and is rebuilt only when the camera leaves that area or `MapLike::tile_revision()` changes. **Any new code that changes tiles must renew the revision** (`new_tile_revision()`; `Room` does it in its mutating methods, `GameMap` in `rebuild_tile_cache`). The revision comes from a process-wide counter and never affects game logic.
- The "dark" overlay hides rooms other than the current one and animates during room transitions (`DrawableGameState::dark_tiles`). It is rebuilt every frame.
- `Camera` owns the view math (`view`, `view_proj`, `screen_proj`, `visible_world_px`, `screen_to_tile`, using `glam`). The camera center is pixel-snapped. It lerps smoothly towards a target (`slowly_follow`); the zoom is a free value (pixel-perfect output is a README TODO).
- `Minimap`: built as a CPU pixel image and uploaded only when the room changes (`Renderer::set_minimap_image`, drawn with `draw_minimap_image`). `minimap_cell` classifies each tile of a visited room (stone/wood wall, or open space with a door, ladder, platform or start door; current room or not), and `paint_cells` draws a 4x4 px cell per tile (`CELL`) from `assets/minimap_tiles.png`. Walls get an edge (grass on top) on each side facing open space. **Unexplored doors** (`unexplored_doors`: a visited room on one side, an unvisited one on the other) get markers on a separate layer of the same size (`paint_markers`, its own texture): a red arrow in the hidden tile just behind the door, pointing into the unvisited room. The arrow is one tileset cell drawn pointing right; `Tileset::paint_turned` mirrors or rotates it. The big map leaves a `BIG_MAP_MARGIN` around the visited rooms so the arrows fit. The markers are static on the corner map and pulse on the big map (`marker_pulse`: full, fading to 25 % and back once a second, starting when M is pressed), timed by `Game::ticks` (a presentation-only tick count, passed in `MinimapInput`). The big map snaps to a whole number of screen pixels per minimap pixel and the corner view is 1:1, so the pixel art stays crisp. It sits on a dark, framed panel and supports zooming.

### Sound (`src/sound_handler.rs`)
- `SoundPlayer` trait: `play(sound)` and `play_note(sound, note)` (the `note`-th note of a rising major scale, up to one octave; used for streaks). Implementations: `SoundHandler` (real audio), `NullSound` and `RecordingSound` (for tests; `played()` returns the requested sounds in order, `requests()` includes the notes, `Sim::notes(sound)` lists them).
- The `define_sounds!` macro maps the `Sound` enum to file names in `assets/sounds/src/<name>.wav`. At startup, `SoundHandler` decodes them (`hound`) and **resamples** each into 7 pitch variants in memory (a higher pitch is also shorter, like tape speed). `play()` picks a random variant at a random volume. Per-sound pitch and volume ranges, and which sounds get scale notes, are in `Sound::variation`. A file that fails to load prints `Sound not loaded: ...` and that sound is silent.
- **Same-tick stagger:** if the same sound is requested again in a tick, the extra ones are delayed 4 ticks each (`Stagger`, in order). `Stage` calls `SoundHandler::end_tick()` after every tick.
- **Coin counter:** `Game::coins` counts collected coins. The HUD counter pops (grows 25% and shrinks back over `COUNTER_POP_TICKS`) on the tick a coin is collected, using `Game::ticks_since_coin()`.
- **Coin streak:** coins don't play their own sound; `Game` counts a `CoinStreak` and calls `play_note(CollectCoin, n)`. A coin within `COIN_STREAK_TICKS` (30) of the previous one plays the next note; otherwise it starts again at 0.
- Sound files are third-party, used with permission and must not be redistributed (`assets/sounds/README.md`).

### Assets
- **HUD text:** `Renderer::draw_hud_text` uses the `font` sprite (3x5 glyphs with a 1 px outline in 5x7 frames: frames 0-9 are digits, 10-35 are A-Z; other characters are spaces). `draw_hud_sprite` draws any atlas frame on the HUD. `Renderer::draw_counter` draws a 5x5 icon (`heart`, `coin`) plus a number in a row of the top left corner; the player's health is a heart counter (there is no health bar). HUD art is drawn at `HUD_SCALE` (4) screen pixels per art pixel.
- Sprites are edited as `assets/sprites/*.aseprite` and packed into `assets/atlas.png` + `assets/atlas.json` with the aseprite CLI (command in README.md; `--shape-padding 1` leaves a transparent pixel between frames, so the free zoom can't bleed neighbouring frames into a sprite's edge). `AtlasInfo` keys frames by (name, frame index), parsed from `"<name> <n>.aseprite"`. A missing sprite logs "Sprite not found" and draws a 1x1 rect.
- `ui_sprite_creator.py` (PIL) cuts editor icons from the atlas into `assets/ui_sprites/` (run it with `uv run --with pillow python ui_sprite_creator.py`; it rewrites every icon, so commit only the ones you meant to change).
- The minimap tileset is `assets/minimap_tiles.aseprite` (not part of the atlas; the layout is documented on `Tileset` in `minimap.rs`). Export it with `aseprite -b assets/minimap_tiles.aseprite --save-as assets/minimap_tiles.png`. The PNG is embedded with `include_bytes!`.
- aseprite and ffmpeg are not necessarily installed on the dev machine. Check before relying on them.

## Determinism (important)
Game logic must give identical results for the same seed and inputs, on every platform (macOS on ARM locally, Linux on x86 in CI).
- **Randomness:** only through `ctx.rng` / a `&mut GameRng` (ChaCha8). Never `rand::rng()` in game logic. The audio layer (`sound_handler.rs`: variant and volume choice, resampling math) is the exception, because it doesn't affect state.
- **Float math:** `+ - * /` and `sqrt` are fine. `sin`, `cos`, `atan2`, `powf`, `exp` and similar are platform-dependent and **banned by `clippy.toml`** (`disallowed-methods`). Use `libm::sinf` and friends, or avoid them (see `random_unit_vector` in `state/common.rs`). `render/` and `sound_handler.rs` are exempt.
- **No iterating `HashMap`/`HashSet`** in game logic; the order is random per run. Use `Vec` or `BTreeMap`/`BTreeSet`. Lookups and inserts are fine.
- **No wall-clock time** in game logic. Count ticks.

## Testing
Four kinds of tests, all headless and run in CI by `cargo test --all-targets`:

- **Unit tests** live next to the code (`#[cfg(test)] mod tests`).
- **Gameplay tests** (`tests/gameplay/`): the whole game simulated tick by tick with scripted input through `Sim` (`src/sim.rs`).
  ```rust
  let mut sim = sim_in(&["#####", "#S..#", "#####"]);   // tests/gameplay/common.rs
  sim.press(Key::Right).run(30);            // 1 tick = 1/60 s
  sim.tap(Key::Jump);                       // press for exactly one tick
  sim.run_until(120, |g| g.player.is_on_ground());
  assert!(sim.sounds().contains(&Sound::Jump));
  ```
  - `player.rs`: movement (walk, jump heights, coyote time, ladders, platforms, ledge hang). `interactions.rs`: enemies, items, doors and rooms. `floors.rs`: the exit door, the next floor and game over. `combat.rs`: damage boxes, stomps, the swing, hitstop, knockback, flash, and getting hurt (shake, heart pop). `particles.rs`: which events make particles. `enemies.rs`: enemy behaviour (the ceiling bat). `item_hits.rs`: stones and crates hurting the player (drop heights, the thrower guard, a throw off the wall and ceiling). `dropping.rs`: where the carried item is held and where a dropped one starts and lands (no jump from the held spot, over a ledge, at a wall).
  - **Custom harness** (`harness = false`, `tests/gameplay/main.rs`, using `libtest-mimic`). Tests are plain `fn`s with no `#[test]`; **register each new test in its module's `tests()` list** (an unlisted one is dead code and fails clippy). New modules go in `all_tests()` in `main.rs`.
  - Create sims with `Sim::from_builder(..)` (as `sim_in` does) and change the game **only through input**. Every sim is recorded and replayed after the test; if the replay ends elsewhere, the test fails. That keeps the game deterministic and makes `--watch` exact.
  - `#[ignore]` doesn't apply here. For a known, not-yet-fixed gameplay bug, leave the test out of `tests()` with a `// known bug: ...` comment and `#[allow(dead_code)]`.
  - Filter by name: `cargo test --test gameplay -- ledge`.
  - **Watch them:** `cargo test --test gameplay -- --watch [filter] [--speed N]` runs the tests, then replays them in a window (default 4x; Space pause, `.` step, `+`/`-` speed, R restart, N/P next/previous, Esc quit). Failed tests stop at the failure and show the message. This is for the user; it needs a display.
  - Test output isn't captured by this harness, so any `println!` in game code shows up in the output.
- **Content tests** (`tests/content.rs`): every room in `rooms/` is valid, and map generation works for 200 seeds (valid maps, every room used about equally, roughly square maps). Run them after editing rooms.
- **Script tests** (`tests/scripts.rs`): every script in `scripts/` parses and runs.

Tips:
- Measure before asserting: write a throwaway probe test that prints values, then pick thresholds from real numbers. Delete the probe afterwards.
- For unit tests, a known, not-yet-fixed bug gets `#[ignore = "known bug: ..."]` (run them with `cargo test -- --ignored`).
- The game logic runs headless. `Renderer::new()` needs a window; `Renderer::with_backend(render::headless::headless_gl_context()?)` renders without one (macOS only, offscreen targets only).

## Tools

### Input scripts (`src/script.rs`, `scripts/*.txt`)
Text files that set up a game (`seed`, `items on|off`, `map random | room <file> | ascii … end`, `player x y`) and play input: each line `<ticks> [keys…]` holds exactly those keys (`left right up down jump swing`). `snap <name>` marks a point. The format is documented at the top of `src/script.rs`.
```sh
cargo run --example run_script -- scripts/jump_demo.txt   # headless; prints player state at each snap
```
Use it to check a scenario quickly or reproduce a bug. In code: `Script::load(path)?.build_game()?`, then `sim.run_script(&script, |sim, snap_name| ...)`.

### Visual checks (screenshots and sprites)
You can look at PNGs with the Read tool. Use these to check rendering, UI and sprite changes:
```sh
cargo run --example capture -- scripts/jump_demo.txt            # PNG at every snap -> target/claude/shots/jump_demo/
cargo run --example capture -- scripts/jump_demo.txt --every 10 # plus every 10 ticks (animations)
cargo run --example capture -- scripts/jump_demo.txt --big-map  # big map (as if M were held) instead of the corner minimap
cargo run --example sprite_sheet -- list                        # sprite names and frame counts
cargo run --example sprite_sheet -- character 0-7               # enlarged frames -> target/claude/sprites/character.png
```
- Capture plays the script with **one tick per rendered frame** (no wall-clock time), so the same script always gives byte-identical screenshots. It renders into an 800x600 offscreen texture (`Renderer::set_render_target`) on a windowless OpenGL context (`src/render/headless.rs`, CGL), so **no window opens**. The egui debug window is not included.
- It is **macOS only** for now (other platforms print an error; surfaceless EGL could add Linux and CI). It uses miniquad's OpenGL backend; `texture_read_pixels` is unimplemented in miniquad's Metal backend. Never begin miniquad's default pass on the headless context: it asks the (missing) window for its size.
- To check a scene, write a small script (ASCII map + inputs + `snap`) in `target/claude/`, capture it and look at the PNGs.
- **Rendering refactors:** captures are byte-identical for the same script, so compare before and after pixel by pixel. Build the old code from `git archive <commit> | tar -x -C target/claude/old`, run `capture` there with `CARGO_TARGET_DIR=../oldtarget` and `--out ../before`, run it again on the new code, and diff the PNGs. Use `--every N` on a random-map walk through doors to cover room transitions (the dark). Seed 3, `300 left` then `600 right`, crosses a door and comes back.
- Sprite edits: edit `assets/sprites/*.aseprite`, re-export the atlas with the aseprite CLI (README.md; `aseprite` is on PATH), then use `sprite_sheet` and a capture to review.

## How to develop a feature
1. **Agree on the plan first.** The user likes to discuss and agree before work starts: describe the approach, open questions and trade-offs, then wait for a go-ahead. Ask when a change would alter existing game behaviour.
2. **Understand the current behaviour.** Read the code. Measure with a throwaway probe test (prints values, deleted afterwards) or `run_script`, rather than guessing numbers.
3. **Write or extend tests.** Where tests go:
   | Change | Test |
   |---|---|
   | Player movement, physics, controls | gameplay test in `tests/gameplay/player.rs` |
   | Enemies, items, combat, doors, rooms | gameplay test in `tests/gameplay/interactions.rs` (or a new module) |
   | New room content, map generation | content tests (`tests/content.rs`) cover it; extend them for new rules |
   | Pure logic (parsing, geometry, helpers) | unit test next to the code |
   | Rendering, UI, sprites, animations | no automated test; check visually with `capture` / `sprite_sheet` and look at the PNGs |
   - Test the edges, not just the happy path: the last tick something works and the first tick it doesn't, both directions (left/right), and the negative case (what must *not* happen).
   - Use `Room::from_ascii` scenes that isolate the behaviour. Pick thresholds from measured values, with a small tolerance.
4. **For a bug fix,** first write a test that reproduces the bug and confirm it **fails** on the old code, then fix it and confirm it passes.
5. **Implement.** Keep game logic deterministic (see Determinism) and follow the existing patterns (result enums, `UpdateCtx`, the "add an enemy" checklist).
6. **Check:** `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`. For anything visible, capture screenshots and look at them. Smoke-run the game when touching the main loop or rendering (`cargo run`, check the log for panics).
7. **Update docs:** the README TODO list, and this file when architecture, tools or conventions change. Record new quirks or design decisions under "Known issues and design decisions".
8. **Commit** (see Conventions). The user can watch the new gameplay tests with `cargo test --test gameplay -- --watch <filter>`.

## Known issues and design decisions
Found while writing tests; keep this list current.
- **Ladder and ledge jumps always rise ~1 tile**; holding jump doesn't make them higher (only ground jumps get the extra rise frames). Intended.
- **Pressing jump while holding up on a ladder is ignored** (the jump-off needs up released). Not pinned by a test.
- **Ladder climbing ignores collisions**, so the head can end up to one climb step (0.06 tiles, under a pixel) inside the ceiling. Harmless; the test allows it.
- **Doors are always open** (`TODO: TEMP` in `Game::update`); the "closed until enemies are dead" logic is disabled.
- **The carried item is drawn while the player blinks** invisible after being hurt.
- **Character sprite frame 21** isn't used by any animation.
- The game's very first frame is drawn before the first tick, so it's all dark. One frame at startup; left as is.
- **The exit door uses the start door's minimap icon** (TODO in `minimap.rs`). The generator starts from the **first enabled** room with a start door: r_008 now (r_007, the old start room, is disabled).
- `coin.rs` is dead code (not in `state/mod.rs`).
- **Free camera zoom, not pixel-perfect:** the zoom fits the room and animates, so art pixels are rarely an integer scale and can shimmer. Kept on purpose for now; the fix (low-res target, integer upscale) is a README TODO.
- **`tile_revision` is a process-wide counter**, not game state. It only invalidates the renderer's tile cache; game logic must never read it.
- **The editor isn't covered by `capture`** (it only plays scripts in a `Game`), so editor drawing (doors, enemy spawn icons, live tile edits) has to be checked by hand.

## Conventions
- Small, focused changes. Keep the game behaving the same unless the change is meant to alter it.
- Commit each finished step as its own small commit once the checks above pass. **Push only when the user asks.** The remote uses SSH.
- Keep the README TODO list up to date when features land.
