//! Particles from crates, landings, burrowers and dying enemies.

use crate::common::sim_in;
use platosku2::sim::{Key, Sim};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::Room;

fn particle_count(sim: &Sim) -> usize {
    sim.game.particles.list.len()
}

fn a_broken_crate_shatters_into_its_pixels() {
    let mut sim = sim_in(&[
        "##########", //
        "#........#", //
        "#S.......#", //
        "##########", //
    ]);
    sim.run(30);
    // Drop the box at our feet; that alone makes no particles.
    sim.press(Key::Down)
        .tap(Key::Swing)
        .release(Key::Down)
        .run(30);
    assert_eq!(particle_count(&sim), 0);
    sim.tap(Key::Swing);
    sim.run_until(20, |g| !g.particles.list.is_empty())
        .expect("the crate should shatter");
    assert!(particle_count(&sim) > 50, "every pixel of the crate");
}

/// A tall shaft; the player starts `height` tiles above the floor (feet).
fn fall_from(height: f32) -> Sim {
    let mut rows = vec!["#####"];
    rows.extend(std::iter::repeat_n("#...#", 10));
    rows.push("#####");
    let feet_y = 11.0 - height;
    Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, &rows))
            .player_pos(2.0, feet_y - 13.0 / 16.0),
    )
}

/// Runs until the player lands and returns the particles right after.
fn particles_on_landing(sim: &mut Sim) -> usize {
    sim.run(1); // leave the ground first, if standing
    sim.run_until(200, |g| g.player.is_on_ground())
        .expect("should land");
    particle_count(sim)
}

fn a_long_fall_kicks_up_dust() {
    for height in [3.0, 6.0] {
        let mut sim = fall_from(height);
        let dust = particles_on_landing(&mut sim);
        assert!(dust >= 2, "a {height} tile fall makes dust, got {dust}");
    }
    let small = particles_on_landing(&mut fall_from(3.0));
    let big = particles_on_landing(&mut fall_from(6.0));
    assert!(
        big > small,
        "a longer fall makes more dust ({big} vs {small})"
    );
}

fn short_falls_and_jumps_make_no_dust() {
    let mut sim = fall_from(2.0);
    assert_eq!(particles_on_landing(&mut sim), 0, "a 2 tile fall");

    let mut sim = fall_from(0.0);
    sim.run(30);
    sim.press(Key::Jump);
    assert_eq!(particles_on_landing(&mut sim), 0, "a full jump");
}

fn a_digging_burrower_throws_dirt() {
    let mut sim = sim_in(&[
        "##########", //
        "#........#", //
        "#S.....u.#", //
        "##########", //
    ]);
    sim.run_until(300, |g| !g.particles.list.is_empty())
        .expect("a burrower digging should throw up dirt");
}

fn a_dead_enemy_shatters_into_its_pixels() {
    // Bounce on a test dummy until it dies.
    let mut sim = sim_in(&[
        "#######", //
        "#..S..#", //
        "#.....#", //
        "#.....#", //
        "#.....#", //
        "#..d..#", //
        "#######", //
    ]);
    // Count the particles on the tick before it dies, then on the death tick.
    let mut before = 0;
    for _ in 0..600 {
        before = particle_count(&sim);
        sim.run(1);
        if sim.game.enemies.is_empty() {
            break;
        }
    }
    assert!(sim.game.enemies.is_empty(), "the dummy should die");
    assert!(
        particle_count(&sim) >= before + 50,
        "the dummy shatters on the tick it dies"
    );
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_broken_crate_shatters_into_its_pixels,
        a_long_fall_kicks_up_dust,
        short_falls_and_jumps_make_no_dust,
        a_digging_burrower_throws_dirt,
        a_dead_enemy_shatters_into_its_pixels,
    ]
}
