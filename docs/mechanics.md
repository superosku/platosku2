# Game mechanics in detail

`CLAUDE.md` says where things are; this file says how they behave and why. Read the section for
the system you're changing.

**Numbers:** the constants in the code (and their doc comments) are the source of truth. This
file names constants instead of copying their values. Measured outcomes ("flies about 5 tiles")
are what was measured when a feature was written; re-measure before relying on them.

## Run structure

- **Floors:** a run is a series of floors in one `Game` (`Game::floor`, from 1, endless for now).
  Holding **Up** while standing in front of the exit door (`OverlayTile::ExitDoor`, on the
  ground, `PlayerState::Normal`) starts the **floor transition** (`FloorTransition`): the player
  turns their back to the camera and steps to the door's middle (`DOOR_WALK_TICKS`), then the
  whole screen, HUD included, fades to black with the next floor's number (`FLOOR_FADE_TICKS`).
  Input is ignored while walking in, and the rest of the world keeps running, but nothing can
  hurt the player (`Player::can_be_hit`): once you have committed to the door, a hit that knocks
  you out of it would feel unfair. On the black screen `Game::next_floor()` makes a new map,
  enemies and items, and the camera **jumps** to the new start room (`Camera::jump_to`) instead
  of sliding there across the map. The screen then fades back in, and the player can move at
  once. Each floor after the first gets **its own generator** (the seed, with the
  floor number as the ChaCha stream), so a seed always gives the same floors. With the game's
  `GameRng`, floor 2 would depend on how floor 1 was played, because enemies and items draw from
  that generator. Floor 1 still comes from the game's `GameRng`; it is made before any play. The player keeps
  health, coins and the carried item (`Player::enter_floor_at`); room tracking and the minimap
  reset. `FloorConfig::for_floor(n)` (`state/floor.rs`) sets the room count (it grows per floor
  up to a cap). With `SingleRoom`, the next floor is the same room again. A floor without a
  start door starts the player where the first floor did (`Game::start_pos`, e.g. the
  `player_pos` of a room played from the editor).
- **Game over:** `GAME_OVER_DELAY_TICKS` after the player dies, `GameState::is_game_over()` turns
  true and the HUD fades in the game over screen (floor, coins and the run's seed, `Game::seed`,
  in small grey text, so a run can be replayed with `Game::new_with_seed`). `Stage` (`main.rs`)
  then starts a new run with `Game::new()` when jump (Z) is pressed (when playing a room from the
  editor: that room again). The restart is outside the game logic, so `Sim` never sees it.
- **Objects:** there are no random items. Every enemy and item comes from the rooms' object
  templates (see Rooms).

## Player

- `PlayerState` (`player.rs`): `Normal`, `Swinging`, `Hanging`, `OnLadder`, `Dead`. Coyote time
  (`safe_edge_frames`), variable jump hold (`max_jump_frames`), ledge hang, ladders and
  drop-through platforms (down+jump). A swing lasts `SWING_TICKS` and sweeps half a circle from
  behind the player, over the head, to forward.
- **Leaving a ladder:** jump (with or without Up or Down held), climb down onto the ground, or
  press left or right with the feet near ground: a platform on the ladder, or ground beside it
  with room to stand. "Near" is a few pixels above or below, enough for the usual ladder top
  (one tile above the ledge stops the climb with the feet just above it), so holding towards a
  ledge while climbing steps onto it as the feet pass. Stepping onto ground beside the ladder
  moves the player sideways onto its edge at once, since the ladder column has nothing to
  stand on. Mid-ladder, left and right do nothing, so nobody falls off by accident. After a jump
  or a step off, the Up or Down still held doesn't grab the ladder again until the player falls
  (or lets go of the key): otherwise a jump with Up held would land back on the ladder the next
  tick. A straight jump with Up held catches the ladder on the way down.
- **Damage boxes (forgiving):** contact damage needs `Enemy::damage_box()` (the bb minus
  `ENEMY_DAMAGE_INSET` per side) to overlap `Player::hurtbox()` (minus `PLAYER_HURTBOX_INSET`),
  so a few pixels of real overlap; projectiles also use the hurtbox. Stomps, the swing and item
  pickups use the full boxes, so they stay generous.
- **Stomps:** a falling player whose feet have gone into the enemy by less than two ticks of
  their closing speed this tick lands on it (`Player::check_if_could_stomp`). The closing speed
  includes the enemy's speed *upwards* (never downwards): a bat climbing back up from a swoop
  rises faster than the player falls near the top of a jump, and counting only the player's
  fall turned those landings into contact damage.
- **Getting hurt:** `Player::got_hit` sets `ticks_since_hurt` (advanced by `Game` each tick).
  `Game::camera_shake()` gives a fading, alternating offset for `SHAKE_TICKS`, which
  `update_camera` puts in `Camera::shake` (world pixels added to the view only). The HUD heart
  pops on the hurt tick. The player is **not** knocked back (tried in f685c4e, removed after
  play-testing: it felt bad).
- **Held item and dropping:** the carried item is drawn in front of the player
  (`Player::held_item_pos`, mirrored when they turn): its back edge (nearest the player)
  `HELD_ITEM_BACK_PX` behind the player's front edge, the same for every item, so wider items
  stick out further; its bottom `HELD_ITEM_BOTTOM_PX` below the player's top, the same line for
  every item, a little lower while crouching. Facing a wall it overlaps the wall a few pixels
  (drawing only). A drop (Down + X on the ground, `Player::drop_position`) starts exactly there,
  so it doesn't jump (at a wall it steps back out of the wall `DROP_STEP` at a time; no ceiling
  check is needed, since standing on a tile edge leaves room above the player), with a little
  push forward, `DROP_FORWARD_VX` (no air friction, and landing zeroes it, so it only moves while
  falling to the floor; no sound). Measured: crouched first, every item lands about 2 px ahead
  of where it was held; at a ledge every item goes over once the player's front edge is 1 px out
  over it, the same both ways. Throws still start from their own spot (centered near the
  player's top left, whichever way they face), so a thrown item jumps a few pixels. Tests that
  need the crate behind the player's middle use `drop_and_step_onto_it`
  (`tests/gameplay/common.rs`); `swing_at_slime` (`combat.rs`) drops it facing away.

## Combat feedback

- **Hit feedback** (`enemies/common.rs`): every enemy carries a `HitFeedback` (tick counters;
  `Enemy::feedback/feedback_mut/bb_mut`), started by `react_to_hit`. On a swing hit, the player
  and the enemy freeze for `HITSTOP_TICKS` (**per entity**, so it would work in multiplayer);
  the player's jump and swing presses meanwhile are buffered in `Game` and applied when it ends,
  and the player can't be hurt while frozen. The enemy flashes white for `HIT_FLASH_TICKS` and is
  knocked away from the player (`KNOCKBACK_*`: physics only, its AI is skipped; not burrowers,
  `can_be_knocked_back`). Stomps give hitstop and flash, thrown items all three. A dead enemy is
  removed on the tick it dies, bursting into particles (no flash delay).
- **Sprite flash:** `Sprite::flash` (0..1) makes a sprite white; `DrawList::flash_since(start,
  f)` flashes everything an entity drew. The renderer passes it as vertex RGB above 1, which the
  sprite shader mixes towards white (values up to 1 multiply as before).
- **Particles** (`state/particles.rs`): single-pixel squares with gravity that bounce off tiles
  and disappear all at once (no alpha fade: pixel art). `Game::particles` updates them every
  tick and `draw_world` draws them after the enemies. They have **their own RNG** (game seed ^
  `PARTICLE_SEED_SALT`), so cosmetic particles never change the game's random numbers. Entities
  return an `Effect` (`LandingDust`, `Dirt`, `Shatter`) in their result enum and `Game` emits it.
  Dust and dirt are kept few and low (play-testing said more looked like fireworks): landing
  faster than `LANDING_DUST_MIN_VY` (a fall of 3+ tiles; a full jump stays below it), and a
  burrower digging underground or coming up (every `DIRT_EVERY_TICKS`; not going back down its
  hole).
- **Shattering:** a dying enemy and a broken crate break into **every opaque pixel of what they
  drew** on that tick (the enemy's own `draw`, so its current frame, facing and turn; rectangles
  count too), in the sprite's real colors even when it flashes. The pixel colors come from the
  atlas (`state/sprite_pixels.rs`, loaded once). The pixels start exactly where they were drawn,
  keep part of the thing's velocity (all of a swing's knockback threw them up to 5 tiles away,
  which felt wrong), and spread from its middle: the left edge gets a little extra speed to the
  left, the right edge to the right, the bottom edge downwards and the top edge none, with
  everything in between scaled. Each pixel's share of the spread and a small extra speed are
  random, because exact values made the pixels move in rows and columns. Pixels that overlap a solid tile are dropped, so none start
  stuck in a wall.

## Items (`state/item.rs`)

- `Item` + `ItemType` (Coin, SmallStone, LargeStone, Box (the crate), GreenProjectile, the
  burrower's attack).
- **Weights:** `ItemType::mass()` and `push_factor()` (light items fly further, heavy ones knock
  harder). The push factor scales the throw speed and the swing knock; `inherit_factor()` is how
  much of the player's own velocity a thrown item gets (all throws, also down), so running or
  jumping adds little to a large stone. Measured: a small stone flies about 5 tiles, a crate 3.7
  and a large stone 1.9 (holding Up: 12 / 8.4 / 3.2).
- **Knockback:** the swing knocks stones (`Item::knocked_by_swing`; boxes break, coins are left
  alone) away from the player at `ITEM_SWING_KNOCK_VX` times the push factor, with a small hop.
  An item flying sideways (`is_flying`, e.g. thrown) knocks the items it overlaps (`hit_other`):
  a 1D collision with the two masses and `ITEM_RESTITUTION`, so a large stone sends a small one
  off and keeps going, and a small stone barely moves a large one and nearly stops.
  `knock_cooldown` makes one swing or collision knock only once.
- **Crates broken by items:** an item flying sideways or falling faster than
  `CRATE_BREAK_MIN_FALL_VY` (a fall of about 1.7 tiles) breaks a crate it overlaps
  (`breaks_crates`, `hit_other`); a thrown crate breaks too. The crate is marked
  (`broken_towards`) and breaks at the start of its update in `Game::update` (`break_if_hit`, the
  same `break_open` as a swing: coins fly the way the item was going). The hitting item loses the
  speed a collision with the crate would take.
- **Crate coins:** a crate breaks into a few coins that fly away from the player (the way they
  face, `handle_being_swung(dir, ..)`), mostly sideways, with a small hop (`COIN_POP_VY`,
  `COIN_POP_FORWARD_VX`); the first can be collected after `SPAWNED_COIN_PICKUP_DELAY` ticks and
  each further one `SPAWNED_COIN_PICKUP_STAGGER` ticks later, so they're collected one by one.
- **Items hurting the player** (`Item::hurts`, `bounce_off_player`): a stone or crate hurts the
  player (1 damage, through the hurtbox) when it falls onto them faster than
  `ITEM_HURT_MIN_FALL_VY` (its center still above the hurtbox's middle; about a 1-tile drop onto
  the head) or flies sideways towards them faster than `ITEM_FLYING_MIN_VX`. Coins never do (the
  burrower's projectile hurts through `handle_player_touch`). An item that starts moving while
  touching the player can't hurt them until it has stopped touching them once
  (`clear_of_player`): a thrown or dropped item (`leave_thrower`) and an item knocked by a swing
  or another item (`Item::knock`; `Game` then calls `update_clear_of` at once, so an item knocked
  while not touching the player can hurt right away). So throws never hit the thrower right
  away, but one that comes back down (e.g. off a wall and ceiling) does. A thrown item also
  doesn't hit other items until it has left the thrower: otherwise a stone thrown up while
  standing on a large stone hit it at once, lost its sideways speed and fell straight back on
  the thrower's head. The item bounces off the player; a crate also breaks open.

## Enemies

- **Worm** (`enemies/worm.rs`, ASCII `w`): crawls slowly back and forth and turns at walls and
  at ledges (`ledge_ahead`; solid floor and one-way platforms both hold it), so it stays on the
  floor or platform it was placed on: falling off made it end up somewhere the room's designer
  didn't put it. It only turns while standing, so a worm knocked off still falls. Any hit kills it.
- **Ceiling bat** (`enemies/ceiling_bat.rs`, ASCII `c`): first flies straight up to the ceiling,
  which becomes its home, and hangs there asleep; it can't wake for `FIRST_REST_TICKS`. Enemies
  only update in the player's room, so that counts from the player first coming in: one who
  climbs up through a floor door right below a bat lands (the push out of the door takes a
  while) and still has time to walk out from under it. When the player's center is below it, within
  `WAKE_RANGE_X` sideways and `WAKE_RANGE_Y` down, with a clear line of sight (no solid tiles in
  between), it shivers for `SHIVER_TICKS` (the tell: eyes open and a 1 px jitter), then swoops in
  a parabola: lowest at the player's position when it **starts to move** (straight down at a
  player right below it; the shiver only warns, it doesn't fix the aim), after `SWOOP_HALF_TICKS`, back up at the same height on the other
  side. Any collision ends the swoop. It hangs from the first ceiling at **exactly its home
  height** it touches: usually right where the arc ends, so the bat moves around the room and
  the player can't learn one safe spot. Otherwise it flies towards home at `RETURN_SPEED`,
  grabbing such a ceiling on the way. Only that height, so it never settles under a low overhang
  where the player couldn't get past. Where it hangs becomes home; it rests there for
  `REST_TICKS` before it can wake again. A player who keeps walking gets away; one who stands
  still gets hit. A swing or stomp sends it back up (as above); a **thrown item** makes it swoop at the player
  at once (`Provoked`: after the hit's knockback, no tell, no range or sight check; long swoops
  are slowed to `SWOOP_MAX_VX`). Contact damage also while hanging.
- **Slime** (`enemies/slime.rs`, ASCII `s`, `HEALTH` health): teaches timing. Sits
  still (`FIRST_IDLE_TICKS` at first, so tests can place the player next to it), always turned to
  look at the player. A player further than `ATTACK_RANGE_X` away it approaches casually: little
  hops of `STEP_DISTANCE` with no tell, `STEP_IDLE_TICKS` apart. Within range it attacks: crouches
  for `CROUCH_TICKS` (the tell: the squash frames lean back, the eyes on the way it will go), then
  a quick low hop, always the same: `HOP_DISTANCE` (a tile and a half) forward at a steady `HOP_VX`,
  `HOP_VY` up (about 5 px high), then sits for `IDLE_TICKS`. It doesn't hop where it would land in
  spikes or more than `SAFE_DROP` tiles lower (`hop_lands_safely`; a wall in the way cuts the hop
  short): it sits on instead. 1 contact damage; an attack hop that hurts the player **bounces
  back** a little off them (`BOUNCE_SPEED` of the hop's speed, `Enemy::hit_player`). Sitting or stepping, **every swing
  hits it** (once: `Game` lets a swing hit an enemy once, by `HitFeedback::hit_by_swing` and
  `Player::swing_count`; its `IMMUNITY_TICKS` only hold off thrown items), and hits **don't hold
  off its attack**: its wait is shortened by the ticks a hit freezes it (`HIT_FROZEN_TICKS`:
  hitstop and knockback, when its update doesn't run). From the **crouch to the landing** of an
  attack (crouching, hopping, bouncing back) `blocks_hit` shrugs off swings and stomps (clink, no
  damage, no knockback) and the hop goes on; **thrown items still hit it** (they don't bounce off). No randomness.
- **Burrower** (`enemies/burrower.rs`, ASCII `u`, `HEALTH` health): keep an eye on the ground. A fixed
  cycle: digging underground (dirt flies, the tell; `FIRST_DIGGING_TICKS` at its own spot, then
  `DIGGING_TICKS`), coming up quickly (`COMING_UP_TICKS`, its animation), spitting a
  `GreenProjectile` at the player (aimed at where they stand), wiggling for `WIGGLE_TICKS`, going
  back down its hole and staying hidden for a moment (`HIDDEN_TICKS`). Then it moves underground
  to a random floor spot in its room (on stone, not wood, with `SURFACE_HEADROOM` free tiles
  above it; one-way platforms don't count) `SURFACE_MIN_DX` to `SURFACE_MAX_DX` to the side of the
  player and about on their level, **at least `MIN_MOVE` from where it went down**, so it never
  comes up right under the player, never in the same hole twice, and can't be waited out far
  away. With no such spot (a player against a wall has few) it takes one of the closest further
  away (if there is none at all: somewhere random nearby). It can be hit only while out; a hit
  sends it down. Not knocked back.
- **Mimic** (`enemies/mimic.rs`, ASCII `m`, 3 health): look before you grab. The crate's size and
  look (its sprite is built from the crate's pixels). Disguised it doesn't move, hurt, get knocked
  back, show a health bar or **close the doors** (`Enemy::keeps_doors_closed`), and every
  `TWITCH_EVERY_TICKS` it twitches for `TWITCH_TICKS` (the tell: the lid lifts, eyes peek out).
  It wakes when the player's center comes within `WAKE_RANGE_X` (and about level) or when hit:
  it shakes open for `OPENING_TICKS` (the doors close now), then hops after the player (short low
  hops with pauses, never into spikes or down a big drop, like the slime), 1 contact damage. Dead,
  it spills `COINS` coins in a fixed fan (`Enemy::take_dropped_items`, `Item::popped_coin`).
- **Ceiling spitter** (`enemies/spitter.rs`, ASCII `p`, 3 health, a plant; the type is still
  called `Spitter` in room files): watch above, don't stand still under it. On its first update
  it hangs from the first ceiling above its tile (within `CEILING_SEARCH`), centered in the
  tile; it never moves and isn't knocked back. Every `SPIT_EVERY_TICKS` it spits a `Seed`
  (`ItemType::is_projectile`, no gravity: `ItemType::falls`) at `SEED_SPEED`, **aimed at the
  player's position when the swell starts** (the last `SWELL_TICKS` before each spit, the tell),
  so moving during the swell dodges it. The aim is straight down, turned towards the player by
  at most `MAX_AIM_SLOPE` (tan 20 degrees, no trigonometry: determinism); a player further out
  (or level with it or above) gets the edge of the cone (or straight down). Seeds vanish on
  hitting anything and hurt through the hurtbox like the burrower's spit. A carried item doesn't
  shield against it (the shield is in front of the player, the seed comes from above). It was a
  wall spitter first (seeds straight ahead); that didn't work. The sprite is the old wall
  plant turned a quarter turn (`Sprite::turned`) so it points down.
- **Snake** (`enemies/snake.rs`, ASCII `n`, `LENGTH` balls of `BALL_HEALTH` each; being
  play-tested, kept as simple as possible on purpose): a row of one-tile balls gliding through the
  air like the old phone game's snake, no gravity. It starts coiled up on its tile and uncoils as
  it moves, **always going up first** (so the level designer knows where it goes; also in
  flipped rooms). The head goes straight from tile center to tile center (`TICKS_PER_TILE`;
  positions are worked out from whole ticks, never added up, so they land exactly on the centers)
  and chooses only at a center: straight on if it can, else a random free side, else back the way
  it came, **through its own body** (it passes through itself). It doesn't leave its room: tiles
  of another room and door tiles count as walls (an open door is an empty tile that leads out).
  The balls follow the head's path (its trail of tile centers), so the body turns where the head
  turned; small filler balls sit halfway between them. **Each ball takes its own hits**: a swing
  or thrown item hits only the ball nearest to the player or item (`Enemy::parts`,
  `maybe_got_hit_at`), only that ball flashes, and a damaged ball shows its own health bar. A
  **stomp does nothing**: the player passes into it and gets hurt like on any touch (1 damage). A
  broken ball bursts at the snake's next update (after the hitstop); a broken head makes the next
  ball the head, and a broken ball in the middle splits the snake: the back part becomes a new
  snake (`SpawnEnemy`, not limited per room) that keeps going the way its first ball was moving.
  Not knocked back; spikes don't hurt it (it never falls). It is seen from above: a spine bump
  in the middle of each ball and filler, so each turns the way its part of the body moves. Drawn
  in two passes, every outline first and then the fills from the tail to the head, so the fills
  cover the outlines where balls meet and the body reads as one.
  - **Sway and dust** (draw and particles only): a wave runs from the head down the body, each
    part swaying up to 1 px across its way. It scrapes short-lived crumbs off the cave's back wall
    from under its balls, each ball in turn; they drift sideways and fall (sideways too, or under a
    snake going up or down they would never show), drawn behind the enemies so they come out from
    under the body, in greys lighter than the background's own near-black ones so they show.
- **A carried item blocks enemy shots** (the burrower's spit and other enemy projectiles,
  `Player::held_item_box`, checked in `Game::update` before the item moves): a clink, the shot is
  gone, and a carried crate breaks open (`Item::handle_being_swung`), its coins flying the way the
  shot went.
- Enemy interfaces used by these (in `enemies/common.rs`): `debug_state` (tests),
  `blocks_hit` (blocked thrown items bounce back, `BLOCKED_ITEM_BOUNCE`), `hit_player` (its touch
  just hurt the player), `take_item_form`, `carried_form`, `notice_items` / `take_item` /
  `take_dropped_items`, `keeps_doors_closed`, `parts` / `damage_boxes` / `maybe_got_hit_at` /
  `flashes_whole_body` / `health_bars` (enemies made of parts), and the results `ThrowItem`,
  `PickUpItem`, `SpawnEnemy`. Shared helpers: `line_of_sight`, `ledge_ahead`, `safe_landing`,
  `hop_lands_safely`, `floor_continues`.
- The other enemies and their ideas for the rework: `docs/handoff/enemy-rework.md`.

## Spikes (`state/spikes.rs`)

`OverlayTile::Spikes` on an Empty tile, usually a one-tile pit in the floor. Not solid; items just rest in the pit. The deadly part is the tile's lower
half (`spike_box`, tips `SPIKE_TOP` below the tile top, art in `assets/sprites/spikes.aseprite`).

**The rule is one function, `lands_on_spikes(map, before, after)`:** the creature was falling
going into the tick (`before.vy > 0`, the speed before this tick's physics, which zeroes `vy` on
landing), its feet went down into a spike box during the tick (from above the box's bottom to
below the tips, so a terminal-velocity fall can't skip them), and its box overlaps the spike tile
sideways by more than `SPIKE_SIDE_MARGIN`. So standing, walking, crouching in spikes and jumping
up are safe; landing from a jump or fall kills (also a straight-up jump in a pit that comes back
down).

`Game::update` checks the player after its update (not while `OnLadder` or dead:
`Player::can_fall_onto_spikes`, so climbing down a ladder into spikes is safe, jumping or falling
off one isn't) and kills it with `Player::kill` (through immunity; the usual death and game
over). Each updated enemy is checked the same way (its bb before and after its update or
knockback) and dies with `Enemy::kill`; walking enemies (worm) on spikes live and turn at a
spike pit like at any ledge; jumping slimes, diving bats and anything knocked into a pit die. Burrowers never move with a
velocity (they teleport), so spikes can't kill them; they don't surface on spike tiles.

## Rooms (`state/map_like/`)

- **Object templates** (`map_like/common.rs`) are the enemies and items placed in a room
  (`ObjectTemplateType`: Bat .. CeilingBat, then Crate, SmallStone, LargeStone, Coin; new
  variants go at the end), with `(x, y)` the top-left of the bounding box and a `chance` (0..=1;
  missing in JSON means 1, and 1 isn't written). When a map is made, `GameMap::spawn_objects`
  goes through the rooms and their templates in order: `ObjectTemplate::roll` rolls the chance
  with the game RNG, **except at 100 %, which takes no roll** (so rooms without chances give the
  same games as before chances existed), and `spawn` gives a `Spawn::Enemy` or `Spawn::Item`.
- **Disabled rooms** are skipped by the map generator; the checkbox in the editor's level list
  toggles the flag (it saves only the flag to that room's file, never the edited room).
- **A room's outside never changes.** Its size, shape and door slots are the base's, whatever
  version is picked and whichever doors get connected, so the map generator can place it by
  its base alone. Variants and door layers only change the inside (the content test
  `variants_and_door_layers_stay_inside_the_room`: they paint only on the room's own tiles,
  never `NotPartOfRoom`, never over a door).
- **Variants** (`map_like/variant.rs`): `Room::variants: Vec<RoomVariant>` (JSON `"variants"`,
  left out when empty): random changes to the inside, for variety (a pit that is there or not).
  **Each variant is on half the time, on its own roll** (`Room::roll_variants`), so every
  combination is equally likely and a few small variants give many versions of a room: n
  variants make 2^n. There is no chance per variant and no "one of these" groups, to keep it
  simple; groups can come when a room needs them. A `RoomVariant` is a tile grid with its own
  `x, y, w, h` (in the room file's coordinates, like the room's `x, y` and its objects) of
  `Option<BaseTile>` / `Option<OverlayTile>` (`null` = no change), plus added
  `object_templates`. `Room::resolve(&on)` makes the room with the variants in `on` painted, in
  the variants' order (`&[]`: the base):
  - a painted base tile replaces the base tile **and its overlay** (with the variant's overlay
    there, or none), so Stone over a ladder clears the ladder; an overlay alone replaces just the
    overlay (`"None"` removes it); `Empty` clears.
  - Where variants paint the same cell, the later one wins. Variants that clash (two pits side by
    side making a jump too long, a pit cutting the way to a door) are the level designer's to
    avoid: nothing checks the combinations for reachability.
  - Cells painted outside the room are ignored; position, size and doors stay the base's.
  - Objects: the base's, then each variant's (a variant can't remove any).
- **Door layers** (`RoomDoor::layer`, a `RoomVariant`; JSON `"layer"` on the door, left out when
  empty): what a door needs when it leads somewhere, e.g. the ladder and platforms up to a top
  door. The base is the room with every door closed; a door's layer is painted (with the same
  rules as a variant, after the variants, so a door's ladder wins over a variant's pit) only
  when the door is connected (`Room::apply_door_layers`). Side doors usually need none. One
  layer per door. Layers of different doors (and the variants) may paint the same cells; the
  later one wins, and keeping them compatible is the level
  designer's job (nothing checks reachability per combination).
- `Room::set_pos` moves variants and door layers too.
- **Flipping** (`map_like/flip.rs`; `Room::flippable`, JSON `"flippable"`, left out when false):
  a flippable room is played mirrored left-right half the time, for variety without designing
  another version. It's off by default because some rooms only work one way round (a jump
  that is only fair from one side), and only the level designer can tell. `Room::flipped`
  mirrors the room in place: tiles, doors (left and right doors swap), door layers, variants
  and objects (each keeps its distance from the other wall). Enemies spawned from a flipped
  room's templates face the other way (`Enemy::flip_facing`: the worm and slime; the mimic
  stays as it is, because its disguise is the crate drawn facing left, and it turns to the
  player when it wakes anyway). Never flipped up and down: gravity, ladders and ceiling
  enemies make up and down too different.

  The format (`object_templates` may be left out):
  ```json
  "variants": [{ "x": 0, "y": 2, "w": 5, "h": 1,
    "base": [null, null, "Wood", null, null],
    "overlay": ["Platform", "Platform", null, "Platform", "Platform"],
    "object_templates": [{ "x": 2.25, "y": 1.375, "object_type": "Crate", "chance": 0.5 }] }]
  "doors": [{ "x": 4, "y": 0, "dir": "Up",
    "layer": { "x": 5, "y": -1, "w": 1, "h": 3, "base": [null, null, null],
               "overlay": ["Ladder", "Ladder", "Ladder"] } }]
  ```

## Map generation (`state/map_like/game_map.rs`)

`GameMap::new_random(&rooms, rng, room_count)` ignores disabled rooms, starts from the **first**
room that has a StartDoor, then attaches rooms without a start or exit door, door to door, until
there are `room_count - 1`. Then it attaches one **exit room** (a room with an ExitDoor) **last**, and not to the start room, so nothing is attached behind it (the future
boss room; a connector can still join it into a loop, see Connectors).

- **Uniform choice:** each attempt (`try_attach_room`) picks the room to add **uniformly at
  random** (so no room or kind of room is favoured). Whenever a room is picked (the start room
  too), `Room::choose_version` rolls each of its variants (on half the time) and resolves it,
  so a room with many variants isn't picked more often; a room without variants takes no random
  number. Then a flippable room is flipped half the time, a roll of its own
  (not extra versions), so flipping doesn't make a room more likely either; a room that can't
  flip takes no random number for it, so its maps stay the same. Rooms are classified (start, exit, normal) **by their base**; the
  content test `variants_keep_the_start_and_exit_doors_of_their_room` makes every combination of
  variants (and the door layers) keep them. Rooms on a `GameMap` have no variants.
- **Door layers last:** when every room is placed, `GameMap::apply_door_layers` paints each
  room's layers of the doors that lead to another room (a `MapDoor` there) and drops the rest,
  before the tiles are flattened and objects spawned. Placement never looks at layers: they only
  change tiles that no other room may share (see Compact placement).
- **Compact placement:** all valid placements of the chosen version are listed
  (`placements_for`: a not yet used door of a placed room, an opposite door of the new room, no
  overlap) and scored with
  `placement_cost(old_size, new_size)` on the map's bounding box: the relative area growth (a
  room inside the bounding box costs 0) plus `ASPECT_PENALTY` per unit of aspect ratio beyond
  `ASPECT_LIMIT` (inside 1:2..2:1 only the area counts). It picks randomly among the placements
  within `PLACEMENT_COST_TOLERANCE` of the cheapest, for variety. The exit room is placed the
  same way.
- **Shared walls:** rooms may overlap only on wall tiles that are the same in both rooms **and on
  the outer edge of both** (`Room::is_room_border`, diagonals included). A tile deeper in a thick
  wall can't be shared: a door layer may open it (the passage behind a door), and the flattened
  map takes each tile from the first room placed there, so the other room's wall would block
  the doorway. So thick walls leave a gap between rooms; that is accepted to
  keep the generator simple.
- **Doors under walls:** since walls are shared, a room's door can end up under another room's
  wall (where three rooms meet at a corner). Such a door is never used, by a room or a
  connector (`covered_by_another_room`): the other room's wall would stay in the doorway.
- **Stopping:** a room with no valid placement is a failed attempt; when every candidate has
  failed since the last added room, the generator stops early (else `MAX_ATTACH_ATTEMPTS`). A
  candidate counts as failed when the version drawn for it didn't fit, even if another version
  would have.
- **Connectors (loops):** after **every room added** (normal rooms and the exit room),
  `GameMap::add_connectors` adds generated connector rooms (`map_like/connector.rs`,
  `Room::connector`) as long as one fits, each making a loop. For each free door it searches
  windows of `CONNECTOR_MIN_SIZE` to `CONNECTOR_MAX_SIZE` tiles with the door on an edge facing
  in; the connector joins the free doors on that window's edges facing in (not on a corner),
  **one per room** (only one door between two rooms; with two doors of one room on the edges,
  each is tried, and the other stays a wall), if there are at least two and two of them belong to
  rooms `CONNECTOR_MIN_ROOM_DISTANCE` doors apart (so the loop has at least 4 rooms; the others
  may be their neighbours). Other rooms' free doors are never covered. **3-way connectors are
  preferred:** after every room added only 3- and 4-way connectors are looked for; 2-way ones
  are added once the map (with the exit) is complete, so they don't take a hole first. It is found as a one tile wide path of empty tiles (from each door
  straight out, then with at most one bend to a hub below the highest door, on the row of the
  lowest one, so the low part is a floor and the climb is at the high door, on either side) with stone
  around it (diagonals too); the rest of its box is not part of it, so L, T and + shapes come
  out by themselves. It fits when its path is outside every room and its walls are outside or on
  solid tiles of rooms (shared walls) and cover no other free door. The ones joining the most
  doors, then with the shortest path, are preferred; one of those is picked at random.
  - **Widening:** the chosen connector's path then widens towards its inside, the middle
    (average position) of its tiles that aren't doors (`connector::grow`): a tile in a horizontal
    stretch widens up or down towards it, one in a vertical stretch left or right, by up to
    `CONNECTOR_WIDEN` tiles, where the tile and its wall fit (outside every room, no other room's
    free door covered, no room opened: `GameMap::connector_can_open`). An L fills its inner
    corner, a U between its arms; a straight corridor stays thin.
  - **Ladders:** from the top of each vertical stretch of the path, and from below each door in
    its ceiling (a `Down` door of the room above), down to the bottom of the open area (not onto
    a floor door). So a C (two side doors stacked on one side) and an L from a high side door
    down to a floor door can be climbed; jump off the ladder's top into the door.
  - Mirrored doors give a mirrored connector (unit test).

  Connectors come **on top of** the floor's room count (`room_count_without_connectors`), have no
  objects, have no door layers of their own, and `GameMap::links` records the rooms each door
  joins (`loop_count` = doors - rooms + 1). Plan and next steps: `docs/handoff/map-loops.md`.
- **Measuring:** `cargo run --example map_stats` prints size, aspect, fill and room usage over
  many seeds (`-- --show N` draws game seed N's map as ASCII); `tests/content.rs` checks that
  rooms are used about equally and maps stay roughly square. Long rooms with doors only on
  their short sides make maps wide.
- Unused doors of a room stay walls. `GameMap::exit_pos()` finds the exit. The rooms are then
  flattened into one tile grid (`rebuild_tile_cache`). `MapDoor` is a door between rooms (see Doors
  between rooms).

## Doors between rooms (`MapDoor`, `Game::update`)

- **Closed while the room has enemies:** at the end of every tick, all doors close if an enemy's
  middle is in the player's current room (`GameMap::get_room_at`), and open again on the tick
  the last one dies. A cleared room stays open. Doors start open. A closed door is solid
  (`GameMap::overlaps_solid`) for the player, enemies and items. Enemies in other rooms are
  frozen, so they don't count and can't reach a door.
- **It closes on the player:** the current room changes when the player's middle crosses into
  the new room, which is while they are still in the doorway, so the door closes on them. While
  the player overlaps a closed door, `Game::update` pushes them (and skips their own update, so
  input is ignored) to the nearest free spot in the current room: sideways at
  `DOOR_PUSH_SPEED` (about 12 ticks out of a side door), down at the falling speed, up with a
  small boost.
- **Floor doors are level with the floor:** an up/down door's sprite is drawn `FLOOR_DOOR_RAISE`
  higher (`MapDoor::sprite_pos`) and its solid box starts at the top of its tile (`MapDoor::bb`),
  so the player walks over a closed one like over the floor. Side doors are centered in their
  tile.
- **Going up through a floor door** closes it for 120 ticks (`set_closed_for_frames`) even
  without enemies, so the player is pushed up and lands on it instead of falling back.
- **Items in a doorway** are pushed out like the player, into the player's room at
  `DOOR_PUSH_SPEED` (their own physics is skipped meanwhile). Thrown items bounce off a closed
  door. The way out is `GameMap::way_out_of_door` for both.
- Tests: `tests/gameplay/doors.rs` (and the up-door tests in `interactions.rs`).

## Editor and room play (`src/debug_menu/`)

- **Editor UI** (`debug_menu/editor.rs`): four tool rows (Tiles, Enemies, Items, Doors; clicking
  an icon picks the tool; the Enemies row's Remove removes items too), the level list, then the
  open room's Save / Del / New room / Play. The editor's own test player only moves around the
  room (no enemies, items or damage); Play runs the room as a real game.
- **Snake path preview** (`draw_snake_path` in `render/game.rs`, `snake::path_counts`): a placed
  snake gets a line along where it goes, because its turns at walls are hard to picture while
  designing a room. The editor plays it in a number of seeded games from its tile, in the version
  on screen, each as many tiles long as the **Snake path** slider says (0 turns it off); the line
  is wider between the tiles it goes between more often. Doors count as walls, as in a game.
- **Optimize for snakes** (`Editor::optimize_for_snakes`, `state/snake_layout.rs`): turns
  background tiles into wood and wood into background so that the placed snakes (all of them
  together) go over the room's tiles as evenly as they can, scored over the same seeded games as
  the preview. Only plain background and wood change, never stone, a tile with an overlay, one
  under a placed object or one next to a door (a wall there would block the doorway), so the
  designer decides what may change by painting background or wood (and can turn the wood into
  stone afterwards). It changes only the layer on screen. A tile walled off counts as never
  visited, so filling the room in doesn't pay. It is a hill climb: each press tries a fixed number
  of random flips, keeps those that don't make it less even, and goes on from the last result;
  Cmd+Z undoes a press.
- **Snap bottom / Snap top** (`snap_to_floor`, `snap_to_ceiling`): a placed enemy or item moves
  straight down (up) from the click until its bottom (top) rests on the first floor (ceiling).
  Every tile column the box covers counts, with `floor` so negative coordinates work. A floor is
  a solid tile or a one-way platform; a ceiling is a solid tile only. Snap bottom wins when both
  are on. Clicking inside a solid tile is not handled (the object is placed where the scan stops).
- **Autosave** (`GameStateDebugMenu::autosave`): opening another room from the level list, New
  room, Play, switching to Game and closing the window (`Stage::quit_requested_event`, also while
  playing a room) save the open room to its file, shrunk like Save, but only if it changed
  (`Room::save_json_if_changed` compares the rooms, not the text, so files in an older format
  aren't rewritten; it prints `Autosaved r_NNN`). The editor keeps its own unshrunk copy. Del
  doesn't save the deleted room. There is no way to throw edits away yet (a Revert is a README
  TODO).
- **Undo** (`state/edit_history.rs`): Cmd+Z (or Ctrl+Z) undoes, with Shift redoes (`main.rs`;
  not while egui has a text field focused). The history keeps whole copies of the room (up to
  `MAX_UNDO`, 200 steps): each step is the room and the selected layer (`Layer::Variant` or `Layer::Door`) just before and just
  after one edit. `Stage::draw` calls `GameStateDebugMenu::edit_checkpoint` every frame while no
  mouse button is held (neither in the world nor in egui), and `EditHistory::checkpoint` records
  a step when the room's content changed (`Room::same_content`, which ignores `disabled` and the
  caches). So a paint stroke or a slider drag is one step, and any new edit tool is covered
  without code of its own. Selecting a variant isn't an edit; undo shows the variant selected
  before the edit, redo the one after it. The `disabled` checkbox and moving the test player
  aren't undone; Save's shrinking is a step. `Editor::load_room` (opening a room, New room, Del,
  switching to the editor) starts a new history; Play and Edit keep it. Autosave doesn't touch it.
- **Combined tiles** (`tile_paint`): the Ladder tool over a platform or spikes (or Platform /
  Spikes over a ladder) paints a `LadderPlatform` / `LadderSpikes`; painting repeats on every
  mouse move while the button is held, so painting a combined tile with either of its tools
  keeps it (to undo one, Clear it first).
- **Level list:** always sorted by name (sorting by other things went unused). Each row shows
  the room's name ("(+N)" for its variants) and then icons, packed one after another in a fixed
  order: start door, exit door, then its enemies. Only what defines a room: no items, enemy
  counts, flip or door sides (most rooms have doors on every side by design). Enemies count in
  the base and in every variant, alike. The list keeps one height and the icon column one width
  (scrolling instead), so the window doesn't change size when the filter does.
- **Level filter:** a button above the list for each of those things; one can be on at a time
  (a room has one or two kinds of enemy, so "rooms with this" is the question). The filter
  isn't saved: every start shows all rooms. A filtered-out open room stays open.
- **Flip:** the room controls' "Flip" checkbox sets `Room::flippable`. It is part of the
  room's content (`Room::same_content`), so it is undone and autosaved like an edit, unlike
  the level list's enabled checkbox. The editor always shows the room as drawn.
- **Right-clicking** a placed enemy or item opens its menu (`Editor::object_menu`, an egui window
  at the click: a Chance slider 0-100 % and Delete; the object blinks white meanwhile). A left
  click in the room or the window's X closes it; the right button never paints tiles
  (`main.rs`). Objects below 100 % are drawn half transparent.
- **Variants and door layers** (`Editor::layer`: `None` for the base, `Layer::Variant(i)` or
  `Layer::Door(i)`): the room controls have a version selector (Base, V1, V2 ...;
  `Editor::select_variant`) with New variant, Duplicate and Delete variant. **Right-clicking a
  door** (where no object is) starts editing its layer, and right-clicking it again goes back
  to the base (`Editor::toggle_door_layer`); the selector then shows "Door ↑" selected. A
  layer is cleared by erasing its tiles (Erase) and removing its objects. With a
  layer selected, `Editor::map()` is the room with it applied (`Editor::view`, rebuilt by
  `edit_layer`: a variant over the base, or the base with just that door's layer), so the tile
  mesh and the test player use it; `draw_world` dims every tile the layer doesn't paint with a
  translucent black rect (over the base's overlay sprites, under the objects), draws the base's
  doors (except the edited door) and objects faded and the layer's on top. Doors that have a
  layer get a yellow dot. Tile tools paint into the layer (both the base tile and the overlay, so
  painting replaces the tile completely), the Erase tool (first in the Tiles row, layers only)
  sets a cell back to "no change", and placing or removing objects works on the layer's. Doors
  belong to the base: the Doors tool does nothing while a layer is selected. The right-click
  menu finds the layer's objects first, then the base's (`ObjectMenu::in_variant`).
- **Playing a room:** Play puts a `RoomPlay` (`debug_menu/play.rs`: the room as it is now,
  unsaved edits included, the selected variant, the test player's position and a new random
  seed, printed as `Playing the room, seed: N`; each variant is on half the time, from the seed
  (`RoomPlay::variants_on`), and **the selected variant always**, so the one being edited is
  always played, printed as `Variants on: V1, V3`; each door is on or off half the time each, from the seed
  (`RoomPlay::doors_on`), but two doors next to each other are never both on, because the map
  generator can't connect both (the room beside one would cover the other), printed as `Doors on: Up (4, 0), ...`. A door that is on is built
  like a connected one (`MapSetup::SingleRoomWithOpenDoors`,
  `GameMap::from_single_room_with_open_doors`): an open doorway (leading nowhere), a `MapDoor`
  that closes while the room has enemies, and the door's layer; a door that is off stays wall; `RoomPlay::with_seed` replays a run) in
  `DebugMenu::play_request`. `Stage` takes it, builds the game (`RoomPlay::build_game`: a
  `SingleRoom` game with all the rules) and keeps the `Editor` in `Stage::playing` meanwhile.
  The Debug window then shows only **Edit** (back to the same editor, room and
  `current_room_file` unchanged) and **Restart (R)**. R and Z after game over restart with a
  **new seed** (`RoomPlay::rerolled`), so every start rolls the objects' chances again. A
  flippable room is played flipped half the time, from the seed (`RoomPlay::flipped`, printed
  as `Flipped`); flipping keeps the doors' order, so the same doors are on either way.
- **Playing a room from the command line:** `cargo run -- r_NNN [--variant N] [--seed N]`
  (`debug_menu/play.rs`: `parse_args`, `find_room` takes `r_NNN`, the number alone or the file name) opens the
  editor on the room (with variant N selected, so always on) and plays it at once, the same as opening it and pressing Play: Edit, Play
  and R work as usual and edits are autosaved to the room's file. The editor's test player stands
  where they would after walking in (`room_start_pos`): at the start door, or just inside the
  first door (leftmost, then highest; played alone the doors are walls), or in the center. Play
  itself starts the player just inside one of the doors that are on, picked from the seed
  (`RoomPlay::start_pos`), and only uses the test player's position when no door is on. `--seed` keeps that seed on every start
  instead of rolling a new one. A wrong room name or variant prints the room list and exits
  before the window opens.
- **Enemy states:** the Debug window's "Show enemy states" (in a game, and while playing a room)
  writes each enemy's state (`Enemy::debug_state`, e.g. "crouching", "charging") above it, for the
  enemies in the player's room (`GameStateDebugMenu::enemy_states`). egui draws it behind the
  debug windows (`draw_enemy_states` in `main.rs`, `Camera::tile_to_screen`), so screenshots from
  `capture` don't show it. Enemies that don't report a state show nothing.

## Rendering details

- **Tile cache:** all tile layers (`TileLayer`: background, not-part-of-room, stone, wood) go into
  one dual-grid mesh (`render/tiles.rs`: `TileMesh::push_layer`, `DUAL_GRID_UV_TABLE`), which
  covers the visible area plus `CACHE_MARGIN` cells and is rebuilt only when the camera leaves
  that area or `MapLike::tile_revision()` changes.
- **Shaders** (`render/shaders.rs`): **sprite** (texture times vertex color; also rectangles and
  the HUD) and **tile** (magenta pixels in `tilemap16.png` show a repeating 64x64 region of
  `tile_backgrounds.png`, anchored to the world). The atlas has no magenta pixels.
- **Batching:** `QuadBatch` (`render/batch.rs`) collects quads with per-vertex color and splits
  them into texture segments (one draw call per texture change). Colored rectangles use a 1x1
  white texture. `GpuMesh` grows (and frees) its buffers as needed; each buffer is uploaded at
  most once per frame.
- **Room parts** (`map_like/room_parts.rs`, `GameMap::room_parts`): rooms have walls thicker
  than one tile so door layers can open a passage through them, but the minimap and the dark
  overlay show a room up to the **inner face** of its outer wall. The outer wall is every solid
  tile joined side by side through solid tiles to the room's outer edge; its tiles that touch the
  rest (diagonals included) are the border, the others deep wall. A ledge, pillar or wood block
  standing on the outer wall can't be told apart from a thicker wall, so it counts as wall (shown
  on the minimap, its far side dark); free-standing inner walls are inside. Worked out once per
  room when the map is built, after the door layers, so an opened passage is inside.
- The "dark" overlay hides everything but the current room's inside and border (its deep wall is
  dark too) and animates during room transitions (`DrawableGameState::dark_tiles`). It is
  rebuilt every frame.
- **Minimap** (`minimap.rs`): built as a CPU pixel image and uploaded only when the room changes
  (`Renderer::set_minimap_image`). `minimap_cell` classifies each tile of a visited room. It
  shows **only the room's border** (see Room parts; stone or wood wall; deep wall is hidden) and its **doors to other rooms** (a wooden door, side or
  floor/ceiling); everything inside the room (inner walls, ladders, platforms, start and exit
  doors, spikes) is plain open space, current room or not. Neighbouring rooms share their border
  tiles, so a shared tile shows if any room that has it is visited and is "current" if one of them
  is the current room (`GameMap::room_indices_at_i`). `paint_cells` draws a `CELL`-sized cell
  per tile from `assets/minimap_tiles.png`.
  Walls get an edge (grass on top) on each side facing open space. **Unexplored doors**
  (`unexplored_doors`: a visited room on one side, an unvisited one on the other; a door with no
  room behind it, as in a room played from the editor, gets none) get a red arrow
  on a separate marker layer (`paint_markers`) in the hidden tile just behind the door, pointing
  into the unvisited room (one tileset cell; `Tileset::paint_turned` mirrors or rotates it). The
  big map leaves a `BIG_MAP_MARGIN` so the arrows fit. The markers are static on the corner map
  and pulse on the big map (`marker_pulse`, timed by the presentation-only `Game::ticks`). The
  big map snaps to a whole number of screen pixels per minimap pixel and the corner view is 1:1,
  so the pixel art stays crisp.
- **Room icons** (big map only): `room_icons` lists, for each visited room, one icon per kind of
  thing in it: the exit door, coins and crates lying there (an item belongs to the room its
  center is in; the carried item doesn't count). They are rebuilt every frame from the game's
  items, so they follow thrown crates and new coins. `draw_room_icons` draws them as HUD sprites
  (`minimap_icons`, 7x7 px, about 1.75 tiles) over the map, in a row centered on the room's
  bounding box, one minimap pixel per icon pixel at the big map's final size. They stay hidden
  while the map grows, appear once it reaches `ROOM_ICONS_SHOW_AT_SIZE` of its final size and
  fade in over `ROOM_ICONS_FADE_TICKS`; they vanish at once when the map closes.
- **HUD:** `Renderer::draw_hud_text` uses the `font` sprite (3x5 glyphs with a 1 px outline in
  5x7 frames: frames 0-9 are digits, 10-35 are A-Z; other characters are spaces).
  `draw_hud_sprite` draws any atlas frame. `Renderer::draw_counter` draws a 5x5 icon (`heart`,
  `coin`) plus a number in a row of the top left corner. HUD art is drawn at `HUD_SCALE` screen
  pixels per art pixel. The coin counter pops on the tick a coin is collected
  (`COUNTER_POP_TICKS`, `Game::ticks_since_coin()`).

## Sound details (`sound_handler.rs`)

- `SoundPlayer`: `play(sound)` and `play_note(sound, note)` (the `note`-th note of a rising major
  scale, up to one octave; for streaks). `RecordingSound` (tests): `played()` returns the
  requested sounds in order, `requests()` includes the notes, `Sim::notes(sound)` lists them.
- The `define_sounds!` macro maps the `Sound` enum to `assets/sounds/src/<name>.wav`. At startup,
  `SoundHandler` decodes them (`hound`) and **resamples** each into pitch variants in memory (a
  higher pitch is also shorter, like tape speed). `play()` picks a random variant at a random
  volume; per-sound ranges and which sounds get scale notes are in `Sound::variation`. A file
  that fails to load prints `Sound not loaded: ...` and that sound is silent.
- **Same-tick stagger:** the same sound requested again in a tick is delayed a few ticks per
  repeat (`Stagger`). `Stage` calls `SoundHandler::end_tick()` after every tick.
- **Coin streak:** coins don't play their own sound; `Game` counts a `CoinStreak` and calls
  `play_note(CollectCoin, n)`. A coin within `COIN_STREAK_TICKS` of the previous one plays the
  next note; otherwise it starts again at 0.
