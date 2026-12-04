//! Enemy behaviour: the ceiling bat.

use crate::common::{mirror_x, room_facing};
use platosku2::sim::{Key, Sim};
use platosku2::state::common::BoundingBox;
use platosku2::state::enemies::ceiling_bat::{FIRST_REST_TICKS, SHIVER_TICKS, WAKE_RANGE_X};
use platosku2::state::game_state::{Game, MapSetup};
use platosku2::state::map_like::Room;

/// A bat (`c`, 14 px wide) hanging centered in tile (10, 1): its left edge at
/// x 10 + 1 px, its center at x 10.5. The floor is at y 7.
const ROOM: &[&str] = &[
    "####################",
    "#.........c........#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "####################",
];
const HOME: (f32, f32) = (10.0 + 1.0 / 16.0, 1.0);
const BAT_CX: f32 = 10.5;
const PLAYER_W: f32 = 9.0 / 16.0;
/// The player's start y in `ROOM`: just above the floor, landing on it in a
/// few ticks. (Exactly on the floor would count as stuck in it.)
const START_Y: f32 = 6.0;

/// The tick on which a bat in the player's starting room can first wake: tick
/// 1 updates no enemies (the current room isn't known yet), on tick 2 the bat
/// finds the ceiling, and then it sleeps for `FIRST_REST_TICKS`.
const FIRST_WAKE_TICK: u32 = 2 + FIRST_REST_TICKS;

fn sim_at(rows: &[&str], x: f32, y: f32) -> Sim {
    Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, rows))
            .player_pos(x, y),
    )
}

/// The player standing on the floor of `ROOM` with their center at `cx`.
fn sim_with_player_center_at(cx: f32) -> Sim {
    sim_at(ROOM, cx - PLAYER_W / 2.0, START_Y)
}

fn bat(sim: &Sim) -> BoundingBox {
    *sim.game.enemies[0].bb()
}

fn bat_at_home(game: &Game) -> bool {
    let b = game.enemies[0].bb();
    (b.x, b.y) == HOME
}

fn at_home(sim: &Sim) -> bool {
    bat_at_home(&sim.game)
}

fn ceiling_bat_hangs_still_while_the_player_is_away() {
    let mut sim = sim_with_player_center_at(3.0);
    for _ in 0..300 {
        sim.run(1);
        assert!(at_home(&sim), "the bat moved: {:?}", bat(&sim));
    }
}

fn ceiling_bat_shivers_before_it_swoops_at_a_player_below() {
    for side in [-1.0, 1.0] {
        let mut sim = sim_with_player_center_at(BAT_CX + side);
        // It notices the player as soon as it can, shivers in place for
        // SHIVER_TICKS and moves on the tick after.
        let still = sim.run_until(200, |g| !bat_at_home(g)).expect("no swoop");
        assert_eq!(still, FIRST_WAKE_TICK + SHIVER_TICKS + 1, "side {side}");
        // Towards the player, and down.
        let b = bat(&sim);
        assert!((b.x - HOME.0) * side > 0.0, "side {side}: {b:?}");
        assert!(b.y > HOME.1, "side {side}: {b:?}");
    }
}

fn ceiling_bat_swoops_at_where_the_player_is_when_it_starts_moving() {
    for side in [-1.0, 1.0] {
        // The player wakes the bat on one side, then walks to the other side
        // while it shivers. The swoop follows them there.
        let mut sim = sim_with_player_center_at(BAT_CX + side);
        sim.run(FIRST_WAKE_TICK);
        let key = if side < 0.0 { Key::Right } else { Key::Left };
        sim.press(key);
        sim.run_until(200, |g| !bat_at_home(g)).expect("no swoop");
        let p = sim.player().bb.get_center();
        assert!(
            (p.x - BAT_CX) * side < 0.0,
            "side {side}: the player didn't cross"
        );
        assert!(
            (bat(&sim).x - HOME.0) * side < 0.0,
            "side {side}: {:?}",
            bat(&sim)
        );
    }
}

fn ceiling_bat_drops_straight_down_at_a_player_right_below_it() {
    let mut sim = sim_with_player_center_at(BAT_CX);
    let full = sim.player().health.current;
    let mut lowest = HOME.1;
    sim.run_observing(FIRST_WAKE_TICK + SHIVER_TICKS + 40, |g| {
        let b = g.enemies[0].bb();
        assert_eq!(b.x, HOME.0, "moved sideways: {b:?}");
        lowest = lowest.max(b.y);
    });
    assert!(lowest > HOME.1 + 3.0, "never came down: {lowest}");
    assert_eq!(sim.player().health.current, full - 1);
}

fn ceiling_bat_only_wakes_for_a_player_close_below_it() {
    for side in [-1.0, 1.0] {
        let mut near = sim_with_player_center_at(BAT_CX + side * (WAKE_RANGE_X - 0.05));
        near.run(FIRST_WAKE_TICK + SHIVER_TICKS + 10);
        assert!(!at_home(&near), "side {side}: should have swooped");

        let mut far = sim_with_player_center_at(BAT_CX + side * (WAKE_RANGE_X + 0.1));
        for _ in 0..300 {
            far.run(1);
            assert!(at_home(&far), "side {side}: should still hang");
        }
    }
}

fn ceiling_bat_does_not_see_through_walls() {
    // A shelf between the bat and the player.
    let mut sim = sim_at(
        &[
            "####################",
            "#.........c........#",
            "#..................#",
            "#.......#####......#",
            "#..................#",
            "#..................#",
            "#..................#",
            "####################",
        ],
        BAT_CX - PLAYER_W / 2.0,
        START_Y,
    );
    for _ in 0..300 {
        sim.run(1);
        assert!(at_home(&sim), "the bat moved: {:?}", bat(&sim));
    }
}

fn ceiling_bat_swoop_hurts_a_player_who_stands_still() {
    for side in [-1.0, 1.0] {
        let mut sim = sim_with_player_center_at(BAT_CX + side);
        let full = sim.player().health.current;
        sim.run(FIRST_WAKE_TICK + SHIVER_TICKS + 80);
        assert_eq!(sim.player().health.current, full - 1, "side {side}");
    }
}

fn ceiling_bat_misses_a_player_who_keeps_walking() {
    for (start, key) in [(3.0, Key::Right), (17.0, Key::Left)] {
        let mut sim = sim_with_player_center_at(start);
        let full = sim.player().health.current;
        let mut lowest = HOME.1;
        let mut track = |g: &Game| lowest = lowest.max(g.enemies[0].bb().y);
        sim.press(key).run_observing(220, &mut track);
        sim.release_all().run_observing(100, &mut track);
        assert!(
            lowest > HOME.1 + 3.0,
            "{key:?}: the bat should have swooped, lowest {lowest}"
        );
        assert_eq!(sim.player().health.current, full, "walking with {key:?}");
    }
}

/// The bat's box.
const BAT_W: f32 = 14.0 / 16.0;
const ROOM_W: f32 = 20.0;

/// In `rows` facing `dir`, the player stands a tile to the `dir` side of the
/// bat until it swoops there, then walks back out of reach, so it misses. Returns where the bat hangs afterwards, mirrored back to facing
/// right.
fn where_bat_hangs_after_a_swoop(rows: &[&str], dir: Key) -> (f32, f32) {
    let px = mirror_x(BAT_CX + 1.0 - PLAYER_W / 2.0, PLAYER_W, ROOM_W, dir);
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(room_facing(rows, dir))
            .player_pos(px, START_Y),
    );
    sim.run(2);
    let home = bat(&sim);
    sim.run_until(200, |g| g.enemies[0].bb().x != home.x)
        .expect("no swoop");
    let back = if dir == Key::Right {
        Key::Left
    } else {
        Key::Right
    };
    sim.press(back).run(40).release_all();
    sim.run(300);
    let hung = bat(&sim);
    sim.run_observing(100, |g| {
        let b = g.enemies[0].bb();
        assert_eq!((b.x, b.y), (hung.x, hung.y), "{dir:?}: still moving");
    });
    (mirror_x(hung.x, BAT_W, ROOM_W, dir), hung.y)
}

fn assert_mirrored(left: (f32, f32), right: (f32, f32)) {
    let close = (left.0 - right.0).abs() < 1e-4 && left.1 == right.1;
    assert!(close, "left {left:?} and right {right:?} differ");
}

fn ceiling_bat_hangs_where_its_swoop_ends() {
    let right = where_bat_hangs_after_a_swoop(ROOM, Key::Right);
    assert_mirrored(where_bat_hangs_after_a_swoop(ROOM, Key::Left), right);
    // The arc ends at home height, on the far side of the player, under the
    // same ceiling.
    assert_eq!(right.1, HOME.1);
    assert!(right.0 > HOME.0 + 1.0, "{right:?}");
}

fn ceiling_bat_does_not_hang_from_a_lower_ceiling() {
    // The ceiling is a tile lower from x 13 on, where the arc would end. The
    // arc bumps into it, and the bat flies back towards home, grabbing the
    // first ceiling at home height.
    let rows = &[
        "####################",
        "#.........c..#######",
        "#..................#",
        "#..................#",
        "#..................#",
        "#..................#",
        "#..................#",
        "####################",
    ];
    let right = where_bat_hangs_after_a_swoop(rows, Key::Right);
    assert_mirrored(where_bat_hangs_after_a_swoop(rows, Key::Left), right);
    assert_eq!(right.1, HOME.1);
    assert!(right.0 >= HOME.0 && right.0 + BAT_W <= 13.0, "{right:?}");
}

fn ceiling_bat_dies_after_two_swing_hits() {
    let mut sim = sim_with_player_center_at(BAT_CX + 1.0);
    let mut healths = vec![];
    for _ in 0..1200 {
        if sim.game.enemies.is_empty() {
            break;
        }
        let health = sim.game.enemies[0].get_health().current;
        if healths.last() != Some(&health) {
            healths.push(health);
        }
        // Swing when the bat comes close.
        let b = bat(&sim).center();
        let p = sim.player().bb.get_center();
        let close = (b.x - p.x).abs() < 1.2 && (b.y - p.y).abs() < 1.2;
        if close && sim.player().get_swing_info().is_none() {
            sim.tap(Key::Swing);
        } else {
            sim.run(1);
        }
    }
    assert!(sim.game.enemies.is_empty(), "health went {healths:?}");
    assert_eq!(healths, vec![2, 1]);
}

/// What happened when the player first touched the bat.
#[derive(Debug, PartialEq)]
enum Landing {
    Stomped,
    Hurt,
}

/// The player wakes the bat, steps away so the swoop misses, and jumps on it
/// as it climbs back up at many distances and timings. Feet above the bat before the touch
/// must always mean a stomp, even though the bat rises faster than the player
/// falls near the top of the jump. Returns, per timing, the landings from
/// above (and the tick of the touch).
fn landings_on_rising_bat(side: f32) -> Vec<(u32, u32, u32, Landing, u32)> {
    let away = if side < 0.0 { Key::Left } else { Key::Right };
    let mut landings = vec![];
    for (walk, wait, hold) in
        (0..4).flat_map(|w| (0..40).flat_map(move |t| [10, 25].map(move |h| (10 + w * 10, t, h))))
    {
        {
            let mut sim = sim_with_player_center_at(BAT_CX + side);
            sim.run(FIRST_WAKE_TICK);
            sim.press(away).run(walk).release_all();
            sim.run_until(200, |g| !bat_at_home(g)).expect("no swoop");
            sim.run(wait);
            sim.press(Key::Jump).run(hold).release(Key::Jump);
            let full = sim.player().health.current;
            for t in 0..90 {
                let (b, p) = (bat(&sim), sim.player().bb);
                let from_above = p.y + p.h <= b.y;
                sim.run(1);
                let stomped = sim.game.enemies[0].get_health().current < 2;
                let hurt = sim.player().health.current < full;
                if stomped || hurt {
                    if from_above {
                        let landing = if hurt {
                            Landing::Hurt
                        } else {
                            Landing::Stomped
                        };
                        landings.push((walk, wait, hold, landing, t));
                    }
                    break;
                }
            }
        }
    }
    landings
}

fn ceiling_bat_rising_back_up_is_stomped_not_touched() {
    let left = landings_on_rising_bat(-1.0);
    let right = landings_on_rising_bat(1.0);
    assert_eq!(left, right, "left and right differ");
    let hurt: Vec<_> = right.iter().filter(|l| l.3 == Landing::Hurt).collect();
    assert!(hurt.is_empty(), "hurt landing on the bat: {hurt:?}");
    assert!(right.len() > 10, "too few landings to test: {right:?}");
}

/// The player climbs a ladder in room 0 and jumps up through the floor door
/// (x = 3) of room 1, where a bat hangs right above the door. Returns the sim
/// on the tick the player entered room 1.
fn enter_room_below_a_bat() -> Sim {
    let a = Room::from_ascii(
        0,
        0,
        &[
            "###^###", //
            "#..H..#", //
            "#..H..#", //
            "#S.H..#", //
            "#######", //
        ],
    );
    let b = Room::from_ascii(
        0,
        0,
        &[
            "#######", //
            "#..c..#", //
            "#.....#", //
            "#.....#", //
            "###v###", //
        ],
    );
    let mut sim = Sim::from_builder(Game::builder().map(MapSetup::Random(vec![a, b])));
    assert_eq!(sim.game.map.rooms.len(), 2, "the two rooms should connect");
    sim.press(Key::Right)
        .run_until(120, |g| g.player.bb.x >= 2.9)
        .expect("never reached the ladder");
    sim.release(Key::Right).press(Key::Up);
    sim.run_until(120, |g| g.player.bb.y < 1.0)
        .expect("never reached the top of the ladder");
    sim.release(Key::Up).tap(Key::Jump);
    sim.run_until(60, |g| g.current_room_index() == Some(1))
        .expect("never entered the room above");
    sim
}

fn ceiling_bat_lets_a_player_who_just_came_in_below_it_get_away() {
    // Standing still under it: the bat finds the ceiling on the tick the
    // player comes in, rests, shivers, and moves on the tick after.
    let mut sim = enter_room_below_a_bat();
    let home = bat(&sim);
    let moved = |g: &Game| (g.enemies[0].bb().x, g.enemies[0].bb().y) != (home.x, home.y);
    let still = sim.run_until(300, moved).expect("no swoop");
    assert_eq!(still, FIRST_REST_TICKS + SHIVER_TICKS + 2);

    // Walking off right after landing on the door (which takes a while:
    // the jump through the door and the push out of it): out of reach before
    // the bat can wake, so it never does.
    for key in [Key::Left, Key::Right] {
        let mut sim = enter_room_below_a_bat();
        let full = sim.player().health.current;
        sim.run_until(60, |g| g.player.is_on_ground())
            .expect("never landed");
        sim.press(key).run(30).release_all();
        sim.run_observing(300, |g| assert!(!moved(g), "{key:?}: the bat woke up"));
        assert_eq!(sim.player().health.current, full, "{key:?}");
    }
}

/// A low room: the player can throw (holding Up) at the bat from the floor.
const LOW_ROOM: &[&str] = &[
    "####################",
    "#.........c........#",
    "#..................#",
    "#..................#",
    "####################",
];

fn ceiling_bat_attacks_at_once_when_something_is_thrown_at_it() {
    // The player stands about 3 tiles to the side, out of the bat's range,
    // and throws the box up at it.
    for (x, face) in [(7.0, Key::Right), (13.0, Key::Left)] {
        let mut sim = sim_at(LOW_ROOM, x, 3.0);
        sim.run(20);
        sim.tap(face).run(5);
        assert!(at_home(&sim), "x {x}: woke up before the throw");
        let full = sim.player().health.current;
        sim.press(Key::Up).tap(Key::Swing).release(Key::Up);
        sim.run_until(60, |g| g.enemies[0].get_health().current < 2)
            .expect("the box didn't hit the bat");
        // No shiver: it is well on its way down before a shiver would end.
        sim.run(SHIVER_TICKS);
        assert!(bat(&sim).y > HOME.1 + 1.0, "x {x}: {:?}", bat(&sim));
        sim.run(60);
        assert_eq!(sim.player().health.current, full - 1, "x {x}");
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        ceiling_bat_hangs_still_while_the_player_is_away,
        ceiling_bat_shivers_before_it_swoops_at_a_player_below,
        ceiling_bat_swoops_at_where_the_player_is_when_it_starts_moving,
        ceiling_bat_drops_straight_down_at_a_player_right_below_it,
        ceiling_bat_only_wakes_for_a_player_close_below_it,
        ceiling_bat_does_not_see_through_walls,
        ceiling_bat_swoop_hurts_a_player_who_stands_still,
        ceiling_bat_misses_a_player_who_keeps_walking,
        ceiling_bat_hangs_where_its_swoop_ends,
        ceiling_bat_does_not_hang_from_a_lower_ceiling,
        ceiling_bat_dies_after_two_swing_hits,
        ceiling_bat_attacks_at_once_when_something_is_thrown_at_it,
        ceiling_bat_rising_back_up_is_stomped_not_touched,
        ceiling_bat_lets_a_player_who_just_came_in_below_it_get_away,
    ]
}
