//! The level editor's undo and redo: whole copies of the room, taken after
//! each finished edit (see [`EditHistory::checkpoint`]).

use super::game_state::Layer;
use super::map_like::Room;

/// How many edits can be undone.
pub const MAX_UNDO: usize = 200;

/// The room and the selected layer (variant or door layer) at one point of the history.
#[derive(Clone)]
pub struct Snapshot {
    pub room: Room,
    pub layer: Option<Layer>,
}

/// One edit: the state just before it and just after it. Undo goes back to
/// `before` and redo to `after`, each with the layer selected then, so the
/// edit is shown where it was made (also after selecting other layers
/// meanwhile). Rooms are small, so keeping both copies is cheap.
struct Step {
    before: Snapshot,
    after: Snapshot,
}

/// Undo and redo stacks plus the last committed state. An edit is whatever
/// changed the room between two checkpoints, so a paint stroke or a slider
/// drag (checkpoints wait while a mouse button is held) is one step, and any
/// new edit tool is covered without code of its own.
pub struct EditHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The state after the last committed edit, with the layer selected now.
    current: Snapshot,
}

impl EditHistory {
    /// A history starting at `room`, with nothing to undo.
    pub fn new(room: &Room, layer: Option<Layer>) -> EditHistory {
        EditHistory {
            undo: Vec::new(),
            redo: Vec::new(),
            current: Snapshot {
                room: room.clone(),
                layer,
            },
        }
    }

    /// Commits the room as it is now. If its content changed since the last
    /// checkpoint, that's one undo step (and the redo stack is dropped).
    /// Otherwise only the selected layer is remembered: selecting a layer
    /// isn't an edit.
    pub fn checkpoint(&mut self, room: &Room, layer: Option<Layer>) {
        if room.same_content(&self.current.room) {
            self.current.layer = layer;
            return;
        }
        let after = Snapshot {
            room: room.clone(),
            layer,
        };
        let before = std::mem::replace(&mut self.current, after.clone());
        self.undo.push(Step { before, after });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The state before the last edit, if any. Call `checkpoint` first so
    /// unfinished edits are committed.
    pub fn undo(&mut self) -> Option<&Snapshot> {
        let step = self.undo.pop()?;
        self.current = step.before.clone();
        self.redo.push(step);
        Some(&self.current)
    }

    /// The state after the last undone edit, if any.
    pub fn redo(&mut self) -> Option<&Snapshot> {
        let step = self.redo.pop()?;
        self.current = step.after.clone();
        self.undo.push(step);
        Some(&self.current)
    }
}
