//! The snake: balls gliding through the air on the tile grid. Swings and
//! thrown items hurt the ball they reach; landing on it hurts the player.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::enemies::snake::{BALL_HEALTH, LENGTH};
use platosku2::state::game_state::Game;
use platosku2::state::item::ItemType;
use platosku2::state::map_like::Room;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const ROOM_W: f32 = 14.0;

/// A one-tile-high tunnel: the snake can only come left, towards the player.
const TUNNEL: &[&str] = &[
    "##############",
    "##############",
    "#...........n#",
    "##############",
];

fn tunnel_sim(dir: Key, carry: Option<ItemType>) -> Sim {
    let builder = Game::builder()
        .single_room(room_facing(TUNNEL, dir))
        .player_pos(
            mirror_x(2.0, PLAYER_W, ROOM_W, dir),
            3.0 - PLAYER_H - 0.0001,
        );
    let builder = match carry {
        Some(item) => builder.carried_item(item),
        None => builder.empty_handed(),
    };
    let mut sim = Sim::from_builder(builder);
    // Face the snake.
    sim.tap(dir);
    sim
}

/// How far the snake's head is from the player, sideways.
fn gap(game: &Game) -> f32 {
    (game.enemies[0].bb().center().x - game.player.bb.get_center().x).abs()
}

fn snake_health(game: &Game) -> u32 {
    game.enemies.iter().map(|e| e.get_health().current).sum()
}

/// A position in whole pixels: the mirrored runs differ in the last float digit.
fn pixel(x: f32) -> i32 {
    (x / PX).round() as i32
}

const FULL: u32 = LENGTH as u32 * BALL_HEALTH;

/// Waits for the head to come within `gap` tiles and taps `key`; returns
/// what happened over the next 10 ticks: the snake's health and the
/// damaged balls' boxes (x in pixels, mirrored back for a left-facing run).
fn hit_when_close(dir: Key, carry: Option<ItemType>, close: f32) -> (u32, Vec<i32>, Sim) {
    let mut sim = tunnel_sim(dir, carry);
    sim.run_until(600, |g| gap(g) < close)
        .expect("the snake comes");
    sim.tap(Key::Swing).run(10);
    let bars = sim.game.enemies[0]
        .health_bars()
        .iter()
        .map(|(bb, _)| pixel(mirror_x(bb.x, bb.w, ROOM_W, dir)))
        .collect();
    (snake_health(&sim.game), bars, sim)
}

/// A swing hits the head only (the nearest ball), and only the hit ball
/// shows a health bar. The same both ways.
fn a_swing_hurts_only_the_nearest_ball() {
    let (health, bars, sim) = hit_when_close(Key::Right, None, 1.5);
    assert_eq!(health, FULL - 1);
    assert_eq!(bars.len(), 1, "{bars:?}");
    let head = pixel(sim.game.enemies[0].bb().x);
    assert_eq!(bars[0], head);
    assert!(sim.sounds().contains(&Sound::EnemyHit));
    assert_eq!(hit_when_close(Key::Left, None, 1.5).0, health);
    assert_eq!(hit_when_close(Key::Left, None, 1.5).1, bars);
}

/// A thrown stone hurts the ball it reaches. The same both ways.
fn a_thrown_stone_hurts_a_ball() {
    let (health, bars, _) = hit_when_close(Key::Right, Some(ItemType::SmallStone), 3.0);
    assert_eq!(health, FULL - 1);
    assert_eq!(bars.len(), 1);
    let (left_health, left_bars, _) = hit_when_close(Key::Left, Some(ItemType::SmallStone), 3.0);
    assert_eq!((left_health, left_bars), (health, bars));
}

/// `BALL_HEALTH` swings break the head: the next ball becomes the head, and
/// the snake stays one (no split). The snake moves on faster than the player
/// swings, so it takes backing away while swinging (the swing reaches behind
/// too), as fast as swings come.
fn breaking_the_head_leaves_a_shorter_snake() {
    let mut sim = tunnel_sim(Key::Right, None);
    sim.run_until(600, |g| gap(g) < 1.5)
        .expect("the snake comes");
    sim.tap(Key::Swing).run(14);
    sim.press(Key::Left);
    for _ in 1..BALL_HEALTH {
        sim.tap(Key::Swing).run(14);
    }
    sim.release_all().run(10);
    assert_eq!(sim.game.enemies.len(), 1);
    assert_eq!(snake_health(&sim.game), FULL - BALL_HEALTH);
    assert_eq!(sim.game.enemies[0].parts().len(), LENGTH - 1);
}

/// The snake below, the player falling onto it.
const OPEN: &[&str] = &[
    "##############",
    "#............#",
    "#............#",
    "#............#",
    "#.....n......#",
    "##############",
];

/// Landing on it hurts the player (no stomp), and the snake isn't hurt.
fn landing_on_the_snake_hurts_the_player() {
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, OPEN))
            .empty_handed()
            .player_pos(6.0 + (1.0 - PLAYER_W) / 2.0, 2.0),
    );
    let health = sim.player().health.current;
    sim.run_until(60, |g| g.player.health.current < health)
        .expect("hurt");
    assert_eq!(snake_health(&sim.game), FULL);
    assert!(!sim.sounds().contains(&Sound::Clink), "stomped");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_swing_hurts_only_the_nearest_ball,
        a_thrown_stone_hurts_a_ball,
        breaking_the_head_leaves_a_shorter_snake,
        landing_on_the_snake_hurts_the_player,
    ]
}
