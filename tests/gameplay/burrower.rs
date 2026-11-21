//! The burrower: digs (dirt flies), comes up a few tiles from the player,
//! spits, wiggles and goes back down.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::state::enemies::burrower::{
    COMING_UP_TICKS, DIGGING_TICKS, MIN_MOVE, SURFACE_MAX_DX, SURFACE_MIN_DX,
};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::{BaseTile, MapLike};

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const ROOM_W: f32 = 20.0;
/// Standing on the floor at y 7.
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;

/// A burrower at x 16 on a long floor.
const ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#...............u..#",
    "####################",
];

fn sim_facing(dir: Key, x: f32, seed: u64) -> Sim {
    Sim::from_builder(
        Game::builder()
            .seed(seed)
            .single_room(room_facing(ROOM, dir))
            .player_pos(mirror_x(x, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y)
            .empty_handed(),
    )
}

fn state(game: &Game) -> &'static str {
    game.enemies[0].debug_state()
}

/// Runs until the burrower starts coming up the next time and returns how
/// far (sideways) its center is from the player's and from where it went
/// down.
fn next_surfacing(sim: &mut Sim) -> (f32, f32) {
    sim.run_until(1000, |g| state(g) == "going_down")
        .expect("it should go down");
    let went_down = sim.game.enemies[0].bb().center().x;
    sim.run_until(1000, |g| state(g) == "coming_up")
        .expect("it should come up again");
    let b = sim.game.enemies[0].bb().center().x;
    (
        (b - sim.player().bb.get_center().x).abs(),
        (b - went_down).abs(),
    )
}

/// After its first time up (at its own spot), it comes up between
/// `SURFACE_MIN_DX` and `SURFACE_MAX_DX` from a player out in the open, never
/// within `MIN_MOVE` of where it went down; both ways and for several seeds
/// (the spot is random).
fn burrower_comes_up_near_the_player() {
    for dir in [Key::Right, Key::Left] {
        for seed in 0..6 {
            let mut sim = sim_facing(dir, 9.0, seed);
            sim.run_until(400, |g| state(g) == "coming_up")
                .expect("comes up at its own spot first");
            let first =
                (sim.game.enemies[0].bb().center().x - sim.player().bb.get_center().x).abs();
            assert!(first > 6.0, "{dir:?} seed {seed}: first up at its spot");
            for _ in 0..4 {
                let (dx, moved) = next_surfacing(&mut sim);
                assert!(
                    (SURFACE_MIN_DX..=SURFACE_MAX_DX + 0.5).contains(&dx),
                    "{dir:?} seed {seed}: came up {dx} tiles from the player"
                );
                assert!(
                    moved >= MIN_MOVE - 0.5,
                    "{dir:?} seed {seed}: moved {moved}"
                );
            }
        }
    }
}

/// Against a wall, the spots near the player are close together: it still
/// never comes up where it went down, so it comes up a little further away
/// some of the time.
fn burrower_never_comes_up_where_it_went_down() {
    for dir in [Key::Right, Key::Left] {
        for seed in 0..6 {
            let mut sim = sim_facing(dir, 3.0, seed);
            for _ in 0..4 {
                let (dx, moved) = next_surfacing(&mut sim);
                assert!(
                    moved >= MIN_MOVE - 0.5,
                    "{dir:?} seed {seed}: moved {moved}"
                );
                assert!(
                    (SURFACE_MIN_DX..=SURFACE_MAX_DX + MIN_MOVE + 1.0).contains(&dx),
                    "{dir:?} seed {seed}: came up {dx} tiles from the player"
                );
            }
        }
    }
}

/// A player who moves to the other side of the room gets the burrower
/// coming up near them there.
fn burrower_follows_the_player_around_the_room() {
    let mut sim = sim_facing(Key::Right, 3.0, 0);
    next_surfacing(&mut sim);
    // Walk over to the right side while it is up and spitting.
    sim.press(Key::Right).run(200).release(Key::Right);
    assert!(
        sim.player().bb.x > 14.0,
        "walked across: {}",
        sim.player().bb.x
    );
    let (dx, _) = next_surfacing(&mut sim);
    assert!(
        (SURFACE_MIN_DX..=SURFACE_MAX_DX + 0.5).contains(&dx),
        "came up {dx} tiles from the player"
    );
}

/// Every time it comes up, it has dug (dirt flying, the tell) for
/// `DIGGING_TICKS` (the first time longer) just before, and coming up takes
/// `COMING_UP_TICKS`.
fn burrower_digs_before_it_comes_up() {
    let mut sim = sim_facing(Key::Right, 3.0, 1);
    let mut states = Vec::new();
    sim.run_observing(1500, |g| states.push(state(g)));
    let mut comings = 0;
    for i in 1..states.len() {
        if states[i] == "coming_up" && states[i - 1] != "coming_up" {
            comings += 1;
            let dug = states[..i]
                .iter()
                .rev()
                .take_while(|s| **s == "digging")
                .count();
            assert!(dug >= DIGGING_TICKS as usize - 1, "dug {dug} ticks");
            let up = states[i..]
                .iter()
                .take_while(|s| **s == "coming_up")
                .count();
            assert_eq!(up, COMING_UP_TICKS as usize, "came up in {up} ticks");
        }
    }
    assert!(comings >= 3, "came up {comings} times");
}

/// A wooden floor (x 4-7) and a low ceiling (x 8-11, one free tile above
/// the burrower) right next to the player, who stands at x 9 under the
/// ceiling.
const WOOD_AND_CEILING_ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#.......####.......#",
    "#..................#",
    "#...............u..#",
    "####WWWW############",
];

/// It only comes up through stone, and not under a low ceiling: here, near
/// the player, only right of the ceiling. Both ways, several seeds.
fn burrower_comes_up_only_through_stone_with_room_above() {
    for dir in [Key::Right, Key::Left] {
        for seed in 0..6 {
            let mut sim = Sim::from_builder(
                Game::builder()
                    .seed(seed)
                    .single_room(room_facing(WOOD_AND_CEILING_ROOM, dir))
                    .player_pos(mirror_x(9.2, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y)
                    .empty_handed(),
            );
            for _ in 0..4 {
                next_surfacing(&mut sim);
                let c = sim.game.enemies[0].bb().center();
                // Back in the unmirrored room's columns.
                let x = mirror_x(c.x, 0.0, ROOM_W, dir).floor() as i32;
                assert!(
                    !(4..=11).contains(&x),
                    "{dir:?} seed {seed}: came up at x {x} (wood or low ceiling)"
                );
                let (tx, ty) = (c.x.floor() as i32, c.y.floor() as i32);
                assert_eq!(
                    sim.game.map.get_at(tx, ty + 1).0,
                    BaseTile::Stone,
                    "{dir:?} seed {seed}"
                );
            }
        }
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        burrower_comes_up_near_the_player,
        burrower_never_comes_up_where_it_went_down,
        burrower_follows_the_player_around_the_room,
        burrower_digs_before_it_comes_up,
        burrower_comes_up_only_through_stone_with_room_above,
    ]
}
