use super::common::{DebugMenu, GameStateDebugMenu};
use crate::state::game_state::Game;
use egui::Ui;

use crate::camera::MouseCoords;

impl GameStateDebugMenu for Game {
    fn mouse_button_event(&mut self, _coords: MouseCoords, _stage: &mut DebugMenu) {}
    fn mouse_drawing(&mut self, _coords: MouseCoords, _debug_menu: &DebugMenu) {}

    fn render_ui(&mut self, ui: &mut Ui, stage: &mut DebugMenu) {
        if ui.add(egui::Button::new("Regenerate map")).clicked() {
            *self = Game::new();
        }

        ui.add(egui::Checkbox::new(
            &mut stage.zoom_show_full,
            "Zoom to room",
        ));
        ui.add(egui::Checkbox::new(&mut stage.show_dark, "Show dark"));
        ui.add(egui::Checkbox::new(
            &mut stage.show_enemy_states,
            "Show enemy states",
        ));
        ui.add(egui::Checkbox::new(&mut stage.show_big_map, "Show big map"));
        ui.add(egui::Checkbox::new(
            &mut stage.reveal_map,
            "Reveal whole map",
        ));
        if stage.reveal_map {
            self.reveal_map();
        }
    }

    /// The enemies in the player's room (the others don't update).
    fn enemy_states(&self) -> Vec<(f32, f32, &'static str)> {
        let Some(room) = self.current_room_index() else {
            return vec![];
        };
        self.enemies
            .iter()
            .filter(|e| !e.debug_state().is_empty())
            .filter(|e| {
                let c = e.bb().center();
                self.map
                    .get_room_at(c.x, c.y)
                    .is_some_and(|(i, _)| i == room)
            })
            .map(|e| {
                let bb = e.bb();
                (bb.x + bb.w / 2.0, bb.y, e.debug_state())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_handler::NullSound;
    use crate::state::GameState;
    use crate::state::map_like::Room;

    #[test]
    fn enemy_states_are_the_player_rooms_enemies_with_their_spots() {
        let room = Room::from_ascii(0, 0, &["#######", "#.....#", "#..d..#", "#######"]);
        let mut game = Game::builder()
            .single_room(room)
            .player_pos(1.0, 2.0)
            .build();
        // The current room is known after the first update.
        game.update(&Default::default(), &NullSound);
        game.update(&Default::default(), &NullSound);
        let states = game.enemy_states();
        assert_eq!(states.len(), 1);
        let (x, y, state) = states[0];
        assert_eq!(state, "standing");
        assert_eq!(x, 3.5, "the enemy's top center");
        let bb = game.enemies[0].bb();
        assert_eq!(y, bb.y);
    }
}
