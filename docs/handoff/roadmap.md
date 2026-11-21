# Handoff: where the game stands and what's next

Written 2026-11-15, updated 2026-11-19. Read `CLAUDE.md` first (architecture, conventions); the
details of each system are in `docs/mechanics.md`, open quirks in `docs/known-issues.md`.

## Why this work started

The user felt the game "doesn't feel good": boring levels with little variety, enemies with no
thought behind them, and no progression (nothing to spend coins on, no next level). They like the
**controls**; **combat** felt bad and "nothing mattered".

Agreed direction:
- A **roguelike**: dying ends the whole run (permadeath).
- **Floors**: floor 1 is small (5-7 rooms) with very easy enemies; each floor ends in an exit room
  that leads to the next, harder floor. Endless for now. In the long run the **exit room becomes a
  boss room**: a dead end in the "maze" of rooms, not "the furthest room".
- A **shop** between floors to spend coins, and upgrades.
- Undecided: whether the game leans on **combat or platforming**.

Agreed order: 1) core loop, 2) combat feel, 3) enemy rework, 4) floor configs and level variety,
5) shop and upgrades.

## Done (all committed on `main`, not pushed; the user pushes when they want)

**Step 1, core loop**
- Coin counter on the HUD (pops when a coin is collected); a heart counter replaced the health bar.
  Pixel font (`assets/sprites/font.aseprite`, digits and A-Z) and `draw_hud_text`.
- Floors: `ExitDoor` tile, exit room `rooms/r_011.json` (a copy of start room r_007), attached
  **last** by the generator (never to the start room). Up in front of it: next floor.
  `FloorConfig` only sets the room count so far (5-7 on floor 1, up to 8-10).
- Game over screen a second after death; Z starts a new run (`main.rs`).
- The debug window opens in the bottom-left corner.

**Step 2, combat feel**
- Forgiving contact damage (about 4 px of real overlap), swing 12 ticks instead of 21.
- Per-entity hitstop (3 ticks, inputs buffered), white flash, enemy knockback, immediate death
  burst.
- Pixel particles (own RNG): crate chips, landing dust after 3+ tile falls, burrower dirt, enemy
  bursts. The user asked for few, low particles that vanish instead of fading.
- When hurt: screen shake and heart pop. **No player knockback**: tried and removed, the user
  didn't like it.
- Item knockback: the swing knocks stones; thrown items knock the items they hit.
- Small stone box fixed to match its 5x5 sprite (a test checks all items).

**Between the sessions (2026-11-15 to 11-19)**
- The ceiling bat (the first reworked enemy), item weights (light items fly further, heavy ones
  knock harder, thrown or falling items break crates), falling and flying stones and crates hurt
  the player, and the editor's tool palette and sortable level table.

**2026-11-19 batch (steps 3 and 4 started)**
- Bug fix: an item knocked or thrown while touching the player can't hurt them until it has left
  them once (a stone thrown up off a large stone used to hit the thrower).
- Dropping: the held item sits in front of the player, mirrored when turning, all items on one
  bottom line with their back edge at the same spot; a drop starts there with a small push
  forward.
- Spikes: one-tile pits, landing on them kills the player and enemies, walking in them is safe;
  ladder + spikes; test room r_015 (disabled for generation, it made maps too wide).
- Editor: Play mode (play the open room from the test player, R restarts with a new seed),
  items placed in rooms (crate, stones, coin; the random items are gone), a spawn chance per
  enemy or item (right-click menu), room variants (versions painted over a room, picked
  uniformly by the generator).
- Map generation: compact, roughly square maps (rooms are still chosen uniformly; only the
  placement prefers the least growth). `map_stats` measures it.
- The game over screen shows the seed. The generator no longer prints.
- Process: `capture --editor` draws the editor's world view; scripts can set the carried item
  and place items (`carry`, `item`); `CLAUDE.md` was split into `docs/mechanics.md` and
  `docs/known-issues.md`; test conventions for symmetry and for tuning.
- Doors close while the player's room has enemies and open when the last one dies (the logic
  existed but was disabled); gameplay tests in `tests/gameplay/doors.rs`.

## Next steps

**Step 3: enemy rework.** See `docs/handoff/enemy-rework.md`. Done on `main`: ceiling bat,
slime, burrower. The worm and bat reworks and six new enemies are on branch `enemy-rework-wip`,
waiting for play-testing (one commit per enemy).

**Step 4: floor configs and level variety** (partly done; discuss the rest with the user first)
- Done: spikes, items and chances placed in rooms, room variants, compact maps, door layers
  (a room's outside is fixed; a connected door adds its own tiles and objects, e.g. the ladder
  to a top door; variants only change the inside).
- Extend `FloorConfig` (`src/state/floor.rs`): which enemies (or an enemy "budget"), which rooms,
  maybe a theme per floor. Floor 1: only the easiest enemies.
- **Room tags** in the room JSON (difficulty, kind: normal/shop/treasure/exit), so the generator
  can pick rooms per floor. The `disabled` flag might fold into this.
- **Parked designs** (the user wants to read a plan first): **loops** in the map (connecting
  rooms that end up next to each other) and **generated filler rooms** (L, T and + shaped
  connectors). Pathfinding / reachability checks: not now (level design's job).
- **Parked idea: sub rooms** (agreed as a good idea, not scheduled): back doors into the
  background that lead to a pocket room off the main map (treasure, challenge) or a tunnel that
  comes out in a hidden part of another room. See `docs/handoff/sub-rooms.md`.
- More rooms using the new tools (variants and chances). Hazards: **water** maybe later (needs a
  decision on water physics first); push blocks and breakable walls with secret rooms were also
  suggested.
- A binary room format: later, if JSON gets slow or big.

**Step 5: shop and upgrades** (not designed yet)
- A shop room between floors: refill health, more max health, a better swing, throwables...
  Upgrades within a run first; permanent (meta) progression maybe later.

**Tools that would help next**
- Live tuning sliders in the debug window for constants under play-testing (needs a small
  tuning struct that tests use with its defaults). Suggested, not agreed yet.

## Smaller open items

See `docs/known-issues.md`. The ones the user has mentioned wanting:
- The exit door's own minimap icon, and a "walking into the door" animation for the exit.
- Pixel-perfect rendering (integer upscale of a low-res target), a README TODO.
- Throws start from a different spot than the held item (a few pixels' jump); open choice.

## How the user likes to work

- Discuss and agree on a plan before implementing; ask when a change alters game behaviour.
- Small commits, each after fmt, clippy (`-D warnings`) and all tests pass. Push only when asked.
- Thorough gameplay tests (edges, both directions, negative cases) that they can watch with
  `--watch`. Check visual changes with `capture` screenshots.
- They play-test and come back with feedback; expect tuning rounds (particle amounts, knockback).
- For a batch of agreed tasks: one branch, worktree and subagent per task, nothing committed
  until they've play-tested, then a table of `cd <worktree> && cargo run` one-liners. Merging
  afterwards: one branch at a time, rebased onto main in between.
