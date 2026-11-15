//! Combat: contact damage boxes, stomps and the swing.

use platosku2::sim::{Key, Sim};
use platosku2::state::draw::{DrawItem, DrawList};
use platosku2::state::enemies::common::{HIT_FLASH_TICKS, HITSTOP_TICKS};
use platosku2::state::game_state::{Game, SHAKE_TICKS};
use platosku2::state::map_like::Room;
use platosku2::state::player::PLAYER_KNOCKBACK_TICKS;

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

/// A wide room with a slime in the middle, so it can be hit from either side.
const WIDE_SLIME_ROOM: &[&str] = &[
    "##############", //
    "#............#", //
    "#............#", //
    "#......s.....#", //
    "##############", //
];

/// Puts the player one tile to the left or right of the slime, facing it with
/// the box dropped, and swings until the slime is hit. Returns the sim right
/// after the hit tick.
fn swing_at_slime(from_left: bool) -> Sim {
    let mut probe = sim_with_player_at(WIDE_SLIME_ROOM, 1.0, 3.0);
    probe.run(30);
    let slime_x = probe.game.enemies[0].bb().x;
    let x = if from_left {
        slime_x - 1.0
    } else {
        slime_x + SLIME_W + 1.0 - PLAYER_W
    };
    let mut sim = sim_with_player_at(WIDE_SLIME_ROOM, x, 3.0);
    drop_the_box(&mut sim);
    if !from_left {
        sim.tap(Key::Left).run(10); // turn around
    }
    sim.tap(Key::Swing);
    sim.run_until(30, |g| g.enemies[0].feedback().hitstop_ticks > 0)
        .expect("the swing should hit the slime");
    sim
}

fn a_swing_hit_freezes_the_player_and_the_enemy_briefly() {
    for from_left in [true, false] {
        let mut sim = swing_at_slime(from_left);
        let angle = sim.player().get_swing_info().unwrap().angle_rad;
        let slime = *sim.game.enemies[0].bb();
        for t in 1..=HITSTOP_TICKS {
            sim.run(1);
            let frozen_angle = sim.player().get_swing_info().unwrap().angle_rad;
            assert_eq!(frozen_angle, angle, "tick {t}: the swing is frozen");
            let bb = sim.game.enemies[0].bb();
            assert_eq!(
                (bb.x, bb.y),
                (slime.x, slime.y),
                "tick {t}: the slime is frozen"
            );
            // The player stays visible (no immunity blink) while frozen.
            let mut out = DrawList::new();
            sim.player().draw(&mut out);
            assert!(
                matches!(&out.items()[0], DrawItem::Sprite(s) if s.alpha == 1.0),
                "tick {t}: the player is drawn"
            );
        }
        sim.run(1);
        let angle_after = sim.player().get_swing_info().unwrap().angle_rad;
        assert_ne!(angle_after, angle, "the swing goes on after the hitstop");
    }
}

fn a_swing_hit_knocks_the_enemy_away_from_the_player() {
    for from_left in [true, false] {
        let mut sim = swing_at_slime(from_left);
        let x0 = sim.game.enemies[0].bb().x;
        sim.run(30);
        let moved = sim.game.enemies[0].bb().x - x0;
        let away = if from_left { moved } else { -moved };
        assert!(
            (0.3..1.0).contains(&away),
            "from the left: {from_left}: knocked {away} tiles away"
        );
        assert!(
            sim.game.enemies[0].bb().y <= 3.4,
            "it lands on the floor again"
        );
    }
}

fn a_hit_flashes_the_enemy() {
    let mut sim = swing_at_slime(true);
    assert_eq!(sim.game.enemies[0].feedback().flash_ticks, HIT_FLASH_TICKS);
    sim.run(HIT_FLASH_TICKS - 1);
    assert_eq!(
        sim.game.enemies[0].feedback().flash_ticks,
        1,
        "last flash tick"
    );
    sim.run(1);
    assert_eq!(sim.game.enemies[0].feedback().flash_ticks, 0);
}

fn a_jump_pressed_during_the_hitstop_is_not_lost() {
    let mut sim = swing_at_slime(true);
    let y = sim.player().bb.y;
    sim.tap(Key::Jump); // during the hitstop
    assert_eq!(sim.player().bb.y, y, "still frozen");
    sim.run(HITSTOP_TICKS + 10);
    assert!(
        sim.player().bb.y < y - 0.3,
        "the jump happens after the hitstop"
    );
}

fn a_killed_enemy_flashes_and_then_disappears() {
    // Bounce on a slime until it dies (2 health).
    let mut sim = crate::common::sim_in(&[
        "#######", //
        "#..S..#", //
        "#.....#", //
        "#.....#", //
        "#.....#", //
        "#..s..#", //
        "#######", //
    ]);
    sim.run_until(600, |g| g.enemies[0].get_health().current == 0)
        .expect("the slime should die");
    assert_eq!(sim.game.enemies.len(), 1, "still shown, flashing");
    sim.run(HIT_FLASH_TICKS - 1);
    assert_eq!(sim.game.enemies.len(), 1, "last tick of the flash");
    sim.run(1);
    assert!(sim.game.enemies.is_empty(), "gone after the flash");
}

/// Places the player overlapping the slime by 5 px from the left or right
/// (enough to hurt), holding `hold` if given, and runs until the player is
/// hurt. Returns the sim right after the hurt tick.
fn get_hurt_by_slime(from_left: bool, hold: Option<Key>) -> Sim {
    let slime_left = slime_left();
    let x = if from_left {
        slime_left - PLAYER_W + 5.0 * PX
    } else {
        slime_left + SLIME_W - 5.0 * PX
    };
    let mut sim = sim_with_player_at(SLIME_ROOM, x, 3.0);
    if let Some(key) = hold {
        sim.press(key);
    }
    sim.run_until(30, |g| g.player.ticks_since_hurt == Some(0))
        .expect("the slime should hurt the player");
    sim
}

fn getting_hurt_knocks_the_player_away_from_the_enemy() {
    for from_left in [true, false] {
        let mut sim = get_hurt_by_slime(from_left, None);
        let x0 = sim.player().bb.x;
        sim.run(PLAYER_KNOCKBACK_TICKS + 10);
        let moved = sim.player().bb.x - x0;
        let away = if from_left { -moved } else { moved };
        assert!(
            (0.4..1.5).contains(&away),
            "from the left: {from_left}: knocked {away} tiles away"
        );
    }
}

fn holding_towards_the_enemy_does_not_cancel_the_knockback() {
    for (from_left, towards) in [(true, Key::Right), (false, Key::Left)] {
        let mut sim = get_hurt_by_slime(from_left, Some(towards));
        let x0 = sim.player().bb.x;
        sim.run(PLAYER_KNOCKBACK_TICKS);
        let moved = sim.player().bb.x - x0;
        let away = if from_left { -moved } else { moved };
        assert!(
            away > 0.4,
            "from the left: {from_left}: knocked {away} tiles away"
        );
        // Control comes back after the knockback: walking towards the slime again.
        let x1 = sim.player().bb.x;
        sim.run(10);
        let back = sim.player().bb.x - x1;
        let towards_slime = if from_left { back } else { -back };
        assert!(
            towards_slime > 0.1,
            "from the left: {from_left}: walks back {towards_slime}"
        );
    }
}

fn getting_hurt_shakes_the_screen_and_pops_the_heart() {
    let mut sim = get_hurt_by_slime(true, None);
    assert_eq!(sim.player().ticks_since_hurt, Some(0), "the heart pops now");
    assert_ne!(sim.game.camera_shake(), (0.0, 0.0), "the screen shakes");
    sim.run(SHAKE_TICKS - 1);
    assert_ne!(
        sim.game.camera_shake(),
        (0.0, 0.0),
        "last tick of the shake"
    );
    sim.run(1);
    assert_eq!(sim.game.camera_shake(), (0.0, 0.0), "the shake is over");
}

fn no_shake_before_getting_hurt() {
    let mut sim = sim_with_player_at(SLIME_ROOM, 1.0, 3.0);
    sim.run(60);
    assert_eq!(sim.player().ticks_since_hurt, None);
    assert_eq!(sim.game.camera_shake(), (0.0, 0.0));
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        touching_an_enemy_by_up_to_3_pixels_does_not_hurt,
        overlapping_an_enemy_by_4_pixels_hurts,
        landing_on_the_edge_of_an_enemy_is_a_stomp,
        a_swing_lasts_12_ticks,
        a_swing_hit_freezes_the_player_and_the_enemy_briefly,
        a_swing_hit_knocks_the_enemy_away_from_the_player,
        a_hit_flashes_the_enemy,
        a_jump_pressed_during_the_hitstop_is_not_lost,
        a_killed_enemy_flashes_and_then_disappears,
        getting_hurt_knocks_the_player_away_from_the_enemy,
        holding_towards_the_enemy_does_not_cancel_the_knockback,
        getting_hurt_shakes_the_screen_and_pops_the_heart,
        no_shake_before_getting_hurt,
    ]
}
