//! Playing the room open in the editor as a real game (the editor's Play
//! button). `Stage` (`main.rs`) keeps the editor while the room is played and
//! switches back to it on Edit.

use crate::state::game_state::Game;
use crate::state::map_like::Room;
use rand::Rng;

/// A room played from the editor: a single-room game with all the game rules
/// (enemies from the room's templates, damage, doors, particles), the player
/// at the editor's test player position and the room's items, so the room
/// plays as designed.
///
/// Every start (Play, R, Z after game over) gets a new random seed, so objects
/// with a chance below 100 % are rolled again each time. The seed is printed,
/// and [`RoomPlay::with_seed`] plays a run again.
#[derive(Clone)]
pub struct RoomPlay {
    pub room: Room,
    /// Top-left of the player's bounding box, in tiles.
    pub player_pos: (f32, f32),
    pub seed: u64,
}

impl RoomPlay {
    /// Playing `room` with a new random seed (printed).
    pub fn new(room: Room, player_pos: (f32, f32)) -> RoomPlay {
        RoomPlay::with_seed(room, player_pos, random_seed())
    }

    pub fn with_seed(room: Room, player_pos: (f32, f32), seed: u64) -> RoomPlay {
        RoomPlay {
            room,
            player_pos,
            seed,
        }
    }

    /// The same room and position with a new random seed (printed): a restart
    /// that rolls the chances again.
    pub fn rerolled(&self) -> RoomPlay {
        self.reseeded(random_seed())
    }

    pub fn reseeded(&self, seed: u64) -> RoomPlay {
        RoomPlay::with_seed(self.room.clone(), self.player_pos, seed)
    }

    pub fn build_game(&self) -> Game {
        let (x, y) = self.player_pos;
        Game::builder()
            .seed(self.seed)
            .single_room(self.room.clone())
            .player_pos(x, y)
            .build()
    }
}

/// A seed for a room played from the editor. UI code, so wall-clock
/// randomness is fine here; the game itself only sees the seed.
fn random_seed() -> u64 {
    let seed: u64 = rand::rng().random();
    println!("Playing the room, seed: {}", seed);
    seed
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
    fn every_start_picks_a_new_seed() {
        let play = RoomPlay::new(chance_play().room, (1.0, 2.0));
        let seeds: Vec<u64> = (0..5).map(|_| play.rerolled().seed).collect();
        assert!(seeds.iter().all(|&s| s != play.seed), "{seeds:?}");
        assert!(seeds.windows(2).all(|w| w[0] != w[1]), "{seeds:?}");
    }
}
