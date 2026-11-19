//! Hard items (stones, crates) hurting the player: falling on them, or a
//! throw coming back down. The speed and direction rules are unit-tested in
//! `item.rs` (`Item::hurts`); these check the game around them.

use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::game_state::Game;
use platosku2::state::item::ItemType;
use platosku2::state::map_like::Room;

const PX: f32 = 1.0 / 16.0;

/// A tall room; the player stands on the floor (y = 10) at x = 5.
const TALL_ROOM: &[&str] = &[
    "############", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#..........#", //
    "#....S.....#", //
    "############", //
];
const FLOOR_Y: f32 = 10.0;
const PLAYER_H: f32 = 13.0 * PX;
const PLAYER_W: f32 = 9.0 * PX;

const HARD_ITEMS: [ItemType; 3] = [ItemType::SmallStone, ItemType::LargeStone, ItemType::Box];

fn item_size(item_type: ItemType) -> (f32, f32) {
    let probe = platosku2::state::item::Item::new(0.0, 0.0, item_type);
    (probe.bb().w, probe.bb().h)
}

/// The tall room with `item_type` held still with its bottom `gap_px` pixels
/// above the head of the standing player (it falls from the first tick).
fn sim_with_item_above(item_type: ItemType, gap_px: f32) -> Sim {
    let (_, h) = item_size(item_type);
    let head = FLOOR_Y - PLAYER_H;
    let center_x = 5.0 + PLAYER_W / 2.0;
    let center_y = head - gap_px * PX - h / 2.0;
    Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, TALL_ROOM))
            .random_items(false)
            .item(item_type, center_x, center_y),
    )
}

fn health(sim: &Sim) -> u32 {
    sim.player().health.current
}

fn a_hard_item_falling_on_the_player_hurts() {
    for item_type in HARD_ITEMS {
        let mut sim = sim_with_item_above(item_type, 48.0);
        let full = health(&sim);
        sim.run_until(120, |g| g.player.health.current < full)
            .unwrap_or_else(|| panic!("{item_type:?} falling 3 tiles should hurt"));
        assert_eq!(health(&sim), full - 1, "{item_type:?}: one damage");
        assert!(sim.sounds().contains(&Sound::PlayerHit), "{item_type:?}");
        assert_eq!(sim.player().ticks_since_hurt, Some(0), "the heart pops");
        if item_type != ItemType::Box {
            assert!(
                sim.game.items[0].bb().vy < 0.0,
                "{item_type:?} bounces up off the head"
            );
        }
        sim.run(120);
        assert_eq!(health(&sim), full - 1, "{item_type:?}: hurts only once");
    }
}

/// Health lost to `item_type` dropped `gap_px` above the head.
fn health_lost_to_drop(item_type: ItemType, gap_px: f32) -> u32 {
    let mut sim = sim_with_item_above(item_type, gap_px);
    let full = health(&sim);
    sim.run(120);
    full - health(&sim)
}

fn a_short_drop_does_not_hurt_but_a_longer_one_does() {
    // (item, the longest drop in px that doesn't hurt), measured. The item
    // must reach ITEM_HURT_MIN_FALL_VY (0.15) while still above the middle
    // of the hurtbox: about a 1.2 tile drop; a bigger item a little less.
    for (item_type, safe_px) in [
        (ItemType::SmallStone, 19.0),
        (ItemType::LargeStone, 17.0),
        (ItemType::Box, 16.0),
    ] {
        for gap in [0.0, 8.0, safe_px] {
            assert_eq!(
                health_lost_to_drop(item_type, gap),
                0,
                "{item_type:?} dropped {gap} px onto the head should not hurt"
            );
        }
        for gap in [safe_px + 1.0, 32.0] {
            assert_eq!(
                health_lost_to_drop(item_type, gap),
                1,
                "{item_type:?} dropped {gap} px onto the head should hurt"
            );
        }
    }
}

fn a_falling_coin_never_hurts() {
    for gap in [16.0, 48.0, 100.0] {
        assert_eq!(health_lost_to_drop(ItemType::Coin, gap), 0, "{gap} px");
    }
}

fn a_crate_falling_on_the_player_breaks_open() {
    let mut sim = sim_with_item_above(ItemType::Box, 48.0);
    let full = health(&sim);
    sim.run_until(120, |g| g.player.health.current < full)
        .expect("the crate should hurt");
    sim.run(1);
    let items = &sim.game.items;
    assert!(
        items.iter().all(|i| i.item_type() == ItemType::Coin) && items.len() >= 3,
        "the crate broke into coins: {:?}",
        items.iter().map(|i| i.item_type()).collect::<Vec<_>>()
    );
    assert!(sim.sounds().contains(&Sound::Clink));
}

fn walking_out_from_under_a_falling_stone_does_not_hurt() {
    for key in [Key::Left, Key::Right] {
        let mut sim = sim_with_item_above(ItemType::LargeStone, 48.0);
        let full = health(&sim);
        sim.press(key).run(120);
        assert_eq!(health(&sim), full, "walking {key:?} gets away");
    }
}

/// A stone lying on the floor at x = 7, the player walking over it.
fn a_stone_lying_still_does_not_hurt() {
    for item_type in HARD_ITEMS {
        let mut sim = Sim::from_builder(
            Game::builder()
                .single_room(Room::from_ascii(0, 0, TALL_ROOM))
                .random_items(false)
                .item(item_type, 7.0, 9.5),
        );
        let full = health(&sim);
        sim.run(30);
        sim.press(Key::Right).run(40).tap(Key::Jump).run(60);
        sim.release_all().press(Key::Left).tap(Key::Jump).run(60);
        assert_eq!(health(&sim), full, "{item_type:?}: walking into it");
    }
}

/// A room four tiles wide and five high, the player at the left (`toward`
/// right) or right end. A stone thrown with Up hits the ceiling and the far
/// wall and falls down next to that wall.
fn throw_at_wall_and_ceiling(toward: Key, walk_there: bool) -> (Sim, u32) {
    let rows: &[&str] = if toward == Key::Right {
        &[
            "######", "#....#", "#....#", "#....#", "#....#", "#S...#", "######",
        ]
    } else {
        &[
            "######", "#....#", "#....#", "#....#", "#....#", "#...S#", "######",
        ]
    };
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, rows))
            .random_items(false)
            .carried_item(ItemType::SmallStone),
    );
    sim.run(20);
    // Face the far wall (a tap turns the player and moves them a little).
    sim.tap(toward).run(10);
    sim.press(Key::Up).tap(Key::Swing).release_all();
    let full = health(&sim);
    if walk_there {
        sim.press(toward);
    }
    sim.run(150);
    (sim, full)
}

fn a_stone_thrown_at_the_wall_hurts_when_walking_under_it() {
    for toward in [Key::Left, Key::Right] {
        let (sim, full) = throw_at_wall_and_ceiling(toward, true);
        assert_eq!(health(&sim), full - 1, "towards {toward:?}");
    }
}

fn a_stone_thrown_at_the_wall_misses_a_player_who_stays() {
    for toward in [Key::Left, Key::Right] {
        let (sim, full) = throw_at_wall_and_ceiling(toward, false);
        assert_eq!(health(&sim), full, "towards {toward:?}");
    }
}

/// A wide room, so no throw comes back off a wall; the player starts in the middle.
const WIDE_ROOM: &[&str] = &[
    "##################################", //
    "#................................#", //
    "#................................#", //
    "#................................#", //
    "#................................#", //
    "#................................#", //
    "#................................#", //
    "#................S...............#", //
    "##################################", //
];

const WIDE_FLOOR_Y: f32 = 8.0;

/// Every kind of throw, with every hard item, in both directions, standing,
/// walking or jumping: the item starts inside the thrower and must not hurt
/// them. (Walking stops soon after the throw: walking on into a wall that a
/// throw falls down along does get the player hit, as it should.)
fn the_thrower_is_not_hurt_by_the_throw() {
    for item_type in HARD_ITEMS {
        for dir in [Key::Left, Key::Right] {
            // (description, keys held while pressing swing, jump first)
            let throws: [(&str, &[Key], bool); 6] = [
                ("sideways", &[], false),
                ("up", &[Key::Up], false),
                ("drop", &[Key::Down], false),
                ("sideways, jumping", &[], true),
                ("up, jumping", &[Key::Up], true),
                ("down, jumping", &[Key::Down], true),
            ];
            for (what, keys, jump) in throws {
                for walking in [false, true] {
                    let mut sim = Sim::from_builder(
                        Game::builder()
                            .single_room(Room::from_ascii(0, 0, WIDE_ROOM))
                            .random_items(false)
                            .carried_item(item_type),
                    );
                    sim.run(20).tap(dir).run(5);
                    let full = health(&sim);
                    if walking {
                        sim.press(dir);
                    }
                    if jump {
                        sim.press(Key::Jump).run(6);
                    }
                    for key in keys {
                        sim.press(*key);
                    }
                    sim.tap(Key::Swing);
                    for key in keys {
                        sim.release(*key);
                    }
                    sim.run(10).release_all().run(120);
                    assert!(sim.player().item().is_none(), "{what}: thrown");
                    assert_eq!(
                        health(&sim),
                        full,
                        "{item_type:?} thrown {what} towards {dir:?} (walking: {walking})"
                    );
                }
            }
        }
    }
}

/// The wide room with the player (carrying `carried`) standing over a large
/// stone lying on the floor, `offset_px` from the player's center, facing `dir`.
fn sim_over_large_stone(carried: ItemType, offset_px: f32, dir: Key) -> Sim {
    let center_x = 17.0 + PLAYER_W / 2.0 + offset_px * PX;
    let (_, h) = item_size(ItemType::LargeStone);
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, WIDE_ROOM))
            .random_items(false)
            .player_pos(17.0, WIDE_FLOOR_Y - PLAYER_H)
            .carried_item(carried)
            .item(ItemType::LargeStone, center_x, WIDE_FLOOR_Y - h / 2.0),
    );
    sim.run(20);
    // Turn without moving: a tap on the key the player already faces would
    // move them, so only turn when needed.
    if dir == Key::Left {
        sim.tap(dir);
    }
    sim.run(5);
    sim
}

/// Throwing a stone up while standing over a large stone: the thrown stone
/// hits the large one at once and loses its sideways speed, so it falls
/// straight back down. It started moving inside the player, so it must not
/// hurt them.
fn a_stone_thrown_up_off_a_large_stone_does_not_hurt_the_thrower() {
    for dir in [Key::Left, Key::Right] {
        for offset in [-6.0, -3.0, 0.0, 3.0, 7.0] {
            let mut sim = sim_over_large_stone(ItemType::SmallStone, offset, dir);
            let full = health(&sim);
            sim.press(Key::Up).tap(Key::Swing).release_all().run(90);
            assert!(sim.player().item().is_none(), "thrown");
            assert_eq!(
                health(&sim),
                full,
                "thrown up towards {dir:?} over a large stone {offset} px off"
            );
        }
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_hard_item_falling_on_the_player_hurts,
        a_short_drop_does_not_hurt_but_a_longer_one_does,
        a_falling_coin_never_hurts,
        a_crate_falling_on_the_player_breaks_open,
        walking_out_from_under_a_falling_stone_does_not_hurt,
        a_stone_lying_still_does_not_hurt,
        a_stone_thrown_at_the_wall_hurts_when_walking_under_it,
        a_stone_thrown_at_the_wall_misses_a_player_who_stays,
        the_thrower_is_not_hurt_by_the_throw,
        a_stone_thrown_up_off_a_large_stone_does_not_hurt_the_thrower,
    ]
}
