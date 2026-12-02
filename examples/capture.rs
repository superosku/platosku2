//! Plays an input script with real rendering and saves a PNG screenshot at every
//! `snap` marker (and optionally every N ticks).
//!
//!     cargo run --example capture -- scripts/jump_demo.txt [--out DIR] [--every N] [--big-map] [--reveal]
//!     cargo run --example capture -- --editor rooms/r_005.json [--variant N] [--menu I] [--out DIR]
//!     cargo run --example capture -- --editor rooms/
//!
//! `--big-map` draws the big map (as if M were held) instead of the corner minimap.
//! `--reveal` shows every room on the minimap, visited or not (the debug
//! window's "Reveal whole map"), e.g. to look at generated maps.
//!
//! `--editor` draws the editor's world view (tiles, doors, enemy and item spawns,
//! chances, a variant over its faded base) of a room file, one PNG per version
//! (`<room>_v0.png` the base, `_v1` the first variant, ...), or of every room
//! in a folder. `--variant N` draws only version N. `--menu I` opens the
//! right-click menu of object I (of the version's own objects: the variant's
//! when a variant is drawn), so it is drawn blinking (highlighted). The egui
//! panels (tool rows, level table, the menu window) are not included.
//! Default output: target/claude/shots/editor/.
//!
//! The game runs one tick per rendered frame (no wall-clock time), so the same
//! script always gives the same screenshots. No window opens: the game is
//! rendered into an offscreen 800x600 texture on a windowless OpenGL context
//! (`render::headless`, macOS only). The egui debug window is not included. Default output: target/claude/shots/<script name>/.

use miniquad::{RenderingBackend, TextureId};
use platosku2::camera::Camera;
use platosku2::render::Renderer;
use platosku2::script::{Script, ScriptEvent, ScriptPlayer};
use platosku2::sim::Sim;
use platosku2::state::GameState;
use platosku2::state::game_state::{Editor, ObjectMenu};
use platosku2::state::map_like::Room;
use std::path::{Path, PathBuf};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

struct Args {
    /// The script, or with `editor` the room file or folder.
    script_path: String,
    editor: bool,
    variant: Option<usize>,
    menu: Option<usize>,
    out_dir: PathBuf,
    clean_out_dir: bool,
    every: Option<u64>,
    big_map: bool,
    reveal: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut script_path = None;
    let mut out_dir = None;
    let mut every = None;
    let mut big_map = false;
    let mut reveal = false;
    let mut editor = false;
    let mut variant = None;
    let mut menu = None;
    let number = |name: &str, value: Option<String>| -> Result<usize, String> {
        let value = value.ok_or(format!("{name} needs a number"))?;
        value
            .parse()
            .map_err(|_| format!("bad {name} value {value:?}"))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out_dir = Some(PathBuf::from(args.next().ok_or("--out needs a directory")?)),
            "--every" => {
                let n = args.next().ok_or("--every needs a number")?;
                let n: u64 = n.parse().map_err(|_| format!("bad --every value {n:?}"))?;
                if n == 0 {
                    return Err("--every must be at least 1".into());
                }
                every = Some(n);
            }
            "--big-map" => big_map = true,
            "--reveal" => reveal = true,
            "--editor" => {
                editor = true;
                script_path = Some(args.next().ok_or("--editor needs a room file or folder")?);
            }
            "--variant" => variant = Some(number("--variant", args.next())?),
            "--menu" => menu = Some(number("--menu", args.next())?),
            _ if script_path.is_none() && !arg.starts_with("--") => script_path = Some(arg),
            _ => return Err(format!("unexpected argument {arg:?}")),
        }
    }
    let script_path = script_path.ok_or("missing script path")?;
    let clean_out_dir = out_dir.is_none();
    let out_dir = out_dir.unwrap_or_else(|| {
        if editor {
            return PathBuf::from("target/claude/shots/editor");
        }
        let stem = Path::new(&script_path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "script".into());
        PathBuf::from("target/claude/shots").join(stem)
    });
    Ok(Args {
        script_path,
        editor,
        variant,
        menu,
        out_dir,
        clean_out_dir,
        every,
        big_map,
        reveal,
    })
}

struct Capture {
    sim: Sim,
    player: ScriptPlayer,
    renderer: Renderer,
    camera: Camera,
    target: TextureId,
    out_dir: PathBuf,
    every: Option<u64>,
    big_map: bool,
    reveal: bool,
    shot_count: u32,
    camera_settled: bool,
}

impl Capture {
    fn render(&mut self) {
        if self.reveal {
            self.sim.game.reveal_map();
        }
        // show_dark, and the small minimap unless --big-map, like the game view.
        self.renderer
            .draw(&mut self.sim.game, &self.camera, true, self.big_map);
    }

    fn save(&mut self, name: &str) {
        let path = self.out_dir.join(format!(
            "{:03}_{}_t{}.png",
            self.shot_count,
            name,
            self.sim.tick()
        ));
        save_png(&mut self.renderer, self.target, &path);
        self.shot_count += 1;
    }
}

impl Capture {
    /// Plays the whole script, saving a PNG at every snap (and every N ticks).
    fn run(&mut self) {
        loop {
            match self.player.advance(&mut self.sim) {
                ScriptEvent::Ticked => {
                    // Same order as the game loop: update, then camera, then draw.
                    if !self.camera_settled {
                        // The camera eases towards the current room, which is only
                        // known after the first tick. Settle it right away so the
                        // screenshots don't show the camera flying in. This does
                        // not touch the game state.
                        for _ in 0..300 {
                            self.sim.game.update_camera(&mut self.camera, false);
                        }
                        self.camera_settled = true;
                    }
                    self.sim.game.update_camera(&mut self.camera, false);
                    // Render every tick, like the game, so the renderer's caches
                    // see the same sequence of frames.
                    self.render();
                    if let Some(every) = self.every
                        && self.sim.tick().is_multiple_of(every)
                    {
                        self.save("every");
                    }
                }
                ScriptEvent::Snap(name) => {
                    self.render();
                    self.save(&name);
                }
                ScriptEvent::Done => break,
            }
            // Each rendered frame ends like a window frame would.
            self.renderer.ctx.commit_frame();
        }
    }
}

/// Saves what was rendered into `target` as a PNG.
fn save_png(renderer: &mut Renderer, target: TextureId, path: &Path) {
    let mut pixels = renderer.read_capture_pixels(target, WIDTH, HEIGHT);
    // The window ignores alpha, but blending can leave it below 255 in the texture.
    for alpha in pixels.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    image::save_buffer(path, &pixels, WIDTH, HEIGHT, image::ColorType::Rgba8)
        .unwrap_or_else(|e| panic!("saving {}: {e}", path.display()));
    println!("{}", path.display());
}

/// The rooms to draw in editor mode: the file, or every `.json` in the
/// folder (sorted by name), with their file stems.
fn editor_rooms(path: &str) -> Result<Vec<(String, Room)>, String> {
    let path = Path::new(path);
    let files = if path.is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        files
    } else {
        vec![path.to_path_buf()]
    };
    files
        .iter()
        .map(|file| {
            let room = Room::load_json(file).map_err(|e| format!("{}: {e}", file.display()))?;
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            Ok((stem.to_string(), room))
        })
        .collect()
}

/// Draws the editor's world view of every requested room version.
fn capture_editor(args: &Args, renderer: &mut Renderer, target: TextureId) -> Result<(), String> {
    for (name, room) in editor_rooms(&args.script_path)? {
        let versions: Vec<usize> = match args.variant {
            Some(v) if v >= room.version_count() => {
                return Err(format!("{name} has no variant {v}"));
            }
            Some(v) => vec![v],
            None => (0..room.version_count()).collect(),
        };
        for version in versions {
            let mut editor = Editor::new();
            editor.load_room(room.clone());
            editor.select_variant(version.checked_sub(1));
            if let Some(index) = args.menu {
                let in_variant = version > 0;
                let count = match editor.current_layer() {
                    Some(variant) => variant.object_templates.len(),
                    None => editor.room.object_templates.len(),
                };
                if index >= count {
                    return Err(format!("{name} v{version} has no object {index} ({count})"));
                }
                // Opened on tick 0, so it's drawn highlighted.
                editor.object_menu = Some(ObjectMenu {
                    index,
                    in_variant,
                    screen_pos: (0.0, 0.0),
                });
            }
            let mut camera = Camera::new(0.0, 0.0, 2.0, WIDTH as f32, HEIGHT as f32);
            // Let the camera settle on the room (it eases there).
            for _ in 0..300 {
                editor.update_camera(&mut camera, false);
            }
            renderer.draw(&mut editor, &camera, true, false);
            save_png(
                renderer,
                target,
                &args.out_dir.join(format!("{name}_v{version}.png")),
            );
            renderer.ctx.commit_frame();
        }
    }
    Ok(())
}

fn main() {
    let args = parse_args().unwrap_or_else(|e| {
        eprintln!(
            "{e}\nusage: cargo run --example capture -- <script.txt> [--out DIR] [--every N] [--big-map] [--reveal]\n       cargo run --example capture -- --editor <room.json|folder> [--variant N] [--menu I] [--out DIR]"
        );
        std::process::exit(2);
    });
    if args.clean_out_dir && args.out_dir.exists() {
        for entry in std::fs::read_dir(&args.out_dir).unwrap().flatten() {
            if entry.path().extension().is_some_and(|e| e == "png") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    std::fs::create_dir_all(&args.out_dir).unwrap();

    let backend = headless_backend().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let mut renderer = Renderer::with_backend(backend);
    let (pass, target) = renderer.new_capture_target(WIDTH, HEIGHT);
    renderer.set_render_target(Some(pass));

    if args.editor {
        if let Err(e) = capture_editor(&args, &mut renderer, target) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    let script = Script::load(&args.script_path).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let game = script.build_game().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });

    let mut capture = Capture {
        player: ScriptPlayer::new(&script),
        sim: Sim::new(game),
        renderer,
        camera: Camera::new(0.0, 0.0, 2.0, WIDTH as f32, HEIGHT as f32),
        target,
        out_dir: args.out_dir,
        every: args.every,
        big_map: args.big_map,
        reveal: args.reveal,
        shot_count: 0,
        camera_settled: false,
    };
    capture.run();
}

#[cfg(target_os = "macos")]
fn headless_backend() -> Result<Box<dyn RenderingBackend>, String> {
    platosku2::render::headless::headless_gl_context()
}

#[cfg(not(target_os = "macos"))]
fn headless_backend() -> Result<Box<dyn RenderingBackend>, String> {
    Err("capture renders headless and is only supported on macOS for now".into())
}
