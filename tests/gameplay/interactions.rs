//! End-to-end tests for interactions between the player, enemies, items and rooms.

use crate::common::*;
use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::enemies::slime;
use platosku2::state::game_state::{COIN_STREAK_TICKS, Game, MapSetup};
use platosku2::state::item::{ItemType, SPAWNED_COIN_PICKUP_DELAY};
use platosku2::state::map_like::{ObjectTemplate, ObjectTemplateType, Room};

fn slime_health(sim: &Sim) -> u32 {
    assert_eq!(sim.game.enemies.len(), 1);
    sim.game.enemies[0].get_health().current
}

fn touching_a_slime_hurts_and_gives_immunity_frames() {
    let mut sim = sim_in(&["##########", "#........#", "#S....s..#", "##########"]);
    assert_eq!(sim.player().health.current, 4);

    sim.press(Key::Right);
    let hit = sim.run_until(180, |g| g.player.health.current < 4);
    assert!(hit.is_some(), "the slime never hurt the player");
    assert_eq!(
        sim.player().health.current,
        3,
        "an idle slime does 1 damage"
    );
    assert!(!sim.player().can_be_hit());
    assert!(sim.sounds().contains(&Sound::PlayerHit));

    // Still touching the slime, but immune for a while.
    sim.release(Key::Right).run(30);
    assert_eq!(sim.player().health.current, 3);
}

fn stomping_a_slime_damages_it_and_bounces_the_player() {
    let mut sim = sim_in(&[
        "#######", //
        "#..S..#", //
        "#.....#", //
        "#.....#", //
        "#.....#", //
        "#..s..#", //
        "#######", //
    ]);
    assert_eq!(slime_health(&sim), slime::HEALTH);

    let stomped = sim.run_until(120, |g| g.enemies[0].get_health().current < slime::HEALTH);
    assert!(stomped.is_some(), "the player never stomped the slime");
    assert!(sim.player().bb.vy < 0.0, "the player should bounce up");
    assert_eq!(sim.player().health.current, 4, "stomping must not hurt");
    let sounds = sim.sounds();
    assert!(sounds.contains(&Sound::EnemyHit) && sounds.contains(&Sound::Clink));
}

/// (A test dummy: it stays put.)
fn stomping_an_enemy_again_and_again_kills_it() {
    let mut sim = sim_in(&[
        "#######", //
        "#..S..#", //
        "#.....#", //
        "#.....#", //
        "#.....#", //
        "#..d..#", //
        "#######", //
    ]);
    // Keep bouncing on it; each stomp takes one health.
    let killed = sim.run_until(900, |g| g.enemies.is_empty());
    assert!(killed.is_some(), "it should die after a few stomps");
}

const BOX_ROOM: &[&str] = &[
    "##########", //
    "#........#", //
    "#S.......#", //
    "##########", //
];

const BOX_ROOM_TALL: &[&str] = &[
    "##########", //
    "#........#", //
    "#........#", //
    "#........#", //
    "#S.......#", //
    "##########", //
];

fn the_player_starts_with_a_box_and_can_throw_it() {
    let mut sim = sim_in(BOX_ROOM);
    sim.run(30);
    assert_eq!(
        sim.player().item().map(|i| i.item_type()),
        Some(ItemType::Box)
    );

    sim.clear_sounds().tap(Key::Swing);
    assert!(sim.player().item().is_none());
    assert_eq!(sim.game.items.len(), 1);
    assert!(
        sim.game.items[0].bb().vx > 0.0,
        "thrown forwards (facing right)"
    );
    assert_eq!(sim.sounds(), vec![Sound::Throw]);

    sim.run(120);
    let item_bb = *sim.game.items[0].bb();
    assert!(
        item_bb.x > sim.player().bb.x + 1.0,
        "box landed ahead of the player"
    );
}

fn dropping_and_picking_up_the_box() {
    let mut sim = sim_in(BOX_ROOM);
    sim.run(30);
    drop_and_step_onto_it(&mut sim);
    assert!(sim.player().item().is_none());
    assert_eq!(sim.game.items.len(), 1);
    assert_eq!(sim.game.items[0].bb().vx, 0.0, "dropped, not thrown");
    assert!(!sim.sounds().contains(&Sound::Throw), "a drop is silent");

    sim.press(Key::Down).tap(Key::Swing).release(Key::Down);
    assert_eq!(
        sim.player().item().map(|i| i.item_type()),
        Some(ItemType::Box)
    );
    assert!(sim.game.items.is_empty());
}

fn swinging_at_a_box_breaks_it_into_coins_that_can_be_collected() {
    let mut sim = sim_in(BOX_ROOM);
    sim.run(30);
    // Drop the box, step onto it, then swing at it.
    drop_and_step_onto_it(&mut sim);
    sim.clear_sounds().tap(Key::Swing).run(30);

    assert!(
        !sim.game
            .items
            .iter()
            .any(|i| i.item_type() == ItemType::Box),
        "the box should be broken"
    );
    let sounds = sim.sounds();
    assert!(sounds.contains(&Sound::Swing));
    assert!(
        sounds.contains(&Sound::Clink),
        "breaking the box makes a clink"
    );

    // Coins pop out of the box, which is where the player stands, so they are
    // collected when they fall back down or after a short walk.
    sim.press(Key::Left)
        .run(30)
        .press(Key::Right)
        .release(Key::Left)
        .run(30);
    let coins_left = sim
        .game
        .items
        .iter()
        .filter(|i| i.item_type() == ItemType::Coin)
        .count();
    let collected = sim
        .sounds()
        .iter()
        .filter(|s| **s == Sound::CollectCoin)
        .count();
    assert!(collected >= 1, "should have collected at least one coin");
    assert!(
        (3..=5).contains(&(collected + coins_left)),
        "a box drops 3-5 coins"
    );
}

fn collected_coins_are_counted() {
    for seed in 0..10 {
        let mut sim = sim_in_seeded(BOX_ROOM, seed);
        let collected = break_box_and_record_collections(&mut sim, 60);
        assert!(!collected.is_empty(), "seed {seed}: no coins collected");
        assert_eq!(sim.game.coins as usize, collected.len(), "seed {seed}");
        // The counter goes up on the same tick as the coin sound plays, which
        // is when the HUD makes the counter pop.
        let last_tick = collected.last().unwrap().0;
        assert_eq!(
            sim.game.ticks_since_coin(),
            Some(60 - last_tick),
            "seed {seed}"
        );
    }
}

fn the_coin_counter_starts_at_zero() {
    let mut sim = sim_in(BOX_ROOM);
    sim.run(60);
    assert_eq!(sim.game.coins, 0);
    assert_eq!(sim.game.ticks_since_coin(), None);
}

/// Breaks the player's box, stands still for `ticks` ticks and returns the
/// coins collected as (ticks after the break, note of the coin sound).
fn break_box_and_record_collections(sim: &mut Sim, ticks: u32) -> Vec<(u32, u32)> {
    sim.run(30);
    drop_and_step_onto_it(sim);
    sim.clear_sounds().tap(Key::Swing);
    assert_eq!(sim.sounds(), vec![Sound::Swing, Sound::Clink], "box broke");
    sim.clear_sounds();

    let mut collected = Vec::new();
    for t in 1..=ticks {
        sim.run(1);
        let notes = sim.notes(Sound::CollectCoin);
        for note in &notes[collected.len()..] {
            collected.push((t, *note));
        }
    }
    collected
}

fn coins_from_a_broken_box_pop_up_and_are_collected_one_at_a_time() {
    for seed in 0..8 {
        let mut sim = sim_in_seeded(BOX_ROOM, seed);
        let collected: Vec<u32> = break_box_and_record_collections(&mut sim, 120)
            .iter()
            .map(|(tick, _)| *tick)
            .collect();
        assert!(!collected.is_empty(), "seed {seed}: no coins collected");

        // Nothing is collected while the coins can't be picked up yet.
        assert!(
            collected[0] >= SPAWNED_COIN_PICKUP_DELAY,
            "seed {seed}: coin collected too early, at tick {}",
            collected[0]
        );
        // Each coin gets its own tick, so the sounds don't pile up.
        assert!(
            collected.windows(2).all(|w| w[0] != w[1]),
            "seed {seed}: several coins collected on one tick: {collected:?}"
        );
    }
}

fn coins_collected_quickly_play_rising_notes() {
    let mut longest = 0;
    for seed in 0..8 {
        let mut sim = sim_in_seeded(BOX_ROOM, seed);
        let collected = break_box_and_record_collections(&mut sim, 120);
        assert_eq!(collected[0].1, 0, "seed {seed}: a streak starts at note 0");
        for pair in collected.windows(2) {
            let ((prev_tick, prev_note), (tick, note)) = (pair[0], pair[1]);
            let expected = if tick - prev_tick <= COIN_STREAK_TICKS {
                prev_note + 1
            } else {
                0
            };
            assert_eq!(note, expected, "seed {seed}: {collected:?}");
        }
        longest = longest.max(collected.len());
    }
    assert!(longest >= 3, "some box should give a streak of 3 coins");
}

fn the_coin_streak_starts_over_after_a_pause() {
    // Find a box where some coins are collected right away (a streak) and some
    // land out of reach. Which seed does that depends on the tuning.
    let (mut sim, streak, left) = (0..20)
        .find_map(|seed| {
            let mut sim = sim_in_seeded(BOX_ROOM, seed);
            let collected = break_box_and_record_collections(&mut sim, 120);
            let streak: Vec<u32> = collected.iter().map(|c| c.1).collect();
            let left = sim.game.items.len();
            (streak.len() >= 2 && left >= 1).then_some((sim, streak, left))
        })
        .expect("some seed should leave coins out of reach");

    // Walk to the nearest remaining coin, long after the streak ended.
    let key = if sim.game.items[0].bb().x > sim.player().bb.x {
        Key::Right
    } else {
        Key::Left
    };
    sim.press(key);
    sim.run_until(120, |g| g.items.len() < left)
        .expect("should reach a remaining coin");
    let notes = sim.notes(Sound::CollectCoin);
    assert_eq!(notes[..streak.len()], streak[..]);
    assert_eq!(notes[streak.len()], 0, "a new streak starts: {notes:?}");
}

fn coins_from_a_broken_box_pop_up_about_half_a_tile() {
    for seed in 0..8 {
        let mut sim = sim_in_seeded(BOX_ROOM_TALL, seed);
        sim.run(30);
        drop_and_step_onto_it(&mut sim);
        let floor = sim.game.items[0].bb().y + sim.game.items[0].bb().h;
        sim.tap(Key::Swing);

        // The highest any coin's bottom gets above the floor.
        let mut peak = 0.0f32;
        sim.run_observing(40, |g| {
            for item in &g.items {
                peak = peak.max(floor - (item.bb().y + item.bb().h));
            }
        });
        // Measured 0.43-0.61 tiles over these seeds.
        assert!(
            (0.3..=0.7).contains(&peak),
            "seed {seed}: coins should pop up about half a tile, peaked at {peak}"
        );
    }
}

/// A wide room with the player in the middle, so coins can fly either way.
const WIDE_BOX_ROOM: &[&str] = &[
    "####################", //
    "#..................#", //
    "#..................#", //
    "#........S.........#", //
    "####################", //
];

/// Faces `dir` (a tap turns the player), drops the box, steps onto it
/// and breaks it with a swing. Returns the player's center x when swinging.
fn face_and_break_the_box(sim: &mut Sim, dir: Key) -> f32 {
    sim.run(30);
    sim.tap(dir).run(30);
    drop_and_step_onto_it(sim);
    let p = sim.player().bb;
    sim.clear_sounds().tap(Key::Swing);
    assert!(sim.sounds().contains(&Sound::Clink), "box broke");
    p.x + p.w / 2.0
}

fn coins_from_a_broken_box_fly_away_from_the_player() {
    for (dir, sign) in [(Key::Right, 1.0), (Key::Left, -1.0)] {
        for seed in 0..8 {
            let mut sim = sim_in_seeded(WIDE_BOX_ROOM, seed);
            let player_x = face_and_break_the_box(&mut sim, dir);
            sim.run(60); // all coins have landed and stopped

            // Coins still lying around are ahead of the player, 0.5-1.5 tiles
            // away (measured 0.49-1.62; the closer ones were caught right away).
            for item in &sim.game.items {
                let ahead = (item.bb().x + item.bb().w / 2.0 - player_x) * sign;
                assert!(
                    (0.4..=1.9).contains(&ahead),
                    "{dir:?} seed {seed}: coin {ahead} tiles ahead"
                );
            }
        }
    }
}

fn walking_forward_collects_the_flown_coins_as_a_streak() {
    for dir in [Key::Right, Key::Left] {
        for seed in 0..8 {
            let mut sim = sim_in_seeded(WIDE_BOX_ROOM, seed);
            face_and_break_the_box(&mut sim, dir);
            sim.run(60);
            let caught = sim.notes(Sound::CollectCoin).len();
            let left = sim.game.items.len();

            sim.press(dir);
            sim.run_until(60, |g| g.items.is_empty())
                .unwrap_or_else(|| panic!("{dir:?} seed {seed}: coins left behind"));
            // The coins on the ground are collected in a row: one streak.
            let notes = sim.notes(Sound::CollectCoin);
            let walked: Vec<u32> = notes[caught..].to_vec();
            assert_eq!(walked.len(), left);
            assert!(
                walked.iter().enumerate().all(|(i, n)| *n == i as u32),
                "{dir:?} seed {seed}: notes while walking {walked:?}"
            );
        }
    }
}

/// Two rooms connected by a door: A (with the start) on the left, B on the right.
fn two_room_game(room_b: &[&str]) -> Sim {
    let a = Room::from_ascii(
        0,
        0,
        &[
            "########", //
            "#......#", //
            "#S.....>", //
            "########", //
        ],
    );
    let b = Room::from_ascii(0, 0, room_b);
    let sim = Sim::from_builder(Game::builder().map(MapSetup::Random(vec![a, b])));
    assert_eq!(sim.game.map.rooms.len(), 2, "the two rooms should connect");
    sim
}

fn walking_through_a_door_changes_the_room() {
    let mut sim = two_room_game(&[
        "########", //
        "#......#", //
        "<......#", //
        "########", //
    ]);
    sim.run(1);
    assert_eq!(sim.game.current_room_index(), Some(0));

    sim.press(Key::Right);
    let changed = sim.run_until(300, |g| g.current_room_index() == Some(1));
    assert!(changed.is_some(), "never reached the second room");
    // Room B starts at the shared door column x = 7. Keep walking into it.
    sim.run(60);
    assert!(sim.player().bb.x > 9.0, "x = {}", sim.player().bb.x);
    assert_eq!(sim.game.current_room_index(), Some(1));
    assert!(sim.game.visited_rooms.contains(&0) && sim.game.visited_rooms.contains(&1));
}

fn enemies_in_other_rooms_are_frozen() {
    let mut sim = two_room_game(&[
        "########", //
        "#..b...#", //
        "<......#", //
        "########", //
    ]);
    let bat_start = *sim.game.enemies[0].bb();
    sim.run(120);
    let bat_now = *sim.game.enemies[0].bb();
    assert_eq!((bat_start.x, bat_start.y), (bat_now.x, bat_now.y));

    // Once the player enters the bat's room, it starts flying.
    sim.press(Key::Right);
    sim.run_until(300, |g| g.current_room_index() == Some(1))
        .expect("never reached the second room");
    sim.release(Key::Right).run(30);
    let bat_later = *sim.game.enemies[0].bb();
    assert_ne!((bat_start.x, bat_start.y), (bat_later.x, bat_later.y));
}

/// A room with a ladder up to a door in its ceiling, and a room above it
/// (the door is at x = 3, y = 0, in the upper room's floor). The player starts
/// in the lower room, which is room 0; the upper one is room 1.
const ROOM_BELOW: &[&str] = &[
    "###^###", //
    "#..H..#", //
    "#..H..#", //
    "#S.H..#", //
    "#######", //
];
const ROOM_ABOVE: &[&str] = &[
    "#######", //
    "#.....#", //
    "#.....#", //
    "###v###", //
];

fn stacked_rooms(first: &[&str], second: &[&str]) -> Sim {
    let a = Room::from_ascii(0, 0, first);
    let b = Room::from_ascii(0, 0, second);
    let sim = Sim::from_builder(Game::builder().map(MapSetup::Random(vec![a, b])));
    assert_eq!(sim.game.map.rooms.len(), 2, "the two rooms should connect");
    assert_eq!(sim.game.map.doors.len(), 1);
    assert!(sim.game.map.doors[0].goes_up_down);
    sim
}

fn door_is_open(sim: &Sim) -> bool {
    sim.game.map.doors[0].is_open()
}

/// Walks to the ladder at x = 3, climbs to its top (the ladder's top tile is
/// at `ladder_top`; the player stops with y just above it) and jumps off it.
/// Returns the player's y at the top of the ladder.
fn climb_the_ladder_and_jump(sim: &mut Sim, ladder_top: f32) -> f32 {
    sim.press(Key::Right)
        .run_until(120, |g| g.player.bb.x >= 2.9)
        .expect("never reached the ladder");
    sim.release(Key::Right).press(Key::Up);
    sim.run_until(120, |g| g.player.bb.y < ladder_top)
        .expect("never reached the top of the ladder");
    let top = sim.player().bb.y;
    sim.release(Key::Up).tap(Key::Jump);
    top
}

/// The highest point (smallest y) of the player during `ticks`.
fn peak_y(sim: &mut Sim, ticks: u32) -> f32 {
    let mut peak = f32::MAX;
    sim.run_observing(ticks, |g| peak = peak.min(g.player.bb.y));
    peak
}

fn jumping_up_through_a_door_boosts_the_player_into_the_room_above() {
    // Without a door, a jump off the top of the ladder rises about one tile:
    // not enough to get the feet above the floor of the room above.
    let mut no_door = sim_in(&[
        "#######", //
        "#.....#", //
        "#.....#", //
        "###.###", // a plain gap instead of the door, at y = 3
        "#..H..#", //
        "#..H..#", //
        "#S.H..#", //
        "#######", //
    ]);
    let top = climb_the_ladder_and_jump(&mut no_door, 4.0);
    let peak = peak_y(&mut no_door, 60);
    let plain_rise = top - peak;
    assert!(
        (0.9..1.1).contains(&plain_rise),
        "a plain ladder jump rose {plain_rise}"
    );
    let h = no_door.player().bb.h;
    assert!(peak + h > 3.0, "the feet got above the upper floor");

    // Through a door, entering the room above pushes the player up, so the
    // jump rises more than twice as high and they land in the room above.
    let mut sim = stacked_rooms(ROOM_BELOW, ROOM_ABOVE);
    let top = climb_the_ladder_and_jump(&mut sim, 1.0);
    assert_eq!(sim.game.current_room_index(), Some(0));
    let peak = peak_y(&mut sim, 60);
    let boosted_rise = top - peak;
    assert!(
        (2.1..2.5).contains(&boosted_rise),
        "the boosted jump rose {boosted_rise}"
    );
    assert!(
        peak + h < -0.4,
        "the feet should get about half a tile above the floor (y = 0): {}",
        peak + h
    );

    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("never landed");
    assert_eq!(sim.game.current_room_index(), Some(1));
    assert!(
        feet(&sim) <= 0.2,
        "landed below the upper floor: feet = {}",
        feet(&sim)
    );
}

fn the_door_below_closes_for_a_while_after_going_up() {
    let mut sim = stacked_rooms(ROOM_BELOW, ROOM_ABOVE);
    climb_the_ladder_and_jump(&mut sim, 1.0);
    assert!(door_is_open(&sim));

    // The door is open until the tick the player enters the room above...
    while sim.game.current_room_index() == Some(0) {
        assert!(door_is_open(&sim), "closed before entering the room above");
        sim.run(1);
        assert!(sim.tick() < 1000, "never entered the room above");
    }
    assert_eq!(sim.game.current_room_index(), Some(1));
    assert!(
        !door_is_open(&sim),
        "should close on entering the room above"
    );

    // ...then it stays closed for 119 more ticks (`set_closed_for_frames(120)`,
    // counted down once on the same tick). It is solid meanwhile: the player
    // lands on it and stays in the room above.
    let mut closed_ticks = 0;
    while !door_is_open(&sim) && closed_ticks < 300 {
        sim.run(1);
        closed_ticks += 1;
        if !door_is_open(&sim) {
            assert_eq!(sim.game.current_room_index(), Some(1));
        }
    }
    assert_eq!(closed_ticks, 119);
    assert!(
        sim.player().is_on_ground(),
        "should stand on the closed door"
    );
}

fn falling_down_through_a_door_leaves_it_open() {
    // The same rooms the other way round: start above, fall through the door.
    let mut sim = stacked_rooms(
        &[
            "#######", //
            "#.....#", //
            "#S....#", //
            "###v###", //
        ],
        &[
            "###^###", //
            "#.....#", //
            "#.....#", //
            "#######", //
        ],
    );
    // Walk to the door (x = 3) and let go, so the player falls straight down
    // instead of grabbing the ledge.
    sim.press(Key::Right)
        .run_until(120, |g| g.player.bb.x >= 3.2)
        .expect("never reached the door");
    sim.release(Key::Right);
    sim.run_until(60, |g| g.current_room_index() == Some(1))
        .expect("never fell into the room below");
    sim.run_until(60, |g| g.player.is_on_ground())
        .expect("never landed");
    assert!(sim.player().bb.y > 4.0, "y = {}", sim.player().bb.y);
    assert!(
        door_is_open(&sim),
        "falling through should not close the door"
    );
}

/// The tests in this file, registered with the harness in main.rs.
pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_flipped_room_plays_mirrored,
        touching_a_slime_hurts_and_gives_immunity_frames,
        stomping_a_slime_damages_it_and_bounces_the_player,
        stomping_an_enemy_again_and_again_kills_it,
        the_player_starts_with_a_box_and_can_throw_it,
        dropping_and_picking_up_the_box,
        swinging_at_a_box_breaks_it_into_coins_that_can_be_collected,
        coins_from_a_broken_box_pop_up_and_are_collected_one_at_a_time,
        coins_from_a_broken_box_pop_up_about_half_a_tile,
        coins_from_a_broken_box_fly_away_from_the_player,
        walking_forward_collects_the_flown_coins_as_a_streak,
        coins_collected_quickly_play_rising_notes,
        collected_coins_are_counted,
        the_coin_counter_starts_at_zero,
        swinging_at_a_stone_knocks_it_slightly_away,
        a_stone_out_of_reach_is_not_knocked,
        a_thrown_item_knocks_the_item_it_hits,
        items_lying_together_dont_knock_each_other,
        the_coin_streak_starts_over_after_a_pause,
        walking_through_a_door_changes_the_room,
        enemies_in_other_rooms_are_frozen,
        jumping_up_through_a_door_boosts_the_player_into_the_room_above,
        the_door_below_closes_for_a_while_after_going_up,
        falling_down_through_a_door_leaves_it_open,
        the_swing_knocks_a_small_stone_further_than_a_large_one,
        light_items_are_thrown_further_than_heavy_ones,
        a_heavy_stone_knocks_a_light_one_far_and_keeps_going,
        a_light_stone_barely_moves_a_heavy_one,
        a_thrown_stone_breaks_a_crate,
        a_thrown_crate_breaks_a_crate_and_itself,
        a_stone_falling_on_a_crate_breaks_it_only_from_high_up,
        an_item_dropped_on_a_crate_does_not_break_it,
        jumping_adds_little_to_a_large_stone_thrown_up,
        running_adds_little_to_a_large_stone_thrown_forward,
        items_placed_in_the_room_appear_in_the_game,
    ]
}

fn items_placed_in_the_room_appear_in_the_game() {
    let mut room = Room::from_ascii(
        0,
        0,
        &[
            "##########", //
            "#........#", //
            "#S.x.o.O$#", //
            "##########", //
        ],
    );
    // A crate at 0 % never appears
    room.add_object_template(
        ObjectTemplate::new(2.0, 1.0, ObjectTemplateType::Crate).with_chance(0.0),
    );
    let mut sim = Sim::from_builder(Game::builder().single_room(room));
    sim.run(30);

    // (type, center x, bottom) of every item on the map
    let items: Vec<(ItemType, f32, f32)> = sim
        .game
        .items
        .iter()
        .map(|item| {
            let bb = item.bb();
            (item.item_type(), bb.x + bb.w / 2.0, bb.y + bb.h)
        })
        .collect();
    let expected = [
        (ItemType::Box, 3.5),
        (ItemType::SmallStone, 5.5),
        (ItemType::LargeStone, 7.5),
        (ItemType::Coin, 8.5),
    ];
    assert_eq!(
        items.len(),
        expected.len(),
        "only the placed items: {items:?}"
    );
    for ((kind, x, bottom), (expected_kind, expected_x)) in items.iter().zip(expected) {
        assert_eq!(*kind, expected_kind, "{items:?}");
        assert!((x - expected_x).abs() < 0.01, "{kind:?} at x {x}");
        assert!(
            (bottom - 3.0).abs() < 0.01,
            "{kind:?} should stand on the floor, bottom {bottom}"
        );
    }
}

/// An empty room for item tests: the floor's top is at y = 4.
const ITEM_ROOM: &[&str] = &[
    "##############", //
    "#............#", //
    "#............#", //
    "#............#", //
    "##############", //
];

/// The player standing at `player_x` with the box, and a large stone with its
/// center at `stone_x`, both on the floor.
fn player_and_stone(player_x: f32, stone_x: f32) -> Sim {
    player_and_item(ItemType::LargeStone, player_x, stone_x)
}

/// The player standing at `player_x` with the box, and an item of `kind` with
/// its center at `item_x`, both on the floor.
fn player_and_item(kind: ItemType, player_x: f32, item_x: f32) -> Sim {
    Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, ITEM_ROOM))
            .player_pos(player_x, 3.0)
            .item(kind, item_x, 3.5),
    )
}

fn stone_x(sim: &Sim) -> f32 {
    item_x(sim, ItemType::LargeStone)
}

/// The x of the (only) item of `kind`.
fn item_x(sim: &Sim, kind: ItemType) -> f32 {
    sim.game
        .items
        .iter()
        .find(|i| i.item_type() == kind)
        .expect("the item")
        .bb()
        .x
}

/// Drops the box (just in front of the player), faces `face` and swings
/// once (which also breaks the box). Returns how far the stone moved.
fn swing_next_to_stone(player_x: f32, stone_x_center: f32, face: Key) -> f32 {
    swing_next_to(ItemType::LargeStone, player_x, stone_x_center, face)
}

/// Like `swing_next_to_stone`, with an item of `kind`.
fn swing_next_to(kind: ItemType, player_x: f32, item_x_center: f32, face: Key) -> f32 {
    let mut sim = player_and_item(kind, player_x, item_x_center);
    sim.run(30);
    sim.press(Key::Down)
        .tap(Key::Swing)
        .release(Key::Down)
        .run(30);
    sim.tap(face).run(10);
    let x0 = item_x(&sim, kind);
    sim.tap(Key::Swing).run(60);
    item_x(&sim, kind) - x0
}

fn swinging_at_a_stone_knocks_it_slightly_away() {
    // The player is 9 px wide; the stone 8 px. Half a tile of gap either way.
    let moved = swing_next_to_stone(5.0, 5.0 + 0.5625 + 0.75, Key::Right);
    assert!((0.1..0.8).contains(&moved), "knocked right {moved} tiles");
    let moved = swing_next_to_stone(5.0, 5.0 - 0.75, Key::Left);
    assert!(
        (0.1..0.8).contains(&-moved),
        "knocked left {} tiles",
        -moved
    );
}

fn a_stone_out_of_reach_is_not_knocked() {
    let moved = swing_next_to_stone(3.0, 7.0, Key::Right);
    assert_eq!(moved, 0.0);
}

/// Throws the box (facing `face`) at a stone and returns how far it moved.
fn throw_box_at_stone(player_x: f32, stone_x_center: f32, face: Key) -> f32 {
    let mut sim = player_and_stone(player_x, stone_x_center);
    sim.run(30);
    sim.tap(face).run(10);
    let x0 = stone_x(&sim);
    sim.tap(Key::Swing).run(90);
    stone_x(&sim) - x0
}

fn a_thrown_item_knocks_the_item_it_hits() {
    let moved = throw_box_at_stone(2.0, 5.0, Key::Right);
    assert!(moved > 0.2, "knocked right {moved} tiles");
    let moved = throw_box_at_stone(11.0, 8.0, Key::Left);
    assert!(-moved > 0.2, "knocked left {} tiles", -moved);
}

fn items_lying_together_dont_knock_each_other() {
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, ITEM_ROOM))
            .player_pos(1.0, 3.0)
            .item(ItemType::LargeStone, 6.0, 3.5)
            .item(ItemType::SmallStone, 6.3, 3.5),
    );
    let xs = |sim: &Sim| -> Vec<f32> { sim.game.items.iter().map(|i| i.bb().x).collect() };
    let before = xs(&sim);
    sim.run(120);
    assert_eq!(xs(&sim), before);
}

fn the_swing_knocks_a_small_stone_further_than_a_large_one() {
    // Measured: small 0.68 tiles, large 0.26.
    for (face, gap) in [(Key::Right, 0.5625 + 0.75), (Key::Left, -0.75)] {
        let small = swing_next_to(ItemType::SmallStone, 5.0, 5.0 + gap, face).abs();
        let large = swing_next_to(ItemType::LargeStone, 5.0, 5.0 + gap, face).abs();
        let msg = format!("{face:?}: small {small}, large {large}");
        assert!(large > 0.1 && small > large * 2.0, "{msg}");
    }
}

/// A long empty room for throwing: the floor's top is at y = 7.
const THROW_ROOM: &[&str] = &[
    "##############################", //
    "#............................#", //
    "#............................#", //
    "#............................#", //
    "#............................#", //
    "#............................#", //
    "#............................#", //
    "##############################", //
];
const THROW_ROOM_WIDTH: f32 = 30.0;
const PLAYER_W: f32 = 9.0 / 16.0;

/// The player carrying `carried`, standing `PLAYER_W` + 1.4 tiles from a wall
/// and facing away from it (`face`), with `items` placed at (distance ahead of
/// the player's center, height above the floor).
fn throw_sim(carried: ItemType, face: Key, items: &[(ItemType, f32, f32)]) -> Sim {
    let (player_center, ahead) = match face {
        Key::Right => (2.0 + PLAYER_W / 2.0, 1.0),
        _ => (THROW_ROOM_WIDTH - 2.0 - PLAYER_W / 2.0, -1.0),
    };
    let mut builder = Game::builder()
        .single_room(Room::from_ascii(0, 0, THROW_ROOM))
        .player_pos(player_center - PLAYER_W / 2.0, 6.0)
        .carried_item(carried);
    for &(kind, dist, height) in items {
        builder = builder.item(kind, player_center + ahead * dist, 7.0 - height);
    }
    let mut sim = Sim::from_builder(builder);
    sim.run(30);
    sim.tap(face).run(10);
    sim
}

/// How far ahead (`face`) of the player's start an item is.
fn ahead(item_x: f32, face: Key) -> f32 {
    let center = match face {
        Key::Right => 2.0 + PLAYER_W / 2.0,
        _ => THROW_ROOM_WIDTH - 2.0 - PLAYER_W / 2.0,
    };
    match face {
        Key::Right => item_x - center,
        _ => center - item_x,
    }
}

fn count(sim: &Sim, kind: ItemType) -> usize {
    sim.game
        .items
        .iter()
        .filter(|i| i.item_type() == kind)
        .count()
}

/// Throws `kind` (holding Up if `up`) and returns how far ahead it lands.
fn throw_distance(kind: ItemType, face: Key, up: bool) -> f32 {
    let mut sim = throw_sim(kind, face, &[]);
    if up {
        sim.press(Key::Up);
    }
    sim.tap(Key::Swing).release(Key::Up).run(240);
    let item = &sim.game.items[0];
    assert_eq!(item.bb().vx, 0.0, "{kind:?} still moving");
    ahead(item.bb().center().x, face)
}

fn light_items_are_thrown_further_than_heavy_ones() {
    // Measured (tiles): 5.2 / 3.7 / 1.9, and holding Up 11.9 / 8.4 / 3.2.
    for face in [Key::Right, Key::Left] {
        for up in [false, true] {
            let small = throw_distance(ItemType::SmallStone, face, up);
            let crate_ = throw_distance(ItemType::Box, face, up);
            let large = throw_distance(ItemType::LargeStone, face, up);
            let msg = format!("{face:?}, up {up}: small {small}, crate {crate_}, large {large}");
            assert!(small > crate_ * 1.2 && crate_ > large * 1.6, "{msg}");
        }
    }
}

/// Throws `thrown` at an item of `target` lying `dist` tiles ahead. Returns
/// how far ahead the target and the thrown item end up.
fn throw_at(thrown: ItemType, target: ItemType, dist: f32, face: Key) -> (f32, f32) {
    let mut sim = throw_sim(thrown, face, &[(target, dist, 0.3)]);
    sim.tap(Key::Swing).run(240);
    let target_x = sim.game.items[0].bb().center().x;
    let thrown_x = sim.game.items[1].bb().center().x;
    (ahead(target_x, face), ahead(thrown_x, face))
}

fn a_heavy_stone_knocks_a_light_one_far_and_keeps_going() {
    // Measured: the small stone moves 1.6 tiles; the large one lands at 1.6
    // instead of 1.9.
    for face in [Key::Right, Key::Left] {
        let free = throw_distance(ItemType::LargeStone, face, false);
        let (small, large) = throw_at(ItemType::LargeStone, ItemType::SmallStone, 1.5, face);
        let msg = format!("{face:?}: free {free}, small at {small}, large at {large}");
        assert!(small - 1.5 > 1.0, "small stone knocked far; {msg}");
        assert!(large > free * 0.75, "large stone kept going; {msg}");
    }
}

fn a_light_stone_barely_moves_a_heavy_one() {
    // Measured: the large stone moves 0.66 tiles; the small one lands at 2.6
    // instead of 5.2.
    for face in [Key::Right, Key::Left] {
        let free = throw_distance(ItemType::SmallStone, face, false);
        let (large, small) = throw_at(ItemType::SmallStone, ItemType::LargeStone, 3.0, face);
        let msg = format!("{face:?}: free {free}, large at {large}, small at {small}");
        assert!(
            (0.1..1.0).contains(&(large - 3.0)),
            "large stone moved; {msg}"
        );
        assert!(small < free * 0.6, "small stone stopped; {msg}");
    }
}

/// The coins' average distance ahead.
fn coins_ahead(sim: &Sim, face: Key) -> f32 {
    let coins: Vec<f32> = (sim.game.items.iter())
        .filter(|i| i.item_type() == ItemType::Coin)
        .map(|i| ahead(i.bb().center().x, face))
        .collect();
    coins.iter().sum::<f32>() / coins.len() as f32
}

fn a_thrown_stone_breaks_a_crate() {
    for face in [Key::Right, Key::Left] {
        for stone in [ItemType::SmallStone, ItemType::LargeStone] {
            let mut sim = throw_sim(stone, face, &[(ItemType::Box, 1.5, 0.3)]);
            sim.clear_sounds().tap(Key::Swing).run(60);
            let msg = format!("{face:?}, {stone:?}");
            assert_eq!(count(&sim, ItemType::Box), 0, "{msg}");
            assert!(count(&sim, ItemType::Coin) >= 3, "{msg}");
            assert_eq!(sim.sounds(), vec![Sound::Throw, Sound::Clink], "{msg}");
            let coins = coins_ahead(&sim, face);
            assert!(coins > 1.5, "{msg}: coins flew on, to {coins}");
        }
    }
}

fn a_thrown_crate_breaks_a_crate_and_itself() {
    for face in [Key::Right, Key::Left] {
        let mut sim = throw_sim(ItemType::Box, face, &[(ItemType::Box, 1.5, 0.3)]);
        sim.tap(Key::Swing).run(60);
        assert_eq!(count(&sim, ItemType::Box), 0, "{face:?}");
        assert!(count(&sim, ItemType::Coin) >= 6, "{face:?}");
    }
}

fn a_stone_falling_on_a_crate_breaks_it_only_from_high_up() {
    // Measured: 1.6 tiles (between their bottoms) doesn't break it, 1.8 does.
    for stone in [ItemType::SmallStone, ItemType::LargeStone] {
        for (height, breaks) in [(1.4, false), (2.0, true)] {
            let items = [(ItemType::Box, 5.0, 0.3), (stone, 5.0, 0.3 + height)];
            let mut sim = throw_sim(ItemType::Box, Key::Right, &items);
            sim.run(120);
            let crates = count(&sim, ItemType::Box);
            assert_eq!(crates == 0, breaks, "{stone:?} from {height}");
        }
    }
}

fn an_item_dropped_on_a_crate_does_not_break_it() {
    for stone in [ItemType::SmallStone, ItemType::LargeStone] {
        let mut sim = throw_sim(stone, Key::Right, &[(ItemType::Box, 0.0, 0.3)]);
        sim.press(Key::Down)
            .tap(Key::Swing)
            .release(Key::Down)
            .run(60);
        assert_eq!(count(&sim, ItemType::Box), 1, "{stone:?}");
    }
}

/// Throws `kind`, after running right for a while if `run` and jumping if
/// `jump` (thrown 4 ticks into the jump, still rising), in a room tall
/// enough for any throw. Holds Up for the throw if `up`. Returns how high it
/// rose and how far right it landed from where it was thrown.
fn moving_throw(kind: ItemType, run: bool, jump: bool, up: bool) -> (f32, f32) {
    let mut rows = vec!["##############################"];
    rows.extend(std::iter::repeat_n("#............................#", 20));
    rows.push("##############################");
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(Room::from_ascii(0, 0, &rows))
            .player_pos(2.0, 20.0)
            .carried_item(kind),
    );
    sim.run(30);
    if run {
        sim.press(Key::Right).run(30);
    }
    if jump {
        sim.press(Key::Jump).run(4);
    }
    if up {
        sim.press(Key::Up);
    }
    sim.tap(Key::Swing)
        .release(Key::Up)
        .release(Key::Jump)
        .release(Key::Right);
    let start = *sim.game.items[0].bb();
    let mut top = start.y;
    for _ in 0..300 {
        sim.run(1);
        top = top.min(sim.game.items[0].bb().y);
    }
    (start.y - top, sim.game.items[0].bb().x - start.x)
}

fn jumping_adds_little_to_a_large_stone_thrown_up() {
    // Measured rises (tiles), standing / jumping: small stone 3.8 / 9.0,
    // crate 2.6 / 7.1, large stone 0.9 / 1.5 (3.9 when it took the whole
    // jump speed).
    let (crate_jump, _) = moving_throw(ItemType::Box, false, true, true);
    let (large_stand, _) = moving_throw(ItemType::LargeStone, false, false, true);
    let (large_jump, _) = moving_throw(ItemType::LargeStone, false, true, true);
    let msg = format!("large {large_stand} / {large_jump}, crate jumping {crate_jump}");
    assert!(
        large_jump > large_stand,
        "the jump still helps a bit; {msg}"
    );
    assert!(large_jump < large_stand + 1.0, "but not much; {msg}");
    assert!(large_jump < crate_jump * 0.3, "{msg}");
}

fn running_adds_little_to_a_large_stone_thrown_forward() {
    // Measured: running adds 1.5 tiles to a crate's throw, 0.4 to a large
    // stone's (1.3 when it took the whole running speed).
    let gain =
        |kind| moving_throw(kind, true, false, false).1 - moving_throw(kind, false, false, false).1;
    let crate_gain = gain(ItemType::Box);
    let large_gain = gain(ItemType::LargeStone);
    let msg = format!("running adds: crate {crate_gain}, large stone {large_gain}");
    assert!(large_gain > 0.0 && large_gain < crate_gain * 0.4, "{msg}");
}

/// A flipped room (`Room::flipped`) plays mirrored: its enemies start facing
/// the other way too (the worm starts walking left in the room as drawn).
fn a_flipped_room_plays_mirrored() {
    let rows = ["############", "#S...w.....#", "############"];
    let worm_x = |room: Room| {
        let mut sim = Sim::from_builder(Game::builder().seed(1).single_room(room));
        sim.run(120);
        let bb = sim.game.enemies[0].bb();
        (bb.x, bb.w)
    };
    let (x, w) = worm_x(Room::from_ascii(0, 0, &rows));
    let (flipped_x, _) = worm_x(Room::from_ascii(0, 0, &rows).flipped());
    assert!(x < 5.0, "the worm walks left first: {x}");
    let mirrored = mirror_x(x, w, 12.0, Key::Left);
    // Many small steps from other starting points round differently.
    assert!(
        (flipped_x - mirrored).abs() < 1e-4,
        "{flipped_x} vs {mirrored}"
    );
}
