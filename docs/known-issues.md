# Known issues and design decisions

Found while writing tests or play-testing; keep this list current. Remove an entry when it's
fixed.

## Movement
- **Ladder and ledge jumps always rise ~1 tile**; holding jump doesn't make them higher (only
  ground jumps get the extra rise frames). Intended.
- **Pressing jump while holding up on a ladder is ignored** (the jump-off needs up released). Not
  pinned by a test.
- **Ladder climbing ignores collisions**, so the head can end up to one climb step (under a
  pixel) inside the ceiling. Harmless; the test allows it.

## Items
- **The carried item is drawn while the player blinks** invisible after being hurt.
- **Throws start from a different spot than the held item** (centered near the player's top
  left, whichever way they face), so a thrown item jumps a few pixels when it leaves the hand.
- **Items don't land on one-way platforms** (they fall through); only the player uses them.

## Spikes
- **Spikes only care about falling:** a jump straight up in a spike pit lands back on the spikes
  and kills; walking off a ledge into a pit kills.
- Enemies placed in ASCII rooms spawn at the top of their tile and fall a little, so an enemy
  placed right above spikes dies at once.
- Physics counts a right edge exactly on a tile's left edge as touching it, so at a pit's right
  ledge a player whose edge is exactly on the ledge's edge still lands (the left ledge needs 1 px
  of overlap).
- The 3-wide pit in r_015 is a tight jump.

## Map and rooms
- **The exit room sometimes fits nowhere** (about 1 map in 12 with 6 rooms, fewer with more):
  the map then has no exit and is one room short. Already on `main` before door layers; the test
  `every_map_has_an_exit` (ignored) pins it, and the floor test allows that case.
- **`r_019.json`'s right door at (0, 1) doesn't lead out of the room**, which fails three content
  tests (`doors_face_out_of_the_room`, `map_generation_works_for_many_seeds`,
  `every_room_is_used_about_equally_often`). Came with the room on `main`.
- **Door layers aren't checked for reachability**: with some doors on, a layer could block
  another door's way (e.g. a ladder in a jump's path). That's the level designer's job; Play
  rolls the doors so combinations get tried.
- **Connector rooms aren't checked for reachability**: ladders cover the climbs found so far
  (high side doors, C shapes), but nothing tests every shape. See `docs/handoff/map-loops.md`.
- **All doors of the map close together**, not just the current room's. Only the current
  room is lit, so it doesn't show.
- **The generator starts from the first enabled room with a start door:** r_008 now (r_007, the
  old start room, is disabled).
- **r_015 (the spike test room) is disabled for generation:** 34 tiles wide with doors only on
  its short sides, it made a quarter of the maps wider than 2:1.
- **Big maps lean on the 2:1 aspect limit,** because most rooms are wide and grow the map
  sideways.
- **A room whose drawn version doesn't fit counts as failed** for the generator's early stop,
  even if another version would have fitted.

## Rendering
- **The big map gives mimics away:** crates in visited rooms show a crate icon; a mimic is an
  enemy, so it has none.
- **The exit door uses the start door's minimap icon** (TODO in `minimap.rs`).
- **Character sprite frame 21** isn't used by any animation.
- The game's very first frame is drawn before the first tick, so it's all dark. One frame at
  startup; left as is.
- **Free camera zoom, not pixel-perfect:** the zoom fits the room and animates, so art pixels
  are rarely an integer scale and can shimmer. Kept on purpose for now; the fix (low-res target,
  integer upscale) is a README TODO.
- **`tile_revision` is a process-wide counter**, not game state. It only invalidates the
  renderer's tile cache; game logic must never read it.
- **The editor's egui panels can't be captured** (`capture --editor` draws only the world view),
  so the tool rows, level table and menus are checked by hand (`docs/editor-checklist.md`).

## Code
- `coin.rs` is dead code (not in `state/mod.rs`).
