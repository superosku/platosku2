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

/// A column of the editor's level table, which can be sorted by.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LevelColumn {
    Enabled,
    Name,
    StartDoor,
    ExitDoor,
    Flippable,
    /// Which sides have a door to another room; sorted by how many.
    Doors,
    Enemy(ObjectTemplateType),
}

impl LevelColumn {
    /// How much of this column's thing the room has (1 or 0 for yes/no
    /// columns, the number of door sides for `Doors`, 0 for the name).
    /// Sorting puts the highest first.
    pub fn score(self, room: &Room) -> usize {
        match self {
            LevelColumn::Enabled => usize::from(!room.disabled),
            LevelColumn::Name => 0,
            LevelColumn::StartDoor => usize::from(room.has_start_door()),
            LevelColumn::ExitDoor => usize::from(room.get_exit_pos().is_some()),
            LevelColumn::Flippable => usize::from(room.flippable),
            LevelColumn::Doors => door_sides(room).iter().filter(|&&side| side).count(),
            LevelColumn::Enemy(object_type) => usize::from(room.has_enemy(object_type)),
        }
    }

    /// Whether the room has what this yes/no column shows.
    pub fn has(self, room: &Room) -> bool {
        self.score(room) > 0
    }
}

/// Which sides of the room have a door to another room: up, right, down, left.
pub fn door_sides(room: &Room) -> [bool; 4] {
    [DoorDir::Up, DoorDir::Right, DoorDir::Down, DoorDir::Left].map(|dir| room.has_door(dir))
}

pub struct DebugMenu {
    pub editor_selection: EditorSelection,
    /// Object placement: move the enemy or item down to the floor or up to the ceiling.
    pub snap_bottom: bool,
    pub snap_top: bool,
    pub all_rooms: Vec<(String, Room)>,
    /// File name of the room open in the editor (an index would change when sorting).
    pub current_room_file: String,
    /// The level table's sort column, and whether it is reversed.
    pub level_sort: (LevelColumn, bool),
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
            level_sort: (LevelColumn::Name, false),
            is_game: true,
            zoom_show_full: true,
            show_dark: true,
            show_enemy_states: false,
            show_big_map: false,
            reveal_map: false,
            play_request: None,
        }
    }

    /// Clicking a column header sorts by it; clicking it again reverses the order.
    pub fn click_sort_column(&mut self, column: LevelColumn) {
        self.level_sort = if self.level_sort.0 == column {
            (column, !self.level_sort.1)
        } else {
            (column, false)
        };
        self.sort_rooms();
    }

    /// Sorts the level list by `level_sort`: the highest `score` first
    /// (reversed: last), ties by name.
    pub fn sort_rooms(&mut self) {
        let (column, reversed) = self.level_sort;
        self.all_rooms.sort_by(|a, b| {
            let order = column
                .score(&b.1)
                .cmp(&column.score(&a.1))
                .then_with(|| a.0.cmp(&b.0));
            if reversed { order.reverse() } else { order }
        });
    }

    /// Reloads the rooms from `rooms/`, keeping the sort order.
    pub fn reload_rooms(&mut self) {
        self.all_rooms = Room::load_rooms_from_folder();
        self.sort_rooms();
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
