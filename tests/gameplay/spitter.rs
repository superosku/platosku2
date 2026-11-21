//! The ceiling spitter: swells up (the tell) and spits a seed down on a
//! steady beat, aimed at the player within a cone around straight down. The
//! aim is fixed when the swell starts, so moving during it dodges the seed.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::state::enemies::spitter::{
    MAX_AIM_SLOPE, SEED_SPEED, SPIT_EVERY_TICKS, SWELL_TICKS,
};
use platosku2::state::game_state::Game;
use platosku2::state::item::{Item, ItemType};
use platosku2::state::map_like::Room;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const ROOM_W: f32 = 20.0;
/// Standing on the floor at y 7.
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;
/// The spitter's tile is 10 (right way round); it hangs centered in it.
const SPITTER_CENTER_X: f32 = 10.5;

/// A spitter hanging from the ceiling in the middle.
const ROOM: &[&str] = &[
    "####################",
    "#.........p........#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "####################",
];

/// A sim with the player standing on the floor `offset` tiles to the right
/// of the spitter (mirrored for `Key::Left`).
fn sim_at(dir: Key, offset: f32) -> Sim {
    let x = SPITTER_CENTER_X + offset - PLAYER_W / 2.0;
    Sim::from_builder(
        Game::builder()
            .single_room(room_facing(ROOM, dir))
            .player_pos(mirror_x(x, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y)
            .empty_handed(),
    )
}

fn seeds(game: &Game) -> Vec<&Item> {
    game.items
        .iter()
        .filter(|i| i.item_type() == ItemType::Seed)
        .collect()
}

/// The velocity of the first seed to appear, as (vx, vy), with vx turned
/// the same way for both directions (positive: towards the player's side).
fn first_seed_velocity(sim: &mut Sim, dir: Key) -> (f32, f32) {
    sim.run_until(2 * SPIT_EVERY_TICKS, |g| !seeds(g).is_empty())
        .expect("a seed should come");
    let bb = *seeds(&sim.game)[0].bb();
    let side = if dir == Key::Right { 1.0 } else { -1.0 };
    (bb.vx * side, bb.vy)
}

/// A new seed appears every `SPIT_EVERY_TICKS`, each after `SWELL_TICKS`
/// of swelling; seeds vanish when they land.
fn spitter_spits_on_a_steady_beat() {
    // The player stays up out of the way (far to the side, on a ledge-free
    // floor they would be hit): standing far right, seeds land on the floor.
    let mut sim = sim_at(Key::Right, 8.0);
    let mut spits = Vec::new();
    let mut states = Vec::new();
    let mut most = 0;
    let mut tick = 0;
    sim.run_observing(5 * SPIT_EVERY_TICKS, |g| {
        tick += 1;
        states.push(g.enemies[0].debug_state());
        let mouth_y = g.enemies[0].bb().y + g.enemies[0].bb().h + 0.15;
        // A seed is new if it is right at the spitter's mouth.
        if seeds(g)
            .iter()
            .any(|s| (s.bb().center().y - mouth_y).abs() < 0.001)
        {
            spits.push(tick);
        }
        most = most.max(seeds(g).len());
    });
    // They don't pile up: each lands before the next is spat.
    assert!(most <= 2, "{most} seeds at once");
    assert!(spits.len() >= 3, "{spits:?}");
    for w in spits.windows(2) {
        assert_eq!(w[1] - w[0], SPIT_EVERY_TICKS, "{spits:?}");
    }
    for &s in &spits[1..] {
        let swelling = states[..s as usize - 1]
            .iter()
            .rev()
            .take_while(|s| **s == "swelling")
            .count();
        assert_eq!(swelling, SWELL_TICKS as usize, "swelled before the spit");
    }
}

/// It hangs from the ceiling, centered in its tile (the same either way
/// round), whatever height its tile is at.
fn it_hangs_from_the_ceiling() {
    let mut centers = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 6.0);
        sim.run(5);
        let bb = *sim.game.enemies[0].bb();
        assert!((bb.y - 1.0).abs() < 0.001, "{dir:?}: at the ceiling");
        centers.push(mirror_x(bb.center().x, 0.0, ROOM_W, dir));
    }
    assert!((centers[0] - centers[1]).abs() < 0.001, "{centers:?}");
    assert!((centers[0] - SPITTER_CENTER_X).abs() < 0.001, "{centers:?}");

    // In a lower tile of the same column it still goes up to the ceiling.
    let low = Room::from_ascii(0, 0, &["#####", "#...#", "#...#", "#.p.#", "#####"]);
    let mut sim = Sim::from_builder(Game::builder().single_room(low).player_pos(1.2, 2.0));
    sim.run(5);
    assert!((sim.game.enemies[0].bb().y - 1.0).abs() < 0.001);
}

/// A player right under it gets the seed straight down, and is hit by it,
/// on the same tick both ways round.
fn a_seed_goes_straight_down_on_a_player_below() {
    let mut hits = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 0.0);
        let (vx, vy) = first_seed_velocity(&mut sim, dir);
        assert!(vx.abs() < 0.0001, "{dir:?}: vx {vx}");
        assert!((vy - SEED_SPEED).abs() < 0.0001, "{dir:?}: vy {vy}");

        let mut sim = sim_at(dir, 0.0);
        let full = sim.player().health.current;
        let t = sim
            .run_until(3 * SPIT_EVERY_TICKS, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{dir:?}: the seed should hit"));
        assert_eq!(sim.player().health.current, full - 1, "{dir:?}");
        assert!(
            seeds(&sim.game)
                .iter()
                .all(|s| !s.overlaps(&sim.player().bb))
        );
        hits.push(t);
    }
    assert_eq!(hits[0], hits[1], "mirrored");
}

/// A player a little to the side gets the seed angled towards them.
fn a_seed_is_aimed_at_a_player_inside_the_cone() {
    let mut velocities = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 1.0);
        let (vx, vy) = first_seed_velocity(&mut sim, dir);
        let slope = vx / vy;
        assert!(slope > 0.1 && slope < MAX_AIM_SLOPE, "{dir:?}: {slope}");
        velocities.push((vx, vy));
    }
    assert_eq!(velocities[0], velocities[1], "mirrored");
}

/// A player far to the side gets the seed at the edge of the cone, not
/// aimed at them, and it still flies at `SEED_SPEED`.
fn the_aim_stops_at_the_edge_of_the_cone() {
    let mut velocities = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 6.0);
        let (vx, vy) = first_seed_velocity(&mut sim, dir);
        assert!(
            (vx / vy - MAX_AIM_SLOPE).abs() < 0.001,
            "{dir:?}: slope {}",
            vx / vy
        );
        let speed = (vx * vx + vy * vy).sqrt();
        assert!((speed - SEED_SPEED).abs() < 0.0001, "{dir:?}: {speed}");
        velocities.push((vx, vy));
    }
    assert_eq!(velocities[0], velocities[1], "mirrored");
}

/// The aim is fixed when the swell starts: a player who walks off during
/// the swell is missed by a seed that was aimed at where they stood.
fn moving_during_the_swell_dodges_the_seed() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 0.0);
        let full = sim.player().health.current;
        sim.run_until(3 * SPIT_EVERY_TICKS, |g| {
            g.enemies[0].debug_state() == "swelling"
        })
        .expect("it should start to swell");
        // Walk away to the player's right (mirrored by `dir`).
        sim.press(dir)
            .run_until(2 * SPIT_EVERY_TICKS, |g| !seeds(g).is_empty())
            .expect("a seed should come");
        // Its aim is where the player was: straight down.
        let bb = *seeds(&sim.game)[0].bb();
        assert!(bb.vx.abs() < 0.0001, "{dir:?}: vx {}", bb.vx);
        sim.run_until(SPIT_EVERY_TICKS, |g| seeds(g).is_empty())
            .expect("the seed should land");
        assert_eq!(sim.player().health.current, full, "{dir:?}: dodged");
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        spitter_spits_on_a_steady_beat,
        it_hangs_from_the_ceiling,
        a_seed_goes_straight_down_on_a_player_below,
        a_seed_is_aimed_at_a_player_inside_the_cone,
        the_aim_stops_at_the_edge_of_the_cone,
        moving_during_the_swell_dodges_the_seed,
    ]
}
