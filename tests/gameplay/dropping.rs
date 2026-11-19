//! Dropping the carried item (Down + swing on the ground): it starts where it
//! is drawn on the player (held in front, its back edge `HELD_ITEM_BACK_PX`
//! behind their front edge) and gets a little push forward (`DROP_FORWARD_VX`), so it lands
//! a few pixels ahead of where it was held.

use platosku2::sim::{Key, Sim};
use platosku2::sound_handler::Sound;
use platosku2::state::draw::{DrawItem, DrawList};
use platosku2::state::game_state::Game;
use platosku2::state::item::ItemType;
use platosku2::state::map_like::{MapLike, Room};
use platosku2::state::player::{HELD_ITEM_BACK_PX, HELD_ITEM_BOTTOM_PX};

const PX: f32 = 1.0 / 16.0;
const PLAYER_W: f32 = 9.0 * PX;
const PLAYER_H: f32 = 13.0 * PX;

/// The items the player can carry.
const DROPPABLE: [ItemType; 3] = [ItemType::SmallStone, ItemType::LargeStone, ItemType::Box];

/// `rows` as is for facing right, mirrored for facing left.
fn room(rows: &[&str], dir: Key) -> Room {
    let rows: Vec<String> = rows
        .iter()
        .map(|r| match dir {
            Key::Right => r.to_string(),
            _ => r.chars().rev().collect(),
        })
        .collect();
    let rows: Vec<&str> = rows.iter().map(|r| r.as_str()).collect();
    Room::from_ascii(0, 0, &rows)
}

/// +1 facing right, -1 facing left.
fn sign(dir: Key) -> f32 {
    if dir == Key::Right { 1.0 } else { -1.0 }
}

/// A sim in `room` with the player's top-left at `(x, y)` carrying `item`,
/// settled and facing `dir`. The player starts a little higher and falls onto
/// the floor, so they rest on it the way the game puts them (a box exactly
/// on a tile edge counts as inside the tile).
fn sim_facing(room: Room, x: f32, y: f32, item: ItemType, dir: Key) -> Sim {
    let mut sim = Sim::from_builder(
        Game::builder()
            .single_room(room)
            .random_items(false)
            .player_pos(x, y - 0.1)
            .carried_item(item),
    );
    sim.run(5);
    if dir != Key::Right {
        sim.tap(dir);
    }
    sim.run(30);
    sim
}

/// Where the carried item is drawn (its sprite's top-left).
fn held_pos(sim: &Sim) -> (f32, f32) {
    let mut out = DrawList::new();
    sim.player().draw(&mut out);
    out.items()
        .iter()
        .find_map(|d| match d {
            DrawItem::Sprite(s) if s.name != "character" => Some((s.x, s.y)),
            _ => None,
        })
        .expect("the carried item is drawn")
}

/// Crouches (as a player does before pressing X) and drops the item.
/// Returns where it was drawn on the tick before the drop.
fn drop_item(sim: &mut Sim) -> (f32, f32) {
    sim.clear_sounds().press(Key::Down).run(5);
    let held = held_pos(sim);
    sim.tap(Key::Swing).release(Key::Down);
    assert!(sim.player().item().is_none(), "dropped");
    held
}

const FLAT_ROOM: &[&str] = &[
    "################", //
    "#..............#", //
    "#..............#", //
    "#..............#", //
    "################", //
];

fn sim_on_flat_ground(item: ItemType, dir: Key) -> Sim {
    sim_facing(room(FLAT_ROOM, dir), 7.5, 4.0 - PLAYER_H, item, dir)
}

fn a_dropped_item_starts_where_it_was_held() {
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            let mut sim = sim_on_flat_ground(item, dir);
            let (hx, hy) = drop_item(&mut sim);
            // One tick of movement: DROP_FORWARD_VX forward and a little
            // gravity, so well under a pixel.
            let i = sim.game.items[0].bb();
            let (dx, dy) = ((i.x - hx) / PX, (i.y - hy) / PX);
            assert!(
                dx * sign(dir) > 0.0 && dx.abs() < 0.5,
                "{item:?} {dir:?}: moved {dx} px sideways on the drop tick"
            );
            assert!(
                (0.0..0.5).contains(&dy),
                "{item:?} {dir:?}: moved {dy} px down on the drop tick"
            );
        }
    }
}

/// Also when Down and X are pressed on the same tick (not crouching yet):
/// it starts where it was drawn while standing.
fn a_dropped_item_starts_where_it_was_held_without_crouching_first() {
    for dir in [Key::Right, Key::Left] {
        let mut sim = sim_on_flat_ground(ItemType::SmallStone, dir);
        let (hx, hy) = held_pos(&sim);
        sim.press(Key::Down).tap(Key::Swing).release(Key::Down);
        let i = sim.game.items[0].bb();
        let (dx, dy) = ((i.x - hx) / PX, (i.y - hy) / PX);
        assert!(
            dx.abs() < 0.5 && (0.0..0.5).contains(&dy),
            "{dir:?}: {dx}, {dy}"
        );
    }
}

fn a_dropped_item_lands_slightly_ahead_of_where_it_was_held() {
    // Measured (px forward from where it was held): it moves only while
    // falling to the floor and stops when it lands. Every item is held with
    // its bottom on the same line, so they all fall equally far.
    let px = 2.24;
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            let mut sim = sim_on_flat_ground(item, dir);
            let health = sim.player().health.current;
            let (hx, _) = drop_item(&mut sim);
            sim.run(60);
            let i = *sim.game.items[0].bb();
            assert_eq!(i.vx, 0.0, "{item:?} {dir:?}: stopped");
            let p = sim.player().bb;
            assert!(
                ((i.y + i.h) - (p.y + p.h)).abs() < 0.01,
                "{item:?} {dir:?}: on the floor"
            );
            let moved = (i.x - hx) / PX * sign(dir);
            assert!(
                (moved - px).abs() < 0.1,
                "{item:?} {dir:?}: moved {moved} px forward, expected {px}"
            );
            assert!(
                !sim.sounds().contains(&Sound::Throw),
                "{item:?}: a drop is silent"
            );
            assert_eq!(sim.player().health.current, health, "{item:?}: no harm");
        }
    }
}

/// A ledge (top at y = 3, its edge at x = 4) above a pit two tiles wide and
/// four deep. `X` is replaced by what's at the bottom of the pit.
const LEDGE_ROOM: &[&str] = &[
    "#########", //
    "#.......#", //
    "#.......#", //
    "####..###", //
    "####..###", //
    "####..###", //
    "####X.###", //
    "#########", //
];
const LEDGE_TOP: f32 = 3.0;

/// The player on the ledge, facing the pit with their front edge `over_px`
/// pixels out over the edge, carrying `item`; `pit` is at the bottom of the
/// pit.
fn sim_at_ledge(item: ItemType, dir: Key, over_px: f32, pit: char) -> Sim {
    let rows: Vec<String> = LEDGE_ROOM
        .iter()
        .map(|r| r.replace('X', &pit.to_string()))
        .collect();
    let rows: Vec<&str> = rows.iter().map(|r| r.as_str()).collect();
    // The mirrored ledge's edge is at x = 9 - 4.
    let front_over_edge = |sim: &Sim| {
        let p = sim.player().bb;
        let px = match dir {
            Key::Right => (p.x + p.w) - 4.0,
            _ => 5.0 - p.x,
        };
        px / PX
    };
    let start_x = |over_px: f32| match dir {
        Key::Right => 4.0 - PLAYER_W + over_px * PX,
        _ => 5.0 - over_px * PX,
    };
    let make = |x: f32| sim_facing(room(&rows, dir), x, LEDGE_TOP - PLAYER_H, item, dir);
    // Turning left moves the player a little: correct for that.
    let moved = front_over_edge(&make(start_x(over_px))) - over_px;
    let sim = make(start_x(over_px - moved));
    let at = front_over_edge(&sim);
    assert!(
        (at - over_px).abs() < 0.01,
        "the player stands {over_px} px over the edge, not {at}"
    );
    assert!(sim.player().is_on_ground(), "still on the ledge");
    sim
}

fn fell_into_the_pit(sim: &Sim) -> bool {
    sim.game.items[0].bb().y > LEDGE_TOP + 1.0
}

/// How far (px) the player's front edge must be out over the edge for a
/// dropped item to go over it, the same for every item and facing either way.
/// Measured: every item's back edge is held `HELD_ITEM_BACK_PX` behind the
/// player's front edge and drifts a couple of pixels while falling, so it
/// goes over with the player a pixel out.
const FALLS_OVER_FROM_PX: f32 = 1.0;

fn an_item_dropped_far_enough_out_over_a_ledge_falls_over_it() {
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            let over_px = FALLS_OVER_FROM_PX;
            let mut sim = sim_at_ledge(item, dir, over_px, '.');
            let health = sim.player().health.current;
            drop_item(&mut sim);
            sim.run(120);
            assert!(
                fell_into_the_pit(&sim),
                "{item:?} {dir:?} {over_px} px over the edge: should fall"
            );
            assert_eq!(sim.player().health.current, health, "{item:?}");
        }
    }
}

fn an_item_dropped_less_far_out_over_a_ledge_stays_on_it() {
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            let over_px = FALLS_OVER_FROM_PX - 0.5;
            let mut sim = sim_at_ledge(item, dir, over_px, '.');
            drop_item(&mut sim);
            sim.run(120);
            assert!(
                !fell_into_the_pit(&sim),
                "{item:?} {dir:?} {over_px} px over the edge: should stay"
            );
        }
    }
}

/// A large stone dropped over the ledge lands on a slime at the bottom of the
/// pit (it keeps its little push while falling: about 11 px over this 4-tile
/// fall).
fn a_large_stone_dropped_over_a_ledge_hurts_an_enemy_below() {
    for dir in [Key::Right, Key::Left] {
        let over_px = FALLS_OVER_FROM_PX;
        let mut sim = sim_at_ledge(ItemType::LargeStone, dir, over_px, 's');
        let health = sim.game.enemies[0].get_health().current;
        drop_item(&mut sim);
        sim.run(120);
        assert_eq!(
            sim.game.enemies[0].get_health().current,
            health - 1,
            "{dir:?}: the slime was hit"
        );
    }
}

const WALL_ROOM: &[&str] = &[
    "#######", //
    "#.....#", //
    "#.....#", //
    "#.....#", //
    "#######", //
];

/// Facing a wall the held item sticks into it (drawing only): its width minus
/// `HELD_ITEM_BACK_PX`, 2 px for a small stone and 5 px for a large stone or
/// a crate. A drop steps it back out of the wall, right against it, where it
/// stays. It can't hurt the player.
fn an_item_dropped_facing_a_wall_is_not_put_in_the_wall() {
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            // Walk into the far wall.
            let mut sim = sim_facing(room(WALL_ROOM, dir), 3.0, 4.0 - PLAYER_H, item, dir);
            sim.press(dir).run(60).release_all().run(20);
            let health = sim.player().health.current;
            let (hx, hy) = drop_item(&mut sim);
            let i = *sim.game.items[0].bb();
            let (dx, dy) = ((i.x - hx) / PX * sign(dir), (i.y - hy) / PX);
            let in_wall = i.w / PX - HELD_ITEM_BACK_PX;
            assert!(
                (dx + in_wall).abs() < 0.5 && dy.abs() < 0.5,
                "{item:?} {dir:?}: starts stepped back out of the wall: {dx}, {dy}"
            );
            for _ in 0..60 {
                let i = *sim.game.items[0].bb();
                assert!(
                    !sim.game.map.overlaps_solid(i.x, i.y, i.w, i.h),
                    "{item:?} {dir:?}: in the wall"
                );
                sim.run(1);
            }
            // It ends up against the wall.
            let i = *sim.game.items[0].bb();
            let gap = match dir {
                Key::Right => 6.0 - (i.x + i.w),
                _ => i.x - 1.0,
            } / PX;
            assert!(
                (0.0..0.5).contains(&gap),
                "{item:?} {dir:?}: {gap} px from the wall"
            );
            // Walking away from it doesn't hurt.
            let away = if dir == Key::Right {
                Key::Left
            } else {
                Key::Right
            };
            sim.press(away).run(30);
            assert_eq!(sim.player().health.current, health, "{item:?} {dir:?}");
        }
    }
}

/// The carried item is held in front of the player, mirrored when they turn:
/// its back edge `HELD_ITEM_BACK_PX` behind the player's front edge (the same
/// for every item, so wider ones stick out further) and its
/// bottom `HELD_ITEM_BOTTOM_PX` below the player's top, the same line for
/// every item (2 px lower crouching).
fn a_carried_item_is_held_in_front_of_the_player() {
    for item in DROPPABLE {
        for dir in [Key::Right, Key::Left] {
            let mut sim = sim_on_flat_ground(item, dir);
            let (w, h) = match item {
                ItemType::SmallStone => (5.0 * PX, 5.0 * PX),
                ItemType::LargeStone => (8.0 * PX, 8.0 * PX),
                _ => (8.0 * PX, 10.0 * PX),
            };
            let check = |sim: &Sim, lower_px: f32| {
                let p = sim.player().bb;
                let (x, y) = held_pos(sim);
                let back_behind = match dir {
                    Key::Right => (p.x + p.w) - x,
                    _ => (x + w) - p.x,
                } / PX;
                assert!(
                    (back_behind - HELD_ITEM_BACK_PX).abs() < 0.01,
                    "{item:?} {dir:?}: back edge {back_behind} px behind the player's front"
                );
                let front_past = match dir {
                    Key::Right => (x + w) - (p.x + p.w),
                    _ => p.x - x,
                } / PX;
                assert!(
                    (front_past - (w / PX - HELD_ITEM_BACK_PX)).abs() < 0.01,
                    "{item:?} {dir:?}: front edge {front_past} px past the player's"
                );
                let below = (y + h - p.y) / PX;
                assert!(
                    (below - (HELD_ITEM_BOTTOM_PX + lower_px)).abs() < 0.01,
                    "{item:?} {dir:?}: bottom {below} px below the player's top"
                );
            };
            check(&sim, 0.0);
            sim.press(Key::Down).run(5);
            check(&sim, 2.0);
        }
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    crate::tests![
        a_dropped_item_starts_where_it_was_held,
        a_dropped_item_starts_where_it_was_held_without_crouching_first,
        a_dropped_item_lands_slightly_ahead_of_where_it_was_held,
        an_item_dropped_far_enough_out_over_a_ledge_falls_over_it,
        an_item_dropped_less_far_out_over_a_ledge_stays_on_it,
        a_large_stone_dropped_over_a_ledge_hurts_an_enemy_below,
        an_item_dropped_facing_a_wall_is_not_put_in_the_wall,
        a_carried_item_is_held_in_front_of_the_player,
    ]
}
