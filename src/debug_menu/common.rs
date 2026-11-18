use crate::state::GameState;
use crate::state::map_like::{DoorDir, ObjectTemplateType, Room};
use egui::Ui;

use crate::camera::MouseCoords;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileSelection {
    NotPartOf,
    Clear,
    Stone,
    Wood,
    Ladder,
    Platform,
    StartDoor,
    ExitDoor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnemySelection {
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
    Tiles { selection: TileSelection },
    Enemies { selection: EnemySelection },
    Doors { selection: DoorSelection },
}

/// A column of the editor's level table, which can be sorted by.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LevelColumn {
    Enabled,
    Name,
    StartDoor,
    ExitDoor,
    Door(DoorDir),
    Enemy(ObjectTemplateType),
}

impl LevelColumn {
    /// Whether the room has what this yes/no column shows (always true for the name).
    pub fn has(self, room: &Room) -> bool {
        match self {
            LevelColumn::Enabled => !room.disabled,
            LevelColumn::Name => true,
            LevelColumn::StartDoor => room.has_start_door(),
            LevelColumn::ExitDoor => room.get_exit_pos().is_some(),
            LevelColumn::Door(dir) => room.has_door(dir),
            LevelColumn::Enemy(object_type) => room.has_enemy(object_type),
        }
    }
}

pub struct DebugMenu {
    pub editor_selection: EditorSelection,
    /// Enemy placement: move the enemy down to the floor or up to the ceiling.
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

    /// Sorts the level list by `level_sort`: rooms that have the column's
    /// thing first (reversed: last), ties by name.
    pub fn sort_rooms(&mut self) {
        let (column, reversed) = self.level_sort;
        self.all_rooms.sort_by(|a, b| {
            let order = column
                .has(&b.1)
                .cmp(&column.has(&a.1))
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
}
