//! Playing the room open in the editor as a real game (the editor's Play
//! button). `Stage` (`main.rs`) keeps the editor while the room is played and
//! switches back to it on Edit.

use crate::state::game_state::Game;
use crate::state::map_like::Room;

/// A room played from the editor: a single-room game with all the game rules
/// (enemies from the room's templates, damage, doors, particles), the player
/// at the editor's test player position and no random items, so the room
/// plays as designed. Restarting builds the same game again.
#[derive(Clone)]
pub struct RoomPlay {
    pub room: Room,
    /// Top-left of the player's bounding box, in tiles.
    pub player_pos: (f32, f32),
    pub seed: u64,
}

impl RoomPlay {
    pub fn build_game(&self) -> Game {
        let (x, y) = self.player_pos;
        Game::builder()
            .seed(self.seed)
            .single_room(self.room.clone())
            .player_pos(x, y)
            .random_items(false)
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::GameState;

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
        RoomPlay {
            room,
            player_pos: (1.0, 2.0),
            seed: 7,
        }
    }

    #[test]
    fn builds_the_room_with_its_enemies_and_no_random_items() {
        let game = room_play().build_game();
        assert_eq!(game.map.rooms.len(), 1);
        assert_eq!(game.enemies.len(), 2, "the room's slime and bat");
        assert!(game.items.is_empty(), "no random items");
        let bb = game.player().bb;
        assert_eq!((bb.x, bb.y), (1.0, 2.0), "at the editor's player position");
        assert_eq!(game.floor, 1);
    }

    #[test]
    fn rebuilding_gives_the_same_game() {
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
}
