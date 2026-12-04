# Roadmap: direction, decisions and what's next

Read `CLAUDE.md` first (architecture, conventions, how we work). How things behave now is in
`docs/mechanics.md`, open quirks in `docs/known-issues.md`. This file holds the direction and
the user's decisions; keep it current (see "Keeping the docs useful" in `CLAUDE.md`).

## Direction (agreed with the user)

The user felt the game "doesn't feel good": boring levels with little variety, enemies with no
thought behind them, and no progression. They like the **controls**.

- A **roguelike**: dying ends the whole run (permadeath).
- **Floors**: floor 1 is small with very easy enemies; each floor ends in an exit room that
  leads to the next, harder floor. Endless for now. Later the **exit room becomes a boss room**:
  a dead end in the "maze" of rooms, not "the furthest room".
- A **shop** between floors to spend coins, and upgrades.
- **Undecided:** whether the game leans on combat or platforming. Ask when a design depends on it.

Agreed order: 1) core loop, 2) combat feel, 3) enemy rework, 4) floor configs and level variety,
5) shop and upgrades.

## Decisions from play-testing (don't undo without asking)

- **Combat feel:** hitstop is **per entity** (so multiplayer stays possible). **No player
  knockback** when hurt (tried and removed; shake and heart pop instead). Particles are few and
  low and vanish instead of fading ("more looks like fireworks").
- **Coins:** the burst, pickup delay and rising streak notes were tuned with the user (values in
  `item.rs`, `game_state.rs`, `sound_handler.rs`). They may want to revisit them: they are open to
  another scale, and suggested varying the pitch of frequent sounds like the swing.
- **Minimap:** pixel-art tiles showing only room borders and doors (the wooden door tile and the
  room icon art are Claude's designs, which the user liked). Unexplored doors get one-tile red
  arrows (#ac3232), static on the corner map and pulsing on the big map. Rejected: a yellow door
  plus "?" fog patch, and room silhouettes (they give room layouts away).
- **Enemies:** each asks one question, warns before attacking and reacts to the player (see
  `enemy-rework.md`). The burrower already warns before surfacing (its animation); a
  stone-on-the-burrower's-mound idea was too hard to teach.
- **Map loops:** small and local, made by generated connector rooms (`map-loops.md`).

## Where it stands

- **Steps 1 and 2** (core loop: coins, floors, game over, the run's seed; combat feel) are done.
- **Step 3, enemies:** on `main`: ceiling bat, slime, burrower, mimic, ceiling spitter (plus the
  test dummy for tests). On branches, waiting for play-testing: see `enemy-rework.md`.
- **Step 4, level variety**, partly done: spikes, items with spawn chances, room variants (each on
  half the time, independently), door
  layers, flippable rooms (off by default; the level designer turns it on per room), compact
  maps, connector rooms that make loops; the editor got Play, autosave and undo.
- **Step 5** is not designed yet.

## Next steps (discuss with the user before starting)

- **Step 3:** play-test and finish the enemies on the branches, one at a time
  (`enemy-rework.md`).
- **Step 4:**
  - Extend `FloorConfig` (`src/state/floor.rs`, now only the room count): which enemies (or an
    enemy "budget"), which rooms, maybe a theme per floor. Floor 1: only the easiest enemies.
  - **Room tags** in the room JSON (difficulty; kind: normal/shop/treasure/exit) so the
    generator can pick rooms per floor. The `disabled` flag might fold into this.
  - More loops and loop tuning: open questions in `map-loops.md`.
  - **Sub rooms** (agreed as a good idea, parked): `sub-rooms.md`.
  - More rooms with the new tools. Hazards: **water** maybe (needs a water physics decision
    first); push blocks and breakable walls with secret rooms were suggested.
- **Step 5:** a shop room between floors (refill health, more max health, a better swing,
  throwables...). Upgrades within a run first; permanent progression maybe later.
- **Tools:** live tuning sliders in the debug window for constants under play-testing (a small
  tuning struct that tests use with its defaults). Suggested, not agreed.

## Code health (from the review on 2026-12-02)

Proposed in the review; the docs cleanup came first, the rest is not scheduled yet. Each is its
own PR, apart from feature work:
- Split `Game::update` (about 550 lines) into phase methods, with no behaviour change: the
  "enemy in the current room" check is written three times, hurting the player in four places,
  and `Game` changes enemy and player internals (hitstop, flash, knockback) that belong to them.
- One hit-protection rule for enemies: `HitFeedback::hit_by_swing` makes a swing hit once, and
  five enemies also keep their own `immunity_ticks`, each its own way. Swings ignore it on the slime
  and the test dummy; on the ceiling bat, mimic, spitter and burrower (its own 90 ticks) it
  blocks every hit, so a second swing right after the first misses. Changes
  behaviour, so ask first. Maybe a shared base struct for the fields every enemy repeats (`bb`,
  `feedback`, `health`).

## Smaller open items the user has mentioned

- A "walking into the door" animation for the exit.
- A live player marker on the minimap.
- Pixel-perfect rendering (integer upscale of a low-res target), a README TODO.
- Throws start from a different spot than the held item (a few pixels' jump); open choice.
