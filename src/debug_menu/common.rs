use super::play::RoomPlay;
use crate::state::GameState;
use crate::state::map_like::{DoorDir, ObjectTemplateType, Room};
use egui::Ui;

use crate::camera::MouseCoords;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileSelection {
    /// Variants only: back to "no change" (the base tile).
    Erase,
    NotPartOf,
    Clear,
    Stone,
    Wood,
    Ladder,
    Platform,
    StartDoor,
    ExitDoor,
    Spikes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectSelection {
    Remove,
    Place(ObjectTemplateType),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DoorSelection {
    Remove,
    Place(DoorDir),
}

/// The editor tool: what a click in the room does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorSelection {
    Tiles {
        selection: TileSelection,
    },
    /// Placing or removing enemies and items.
    Objects {
        selection: ObjectSelection,
    },
    Doors {
        selection: DoorSelection,
    },
}

/// The level list's filter: shows only the rooms that have this one thing.
/// One at a time: a room has one or two kinds of enemy, so "rooms with this"
/// is the question. Enemies count in the base room and in any variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LevelFilter {
    StartDoor,
    ExitDoor,
    Enemy(ObjectTemplateType),
}

impl LevelFilter {
    pub fn matches(self, room: &Room) -> bool {
        match self {
            LevelFilter::StartDoor => room.has_start_door(),
            LevelFilter::ExitDoor => room.get_exit_pos().is_some(),
            LevelFilter::Enemy(enemy) => has_enemy_in_any_version(room, enemy),
        }
    }
}

/// Whether the enemy is in the room itself or in any of its variants.
pub fn has_enemy_in_any_version(room: &Room, object_type: ObjectTemplateType) -> bool {
    room.has_enemy(object_type)
        || room.variants.iter().any(|variant| {
            variant
                .object_templates
                .iter()
                .any(|t| t.object_type() == object_type)
        })
}

pub struct DebugMenu {
    pub editor_selection: EditorSelection,
    /// Object placement: move the enemy or item down to the floor or up to the ceiling.
    pub snap_bottom: bool,
    pub snap_top: bool,
    pub all_rooms: Vec<(String, Room)>,
    /// File name of the room open in the editor (an index would change when sorting).
    pub current_room_file: String,
    /// Not saved: every start shows all rooms.
    pub level_filter: Option<LevelFilter>,
    pub is_game: bool,
    pub zoom_show_full: bool,
    pub show_dark: bool,
    /// Writes each enemy's state (`Enemy::debug_state`, e.g. "crouching")
    /// above it while playing, to talk about what it is doing.
    pub show_enemy_states: bool,
    /// Keep the big map open, as if M were held (for looking at generated maps).
    pub show_big_map: bool,
    /// Show every room of the map on the minimap, visited or not.
    pub reveal_map: bool,
    /// Set by the editor's Play button; `Stage` takes it and starts playing
    /// the room.
    pub play_request: Option<RoomPlay>,
}

impl DebugMenu {
    pub fn new() -> DebugMenu {
        let all_rooms = Room::load_rooms_from_folder();
        let current_room_file = all_rooms
            .first()
            .map(|(name, _)| name.clone())
            .unwrap_or_default();

        DebugMenu {
            editor_selection: EditorSelection::Tiles {
                selection: TileSelection::Clear,
            },
            snap_bottom: false,
            snap_top: false,
            all_rooms,
            current_room_file,
            level_filter: None,
            is_game: true,
            zoom_show_full: true,
            show_dark: true,
            show_enemy_states: false,
            show_big_map: false,
            reveal_map: false,
            play_request: None,
        }
    }

    /// Reloads the rooms from `rooms/` (sorted by name).
    pub fn reload_rooms(&mut self) {
        self.all_rooms = Room::load_rooms_from_folder();
    }
}

pub trait GameStateDebugMenu: GameState {
    fn mouse_button_event(&mut self, coords: MouseCoords, stage: &mut DebugMenu);
    fn render_ui(&mut self, ui: &mut Ui, stage: &mut DebugMenu);
    fn mouse_drawing(&mut self, coords: MouseCoords, debug_menu: &DebugMenu);
    /// A right click in the world at `screen` (pixels).
    fn mouse_right_click(&mut self, _coords: MouseCoords, _screen: (f32, f32)) {}
    /// Closes the editor's object menu. Returns whether one was open.
    fn close_object_menu(&mut self) -> bool {
        false
    }
    /// The editor saves the open room if it has changed (before leaving it,
    /// on Play and on quit). Nothing for the game.
    fn autosave(&mut self, _stage: &mut DebugMenu) {}

    /// The enemies' states for the overlay (`DebugMenu::show_enemy_states`):
    /// where to write each (the top center of the enemy, in tiles) and what.
    fn enemy_states(&self) -> Vec<(f32, f32, &'static str)> {
        vec![]
    }
    /// The editor commits the edits made since the last call as one undo
    /// step. Called every frame while no mouse button is held.
    fn edit_checkpoint(&mut self) {}
    /// Undo (Cmd+Z) and redo (Cmd+Shift+Z) in the editor. Nothing for the game.
    fn undo_edit(&mut self) {}
    fn redo_edit(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::{ObjectTemplate, RoomVariant};

    fn room(rows: &[&str]) -> Room {
        Room::from_ascii(0, 0, rows)
    }

    #[test]
    fn the_enemy_filter_shows_rooms_with_that_enemy() {
        let slime = LevelFilter::Enemy(ObjectTemplateType::Slime);
        assert!(slime.matches(&room(&["####", "#sb#", "####"])));
        assert!(!slime.matches(&room(&["####", "#.b#", "####"])));
    }

    #[test]
    fn an_enemy_only_in_a_variant_counts() {
        let mut with_variant = room(&["####", "#..#", "####"]);
        let mut variant = RoomVariant::default();
        variant
            .object_templates
            .push(ObjectTemplate::new(1.0, 1.0, ObjectTemplateType::Slime));
        with_variant.variants.push(variant);
        assert!(LevelFilter::Enemy(ObjectTemplateType::Slime).matches(&with_variant));
    }

    #[test]
    fn the_door_filters_show_rooms_with_that_door() {
        let start = room(&["####", "#S.#", "####"]);
        let exit = room(&["####", "#.E#", "####"]);
        assert!(LevelFilter::StartDoor.matches(&start));
        assert!(!LevelFilter::StartDoor.matches(&exit));
        assert!(LevelFilter::ExitDoor.matches(&exit));
        assert!(!LevelFilter::ExitDoor.matches(&start));
    }
}
