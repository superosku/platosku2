//! Doors between rooms: they close while the player's room has enemies
//! (pushing the player out of the doorway) and open when the last one dies.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::state::common::BoundingBox;
use platosku2::state::game_state::{Game, GameBuilder, MapSetup};
use platosku2::state::item::ItemType;
use platosku2::state::map_like::Room;

const PLAYER_W: f32 = 9.0 / 16.0;

/// Room A (room 0, the player's): 8 wide, its door at x = 7, y = 2.
const ROOM_A: &[&str] = &[
    "########", //
    "#......#", //
    "#S.....>", //
    "########", //
];
/// Room B (room 1) with an enemy (a test dummy); attached to A's door, it
/// starts at x = 7.
const ROOM_B_ENEMY: &[&str] = &[
    "##########", //
    "#........#", //
    "<...d....#", //
    "##########", //
];
const ROOM_B_EMPTY: &[&str] = &[
    "##########", //
    "#........#", //
    "<........#", //
    "##########", //
];
/// Room A's width, for [`mirror_x`].
const A_W: f32 = 8.0;

/// The key that walks from room A towards room B, and back.
fn forward(dir: Key) -> Key {
    dir
}
fn back(dir: Key) -> Key {
    match dir {
        Key::Left => Key::Right,
        _ => Key::Left,
    }
}

/// Rooms A and B side by side: B to the right of A for `Key::Right`, both
/// mirrored for `Key::Left`. The player starts empty-handed on A's floor, 3
/// tiles from its far wall (mirrored), unless `setup` says otherwise.
fn side_rooms(b: &[&str], dir: Key, setup: impl FnOnce(GameBuilder) -> GameBuilder) -> Sim {
    let a = room_facing(ROOM_A, dir);
    let b = room_facing(b, dir);
    let builder = Game::builder()
        .map(MapSetup::Random(vec![a, b]))
        .player_pos(mirror_x(3.0, PLAYER_W, A_W, dir), 2.0)
        .empty_handed();
    let sim = Sim::from_builder(setup(builder));
    assert_eq!(sim.game.map.rooms.len(), 2, "the two rooms should connect");
    assert_eq!(sim.game.map.doors.len(), 1);
    sim
}

fn door_is_open(sim: &Sim) -> bool {
    sim.game.map.doors[0].is_open()
}

fn door_bb(sim: &Sim) -> BoundingBox {
    sim.game.map.doors[0].bb()
}

fn overlaps_door(sim: &Sim) -> bool {
    sim.player().bb.overlaps(&door_bb(sim))
}

/// Walks from room A towards B until the room changes, checking that the
/// door stays open until then. Returns the ticks it took.
fn walk_into_room_b(sim: &mut Sim, dir: Key) -> u32 {
    sim.press(forward(dir));
    let mut ticks = 0;
    while sim.game.current_room_index() != Some(1) {
        assert!(door_is_open(sim), "{dir:?}: closed before entering room B");
        sim.run(1);
        ticks += 1;
        assert!(ticks < 300, "{dir:?}: never entered room B");
    }
    ticks
}

fn entering_a_room_with_enemies_closes_its_door() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_ENEMY, dir, |b| b);
        let ticks = walk_into_room_b(&mut sim, dir);
        // It closes on the tick the player's middle crosses into room B,
        // while the player is still in the doorway.
        assert!(!door_is_open(&sim), "{dir:?}: should close on entering");
        assert!(overlaps_door(&sim), "{dir:?}: closes on the player");
        let x = mirror_x(sim.player().bb.x, PLAYER_W, A_W, dir);
        results.push((ticks, x));
    }
    assert_eq!(results[0].0, results[1].0, "same tick both ways");
    assert!(
        (results[0].1 - results[1].1).abs() < 1e-4,
        "mirrored positions: {results:?}"
    );
}

fn entering_a_room_without_enemies_leaves_its_door_open() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_EMPTY, dir, |b| b);
        walk_into_room_b(&mut sim, dir);
        sim.run_observing(60, |g| {
            assert!(g.map.doors[0].is_open(), "{dir:?}: closed in an empty room");
        });
        // And the player walks right through.
        let past_door = mirror_x(9.0, PLAYER_W, A_W, dir);
        let x = sim.player().bb.x;
        assert!(
            if dir == Key::Right {
                x > past_door
            } else {
                x < past_door
            },
            "{dir:?}: x = {x}"
        );
    }
}

/// How long the closing door takes to push the player out of the doorway,
/// with `hold` held from the closing tick on, and where it leaves them.
fn push_out_of_the_door(dir: Key, hold: Key) -> (u32, f32) {
    let mut sim = side_rooms(ROOM_B_ENEMY, dir, |b| b);
    walk_into_room_b(&mut sim, dir);
    sim.release_all().press(hold);
    let mut ticks = 0;
    while overlaps_door(&sim) {
        assert!(!door_is_open(&sim), "{dir:?}: opened during the push");
        assert_eq!(
            sim.game.current_room_index(),
            Some(1),
            "{dir:?}: pushed back into room A"
        );
        sim.run(1);
        ticks += 1;
        assert!(ticks < 60, "{dir:?}: stuck in the closed door");
    }
    assert_eq!(sim.game.current_room_index(), Some(1));
    // Out on room B's side of the door.
    let x = sim.player().bb.x;
    let door = door_bb(&sim);
    if dir == Key::Right {
        assert!(x >= door.x + door.w, "{dir:?}: x = {x}");
    } else {
        assert!(x + PLAYER_W <= door.x, "{dir:?}: x = {x}");
    }
    (ticks, mirror_x(x, PLAYER_W, A_W, dir))
}

fn a_closing_door_pushes_the_player_into_the_room() {
    let right = push_out_of_the_door(Key::Right, Key::Right);
    let left = push_out_of_the_door(Key::Left, Key::Left);
    // About half a tile at 0.05 tiles a tick.
    assert!((8..=14).contains(&right.0), "took {} ticks", right.0);
    assert_eq!(right.0, left.0, "same time both ways");
    assert!((right.1 - left.1).abs() < 1e-4, "{right:?} vs {left:?}");
}

fn the_push_out_of_a_closing_door_ignores_input() {
    for dir in [Key::Right, Key::Left] {
        let walking_on = push_out_of_the_door(dir, forward(dir));
        let still = push_out_of_the_door(dir, Key::Down);
        let turning_back = push_out_of_the_door(dir, back(dir));
        assert_eq!(walking_on, still, "{dir:?}");
        assert_eq!(walking_on, turning_back, "{dir:?}");
    }
}

fn a_closed_door_blocks_the_way_back() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_ENEMY, dir, |b| b);
        walk_into_room_b(&mut sim, dir);
        sim.release_all().run(30);
        sim.press(back(dir)).run(60);
        assert!(!door_is_open(&sim));
        assert_eq!(sim.game.current_room_index(), Some(1), "{dir:?}");
        // Standing against the closed door.
        let x = sim.player().bb.x;
        let door = door_bb(&sim);
        let gap = if dir == Key::Right {
            x - (door.x + door.w)
        } else {
            door.x - (x + PLAYER_W)
        };
        assert!((0.0..0.01).contains(&gap), "{dir:?}: gap {gap}");
        sim.run(10);
        assert_eq!(sim.player().bb.x, x, "{dir:?}: stopped");
        results.push(mirror_x(x, PLAYER_W, A_W, dir));
    }
    assert!((results[0] - results[1]).abs() < 1e-4, "{results:?}");
}

/// Room B with two test dummies (they stand still: the test is about the
/// door), the near one 2 tiles and the far one 6 tiles from the door.
const ROOM_B_TWO_DUMMIES: &[&str] = &[
    "##########", //
    "#........#", //
    "<..d...d.#", //
    "##########", //
];

/// Room B with one test dummy.
const ROOM_B_DUMMY: &[&str] = &[
    "##########", //
    "#........#", //
    "<..d.....#", //
    "##########", //
];

/// Walks towards the nearest enemy and swings at it until it dies. Checks on
/// every tick that the door is closed exactly while room B has enemies.
fn kill_the_nearest_enemy(sim: &mut Sim, dir: Key) {
    let check = |g: &Game| {
        assert_eq!(
            g.map.doors[0].is_open(),
            g.enemies.is_empty(),
            "{dir:?}: the door should be open exactly when no enemies are left"
        )
    };
    let count = sim.game.enemies.len();
    for _ in 0..40 {
        if sim.game.enemies.len() < count {
            return;
        }
        let player = sim.player().bb.get_center().x;
        let nearest = sim
            .game
            .enemies
            .iter()
            .map(|e| e.bb().center().x)
            .min_by(|a, b| (a - player).abs().total_cmp(&(b - player).abs()))
            .unwrap();
        let ahead = (nearest - player) * if dir == Key::Right { 1.0 } else { -1.0 };
        if ahead > 1.0 {
            sim.press(forward(dir))
                .run_observing(5, check)
                .release(forward(dir));
        } else {
            sim.press(Key::Swing)
                .run_observing(1, check)
                .release(Key::Swing)
                .run_observing(14, check);
        }
    }
    panic!("{dir:?}: could not kill the enemy");
}

fn killing_the_last_enemy_opens_the_door() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_TWO_DUMMIES, dir, |b| b);
        walk_into_room_b(&mut sim, dir);
        sim.release_all();
        assert_eq!(sim.game.enemies.len(), 2);

        kill_the_nearest_enemy(&mut sim, dir);
        assert_eq!(sim.game.enemies.len(), 1);
        assert!(!door_is_open(&sim), "{dir:?}: one dummy is still alive");

        // The door opens on the tick the last one dies (checked on every
        // tick by `kill_the_nearest_enemy`).
        kill_the_nearest_enemy(&mut sim, dir);
        assert!(sim.game.enemies.is_empty());
        assert!(door_is_open(&sim), "{dir:?}: opens when the last one dies");

        // The way back is free.
        sim.press(back(dir));
        sim.run_until(400, |g| g.current_room_index() == Some(0))
            .unwrap_or_else(|| panic!("{dir:?}: couldn't go back to room A"));
    }
}

fn a_cleared_room_stays_open() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_DUMMY, dir, |b| b);
        walk_into_room_b(&mut sim, dir);
        sim.release_all();
        kill_the_nearest_enemy(&mut sim, dir);
        assert!(door_is_open(&sim));

        // Back to room A and into room B again: the door stays open.
        sim.press(back(dir));
        sim.run_until(400, |g| g.current_room_index() == Some(0))
            .expect("back in room A");
        sim.run(30).release_all().press(forward(dir));
        sim.run_until(400, |g| g.current_room_index() == Some(1))
            .expect("in room B again");
        sim.run_observing(60, |g| assert!(g.map.doors[0].is_open(), "{dir:?}"));
    }
}

fn a_thrown_item_bounces_off_a_closed_door() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_ENEMY, dir, |b| b.carried_item(ItemType::SmallStone));
        walk_into_room_b(&mut sim, dir);
        // Walk away from the door, turn around and throw at it.
        sim.run(40).release_all().tap(back(dir)).tap(Key::Swing);
        assert_eq!(sim.game.items.len(), 1, "{dir:?}: thrown");
        sim.run(120);
        let stone = *sim.game.items[0].bb();
        let door = door_bb(&sim);
        if dir == Key::Right {
            assert!(stone.x >= door.x + door.w, "{dir:?}: {stone:?}");
        } else {
            assert!(stone.x + stone.w <= door.x, "{dir:?}: {stone:?}");
        }
    }
}

/// Rooms A and B with a small stone lying in the doorway (the door tile is
/// x = 7); the player has walked into room B. Returns the sim and where the
/// stone lay before the player came.
fn stone_in_the_doorway(b: &[&str], dir: Key) -> (Sim, BoundingBox) {
    let stone_x = mirror_x(7.5, 0.0, A_W, dir);
    let mut sim = side_rooms(b, dir, |b| b.item(ItemType::SmallStone, stone_x, 2.8));
    sim.run(10);
    let lying = *sim.game.items[0].bb();
    walk_into_room_b(&mut sim, dir);
    sim.release_all();
    assert!(sim.game.items[0].bb().overlaps(&door_bb(&sim)));
    (sim, lying)
}

fn a_closing_door_pushes_an_item_into_the_room() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let (mut sim, lying) = stone_in_the_doorway(ROOM_B_ENEMY, dir);
        let step = if dir == Key::Right { 1.0 } else { -1.0 };
        let mut ticks = 0;
        while sim.game.items[0].bb().overlaps(&door_bb(&sim)) {
            assert!(!door_is_open(&sim));
            let before = *sim.game.items[0].bb();
            sim.run(1);
            ticks += 1;
            assert!(ticks < 60, "{dir:?}: the stone is stuck in the door");
            // Straight towards room B, a little at a time.
            let now = *sim.game.items[0].bb();
            let moved = (now.x - before.x) * step;
            assert!((0.0..=0.06).contains(&moved), "{dir:?}: moved {moved}");
            assert_eq!(now.y, lying.y, "{dir:?}: the stone moved up or down");
        }
        // Out on room B's side, where it stays lying on the floor.
        sim.run(60);
        assert_eq!(sim.game.items.len(), 1, "{dir:?}: the stone is gone");
        let stone = *sim.game.items[0].bb();
        let door = door_bb(&sim);
        if dir == Key::Right {
            assert!(stone.x >= door.x + door.w, "{dir:?}: {stone:?}");
        } else {
            assert!(stone.x + stone.w <= door.x, "{dir:?}: {stone:?}");
        }
        assert_eq!(stone.y, lying.y, "{dir:?}: still on the floor");
        results.push((ticks, mirror_x(stone.x, stone.w, A_W, dir)));
    }
    assert_eq!(results[0].0, results[1].0, "same time both ways");
    assert!(
        (results[0].1 - results[1].1).abs() < 1e-4,
        "mirrored positions: {results:?}"
    );
}

fn an_item_in_an_open_doorway_stays_put() {
    for dir in [Key::Right, Key::Left] {
        let (mut sim, lying) = stone_in_the_doorway(ROOM_B_EMPTY, dir);
        sim.run_observing(60, |g| {
            assert!(g.map.doors[0].is_open());
            let now = g.items[0].bb();
            assert_eq!((now.x, now.y), (lying.x, lying.y), "{dir:?}: moved");
        });
    }
}

/// Two rooms on top of each other, joined by a door in the upper room's
/// floor at x = 3, y = 3. Room 0 is `first`, room 1 `second`.
fn stacked_rooms(first: &[&str], second: &[&str]) -> Sim {
    let a = Room::from_ascii(0, 0, first);
    let b = Room::from_ascii(0, 0, second);
    let sim = Sim::from_builder(Game::builder().map(MapSetup::Random(vec![a, b])));
    assert_eq!(sim.game.map.rooms.len(), 2, "the two rooms should connect");
    assert_eq!(sim.game.map.doors.len(), 1);
    assert!(sim.game.map.doors[0].goes_up_down);
    sim
}

fn falling_into_a_room_with_enemies_closes_the_door_above() {
    let mut sim = stacked_rooms(
        &[
            "#######", //
            "#.....#", //
            "#S....#", //
            "###v###", //
        ],
        &[
            "###^###", //
            "#.....#", //
            "#.....#", //
            "#....d#", //
            "#######", //
        ],
    );
    // Walk over the door (x = 3) and let go, to fall straight down.
    sim.press(Key::Right)
        .run_until(120, |g| g.player.bb.x >= 3.2)
        .expect("never reached the door");
    sim.release(Key::Right);
    sim.run_until(60, |g| g.current_room_index() == Some(1))
        .expect("never fell into the room below");
    assert!(!door_is_open(&sim), "closes on entering");
    assert!(overlaps_door(&sim), "closes on the player");

    // The door pushes the player on down, without slowing the fall.
    let vy = sim.player().bb.vy;
    assert!(vy > 0.0);
    let mut ticks = 0;
    while overlaps_door(&sim) {
        assert!(sim.player().bb.vy >= vy, "the fall slowed down");
        sim.run(1);
        ticks += 1;
        assert!(ticks < 30, "stuck in the closed door");
    }
    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("never landed");
    assert_eq!(sim.game.current_room_index(), Some(1));
    let landed_y = sim.player().bb.y;
    assert!(landed_y > 6.0, "on the lower floor: y = {landed_y}");

    // The door stays closed overhead: a jump can't get back up.
    sim.tap(Key::Jump);
    let mut peak = f32::MAX;
    sim.run_observing(60, |g| peak = peak.min(g.player.bb.y));
    let door = door_bb(&sim);
    assert!(peak >= door.y + door.h, "jumped into the door: {peak}");
    assert!(!door_is_open(&sim));
    assert_eq!(sim.game.current_room_index(), Some(1));
}

fn jumping_up_into_a_room_with_enemies_keeps_the_door_below_closed() {
    let mut sim = stacked_rooms(
        &[
            "###^###", //
            "#..H..#", //
            "#..H..#", //
            "#S.H..#", //
            "#######", //
        ],
        &[
            "#######", //
            "#....d#", //
            "#.....#", //
            "###v###", //
        ],
    );
    // Climb the ladder to the top and jump off it, through the door.
    sim.press(Key::Right)
        .run_until(120, |g| g.player.bb.x >= 2.9)
        .expect("never reached the ladder");
    sim.release(Key::Right).press(Key::Up);
    sim.run_until(120, |g| g.player.bb.y < 1.0)
        .expect("never reached the top of the ladder");
    sim.release(Key::Up).tap(Key::Jump);
    sim.run_until(60, |g| g.current_room_index() == Some(1))
        .expect("never entered the room above");
    assert!(!door_is_open(&sim));

    // Pushed up out of the door; lands on it.
    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("never landed");
    assert!(!overlaps_door(&sim));
    let door = door_bb(&sim);
    let feet = feet(&sim);
    assert!((feet - door.y).abs() < 0.01, "stands on the door: {feet}");

    // Without enemies the door would open after 120 ticks (see
    // `the_door_below_closes_for_a_while_after_going_up`); with the dummy
    // alive it stays closed and the player keeps standing on it.
    sim.run_observing(300, |g| {
        assert!(!g.map.doors[0].is_open(), "opened under the player");
        assert_eq!(g.current_room_index(), Some(1));
    });
}

/// A closed door in the floor is level with the floor: the player walks over
/// it both ways without dipping or getting stuck. The dummy (walled in, so it
/// stays put) keeps the door closed.
fn walking_over_a_closed_floor_door() {
    let mut sim = stacked_rooms(
        &[
            "#########", //
            "#d#.....#", //
            "###.....#", //
            "#S......#", //
            "#####v###", //
        ],
        &[
            "#####^###", //
            "#.......#", //
            "#########", //
        ],
    );
    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("never landed");
    sim.run(1);
    assert!(!door_is_open(&sim), "the dummy keeps the door closed");
    let floor = feet(&sim);
    assert!((floor - 4.0).abs() < 0.01, "on the floor: {floor}");

    // Walk right past the door, then left past it again.
    for (key, done) in [(Key::Right, 6.5), (Key::Left, 2.0)] {
        sim.press(key);
        let mut ticks = 0;
        loop {
            let x = sim.player().bb.x;
            if (key == Key::Right && x >= done) || (key == Key::Left && x <= done) {
                break;
            }
            sim.run(1);
            ticks += 1;
            assert!(ticks < 120, "{key:?}: stuck at x = {}", sim.player().bb.x);
            let feet = feet(&sim);
            assert!((feet - floor).abs() < 0.01, "{key:?}: feet at {feet}");
            assert!(sim.player().is_on_ground(), "{key:?}: left the ground");
        }
        sim.release(key);
        assert!(!door_is_open(&sim));
    }
}

/// Room B with a mimic (looking like a crate) far from the door.
const ROOM_B_MIMIC: &[&str] = &[
    "##########", //
    "#........#", //
    "<.......m#", //
    "##########", //
];

/// A disguised mimic doesn't close the doors; once it wakes, they close.
fn a_disguised_mimic_leaves_the_door_open() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = side_rooms(ROOM_B_MIMIC, dir, |b| b);
        walk_into_room_b(&mut sim, dir);
        sim.release_all().run(30);
        assert!(door_is_open(&sim), "{dir:?}: open while it pretends");
        sim.press(forward(dir));
        sim.run_until(300, |g| g.enemies[0].debug_state() == "opening")
            .unwrap_or_else(|| panic!("{dir:?}: should wake"));
        sim.release_all().run(1);
        assert!(!door_is_open(&sim), "{dir:?}: closes when it wakes");
    }
}

/// The tests in this file, registered with the harness in main.rs.
pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        entering_a_room_with_enemies_closes_its_door,
        entering_a_room_without_enemies_leaves_its_door_open,
        a_disguised_mimic_leaves_the_door_open,
        a_closing_door_pushes_the_player_into_the_room,
        the_push_out_of_a_closing_door_ignores_input,
        a_closed_door_blocks_the_way_back,
        killing_the_last_enemy_opens_the_door,
        a_cleared_room_stays_open,
        a_thrown_item_bounces_off_a_closed_door,
        a_closing_door_pushes_an_item_into_the_room,
        an_item_in_an_open_doorway_stays_put,
        falling_into_a_room_with_enemies_closes_the_door_above,
        jumping_up_into_a_room_with_enemies_keeps_the_door_below_closed,
        walking_over_a_closed_floor_door,
    ]
}
