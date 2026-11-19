//! Shared helpers for the gameplay tests.
#![allow(dead_code)] // Not every helper is used.

use platosku2::sim::{Key, Sim};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::Room;

/// A simulation of a single room drawn as ASCII art (see `Room::from_ascii`),
/// The player starts at the `S` tile.
pub fn sim_in(rows: &[&str]) -> Sim {
    sim_in_seeded(rows, 0)
}

pub fn sim_in_seeded(rows: &[&str], seed: u64) -> Sim {
    let room = Room::from_ascii(0, 0, rows);
    Sim::from_builder(Game::builder().seed(seed).single_room(room))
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

/// For symmetry tests (run a scene facing right and mirrored facing left,
/// and assert the same result): ASCII rows (see `Room::from_ascii`) as they
/// are for `Key::Right`, mirrored left to right for `Key::Left`, side doors
/// turned around. Mirror x positions with [`mirror_x`].
pub fn rows_facing(rows: &[&str], dir: Key) -> Vec<String> {
    rows.iter()
        .map(|row| match dir {
            Key::Left => row
                .chars()
                .rev()
                .map(|c| match c {
                    '<' => '>',
                    '>' => '<',
                    c => c,
                })
                .collect(),
            _ => row.to_string(),
        })
        .collect()
}

/// A room from [`rows_facing`].
pub fn room_facing(rows: &[&str], dir: Key) -> Room {
    let rows = rows_facing(rows, dir);
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    Room::from_ascii(0, 0, &rows)
}

/// The left edge of a box of width `w` at `x` in a room `room_w` tiles wide,
/// mirrored (as [`rows_facing`] mirrors the room) for `Key::Left`.
pub fn mirror_x(x: f32, w: f32, room_w: f32, dir: Key) -> f32 {
    match dir {
        Key::Left => room_w - x - w,
        _ => x,
    }
}
