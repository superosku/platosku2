# Handoff: loops in the map (connector rooms)

Part of roadmap step 4 (level variety). Merged into `main` (PR #37). How connectors work:
`docs/mechanics.md`, "Map generation", Connectors. This file keeps the agreed idea, what was
measured and tried, and the open questions.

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
- **Simple paths** with walls, widened towards the inside and with ladders for the climbs; no
  loot yet.
- The exit room and the start room may be in loops for now (revisit after play-testing).
- Connectors don't count towards the floor's room count (they come on top, revisit later).

## Measured, and tried but not kept

- **Now** (1000 seeds, `map_stats`): floor 1 has 870 / 115 / 0 connectors with 2 / 3 / 4 doors
  and 1.10 loops a map (31 % of maps without); floor 4 1488 / 303 / 0 and 2.09 loops (13 %
  without). Connectors are 3x3 to 7x7 with walls, most 4x3 to 6x3, a median of 7 open tiles.
  Map size, aspect and fill barely changed. Re-measure after generator or room changes.
- **3-way connectors** were rare (1 in 3000) while every pair of joined rooms had to be
  `CONNECTOR_MIN_ROOM_DISTANCE` apart. The user wants one door between two rooms but some
  connectors joining 3 rooms, hence one door per room, one far pair being enough, and 3+ door
  connectors first. Tried and not kept: 2-way connectors after every room too (1.53 / 3.06 loops
  but only 2-3 % 3-way); a 9x9 search window (4-5 % 3-way); everything only at the end (10-12 %
  3-way, fewer loops). Three rooms rarely have doors around one small box, so more 3-way
  connectors need something else (e.g. placing rooms to make them).
- **Widening:** a 2-tile flood fill in every direction made big blobs; widening towards nearby
  rooms was replaced by widening towards the shape's inside, at the user's request.
- **The hub** used to be the median of the doors' x and y, which made mirrored rooms give
  different connectors; now it is below the highest door, on the lowest door's row.
- No reachability test (would need platformer path finding; agreed not now). To spot
  connectors: `map_stats --show N` draws them with `:` and `%`, ladders as `H`.

## Open questions and next steps (talk with the user first)

1. **Play-test the look**: how many loops feel right? Add a chance per opportunity or a cap per
   floor if there are too many; more opportunities if too few.
2. **When to look for connectors**: now after every room. Alternatives the user mentioned:
   only at the end, or every now and then.
3. **More loops**: the user's idea of placing a room unconnected and joining two of its doors to
   the map with connectors; placing hand-made rooms where two of their doors line up with free
   doors (a loop with no connector); hand-made rooms with more doors give more chances.
4. **Generate several maps and keep the best** (score by loops, squareness, ...).
5. **Make sure connectors are playable**: ladders cover the climbs found so far, but nothing
   checks every shape; a reachability check with a tile model (`room_check` isn't on `main`).
   Then loot (coins, crates).
6. Connectors in the minimap look like thin rooms; maybe their own look later.
