//! The worm: crawls slowly back and forth, turning at walls and at ledges.

use platosku2::sim::{Key, Sim};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::Room;

use crate::common::*;

const ROOM_W: f32 = 20.0;

/// A worm at x 8 on a stone ledge at x 6-12 (its top at y 4), with a drop on
/// both sides.
const LEDGE: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#.......w..........#",
    "#.....#######......#",
    "#..................#",
    "#.................S#",
    "####################",
];

/// `LEDGE` with another ledge row.
fn with_ledge(row: &'static str) -> Vec<&'static str> {
    let mut rows = LEDGE.to_vec();
    rows[4] = row;
    rows
}

/// The room as drawn for `Key::Right`; for `Key::Left`, `Room::flipped`, so
/// the worm starts out facing the other way too.
fn sim_facing(rows: &[&str], dir: Key) -> Sim {
    let room = Room::from_ascii(0, 0, rows);
    let room = if dir == Key::Left {
        room.flipped()
    } else {
        room
    };
    Sim::from_builder(Game::builder().seed(0).single_room(room))
}

/// Where the worm went over `ticks` ticks, mirrored back for `Key::Left`.
#[derive(Debug, PartialEq)]
struct Crawl {
    /// The leftmost left edge of its box.
    min_x: f32,
    /// The rightmost right edge of its box.
    max_x: f32,
    /// Its lowest feet.
    feet: f32,
}

fn crawl(rows: &[&str], dir: Key, ticks: usize) -> Crawl {
    let mut sim = sim_facing(rows, dir);
    // It spawns at the top of its tile and crawls while it falls onto the
    // ground below; where it lands is not what these tests look at.
    sim.run(30);
    let mut c = Crawl {
        min_x: f32::MAX,
        max_x: f32::MIN,
        feet: f32::MIN,
    };
    for _ in 0..ticks {
        sim.run(1);
        assert_eq!(sim.game.enemies.len(), 1, "the worm lives");
        let bb = *sim.game.enemies[0].bb();
        let x = mirror_x(bb.x, bb.w, ROOM_W, dir);
        c.min_x = c.min_x.min(x);
        c.max_x = c.max_x.max(x + bb.w);
        c.feet = c.feet.max(bb.y + bb.h);
    }
    c
}

/// Both directions give the same crawl (to rounding: many small steps).
fn assert_mirrored(right: &Crawl, left: &Crawl) {
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    assert!(
        close(right.min_x, left.min_x)
            && close(right.max_x, left.max_x)
            && close(right.feet, left.feet),
        "right {right:?} vs left {left:?}"
    );
}

/// The worm's crawl on `rows` in both directions, which must mirror each
/// other.
fn crawl_both_ways(rows: &[&str], ticks: usize) -> Crawl {
    let [right, left] = [Key::Right, Key::Left].map(|dir| crawl(rows, dir, ticks));
    assert_mirrored(&right, &left);
    right
}

/// Stays on the ledge from x `left` to `right` (top at y 4) and reaches both
/// ends (to within 1 px).
fn assert_paces(c: &Crawl, left: f32, right: f32) {
    let px = 1.0 / 16.0;
    assert!(c.feet < 4.0, "it stays on the ledge: {c:?}");
    assert!(c.min_x >= left && c.min_x < left + px, "{c:?}");
    assert!(c.max_x <= right && c.max_x > right - px, "{c:?}");
}

/// A worm on a stone ledge crawls to each end and turns there, never
/// falling off (long enough to turn at both ends and come back).
fn a_worm_turns_at_a_ledge() {
    assert_paces(&crawl_both_ways(LEDGE, 1500), 6.0, 13.0);
}

/// Platform edges are ledges too.
fn a_worm_turns_at_a_platform_edge() {
    let rows = with_ledge("#.....-------......#");
    assert_paces(&crawl_both_ways(&rows, 1500), 6.0, 13.0);
}

/// A ledge only one tile wide holds the worm too: it turns back and forth on it.
fn a_worm_stays_on_a_one_tile_ledge() {
    let rows = with_ledge("#.......#..........#");
    assert_paces(&crawl_both_ways(&rows, 600), 8.0, 9.0);
}

/// A worm on the floor turns at a wall.
fn a_worm_turns_at_a_wall() {
    let rows = [
        "####################",
        "#..................#",
        "#....#.w.....#..S..#",
        "####################",
    ];
    let c = crawl_both_ways(&rows, 1600);
    assert!(c.min_x >= 6.0 && c.min_x < 6.0 + 1.0 / 16.0, "{c:?}");
    assert!(c.max_x <= 13.0 && c.max_x > 13.0 - 1.0 / 16.0, "{c:?}");
}

/// A worm with nothing under it still falls: it only turns at ledges while
/// it stands on the ground.
fn a_worm_in_the_air_falls() {
    let rows = [
        "####################",
        "#.......w..........#",
        "#..................#",
        "#..................#",
        "#.................S#",
        "####################",
    ];
    let c = crawl_both_ways(&rows, 120);
    assert!(c.feet > 4.99, "it fell to the floor: {c:?}");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_worm_turns_at_a_ledge,
        a_worm_turns_at_a_platform_edge,
        a_worm_stays_on_a_one_tile_ledge,
        a_worm_turns_at_a_wall,
        a_worm_in_the_air_falls,
    ]
}
