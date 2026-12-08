# Platosku 2

A 2D platformer prototype written in Rust (edition 2024). It is a hobby project, somewhere between tinkering for fun and a small finished game: a roguelike run of floors made of rooms. The game is built on **miniquad** (window, GL and input), with **egui** via egui-miniquad for the debug and editor UI and **quad-snd** for audio.

## Commands

```sh
cargo run                                   # run the game (800x600 window); must run from repo root (assets are loaded by relative path)
cargo run -- r_NNN [--variant N] [--seed N] # play one room from the editor (Edit, Play, R); for tuning enemies and rooms
cargo test --all-targets                    # tests
cargo fmt --all -- --check                  # CI checks formatting
cargo clippy --all-targets -- -D warnings   # CI fails on ANY clippy warning
```

CI (`.github/workflows/`) runs check, fmt, clippy (with `-D warnings`) and test on Ubuntu. Before you finish a change, run fmt, clippy and test the same way CI does.

The game prints `Game seed: N` at startup; that output is normal. Frame times (update, draw, egui, the rest of the frame against the 16.7 ms budget) are in the **Frame times** overlay: F3 or the Debug window's checkbox (`debug_menu/frame_stats.rs`). Use `Game::new_with_seed(N)` to reproduce a run (the game over screen shows the seed too).

Put temporary files (logs, screenshots, scripts) in `target/claude/`, which is gitignored.

## Docs
- **This file:** architecture, conventions, tools. Keep it to "where things are and how we work"; it is read at the start of every session.
- **`docs/mechanics.md`:** the rules and reasons behind each system that the code doesn't make obvious: why a mechanic works the way it does, decisions from play-testing, how systems interact (combat feedback, items, spikes, rooms and variants, map generation, editor, rendering and sound details). Not a retelling of the code: no step-by-step of what a function does, no lists of constants. Read the section for the system you change, and update it when a rule or a reason changes.
- **`docs/known-issues.md`:** known quirks and design decisions. Add what you find; remove what you fix.
- **`docs/editor-checklist.md`:** how to check editor changes.
- **`docs/handoff/`:** notes between sessions. **Start with `roadmap.md`** (direction, decisions, what's next) and the file for the step you're working on.

Keeping the docs useful:
- **Docs describe the current state, not history.** Git keeps the history: no "done" lists, per-change dates or measurement logs. A change that makes a sentence false (a renamed constant, a deleted room) fixes that sentence in the same commit.
- **Handoff files are for open work.** When the work is merged, move what still matters (behaviour to `mechanics.md`, decisions and next steps to `roadmap.md`) and delete the file or cut it down to its open questions.
- **Project status and the user's decisions go in `roadmap.md`, not in Claude's memory**, so the user can review them in PRs. Memory is only for how the user likes to work.
- **Docs don't name rooms.** Rooms are content the user edits, deletes and adds all the time. To find rooms with an enemy, a variant or door layers, look at the room files or the editor's level list (filter by enemy); examples use `r_NNN`.

## Project layout
- `src/main.rs`: the game binary (window, input, debug UI). Everything else is in the library (`src/lib.rs`), so tests and tools can use it.
- `src/state/`: game logic (player, enemies, items, map, rooms, spikes, particles). Must stay deterministic and free of rendering (see Determinism).
- `src/physics.rs`, `src/render/`, `src/minimap.rs`, `src/camera.rs`, `src/sound_handler.rs`, `src/atlas_info.rs`, `src/debug_menu/` (egui editor, debug UI, room play).
- `src/sim.rs` (headless simulation for tests), `src/script.rs` (input scripts), `src/watch.rs` (replay window for gameplay tests).
- `tests/`: gameplay, content and script tests. `examples/`: `run_script`, `capture`, `sprite_sheet`, `map_stats` (see Tools).
- `rooms/*.json`: room content (made with the in-game editor). `scripts/*.txt`: example input scripts. `assets/`: sprites, atlas, sounds.

## Architecture

### Main loop (`src/main.rs`)
- `Stage` implements miniquad's `EventHandler`. It owns `state: Box<dyn FullGameState>` (`Game` or `Editor`), `InputState`, `Renderer`, `Camera`, `SoundHandler` and `DebugMenu`.
- **Fixed timestep:** `update()` accumulates real time and runs `state.update(...)` plus `state.update_camera(...)` at exactly 1/60 s per tick. Frame time is capped at 0.1 s. Rendering is uncapped and separate (`draw()`).
- `InputState` is a plain struct with booleans. Key events set `left/right/up/down/*_held`. The edge-triggered `jump_pressed` and `swing_pressed` are set on key-down and **cleared after each tick**.
- Keys: arrows move, **Z** jumps, **X** swings, throws or picks up (with Down: drop, throw down or pick up), **M** shows the big map, **Up** in front of the exit door goes to the next floor, **F3** toggles the frame-time overlay.
- The egui "Debug" window switches between Game and Editor (`Game::new()` regenerates the map). The editor's **Play** runs the open room as a real game (`debug_menu/play.rs`, `Stage::playing`; R restarts, Edit goes back).

### State (`src/state/`)
- `GameState` trait (`game_state.rs`): `update(input, &dyn SoundPlayer)`, `update_camera`, accessors for player and map. No rendering dependencies. `FullGameState` = `GameState + DrawableGameState (render/game.rs) + GameStateDebugMenu (debug_menu/)`.
- **`UpdateCtx`** (`update_ctx.rs`): `{ sound: &dyn SoundPlayer, rng: &mut GameRng }`, passed to every entity update. Add new cross-cutting services here instead of new parameters.
- **Result-enum pattern:** entities don't mutate the world directly. They return `Vec<...Result>` (`PlayerUpdateResult`, `EnemyUpdateResult`, `ItemInteractionResult`) and `Game::update` applies them. Follow this pattern for new interactions. Cosmetic effects go the same way (`Effect` in the result enums; particles have their own RNG).
- **Constructing games:** `Game::new()` (random seed, printed), `Game::new_with_seed(seed)`, or for tests `Game::builder().seed(..).single_room(room).player_pos(x, y).item(ItemType::LargeStone, x, y).carried_item(ItemType::SmallStone).build()` (`item`: centered at `(x, y)`; `carried_item` replaces the starting crate, `empty_handed()` removes it). `MapSetup` = `RandomFromFolder` | `Random(Vec<Room>)` | `SingleRoom(..)`.
- `Game`: player, `GameMap`, `items`, `enemies`, room tracking (current/previous room for the camera and the "dark" transition), `Minimap` (presentation state), the `GameRng`, the floor and the seed. `Game::update` does all interactions: doors, player, items, enemies (only those in the current room), stomps and contact damage, spikes, room changes, the next floor.
- `Editor`: a single `Room` (with its variants) plus a test player that only moves around. `Editor::load_room` opens a room. The open room is **autosaved** when it changed (`GameStateDebugMenu::autosave`, `Room::save_json_if_changed`). Cmd+Z / Cmd+Shift+Z **undo and redo** its edits (`state/edit_history.rs`, see `docs/mechanics.md`).
- `player.rs`: the `PlayerState` state machine (`Normal`, `Swinging`, `Hanging`, `OnLadder`, `Dead`), the carried item and dropping. `enemies/`: the `Enemy` trait (`common.rs`, including `HitFeedback`) and `Bat`, `Slime`, `Worm`, `Burrower`, `CeilingBat`, `Spitter`, `Mimic`, `Snake` (made of parts that each take hits: `Enemy::parts`). `item.rs`: `Item` + `ItemType` (weights, throws, knockback, crates, hurting the player). `spikes.rs`: the spike rule. `snake_layout.rs`: the editor's snake optimizer. `particles.rs`, `floor.rs` (`FloorConfig`), `animation_handler.rs`, `common.rs` (`BoundingBox` with position, size **and velocity**, `Pos`, `Dir`, `Health`).
- **Adding an enemy:** implement `Enemy` in its own file under `enemies/` (plus its `mod` line), add a variant to `ObjectTemplateType` (at the end, `map_like/common.rs`) and **one row in `enemies/registry.rs`** (`ENEMIES`: ASCII letter, sprite name, whether it's in the editor, constructor). Spawning, the editor's tool and level-table column, and test rooms all read that row. Add its sprite to the atlas; the editor icon is cut from the sprite's frame 0 at runtime (`debug_menu/icons.rs`). Gameplay tests go in a new module, listed in `all_tests()`. A placeable item: an `ObjectTemplateType` variant mapped in `item_type()`, plus an icon in `item_icons()` (`debug_menu/editor.rs`).

### Map (`src/state/map_like/`)
- `MapLike` trait: tile queries (`get_at`, `is_solid_at_tile`, `is_ladder_at`, `is_platform_at`, `is_spikes_at`, `overlaps_solid`, …), implemented by `Room` and `GameMap`.
- Tiles: `BaseTile` (NotPartOfRoom, Empty, Stone, Wood; everything except Empty is solid) + `OverlayTile` (Ladder, Platform, LadderPlatform, StartDoor, ExitDoor, Spikes, LadderSpikes). New enum variants go at the end (room JSON stores the names).
- `Room` (`room.rs`): serde JSON in `rooms/r_NNN.json`. Base and overlay tiles, position, `doors`, `object_templates` (enemies and items with a spawn `chance`), `variants` (`variant.rs`: changes painted over the room's inside, each there half the time), door `layer`s (added when the door is connected), `flippable` (`flip.rs`: `Room::flipped` mirrors it left-right) and `disabled`. `Room::from_ascii(x, y, &[rows])` builds a room from ASCII art for tests (characters in its doc comment).
- `GameMap::new_random(&rooms, rng, room_count)` (`game_map.rs`): a start room, then uniformly chosen rooms (with their variants rolled) placed where they grow the map's bounding box least, then the exit room last. After each room, generated **connector rooms** (`connector.rs`, `Room::connector`) join free doors around holes, making loops. `GameMap::from_single_room`. `MapDoor`: doors between rooms (always open for now); `GameMap::links` the rooms each joins.
- Details (chances, variant rules, generator scoring): `docs/mechanics.md`.
- Coordinates: world units are **tiles** (1.0 = one tile = 16 px, `state::common::TILE_SIZE`). Positions are f32, tile indices i32, and y grows downward.

### Physics (`src/physics.rs`)
- `integrate_kinematic(map, bb, gravity)`: per-axis sweep (X then Y) with bisection against `overlaps_solid`. Returns a new bb plus `on_bottom/top/left/right`. `GRAVITY` and terminal velocity are constants there.
- `check_and_snap_platforms` (one-way platforms) and `check_and_snap_hang` (ledge grab).

### Rendering (`src/render/`, `src/minimap.rs`, `src/camera.rs`)
- **Game state describes, the renderer draws.** Entities fill a `DrawList` (`state/draw.rs`: `Sprite`, rectangles, rotated rectangles, health bars; coordinates in tiles) in their `draw(&self, out: &mut DrawList)` methods. Nothing in `state/` imports `render`. `Sprite::around(name, frame, &bb)` is the usual sprite with a 1 px border around a bounding box; `Sprite::flash` makes it white.
- `DrawableGameState` (`render/game.rs`): `draw_world` (doors, items, enemies, particles; before the player), `draw_world_top`, `dark_tiles`, `update_and_draw_minimap` and `hud` (a `Hud` description; the renderer lays it out).
- `Renderer::draw` (`render/mod.rs`) fixes the frame order: tiles, the world `DrawList`, the dark overlay, then the HUD. Within a stage, later items are on top.
- Tiles use a cached **dual-grid** mesh (`render/tiles.rs`). **Any new code that changes tiles must renew the revision** (`new_tile_revision()`; `Room` does it in its mutating methods, `GameMap` in `rebuild_tile_cache`), or the old tiles stay on screen.
- `Camera` owns the view math (using `glam`); it lerps towards a target (`slowly_follow`) with a free zoom. `Minimap` is a CPU pixel image from `assets/minimap_tiles.png`, uploaded when the room changes.

### Sound (`src/sound_handler.rs`)
- `SoundPlayer` trait: `play(sound)` and `play_note(sound, note)`. Implementations: `SoundHandler` (real audio), `NullSound` and `RecordingSound` (tests).
- `define_sounds!` maps the `Sound` enum to `assets/sounds/src/<name>.wav`, resampled into pitch variants at startup.
- Sound files are third-party, used with permission and **must not be redistributed** (`assets/sounds/README.md`).

### Assets
- Sprites are edited as `assets/sprites/*.aseprite` and packed into `assets/atlas.png` + `assets/atlas.json` with the aseprite CLI (command in README.md; `--shape-padding 1` keeps neighbouring frames from bleeding). `AtlasInfo` keys frames by (name, frame index), parsed from `"<name> <n>.aseprite"`. A missing sprite logs "Sprite not found" and draws a 1x1 rect.
- `ui_sprite_creator.py` (PIL) cuts the tile, door and item editor icons from the atlas into `assets/ui_sprites/` (enemy icons are cut at runtime) (`uv run --with pillow python ui_sprite_creator.py`; it rewrites every icon, so commit only the ones you meant to change).
- The minimap tileset is `assets/minimap_tiles.aseprite` (layout documented on `Tileset` in `minimap.rs`); export it with `aseprite -b assets/minimap_tiles.aseprite --save-as assets/minimap_tiles.png` (embedded with `include_bytes!`).
- HUD text uses the `font` sprite (digits and A-Z) via `Renderer::draw_hud_text`.
- aseprite and ffmpeg are not necessarily installed on the dev machine. Check before relying on them.

## Determinism (important)
Game logic must give identical results for the same seed and inputs, on every platform (macOS on ARM locally, Linux on x86 in CI).
- **Randomness:** only through `ctx.rng` / a `&mut GameRng` (ChaCha8). Never `rand::rng()` in game logic. The audio layer and UI code (e.g. picking a seed for a played room) are the exception, because they don't affect state.
- **Float math:** `+ - * /` and `sqrt` are fine. `sin`, `cos`, `atan2`, `powf`, `exp` and similar are platform-dependent and **banned by `clippy.toml`** (`disallowed-methods`). Use `libm::sinf` and friends, or avoid them (see `random_unit_vector` in `state/common.rs`). `render/` and `sound_handler.rs` are exempt.
- **No iterating `HashMap`/`HashSet`** in game logic; the order is random per run. Use `Vec` or `BTreeMap`/`BTreeSet`. Lookups and inserts are fine.
- **No wall-clock time** in game logic. Count ticks.

## Testing
Four kinds of tests, all headless and run in CI by `cargo test --all-targets`:

- **Unit tests** live next to the code (`#[cfg(test)] mod tests`). A known, not-yet-fixed bug gets `#[ignore = "known bug: ..."]`.
- **Gameplay tests** (`tests/gameplay/`): the whole game simulated tick by tick with scripted input through `Sim` (`src/sim.rs`).
  ```rust
  let mut sim = sim_in(&["#####", "#S..#", "#####"]);   // tests/gameplay/common.rs
  sim.press(Key::Right).run(30);            // 1 tick = 1/60 s
  sim.tap(Key::Jump);                       // press for exactly one tick
  sim.run_until(120, |g| g.player.is_on_ground());
  assert!(sim.sounds().contains(&Sound::Jump));
  ```
  - One module per area: `player.rs` (movement), `interactions.rs` (enemies, items, doors, rooms), `floors.rs`, `combat.rs`, `particles.rs`, `item_hits.rs`, `dropping.rs`, `spikes.rs`, `doors.rs`, and one per enemy (`enemies.rs` is the ceiling bat; `slime.rs`, `burrower.rs`, `spitter.rs`, `mimic.rs`, `snake.rs`). Shared helpers are in `common.rs` (including `room_facing` / `mirror_x` for symmetry tests).
  - **Custom harness** (`harness = false`, `tests/gameplay/main.rs`, using `libtest-mimic`). Tests are plain `fn`s with no `#[test]`; **register each new test in its module's `tests()` list** (an unlisted one is dead code and fails clippy). New modules go in `all_tests()` in `main.rs`.
  - Create sims with `Sim::from_builder(..)` (as `sim_in` does) and change the game **only through input**. Every sim is recorded and replayed after the test; if the replay ends elsewhere, the test fails.
  - `#[ignore]` doesn't apply here. For a known, not-yet-fixed gameplay bug, leave the test out of `tests()` with a `// known bug: ...` comment and `#[allow(dead_code)]`.
  - Filter by name: `cargo test --test gameplay -- ledge`. **Watch them** (for the user; needs a display): `cargo test --test gameplay -- --watch [filter] [--speed N]` (Space pause, `.` step, `+`/`-` speed, R restart, N/P next/previous, Esc quit).
  - Test output isn't captured by this harness, so any `println!` in game code shows up in the output.
- **Content tests** (`tests/content.rs`): every room in `rooms/` is valid in every version and saves back as it was loaded (doors lead out of the room, no enemy or item is placed inside a wall: a hand-dragged object can end up a pixel or two in the floor and get stuck); map generation works for 200 seeds, uses every room about equally and makes roughly square maps. Run them after editing rooms.
- **Script tests** (`tests/scripts.rs`): every script in `scripts/` parses and runs.

### How to write tests
- **Measure before asserting:** write a throwaway probe test that prints values, then pick thresholds from real numbers. Delete the probe afterwards.
- **Test the edges:** the last tick something works and the first tick it doesn't, and the negative case (what must *not* happen).
- **Symmetry:** anything that has a direction (walking, facing, throwing, dropping, ledges, pits) is tested both ways, and the test **asserts that both directions give the same result** (mirrored), not just that each passes on its own. Build the mirrored scene with `room_facing(rows, dir)` and mirror positions with `mirror_x`. A left/right difference is a bug unless it is deliberate and written down in `docs/known-issues.md`.
- **Properties while tuning, numbers once settled:** while a value is still being tuned by play-testing, assert what the feel needs (lands *slightly* ahead: between 0 and 4 px; goes over a ledge at the edge but not 3 px back), not the measured number ± 0.1, so a tuning round doesn't rewrite tests. Pin exact measured numbers once the user is happy with the feel.
- Use `Room::from_ascii` scenes that isolate the behaviour. A test that needs *an* enemy to hit,
  stomp, kill or keep a door closed uses the **test dummy** (ASCII `d`, `enemies/dummy.rs`: stands
  still, `HEALTH` hits, hurts on touch), not a real enemy, so enemy design changes don't break it.

## Tools

### Input scripts (`src/script.rs`, `scripts/*.txt`)
Text files that set up a game and play input. The format is documented at the top of `src/script.rs`:
- Setup: `seed N`, `map random | room <file> [variant N] | ascii … end` (`variant N`: only that variant on), `player x y`, `carry <crate|small_stone|large_stone|coin|none>` (default: a crate), `item <type> x y` (an extra item centered at x, y; repeatable).
- Input: each line `<ticks> [keys…]` holds exactly those keys (`left right up down jump swing`). `snap <name>` marks a point.
```sh
cargo run --example run_script -- scripts/jump_demo.txt   # headless; prints player state at each snap
```
Use it to check a scenario quickly or reproduce a bug (`scripts/items_demo.txt` sets up items). In code: `Script::load(path)?.build_game()?`, then `sim.run_script(&script, |sim, snap_name| ...)`.

### Visual checks (screenshots and sprites)
You can look at PNGs with the Read tool. Use these to check rendering, UI and sprite changes:
```sh
cargo run --example capture -- scripts/jump_demo.txt            # PNG at every snap -> target/claude/shots/jump_demo/
cargo run --example capture -- scripts/jump_demo.txt --every 10 # plus every 10 ticks (animations)
cargo run --example capture -- scripts/jump_demo.txt --big-map  # big map (as if M were held) instead of the corner minimap
cargo run --example capture -- script.txt --big-map --reveal     # ... with every room shown (look at generated maps)
cargo run --example capture -- --editor rooms/                  # the editor's view of every room and version -> target/claude/shots/editor/
cargo run --example capture -- --editor rooms/r_NNN.json --variant 1            # one version (1 = the first variant)
cargo run --example capture -- --editor rooms/r_NNN.json --variant 0 --menu 0   # the base, object 0's menu open (highlighted)
cargo run --example sprite_sheet -- list                        # sprite names and frame counts
cargo run --example sprite_sheet -- character 0-7               # enlarged frames -> target/claude/sprites/character.png
```
- Capture plays the script with **one tick per rendered frame** (no wall-clock time), so the same script always gives byte-identical screenshots. It renders into an 800x600 offscreen texture on a windowless OpenGL context (`src/render/headless.rs`, CGL), so **no window opens**. The egui windows are not included; editor changes also need the manual part of `docs/editor-checklist.md`.
- It is **macOS only** for now (surfaceless EGL could add Linux and CI). It uses miniquad's OpenGL backend; `texture_read_pixels` is unimplemented in the Metal backend. Never begin miniquad's default pass on the headless context: it asks the (missing) window for its size.
- To check a scene, write a small script (ASCII map, `carry`/`item`, inputs, `snap`) in `target/claude/`, capture it and look at the PNGs.
- **Rendering refactors:** captures are byte-identical, so compare before and after pixel by pixel. Build the old code from `git archive <commit> | tar -x -C target/claude/old`, run `capture` there with `CARGO_TARGET_DIR=../oldtarget` and `--out ../before`, run it again on the new code, and diff the PNGs. Use `--every N` on a random-map walk through doors to cover room transitions (seed 3, `300 left` then `600 right`, crosses a door and comes back).
- Sprite edits: edit `assets/sprites/*.aseprite`, re-export the atlas (README.md), then use `sprite_sheet` and a capture to review.

### Map statistics
`cargo run --release --example map_stats` prints map size, aspect, fill, room usage, loops and connectors over many seeds; `-- --show N` draws seed N's map as ASCII. In the game, the debug window's **Show big map** + **Reveal whole map** + **Regenerate map** show one generated map after another. Use it before and after generator or room changes.

## How to develop a feature
1. **Agree on the plan first.** The user likes to discuss and agree before work starts: describe the approach, open questions and trade-offs, then wait for a go-ahead. Ask when a change would alter existing game behaviour.
2. **Understand the current behaviour.** Read the code and the system's section in `docs/mechanics.md`. Measure with a probe test or `run_script` rather than guessing numbers.
3. **Write or extend tests** (see How to write tests). Where tests go:
   | Change | Test |
   |---|---|
   | Player movement, physics, controls | gameplay test in `tests/gameplay/player.rs` |
   | Enemies, items, combat, doors, rooms | gameplay test in the matching module (or a new one) |
   | New room content, map generation | content tests (`tests/content.rs`); extend them for new rules |
   | Pure logic (parsing, geometry, helpers) | unit test next to the code |
   | Rendering, UI, sprites, animations | no automated test; check visually with `capture` / `sprite_sheet` |
   | Editor | `capture --editor` plus `docs/editor-checklist.md` |
4. **For a bug fix,** first write a test that reproduces the bug and confirm it **fails** on the old code, then fix it and confirm it passes.
5. **Implement.** Keep game logic deterministic and follow the existing patterns (result enums, `UpdateCtx`, the "adding an enemy" checklist). **Tuning numbers:** a plain number where it is used is fine, and the user finds it easier to read and tweak. Make it a named constant when it is used in several places, a test refers to it, or its meaning isn't clear where it is used. Docs don't copy values.
6. **Check:** `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`. For anything visible, capture screenshots and look at them. Smoke-run the game when touching the main loop or rendering (`cargo run`, check the log for panics).
7. **Update docs:** `docs/mechanics.md` when a rule or a reason changes, `docs/known-issues.md` for quirks, the README TODO list, `docs/handoff/roadmap.md` when a roadmap step moves, and this file only when architecture, tools or conventions change.
8. **Commit and open a PR** (see Conventions). The user can watch the new gameplay tests with `cargo test --test gameplay -- --watch <filter>`.

## Conventions
- Small, focused changes. Keep the game behaving the same unless the change is meant to alter it.
- **Comments say why, not what.** Name things so the code reads on its own, and comment only what it can't say: why a value or approach was chosen, constraints and traps (determinism, what a test relies on, workarounds), non-obvious math. No comments that repeat a name or the line below, and no history ("used to", "the user asked"): that belongs in the commit message. A doc comment is fine where it adds something the name doesn't. Older code has more comments than this; trim them in files you change anyway, and delete comments a change made wrong.
- Work on a branch. Commit each finished step as its own small commit once the checks above pass (unless the user asked to hold commits until they've tested).
- **Changes reach `main` through pull requests the user reviews and merges.** When the work is ready, push the branch and open a PR against `main` (`gh pr create`). Never merge into `main` yourself, locally or on GitHub. Keep refactors and features in separate PRs. The remote uses SSH.
- Keep the README TODO list up to date when features land.
