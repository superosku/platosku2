
# Platosku 2

This is my platformer game (prototype) written in rust.

![screenshot](screenshot.png)

## TODO / Ideas

 * Player
   * [x] Safe platform edge jumping helping (coyote time)
   * [x] Long press / short press jumping
   * [x] Hitpoints and taking damage (heart counter on the HUD, immunity frames)
   * [x] Dying: game over screen (floor and coins), Z starts a new run
 * Boxes/Crates that are breakable
   * [x] Break by swinging, drop coins (they pop out; quick pickups play rising notes)
   * [ ] Drop other loot
 * Combat feel
   * [x] Forgiving contact damage (smaller damage boxes), faster swing
   * [x] Hit feedback: per-entity hitstop, white flash, knockback; dead enemies burst right away
   * [x] Particles (crates, landing after a long fall, burrowing, enemy deaths)
   * [x] Feedback when the player is hit (screen shake, heart pop; no knockback)
 * [x] Throwing things (carried items can be thrown, dropped and picked up)
 * [x] Item knockback: the swing knocks stones, thrown items knock the items they hit
 * [x] Item weights: light items fly further and heavy ones knock harder; thrown or falling items break crates
 * [x] Falling and flying stones and crates hurt the player too (also their own throw, once it has left them)
 * [ ] Carrying a heavy item slows the player down or lowers their jump
 * [ ] Push blocks
 * [x] Coin counter on the HUD (pops when a coin is collected)
 * Enemies
   * [x] Bat
   * [x] Slime (crouches, then hops towards the player)
   * [x] Worm
   * [x] Burrower (comes up near the player, shoots green projectiles)
   * [x] Ceiling bat (hangs asleep, shivers, then swoops at a player below it)
   * [x] Mimic (a crate that twitches now and then; wakes up close, hops and bites, spills coins)
   * [x] Snake (balls gliding through the room on the tile grid; each ball takes its own hits, a broken middle ball splits it)
   * [x] Editor: snake path preview and "Optimize for snakes" (spreads its path by turning background and wood)
   * [x] Ceiling spitter (hangs from the ceiling, swells, then spits a seed down towards the player, aimed within 20 degrees of straight down)
 * Map
   * [x] Map editor
     * [x] Tool palette (tiles, enemies, doors) and a level list with icons (start/exit door, enemies) and a filter
     * [x] Play the edited room as a real game (Play starts at a random open door; R restarts with the chances and doors rolled again, Edit goes back to the editor)
     * [x] Place items (crate, stones, coin) in the editor; there are no random items any more
     * [x] Every placed enemy and item has a spawn chance (right-click it in the editor: chance slider and Delete)
     * [x] Autosave the open room (when opening another room, New room, Play, switching to Game and quitting; only if it changed)
     * [x] Undo and redo in the editor (Cmd+Z, Cmd+Shift+Z; a paint stroke or slider drag is one step; per open room)
     * [ ] Revert: throw away the open room's edits (reload it from its file; needs to be a proper feature, e.g. with undo)
     * [x] Room variants: changes painted over a room's inside (tiles and objects), each on half the time on its own roll, so every combination is equally likely
     * [x] Door layers: tiles and objects a door adds when it gets connected (right-click a door in the editor; Play opens a random set of doors); a room's outside never changes
     * [x] Flippable rooms: a "Flip" checkbox per room (off by default); the generator mirrors such a room left-right half the time
     * [ ] Room variants: show which tiles a variant paints with Empty more clearly, and an overview of all combinations
     * [ ] Room variants: maybe groups (one variant of a group, never two) once a room needs them
   * [x] Door between rooms
   * [x] Floors: an exit room (added last, a dead end) with an exit door; Up in front of it goes to the next floor
   * [x] Walking into the exit door, a fade to black (FLOOR N) and back in on the new floor
   * [ ] Sub rooms (idea, parked): back doors into a hidden room or a tunnel off the main map (`docs/handoff/sub-rooms.md`)
   * [ ] Floor configs (enemies, rooms, themes per floor; now only the room count grows)
   * [x] Exit door icon on the minimap
   * [x] Platforms (pressing down+jump drops you down)
   * [x] Spikes (in floor pits; landing on them kills the player and enemies, walking in them is safe; also ladder + spikes)
   * [x] Minimap
     * [x] Pixel-art rooms from a small tileset: only the room borders and the doors between rooms
     * [x] Red arrows point out of doors into rooms not yet visited
       * [x] They pulse on the big map (M), so they stand out
     * [x] Room icons on the big map (exit, coins and crates left), fading in once it has opened
     * [ ] Player marker
   * [x] Doors close until the room's enemies are dead
   * [x] Use the room `disabled` flag in map generation (the editor's checkbox; disabled rooms are skipped)
   * [x] Compact, roughly square maps (rooms are placed where they grow the map's bounding box least)
   * [x] Loops: generated connector rooms join free doors around holes in the map (first version, not yet playable)
   * [ ] Playable connectors (ladders, platforms), loot in them
 * Optimizations
   * [x] Frame-time overlay (F3): update, draw and debug UI times per frame against the 16.7 ms budget, long frames, ticks per frame
   * [ ] The editor's debug UI takes about a whole frame (mostly egui-miniquad's GL waits, see `docs/known-issues.md`)
   * [x] Sprites and rectangles are batched (one draw call per texture change)
   * [x] The tile mesh is cached and rebuilt only when the map changes or the camera moves away
   * [ ] Less looping over things multiple times
 * Rendering
   * [ ] Pixel-perfect output: the camera zoom is a free, animated value, so pixel-art pixels are
     rarely an integer scale and shimmer while moving or zooming. Render the world into a low-res
     target (1 texel = 1 art pixel) and upscale it by an integer factor, maybe with a smooth
     sub-pixel offset.

## Testing and tools

```
cargo test --all-targets                                     # all tests (headless, run in CI)
cargo test --test gameplay -- --watch [filter] [--speed N]   # watch the gameplay tests in a window
cargo run -- r_NNN [--variant N] [--seed N]                 # play one room (opens the editor on it)
cargo run --example run_script -- scripts/jump_demo.txt      # run an input script, print game state
cargo run --example capture -- scripts/jump_demo.txt         # run an input script, save screenshots
cargo run --example capture -- --editor rooms/               # the editor's view of every room and version
cargo run --example sprite_sheet -- character                # enlarged sprite frames as a PNG
cargo run --release --example map_stats                      # map size, shape and room usage over many seeds
```

There are unit tests (in `src/`), gameplay tests (`tests/gameplay/`, the whole game simulated
tick by tick with scripted input through a `Sim`, see `src/sim.rs`), content tests for the rooms
(`tests/content.rs`) and script tests (`tests/scripts.rs`). Input scripts
(`scripts/*.txt`, format in `src/script.rs`) can be played back both headlessly and with
screenshots; they can also set what the player carries and place items. Output goes to
`target/claude/`. The game prints its random seed at startup
(`Game seed: N`), and `Game::new_with_seed(N)` reproduces that run. See `CLAUDE.md` for details,
`docs/mechanics.md` for how the systems work and `docs/known-issues.md` for known quirks.

## Linters

Run linters locally with this command

```
cargo fix --bin platosku2 && cargo check && cargo fmt --all -- && cargo clippy --fix && cargo test
```

CI runs `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` and
`cargo test --all-targets`, so any clippy warning fails the build.

OR

```
cargo fix --bin platosku2 
cargo check 
cargo fmt --all -- 
cargo clippy --fix 
cargo test
git add .
git commit -m "TMP linter fixes"
```

## Regenerate texture atlas:

Run this command to regenrate texture atlas

```
aseprite assets/sprites/*.aseprite --sheet-pack --shape-padding 1 --sheet assets/atlas.png --data assets/atlas.json --batch --format json-array
```

## Sounds

Sounds are loaded from `assets/sounds/src/*.wav` at startup. Each one is resampled into a few
slightly different pitches in memory (no build step or ffmpeg needed) and played at a slightly
random volume. The pitch and volume ranges per sound are in `Sound::variation` (`src/sound_handler.rs`).
If the same sound is requested more than once in a tick, the extra ones are delayed a few ticks.
