# Handoff: loops in the map (connector rooms)

Started 2026-11-20 on branch `map-loops` (worktree `../platosku2-wt/map-loops`), rebased
onto `main` at `8efd40c` (door layers, the rooms with doors in all directions) on 2026-11-21. Part of roadmap step 4 (level variety). How it behaves now: `docs/mechanics.md`,
"Map generation".

## The idea (agreed with the user)

A map with loops is better than a tree. Loops should be **small and local**: when three rooms
form an L, the hole in the corner can take a room that joins two of them, making a loop of
four rooms:

```
Rx      x = the hole: a connector joining the top room and the right room
RR
```

- Hand-made rooms stay the content (enemies and some rooms without them). Loops come from
  **generated connector rooms**, built on the spot to fit the doors around a hole, rather than
  a big library of ready-made rooms that would rarely line up with two given doors.
- A connector can join **2, 3 or 4 rooms** (L, T, + shapes), not just two.
- Connectors are **room sized**, about 4x4 to 7x7, never long corridors around the outside.
- **First version: simple narrow paths** with walls, no ladders, no loot. The player may not be
  able to get through yet. Make it work and look right first.
- The exit room and the start room may be in loops for now (revisit after play-testing).
- Connectors don't count towards the floor's room count (they come on top, revisit later).

## Done (first version)

- `src/state/map_like/connector.rs`: `FreeDoor`, the search windows (`windows_for`,
  `door_on_edge`), `connector_path` and `build_connector`. Constants: `CONNECTOR_MIN_SIZE`,
  `CONNECTOR_MAX_SIZE`, `CONNECTOR_MIN_ROOM_DISTANCE`. Unit tests draw the L, straight and T
  shapes as ASCII.
- `GameMap` (`game_map.rs`): `links` (the rooms each door joins), `add_connectors` after
  **every room added** (normal rooms and the exit room), `connector_options`,
  `connector_fits`, `room_distances`, `loop_count`, `room_count_without_connectors`.
  `Room::connector` marks a connector (not saved).
- Debug window: **Show big map** (keeps the big map open) and **Reveal whole map** (every room
  shown); with both on, spam **Regenerate map** to look at maps.
- `capture --reveal`, `map_stats` prints loops and connectors, `--show` draws connectors with
  `:` and `%`.
- Content test `connectors_make_loops_on_most_maps`; the map tests count rooms without
  connectors.
- Measured (1000 seeds, `map_stats`, on `8efd40c` with the new rooms): 1.03 loops a map on
  floor 1 (30 % of maps without, 26 % with 2 or more), 1.94 on floor 4 (11 % without, 60 % with
  2 or more). Before the new rooms (200 seeds): 0.8 and 1.15 (37 % and 25 % without). Connectors
  joining 3 or 4 doors almost never happen (1 in about 3000). Map size, aspect and fill barely
  changed. A connector with n doors closes n - 1 loops.
- **Door layers:** connector doors are ordinary map doors, so the rooms they join get those
  doors' layers (e.g. the ladder up to a top door) when `apply_door_layers` runs at the end.
  Connectors have no layers of their own. Since variants no longer change a room's shape or
  doors, every version of a room has the same free doors for connectors.

## Done: playable and nicer (2026-11-21)

- The chosen connector **widens towards its inside** by up to `CONNECTOR_WIDEN` (2) tiles: an L
  into its inner corner, a U between its arms; straight corridors stay thin. History: a 2-tile
  flood fill in every direction (big blobs), then widening towards nearby rooms (the user:
  should be towards the inside of the shape).
- **The hub** (where the doors' paths meet) is below the highest door, on the lowest door's row:
  walk along the bottom, climb a ladder next to the high door. Before, it was the median of the
  doors' x and y, which for two doors always took the right and lower one, so mirrored rooms
  gave different connectors and a high door on the left could sit above a pit, too far to jump
  to from the ladder (checked with `run_script`). Unit test: mirrored doors give a mirrored
  connector.
- A **ladder** on each vertical stretch of the path and below each ceiling door, down to the
  bottom of the open area. A capture of seed 4
  shows the player climbing it and jumping into the room above.
- Stats (1000 seeds): loops per map 1.02 on floor 1 and 1.93 on floor 4 (with the 2-tile flood
  fill they had dropped to 0.99 and 1.77); 30 % and 11 % of maps have no loop.
- Sizes (1000 seeds, 1439 connectors, walls included): 3x3 to 7x7, most 4x3 to 6x3; median 7
  open tiles, at most 23. T shapes (3 doors) about 1 in 3000; Z (two bends) can't happen (one
  bend between two doors). Small because the search box is `CONNECTOR_MIN_SIZE` to
  `CONNECTOR_MAX_SIZE` and the shortest path wins.
- **3-way connectors** (2026-12-02): they almost never happened (1 in 3000) because every pair
  of a connector's rooms had to be `CONNECTOR_MIN_ROOM_DISTANCE` apart and most 3-door candidates
  had two doors into one room. The user: only one door between two rooms, but some connectors
  joining 3 rooms. Now: one door per room (each choice tried; a joined room's extra door may stay
  under the wall), one far pair is enough, and while building only 3+ door connectors are added,
  2-way ones at the end. 1000 seeds: floor 1 870 / 115 / 0 connectors with 2 / 3 / 4 doors, 1.10
  loops a map (31 % without); floor 4 1488 / 303 / 0, 2.09 loops (13 % without). Tried and not
  kept: 2-way after every room too (1.53 / 3.06 loops but only 2-3 % 3-way); a 9x9 window (4-5 %
  3-way); everything only at the end (10-12 % 3-way, fewer loops). 3 rooms rarely have doors
  around one small box, so more 3-way needs something else (e.g. placing rooms to make them).
- No reachability test (would need platformer path finding; agreed not now).
- **Temporary:** `connector::SHOW_CONNECTORS` tints connectors purple in the game view and on
  the minimap, so they're easy to spot while tuning. Set it to false (or remove it) before merging.
- `map_stats --show` draws ladders as `H` and prints the map's origin (for `player x y` in a
  script).

## Open questions and next steps (talk with the user first)

1. **Play-test the look**: how many loops feel right? Add a chance per opportunity or a cap per
   floor if there are too many; more opportunities if too few.
2. **When to look for connectors**: now after every room. Alternatives the user mentioned:
   only at the end, or every now and then.
3. **More loops**: the user's idea of placing a room unconnected and joining two of its doors to
   the map with connectors; placing hand-made rooms where two of their doors line up with free
   doors (a loop with no connector); hand-made rooms with more doors give more chances.
4. **Generate several maps and keep the best** (score by loops, squareness, ...).
5. **Make connectors fully playable**: something under high side doors (ladder, platform);
   check reachability with a tile model (`room_check` isn't on `main`). Then loot (coins,
   crates).
6. **Fit the surroundings**: done as widening towards near rooms (above).
7. Connectors in the minimap look like thin rooms; maybe their own look later.
