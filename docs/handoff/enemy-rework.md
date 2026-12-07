# Handoff: enemy rework (roadmap step 3)

Read `CLAUDE.md` first (architecture, conventions, testing) and `docs/handoff/roadmap.md`
(where the project stands). This file is only about reworking the enemies.

## Goal

The user said the enemies "suck": not much thought went into them. Rework them **one at a time**
(the order doesn't matter to the user) so that each has a clear job:

- **It asks the player one question** (look up, time a jump, stomp, keep moving...).
- **It warns before it attacks** (a tell: a shiver, a crouch, dirt), so getting hit feels fair.
- It **reacts to the player** instead of moving at random.

Floor 1 should get **very easy** enemies (which enemies appear on which floor is step 4, floor
configs; for now design each enemy so that an easy version is possible, e.g. via constants).
Whether the game leans on combat or platforming is **still undecided**; ask if a design depends
on it.

Agree on each enemy's design with the user before implementing (see "How to develop a feature"
in `CLAUDE.md`). Changing an enemy changes gameplay, so describe the new behaviour first.

## Status

On `main` (behaviour in `docs/mechanics.md`, Enemies):

| Enemy | State |
|---|---|
| Ceiling bat | reworked |
| Slime | done, tuned with the user over several play-test rounds |
| Burrower | done, tuned with the user |
| Mimic | merged |
| Ceiling spitter | merged (started as a wall spitter) |

On branches, waiting for play-testing (each with a test room on its branch):

| Enemy | Branch | State |
|---|---|---|
| Worm (rework) | `enemy-rework-wip` | first version, not play-tested |
| Charger (new) | `enemy-rework-wip` | one round of the user's feedback |
| Shell beetle (new) | `enemy-beetle` (on top of `main`) | several rounds of the user's feedback |
| Rock thrower (new) | `enemy-rework-wip` | first version, not play-tested |
| Nest (new) | `enemy-rework-wip` | first version, not play-tested; needs the worm commit |
| Bat (rework) | `enemy-bat` (on top of `main`) and `enemy-rework-wip` | first version, not play-tested |
| Snake (new; maybe a boss later) | `enemy-snake` (on top of `main`) | first version, not play-tested |

`enemy-rework-wip` has one commit per enemy and its own notes on finishing one enemy
(`docs/handoff/enemy-rework-wip.md` on that branch). Its mimic and wall spitter commits are
already on `main`. When an enemy comes over, add its row to `enemies/registry.rs`.

**How we tune an enemy:** the user plays its test room with `cargo run -- r_NNN` (opens the
editor on the room and plays it: R restarts, Edit / Play to change the room), says what feels
off, and each round of changes is a small commit. Work on one enemy at a time.

## The bat and the worm on `main` (not reworked yet)

All in `src/state/enemies/`. Positions in tiles, speeds in tiles per tick (60 ticks a second).

**Bat** (`bat.rs`, 3 health, 14x8 px box)
- States: `Flying { dx, dy }`, `Standing` (sitting on the floor), `Falling { frames_remaining }`.
- Starts flying in a random direction at `BAT_SPEED` 0.01 (very slow), no gravity, bouncing off
  walls and the ceiling. Landing on the floor makes it stand; each tick standing it has a 1/300
  chance to take off upwards.
- Hit: falls with gravity for 120 ticks (curled up, frame 6), bouncing; meanwhile it can't be
  hit and doesn't hurt. 1 contact damage otherwise.

**Worm** (`worm.rs`, 1 health, 14x6 px box)
- Walks at 0.01 and turns at walls and ledges (`docs/mechanics.md`).
- Any hit kills it. 1 contact damage.

## What every enemy already gets (don't rebuild)

From step 2 (combat feel), in `enemies/common.rs` and `Game::update`:
- `HitFeedback` + `react_to_hit`: on a swing hit the player and the enemy freeze for
  `HITSTOP_TICKS` (3, **per entity**: the user chose that so multiplayer stays possible), the
  enemy flashes white (`HIT_FLASH_TICKS`) and is knocked back (`KNOCKBACK_*`, physics only, the
  enemy's own update is skipped meanwhile). Stomps: hitstop and flash. Thrown items: all three.
- A killed enemy is removed on the tick it dies and shatters into the pixels of what its
  `draw` drew (nothing to add for a new enemy).
- Contact damage uses `Enemy::damage_box()` (the box minus 2 px per side) against the player's
  hurtbox (minus 1 px): about 4 px of real overlap. Override `damage_box` if an enemy needs a
  different one. Stomps and swings use the full box.
- Particles: return `EnemyUpdateResult::Effect(Effect::...)` from `update` (see
  `state/particles.rs`; add an `Effect` variant for new kinds). Keep them few and low: the user
  found more "looks like fireworks".

Things to keep in mind when changing an enemy:
- Knockback skips the enemy's `update` while it lasts, then `update` resumes with whatever
  velocity is in `bb`. An enemy that sets its velocity every tick (worm) just carries on; one
  that keeps state across ticks may need to cope with having been moved.
- `maybe_got_hit` decides whether a hit counts (immunity, invulnerable states) and lowers health;
  `should_remove` makes `Game` remove it.
- Randomness only through `ctx.rng` (determinism; see `CLAUDE.md`).

## Testing

- Gameplay tests (`tests/gameplay/`, custom harness: register each test in its module's
  `tests()` list) drive the whole game through input only. Enemy behaviour goes in
  `interactions.rs` or a new module (e.g. `enemies.rs`, added to `all_tests()` in `main.rs`).
  `combat.rs` has helpers for placing the player precisely next to an enemy
  (`sim_with_player_at`, measuring where a slime settles).
- For an enemy's own state machine, a unit test that steps it directly is often simpler (see
  `dirt_flies_when_digging_and_coming_up_but_not_going_down` in `burrower.rs`: build a
  `GameMap::from_single_room`, an `UpdateCtx` with `NullSound`, and call `update` in a loop).
  Record the state *after* `update` (an update can switch state first).
- Measure before asserting (a throwaway probe test that prints), then delete the probe. Test
  both directions and the negative case (the tell happens *before* the attack; nothing happens
  when the player is out of range).
- Check for false passes: break the feature on purpose and see the test fail.
- Look at it: write a small script in `target/claude/` (ASCII map with `b`/`s`/`w`/`u`/`c` for
  enemies, `player x y`) and run `cargo run --example capture -- <script> --every 2`. Contact
  sheets: `uv run --with pillow python3 -I ...` (PIL isn't installed globally).
- The user watches tests with `cargo test --test gameplay -- --watch <filter>`.
