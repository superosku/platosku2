//! The mimic: looks like a crate and twitches now and then; wakes when the
//! player comes close (or hits it), hops after them, and spills coins.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::state::enemies::mimic::{COINS, TWITCH_EVERY_TICKS, TWITCH_TICKS, WAKE_RANGE_X};
use platosku2::state::game_state::Game;
use platosku2::state::item::ItemType;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const ROOM_W: f32 = 20.0;
/// Standing on the floor at y 7.
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;

/// A mimic at x 12 and a real crate at x 15.
const ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#...........m..x...#",
    "####################",
];

fn sim_at(dir: Key, x: f32, carry: Option<ItemType>) -> Sim {
    let builder = Game::builder()
        .single_room(room_facing(ROOM, dir))
        .player_pos(mirror_x(x, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y);
    let builder = match carry {
        Some(item) => builder.carried_item(item),
        None => builder.empty_handed(),
    };
    Sim::from_builder(builder)
}

fn state(game: &Game) -> &'static str {
    game.enemies.first().map_or("dead", |e| e.debug_state())
}

fn gap(game: &Game) -> f32 {
    (game.enemies[0].bb().center().x - game.player.bb.get_center().x).abs()
}

fn coins(game: &Game) -> usize {
    game.items
        .iter()
        .filter(|i| i.item_type() == ItemType::Coin)
        .count()
}

/// Left alone, it sits still and twitches for `TWITCH_TICKS` every
/// `TWITCH_EVERY_TICKS`.
fn a_disguised_mimic_twitches_now_and_then() {
    let mut sim = sim_at(Key::Right, 2.0, None);
    sim.run(20);
    let x = sim.game.enemies[0].bb().x;
    let mut states = Vec::new();
    sim.run_observing(3 * TWITCH_EVERY_TICKS, |g| {
        assert_eq!(g.enemies[0].bb().x, x, "it moved");
        states.push(state(g));
    });
    assert!(
        states
            .iter()
            .all(|s| *s == "disguised" || *s == "twitching")
    );
    let twitch_starts: Vec<usize> = (1..states.len())
        .filter(|&i| states[i] == "twitching" && states[i - 1] != "twitching")
        .collect();
    assert!(twitch_starts.len() >= 2, "{twitch_starts:?}");
    for w in twitch_starts.windows(2) {
        assert_eq!(w[1] - w[0], TWITCH_EVERY_TICKS as usize);
    }
    let twitching = states.iter().filter(|s| **s == "twitching").count();
    assert!(twitching >= 2 * TWITCH_TICKS as usize, "{twitching}");
}

/// Walking up to it wakes it at `WAKE_RANGE_X` (both ways the same); it
/// then hops after the player and bites.
fn a_mimic_wakes_when_the_player_comes_close() {
    let mut gaps = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 6.0, None);
        let full = sim.player().health.current;
        sim.press(dir);
        sim.run_until(200, |g| state(g) == "opening")
            .unwrap_or_else(|| panic!("{dir:?}: should wake"));
        sim.release(dir);
        let g = gap(&sim.game);
        assert!(
            g <= WAKE_RANGE_X && g > WAKE_RANGE_X - 0.1,
            "{dir:?}: woke at {g}"
        );
        gaps.push(g);
        sim.run_until(200, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{dir:?}: should bite"));
    }
    // The ASCII spawn is at the tile's top-left, so not exactly mirrored.
    assert!((gaps[0] - gaps[1]).abs() < 0.1, "{gaps:?}");
}

/// Hit from afar (a thrown crate), it wakes too.
fn hitting_a_mimic_wakes_it() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 8.0, Some(ItemType::SmallStone));
        sim.tap(dir).run(1).tap(Key::Swing);
        sim.run_until(60, |g| g.enemies[0].get_health().current < 3)
            .unwrap_or_else(|| panic!("{dir:?}: the stone should hit it"));
        sim.run(15);
        assert_ne!(state(&sim.game), "disguised", "{dir:?}");
        assert_ne!(state(&sim.game), "twitching", "{dir:?}");
    }
}

/// Killed, it spills `COINS` coins.
fn a_dead_mimic_spills_coins() {
    let mut sim = sim_at(Key::Right, 6.0, None);
    sim.press(Key::Right);
    sim.run_until(200, |g| state(g) == "opening").unwrap();
    sim.release(Key::Right);
    for _ in 0..40 {
        if sim.game.enemies.is_empty() {
            break;
        }
        // Face it and swing.
        let key = if sim.game.enemies[0].bb().center().x < sim.player().bb.get_center().x {
            Key::Left
        } else {
            Key::Right
        };
        sim.tap(key).tap(Key::Swing).run(14);
    }
    assert!(sim.game.enemies.is_empty(), "it should die");
    assert_eq!(coins(&sim.game), COINS as usize);
}

/// A mimic on the floor below a ledge one tile high (x 13 and on).
const LEDGE_ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#........m...#######",
    "####################",
];

/// x of the ledge's face (right way round).
const LEDGE_FACE_X: f32 = 13.0;

/// A player standing one tile higher than the mimic is reached: the player
/// wakes it from the floor, climbs onto the ledge and walks a few tiles in,
/// and the mimic hops up after them and bites, on the same tick both ways
/// round.
fn a_mimic_hops_up_one_tile_to_reach_the_player() {
    let mut ticks = Vec::new();
    for dir in [Key::Right, Key::Left] {
        // How far onto the ledge the player's center is (negative: before it).
        let depth = |g: &Game| {
            let x = g.player.bb.get_center().x;
            if dir == Key::Right {
                x - LEDGE_FACE_X
            } else {
                (ROOM_W - LEDGE_FACE_X) - x
            }
        };
        let x = 10.8 - PLAYER_W / 2.0;
        let mut sim = Sim::from_builder(
            Game::builder()
                .single_room(room_facing(LEDGE_ROOM, dir))
                .player_pos(mirror_x(x, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y)
                .empty_handed(),
        );
        sim.press(dir);
        sim.run_until(120, |g| depth(g) > -0.9)
            .unwrap_or_else(|| panic!("{dir:?}: should reach the ledge"));
        sim.press(Key::Jump);
        sim.run_until(120, |g| depth(g) > 0.3 && g.player.is_on_ground())
            .unwrap_or_else(|| panic!("{dir:?}: should climb onto the ledge"));
        sim.release(Key::Jump);
        sim.run_until(120, |g| depth(g) > 3.0)
            .unwrap_or_else(|| panic!("{dir:?}: should walk in"));
        sim.release_all();
        assert_ne!(
            state(&sim.game),
            "disguised",
            "{dir:?}: woken from the floor"
        );
        let full = sim.player().health.current;
        let t = sim
            .run_until(400, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{dir:?}: the mimic should reach the player"));
        ticks.push(t);
    }
    assert_eq!(ticks[0], ticks[1], "mirrored");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_disguised_mimic_twitches_now_and_then,
        a_mimic_wakes_when_the_player_comes_close,
        hitting_a_mimic_wakes_it,
        a_dead_mimic_spills_coins,
        a_mimic_hops_up_one_tile_to_reach_the_player,
    ]
}
