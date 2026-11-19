//! Shared helpers for the gameplay tests.
#![allow(dead_code)] // Not every helper is used.

use platosku2::sim::{Key, Sim};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::Room;

/// A simulation of a single room drawn as ASCII art (see `Room::from_ascii`),
/// with no random items. The player starts at the `S` tile.
pub fn sim_in(rows: &[&str]) -> Sim {
    sim_in_seeded(rows, 0)
}

pub fn sim_in_seeded(rows: &[&str], seed: u64) -> Sim {
    let room = Room::from_ascii(0, 0, rows);
    Sim::from_builder(
        Game::builder()
            .seed(seed)
            .single_room(room)
            .random_items(false),
    )
}

/// The player's feet (bottom of the bounding box).
pub fn feet(sim: &Sim) -> f32 {
    sim.player().bb.y + sim.player().bb.h
}

/// Drops the carried item (Down + swing), which lands a few pixels ahead of
/// where it was held (in front of the player), and then steps forward until
/// its middle is no longer ahead of the player's middle (e.g. to break a
/// crate and catch its coins, which fly forward).
pub fn drop_and_step_onto_it(sim: &mut Sim) {
    sim.press(Key::Down)
        .tap(Key::Swing)
        .release(Key::Down)
        .run(30);
    let item = sim
        .game
        .items
        .last()
        .expect("the dropped item")
        .bb()
        .center()
        .x;
    let ahead = |sim: &Sim| item - sim.player().bb.get_center().x;
    // Only forward taps, so the player keeps facing the same way.
    let key = if ahead(sim) > 0.0 {
        Key::Right
    } else {
        Key::Left
    };
    let sign = if key == Key::Right { 1.0 } else { -1.0 };
    for _ in 0..50 {
        if ahead(sim) * sign <= 0.0 {
            return;
        }
        sim.tap(key).run(10);
    }
    panic!("could not step onto the dropped item");
}
