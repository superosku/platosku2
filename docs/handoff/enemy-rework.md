# Handoff: enemy rework (roadmap step 3)

Written 2026-11-15 at the end of a long session, so the next one can start fresh.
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

## Status (2026-11-21)

| Enemy | State | Test room |
|---|---|---|
| Ceiling bat | reworked earlier, on `main` | r_020 |
| Slime | **done** (tuned with the user over several play-test rounds), on `main` | r_022 |
| Burrower | **done** (tuned with the user), on `main` | r_023 |
| Worm, bat (reworks); charger, shell beetle, rock thrower, mimic, wall spitter, nest (new) | first versions on branch `enemy-rework-wip`, one commit each with its test room; waiting for play-testing | r_021, r_024-r_030 |

How each enemy behaves now: `docs/mechanics.md`, Enemies. The shared enemy hooks and helpers the
work on the branch uses are already on `main` (the "Enemy groundwork" commit).

**How we tune an enemy:** the user plays its test room with `cargo run -- r_022` (opens the
editor on the room and plays it: R restarts, Edit / Play to change the room), says what feels
off, and each round of changes is a small commit. Work on one enemy at a time; on the branch,
keep each enemy's work in its own commit (fixups squashed in) so finished enemies can be merged
to `main` one by one.

## The enemies before the rework

All in `src/state/enemies/`. Positions in tiles, speeds in tiles per tick (60 ticks a second).
Enemies only update while the player is in their room. Spawns come from the rooms'
`object_templates` (placed in the editor): r_001 has 4 bats, r_002 5 slimes, r_006 3 worms,
r_009 6 burrowers, r_010 3, r_012 2 worms and r_013 a worm and a burrower (r_001, r_002,
r_009 and r_010 are disabled, so they are left out of maps).

**Bat** (`bat.rs`, 3 health, 14x8 px box)
- States: `Flying { dx, dy }`, `Standing` (sitting on the floor), `Falling { frames_remaining }`.
- Starts flying in a random direction at `BAT_SPEED` 0.01 (very slow), no gravity, bouncing off
  walls and the ceiling. Landing on the floor makes it stand; each tick standing it has a 1/300
  chance to take off upwards.
- Hit: falls with gravity for 120 ticks (curled up, frame 6), bouncing; meanwhile it can't be
  hit and doesn't hurt. 1 contact damage otherwise.
- Sprite: flying 0-3, standing 4-5 (wings folded, upright), falling 6. **There is no hanging
  (upside-down) frame**; `Sprite` only flips horizontally. A ceiling bat needs a new frame
  (the user can draw it; aseprite is installed) or vertical flipping in `Sprite`/`UvRect`.

**Slime** (`slime.rs`, 2 health, 10x10 px box)
- States: `Idle { frames_remaining }` (starts with 100 ticks, then 300 after each jump) and
  `Jumping { frames_remaining }` (320 ticks in total: a 120-tick wind-up, then `vy -0.2`,
  `vx ±0.06` in a **random** direction until it lands).
- Note: it starts with `vx 0.02`, so it slides ~0.3 px on its first tick (the combat tests
  measure where it settles instead of assuming).
- Hit: 30 immunity ticks, goes back to idle for 50. 2 contact damage while jumping, 1 otherwise.
- Animation: idle 0-1, jumping 2-5 (no loop, 40 ticks a frame).

**Worm** (`worm.rs`, 1 health, 14x6 px box)
- Walks at 0.01 and turns only at **walls**: it walks off ledges.
- Any hit kills it (`is_dead`); `get_health` always returns 1. 1 contact damage.
- Animation: moving 0-5.

**Burrower** (`burrower.rs`, 2 health, 8x10 px box)
- A fixed cycle: `Digging` (underground; 180 ticks the first time, then 90) -> `BurrowingUp` (30)
  -> `Burbing` (30, then spits a `GreenProjectile` towards the player) -> `Wiggling` (180) ->
  `BurrowingDown` (30) -> `Hidden` (120, then moves to a random floor spot nearby).
- Can only be hit while out of the ground; a hit sends it down (90 immunity ticks). It hurts only
  while out (`Burbing`, `Wiggling`). It isn't knocked back (`can_be_knocked_back`).
- Dirt particles while `Digging` and `BurrowingUp` only, **not** `BurrowingDown` (the user's
  "lore": it goes back down the hole it came out of). The user said the burrower already warns
  before it surfaces (its animation); don't list that as missing.

## What every enemy already gets (don't rebuild)

From step 2 (combat feel), in `enemies/common.rs` and `Game::update`:
- `HitFeedback` + `react_to_hit`: on a swing hit the player and the enemy freeze for
  `HITSTOP_TICKS` (3, **per entity**: the user chose that so multiplayer stays possible), the
  enemy flashes white (`HIT_FLASH_TICKS`) and is knocked back (`KNOCKBACK_*`, physics only, the
  enemy's own update is skipped meanwhile). Stomps: hitstop and flash. Thrown items: all three.
- A killed enemy is removed on the tick it dies and bursts into particles in
  `Enemy::particle_colors()`.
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

## Ideas discussed (not agreed in detail)

- **Worm:** floor-1 filler that teaches stomping. Turns at ledges as well as walls. Slow, 1 health.
- **Bat:** (a first version exists as a separate enemy, `CeilingBat`; see `docs/mechanics.md`. The old `Bat` is unchanged.) Teaches looking up. Hangs from the ceiling asleep; wakes when the player passes below
  within a few tiles, shivers about half a second (the tell), swoops at the player in an arc,
  then flies back up to the ceiling. (Needs the hanging frame, see above.)
- **Slime:** teaches timing. Hops *towards* the player and crouches before each jump (the tell;
  its 120-tick wind-up is long). Maybe splits into two small slimes when killed.
- **Burrower:** mostly fine. Maybe aim the spit better or surface near the player.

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
