use super::RoomPlay;
use super::common::{
    DebugMenu, DoorSelection, EditorSelection, GameStateDebugMenu, LevelFilter, ObjectSelection,
    TileSelection, has_enemy_in_any_version,
};
use super::icons::atlas_icon;
use crate::physics::EPS;
use crate::state::common::BoundingBox;
use crate::state::enemies::registry::editor_enemies;
use crate::state::game_state::{Editor, GameState, Layer, ObjectMenu};
use crate::state::map_like::{
    DoorDir, MapLike, ObjectTemplate, ObjectTemplateType, Room, RoomVariant,
};
use crate::state::{BaseTile, OverlayTile};
use egui::{Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use std::fs;
use std::path::Path;

use crate::camera::MouseCoords;

/// What a tile tool paints (base tile and overlay) on a tile whose overlay is `overlay_now`;
/// `None` erases (variants only). A ladder and a platform, or a ladder and spikes, combine.
/// Painting runs again on every mouse move while the button is held, so painting the same
/// tool again must keep the combination (a ladder over a ladder platform stays one).
fn tile_paint(
    selection: TileSelection,
    overlay_now: OverlayTile,
) -> Option<(BaseTile, OverlayTile)> {
    let empty_with = |overlay| Some((BaseTile::Empty, overlay));
    match selection {
        TileSelection::NotPartOf => Some((BaseTile::NotPartOfRoom, OverlayTile::None)),
        TileSelection::Clear => empty_with(OverlayTile::None),
        TileSelection::Ladder => empty_with(match overlay_now {
            OverlayTile::Platform | OverlayTile::LadderPlatform => OverlayTile::LadderPlatform,
            OverlayTile::Spikes | OverlayTile::LadderSpikes => OverlayTile::LadderSpikes,
            _ => OverlayTile::Ladder,
        }),
        TileSelection::Platform => empty_with(match overlay_now {
            OverlayTile::Ladder | OverlayTile::LadderPlatform => OverlayTile::LadderPlatform,
            _ => OverlayTile::Platform,
        }),
        TileSelection::Stone => Some((BaseTile::Stone, OverlayTile::None)),
        TileSelection::Wood => Some((BaseTile::Wood, OverlayTile::None)),
        TileSelection::StartDoor => empty_with(OverlayTile::StartDoor),
        TileSelection::ExitDoor => empty_with(OverlayTile::ExitDoor),
        // On a ladder: both (a ladder down into a spike pit)
        TileSelection::Spikes => empty_with(match overlay_now {
            OverlayTile::Ladder | OverlayTile::LadderSpikes => OverlayTile::LadderSpikes,
            _ => OverlayTile::Spikes,
        }),
        TileSelection::Erase => None,
    }
}

/// The tile columns a box covers. A right edge exactly on a tile border does
/// not cover the next tile, and `floor` (not `as i32`) keeps negative
/// coordinates right.
fn columns(bb: &BoundingBox) -> std::ops::RangeInclusive<i32> {
    bb.x.floor() as i32..=(bb.x + bb.w - EPS).floor() as i32
}

/// The `y` that puts an object's bottom on the first floor below `bb`. Solid
/// tiles and one-way platforms count as floor.
fn snap_to_floor(map: &(impl MapLike + ?Sized), bb: &BoundingBox) -> f32 {
    let is_floor = |x: i32, y: i32| map.is_solid_at_tile(x, y) || map.is_platform_at(x, y);
    let mut y = bb.y.floor() as i32;

    while !columns(bb).any(|x| is_floor(x, y + 1)) {
        y += 1;
    }
    y as f32 + (1.0 - bb.h) - EPS
}

/// The `y` that puts an object's top against the first ceiling above `bb`.
/// Platforms don't count: they can be passed from below.
fn snap_to_ceiling(map: &(impl MapLike + ?Sized), bb: &BoundingBox) -> f32 {
    let mut y = bb.y.floor() as i32;

    while !columns(bb).any(|x| map.is_solid_at_tile(x, y - 1)) {
        y -= 1;
    }
    y as f32 + EPS
}

/// Flips the snake optimizer tries per press: about a second in a debug
/// build.
const OPTIMIZE_TRIES: u32 = 500;

impl GameStateDebugMenu for Editor {
    fn mouse_drawing(&mut self, coords: MouseCoords, debug_menu: &DebugMenu) {
        let (x, y) = coords.as_i();
        let EditorSelection::Tiles { selection } = &debug_menu.editor_selection else {
            return;
        };
        let overlay_now = self.map().get_at(x, y).1;
        let paint = tile_paint(*selection, overlay_now);
        if self.layer().is_some() {
            let (base, overlay) = (paint.map(|p| p.0), paint.map(|p| p.1));
            self.edit_layer(|layer| layer.set(x, y, base, overlay));
        } else if let Some((base, overlay)) = paint {
            self.map_mut().set_base(x, y, base);
            self.map_mut().set_overlay(x, y, overlay);
        }
    }

    fn mouse_button_event(&mut self, coords: MouseCoords, stage: &mut DebugMenu) {
        match &stage.editor_selection {
            EditorSelection::Objects { selection } => {
                let template_type = match selection {
                    ObjectSelection::Remove => {
                        self.objects_mut().retain(|template| {
                            let bb = template.get_bb();
                            !(coords.x > bb.x
                                && coords.x < bb.x + bb.w
                                && coords.y > bb.y
                                && coords.y < bb.y + bb.h)
                        });
                        return;
                    }
                    ObjectSelection::Place(template_type) => *template_type,
                };

                let template = ObjectTemplate::new(coords.x, coords.y, template_type);
                let bb = template.get_bb();

                match (stage.snap_top, stage.snap_bottom) {
                    (false, false) => {
                        self.objects_mut().push(template);
                    }
                    (_, true) => {
                        let y = snap_to_floor(self.map(), &bb);
                        self.objects_mut()
                            .push(ObjectTemplate::new(coords.x, y, template_type));
                    }
                    (true, _) => {
                        let y = snap_to_ceiling(self.map(), &bb);
                        self.objects_mut()
                            .push(ObjectTemplate::new(coords.x, y, template_type));
                    }
                }
            }
            EditorSelection::Doors { selection } => {
                let coords = coords.as_i();
                let (x, y) = coords;
                // Doors belong to the base: variants and door layers can't
                // change them
                if self.layer().is_none() {
                    match selection {
                        DoorSelection::Place(dir) => self.room.set_door(x, y, *dir),
                        DoorSelection::Remove => self.room.remove_door(x, y),
                    }
                }
            }
            EditorSelection::Tiles { .. } => {} // This one is handled in the drawing function
        }
    }

    fn mouse_right_click(&mut self, coords: MouseCoords, screen: (f32, f32)) {
        // The topmost (last drawn) object under the mouse, if any: the
        // layer's objects are drawn over the base's
        let under_mouse = |templates: &[ObjectTemplate]| {
            templates.iter().rposition(|template| {
                let bb = template.get_bb();
                coords.x > bb.x
                    && coords.x < bb.x + bb.w
                    && coords.y > bb.y
                    && coords.y < bb.y + bb.h
            })
        };
        let in_variant = self
            .current_layer()
            .and_then(|layer| under_mouse(&layer.object_templates));
        let found = match in_variant {
            Some(index) => Some((index, true)),
            None => under_mouse(&self.room.object_templates).map(|index| (index, false)),
        };
        self.object_menu = found.map(|(index, in_variant)| ObjectMenu {
            index,
            in_variant,
            screen_pos: screen,
        });
        // No object there: a door toggles editing its layer
        if self.object_menu.is_none() {
            let (x, y) = coords.as_i();
            if let Some(door) = self.room.door_at(x, y) {
                self.toggle_door_layer(door);
            }
        }
    }

    fn close_object_menu(&mut self) -> bool {
        self.object_menu.take().is_some()
    }

    /// Saves the open room to its file, shrunk like Save does, if it differs
    /// from the file. The editor keeps its own copy as it is, so the room
    /// doesn't move under the user. The level list gets the saved room.
    fn autosave(&mut self, stage: &mut DebugMenu) {
        let file_name = stage.current_room_file.clone();
        // No room open, or it was just deleted
        let Some(entry) = stage
            .all_rooms
            .iter_mut()
            .find(|(name, _)| *name == file_name)
        else {
            return;
        };
        let mut room = self.room.clone();
        room.resize_shrink();
        let path = Path::new("rooms").join(&file_name);
        match room.save_json_if_changed(&path) {
            Ok(true) => {
                println!("Autosaved {}", room_name(&file_name));
                entry.1 = room;
            }
            Ok(false) => {}
            Err(err) => eprintln!("Autosave of '{}' failed: {}", path.display(), err),
        }
    }

    fn edit_checkpoint(&mut self) {
        self.checkpoint();
    }

    fn undo_edit(&mut self) {
        self.undo();
    }

    fn redo_edit(&mut self) {
        self.redo();
    }

    fn render_ui(&mut self, ui: &mut Ui, stage: &mut DebugMenu) {
        self.object_menu_window(ui.ctx());
        tool_palette(ui, stage);
        ui.separator();
        self.level_list(ui, stage);
        ui.separator();
        self.room_controls(ui, stage);
    }
}

impl Editor {
    /// The objects that placing and removing work on: the selected layer's
    /// (variant or door layer), or the base room's.
    fn objects_mut(&mut self) -> &mut Vec<ObjectTemplate> {
        self.objects_of_mut(true)
    }

    /// The selected layer's objects (`in_variant`, if one is selected) or the base room's.
    fn objects_of_mut(&mut self, in_variant: bool) -> &mut Vec<ObjectTemplate> {
        if in_variant && self.layer().is_some() {
            return self.layer_objects_mut().expect("a layer is selected");
        }
        &mut self.room.object_templates
    }

    /// The right-click menu of a placed object: its chance and Delete. Open
    /// until closed, deleted or a click in the room.
    fn object_menu_window(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.object_menu else {
            return;
        };
        let Some(template) = self.objects_of_mut(menu.in_variant).get_mut(menu.index) else {
            self.object_menu = None;
            return;
        };
        let (mut open, mut delete) = (true, false);
        let ppp = ctx.pixels_per_point();
        egui::Window::new(format!("{:?}", template.object_type()))
            .id(egui::Id::new("object_menu"))
            .fixed_pos(egui::pos2(menu.screen_pos.0 / ppp, menu.screen_pos.1 / ppp))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                let mut percent = (template.chance * 100.0).round();
                let slider = egui::Slider::new(&mut percent, 0.0..=100.0)
                    .integer()
                    .suffix(" %")
                    .text("Chance");
                if ui.add(slider).changed() {
                    template.chance = percent / 100.0;
                }
                delete = ui.button("Delete").clicked();
            });
        if delete {
            self.objects_of_mut(menu.in_variant).remove(menu.index);
        }
        if delete || !open {
            self.object_menu = None;
        }
    }

    /// Playing the room as it is now (unsaved edits included), with a new
    /// random seed (so the chances, the variants, the connected doors and
    /// the door the player starts at are rolled again every time; the
    /// selected variant is always on).
    /// The test player's position is where they start if no door is on.
    fn room_play(&self) -> RoomPlay {
        let bb = self.player().bb;
        RoomPlay::new(self.room.clone(), self.variant(), (bb.x, bb.y))
    }

    /// Opens the room at `index` of the level list.
    fn open_room(&mut self, stage: &mut DebugMenu, index: usize) {
        let (file_name, room) = &stage.all_rooms[index];
        self.load_room(room.clone());
        stage.current_room_file = file_name.clone();
    }

    /// The level list, by name: a filter bar, then one row per room that
    /// passes it, with an icon for each thing the room has, packed one after
    /// another in a fixed order.
    fn level_list(&mut self, ui: &mut Ui, stage: &mut DebugMenu) {
        level_filter_bar(ui, stage);

        let filter = stage.level_filter;
        let shown: Vec<usize> = (0..stage.all_rooms.len())
            .filter(|&index| filter.is_none_or(|f| f.matches(&stage.all_rooms[index].1)))
            .collect();
        let enemies = enemy_icons();
        // Wide and tall enough for any row and room count, so the window
        // doesn't change size when the filter changes
        let icons_width = (2 + enemies.len()) as f32 * (LIST_ICON_SIZE + LIST_ICON_GAP);
        let mut open: Option<usize> = None;
        let mut toggle_enabled: Option<usize> = None;

        TableBuilder::new(ui)
            .id_salt("level_list")
            .striped(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .min_scrolled_height(LEVEL_LIST_HEIGHT)
            .max_scroll_height(LEVEL_LIST_HEIGHT)
            .auto_shrink([false, false])
            .column(Column::auto())
            .column(Column::auto().at_least(90.0))
            .column(Column::auto().at_least(icons_width))
            .body(|body| {
                body.rows(LIST_ICON_SIZE + 2.0, shown.len(), |mut row| {
                    let index = shown[row.index()];
                    let (file_name, room) = &stage.all_rooms[index];
                    let is_current = *file_name == stage.current_room_file;
                    row.set_selected(is_current);
                    row.col(|ui| {
                        // Disabled rooms are left out of map generation
                        let mut enabled = !room.disabled;
                        if ui
                            .add(egui::Checkbox::without_text(&mut enabled))
                            .on_hover_text("Enabled (used by the map generator)")
                            .changed()
                        {
                            toggle_enabled = Some(index);
                        }
                    });
                    row.col(|ui| {
                        let name = match room.variants.len() {
                            0 => room_name(file_name).to_string(),
                            n => format!("{} (+{n})", room_name(file_name)),
                        };
                        if ui
                            .selectable_label(is_current, name)
                            .on_hover_text("(+N): the room's variants, each on half the time")
                            .clicked()
                        {
                            open = Some(index);
                        }
                    });
                    row.col(|ui| {
                        ui.spacing_mut().item_spacing.x = LIST_ICON_GAP;
                        let icon = |ui: &mut Ui, icon: Icon| {
                            ui.add(
                                egui::Image::new(icon)
                                    .fit_to_exact_size(Vec2::splat(LIST_ICON_SIZE)),
                            );
                        };
                        if room.has_start_door() {
                            icon(ui, start_door_icon());
                        }
                        if room.get_exit_pos().is_some() {
                            icon(ui, exit_door_icon());
                        }
                        for (object_type, enemy_icon) in &enemies {
                            if has_enemy_in_any_version(room, *object_type) {
                                icon(ui, enemy_icon.clone());
                            }
                        }
                    });
                });
            });

        if let Some(index) = toggle_enabled {
            // Save only the flag: the file's own room with `disabled` flipped. The
            // edited room keeps its unsaved changes but gets the new flag, so a
            // later Save doesn't undo it.
            let (file_name, room) = &mut stage.all_rooms[index];
            room.disabled = !room.disabled;
            room.save_json(Path::new("rooms").join(&*file_name));
            if *file_name == stage.current_room_file {
                self.room.disabled = room.disabled;
            }
        }
        if let Some(index) = open {
            self.autosave(stage);
            self.open_room(stage, index);
        }
    }

    /// The open room's name and size, Save, Del and New room.
    fn room_controls(&mut self, ui: &mut Ui, stage: &mut DebugMenu) {
        let mut reload_rooms = false;

        if !stage.current_room_file.is_empty() {
            ui.label(format!(
                "{}  {} x {}",
                room_name(&stage.current_room_file),
                self.room.w,
                self.room.h
            ));
        }
        self.variant_controls(ui);
        ui.checkbox(&mut self.room.flippable, "Flip")
            .on_hover_text("The map generator mirrors the room left-right half the time");
        ui.add(egui::Slider::new(&mut self.snake_path_steps, 0..=3000).text("Snake path"))
            .on_hover_text("How many tiles ahead the line along a placed snake's path looks");
        if ui
            .button("Optimize for snakes")
            .on_hover_text(
                "Turns background into wood and wood into background in this layer, so the \
                 snakes go over the room more evenly. Press again to go on; Cmd+Z undoes.",
            )
            .clicked()
        {
            self.optimize_for_snakes(rand::Rng::random(&mut rand::rng()), OPTIMIZE_TRIES);
        }
        ui.horizontal(|ui| {
            if !stage.current_room_file.is_empty() {
                if ui.button("Save").clicked() {
                    self.room.resize_shrink();
                    self.room
                        .save_json(Path::new("rooms").join(&stage.current_room_file));
                    reload_rooms = true;
                }
                if ui.button("Del").clicked() && stage.all_rooms.len() > 2 {
                    let file_name = stage.current_room_file.clone();
                    stage.all_rooms.retain(|(name, _)| *name != file_name);
                    self.open_room(stage, 0);

                    let path = Path::new("rooms").join(&file_name);
                    if let Err(err) = fs::remove_file(&path) {
                        eprintln!("Failed to remove room file '{}': {}", path.display(), err);
                    }
                }
            }

            if ui.button("New room").clicked() {
                self.autosave(stage);
                let path = Room::next_available_file_name();
                let new_room = Room::new_boxed(0, 0, 5, 5);
                new_room.save_json(&path);

                stage.current_room_file = Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.load_room(new_room);

                reload_rooms = true;
            }

            if ui
                .button("Play")
                .on_hover_text("Play this room as a game, from one of its open doors (random)")
                .clicked()
            {
                self.autosave(stage);
                stage.play_request = Some(self.room_play());
            }
        });

        if reload_rooms {
            stage.reload_rooms();
        }
    }
}

impl Editor {
    /// The version selector (Base, V1, V2, ...) and New, Duplicate and
    /// Delete variant. Variants are saved with the room (Save).
    fn variant_controls(&mut self, ui: &mut Ui) {
        let current = self.variant();
        let door_layer = match self.layer() {
            Some(Layer::Door(i)) => self.room.get_doors().get(i).map(|door| door.dir),
            _ => None,
        };
        let mut select: Option<Option<usize>> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Version:");
            if ui
                .selectable_label(current.is_none(), "Base")
                .on_hover_text("The room itself")
                .clicked()
            {
                select = Some(None);
            }
            for index in 0..self.room.variants.len() {
                if ui
                    .selectable_label(current == Some(index), format!("V{}", index + 1))
                    .on_hover_text(format!(
                        "Variant {}: changes painted over the base, there half the time \
                         (on its own roll; Play always turns the selected one on)",
                        index + 1
                    ))
                    .clicked()
                {
                    select = Some(Some(index));
                }
            }
            if let Some(dir) = door_layer {
                let _ = ui
                    .selectable_label(true, format!("Door {}", door_arrow(dir)))
                    .on_hover_text("The layer added when this door is connected");
            }
        });
        ui.horizontal(|ui| {
            if ui
                .button("New variant")
                .on_hover_text("A variant paints changes over the base room, half the time")
                .clicked()
            {
                self.room.variants.push(RoomVariant::default());
                select = Some(Some(self.room.variants.len() - 1));
            }
            if let Some(index) = current {
                if ui.button("Duplicate").clicked() {
                    let copy = self.room.variants[index].clone();
                    self.room.variants.push(copy);
                    select = Some(Some(self.room.variants.len() - 1));
                }
                if ui.button("Delete variant").clicked() {
                    self.room.variants.remove(index);
                    select = Some(None);
                }
            }
        });
        if door_layer.is_some() {
            ui.label("Door layer: added when the door is connected. Right-click the door again to stop; Erase clears.");
        } else if current.is_some() {
            ui.label("Base faded; the eraser brings back the base tile.");
        } else {
            ui.label("Right-click a door to edit its layer (again to stop).");
        }
        if let Some(variant) = select {
            self.select_variant(variant);
        }
    }
}

type Icon = egui::ImageSource<'static>;

/// An arrow for a door's direction, for labels.
fn door_arrow(dir: DoorDir) -> &'static str {
    match dir {
        DoorDir::Left => "←",
        DoorDir::Right => "→",
        DoorDir::Up => "↑",
        DoorDir::Down => "↓",
    }
}

/// A room's name in the editor: its file name without `.json`.
fn room_name(file_name: &str) -> &str {
    file_name.strip_suffix(".json").unwrap_or(file_name)
}

/// Size of the tool buttons' icons.
const TOOL_ICON_SIZE: f32 = 20.0;
/// Size of the icons in the level list's rows.
const LIST_ICON_SIZE: f32 = 22.0;
const LIST_ICON_GAP: f32 = 2.0;
/// The level list's height, whatever the number of rooms shown: it scrolls.
const LEVEL_LIST_HEIGHT: f32 = 300.0;

fn start_door_icon() -> Icon {
    egui::include_image!("../../assets/ui_sprites/start_door.png")
}

fn exit_door_icon() -> Icon {
    egui::include_image!("../../assets/ui_sprites/exit_door.png")
}

fn remove_icon() -> Icon {
    egui::include_image!("../../assets/ui_sprites/remove.png")
}

fn tile_icons() -> [(TileSelection, Icon); 10] {
    [
        (TileSelection::Erase, remove_icon()),
        (
            TileSelection::NotPartOf,
            egui::include_image!("../../assets/ui_sprites/not_part_of.png"),
        ),
        (
            TileSelection::Clear,
            egui::include_image!("../../assets/ui_sprites/clear.png"),
        ),
        (
            TileSelection::Stone,
            egui::include_image!("../../assets/ui_sprites/stone.png"),
        ),
        (
            TileSelection::Wood,
            egui::include_image!("../../assets/ui_sprites/wood.png"),
        ),
        (
            TileSelection::Ladder,
            egui::include_image!("../../assets/ui_sprites/ladder.png"),
        ),
        (
            TileSelection::Platform,
            egui::include_image!("../../assets/ui_sprites/platform.png"),
        ),
        (TileSelection::StartDoor, start_door_icon()),
        (TileSelection::ExitDoor, exit_door_icon()),
        (
            TileSelection::Spikes,
            egui::include_image!("../../assets/ui_sprites/spikes.png"),
        ),
    ]
}

/// Every editor enemy with its icon (cut from the atlas): the Enemies tool and
/// the level list. The list is `enemies::registry::ENEMIES`.
fn enemy_icons() -> Vec<(ObjectTemplateType, Icon)> {
    editor_enemies()
        .map(|kind| (kind.object_type, atlas_icon(kind.sprite)))
        .collect()
}

/// Every item type with its icon: the Items tool.
fn item_icons() -> [(ObjectTemplateType, Icon); 4] {
    [
        (
            ObjectTemplateType::Crate,
            egui::include_image!("../../assets/ui_sprites/crate.png"),
        ),
        (
            ObjectTemplateType::SmallStone,
            egui::include_image!("../../assets/ui_sprites/small_stone.png"),
        ),
        (
            ObjectTemplateType::LargeStone,
            egui::include_image!("../../assets/ui_sprites/large_stone.png"),
        ),
        (
            ObjectTemplateType::Coin,
            egui::include_image!("../../assets/ui_sprites/coin.png"),
        ),
    ]
}

/// Room-to-room doors (the arrows drawn in the editor): the Doors tool and the level list.
fn door_icons() -> [(DoorDir, Icon); 4] {
    [
        (
            DoorDir::Left,
            egui::include_image!("../../assets/ui_sprites/door_left.png"),
        ),
        (
            DoorDir::Right,
            egui::include_image!("../../assets/ui_sprites/door_right.png"),
        ),
        (
            DoorDir::Up,
            egui::include_image!("../../assets/ui_sprites/door_up.png"),
        ),
        (
            DoorDir::Down,
            egui::include_image!("../../assets/ui_sprites/door_down.png"),
        ),
    ]
}

/// The tools, in four labelled rows of icon buttons. Clicking one picks it.
fn tool_palette(ui: &mut Ui, stage: &mut DebugMenu) {
    let current = stage.editor_selection;
    let mut new_selection: Option<EditorSelection> = None;
    let mut button = |ui: &mut Ui, selection: EditorSelection, icon: Icon, hover: String| {
        let image = egui::Image::new(icon).fit_to_exact_size(Vec2::splat(TOOL_ICON_SIZE));
        if ui
            .add(egui::Button::image(image).selected(current == selection))
            .on_hover_text(hover)
            .clicked()
        {
            new_selection = Some(selection);
        }
    };

    ui.strong("Tiles");
    ui.horizontal_wrapped(|ui| {
        for (tile, icon) in tile_icons() {
            button(
                ui,
                EditorSelection::Tiles { selection: tile },
                icon,
                match tile {
                    TileSelection::Erase => "Erase a variant's tile (back to the base)".to_string(),
                    _ => format!("{tile:?}"),
                },
            );
        }
    });

    ui.strong("Enemies");
    ui.horizontal_wrapped(|ui| {
        let remove = ObjectSelection::Remove;
        button(
            ui,
            EditorSelection::Objects { selection: remove },
            remove_icon(),
            "Remove an enemy or item (or right-click it)".to_string(),
        );
        for (object_type, icon) in enemy_icons() {
            let selection = ObjectSelection::Place(object_type);
            button(
                ui,
                EditorSelection::Objects { selection },
                icon,
                format!("{object_type:?}"),
            );
        }
    });

    ui.strong("Items");
    ui.horizontal_wrapped(|ui| {
        for (object_type, icon) in item_icons() {
            let selection = ObjectSelection::Place(object_type);
            button(
                ui,
                EditorSelection::Objects { selection },
                icon,
                format!("{object_type:?}"),
            );
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut stage.snap_bottom, "Snap bottom");
        ui.checkbox(&mut stage.snap_top, "Snap top");
    });

    ui.strong("Doors");
    ui.horizontal_wrapped(|ui| {
        let remove = DoorSelection::Remove;
        button(
            ui,
            EditorSelection::Doors { selection: remove },
            remove_icon(),
            "Remove".to_string(),
        );
        for (dir, icon) in door_icons() {
            let selection = DoorSelection::Place(dir);
            button(
                ui,
                EditorSelection::Doors { selection },
                icon,
                format!("{dir:?}"),
            );
        }
    });

    if let Some(selection) = new_selection {
        stage.editor_selection = selection;
    }
}

/// The level list's filter: a button for each thing a room's row can show;
/// one can be on at a time. Then the number of rooms shown.
fn level_filter_bar(ui: &mut Ui, stage: &mut DebugMenu) {
    let mut choices = vec![
        (
            LevelFilter::StartDoor,
            start_door_icon(),
            "Start door".to_string(),
        ),
        (
            LevelFilter::ExitDoor,
            exit_door_icon(),
            "Exit door".to_string(),
        ),
    ];
    for (object_type, icon) in enemy_icons() {
        let hover = format!("{object_type:?} (in any version)");
        choices.push((LevelFilter::Enemy(object_type), icon, hover));
    }
    ui.horizontal_wrapped(|ui| {
        for (choice, icon, hover) in choices {
            let on = stage.level_filter == Some(choice);
            let image = egui::Image::new(icon).fit_to_exact_size(Vec2::splat(TOOL_ICON_SIZE));
            if ui
                .add(egui::Button::image(image).selected(on))
                .on_hover_text(hover)
                .clicked()
            {
                stage.level_filter = (!on).then_some(choice);
            }
        }
    });
    // Always shown, so the window doesn't change size
    let shown = match stage.level_filter {
        Some(filter) => stage
            .all_rooms
            .iter()
            .filter(|(_, room)| filter.matches(room))
            .count(),
        None => stage.all_rooms.len(),
    };
    ui.label(format!("{shown} / {} rooms", stage.all_rooms.len()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlay(selection: TileSelection, now: OverlayTile) -> OverlayTile {
        tile_paint(selection, now).unwrap().1
    }

    /// A slime (10 px wide, 10 px high) with its top-left corner at `(x, y)`.
    fn slime_bb(x: f32, y: f32) -> BoundingBox {
        ObjectTemplate::new(x, y, ObjectTemplateType::Slime).get_bb()
    }

    const SLIME_H: f32 = 10.0 / 16.0;

    /// Where the bottom of a slime that was snapped from `(x, y)` ends up.
    fn floor_bottom(room: &Room, x: f32, y: f32) -> f32 {
        snap_to_floor(room, &slime_bb(x, y)) + SLIME_H
    }

    fn ceiling_top(room: &Room, x: f32, y: f32) -> f32 {
        snap_to_ceiling(room, &slime_bb(x, y))
    }

    #[test]
    fn snap_to_floor_lands_on_the_floor_below() {
        let room = Room::from_ascii(0, 0, &["#####", "#...#", "#...#", "#...#", "#####"]);
        let bottom = floor_bottom(&room, 1.2, 1.1);
        assert!((bottom - 4.0).abs() < 0.001, "bottom {bottom}");
    }

    #[test]
    fn snap_to_floor_works_at_negative_x() {
        // The slime is over tile -1 (solid below); tile 0 has a hole.
        let room = Room::from_ascii(-3, 0, &["......", "......", "###.##", "######"]);
        let bottom = floor_bottom(&room, -0.8, 0.5);
        assert!((bottom - 2.0).abs() < 0.001, "bottom {bottom}");
    }

    #[test]
    fn snap_to_floor_ignores_the_column_its_right_edge_only_touches() {
        // Right edge is exactly at x = 1.0, so the slime does not cover tile 1.
        let room = Room::from_ascii(0, 0, &["..", "..", ".#", "##"]);
        let bottom = floor_bottom(&room, 0.375, 0.5);
        assert!((bottom - 3.0).abs() < 0.001, "bottom {bottom}");
    }

    #[test]
    fn snap_to_floor_lands_on_a_platform() {
        let room = Room::from_ascii(0, 0, &["...", "...", ".-.", "...", "###"]);
        let bottom = floor_bottom(&room, 1.2, 0.5);
        assert!((bottom - 2.0).abs() < 0.001, "bottom {bottom}");
    }

    #[test]
    fn snap_to_ceiling_hits_the_ceiling_above() {
        let room = Room::from_ascii(0, 0, &["#####", "#...#", "#...#", "#...#", "#####"]);
        let top = ceiling_top(&room, 1.2, 3.1);
        assert!((top - 1.0).abs() < 0.001, "top {top}");
    }

    #[test]
    fn snap_to_ceiling_works_at_negative_x() {
        let room = Room::from_ascii(-3, 0, &["######", "###.##", "......", "......"]);
        let top = ceiling_top(&room, -0.8, 2.5);
        assert!((top - 2.0).abs() < 0.001, "top {top}");
    }

    #[test]
    fn snap_to_ceiling_ignores_the_column_its_right_edge_only_touches() {
        let room = Room::from_ascii(0, 0, &["##", ".#", "..", ".."]);
        // Right edge exactly at x = 1.0 again, so only tile 0 counts.
        let top = ceiling_top(&room, 0.375, 3.0);
        assert!((top - 1.0).abs() < 0.001, "top {top}");
    }

    #[test]
    fn snapping_is_the_same_mirrored() {
        let rows = ["#######", "#.....#", "#..#..#", "#.....#", "#######"];
        let mirrored: Vec<String> = rows
            .iter()
            .map(|r| r.chars().rev().collect::<String>())
            .collect();
        let mirrored: Vec<&str> = mirrored.iter().map(|r| r.as_str()).collect();
        let a = Room::from_ascii(0, 0, &rows);
        let b = Room::from_ascii(0, 0, &mirrored);
        let w = 10.0 / 16.0;
        for x in [1.1, 1.5, 2.2, 3.3, 4.4] {
            // Mirror the left edge: x -> 7 - (x + w)
            let mx = 7.0 - (x + w);
            assert_eq!(floor_bottom(&a, x, 1.2), floor_bottom(&b, mx, 1.2), "x {x}");
            assert_eq!(ceiling_top(&a, x, 3.2), ceiling_top(&b, mx, 3.2), "x {x}");
        }
    }

    #[test]
    fn ladder_and_platform_combine_either_way() {
        use OverlayTile::*;
        assert_eq!(overlay(TileSelection::Ladder, Platform), LadderPlatform);
        assert_eq!(overlay(TileSelection::Platform, Ladder), LadderPlatform);
    }

    #[test]
    fn ladder_and_spikes_combine_either_way() {
        use OverlayTile::*;
        assert_eq!(overlay(TileSelection::Ladder, Spikes), LadderSpikes);
        assert_eq!(overlay(TileSelection::Spikes, Ladder), LadderSpikes);
    }

    /// Painting repeats on every mouse move while the button is held.
    #[test]
    fn painting_again_keeps_the_combination() {
        use OverlayTile::*;
        for selection in [TileSelection::Ladder, TileSelection::Platform] {
            assert_eq!(overlay(selection, LadderPlatform), LadderPlatform);
        }
        for selection in [TileSelection::Ladder, TileSelection::Spikes] {
            assert_eq!(overlay(selection, LadderSpikes), LadderSpikes);
        }
    }

    #[test]
    fn other_tools_replace_a_combination() {
        use OverlayTile::*;
        assert_eq!(overlay(TileSelection::Platform, LadderSpikes), Platform);
        assert_eq!(overlay(TileSelection::Spikes, LadderPlatform), Spikes);
        assert_eq!(overlay(TileSelection::Clear, LadderPlatform), None);
    }
}
