# Handoff: where the game stands and what's next

Written 2026-11-15 at the end of a long session. Read `CLAUDE.md` first; it describes the
architecture and conventions, and is kept up to date with everything below.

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
- Floors: `ExitDoor` tile, exit room `rooms/room_0011.json` (a copy of start room 0007), attached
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

## Next steps

**Step 3: enemy rework.** See `docs/handoff/enemy-rework.md`.

**Step 4: floor configs and level variety** (not designed yet; discuss with the user first)
- Extend `FloorConfig` (`src/state/floor.rs`): which enemies (or an enemy "budget"), which rooms,
  maybe a theme per floor. Floor 1: only the easiest enemies.
- **Room tags** in the room JSON (difficulty, kind: normal/shop/treasure/exit), so the generator
  can pick rooms per floor. The `disabled` flag might fold into this (the user wanted the generator
  to ignore it for now).
- **Random parts inside rooms** to multiply variety: editor tiles like "50% solid", "maybe an
  enemy", "maybe a crate", resolved by the seeded RNG at generation.
- More rooms. Hazards: the user **likes spikes** a lot; **water** maybe later (needs a decision on
  water physics first); push blocks and breakable walls with secret rooms were also suggested.

**Step 5: shop and upgrades** (not designed yet)
- A shop room between floors: refill health, more max health, a better swing, throwables...
  Upgrades within a run first; permanent (meta) progression maybe later.

## Smaller open items (from this session)

- The exit door uses the start door's icon on the minimap (TODO in `minimap.rs`).
- A "walking into the door" animation for the exit (the user wants it later).
- The carried item is drawn while the player blinks invisible after being hurt.
- Room 0008 has a start door but is never used (the generator starts from the first start room).
- Pixel-perfect rendering (integer upscale of a low-res target) is a README TODO.

## How the user likes to work

- Discuss and agree on a plan before implementing; ask when a change alters game behaviour.
- Small commits, each after fmt, clippy (`-D warnings`) and all tests pass. Push only when asked.
- Thorough gameplay tests (edges, both directions, negative cases) that they can watch with
  `--watch`. Check visual changes with `capture` screenshots.
- They play-test and come back with feedback; expect tuning rounds (particle amounts, knockback).
