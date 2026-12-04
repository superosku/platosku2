//! The slime: sits still, crouches (the tell) and makes a small hop, always
//! the same, towards the player; a hop into the player hurts and bounces
//! back.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::draw::{DrawItem, DrawList};
use platosku2::state::enemies::common::HITSTOP_TICKS;
use platosku2::state::enemies::slime::{
    ATTACK_RANGE_X, CROUCH_TICKS, FIRST_IDLE_TICKS, HEALTH, HOP_DISTANCE, IDLE_TICKS, STEP_DISTANCE,
};
use platosku2::state::game_state::{Game, GameBuilder};
use platosku2::state::item::ItemType;
use platosku2::state::map_like::Room;
use platosku2::state::player::SWING_TICKS;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const SLIME_W: f32 = 10.0 * PX;
const ROOM_W: f32 = 20.0;
/// Standing on the floor at y 7.
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;

/// A slime at x 12 on a long floor.
const ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#...........s......#",
    "####################",
];

/// The player at `x` (mirrored for `Key::Left`) in `ROOM` (mirrored too).
fn sim_facing(dir: Key, x: f32) -> Sim {
    Sim::from_builder(
        Game::builder()
            .single_room(room_facing(ROOM, dir))
            .player_pos(mirror_x(x, PLAYER_W, ROOM_W, dir), ON_FLOOR_Y)
            .empty_handed(),
    )
}

/// The player `gap` tiles from the slime, on its left (mirrored: right),
/// measured from where the slime is.
fn sim_beside(dir: Key, gap: f32) -> Sim {
    Sim::from_builder(beside(dir, gap).empty_handed())
}

fn beside(dir: Key, gap: f32) -> GameBuilder {
    let slime = *sim_facing(dir, 2.0).game.enemies[0].bb();
    let x = if dir == Key::Right {
        slime.x - gap - PLAYER_W
    } else {
        slime.x + slime.w + gap
    };
    Game::builder()
        .single_room(room_facing(ROOM, dir))
        .player_pos(x, ON_FLOOR_Y)
}

/// A slime at x 12 and a pillar at x 9 to stand on.
const PILLAR_ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#........#.........#",
    "#........#..s......#",
    "####################",
];

/// The slime's left edge, mirrored back for `Key::Left`.
fn slime_x(sim: &Sim, dir: Key) -> f32 {
    mirror_x(sim.game.enemies[0].bb().x, SLIME_W, ROOM_W, dir)
}

/// With the player within `ATTACK_RANGE_X` to its left (or, mirrored,
/// right), but more than a hop away, the slime hops at them:
/// `HOP_DISTANCE`, about 5 px high, the same both ways.
fn slime_hops_towards_the_player() {
    let mut hops = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_beside(dir, 2.6);
        // Settled on the floor, about to hop.
        sim.run_until(400, |g| g.enemies[0].debug_state() == "crouching")
            .unwrap_or_else(|| panic!("{dir:?}: never crouched"));
        let start = slime_x(&sim, dir);
        let ground = sim.game.enemies[0].bb().y;
        sim.run_until(400, |g| g.enemies[0].debug_state() == "hopping")
            .unwrap_or_else(|| panic!("{dir:?}: never hopped"));
        let mut top = ground;
        for _ in 0..200 {
            sim.run(1);

            top = top.min(sim.game.enemies[0].bb().y);
            if sim.game.enemies[0].debug_state() == "idle" {
                break;
            }
        }
        assert_eq!(sim.game.enemies[0].debug_state(), "idle", "{dir:?}: landed");
        let hop = start - slime_x(&sim, dir);
        assert!(
            (hop - HOP_DISTANCE).abs() < 0.1,
            "{dir:?}: hopped {hop} tiles"
        );
        let height_px = (ground - top) * 16.0;
        assert!(
            (4.0..=6.0).contains(&height_px),
            "{dir:?}: {height_px} px high"
        );
        hops.push((hop, height_px));
    }
    assert!((hops[0].0 - hops[1].0).abs() < 1e-4, "mirrored: {hops:?}");
    assert!((hops[0].1 - hops[1].1).abs() < 1e-4, "mirrored: {hops:?}");
}

/// It hops towards the player wherever they are: with the player behind
/// it, it turns around.
fn slime_follows_a_player_who_goes_past_it() {
    for dir in [Key::Right, Key::Left] {
        // The player on the slime's right (mirrored: left), within range.
        let mut sim = sim_facing(dir, 15.0);
        sim.run_until(400, |g| g.enemies[0].debug_state() == "crouching")
            .unwrap();
        let start = slime_x(&sim, dir);
        sim.run_until(400, |g| g.enemies[0].debug_state() == "hopping")
            .unwrap();
        sim.run_until(200, |g| g.enemies[0].debug_state() == "idle")
            .unwrap();
        assert!(
            slime_x(&sim, dir) > start + 0.5,
            "{dir:?}: hopped the wrong way"
        );
    }
}

/// Before every hop it crouches for exactly `CROUCH_TICKS`, without moving,
/// and between hops it sits still for `IDLE_TICKS`. The first hop waits for
/// `FIRST_IDLE_TICKS`.
fn slime_crouches_before_every_hop() {
    // The player on a pillar within range, so the slime keeps hopping left
    // into the pillar without reaching them.
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, PILLAR_ROOM))
            .player_pos(9.2, 5.0 - PLAYER_H - 0.0001)
            .empty_handed(),
    );
    let mut states: Vec<(&str, f32, f32)> = Vec::new();
    sim.run_observing(700, |g| {
        let e = &g.enemies[0];
        states.push((e.debug_state(), e.bb().x, e.bb().y));
    });
    // Runs of the same state: (state, length, first and last tick).
    let mut runs: Vec<(&str, usize, usize)> = Vec::new();
    for (i, (s, _, _)) in states.iter().enumerate() {
        match runs.last_mut() {
            Some((last, len, _)) if last == s => *len += 1,
            _ => runs.push((s, 1, i)),
        }
    }
    let hops = runs.iter().filter(|r| r.0 == "hopping").count();
    assert!(hops >= 2, "hopped {hops} times: {runs:?}");
    for (i, run) in runs.iter().enumerate() {
        if run.0 != "hopping" {
            continue;
        }
        let crouch = runs[i - 1];
        assert_eq!(crouch.0, "crouching", "{runs:?}");
        assert_eq!(crouch.1, CROUCH_TICKS as usize, "{runs:?}");
        // It doesn't move while crouching.
        let (_, x0, y0) = states[crouch.2];
        let (_, x1, y1) = states[crouch.2 + crouch.1 - 1];
        assert_eq!((x0, y0), (x1, y1), "moved while crouching");
        let idle = runs[i - 2];
        assert_eq!(idle.0, "idle", "{runs:?}");
        let expected = if i == 2 { FIRST_IDLE_TICKS } else { IDLE_TICKS };
        // The first idle run starts on tick 1 (`run_observing` sees ticks
        // after their update), and a landing tick counts as idle.
        assert!(
            (expected as usize - 1..=expected as usize).contains(&idle.1),
            "idle {} ticks, expected {expected}: {runs:?}",
            idle.1
        );
    }
}

/// A player standing a hop away: it lands on them, they lose one heart
/// (once), and it bounces back off them, landing clear of them. The
/// same both ways.
fn a_hop_into_the_player_hurts_and_bounces_back() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        // A hop away from the slime.
        let mut sim = sim_beside(dir, 0.6);
        let full = sim.player().health.current;
        let hit = sim
            .run_until(400, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{dir:?}: the slime should land on the player"));
        assert_eq!(sim.game.enemies[0].debug_state(), "bouncing", "{dir:?}");
        let at_hit = slime_x(&sim, dir);
        sim.run_until(100, |g| g.enemies[0].debug_state() == "idle")
            .unwrap_or_else(|| panic!("{dir:?}: never landed after the bounce"));
        let back = slime_x(&sim, dir) - at_hit;
        assert!(
            (0.5..1.5).contains(&back),
            "{dir:?}: bounced back {back} tiles"
        );
        let player = sim.player().bb;
        assert!(
            !sim.game.enemies[0].bb().overlaps(&player),
            "{dir:?}: landed clear of the player"
        );
        sim.run(5);
        assert_eq!(sim.player().health.current, full - 1, "{dir:?}");
        results.push((hit, back));
    }
    assert_eq!(results[0].0, results[1].0, "mirrored: {results:?}");
    assert!(
        (results[0].1 - results[1].1).abs() < 1e-4,
        "mirrored: {results:?}"
    );
}

/// Sitting still, it keeps looking at the player: drawn facing them on
/// whichever side they are (the sprite faces left unflipped).
fn an_idle_slime_looks_at_the_player() {
    for dir in [Key::Right, Key::Left] {
        // The player on its left (mirrored: right), 1.5 tiles from where
        // it really is (see the hop test), then jumps past it.
        let mut sim = sim_beside(dir, 1.5);
        let faces_player = |sim: &Sim| {
            let mut out = DrawList::new();
            sim.game.enemies[0].draw(&mut out);
            let flipped = out.items().iter().find_map(|i| match i {
                DrawItem::Sprite(s) => Some(s.flip),
                _ => None,
            });
            let player_right = sim.player().bb.get_center().x > sim.game.enemies[0].bb().center().x;
            flipped == Some(player_right)
        };
        sim.run(20);
        assert_eq!(sim.game.enemies[0].debug_state(), "idle");
        assert!(faces_player(&sim), "{dir:?}: looks at the player");
        // Jump over it to its other side, while it still sits.
        let forward = dir;
        sim.press(forward)
            .press(Key::Jump)
            .run(25)
            .release(Key::Jump);
        sim.run_until(60, |g| g.player.is_on_ground())
            .unwrap_or_else(|| panic!("{dir:?}: should land"));
        let past = (sim.player().bb.get_center().x - sim.game.enemies[0].bb().center().x)
            * if dir == Key::Right { 1.0 } else { -1.0 };
        assert!(past > 1.0, "{dir:?}: past it ({past})");
        sim.release(forward).run(2);
        assert_eq!(sim.game.enemies[0].debug_state(), "idle", "{dir:?}");
        assert!(faces_player(&sim), "{dir:?}: turned to the player");
    }
}

/// Swings at it one after another, walking after it between them (each
/// hit knocks it back). Returns its health after each swing.
fn swing_repeatedly(sim: &mut Sim, dir: Key, swings: usize) -> Vec<u32> {
    let mut healths = Vec::new();
    for _ in 0..swings {
        sim.run_until(30, |g| {
            (g.enemies[0].bb().center().x - g.player.bb.get_center().x).abs() < 1.0
        });
        sim.release(dir)
            .tap(Key::Swing)
            .run(SWING_TICKS + HITSTOP_TICKS + 1);
        healths.push(sim.game.enemies[0].get_health().current);
        sim.press(dir);
    }
    sim.release(dir);
    healths
}

/// A player further than `ATTACK_RANGE_X` away: it approaches in little
/// steps (`STEP_DISTANCE`, a short pause between them) without crouching,
/// and attacks once in range. The same both ways.
fn a_slime_steps_towards_a_far_player() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_beside(dir, 9.0);
        let mut states = Vec::new();
        while sim.game.enemies[0].debug_state() != "crouching" && states.len() < 1500 {
            sim.run(1);
            states.push(sim.game.enemies[0].debug_state());
        }
        assert_eq!(
            states.last(),
            Some(&"crouching"),
            "{dir:?}: attacks once close"
        );
        let steps = states
            .windows(2)
            .filter(|w| w[0] != "stepping" && w[1] == "stepping")
            .count();
        assert!(!states.contains(&"hopping"), "{dir:?}: no attack while far");
        let gap = (sim.game.enemies[0].bb().center().x - sim.player().bb.get_center().x).abs();
        assert!(gap <= ATTACK_RANGE_X, "{dir:?}: attacks in range ({gap})");
        // From about 10 tiles to within range, half a tile at a time.
        let walked = 10.0 - ATTACK_RANGE_X;
        assert!(
            (steps as f32 - walked / STEP_DISTANCE).abs() <= 2.0,
            "{dir:?}: {steps} steps"
        );
        results.push(steps);
    }
    assert_eq!(results[0], results[1], "mirrored");
}

/// Hitting it again and again while it sits doesn't hold off its attack:
/// it crouches about when it would have anyway.
fn hits_do_not_hold_off_the_attack() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_beside(dir, 0.1);
        sim.tap(dir).run(1);
        let mut swings = 0;
        while sim.game.enemies[0].debug_state() == "idle" && swings < 20 {
            swing_repeatedly(&mut sim, dir, 1);
            swings += 1;
        }
        assert!(swings >= 3, "{dir:?}: swung {swings} times");
        sim.run_until(30, |g| g.enemies[0].debug_state() != "idle");
        assert_eq!(sim.game.enemies[0].debug_state(), "crouching", "{dir:?}");
        assert!(
            sim.tick() <= FIRST_IDLE_TICKS as u64 + 20,
            "{dir:?}: crouched at tick {}",
            sim.tick()
        );
    }
}

/// Every swing hits it (once), one right after another.
fn every_swing_hits_a_slime() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_beside(dir, 0.1);
        sim.tap(dir).run(1);
        let healths = swing_repeatedly(&mut sim, dir, 2);
        assert_eq!(
            healths,
            vec![HEALTH - 1, HEALTH - 2],
            "{dir:?}: one hit per swing"
        );
        results.push(healths);
    }
    assert_eq!(results[0], results[1], "mirrored");
}

/// Crouching (winding up the hop) and in the air, it shrugs off swings: no
/// damage, no knockback, and it hops on time and lands where it would.
fn a_crouching_or_hopping_slime_shrugs_off_hits() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_beside(dir, 0.1);
        sim.tap(dir);
        sim.run_until(FIRST_IDLE_TICKS + 5, |g| {
            g.enemies[0].debug_state() == "crouching"
        })
        .unwrap();
        let x = sim.game.enemies[0].bb().x;
        sim.clear_sounds().tap(Key::Swing).run(SWING_TICKS);
        assert!(sim.sounds().contains(&Sound::Clink), "{dir:?}: clink");
        assert_eq!(sim.game.enemies[0].get_health().current, HEALTH, "{dir:?}");
        assert_eq!(sim.game.enemies[0].bb().x, x, "{dir:?}: not knocked back");
        assert_eq!(sim.game.enemies[0].debug_state(), "crouching", "{dir:?}");
        sim.run_until(CROUCH_TICKS, |g| g.enemies[0].debug_state() == "hopping")
            .unwrap_or_else(|| panic!("{dir:?}: hops anyway"));
        // Swung at in the air (it hops into the player: it may be bouncing
        // back by now).
        sim.clear_sounds().tap(Key::Swing).run(3);
        assert!(sim.sounds().contains(&Sound::Clink), "{dir:?}: clink");
        assert_eq!(sim.game.enemies[0].get_health().current, HEALTH, "{dir:?}");
        assert_eq!(sim.game.enemies[0].feedback().knockback_ticks, 0, "{dir:?}");
        sim.run_until(60, |g| g.enemies[0].debug_state() == "idle")
            .unwrap_or_else(|| panic!("{dir:?}: lands"));
        assert_eq!(sim.game.enemies[0].get_health().current, HEALTH, "{dir:?}");
    }
}

/// Crouching or in the air, a thrown item still hits it (it doesn't bounce
/// off like it would off armor), and a hop goes on to land. The same both
/// ways, except where it lands: a throw starts 1 px further back to the
/// left (`docs/known-issues.md`), which shifts the hit by a tick.
fn a_thrown_item_hits_a_crouching_or_hopping_slime() {
    let mut results = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut dir_results = Vec::new();
        for wait_for in ["crouching", "hopping"] {
            let mut sim = Sim::from_builder(beside(dir, 2.5).carried_item(ItemType::SmallStone));
            sim.tap(dir);
            sim.run_until(FIRST_IDLE_TICKS + CROUCH_TICKS + 5, |g| {
                g.enemies[0].debug_state() == wait_for
            })
            .unwrap_or_else(|| panic!("{dir:?}: never {wait_for}"));
            sim.clear_sounds().tap(Key::Swing);
            let hit = sim.run_until(30, |g| g.enemies[0].get_health().current < HEALTH);
            assert!(hit.is_some(), "{dir:?}: the item hits a {wait_for} slime");
            assert!(!sim.sounds().contains(&Sound::Clink), "{dir:?}: no clink");
            sim.run_until(90, |g| g.enemies[0].debug_state() == "idle")
                .unwrap_or_else(|| panic!("{dir:?}: lands after the hit"));
            dir_results.push(sim.game.enemies[0].get_health().current);
        }
        results.push(dir_results);
    }
    assert_eq!(results[0], results[1], "mirrored");
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        slime_hops_towards_the_player,
        slime_follows_a_player_who_goes_past_it,
        slime_crouches_before_every_hop,
        a_hop_into_the_player_hurts_and_bounces_back,
        an_idle_slime_looks_at_the_player,
        every_swing_hits_a_slime,
        a_crouching_or_hopping_slime_shrugs_off_hits,
        a_thrown_item_hits_a_crouching_or_hopping_slime,
        a_slime_steps_towards_a_far_player,
        hits_do_not_hold_off_the_attack,
    ]
}
