use miniquad::*;

use egui_miniquad as egui_mq;
use platosku2::camera::Camera;
use platosku2::debug_menu::play::{USAGE, find_room, parse_args, room_start_pos};
use platosku2::debug_menu::{
    DebugMenu, EditorSelection, GameStateDebugMenu, RoomPlay, StartRoom, TileSelection,
};
use platosku2::render::{DrawableGameState, Renderer};
use platosku2::sound_handler::SoundHandler;
use platosku2::state::game_state::{Editor, Game};
use platosku2::state::{GameState, InputState};

trait FullGameState: GameState + DrawableGameState + GameStateDebugMenu {}
impl<T: GameState + DrawableGameState + GameStateDebugMenu> FullGameState for T {}

/// Playing the editor's room (its Play button). The editor is kept as it was,
/// unsaved edits included, and comes back on Edit.
struct PlayingRoom {
    editor: Box<dyn FullGameState>,
    play: RoomPlay,
}

struct Stage {
    egui_mq: egui_mq::EguiMq,

    sound_handler: SoundHandler,

    input: InputState,
    state: Box<dyn FullGameState>,
    /// Set while a room from the editor is being played (`state` is then that
    /// game).
    playing: Option<PlayingRoom>,
    /// `--seed`: every start of a played room (Play, R) uses this seed.
    fixed_seed: Option<u64>,
    renderer: Renderer,
    camera: Camera,

    last_time: f64,
    last_time_ups: f64,
    updates: u32,
    frames: u32,
    accumulator: f64,
    time_spent_drawing: f64,
    time_spent_updating: f64,

    mouse_pressed: bool,

    debug_menu: DebugMenu,
}

impl Stage {
    /// A normal game, or with `playing` (`cargo run -- r_016`) that room
    /// played from the editor.
    fn new(
        width: i32,
        height: i32,
        debug_menu: DebugMenu,
        playing: Option<PlayingRoom>,
        fixed_seed: Option<u64>,
    ) -> Stage {
        println!("Stage new");

        let mut renderer = Renderer::new();
        let state: Box<dyn FullGameState> = match &playing {
            Some(PlayingRoom { play, .. }) => Box::new(play.build_game()),
            None => Box::new(Game::new()),
        };

        let egui_mq = egui_mq::EguiMq::new(&mut *renderer.ctx);
        egui_extras::install_image_loaders(egui_mq.egui_ctx());

        Stage {
            egui_mq,
            sound_handler: SoundHandler::new(),
            state,
            playing,
            fixed_seed,
            renderer,
            last_time: date::now(),
            updates: 0,
            frames: 0,
            accumulator: 0.0,
            last_time_ups: date::now(),
            time_spent_drawing: 0.0,
            time_spent_updating: 0.0,
            mouse_pressed: false,
            debug_menu,
            input: InputState::default(),
            camera: Camera::new(0.0, 0.0, 2.0, width as f32, height as f32),
        }
    }

    /// Starts the played room again from the beginning, with a new seed (the
    /// chances are rolled again).
    fn restart_room(&mut self) {
        if let Some(playing) = &mut self.playing {
            playing.play = match self.fixed_seed {
                Some(seed) => playing.play.reseeded(seed),
                None => playing.play.rerolled(),
            };
            self.state = Box::new(playing.play.build_game());
        }
    }

    fn handle_editor_tile_drawing(&mut self, x: f32, y: f32) {
        let coords = self.camera.screen_to_tile(x, y);
        self.state.mouse_drawing(coords, &self.debug_menu);
    }
}

impl EventHandler for Stage {
    fn update(&mut self) {
        let update_start = date::now();
        let mut frame_time = update_start - self.last_time;
        self.last_time = update_start;

        if frame_time > 1.0 / 10.0 {
            frame_time = 1.0 / 10.0;
        }

        self.accumulator += frame_time;

        let dt = 1.0 / 60.0;

        while self.accumulator >= dt {
            // After the game is over: a new run, or the played room again.
            if self.state.is_game_over() && self.input.jump_pressed {
                if self.playing.is_some() {
                    self.restart_room();
                } else {
                    self.state = Box::new(Game::new());
                }
                self.input.jump_pressed = false;
            }
            self.state.update(&self.input, &self.sound_handler); // HERE is the actual game call
            self.sound_handler.end_tick();
            self.state
                .update_camera(&mut self.camera, !self.debug_menu.zoom_show_full); // HERE is the actual game call
            self.updates += 1;
            self.accumulator -= dt;

            self.input.swing_pressed = false;
            self.input.jump_pressed = false;
        }

        let elapsed = update_start - self.last_time_ups;
        let update_total = date::now() - update_start;
        self.time_spent_updating += update_total;

        if elapsed >= 1.0 {
            let fps = self.frames as f64 / elapsed;
            let ups = self.updates as f64 / elapsed;
            let ratio_of_time_updating = self.time_spent_updating / elapsed;
            let ratio_of_time_drawing = self.time_spent_drawing / elapsed;
            self.time_spent_updating = 0.0;
            self.time_spent_drawing = 0.0;
            println!(
                "FPS: {:.2}, UPS: {:.2}, updat: {:.4} draw: {:.4}",
                fps, ups, ratio_of_time_updating, ratio_of_time_drawing
            );
            self.frames = 0;
            self.updates = 0;
            self.last_time_ups = update_start;
        }
    }

    fn draw(&mut self) {
        // Game
        let draw_start = date::now();

        self.renderer.draw(
            self.state.as_mut(),
            &self.camera,
            self.debug_menu.show_dark,
            self.input.show_map || self.debug_menu.show_big_map,
        );
        self.frames += 1;
        let draw_total = date::now() - draw_start;
        self.time_spent_drawing += draw_total;

        // GUI
        let mut edit_clicked = false;
        let mut restart_clicked = false;
        self.egui_mq
            .run(&mut *self.renderer.ctx, |_mq_ctx, egui_ctx| {
                // Starts in the bottom left corner, out of the way of the HUD
                // counters in the top left. It can still be dragged elsewhere.
                let screen = egui_ctx.screen_rect();
                egui::Window::new("Debug")
                    .pivot(egui::Align2::LEFT_BOTTOM)
                    .default_pos(egui::pos2(screen.left() + 10.0, screen.bottom() - 10.0))
                    .show(egui_ctx, |ui| {
                        if self.playing.is_some() {
                            ui.label(format!(
                                "Playing {}",
                                self.debug_menu.current_room_file.trim_end_matches(".json")
                            ));
                            ui.horizontal(|ui| {
                                edit_clicked = ui.button("Edit").clicked();
                                restart_clicked = ui.button("Restart (R)").clicked();
                            });
                            ui.add(egui::Checkbox::new(
                                &mut self.debug_menu.show_enemy_states,
                                "Show enemy states",
                            ));
                            return;
                        }

                        let previous_selection = self.debug_menu.is_game;
                        egui::ComboBox::from_id_salt("Select one!")
                            .selected_text(if self.debug_menu.is_game {
                                "Game"
                            } else {
                                "Editor"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.debug_menu.is_game, false, "Editor");
                                ui.selectable_value(&mut self.debug_menu.is_game, true, "Game");
                            });
                        if previous_selection != self.debug_menu.is_game {
                            if self.debug_menu.is_game {
                                self.state.autosave(&mut self.debug_menu);
                                self.state = Box::new(Game::new());
                            } else {
                                let mut editor = Editor::new();
                                let (file_name, room) = &self.debug_menu.all_rooms[0];
                                editor.load_room(room.clone());
                                self.debug_menu.current_room_file = file_name.clone();
                                self.state = Box::new(editor);
                                self.debug_menu.editor_selection = EditorSelection::Tiles {
                                    selection: TileSelection::Stone,
                                }
                            }
                        }

                        self.state.render_ui(ui, &mut self.debug_menu)
                    });

                if self.debug_menu.show_enemy_states {
                    draw_enemy_states(egui_ctx, &self.camera, &self.state.enemy_states());
                }
            });

        if let Some(mut play) = self.debug_menu.play_request.take() {
            if let Some(seed) = self.fixed_seed {
                play = play.reseeded(seed);
            }
            let game = Box::new(play.build_game());
            let editor = std::mem::replace(&mut self.state, game);
            self.playing = Some(PlayingRoom { editor, play });
        } else if edit_clicked {
            if let Some(playing) = self.playing.take() {
                self.state = playing.editor;
            }
        } else if restart_clicked {
            self.restart_room();
        }

        // Edits finish when no mouse button is held (a paint stroke, a slider
        // drag), so each is one undo step
        let pointer_down = self.egui_mq.egui_ctx().input(|i| i.pointer.any_down());
        if !self.mouse_pressed && !pointer_down {
            self.state.edit_checkpoint();
        }

        self.egui_mq.draw(&mut *self.renderer.ctx);

        self.renderer.ctx.commit_frame();
    }

    /// Closing the window saves the room open in the editor (also while
    /// playing it).
    fn quit_requested_event(&mut self) {
        match &mut self.playing {
            Some(playing) => playing.editor.autosave(&mut self.debug_menu),
            None => self.state.autosave(&mut self.debug_menu),
        }
    }

    fn resize_event(&mut self, width: f32, height: f32) {
        self.camera.on_resize(width, height);
    }

    fn key_down_event(&mut self, keycode: KeyCode, keymods: KeyMods, repeat: bool) {
        // Undo (Cmd+Z, Ctrl+Z) and redo (with Shift) in the editor; Z alone jumps
        let command = keymods.logo || keymods.ctrl;
        if keycode == KeyCode::Z && command {
            if !self.egui_mq.egui_ctx().wants_keyboard_input() {
                if keymods.shift {
                    self.state.redo_edit();
                } else {
                    self.state.undo_edit();
                }
            }
            self.egui_mq.key_down_event(keycode, keymods);
            return;
        }
        match keycode {
            KeyCode::Left => self.input.left = true,
            KeyCode::Right => self.input.right = true,
            KeyCode::Up => self.input.up = true,
            KeyCode::M => self.input.show_map = true,
            KeyCode::X => {
                if !repeat && !self.input.swing_held {
                    self.input.swing_pressed = true
                }
                self.input.swing_held = true
            }
            KeyCode::Z => {
                if !repeat && !self.input.jump_held {
                    self.input.jump_pressed = true
                }
                self.input.jump_held = true
            }
            KeyCode::Down => self.input.down = true,
            KeyCode::R if !repeat && !self.egui_mq.egui_ctx().wants_keyboard_input() => {
                self.restart_room()
            }
            _ => {}
        }
        self.egui_mq.key_down_event(keycode, keymods);
    }

    fn key_up_event(&mut self, keycode: KeyCode, keymods: KeyMods) {
        match keycode {
            KeyCode::Left => self.input.left = false,
            KeyCode::Right => self.input.right = false,
            KeyCode::Up => self.input.up = false,
            KeyCode::M => self.input.show_map = false,
            KeyCode::X => self.input.swing_held = false,
            KeyCode::Z => self.input.jump_held = false,
            KeyCode::Down => self.input.down = false,
            _ => {}
        }
        self.egui_mq.key_up_event(keycode, keymods);
    }

    fn mouse_wheel_event(&mut self, dx: f32, dy: f32) {
        self.camera.zoom_scroll(dy);
        self.egui_mq.mouse_wheel_event(dx, dy);
    }

    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        self.egui_mq.mouse_motion_event(x, y);

        if self.egui_mq.egui_ctx().wants_pointer_input() {
            return;
        }

        if self.mouse_pressed {
            self.handle_editor_tile_drawing(x, y);
        }
    }

    fn mouse_button_down_event(&mut self, mb: MouseButton, x: f32, y: f32) {
        // The right button opens the editor's object menu instead of painting
        self.mouse_pressed = mb != MouseButton::Right;

        self.egui_mq.mouse_button_down_event(mb, x, y);

        if self.egui_mq.egui_ctx().wants_pointer_input() {
            return;
        }

        let coords = self.camera.screen_to_tile(x, y);

        if mb == MouseButton::Right {
            self.state.mouse_right_click(coords, (x, y));
            return;
        }
        // A click in the room only closes the editor's object menu
        if self.state.close_object_menu() {
            self.mouse_pressed = false;
            return;
        }

        self.handle_editor_tile_drawing(x, y);

        self.state.mouse_button_event(coords, &mut self.debug_menu)
    }

    fn mouse_button_up_event(&mut self, mb: MouseButton, x: f32, y: f32) {
        self.mouse_pressed = false;

        self.egui_mq.mouse_button_up_event(mb, x, y);
    }

    fn char_event(&mut self, character: char, _keymods: KeyMods, _repeat: bool) {
        self.egui_mq.char_event(character);
    }
}

/// Opens the editor on the room `start` names and plays it (`cargo run --
/// r_016`). The editor's test player stands at the room's first door (Play starts
/// at a random open door instead, if any). Exits with the room list if there is no such
/// room.
fn start_room(debug_menu: &mut DebugMenu, start: &StartRoom) -> PlayingRoom {
    let Some(index) = find_room(&debug_menu.all_rooms, &start.room) else {
        eprintln!("No room '{}' in rooms/. The rooms:", start.room);
        let names: Vec<&str> = debug_menu
            .all_rooms
            .iter()
            .map(|(file, _)| file.trim_end_matches(".json"))
            .collect();
        eprintln!("  {}", names.join(" "));
        std::process::exit(2);
    };
    let (file_name, room) = debug_menu.all_rooms[index].clone();
    let variant = start.variant.map(|n| n - 1);
    if let Some(n) = start.variant
        && n > room.variants.len()
    {
        eprintln!(
            "{} has {} variant(s); no variant {n}",
            file_name.trim_end_matches(".json"),
            room.variants.len()
        );
        std::process::exit(2);
    }

    let mut editor = Editor::new();
    editor.load_room(room);
    editor.select_variant(variant);
    let (x, y) = room_start_pos(&editor.room.resolve(&Vec::from_iter(variant)));
    editor.player_mut().bb.x = x;
    editor.player_mut().bb.y = y;

    debug_menu.current_room_file = file_name;
    debug_menu.is_game = false;
    debug_menu.editor_selection = EditorSelection::Tiles {
        selection: TileSelection::Stone,
    };
    let room = editor.room.clone();
    let play = match start.seed {
        Some(seed) => RoomPlay::with_seed(room, (x, y), seed).with_selected_variant(variant),
        None => RoomPlay::new(room, variant, (x, y)),
    };
    PlayingRoom {
        editor: Box::new(editor),
        play,
    }
}

/// Writes each enemy's state above it (see `DebugMenu::show_enemy_states`),
/// in small text with a dark shadow, behind the debug windows.
fn draw_enemy_states(ctx: &egui::Context, camera: &Camera, states: &[(f32, f32, &str)]) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("enemy_states"),
    ));
    let ppp = ctx.pixels_per_point();
    let font = egui::FontId::monospace(11.0);
    for &(x, y, state) in states {
        // A little above the enemy (and its health bar).
        let (sx, sy) = camera.tile_to_screen(x, y - 0.35);
        let pos = egui::pos2(sx / ppp, sy / ppp);
        for (offset, color) in [
            (egui::vec2(1.0, 1.0), egui::Color32::BLACK),
            (egui::vec2(0.0, 0.0), egui::Color32::WHITE),
        ] {
            painter.text(
                pos + offset,
                egui::Align2::CENTER_BOTTOM,
                state,
                font.clone(),
                color,
            );
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = match parse_args(&args) {
        Ok(start) => start,
        Err(err) => {
            if !err.is_empty() {
                eprintln!("{err}");
            }
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    // Before the window opens, so a wrong room name only prints the list.
    let mut debug_menu = DebugMenu::new();
    let fixed_seed = start.as_ref().and_then(|s| s.seed);
    let playing = start.map(|start| start_room(&mut debug_menu, &start));
    miniquad::start(
        conf::Conf {
            window_title: String::from("Miniquad Dual-Grid Tilemap"),
            high_dpi: false,
            window_width: 800,
            window_height: 600,
            ..Default::default()
        },
        move || {
            let (w, h) = window::screen_size();
            Box::new(Stage::new(
                w as i32, h as i32, debug_menu, playing, fixed_seed,
            ))
        },
    );
}
