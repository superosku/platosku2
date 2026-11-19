//! Spikes: landing on them kills the player and enemies; standing, walking
//! and climbing in them is safe. The rule itself is
//! `state::spikes::lands_on_spikes` (unit-tested there); these check it in
//! the game.
//!
//! Most scenes are a room whose floor (row 7) has spike pits (`A`) one tile
//! deep: the floor is at y 7, the spike tips at 7.5 and the pit's bottom at 8.

use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::game_state::{Game, GameBuilder};
use platosku2::state::item::ItemType;
use platosku2::state::map_like::Room;
use platosku2::state::player::PlayerState;

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;
/// The player's y standing on the floor at y 7 (just above it: exactly on
/// it would count as stuck in it).
const ON_FLOOR_Y: f32 = 7.0 - PLAYER_H - 0.0001;
/// The player's y standing on the bottom of a pit (y 8).
const IN_PIT_Y: f32 = 8.0 - PLAYER_H - 0.0001;

/// A pit two tiles wide at x 8-10.
const PIT2: &str = "########AA##########";
/// A pit three tiles wide at x 8-11.
const PIT3: &str = "########AAA#########";
const SOLID: &str = "####################";

/// A 20 x 9 room: a stone border, `above` as the rows just above the floor
/// (the last one is row 6; open space if empty), `floor` (20 characters) as
/// row 7 and stone below.
fn room_rows(above: &[&str], floor: &str) -> Vec<String> {
    let mut rows = vec![SOLID.to_string()];
    for _ in 0..(6 - above.len()) {
        rows.push("#..................#".to_string());
    }
    rows.extend(above.iter().map(|r| r.to_string()));
    rows.push(floor.to_string());
    rows.push(SOLID.to_string());
    rows
}

/// A game in the room `rows` with the player at `(x, y)` and no random items.
fn builder(rows: &[String], x: f32, y: f32) -> GameBuilder {
    let rows: Vec<&str> = rows.iter().map(|r| r.as_str()).collect();
    Game::builder()
        .single_room(Room::from_ascii(0, 0, &rows))
        .random_items(false)
        .player_pos(x, y)
}

fn sim_in(rows: &[String], x: f32, y: f32) -> Sim {
    Sim::from_builder(builder(rows, x, y))
}

/// The player at `(x, y)` in a room with `floor` as its floor row.
fn sim_on(floor: &str, x: f32, y: f32) -> Sim {
    sim_in(&room_rows(&[], floor), x, y)
}

fn is_dead(game: &Game) -> bool {
    matches!(game.player.state(), PlayerState::Dead)
}

fn dead(sim: &Sim) -> bool {
    is_dead(&sim.game)
}

fn feet(sim: &Sim) -> f32 {
    sim.player().bb.y + sim.player().bb.h
}

/// Runs until the player is on the ground or dead, then lets go of every key.
fn land(sim: &mut Sim) {
    sim.run_until(120, |g| g.player.is_on_ground() || is_dead(g));
    sim.release_all();
}

fn walking_into_a_spike_pit_kills_from_both_sides() {
    for (key, x) in [(Key::Right, 5.0), (Key::Left, 12.0)] {
        let mut sim = sim_on(PIT2, x, ON_FLOOR_Y);
        assert!(sim.player().health.current > 1);
        sim.press(key);
        sim.run_until(120, is_dead)
            .unwrap_or_else(|| panic!("{key:?}: walking into the pit should kill"));
        assert_eq!(sim.player().health.current, 0, "{key:?}: no health left");
        assert!(sim.sounds().contains(&Sound::PlayerHit), "{key:?}");
        assert_eq!(sim.player().ticks_since_hurt, Some(0), "the heart pops");
        assert!(
            feet(&sim) > 7.5,
            "{key:?}: dies in the spikes: {}",
            feet(&sim)
        );
    }
}

/// From the top of a tall shaft the player falls faster per tick than the
/// spikes are high, and still can't fall through them.
fn a_fast_fall_onto_spikes_kills() {
    let mut rows = vec!["###".to_string()];
    rows.extend((0..40).map(|_| "#.#".to_string()));
    rows.push("#A#".to_string());
    rows.push("###".to_string());
    let mut sim = sim_in(&rows, 1.2, 1.0);
    let mut fastest: f32 = 0.0;
    for _ in 0..300 {
        if dead(&sim) {
            break;
        }
        fastest = fastest.max(sim.player().bb.vy);
        sim.run(1);
    }
    assert!(dead(&sim), "the long fall should end on the spikes");
    assert!(
        fastest > 0.5,
        "faster than the spikes are high (0.5 tiles per tick): {fastest}"
    );
    assert!(
        feet(&sim) > 41.5,
        "dies in the spikes: feet at {}",
        feet(&sim)
    );
}

/// Stands at `x` left (or right) of `PIT2`, then a full jump towards the
/// other side, holding the direction until landing. Returns the sim a second
/// later and the player's x on landing.
fn jump_over_pit2(x: f32, key: Key) -> (Sim, f32) {
    let mut sim = sim_on(PIT2, x, ON_FLOOR_Y);
    sim.run(10);
    sim.press(key).press(Key::Jump).run(15).release(Key::Jump);
    land(&mut sim);
    let landed_x = sim.player().bb.x;
    sim.run(60);
    (sim, landed_x)
}

// The start positions of these jumps are measured: from 6.375 the player
// lands on the far ledge with its edge about 1 px over it; one pixel further
// back (6.3125) it falls short by under a pixel. Leftwards the same from
// 11.0625 and 11.125.

fn a_jump_that_barely_misses_the_far_ledge_kills() {
    // Rightwards: the far wall is at x 10.
    let (sim, landed_x) = jump_over_pit2(6.3125, Key::Right);
    assert!(dead(&sim), "falls short of the right ledge");
    let right = landed_x + PLAYER_W;
    assert!(10.0 - right < PX, "short by less than a pixel: {right}");
    // Leftwards: the far wall is at x 8.
    let (sim, landed_x) = jump_over_pit2(11.125, Key::Left);
    assert!(dead(&sim), "falls short of the left ledge");
    assert!(
        landed_x - 8.0 < PX,
        "short by less than a pixel: {landed_x}"
    );
}

fn a_jump_that_barely_clears_the_far_ledge_survives() {
    let (sim, landed_x) = jump_over_pit2(6.375, Key::Right);
    assert!(!dead(&sim), "clears the pit to the right");
    let right = landed_x + PLAYER_W;
    assert!(
        (10.0..10.0 + 1.5 * PX).contains(&right),
        "lands on the very edge: {right}"
    );
    assert!((feet(&sim) - 7.0).abs() < 0.01, "on the ledge");

    let (sim, landed_x) = jump_over_pit2(11.0625, Key::Left);
    assert!(!dead(&sim), "clears the pit to the left");
    assert!(
        (8.0 - 1.5 * PX..8.0).contains(&landed_x),
        "lands on the very edge: {landed_x}"
    );
    assert!((feet(&sim) - 7.0).abs() < 0.01, "on the ledge");
}

/// A 3-wide pit can be jumped from a standing start at its edge.
fn a_three_wide_pit_can_be_jumped() {
    for (key, x) in [(Key::Right, 8.0 - PLAYER_W), (Key::Left, 11.0)] {
        let mut sim = sim_on(PIT3, x, ON_FLOOR_Y);
        sim.run(10);
        sim.press(key).press(Key::Jump).run(15).release(Key::Jump);
        land(&mut sim);
        sim.run(30);
        assert!(!dead(&sim), "{key:?}: jumps over the 3-wide pit");
        assert!((feet(&sim) - 7.0).abs() < 0.01, "{key:?}: on the far ledge");
    }
}

/// Dropping straight down at the pit's edge: a box that still overlaps the
/// ledge lands on it; one pixel further and the player falls in. (Physics
/// counts a right edge exactly on a tile's left edge as touching it, so on the
/// right ledge "0 px over" still lands.)
fn grazing_the_edge_of_a_pit() {
    let drop = |x: f32| {
        let mut sim = sim_on(PIT2, x, 3.0);
        sim.run(90);
        sim
    };
    // The left ledge ends at x 8.
    let sim = drop(8.0 - PX);
    assert!(!dead(&sim), "1 px on the left ledge: safe");
    assert!((feet(&sim) - 7.0).abs() < 0.01);
    assert!(dead(&drop(8.0)), "fully over the pit: dies");
    // The right ledge starts at x 10.
    let sim = drop(10.0 - PLAYER_W);
    assert!(!dead(&sim), "right edge on the right ledge's edge: safe");
    assert!((feet(&sim) - 7.0).abs() < 0.01);
    assert!(dead(&drop(10.0 - PLAYER_W - PX)), "1 px into the pit: dies");
}

/// Spikes on top of the floor (not in a pit): the box must reach more than a
/// pixel into the spike tile (x 8-9) to land on them.
fn landing_on_the_edge_of_spikes_on_the_floor() {
    let rows = room_rows(&["#.......A..........#"], SOLID);
    let drop = |x: f32| {
        let mut sim = sim_in(&rows, x, 3.0);
        sim.run(90);
        dead(&sim)
    };
    assert!(!drop(8.0 - PLAYER_W + PX), "left, 1 px in: safe");
    assert!(drop(8.0 - PLAYER_W + 2.0 * PX), "left, 2 px in: dies");
    assert!(!drop(9.0 - PX), "right, 1 px in: safe");
    assert!(drop(9.0 - 2.0 * PX), "right, 2 px in: dies");
}

/// Standing, walking, crouching and swinging on the bottom of a spike pit
/// are safe, and so is jumping out of it.
fn standing_and_walking_in_spikes_is_safe() {
    for key in [Key::Right, Key::Left] {
        let mut sim = sim_on(PIT3, 9.2, IN_PIT_Y);
        sim.run(30);
        assert!(!dead(&sim), "standing in the pit");
        sim.press(Key::Left).run(40).release_all();
        sim.press(Key::Right).run(40).release_all();
        sim.press(Key::Down).run(20).release_all();
        sim.tap(Key::Swing).run(20);
        sim.press(Key::Left).run(20).release_all();
        assert!(!dead(&sim), "walking, crouching and swinging in the pit");
        assert!(feet(&sim) > 7.9, "still in the pit");

        // Jump out onto the ledge.
        sim.press(key).press(Key::Jump).run(15).release(Key::Jump);
        land(&mut sim);
        sim.run(30);
        assert!(!dead(&sim), "{key:?}: jumping out of the pit is safe");
        assert!((feet(&sim) - 7.0).abs() < 0.01, "{key:?}: on the ledge");
    }
}

/// Walking along the floor through spikes on top of it is safe.
fn walking_through_spikes_on_the_floor_is_safe() {
    let rows = room_rows(&["#......AAA.........#"], SOLID);
    for (key, x) in [(Key::Right, 4.0), (Key::Left, 12.0)] {
        let mut sim = sim_in(&rows, x, ON_FLOOR_Y);
        sim.press(key).run(150);
        assert!(!dead(&sim), "{key:?}: walked through the spikes");
        let cx = sim.player().bb.x + PLAYER_W / 2.0;
        assert!(!(6.0..11.0).contains(&cx), "{key:?}: got past them: {cx}");
    }
}

/// The rule only looks at falling, so a jump straight up in a pit lands back
/// on the spikes.
fn jumping_straight_up_in_a_pit_lands_back_on_the_spikes() {
    let mut sim = sim_on(PIT3, 9.2, IN_PIT_Y);
    sim.run(10);
    sim.tap(Key::Jump);
    sim.run_until(120, is_dead)
        .expect("landing back in the pit kills");
}

/// A ladder from above the floor down into a pit with ladder-spikes (`L`)
/// at x 8.
fn ladder_rows() -> Vec<String> {
    room_rows(
        &[
            "#.......H..........#",
            "#.......H..........#",
            "#.......H..........#",
        ],
        "########L###########",
    )
}

/// The player grabs the ladder in the air, at about y 4.2.
fn sim_on_ladder() -> Sim {
    let mut sim = sim_in(&ladder_rows(), 8.2, 4.2);
    sim.press(Key::Up).run(2).release_all();
    assert!(matches!(sim.player().state(), PlayerState::OnLadder));
    sim
}

fn climbing_down_a_ladder_into_spikes_is_safe() {
    let mut sim = sim_on_ladder();
    sim.press(Key::Down).run(120).release_all();
    sim.run(30);
    assert!(!dead(&sim), "climbing down into the spikes is safe");
    assert!(feet(&sim) > 7.9, "at the bottom of the pit: {}", feet(&sim));
    // And back up.
    sim.press(Key::Up).run(120).release_all();
    assert!(!dead(&sim));
    assert!(feet(&sim) < 7.0, "climbed back out: {}", feet(&sim));
}

fn jumping_off_a_ladder_onto_spikes_kills() {
    let mut sim = sim_on_ladder();
    sim.tap(Key::Jump);
    assert!(matches!(sim.player().state(), PlayerState::Normal));
    sim.run_until(120, is_dead)
        .expect("falling off the ladder onto the spikes kills");
    assert!(feet(&sim) > 7.5);
}

/// Spikes kill even right after a hit, while the player is immune.
fn spikes_kill_through_immunity() {
    // A large stone falls on the player's head next to the pit; then they
    // walk into it.
    let x = 6.0;
    let mut sim = Sim::from_builder(builder(&room_rows(&[], PIT2), x, ON_FLOOR_Y).item(
        ItemType::LargeStone,
        x + PLAYER_W / 2.0,
        3.0,
    ));
    let full = sim.player().health.current;
    sim.run_until(120, |g| g.player.health.current < full)
        .expect("the stone hurts");
    sim.press(Key::Right);
    let mut immune_before_death = false;
    for _ in 0..60 {
        immune_before_death = !sim.player().can_be_hit();
        sim.run(1);
        if dead(&sim) {
            break;
        }
    }
    assert!(dead(&sim), "the spikes kill through immunity");
    assert!(
        immune_before_death,
        "still immune when landing on the spikes"
    );
    assert_eq!(sim.player().health.current, 0);
}

/// A slime on a pillar between two wide spike pits: whichever way it jumps
/// (seeds 0-3), it lands on spikes and dies. The player waits in the corner.
fn a_slime_jumping_onto_spikes_dies() {
    let rows = room_rows(&["#.........s........#"], "##AAAAAAAA#AAAAAAA##");
    for seed in 0..4 {
        let mut sim = Sim::from_builder(builder(&rows, 1.1, ON_FLOOR_Y).seed(seed));
        assert_eq!(sim.game.enemies.len(), 1);
        sim.run(30);
        assert_eq!(sim.game.enemies.len(), 1, "safe on its pillar");
        sim.run_until(600, |g| g.enemies.is_empty())
            .unwrap_or_else(|| panic!("seed {seed}: the slime should die on the spikes"));
        assert!(sim.sounds().contains(&Sound::EnemyHit));
        assert!(!dead(&sim), "the player is safe");
    }
}

/// A bat in a narrow shaft with spikes at the bottom flies into them, whichever
/// way it starts flying (seeds 0-3).
fn a_bat_flying_into_spikes_dies() {
    let rows: Vec<String> = [
        SOLID,
        "#.###########b######",
        "#.###########.######",
        "#.###########.######",
        "#.###########.######",
        "#.###########.######",
        "#.###########A######",
        SOLID,
    ]
    .iter()
    .map(|r| r.to_string())
    .collect();
    for seed in 0..4 {
        let mut sim = Sim::from_builder(builder(&rows, 1.1, ON_FLOOR_Y).seed(seed));
        assert_eq!(sim.game.enemies.len(), 1);
        sim.run_until(3000, |g| g.enemies.is_empty())
            .unwrap_or_else(|| panic!("seed {seed}: the bat should die on the spikes"));
    }
}

/// A worm crawls through spikes on top of the floor without harm.
fn a_worm_crawling_through_spikes_lives() {
    // The worm starts at x 12 and crawls left, over the spikes at x 7-10.
    let rows = room_rows(&["#......AAA..w......#"], SOLID);
    let mut sim = sim_in(&rows, 17.0, ON_FLOOR_Y);
    sim.run(700);
    assert_eq!(sim.game.enemies.len(), 1, "the worm lives");
    let worm = *sim.game.enemies[0].bb();
    assert!(worm.x < 6.5, "it got past the spikes: {worm:?}");
}

/// A worm crawling into a spike pit falls onto the spikes and dies.
fn a_worm_crawling_into_a_spike_pit_dies() {
    let rows = room_rows(&["#...........w......#"], "#######AA###########");
    let mut sim = sim_in(&rows, 17.0, ON_FLOOR_Y);
    sim.run_until(600, |g| g.enemies.is_empty())
        .expect("the worm falls into the pit and dies");
}

/// Items fall into a spike pit and rest on its bottom.
fn items_rest_in_a_spike_pit() {
    let mut sim = Sim::from_builder(
        builder(&room_rows(&[], PIT3), 3.0, ON_FLOOR_Y)
            .item(ItemType::SmallStone, 8.5, 3.0)
            .item(ItemType::LargeStone, 9.5, 3.0)
            .item(ItemType::Box, 10.5, 3.0),
    );
    sim.run(180);
    assert_eq!(sim.game.items.len(), 3, "nothing breaks or disappears");
    for item in &sim.game.items {
        let bb = item.bb();
        assert!(
            (bb.y + bb.h - 8.0).abs() < 0.01,
            "{:?} rests on the bottom of the pit: {bb:?}",
            item.item_type()
        );
        assert_eq!(bb.vy, 0.0);
    }
    assert!(!dead(&sim));
}

pub fn tests() -> crate::TestList {
    crate::tests![
        walking_into_a_spike_pit_kills_from_both_sides,
        a_fast_fall_onto_spikes_kills,
        a_jump_that_barely_misses_the_far_ledge_kills,
        a_jump_that_barely_clears_the_far_ledge_survives,
        a_three_wide_pit_can_be_jumped,
        grazing_the_edge_of_a_pit,
        landing_on_the_edge_of_spikes_on_the_floor,
        standing_and_walking_in_spikes_is_safe,
        walking_through_spikes_on_the_floor_is_safe,
        jumping_straight_up_in_a_pit_lands_back_on_the_spikes,
        climbing_down_a_ladder_into_spikes_is_safe,
        jumping_off_a_ladder_onto_spikes_kills,
        spikes_kill_through_immunity,
        a_slime_jumping_onto_spikes_dies,
        a_bat_flying_into_spikes_dies,
        a_worm_crawling_through_spikes_lives,
        a_worm_crawling_into_a_spike_pit_dies,
        items_rest_in_a_spike_pit,
    ]
}
