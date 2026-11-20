# Handoff: sub rooms (parked idea)

Written 2026-11-20. **Status: parked.** Discussed with the user and agreed that it's a good
idea, but not started and not scheduled. Read `CLAUDE.md` and `roadmap.md` first, and discuss the
open questions below with the user before implementing.

## The idea

A room can have a **back door**: a door into the background (the Z direction) instead of to the
side. Up in front of it takes the player into a **sub room** that isn't part of the main map's
grid. Two kinds:
- **Dead-end sub room:** one back door. Rewards that are off the main path (treasure, a coin
  stash, a challenge room, later maybe the shop), so the map gets variety without the main maze
  growing.
- **Tunnel:** a sub room with two back doors that lead to two different main rooms. The
  interesting case is when the far end comes out in a part of a room that can't be reached
  otherwise (a walled-off alcove with a chest, a high ledge): a semi-hidden place in the
  generated map.

## Suggested implementation

### Where the sub room lives: pocket rooms in the same `GameMap`

Everything today is one flat world: `GameMap` holds every room at a world position, `Game`
finds the current room from the player's position (`GameMap::get_room_at`, `cur_room_index` in
`game_state.rs`), and enemies, items, physics and the tile mesh all use world coordinates.

The recommended way: a sub room is a normal `Room` in `GameMap::rooms`, but the generator places
it **outside the main map's bounding box** (e.g. in a row below the map, with a gap of a few
tiles). A back door is two linked door tiles; entering one teleports the player to the other.

What keeps working unchanged: physics, room tracking, "only enemies in the current room update"
(so the main room freezes while the player is in the sub room), items, the tile cache and
determinism.

What must ignore pocket rooms:
- `GameMap::get_bounds` as used by the generator's `placement_cost`, so pocket rooms don't make
  the map look wide.
- The minimap and big map (`minimap.rs`): show a sub room as a small icon on its parent room,
  or not at all (open question).
- The camera: snap to the new room instead of lerping across the world (`slowly_follow`).

The alternative, separate layers (`Vec<GameMap>` with an active layer in `Game`), is cleaner in
concept but means every `self.map` use, item and enemy needs to know its layer: a much bigger
refactor for the same result. Only worth it if real overlapping layers are ever needed.

### The pieces

- **Tile:** `OverlayTile::BackDoor`, added **at the end** of the enum (room JSON stores the
  names). Entered like the exit door: Up in front of it. In a room template it's a **slot**, like
  the side doors: if the generator doesn't use it, it's drawn as plain background. Door layers
  (`docs/mechanics.md`) fit this: a back door can add its own tiles and objects only when it is
  connected (e.g. the alcove's chest).
- **Link:** a `ZDoor { a: (x, y), b: (x, y) }` list in `GameMap`, next to `doors`. Entering goes
  through the result-enum pattern (e.g. `PlayerUpdateResult::EnterBackDoor`); `Game::update`
  moves the player and the carried item.
- **Sub-room templates:** a room kind, classified like start and exit rooms (or with the
  planned room tags, see `roadmap.md` step 4). A dead-end sub room has one back door, a tunnel
  two.
- **Generation:** after the main map is built, each unused back-door slot gets a sub room with
  some chance (later a `FloorConfig` setting). Tunnels pair two slots in different rooms.
- **Transition:** a short fade or the existing "dark" room transition; the camera snaps. The back
  door closes while the room's enemies are alive, like the other doors.
- **Editor:** the back door in the tool palette; a sub-room flag or kind; Play works on a sub
  room on its own.
- **Room checks:** `room_check` must know that a hidden pocket of a room is reachable only through
  its back door, so it doesn't report that door as unreachable; the content tests then check
  that every sub room is reachable through its links.

### Tests

- Gameplay tests (a new `tests/gameplay/sub_rooms.rs`): entering and leaving, the carried item
  comes along, enemies of the left room freeze, a closed back door can't be entered, Up only
  works in front of it (edges: the last pixel that works and the first that doesn't, both
  directions).
- Content tests: generation with sub rooms for 200 seeds, pocket rooms don't overlap anything,
  the map's aspect is measured without them (`map_stats`).

## Suggested order

1. Dead-end sub rooms only: the tile, linking, teleport, generator attaching them, minimap
   marker, editor tile, gameplay tests.
2. Tunnels and hidden pockets: pairing slots, `room_check` rules.
3. Content: sub rooms as treasure or challenge rooms, maybe later the shop.

## Open questions for the user

- **Purpose:** rewards, challenges, shortcuts, or the shop's home? This decides how often they
  appear and whether every floor should have one.
- **Visibility:** always-visible back doors, or some hidden (a cracked wall broken with a swing
  or a thrown stone)? Hidden ones fit "semi hidden", and breakable walls with secret rooms were
  already suggested in `roadmap.md`.
- **Minimap:** a small icon on the parent room, or nothing until visited?
- **When:** it is level variety, so it could be part of step 4, or come after the shop.
