//! The wall spitter: swells up (the tell) and spits a seed straight ahead
//! on a steady beat; a carried item blocks seeds, and a crate breaks.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::state::enemies::spitter::{SPIT_EVERY_TICKS, SWELL_TICKS};
use platosku2::state::game_state::Game;
use platosku2::state::item::ItemType;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
const ROOM_W: f32 = 20.0;
/// Standing on the floor at y 7.
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;

/// A spitter on the right wall, just above the floor.
const ROOM: &[&str] = &[
    "####################",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#..................#",
    "#.................p#",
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

fn seeds(game: &Game) -> usize {
    game.items
        .iter()
        .filter(|i| i.item_type() == ItemType::Seed)
        .count()
}

/// A new seed appears every `SPIT_EVERY_TICKS`, each after `SWELL_TICKS`
/// of swelling; seeds vanish at the far wall.
fn spitter_spits_on_a_steady_beat() {
    // The player falls to the floor far left, where seeds stop at them.
    // Seeds take about 3 s across the room, so a few fly at once.
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(room_facing(ROOM, Key::Right))
            .player_pos(2.0, 1.0)
            .empty_handed(),
    );
    let mut spits = Vec::new();
    let mut states = Vec::new();
    let mut most = 0;
    let mut tick = 0;
    let mut seen = Vec::new();
    sim.run_observing(5 * SPIT_EVERY_TICKS, |g| {
        tick += 1;
        states.push(g.enemies[0].debug_state());
        // A seed is new if it is right at the spitter's mouth.
        let x = g.enemies[0].bb().x;
        for item in &g.items {
            if item.item_type() == ItemType::Seed
                && (item.bb().x - (x - 0.15 - 2.0 * PX)).abs() < 0.01
                && !seen.contains(&tick)
            {
                seen.push(tick);
                spits.push(tick);
            }
        }
        most = most.max(seeds(g));
    });
    // They don't pile up: each vanishes at the end of the room.
    assert!(most <= 3, "{most} seeds at once");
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

/// A player standing in the seeds' way is hit, on the same tick both ways.
fn a_seed_hits_a_standing_player() {
    let mut hits = Vec::new();
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 6.0, None);
        let full = sim.player().health.current;
        let t = sim
            .run_until(3 * SPIT_EVERY_TICKS, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{dir:?}: the seed should hit"));
        assert_eq!(sim.player().health.current, full - 1, "{dir:?}");
        let player = sim.player().bb;
        assert!(
            !sim.game
                .items
                .iter()
                .any(|i| i.item_type() == ItemType::Seed && i.overlaps(&player)),
            "{dir:?}: the seed is gone"
        );
        hits.push(t);
    }
    assert_eq!(hits[0], hits[1], "mirrored");
}

/// Jumping as the seed comes avoids it.
fn jumping_over_a_seed_avoids_it() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_at(dir, 6.0, None);
        let full = sim.player().health.current;
        sim.run_until(3 * SPIT_EVERY_TICKS, |g| {
            g.items.iter().any(|i| {
                i.item_type() == ItemType::Seed
                    && (i.bb().center().x - g.player.bb.get_center().x).abs() < 1.5
            })
        })
        .unwrap();
        sim.press(Key::Jump).run(25).release(Key::Jump).run(40);
        assert_eq!(sim.player().health.current, full, "{dir:?}: jumped it");
    }
}

/// Facing the spitter, a carried stone blocks the seed and stays; a
/// carried crate blocks it and breaks open.
fn a_carried_item_blocks_seeds() {
    for dir in [Key::Right, Key::Left] {
        for (carry, kept) in [(ItemType::SmallStone, true), (ItemType::Box, false)] {
            let mut sim = sim_at(dir, 6.0, Some(carry));
            sim.tap(dir).run(1);
            let full = sim.player().health.current;
            let coins = |g: &Game| {
                g.items
                    .iter()
                    .filter(|i| i.item_type() == ItemType::Coin)
                    .count()
            };
            if kept {
                // Several seeds come and go; the stone stops them all.
                sim.run(4 * SPIT_EVERY_TICKS);
            } else {
                sim.run_until(3 * SPIT_EVERY_TICKS, |g| coins(g) > 0)
                    .unwrap_or_else(|| panic!("{dir:?}: the crate should break"));
                assert!(coins(&sim.game) >= 3, "{dir:?}: the crate broke open");
            }
            assert_eq!(
                sim.player().health.current,
                full,
                "{dir:?} {carry:?}: blocked"
            );
            assert_eq!(sim.player().item().is_some(), kept, "{dir:?} {carry:?}");
        }
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        spitter_spits_on_a_steady_beat,
        a_seed_hits_a_standing_player,
        jumping_over_a_seed_avoids_it,
        a_carried_item_blocks_seeds,
    ]
}
