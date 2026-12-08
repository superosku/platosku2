//! Floors: the exit door and moving on to the next floor.

use crate::common::{mirror_x, room_facing};
use platosku2::camera::Camera;
use platosku2::sim::{Key, Sim};
use platosku2::state::GameState;
use platosku2::state::game_state::{
    DOOR_WALK_TICKS, FLOOR_FADE_TICKS, GAME_OVER_DELAY_TICKS, Game, MapSetup,
};
use platosku2::state::map_like::Room;
use platosku2::state::player::{Player, PlayerState};

/// A start room with a door to the right, into an exit room with the exit
/// door in the middle of its floor.
fn exit_game() -> Sim {
    let start = Room::from_ascii(
        0,
        0,
        &[
            "######", //
            "#....#", //
            "#S...>", //
            "######", //
        ],
    );
    let exit = Room::from_ascii(
        0,
        0,
        &[
            "#######", //
            "#.....#", //
            "<..E..#", //
            "#######", //
        ],
    );
    let sim = Sim::from_builder(Game::builder().map(MapSetup::Random(vec![start, exit])));
    assert_eq!(sim.game.map.rooms.len(), 2, "the exit room should connect");
    sim
}

/// The tile column the player's center is in.
fn player_column(sim: &Sim) -> i32 {
    sim.player().bb.get_center().x.floor() as i32
}

fn exit_column(sim: &Sim) -> i32 {
    sim.game.map.exit_pos().unwrap().0
}

/// Walks with `dir` until the player's center is in the exit door's column,
/// then stops and lets the player come to a halt there.
fn walk_to_exit(sim: &mut Sim, dir: Key) {
    let exit_x = exit_column(sim);
    sim.press(dir);
    sim.run_until(300, |g| g.player.bb.get_center().x.floor() as i32 == exit_x)
        .expect("should reach the exit door");
    sim.release(dir).run(20);
    assert_eq!(player_column(sim), exit_column(sim), "stopped at the exit");
}

/// Taps Up at the exit: the player walks in, and the floor changes once the
/// screen has faded to black, not a tick earlier.
fn take_exit(sim: &mut Sim) {
    let floor = sim.game.floor;
    sim.tap(Key::Up);
    assert!(sim.game.is_entering_exit(), "up at the exit walks into it");
    sim.run(DOOR_WALK_TICKS + FLOOR_FADE_TICKS - 2);
    assert_eq!(
        sim.game.floor, floor,
        "the last tick before the floor changes"
    );
    sim.run(1);
    assert_eq!(
        sim.game.floor,
        floor + 1,
        "the floor changes on a black screen"
    );
}

fn darkness(sim: &Sim) -> Option<f32> {
    sim.game.floor_fade().map(|(darkness, _)| darkness)
}

fn pressing_up_at_the_exit_goes_to_the_next_floor() {
    let mut sim = exit_game();
    sim.run(30);
    let start = sim.player().bb;
    walk_to_exit(&mut sim, Key::Right);
    assert_eq!(sim.game.floor, 1);
    let health = sim.player().health.current;

    take_exit(&mut sim);
    // The player is back at the start door, standing still.
    let bb = sim.player().bb;
    assert_eq!((bb.x, bb.y), (start.x, start.y.floor()));
    assert_eq!((bb.vx, bb.vy), (0.0, 0.0));
    assert_eq!(sim.player().health.current, health, "health carries over");
    assert_eq!(
        sim.game.visited_rooms.len(),
        1,
        "only the start room is explored"
    );
    sim.run(30);
    assert!(sim.player().is_on_ground(), "lands at the start of floor 2");
    assert_eq!(sim.game.floor, 2);
}

fn the_exit_works_when_coming_back_from_the_right() {
    let mut sim = exit_game();
    sim.run(30);
    // Walk past the exit to the end of the room, then come back to it.
    let exit_x = exit_column(&sim);
    sim.press(Key::Right)
        .run_until(300, |g| {
            g.player.bb.get_center().x.floor() as i32 >= exit_x + 2
        })
        .expect("should get past the exit");
    sim.release(Key::Right).run(20);
    assert_eq!(sim.game.floor, 1, "walking past the exit does nothing");
    walk_to_exit(&mut sim, Key::Left);
    take_exit(&mut sim);
}

fn walking_through_the_exit_while_holding_up_takes_it() {
    // Holding up is enough; it doesn't need a fresh press.
    let mut sim = exit_game();
    sim.run(30);
    sim.press(Key::Up).press(Key::Right);
    sim.run_until(300, |g| g.floor == 2)
        .expect("should go to floor 2 on reaching the exit");
}

fn up_away_from_the_exit_does_nothing() {
    let mut sim = exit_game();
    sim.run(30);
    sim.press(Key::Up).run(30);
    assert_eq!(sim.game.floor, 1, "up at the start does nothing");
    // One column before the exit is not enough either.
    let exit_x = exit_column(&sim);
    sim.release(Key::Up).press(Key::Right);
    sim.run_until(300, |g| {
        g.player.bb.get_center().x.floor() as i32 == exit_x - 1
    })
    .expect("should reach the column before the exit");
    // Up stops the walk on this tick, so the player is still a column short.
    sim.release(Key::Right).press(Key::Up).run(1);
    assert_eq!(player_column(&sim), exit_x - 1);
    assert_eq!(sim.game.floor, 1, "the column before the exit does nothing");
}

fn up_in_the_air_above_the_exit_does_nothing() {
    let mut sim = exit_game();
    sim.run(30);
    walk_to_exit(&mut sim, Key::Right);
    // Jump straight up and hold up until just before landing.
    sim.tap(Key::Jump).press(Key::Up);
    sim.run_until(60, |g| g.player.bb.vy > 0.0)
        .expect("should start falling");
    assert_eq!(sim.game.floor, 1, "no exit while in the air");
    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("should land");
    sim.run(1);
    assert!(
        sim.game.is_entering_exit(),
        "up still held after landing takes the exit"
    );
}

fn dying_ends_the_game_after_a_short_delay() {
    // Walk into a row of slimes until they kill us (they hop after us).
    let mut sim = crate::common::sim_in(&[
        "###############", //
        "#.............#", //
        "#.............#", //
        "#Sssssss......#", //
        "###############", //
    ]);
    sim.press(Key::Right);
    sim.run_until(3000, |g| g.player.health.current < g.player.health.max)
        .expect("should get hurt");
    assert!(!sim.game.is_game_over(), "hurt is not over");
    sim.run_until(3000, |g| matches!(g.player.state(), PlayerState::Dead))
        .expect("should die");
    assert!(!sim.game.is_game_over(), "not over right away");

    sim.run(GAME_OVER_DELAY_TICKS - 1);
    assert!(!sim.game.is_game_over(), "last tick before the game over");
    sim.run(1);
    assert!(sim.game.is_game_over(), "the game is over after the delay");
    assert_eq!(sim.game.ticks_since_game_over(), Some(0));
    sim.run(300);
    assert!(sim.game.is_game_over(), "and stays over");
    assert_eq!(sim.game.floor, 1);
}

fn the_exit_of_a_room_without_a_start_door_starts_at_the_player_pos() {
    // Like playing a room from the editor: no start door, the player starts at
    // a given position. The next floor (the same room) starts there again.
    let room = Room::from_ascii(
        0,
        0,
        &[
            "#######", //
            "#.....#", //
            "#...E.#", //
            "#######", //
        ],
    );
    let mut sim = Sim::from_builder(Game::builder().single_room(room).player_pos(1.0, 2.0));
    sim.run(30);
    let start = sim.player().bb;
    walk_to_exit(&mut sim, Key::Right);
    take_exit(&mut sim);
    let bb = sim.player().bb;
    assert_eq!((bb.x, bb.y), (1.0, 2.0), "back at the player pos");
    sim.run(30);
    assert_eq!(sim.player().bb.x, start.x);
    assert!(sim.player().is_on_ground());
}

fn walking_into_the_exit_ignores_input_and_ends_in_the_door_middle() {
    let mut sim = exit_game();
    sim.run(30);
    walk_to_exit(&mut sim, Key::Right);
    let y = sim.player().bb.y;
    sim.tap(Key::Up);
    // Keys pressed while walking in do nothing.
    sim.press(Key::Left).press(Key::Jump).run(DOOR_WALK_TICKS);
    let center = sim.player().bb.get_center().x;
    let door_middle = exit_column(&sim) as f32 + 0.5;
    assert!(
        (center - door_middle).abs() < 1e-4,
        "{center} in the door's middle"
    );
    assert_eq!(sim.player().bb.y, y, "no jump");
    sim.run(FLOOR_FADE_TICKS - 2);
    assert_eq!(sim.player().bb.get_center().x, center, "stays in the door");
    assert_eq!(sim.game.floor, 1);
}

fn walking_into_the_exit_is_the_same_both_ways() {
    let rows = [
        "#########", //
        "#.......#", //
        "#..E....#", //
        "#########", //
    ];
    let walk_in = |dir: Key| {
        // Standing in the door's column, 2 px from its left edge.
        let w = Player::new(0.0, 0.0).bb.w;
        let x = mirror_x(3.0 - w * 0.5 + 2.0 / 16.0, w, 9.0, dir);
        let builder = Game::builder().single_room(room_facing(&rows, dir));
        let mut sim = Sim::from_builder(builder.player_pos(x, 2.0));
        sim.run(30);
        let before = mirror_x(sim.player().bb.x, w, 9.0, dir);
        sim.tap(Key::Up);
        let mut path = vec![before];
        for _ in 0..DOOR_WALK_TICKS {
            sim.run(1);
            path.push(mirror_x(sim.player().bb.x, w, 9.0, dir));
        }
        path
    };
    let right = walk_in(Key::Right);
    let left = walk_in(Key::Left);
    for (r, l) in right.iter().zip(&left) {
        assert!((r - l).abs() < 1e-4, "mirrored: {right:?} vs {left:?}");
    }
    assert_ne!(right[0], right[right.len() - 1], "steps to the middle");
}

fn the_screen_fades_out_and_back_in_around_the_floor_change() {
    let mut sim = exit_game();
    sim.run(30);
    walk_to_exit(&mut sim, Key::Right);
    assert_eq!(sim.game.floor_fade(), None);
    sim.tap(Key::Up).run(DOOR_WALK_TICKS - 1);
    assert_eq!(
        sim.game.floor_fade(),
        Some((0.0, 2)),
        "not dark while walking in"
    );
    sim.run(1);
    assert!(darkness(&sim).unwrap() > 0.0, "then it darkens");
    sim.run_until(FLOOR_FADE_TICKS, |g| g.floor == 2)
        .expect("should change floors");
    assert_eq!(
        sim.game.floor_fade(),
        Some((1.0, 2)),
        "black on the new floor"
    );

    // The player can move at once while it fades back in.
    let x = sim.player().bb.x;
    sim.press(Key::Right).run(FLOOR_FADE_TICKS - 1);
    assert!(sim.player().bb.x > x, "moves during the fade-in");
    assert!(
        darkness(&sim).unwrap() > 0.0,
        "the last tick of the fade-in"
    );
    sim.run(1);
    assert_eq!(sim.game.floor_fade(), None, "faded in");
}

fn enemies_keep_moving_but_cant_hurt_the_player_walking_into_the_exit() {
    // The player stands in the exit door; the slime next to it hops through
    // them.
    let room = Room::from_ascii(
        0,
        0,
        &[
            "#########", //
            "#.......#", //
            "#..Es...#", //
            "#########", //
        ],
    );
    let builder = Game::builder().single_room(room).player_pos(3.25, 2.0);
    let mut sim = Sim::from_builder(builder);
    let health = sim.player().health.current;
    // Up just as the slime hops at the player, so it lands while they walk in.
    let slime_x = sim.game.enemies[0].bb().x;
    sim.run_until(300, |g| g.enemies[0].bb().x != slime_x)
        .expect("the slime should hop");
    sim.tap(Key::Up);
    let mut touched = false;
    for _ in 0..DOOR_WALK_TICKS + FLOOR_FADE_TICKS - 2 {
        assert!(!sim.player().can_be_hit());
        sim.run(1);
        touched |= sim.game.enemies[0].bb().overlaps(&sim.player().hurtbox());
    }
    assert!(touched, "the slime reaches the player");
    assert_eq!(sim.player().health.current, health, "and doesn't hurt them");
}

fn the_camera_jumps_to_the_new_floor() {
    let mut sim = exit_game();
    let mut camera = Camera::new(0.0, 0.0, 1.0, 800.0, 600.0);
    sim.run(30);
    walk_to_exit(&mut sim, Key::Right);
    take_exit(&mut sim);
    sim.game.update_camera(&mut camera, false);
    let index = sim.game.current_room_index().expect("in the start room");
    let room = &sim.game.map.rooms[index];
    let (x, y) = room.get_pos();
    let center = (
        x as f32 + room.w as f32 * 0.5,
        y as f32 + room.h as f32 * 0.5,
    );
    assert_eq!((camera.x, camera.y), center, "no sliding across the map");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        pressing_up_at_the_exit_goes_to_the_next_floor,
        the_exit_works_when_coming_back_from_the_right,
        walking_through_the_exit_while_holding_up_takes_it,
        up_away_from_the_exit_does_nothing,
        up_in_the_air_above_the_exit_does_nothing,
        dying_ends_the_game_after_a_short_delay,
        the_exit_of_a_room_without_a_start_door_starts_at_the_player_pos,
        walking_into_the_exit_ignores_input_and_ends_in_the_door_middle,
        walking_into_the_exit_is_the_same_both_ways,
        the_screen_fades_out_and_back_in_around_the_floor_change,
        enemies_keep_moving_but_cant_hurt_the_player_walking_into_the_exit,
        the_camera_jumps_to_the_new_floor,
    ]
}
