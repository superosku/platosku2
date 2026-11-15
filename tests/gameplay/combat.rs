//! Combat: contact damage boxes, stomps and the swing.

use platosku2::sim::{Key, Sim};
use platosku2::state::game_state::Game;
use platosku2::state::map_like::Room;

const PX: f32 = 1.0 / 16.0;

/// A slime on the floor at tile x = 4. Slimes stand still for their first 100
/// ticks, so the player can be placed precisely next to it.
const SLIME_ROOM: &[&str] = &[
    "##########", //
    "#........#", //
    "#........#", //
    "#...s....#", //
    "##########", //
];
const SLIME_W: f32 = 10.0 * PX;
const PLAYER_W: f32 = 9.0 * PX;

/// Where the slime's left edge settles (it slides a little on its first tick).
fn slime_left() -> f32 {
    let mut probe = sim_with_player_at(SLIME_ROOM, 1.0, 3.0);
    probe.run(30);
    probe.game.enemies[0].bb().x
}

fn sim_with_player_at(rows: &[&str], x: f32, y: f32) -> Sim {
    Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, rows))
            .player_pos(x, y)
            .random_items(false),
    )
}

/// Stands the player on the floor overlapping the slime by `px` pixels from
/// the left or the right, and returns the health lost in 30 ticks.
fn health_lost_touching_slime(px: f32, from_left: bool) -> u32 {
    let slime_left = slime_left();
    let x = if from_left {
        slime_left - PLAYER_W + px * PX
    } else {
        slime_left + SLIME_W - px * PX
    };
    let mut sim = sim_with_player_at(SLIME_ROOM, x, 3.0);
    let full = sim.player().health.current;
    sim.run(30);
    full - sim.player().health.current
}

fn touching_an_enemy_by_up_to_3_pixels_does_not_hurt() {
    for from_left in [true, false] {
        for px in [1.0, 2.0, 3.0] {
            assert_eq!(
                health_lost_touching_slime(px, from_left),
                0,
                "{px} px overlap (from the left: {from_left}) should not hurt"
            );
        }
    }
}

fn overlapping_an_enemy_by_4_pixels_hurts() {
    for from_left in [true, false] {
        assert_eq!(
            health_lost_touching_slime(4.0, from_left),
            1,
            "4 px overlap (from the left: {from_left}) should hurt"
        );
    }
}

fn landing_on_the_edge_of_an_enemy_is_a_stomp() {
    // Only one pixel of the player is over the slime, from either side.
    for from_left in [true, false] {
        let x = if from_left {
            slime_left() - PLAYER_W + PX
        } else {
            slime_left() + SLIME_W - PX
        };
        let mut sim = sim_with_player_at(SLIME_ROOM, x, 1.0);
        let full = sim.player().health.current;
        sim.run_until(60, |g| {
            let slime = &g.enemies[0];
            slime.get_health().current < slime.get_health().max
        })
        .unwrap_or_else(|| panic!("from the left: {from_left}: the slime should be stomped"));
        assert_eq!(
            sim.player().health.current,
            full,
            "from the left: {from_left}: a stomp doesn't hurt"
        );
    }
}

/// Drops the box the player starts with, so the next swing press swings.
fn drop_the_box(sim: &mut Sim) {
    sim.run(30);
    sim.press(Key::Down)
        .tap(Key::Swing)
        .release(Key::Down)
        .run(30);
    assert!(sim.player().item().is_none());
}

fn a_swing_lasts_12_ticks() {
    let mut sim = sim_with_player_at(SLIME_ROOM, 1.0, 3.0);
    drop_the_box(&mut sim);
    sim.tap(Key::Swing);
    let mut ticks = 1; // the tap tick
    assert!(sim.player().get_swing_info().is_some());
    while sim.player().get_swing_info().is_some() {
        sim.run(1);
        ticks += 1;
        assert!(ticks < 100, "the swing never ends");
    }
    // `ticks` counts the first tick without a swing too.
    assert_eq!(ticks - 1, 12, "swing length in ticks");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        touching_an_enemy_by_up_to_3_pixels_does_not_hurt,
        overlapping_an_enemy_by_4_pixels_hurts,
        landing_on_the_edge_of_an_enemy_is_a_stomp,
        a_swing_lasts_12_ticks,
    ]
}
