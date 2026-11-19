//! Floors: the exit door and moving on to the next floor.

use platosku2::sim::{Key, Sim};
use platosku2::state::GameState;
use platosku2::state::game_state::{GAME_OVER_DELAY_TICKS, Game, MapSetup};
use platosku2::state::map_like::Room;
use platosku2::state::player::PlayerState;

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
    let sim = Sim::from_builder(
        Game::builder()
            .map(MapSetup::Random(vec![start, exit]))
            .random_items(false),
    );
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

fn pressing_up_at_the_exit_goes_to_the_next_floor() {
    let mut sim = exit_game();
    sim.run(30);
    let start = sim.player().bb;
    walk_to_exit(&mut sim, Key::Right);
    assert_eq!(sim.game.floor, 1);
    let health = sim.player().health.current;

    sim.tap(Key::Up);
    assert_eq!(sim.game.floor, 2, "up at the exit goes to floor 2");
    // The player is back at the start door, standing still.
    let bb = sim.player().bb;
    assert_eq!((bb.x, bb.y), (start.x, start.y.floor()));
    assert_eq!((bb.vx, bb.vy), (0.0, 0.0));
    assert_eq!(sim.player().health.current, health, "health carries over");
    assert_eq!(sim.game.visited_rooms.len(), 0, "a new floor is unexplored");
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
    sim.tap(Key::Up);
    assert_eq!(sim.game.floor, 2);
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
    assert_eq!(
        sim.game.floor, 2,
        "up still held after landing takes the exit"
    );
}

fn dying_ends_the_game_after_a_short_delay() {
    // Walk into a row of slimes until they kill us.
    let mut sim = crate::common::sim_in(&[
        "##########", //
        "#........#", //
        "#Sssssss.#", //
        "##########", //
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
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(room)
            .player_pos(1.0, 2.0)
            .random_items(false),
    );
    sim.run(30);
    let start = sim.player().bb;
    walk_to_exit(&mut sim, Key::Right);
    sim.tap(Key::Up);
    assert_eq!(sim.game.floor, 2, "up at the exit goes to floor 2");
    let bb = sim.player().bb;
    assert_eq!((bb.x, bb.y), (1.0, 2.0), "back at the player pos");
    sim.run(30);
    assert_eq!(sim.player().bb.x, start.x);
    assert!(sim.player().is_on_ground());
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
    ]
}
