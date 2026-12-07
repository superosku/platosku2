//! End-to-end tests for player movement: walking, jumping, coyote time,
//! ladders, one-way platforms and ledge hanging.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::player::PlayerState;

const FLAT: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#S.................#",
    "####################",
];

/// A settled player standing on the floor of `FLAT`.
fn standing_in_flat_room() -> Sim {
    let mut sim = sim_in(FLAT);
    sim.run(30);
    assert!(sim.player().is_on_ground());
    sim
}

/// Jumps while holding the jump key for `hold_ticks` and returns the height
/// reached, in tiles.
fn jump_height(sim: &mut Sim, hold_ticks: u32) -> f32 {
    let start = sim.player().bb.y;
    let mut min_y = start;
    sim.press(Key::Jump)
        .run_observing(hold_ticks.max(1), |g| min_y = min_y.min(g.player.bb.y))
        .release(Key::Jump)
        .run_observing(120, |g| min_y = min_y.min(g.player.bb.y));
    start - min_y
}

fn player_settles_on_floor() {
    let sim = standing_in_flat_room();
    assert!((feet(&sim) - 6.0).abs() < 0.001, "feet at {}", feet(&sim));
    assert_eq!(sim.player().bb.vy, 0.0);
}

fn walking_accelerates_to_max_speed_and_stops_with_friction() {
    let mut sim = standing_in_flat_room();
    let x0 = sim.player().bb.x;

    sim.press(Key::Right).run(3);
    assert_eq!(sim.player().bb.vx, 0.06, "max speed after 3 ticks");

    sim.run(57);
    let walked = sim.player().bb.x - x0;
    assert!((3.4..3.7).contains(&walked), "walked {walked} tiles in 1 s");

    sim.release(Key::Right).run(20);
    assert_eq!(sim.player().bb.vx, 0.0, "friction should stop the player");
}

fn walking_into_a_wall_stops_at_the_wall() {
    let mut sim = standing_in_flat_room();
    sim.press(Key::Left).run(60);
    // The left wall is the column x = 0..1.
    let x = sim.player().bb.x;
    assert!((1.0..1.01).contains(&x), "x = {x}");
}

fn tapping_jump_gives_a_low_jump_and_holding_a_high_one() {
    let mut sim = standing_in_flat_room();
    let tap = jump_height(&mut sim, 1);
    let held = jump_height(&mut sim, 30);

    assert!((0.9..1.2).contains(&tap), "tap jump height {tap}");
    assert!((2.1..2.4).contains(&held), "held jump height {held}");
}

fn jump_plays_sound_and_lands_again() {
    let mut sim = standing_in_flat_room();
    sim.clear_sounds();
    sim.tap(Key::Jump);
    assert_eq!(sim.sounds(), vec![Sound::Jump]);
    assert!(sim.player().bb.vy < 0.0, "should be moving up");

    let landed = sim.run_until(120, |g| g.player.is_on_ground());
    assert!(landed.is_some(), "player should land");
}

fn holding_jump_does_not_jump_again_after_landing() {
    let mut sim = standing_in_flat_room();
    sim.press(Key::Jump).run(120);
    assert!(sim.player().is_on_ground());
    sim.clear_sounds().run(60);
    assert!(
        sim.player().is_on_ground(),
        "holding jump must not bunny hop"
    );
    assert!(sim.sounds().is_empty());
}

const LEDGE: &[&str] = &[
    "##############",
    "#............#",
    "#............#",
    "#S...........#",
    "#####........#",
    "#............#",
    "#............#",
    "##############",
];

/// Walks right off the ledge and returns the sim on the first tick the player is
/// in the air.
fn just_walked_off_ledge() -> Sim {
    let mut sim = sim_in(LEDGE);
    sim.run(30).press(Key::Right);
    let ticks = sim.run_until(200, |g| !g.player.is_on_ground());
    assert!(ticks.is_some(), "player never left the ledge");
    sim.release(Key::Right);
    sim
}

fn holding_jump_while_walking_off_a_ledge_does_not_launch_upwards() {
    let mut sim = sim_in(LEDGE);
    sim.run(30).press(Key::Jump).run(60);
    sim.press(Key::Right);
    sim.run_until(200, |g| !g.player.is_on_ground())
        .expect("player never left the ledge");
    sim.run(1);
    assert!(sim.player().bb.vy > 0.0, "should fall, not rise");
}

/// Coyote time: jumping still works this many ticks after the first tick in
/// the air (`safe_edge_frames` in player.rs).
const COYOTE_TICKS: u32 = 2;

fn coyote_time_allows_jumping_just_after_leaving_a_ledge() {
    let mut sim = just_walked_off_ledge();
    sim.run(COYOTE_TICKS).tap(Key::Jump);
    assert!(sim.player().bb.vy < 0.0, "late jump should still work");
    assert!(sim.sounds().contains(&Sound::Jump));
}

fn coyote_time_ends_exactly_one_tick_later() {
    let mut sim = just_walked_off_ledge();
    sim.run(COYOTE_TICKS + 1).clear_sounds().tap(Key::Jump);
    assert!(sim.player().bb.vy > 0.0, "coyote time is over, should fall");
    assert!(!sim.sounds().contains(&Sound::Jump));
}

fn no_jump_long_after_leaving_a_ledge() {
    let mut sim = just_walked_off_ledge();
    sim.run(8).clear_sounds().tap(Key::Jump);
    assert!(sim.player().bb.vy > 0.0, "should still be falling");
    assert!(!sim.sounds().contains(&Sound::Jump));
}

const LADDER: &[&str] = &[
    "#######", "#..H..#", "#..H..#", "#..H..#", "#.SH..#", "#######",
];

/// Walks right until the player's center is over the ladder column (x = 3).
fn at_ladder_bottom() -> Sim {
    let mut sim = sim_in(LADDER);
    sim.run(30).press(Key::Right);
    let reached = sim.run_until(60, |g| {
        let center = g.player.bb.x + g.player.bb.w * 0.5;
        (3.2..3.8).contains(&center)
    });
    assert!(reached.is_some(), "never reached the ladder");
    sim.release(Key::Right).run(10);
    sim
}

fn climbing_a_ladder_up_and_down() {
    let mut sim = at_ladder_bottom();
    let start_y = sim.player().bb.y;

    sim.press(Key::Up).run(1);
    assert!(matches!(sim.player().state(), PlayerState::OnLadder));
    // Climbing snaps the player to the middle of the ladder.
    let center = sim.player().bb.x + sim.player().bb.w * 0.5;
    assert!((center - 3.5).abs() < 0.001, "center {center}");

    sim.run(120).release(Key::Up);
    let top_y = sim.player().bb.y;
    assert!(
        start_y - top_y > 2.5,
        "climbed only {} tiles",
        start_y - top_y
    );
    // Ladder climbing moves the player without collision checks, so the head can
    // end up at most one climb step (max_speed = 0.06 tiles, under one pixel)
    // inside the ceiling tile.
    assert!(top_y >= 1.0 - 0.06, "climbed into the ceiling: y = {top_y}");

    sim.press(Key::Down);
    let off = sim.run_until(200, |g| !matches!(g.player.state(), PlayerState::OnLadder));
    assert!(off.is_some(), "should leave the ladder at the bottom");
    assert!(
        (feet(&sim) - 5.0).abs() < 0.01,
        "back on the floor, feet {}",
        feet(&sim)
    );
}

fn jumping_off_a_ladder() {
    let mut sim = at_ladder_bottom();
    sim.press(Key::Up).run(30).release(Key::Up);
    assert!(matches!(sim.player().state(), PlayerState::OnLadder));
    sim.clear_sounds().tap(Key::Jump);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(sim.sounds().contains(&Sound::Jump));
    sim.run(1);
    assert!(sim.player().bb.vy < 0.0, "should move up after jumping");
}

const TALL_LADDER: &[&str] = &[
    "######################",
    "#....................#",
    "#..H.................#",
    "#..H.................#",
    "#..H.................#",
    "#..H.................#",
    "#..H.................#",
    "#..H.................#",
    "#.SH.................#",
    "######################",
];

/// Climbs the tall ladder (in `TALL_LADDER` facing `dir`) for a while and
/// returns the sim, on the ladder.
fn on_tall_ladder(dir: Key) -> Sim {
    let rows = rows_facing(TALL_LADDER, dir);
    let mut sim = sim_in(&rows.iter().map(String::as_str).collect::<Vec<_>>());
    let ladder_center = mirror_x(3.5, 0.0, 22.0, dir);
    sim.run(30).press(dir);
    sim.run_until(60, |g| {
        let center = g.player.bb.x + g.player.bb.w * 0.5;
        (center - ladder_center).abs() < 0.3
    })
    .expect("never reached the ladder");
    sim.release(dir)
        .run(5)
        .press(Key::Up)
        .run(50)
        .release(Key::Up);
    assert!(matches!(sim.player().state(), PlayerState::OnLadder));
    sim
}

/// Jumps off the ladder in `TALL_LADDER` facing `dir`, holding `keys`, and
/// returns (height risen, horizontal distance towards `dir` when back at the
/// starting height).
fn ladder_jump(dir: Key, keys: &[Key]) -> (f32, f32) {
    let mut sim = on_tall_ladder(dir);
    let (x0, y0) = (sim.player().bb.x, sim.player().bb.y);
    for &key in keys {
        sim.press(key);
    }
    let mut min_y = y0;
    let mut reach = None;
    let mut prev_y = y0;
    sim.tap(Key::Jump).run_observing(120, |g| {
        let y = g.player.bb.y;
        min_y = min_y.min(y);
        if reach.is_none() && prev_y < y0 && y >= y0 {
            reach = Some(match dir {
                Key::Left => x0 - g.player.bb.x,
                _ => g.player.bb.x - x0,
            });
        }
        prev_y = y;
    });
    (
        y0 - min_y,
        reach.expect("never came back down to the starting height"),
    )
}

fn jumping_off_a_ladder_height_and_reach() {
    let (rise, reach) = ladder_jump(Key::Right, &[]);
    assert!(
        (0.95..1.05).contains(&rise),
        "ladder jump rose {rise} tiles"
    );
    assert!(
        reach.abs() < 0.01,
        "a straight jump comes down where it started, moved {reach}"
    );

    let (rise, reach) = ladder_jump(Key::Right, &[Key::Right]);
    assert!(
        (0.95..1.05).contains(&rise),
        "ladder jump rose {rise} tiles"
    );
    assert!(
        (1.9..2.2).contains(&reach),
        "ladder jump reached {reach} tiles to the right"
    );
}

/// A ladder that goes one tile above the ledge beside it, as in the rooms.
const LADDER_BY_LEDGE: &[&str] = &[
    "#########",
    "#.......#",
    "#.......#",
    "#.H.....#",
    "#.H######",
    "#.H.....#",
    "#SH.....#",
    "#########",
];

/// The ledge in `LADDER_BY_LEDGE` towards `dir`, with the player on its
/// ladder (centered in the ladder column), Up released.
fn on_ladder_by_ledge(dir: Key, climb_ticks: u32) -> Sim {
    let rows = rows_facing(LADDER_BY_LEDGE, dir);
    let mut sim = sim_in(&rows.iter().map(String::as_str).collect::<Vec<_>>());
    let ladder_center = mirror_x(2.5, 0.0, 9.0, dir);
    sim.run(30).press(dir);
    sim.run_until(60, |g| {
        let center = g.player.bb.x + g.player.bb.w * 0.5;
        (center - ladder_center).abs() < 0.3
    })
    .expect("never reached the ladder");
    sim.release(dir)
        .run(5)
        .press(Key::Up)
        .run(climb_ticks)
        .release(Key::Up);
    assert!(matches!(sim.player().state(), PlayerState::OnLadder));
    sim
}

fn opposite(dir: Key) -> Key {
    match dir {
        Key::Left => Key::Right,
        _ => Key::Left,
    }
}

/// Steps off the top of the ladder towards the ledge, holding `keys` too,
/// and returns the player's x after walking for a while.
fn step_off_onto_ledge(dir: Key, keys: &[Key]) -> f32 {
    let mut sim = on_ladder_by_ledge(dir, 200);
    for &key in keys {
        sim.press(key);
    }
    sim.press(dir).run(1);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(sim.player().is_on_ground());
    assert!(
        (feet(&sim) - 4.0).abs() < 0.01,
        "on the ledge, feet {}",
        feet(&sim)
    );
    sim.run(40);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(
        (feet(&sim) - 4.0).abs() < 0.01,
        "still on the ledge, feet {}",
        feet(&sim)
    );
    let x = mirror_x(sim.player().bb.x, sim.player().bb.w, 9.0, dir);
    assert!(x > 3.0, "walked onto the ledge, x {x}");
    x
}

fn stepping_off_a_ladder_onto_a_ledge() {
    let right = step_off_onto_ledge(Key::Right, &[]);
    let left = step_off_onto_ledge(Key::Left, &[]);
    assert!(
        (right - left).abs() < 0.001,
        "right {right}, left {left} (mirrored)"
    );
}

fn stepping_off_a_ladder_holding_up_does_not_grab_it_again() {
    let right = step_off_onto_ledge(Key::Right, &[Key::Up]);
    let left = step_off_onto_ledge(Key::Left, &[Key::Up]);
    assert!(
        (right - left).abs() < 0.001,
        "right {right}, left {left} (mirrored)"
    );
}

/// Climbs from the bottom of the ladder holding Up and `dir` (towards the
/// ledge) and returns how far (tiles) the feet were below the ledge's top on
/// the last tick on the ladder.
fn climb_towards_ledge(dir: Key) -> f32 {
    let mut sim = on_ladder_by_ledge(dir, 40);
    assert!(feet(&sim) - 4.0 > 0.5, "starts well below the ledge");
    let mut last_feet_on_ladder = 0.0;
    sim.press(Key::Up).press(dir).run_observing(120, |g| {
        if matches!(g.player.state(), PlayerState::OnLadder) {
            last_feet_on_ladder = g.player.bb.y + g.player.bb.h;
        }
    });
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(
        (feet(&sim) - 4.0).abs() < 0.01,
        "on the ledge, feet {}",
        feet(&sim)
    );
    last_feet_on_ladder - 4.0
}

fn climbing_towards_a_ledge_steps_onto_it_as_the_feet_pass() {
    let right = climb_towards_ledge(Key::Right);
    let left = climb_towards_ledge(Key::Left);
    assert!(
        (right - left).abs() < 0.001,
        "right {right}, left {left} (mirrored)"
    );
    // Steps off within 6 px below the ledge's top, not lower.
    assert!(
        right > 5.0 / 16.0 && right <= 6.0 / 16.0,
        "stepped up {} px",
        right * 16.0
    );
}

fn stopping_right_after_stepping_off_stands_on_the_ledge_edge() {
    let mut xs = vec![];
    for dir in [Key::Right, Key::Left] {
        let mut sim = on_ladder_by_ledge(dir, 200);
        sim.tap(dir).run(60);
        assert!(matches!(sim.player().state(), PlayerState::Normal));
        assert!(sim.player().is_on_ground());
        assert!((feet(&sim) - 4.0).abs() < 0.01, "feet {}", feet(&sim));
        xs.push(mirror_x(sim.player().bb.x, sim.player().bb.w, 9.0, dir));
    }
    assert!((xs[0] - xs[1]).abs() < 0.001, "{xs:?} (mirrored)");
}

/// A ladder through a one-way platform, with nothing to stand on beside it.
const LADDER_THROUGH_PLATFORM: &[&str] = &[
    "#######", "#.....#", "#..H..#", "#..+..#", "#..H..#", "#.SH..#", "#######",
];

fn stepping_off_a_ladder_onto_its_platform() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_in(LADDER_THROUGH_PLATFORM);
        sim.run(30).press(Key::Right);
        sim.run_until(60, |g| {
            let center = g.player.bb.x + g.player.bb.w * 0.5;
            (3.2..3.8).contains(&center)
        })
        .expect("never reached the ladder");
        sim.release(Key::Right)
            .run(5)
            .press(Key::Up)
            .run(200)
            .release(Key::Up);
        assert!(matches!(sim.player().state(), PlayerState::OnLadder));
        let x = sim.player().bb.x;
        sim.tap(dir);
        assert!(matches!(sim.player().state(), PlayerState::Normal));
        assert_eq!(
            sim.player().bb.x,
            x,
            "{dir:?}: no step sideways onto the platform"
        );
        sim.run(60);
        assert!(sim.player().is_on_ground());
        assert!(
            (feet(&sim) - 3.0).abs() < 0.01,
            "{dir:?}: on the platform, feet {}",
            feet(&sim)
        );
    }
}

fn pressing_away_from_the_ledge_stays_on_the_ladder() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = on_ladder_by_ledge(dir, 200);
        let x = sim.player().bb.x;
        sim.press(opposite(dir)).run(30);
        assert!(matches!(sim.player().state(), PlayerState::OnLadder));
        assert_eq!(sim.player().bb.x, x);
    }
}

fn pressing_sideways_mid_ladder_stays_on_the_ladder() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = on_tall_ladder(Key::Right);
        let (x, y) = (sim.player().bb.x, sim.player().bb.y);
        sim.press(dir).run(30);
        assert!(matches!(sim.player().state(), PlayerState::OnLadder));
        assert_eq!((sim.player().bb.x, sim.player().bb.y), (x, y));
    }
}

fn jumping_off_a_ladder_holding_up_and_sideways() {
    let plain = ladder_jump(Key::Right, &[Key::Right]);
    for dir in [Key::Right, Key::Left] {
        let up = ladder_jump(dir, &[Key::Up, dir]);
        assert!(
            (up.0 - plain.0).abs() < 0.001 && (up.1 - plain.1).abs() < 0.001,
            "{dir:?} with Up {up:?}, without {plain:?}"
        );
    }
}

fn jumping_straight_up_off_a_ladder_holding_up_grabs_it_again_falling() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = on_tall_ladder(dir);
        let y0 = sim.player().bb.y;
        sim.press(Key::Up).clear_sounds().tap(Key::Jump);
        assert!(matches!(sim.player().state(), PlayerState::Normal));
        assert!(sim.sounds().contains(&Sound::Jump));
        let mut min_y = y0;
        let mut regrab_vy = None;
        sim.run_observing(60, |g| {
            min_y = min_y.min(g.player.bb.y);
            if regrab_vy.is_none() && matches!(g.player.state(), PlayerState::OnLadder) {
                regrab_vy = Some(min_y);
            }
        });
        let top = regrab_vy.expect("never grabbed the ladder again");
        assert!(
            (0.95..1.05).contains(&(y0 - top)),
            "{dir:?}: rose {} tiles before grabbing the ladder",
            y0 - top
        );
    }
}

const PLATFORM: &[&str] = &[
    "#######", "#.....#", "#..S..#", "#-----#", "#.....#", "#######",
];

fn standing_on_a_one_way_platform() {
    let mut sim = sim_in(PLATFORM);
    sim.run(60);
    assert!(sim.player().is_on_ground());
    assert!((feet(&sim) - 3.0).abs() < 0.01, "feet {}", feet(&sim));
}

fn jumping_up_through_a_platform_from_below() {
    let mut sim = sim_in(PLATFORM);
    sim.run(30)
        .press(Key::Down)
        .tap(Key::Jump)
        .release(Key::Down);
    sim.run(60);
    assert!((feet(&sim) - 5.0).abs() < 0.01, "dropped to the floor");

    // A full jump from the floor passes through the platform and lands on it.
    sim.press(Key::Jump).run(15).release(Key::Jump).run(90);
    assert!(sim.player().is_on_ground());
    assert!(
        (feet(&sim) - 3.0).abs() < 0.01,
        "landed on the platform, feet {}",
        feet(&sim)
    );
}

fn down_and_jump_drops_through_a_platform() {
    let mut sim = sim_in(PLATFORM);
    sim.run(30).clear_sounds();
    sim.press(Key::Down)
        .tap(Key::Jump)
        .release(Key::Down)
        .run(60);
    assert!((feet(&sim) - 5.0).abs() < 0.01, "feet {}", feet(&sim));
    assert!(
        !sim.sounds().contains(&Sound::Jump),
        "dropping is not a jump"
    );
}

const LEDGE_WALL: &[&str] = &[
    "#########",
    "#.......#",
    "#.......#",
    "#.....###",
    "#.....###",
    "#S....###",
    "#########",
];

fn grabbing_a_ledge_and_jumping_up_from_it() {
    let mut sim = sim_in(LEDGE_WALL);
    sim.run(30).press(Key::Right);
    let at_wall = sim.run_until(120, |g| g.player.bb.x + g.player.bb.w > 5.99);
    assert!(at_wall.is_some(), "never reached the wall");
    // Jump up along the wall while holding right.
    sim.press(Key::Jump).run(15).release(Key::Jump);
    let hung = sim.run_until(120, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    });
    assert!(hung.is_some(), "never grabbed the ledge");
    // Hanging aligns the player's top with the top of the ledge tile (applied on
    // the tick after the grab).
    sim.run(1);
    assert_eq!(sim.player().bb.y, 3.0);

    sim.release(Key::Right).run(30);
    assert!(matches!(sim.player().state(), PlayerState::Hanging { .. }));

    sim.clear_sounds().tap(Key::Jump);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(sim.sounds().contains(&Sound::Jump));
}

/// Walks to the right wall of `LEDGE_WALL` and jumps up along it holding
/// right, until the player hangs on the ledge. Right is still held.
fn hang_on_ledge() -> Sim {
    let mut sim = sim_in(LEDGE_WALL);
    sim.run(30).press(Key::Right);
    sim.run_until(120, |g| g.player.bb.x + g.player.bb.w > 5.99)
        .expect("never reached the wall");
    sim.press(Key::Jump).run(15).release(Key::Jump);
    sim.run_until(120, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    })
    .expect("never grabbed the ledge");
    sim.run(1);
    sim
}

const LEDGE_WALL_LEFT: &[&str] = &[
    "#########",
    "#.......#",
    "#.......#",
    "###.....#",
    "###.....#",
    "###....S#",
    "#########",
];

fn grabbing_a_ledge_on_the_left() {
    let mut sim = sim_in(LEDGE_WALL_LEFT);
    sim.run(30).press(Key::Left);
    sim.run_until(120, |g| g.player.bb.x < 3.01)
        .expect("never reached the wall");
    sim.press(Key::Jump).run(15).release(Key::Jump);
    sim.run_until(120, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    })
    .expect("never grabbed the ledge");
    sim.run(1);
    assert_eq!(sim.player().bb.y, 3.0);
    // Snapped against the wall face at x = 3.
    assert!(
        (sim.player().bb.x - 3.0).abs() < 0.001,
        "x = {}",
        sim.player().bb.x
    );
}

/// The player walks off a high platform holding right, falls, hits the wall
/// below the ledge's top edge and slides down past it.
const FALL_TO_LEDGE: &[&str] = &[
    "##########",
    "#........#",
    "#S.......#",
    "###......#",
    "#........#",
    "#........#",
    "#........#",
    "#........#",
    "#.....####",
    "#.....####",
    "##########",
];

fn grabbing_a_ledge_while_falling_from_above() {
    let mut sim = sim_in(FALL_TO_LEDGE);
    sim.run(30).press(Key::Right);
    sim.run_until(200, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    })
    .expect("never grabbed the ledge");
    sim.run(1);
    assert_eq!(sim.player().bb.y, 8.0);
    let front = sim.player().bb.x + sim.player().bb.w;
    assert!((front - 6.0).abs() < 0.001, "front at {front}");
}

/// Jumps up along the wall of `LEDGE_WALL` holding right, lets go of right at
/// the top of the jump, and returns the sim just before the head passes the
/// ledge's top edge (y = 3) on the way down.
fn falling_along_the_wall_without_pressing() -> Sim {
    let mut sim = sim_in(LEDGE_WALL);
    sim.run(30).press(Key::Right);
    sim.run_until(120, |g| g.player.bb.x + g.player.bb.w > 5.99)
        .expect("never reached the wall");
    sim.press(Key::Jump).run(15).release(Key::Jump);
    sim.run_until(60, |g| g.player.bb.vy >= 0.0)
        .expect("never reached the top of the jump");
    sim.release(Key::Right);
    sim.run_until(30, |g| g.player.bb.y > 2.97)
        .expect("never came down to the ledge");
    assert!(sim.player().bb.y < 3.0, "already past the ledge");
    sim
}

fn grabbing_a_ledge_by_pressing_towards_the_wall_at_the_last_moment() {
    let mut sim = falling_along_the_wall_without_pressing();
    sim.press(Key::Right);
    sim.run_until(5, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    })
    .expect("a last-moment press should still grab the ledge");
}

fn falling_past_a_ledge_without_pressing_towards_it_does_not_grab() {
    let mut sim = falling_along_the_wall_without_pressing();
    let hung = sim.run_until(120, |g| {
        matches!(g.player.state(), PlayerState::Hanging { .. })
    });
    assert!(
        hung.is_none(),
        "grabbed the ledge without pressing towards it"
    );
    assert!(sim.player().is_on_ground());
    assert!((feet(&sim) - 6.0).abs() < 0.01, "should land on the floor");
}

fn jumping_from_a_ledge_rises_about_one_tile() {
    let mut sim = hang_on_ledge();
    sim.release(Key::Right).run(5);
    let y0 = sim.player().bb.y;
    let mut min_y = y0;
    sim.tap(Key::Jump)
        .run_observing(90, |g| min_y = min_y.min(g.player.bb.y));
    let rise = y0 - min_y;
    assert!((0.9..1.05).contains(&rise), "ledge jump rose {rise} tiles");
    // Without pressing towards the wall, the player falls back down to the floor.
    assert!((feet(&sim) - 6.0).abs() < 0.01, "feet {}", feet(&sim));
}

fn jumping_from_a_ledge_towards_the_wall_climbs_onto_it() {
    let mut sim = hang_on_ledge();
    // Right is still held from grabbing the ledge.
    sim.tap(Key::Jump).run(90);
    assert!(sim.player().is_on_ground());
    assert!(
        (feet(&sim) - 3.0).abs() < 0.01,
        "should stand on the ledge, feet {}",
        feet(&sim)
    );
    assert!(
        sim.player().bb.x > 6.0,
        "should be on top of the wall, x {}",
        sim.player().bb.x
    );
}

fn down_and_jump_lets_go_of_a_ledge() {
    let mut sim = hang_on_ledge();
    sim.release(Key::Right).run(5).clear_sounds();
    sim.press(Key::Down).tap(Key::Jump).release(Key::Down);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    assert!(sim.player().bb.vy >= 0.0, "letting go is not a jump");
    sim.run(60);
    assert!(
        (feet(&sim) - 6.0).abs() < 0.01,
        "should drop to the floor, feet {}",
        feet(&sim)
    );
    assert!(
        !sim.sounds().contains(&Sound::Jump),
        "letting go makes no jump sound"
    );
}

/// The tests in this file, registered with the harness in main.rs.
pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        player_settles_on_floor,
        walking_accelerates_to_max_speed_and_stops_with_friction,
        walking_into_a_wall_stops_at_the_wall,
        tapping_jump_gives_a_low_jump_and_holding_a_high_one,
        jump_plays_sound_and_lands_again,
        holding_jump_does_not_jump_again_after_landing,
        holding_jump_while_walking_off_a_ledge_does_not_launch_upwards,
        coyote_time_allows_jumping_just_after_leaving_a_ledge,
        coyote_time_ends_exactly_one_tick_later,
        no_jump_long_after_leaving_a_ledge,
        climbing_a_ladder_up_and_down,
        jumping_off_a_ladder,
        jumping_off_a_ladder_height_and_reach,
        jumping_off_a_ladder_holding_up_and_sideways,
        jumping_straight_up_off_a_ladder_holding_up_grabs_it_again_falling,
        stepping_off_a_ladder_onto_a_ledge,
        stepping_off_a_ladder_holding_up_does_not_grab_it_again,
        stopping_right_after_stepping_off_stands_on_the_ledge_edge,
        stepping_off_a_ladder_onto_its_platform,
        climbing_towards_a_ledge_steps_onto_it_as_the_feet_pass,
        pressing_away_from_the_ledge_stays_on_the_ladder,
        pressing_sideways_mid_ladder_stays_on_the_ladder,
        standing_on_a_one_way_platform,
        jumping_up_through_a_platform_from_below,
        down_and_jump_drops_through_a_platform,
        grabbing_a_ledge_and_jumping_up_from_it,
        grabbing_a_ledge_on_the_left,
        grabbing_a_ledge_while_falling_from_above,
        grabbing_a_ledge_by_pressing_towards_the_wall_at_the_last_moment,
        falling_past_a_ledge_without_pressing_towards_it_does_not_grab,
        jumping_from_a_ledge_rises_about_one_tile,
        jumping_from_a_ledge_towards_the_wall_climbs_onto_it,
        down_and_jump_lets_go_of_a_ledge,
    ]
}
