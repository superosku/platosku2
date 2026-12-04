//! Playing the room open in the editor as a real game (the editor's Play
//! button). `Stage` (`main.rs`) keeps the editor while the room is played and
//! switches back to it on Edit.

use crate::state::GameRng;
use crate::state::game_state::{Game, MapSetup};
use crate::state::map_like::common::RoomDoor;
use crate::state::map_like::{DoorDir, MapLike, Room};
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};

/// Mixed into a played room's seed for picking which doors are on.
const DOOR_SEED_SALT: u64 = 0x444f_4f52_5341_4c54;
/// Mixed into a played room's seed for picking the door the player starts at.
const START_SEED_SALT: u64 = 0x5354_4152_5444_4f52;
/// Mixed into a played room's seed for flipping a flippable room.
const FLIP_SEED_SALT: u64 = 0x464c_4950_464c_4950;
/// Mixed into a played room's seed for rolling the room's variants.
const VARIANT_SEED_SALT: u64 = 0x5641_5249_414e_5453;

const PLAYER_W: f32 = 9.0 / 16.0;
const PLAYER_H: f32 = 13.0 / 16.0;

/// A room played from the editor: a single-room game with all the game rules
/// (enemies from the room's templates, damage, doors, particles) and the
/// room's items, so the room plays as designed.
///
/// Every start (Play, R, Z after game over) gets a new random seed, so objects
/// with a chance below 100 % are rolled again each time, and so are the doors:
/// each door is on (as if connected, with its layer) or off at random. The
/// player starts just inside one of the doors that are on, picked from the
/// seed too, as if they had walked in; with no door on they start at the
/// editor's test player position. Each variant is on half the time and a
/// flippable room is played flipped half the time, from the seed too. The
/// seed is printed, and [`RoomPlay::with_seed`] plays a run again.
#[derive(Clone)]
pub struct RoomPlay {
    /// The room with its variants (rolled by [`RoomPlay::variants_on`]).
    pub room: Room,
    /// The variant selected in the editor: always on, so the one being
    /// edited is always played.
    pub selected_variant: Option<usize>,
    /// Top-left of the player's bounding box, in tiles, when no door is on
    /// (the editor's test player position).
    pub player_pos: (f32, f32),
    pub seed: u64,
}

impl RoomPlay {
    /// Playing `room` with a new random seed (printed).
    pub fn new(room: Room, selected_variant: Option<usize>, player_pos: (f32, f32)) -> RoomPlay {
        RoomPlay::with_seed(room, player_pos, random_seed())
            .with_selected_variant(selected_variant)
            .logged()
    }

    pub fn with_seed(room: Room, player_pos: (f32, f32), seed: u64) -> RoomPlay {
        RoomPlay {
            room,
            selected_variant: None,
            player_pos,
            seed,
        }
    }

    pub fn with_selected_variant(mut self, variant: Option<usize>) -> RoomPlay {
        self.selected_variant = variant;
        self
    }

    /// The same room and position with a new random seed (printed): a restart
    /// that rolls the chances again.
    pub fn rerolled(&self) -> RoomPlay {
        self.reseeded(random_seed()).logged()
    }

    /// Prints the variants and doors that are on and the flip (UI output,
    /// with the seed's line).
    fn logged(self) -> RoomPlay {
        if !self.room.variants.is_empty() {
            let on: Vec<String> = (self.variants_on().iter())
                .map(|i| format!("V{}", i + 1))
                .collect();
            let on = if on.is_empty() {
                "none".to_string()
            } else {
                on.join(", ")
            };
            println!("Variants on: {on}");
        }
        if !self.room.get_doors().is_empty() {
            println!("Doors on: {}", self.describe_doors_on());
        }
        if self.flipped() {
            println!("Flipped");
        }
        self
    }

    /// Whether the room is played flipped: half the time for a flippable
    /// room, from the seed.
    pub fn flipped(&self) -> bool {
        self.room.flippable && GameRng::seed_from_u64(self.seed ^ FLIP_SEED_SALT).random_bool(0.5)
    }

    /// The variants that are on (indices in the room's variants): each half
    /// the time, from the seed, and the selected one always.
    pub fn variants_on(&self) -> Vec<usize> {
        let mut rng = GameRng::seed_from_u64(self.seed ^ VARIANT_SEED_SALT);
        let mut on = self.room.roll_variants(&mut rng);
        if let Some(selected) = self.selected_variant
            && !on.contains(&selected)
        {
            on.push(selected);
        }
        on
    }

    /// The room as played: its variants that are on, flipped or not.
    /// Variants keep the doors, and flipping keeps their order, so
    /// [`RoomPlay::doors_on`] means the same doors either way.
    fn played_room(&self) -> Room {
        let room = self.room.resolve(&self.variants_on());
        if self.flipped() { room.flipped() } else { room }
    }

    pub fn reseeded(&self, seed: u64) -> RoomPlay {
        RoomPlay::with_seed(self.room.clone(), self.player_pos, seed)
            .with_selected_variant(self.selected_variant)
    }

    /// Which of the room's doors are on (by index in its doors), half the
    /// time each, from the seed, but never two next to each other: the map
    /// generator can't connect both (the room beside one door would cover the
    /// other). The doors are rolled in a random order so that neither of two
    /// neighbours is favoured.
    pub fn doors_on(&self) -> Vec<bool> {
        let mut rng = GameRng::seed_from_u64(self.seed ^ DOOR_SEED_SALT);
        let doors = self.room.get_doors();
        let mut order: Vec<usize> = (0..doors.len()).collect();
        order.shuffle(&mut rng);
        let mut on = vec![false; doors.len()];
        for i in order {
            let next_to_one_on =
                (0..doors.len()).any(|j| on[j] && are_adjacent(&doors[i], &doors[j]));
            on[i] = rng.random_bool(0.5) && !next_to_one_on;
        }
        on
    }

    /// The room with the doors that are on open, as on a generated map:
    /// an open doorway, a map door that closes while there are enemies, and
    /// the door's layer.
    pub fn build_game(&self) -> Game {
        let (x, y) = self.start_pos();
        let open_doors: Vec<usize> = (self.doors_on().into_iter().enumerate())
            .filter_map(|(i, on)| on.then_some(i))
            .collect();
        Game::builder()
            .seed(self.seed)
            .map(MapSetup::SingleRoomWithOpenDoors(
                Box::new(self.played_room()),
                open_doors,
            ))
            .player_pos(x, y)
            .build()
    }

    /// Where the player starts: just inside one of the doors that are on (see
    /// [`inside_door`]), picked from the seed, or the test player's position
    /// when no door is on (or none has room to stand next to it), mirrored
    /// when the room is flipped.
    pub fn start_pos(&self) -> (f32, f32) {
        let room = self.played_room();
        let doors = room.get_doors();
        let spots: Vec<(f32, f32)> = (self.doors_on().into_iter().enumerate())
            .filter(|&(_, on)| on)
            .filter_map(|(i, _)| inside_door(&room, &doors[i]))
            .collect();
        if spots.is_empty() {
            let (x, y) = self.player_pos;
            if self.flipped() {
                let (left, width) = (room.get_pos().0 as f32, room.w as f32);
                return (2.0 * left + width - x - PLAYER_W, y);
            }
            return (x, y);
        }
        let mut rng = GameRng::seed_from_u64(self.seed ^ START_SEED_SALT);
        spots[rng.random_range(0..spots.len())]
    }

    /// The doors that are on, for the log: e.g. `Up (4, 0), Right (9, 3)`.
    fn describe_doors_on(&self) -> String {
        let on = self.doors_on();
        let doors: Vec<String> = self
            .room
            .get_doors()
            .iter()
            .zip(on)
            .filter(|(_, on)| *on)
            .map(|(door, _)| format!("{:?} ({}, {})", door.dir, door.x, door.y))
            .collect();
        if doors.is_empty() {
            "none".to_string()
        } else {
            doors.join(", ")
        }
    }
}

fn are_adjacent(a: &RoomDoor, b: &RoomDoor) -> bool {
    a.x.abs_diff(b.x) + a.y.abs_diff(b.y) == 1
}

/// A seed for a room played from the editor. UI code, so wall-clock
/// randomness is fine here; the game itself only sees the seed.
fn random_seed() -> u64 {
    let seed: u64 = rand::rng().random();
    println!("Playing the room, seed: {}", seed);
    seed
}

/// A room to play straight away, from the command line:
///
///     cargo run -- r_016                # the room (also `16` or `r_016.json`)
///     cargo run -- r_016 --variant 2    # its second variant always on
///     cargo run -- r_016 --seed 123     # the same rolls on every start
///
/// The game opens the editor on the room and plays it from its first door;
/// Edit, Play and R work as usual, and edits are saved to the room's file.
#[derive(Debug, PartialEq)]
pub struct StartRoom {
    /// What was asked for (matched by [`find_room`]).
    pub room: String,
    /// The variant selected and always on (1 is the first; `None`: the base selected).
    pub variant: Option<usize>,
    /// A seed kept on every start (Play and R) instead of a new random one.
    pub seed: Option<u64>,
}

pub const USAGE: &str = "usage: cargo run -- [ROOM [--variant N] [--seed N]]
  ROOM: a room in rooms/, e.g. r_016, 16 or r_016.json";

/// Parses the game's arguments (without the program name): `None` for a
/// normal game.
pub fn parse_args(args: &[String]) -> Result<Option<StartRoom>, String> {
    let mut room = None;
    let mut variant = None;
    let mut seed = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut number = |what: &str| -> Result<u64, String> {
            let value = args.next().ok_or(format!("{what} needs a number"))?;
            value
                .parse()
                .map_err(|_| format!("{what}: '{value}' is not a number"))
        };
        match arg.as_str() {
            "--variant" => {
                let n = number("--variant")?;
                if n == 0 {
                    return Err("--variant: the first variant is 1".into());
                }
                variant = Some(n as usize);
            }
            "--seed" => seed = Some(number("--seed")?),
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with('-') => return Err(format!("unknown option '{other}'")),
            other if room.is_none() => room = Some(other.to_string()),
            other => return Err(format!("one room at a time ('{other}')")),
        }
    }
    match room {
        Some(room) => Ok(Some(StartRoom {
            room,
            variant,
            seed,
        })),
        None if variant.is_some() || seed.is_some() => Err("which room?".into()),
        None => Ok(None),
    }
}

/// The index in `rooms` (file name, room) of the room `query` names: its file
/// name with or without `.json` (`r_016`), or just its number (`16`, `016`).
pub fn find_room(rooms: &[(String, Room)], query: &str) -> Option<usize> {
    let query = query.trim_end_matches(".json");
    let number = query.trim_start_matches("r_").parse::<u32>().ok();
    rooms.iter().position(|(file, _)| {
        let name = file.trim_end_matches(".json");
        name == query
            || number.is_some_and(|n| name.trim_start_matches("r_").parse::<u32>() == Ok(n))
    })
}

/// Where the player starts in `room`, as if they had just walked in: at its
/// start door if it has one, otherwise a tile inside its first door (the
/// leftmost, then the highest; played alone, a door can be a wall), falling
/// to the floor from there, otherwise in its center.
pub fn room_start_pos(room: &Room) -> (f32, f32) {
    if let Some((x, y)) = room.get_start_pos() {
        return (x as f32, y as f32);
    }
    let first = room.get_doors().iter().min_by_key(|d| (d.x, d.y));
    first
        .and_then(|door| inside_door(room, door))
        .unwrap_or_else(|| room.get_center())
}

/// Where the player stands as if they had just walked in through `door`: on
/// the floor of the tile inside it, a little in from its left (falling there
/// from the tile's bottom). `None` when the player doesn't fit there (played
/// alone, a door can be a wall).
fn inside_door(room: &Room, door: &RoomDoor) -> Option<(f32, f32)> {
    let (rx, ry) = room.get_pos();
    let (dx, dy) = match door.dir {
        DoorDir::Left => (1, 0),
        DoorDir::Right => (-1, 0),
        DoorDir::Up => (0, 1),
        DoorDir::Down => (0, -1),
    };
    let (tx, ty) = (rx + door.x as i32 + dx, ry + door.y as i32 + dy);
    let (x, y) = (tx as f32 + 0.2, ty as f32 + 1.0 - PLAYER_H - 0.0001);
    (!room.overlaps_solid(x, y, PLAYER_W, PLAYER_H)).then_some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::GameState;
    use crate::state::item::ItemType;
    use crate::state::map_like::{ObjectTemplate, ObjectTemplateType};

    fn room_play() -> RoomPlay {
        // No start door: the player starts at the given position.
        let room = Room::from_ascii(
            0,
            0,
            &[
                "########", //
                "#......#", //
                "#..s.b.#", //
                "########", //
            ],
        );
        RoomPlay::with_seed(room, (1.0, 2.0), 7)
    }

    #[test]
    fn builds_the_room_with_its_enemies() {
        let game = room_play().build_game();
        assert_eq!(game.map.rooms.len(), 1);
        assert_eq!(game.enemies.len(), 2, "the room's slime and bat");
        assert!(game.items.is_empty(), "the room has no items");
        let bb = game.player().bb;
        assert_eq!((bb.x, bb.y), (1.0, 2.0), "at the editor's player position");
        assert_eq!(game.floor, 1);
    }

    #[test]
    fn the_same_seed_gives_the_same_game() {
        let play = room_play();
        let mut a = play.build_game();
        let mut b = play.build_game();
        let input = Default::default();
        let sound = crate::sound_handler::NullSound;
        for _ in 0..120 {
            a.update(&input, &sound);
            b.update(&input, &sound);
        }
        let positions = |g: &Game| -> Vec<(f32, f32)> {
            g.enemies.iter().map(|e| (e.bb().x, e.bb().y)).collect()
        };
        assert_eq!(positions(&a), positions(&b));
        assert_eq!(a.player().bb.x, b.player().bb.x);
    }

    /// A room with a 50 % crate and a 100 % stone.
    fn chance_play() -> RoomPlay {
        let mut play = room_play();
        play.room.add_object_template(
            ObjectTemplate::new(3.0, 2.0, ObjectTemplateType::Crate).with_chance(0.5),
        );
        play.room.add_object_template(ObjectTemplate::new(
            5.0,
            2.0,
            ObjectTemplateType::SmallStone,
        ));
        play
    }

    #[test]
    fn new_seeds_roll_the_chances_again() {
        let play = chance_play();
        let mut with_crate = 0;
        for seed in 0..100 {
            // The path a restart takes: the same play with a new seed.
            let game = play.reseeded(seed).build_game();
            let count = |t: ItemType| game.items.iter().filter(|i| i.item_type() == t).count();
            let stones = count(ItemType::SmallStone);
            assert_eq!(stones, 1, "a 100 % object always appears (seed {seed})");
            with_crate += count(ItemType::Box);
        }
        assert!(
            (30..=70).contains(&with_crate),
            "the 50 % crate appeared in {with_crate} of 100 games"
        );
    }

    #[test]
    fn every_start_turns_doors_on_at_random_with_their_layers() {
        use crate::state::map_like::{MapLike, OverlayTile};
        let mut room = Room::from_ascii(
            0,
            0,
            &[
                "###^####", //
                "#......#", //
                "#......>", //
                "########", //
            ],
        );
        let up = room.door_at(3, 0).unwrap();
        room.door_layer_mut(up)
            .unwrap()
            .set(3, 1, None, Some(OverlayTile::Ladder));
        let play = RoomPlay::with_seed(room, (1.0, 2.0), 0);
        let mut seen = [0, 0];
        for seed in 0..100 {
            let play = play.reseeded(seed);
            let on = play.doors_on();
            assert_eq!(on, play.doors_on(), "the same seed, the same doors");
            let game = play.build_game();
            assert_eq!(game.map.is_ladder_at(3, 1), on[up], "seed {seed}");
            // An open door is an open doorway with a map door; a closed one a wall
            for (door, (x, y)) in on.iter().zip([(3, 0), (7, 2)]) {
                assert_eq!(game.map.is_solid_at_tile(x, y), !door, "seed {seed}");
                assert_eq!(game.map.is_door_at_i(x, y), *door, "seed {seed}");
            }
            seen[on[up] as usize] += 1;
        }
        assert!(seen.iter().all(|&n| (30..=70).contains(&n)), "{seen:?}");
    }

    #[test]
    fn every_start_rolls_the_variants_and_the_selected_one_is_always_on() {
        use crate::state::map_like::{BaseTile, MapLike, RoomVariant};
        let mut room = room_play().room;
        // V1: wood at (2, 1), V2: wood at (4, 1)
        for x in [2, 4] {
            let mut variant = RoomVariant::default();
            variant.set(x, 1, Some(BaseTile::Wood), None);
            room.variants.push(variant);
        }
        let wood = |game: &Game| [2, 4].map(|x| game.map.get_at(x, 1).0 == BaseTile::Wood);
        let play = RoomPlay::with_seed(room, (1.0, 2.0), 0);
        let mut combinations = [0; 4];
        for seed in 0..400 {
            let play = play.reseeded(seed);
            let on = play.variants_on();
            assert_eq!(on, play.variants_on(), "the same seed, the same variants");
            let game = play.build_game();
            assert_eq!(
                wood(&game),
                [on.contains(&0), on.contains(&1)],
                "seed {seed}"
            );
            combinations[usize::from(on.contains(&0)) + 2 * usize::from(on.contains(&1))] += 1;

            let selected = play.with_selected_variant(Some(1));
            assert!(selected.variants_on().contains(&1), "seed {seed}");
            assert_eq!(selected.reseeded(seed + 1).selected_variant, Some(1));
        }
        assert!(
            combinations.iter().all(|&n| (70..=130).contains(&n)),
            "{combinations:?}"
        );
    }

    #[test]
    fn doors_next_to_each_other_are_never_on_together() {
        let room = Room::from_ascii(
            0,
            0,
            &[
                "##^^^###", //
                "#......#", //
                "#......>", //
                "########", //
            ],
        );
        let doors = room.get_doors().to_vec();
        let index = |x, y| doors.iter().position(|d| (d.x, d.y) == (x, y)).unwrap();
        let (left, middle, right, side) = (index(2, 0), index(3, 0), index(4, 0), index(7, 2));
        let play = RoomPlay::with_seed(room, (1.0, 2.0), 0);
        let mut times_on = vec![0; doors.len()];
        for seed in 0..1000 {
            let on = play.reseeded(seed).doors_on();
            assert!(!(on[left] && on[middle]), "seed {seed}: {on:?}");
            assert!(!(on[middle] && on[right]), "seed {seed}: {on:?}");
            for (i, &door_on) in on.iter().enumerate() {
                times_on[i] += door_on as usize;
            }
        }
        // Each top door is on now and then, the outer two (mirror images of
        // each other) about equally often; the side door, with no
        // neighbours, half the time.
        assert!(times_on[middle] > 100, "{times_on:?}");
        let (l, r) = (times_on[left] as i32, times_on[right] as i32);
        assert!(l > 200 && (l - r).abs() < 80, "{times_on:?}");
        assert!((430..=570).contains(&times_on[side]), "{times_on:?}");
    }

    #[test]
    fn an_open_door_closes_while_the_room_has_enemies() {
        let room = Room::from_ascii(
            0,
            0,
            &[
                "########", //
                "#....s.>", //
                "########", //
            ],
        );
        // A seed that turns the door on
        let play = (0..)
            .map(|seed| RoomPlay::with_seed(room.clone(), (1.0, 1.0), seed))
            .find(|play| play.doors_on()[0])
            .unwrap();
        let mut game = play.build_game();
        assert!(game.map.doors[0].is_open(), "open at the start");
        game.update(&Default::default(), &crate::sound_handler::NullSound);
        assert!(!game.map.doors[0].is_open(), "closed: the slime is alive");
    }

    #[test]
    fn every_start_picks_a_new_seed() {
        let play = RoomPlay::new(chance_play().room, None, (1.0, 2.0));
        let seeds: Vec<u64> = (0..5).map(|_| play.rerolled().seed).collect();
        assert!(seeds.iter().all(|&s| s != play.seed), "{seeds:?}");
        assert!(seeds.windows(2).all(|w| w[0] != w[1]), "{seeds:?}");
    }

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn parses_the_room_and_its_options() {
        assert_eq!(parse_args(&args("")), Ok(None), "a normal game");
        assert_eq!(
            parse_args(&args("r_024 --variant 2 --seed 7")),
            Ok(Some(StartRoom {
                room: "r_024".into(),
                variant: Some(2),
                seed: Some(7),
            }))
        );
        assert_eq!(
            parse_args(&args("--seed 7 24")).unwrap().unwrap().room,
            "24",
            "options before the room"
        );
        for bad in [
            "r_024 --variant",
            "r_024 --variant x",
            "r_024 --variant 0",
            "r_024 --speed 2",
            "r_024 r_025",
            "--seed 7",
        ] {
            assert!(parse_args(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn finds_a_room_by_name_or_number() {
        let room = || Room::new_boxed(0, 0, 5, 5);
        let rooms = vec![
            ("r_002.json".to_string(), room()),
            ("r_024.json".to_string(), room()),
            ("r_124.json".to_string(), room()),
        ];
        for query in ["r_024", "r_024.json", "24", "024"] {
            assert_eq!(find_room(&rooms, query), Some(1), "{query}");
        }
        assert_eq!(find_room(&rooms, "124"), Some(2));
        for query in ["r_025", "25", "240", "x"] {
            assert_eq!(find_room(&rooms, query), None, "{query}");
        }
    }

    #[test]
    fn a_played_room_starts_the_player_at_one_of_the_open_doors() {
        // A door on each side; the editor's test player is in the middle.
        let room = Room::from_ascii(
            0,
            0,
            &[
                "#######", //
                "#.....#", //
                "<.....>", //
                "#######", //
            ],
        );
        let play = RoomPlay::with_seed(room, (3.0, 1.0), 0);
        // How often the player started by the left and by the right door.
        let mut by = [0, 0];
        for seed in 0..100 {
            let play = play.reseeded(seed);
            let on = play.doors_on();
            let x = play.build_game().player().bb.x;
            match (on[0], on[1]) {
                (false, false) => assert_eq!(x, 3.0, "no door open: where the editor had them"),
                (true, false) => assert!(x > 1.0 && x < 2.0, "left door only: {x}"),
                (false, true) => assert!(x > 5.0 && x < 6.0, "right door only: {x}"),
                (true, true) => {
                    assert!((x > 1.0 && x < 2.0) || (x > 5.0 && x < 6.0), "{x}");
                    by[(x > 3.0) as usize] += 1;
                }
            }
        }
        assert!(by.iter().all(|&n| n > 5), "both doors get picked: {by:?}");
    }

    #[test]
    fn a_flippable_room_is_played_flipped_half_the_time() {
        let mut play = room_play();
        let width = play.room.w as f32;
        play.room.flippable = true;
        let mut flipped = 0;
        for seed in 0..100 {
            let play = play.reseeded(seed);
            let game = play.build_game();
            // The slime is in the left half of the room as drawn
            let slime_left = game.enemies[0].bb().x < width / 2.0;
            assert_eq!(slime_left, !play.flipped(), "seed {seed}");
            let x = game.player().bb.x;
            if play.flipped() {
                flipped += 1;
                assert_eq!(x, width - 1.0 - PLAYER_W, "the editor's position, mirrored");
            } else {
                assert_eq!(x, 1.0);
            }
        }
        assert!((35..=65).contains(&flipped), "{flipped} of 100");
        play.room.flippable = false;
        assert!((0..100).all(|seed| !play.reseeded(seed).flipped()));
    }

    #[test]
    fn the_player_starts_at_the_first_door() {
        // Doors on both sides; the left one first. The player stands on the
        // floor next to it.
        let room = Room::from_ascii(
            0,
            0,
            &[
                "#######", //
                "#.....#", //
                "<.....>", //
                "#######", //
            ],
        );
        // In from the left door (a wall while the room is played alone).
        let (x, y) = room_start_pos(&room);
        assert!(x > 1.0 && x < 1.5, "next to the left door: {x}");
        assert!(y > 2.0 && y < 2.3, "standing on the floor: {y}");
    }

    #[test]
    fn the_player_starts_at_the_start_door() {
        let room = Room::from_ascii(
            0,
            0,
            &[
                "#######", //
                "#....S#", //
                "<.....#", //
                "#######", //
            ],
        );
        assert_eq!(room_start_pos(&room), (5.0, 1.0));
    }
}
