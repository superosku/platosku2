//! Rendering. Owns the miniquad context, the GPU resources and the per-frame
//! batches. Game state never draws directly; it describes what to draw through
//! the methods here, and [`Renderer::draw`] decides the order:
//!
//! 1. Tiles (dual-grid layers, tile shader).
//! 2. World sprites and rectangles, in the order they were submitted
//!    (overlay tiles, doors, items, enemies, player, health bars).
//! 3. The "dark" overlay over rooms other than the current one (tile shader).
//! 4. The HUD in screen pixels (health and coin counters, floor,
//!    minimap, game over screen).
//!
//! World coordinates passed to the drawing methods are in tiles; the vertex
//! data is in world pixels (`TILE_SIZE` pixels per tile).

// Rendering does not affect game state, so platform-dependent float math is fine here.
#![allow(clippy::disallowed_methods)]

pub mod batch;
mod game;
#[cfg(target_os = "macos")]
pub mod headless;
mod shaders;
pub mod tiles;

pub use batch::UvRect;
pub use game::{CoinCounter, DrawableGameState, Hud};

use crate::atlas_info::AtlasInfo;
use crate::camera::Camera;
use crate::state::draw::{DrawItem, DrawList, Sprite};
use crate::state::map_like::MapLike;
use crate::state::{BaseTile, OverlayTile};
use batch::{QuadBatch, Vertex, WHITE};
use glam::Mat4;
use image::GenericImageView;
use miniquad::*;
use tiles::{CACHE_MARGIN, CellRange, TileCacheKey, TileLayer, TileMesh};

pub use crate::state::common::TILE_SIZE;

/// Ladders, platforms, spikes and start and exit doors are atlas sprites
/// drawn over the tiles.
fn overlay_tile_sprites(map: &dyn MapLike, out: &mut DrawList) {
    for item in map.get_overlays() {
        // (sprite, frame), drawn in order.
        let sprites: &[(&str, u32)] = match item.tile {
            OverlayTile::None => &[],
            OverlayTile::Ladder => &[("tiles", 0)],
            OverlayTile::Platform => &[("tiles", 2)],
            OverlayTile::LadderPlatform => &[("tiles", 0), ("tiles", 2)],
            OverlayTile::StartDoor => &[("tiles", 7)],
            OverlayTile::ExitDoor => &[("tiles", 7)],
            OverlayTile::Spikes => &[("spikes", 0)],
            // The ladder in front of the spikes.
            OverlayTile::LadderSpikes => &[("spikes", 0), ("tiles", 0)],
        };
        for &(name, frame) in sprites {
            let (x, y) = (item.x as f32, item.y as f32);
            out.sprite(Sprite::new(name, frame, x, y, 1.0, 1.0));
        }
        if let OverlayTile::ExitDoor = item.tile {
            // An "OUT" sign above the exit door.
            let (x, y) = (item.x as f32, item.y as f32 - 1.0);
            out.sprite(Sprite::new("tiles", 8, x, y, 1.0, 1.0));
        }
    }
}

/// Screen pixels per art pixel on the HUD.
const HUD_SCALE: f32 = 4.0;
/// Distance of the HUD counters from the screen edges, in screen pixels.
const HUD_MARGIN: f32 = 10.0;
/// How long a HUD counter pops (coins when one is collected, the heart when
/// the player is hurt), and how
/// much it grows at first (0.25 = 25 % bigger).
const COUNTER_POP_TICKS: u32 = 12;
const COUNTER_POP_GROWTH: f32 = 0.25;

/// The top of row `row` of the counters in the top left corner.
fn hud_row_y(row: u32) -> f32 {
    HUD_MARGIN + row as f32 * (FONT_FRAME_H + 2.0) * HUD_SCALE
}

/// Height of a `font` sprite frame: a 3x5 glyph with a 1 px outline.
const FONT_FRAME_H: f32 = 7.0;
/// Glyphs are 3 px wide plus a 1 px gap. The outlines of neighbouring glyphs
/// overlap in the gap.
const FONT_ADVANCE: f32 = 4.0;

/// How long the game over screen takes to fade in.
const GAME_OVER_FADE_TICKS: u32 = 30;

/// Width of `text` drawn with [`Renderer::draw_hud_text`], outlines included.
fn text_width(text: &str, scale: f32) -> f32 {
    let n = text.chars().count() as f32;
    if n == 0.0 {
        0.0
    } else {
        ((n - 1.0) * FONT_ADVANCE + 5.0) * scale
    }
}

/// Frame of `c` in the `font` sprite: 0-9, then A-Z.
fn font_frame(c: char) -> Option<u32> {
    match c.to_ascii_uppercase() {
        d @ '0'..='9' => Some(d as u32 - '0' as u32),
        l @ 'A'..='Z' => Some(10 + l as u32 - 'A' as u32),
        _ => None,
    }
}

/// Size of one repeating background region in `tile_backgrounds.png`, in pixels.
const TILE_BACKGROUND_REGION: f32 = 64.0;

struct TextureInfo {
    w: f32,
    h: f32,
    texture: TextureId,
}

fn load_texture(ctx: &mut Context, path: &str) -> TextureInfo {
    let img = image::open(path).unwrap_or_else(|e| panic!("failed to load {path}: {e}"));
    let (w, h) = img.dimensions();
    texture_from_rgba8(ctx, w, h, &img.to_rgba8())
}

/// Nearest filtering for pixel art, clamped edges.
fn texture_from_rgba8(ctx: &mut Context, w: u32, h: u32, pixels: &[u8]) -> TextureInfo {
    let texture = ctx.new_texture_from_rgba8(w as u16, h as u16, pixels);
    ctx.texture_set_filter(texture, FilterMode::Nearest, MipmapFilterMode::None);
    ctx.texture_set_wrap(texture, TextureWrap::Clamp, TextureWrap::Clamp);
    TextureInfo {
        w: w as f32,
        h: h as f32,
        texture,
    }
}

struct Textures {
    /// 1x1 white, for colored rectangles.
    white: TextureInfo,
    /// `tilemap16.png`: the dual-grid tile images, one 4x4 block per layer.
    tiles: TextureInfo,
    /// `tile_backgrounds.png`: shown through the magenta pixels of the tiles.
    tile_backgrounds: TextureInfo,
    /// `atlas.png`: all sprites.
    atlas: TextureInfo,
    /// Built on the CPU by the minimap (see [`Renderer::set_minimap_image`]).
    minimap: TextureInfo,
    /// The minimap's marker layer, the same size, drawn on top of it.
    minimap_markers: TextureInfo,
}

/// A vertex and index buffer that grows as needed. Each buffer is uploaded at
/// most once per frame.
struct GpuMesh {
    vb: BufferId,
    ib: BufferId,
    vb_cap: usize,
    ib_cap: usize,
}

impl GpuMesh {
    fn new(ctx: &mut Context, quads: usize) -> GpuMesh {
        GpuMesh {
            vb: Self::vertex_buffer(ctx, quads * 4),
            ib: Self::index_buffer(ctx, quads * 6),
            vb_cap: quads * 4,
            ib_cap: quads * 6,
        }
    }

    fn vertex_buffer(ctx: &mut Context, cap: usize) -> BufferId {
        ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<Vertex>(cap),
        )
    }

    fn index_buffer(ctx: &mut Context, cap: usize) -> BufferId {
        ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<u32>(cap),
        )
    }

    fn upload(&mut self, ctx: &mut Context, vertices: &[Vertex], indices: &[u32]) {
        if vertices.len() > self.vb_cap {
            ctx.delete_buffer(self.vb);
            self.vb_cap = vertices.len().next_power_of_two();
            self.vb = Self::vertex_buffer(ctx, self.vb_cap);
        }
        if indices.len() > self.ib_cap {
            ctx.delete_buffer(self.ib);
            self.ib_cap = indices.len().next_power_of_two();
            self.ib = Self::index_buffer(ctx, self.ib_cap);
        }
        if !indices.is_empty() {
            ctx.buffer_update(self.vb, BufferSource::slice(vertices));
            ctx.buffer_update(self.ib, BufferSource::slice(indices));
        }
    }

    fn bindings(&self, images: Vec<TextureId>) -> Bindings {
        Bindings {
            vertex_buffers: vec![self.vb],
            index_buffer: self.ib,
            images,
        }
    }
}

pub struct Renderer {
    pub ctx: Box<Context>,
    sprite_pipeline: Pipeline,
    tile_pipeline: Pipeline,
    textures: Textures,
    atlas_info: AtlasInfo,

    world: QuadBatch<TextureId>,
    world_gpu: GpuMesh,
    hud: QuadBatch<TextureId>,
    hud_gpu: GpuMesh,
    tiles: TileMesh,
    tiles_gpu: GpuMesh,
    /// What `tiles` (already uploaded to `tiles_gpu`) was built for.
    tile_cache: Option<TileCacheKey>,
    dark: TileMesh,
    dark_gpu: GpuMesh,
    /// Reused every frame for the world draw items.
    draw_list: DrawList,

    /// Offscreen target for the game rendering (used by screenshot capture).
    /// `None` renders to the window.
    render_target: Option<RenderPass>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    /// A renderer for the window that `miniquad::start` created.
    pub fn new() -> Renderer {
        Self::with_backend(window::new_rendering_backend())
    }

    /// A renderer on a given backend, e.g. [`headless::headless_gl_context`].
    pub fn with_backend(mut ctx: Box<dyn RenderingBackend>) -> Renderer {
        let vertex_attributes = [
            VertexAttribute::new("pos", VertexFormat::Float2),
            VertexAttribute::new("uv", VertexFormat::Float2),
            VertexAttribute::new("color", VertexFormat::Float4),
        ];
        let params = PipelineParams {
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::SourceAlpha),
                BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
            )),
            cull_face: CullFace::Nothing,
            ..Default::default()
        };

        let sprite_shader = ctx
            .new_shader(
                ShaderSource::Glsl {
                    vertex: shaders::sprite::VERTEX,
                    fragment: shaders::sprite::FRAGMENT,
                },
                shaders::sprite::meta(),
            )
            .expect("failed to compile the sprite shader");
        let sprite_pipeline = ctx.new_pipeline(
            &[BufferLayout::default()],
            &vertex_attributes,
            sprite_shader,
            params,
        );

        let tile_shader = ctx
            .new_shader(
                ShaderSource::Glsl {
                    vertex: shaders::tile::VERTEX,
                    fragment: shaders::tile::FRAGMENT,
                },
                shaders::tile::meta(),
            )
            .expect("failed to compile the tile shader");
        let tile_pipeline = ctx.new_pipeline(
            &[BufferLayout::default()],
            &vertex_attributes,
            tile_shader,
            params,
        );

        let textures = Textures {
            white: texture_from_rgba8(&mut *ctx, 1, 1, &[255, 255, 255, 255]),
            tiles: load_texture(&mut *ctx, "assets/tilemap16.png"),
            tile_backgrounds: load_texture(&mut *ctx, "assets/tile_backgrounds.png"),
            atlas: load_texture(&mut *ctx, "assets/atlas.png"),
            // Transparent placeholder until the minimap builds its image.
            minimap: texture_from_rgba8(&mut *ctx, 1, 1, &[0, 0, 0, 0]),
            minimap_markers: texture_from_rgba8(&mut *ctx, 1, 1, &[0, 0, 0, 0]),
        };

        let world_gpu = GpuMesh::new(&mut *ctx, 4096);
        let hud_gpu = GpuMesh::new(&mut *ctx, 64);
        let tiles_gpu = GpuMesh::new(&mut *ctx, 4096);
        let dark_gpu = GpuMesh::new(&mut *ctx, 4096);

        Renderer {
            ctx,
            sprite_pipeline,
            tile_pipeline,
            textures,
            atlas_info: AtlasInfo::load_from_file(),
            world: QuadBatch::new(),
            world_gpu,
            hud: QuadBatch::new(),
            hud_gpu,
            tiles: TileMesh::default(),
            tiles_gpu,
            tile_cache: None,
            dark: TileMesh::default(),
            dark_gpu,
            draw_list: DrawList::new(),
            render_target: None,
        }
    }

    /// Renders into `pass` instead of the window (see [`Renderer::new_capture_target`]).
    pub fn set_render_target(&mut self, pass: Option<RenderPass>) {
        self.render_target = pass;
    }

    /// Creates an offscreen RGBA8 render target of the given size, for screenshots.
    pub fn new_capture_target(&mut self, width: u32, height: u32) -> (RenderPass, TextureId) {
        let texture = self.ctx.new_render_texture(TextureParams {
            width,
            height,
            format: TextureFormat::RGBA8,
            ..Default::default()
        });
        let pass = self.ctx.new_render_pass(texture, None);
        (pass, texture)
    }

    /// Reads an RGBA8 render texture back to the CPU, with the first row at the top.
    pub fn read_capture_pixels(&mut self, texture: TextureId, width: u32, height: u32) -> Vec<u8> {
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        self.ctx.texture_read_pixels(texture, &mut pixels);
        // OpenGL returns the bottom row first; flip so the image is upright.
        let row = (width * 4) as usize;
        let mut flipped = Vec::with_capacity(pixels.len());
        for y in (0..height as usize).rev() {
            flipped.extend_from_slice(&pixels[y * row..(y + 1) * row]);
        }
        flipped
    }

    /// Draws one frame of `state`. See the module docs for the order.
    pub fn draw(
        &mut self,
        state: &mut dyn DrawableGameState,
        camera: &Camera,
        show_dark: bool,
        draw_big_map: bool,
    ) {
        let clear = PassAction::Clear {
            color: Some((0.08, 0.09, 0.10, 1.0)),
            depth: Some(1.0),
            stencil: Some(0),
        };
        self.ctx.begin_pass(self.render_target, clear);
        let view_proj = camera.view_proj();

        // 1. Tiles (rebuilt only when the map changes or the camera leaves the cached area)
        let range = CellRange::visible(camera);
        let tex_size = (self.textures.tiles.w, self.textures.tiles.h);
        let map = state.map();
        let revision = map.tile_revision();
        if !self
            .tile_cache
            .is_some_and(|key| key.covers(revision, &range))
        {
            let covered = range.expanded(CACHE_MARGIN);
            let base_is = |tile: BaseTile| move |x: i32, y: i32| map.get_at(x, y).0 == tile;
            self.tiles.clear();
            self.tiles
                .push_layer(TileLayer::Background, covered, tex_size, |_, _| true);
            self.tiles.push_layer(
                TileLayer::NotPartOfRoom,
                covered,
                tex_size,
                base_is(BaseTile::NotPartOfRoom),
            );
            self.tiles.push_layer(
                TileLayer::Stone,
                covered,
                tex_size,
                base_is(BaseTile::Stone),
            );
            self.tiles
                .push_layer(TileLayer::Wood, covered, tex_size, base_is(BaseTile::Wood));
            self.tiles_gpu
                .upload(&mut *self.ctx, &self.tiles.vertices, &self.tiles.indices);
            self.tile_cache = Some(TileCacheKey { revision, covered });
        }
        self.draw_tile_mesh(false, view_proj);

        // 2. World sprites and rectangles
        let mut list = std::mem::take(&mut self.draw_list);
        list.clear();
        overlay_tile_sprites(state.map(), &mut list);
        state.draw_world(&mut list);
        state.player().draw(&mut list);
        state.draw_world_top(&mut list);
        self.world.clear();
        for item in list.items() {
            self.push_world_item(item);
        }
        self.draw_list = list;
        Self::flush(
            &mut *self.ctx,
            &self.sprite_pipeline,
            &self.world,
            &mut self.world_gpu,
            view_proj,
        );

        // 3. The dark
        if show_dark && let Some(is_dark) = state.dark_tiles() {
            self.dark.clear();
            self.dark
                .push_layer(TileLayer::Dark, range, tex_size, is_dark);
            self.dark_gpu
                .upload(&mut *self.ctx, &self.dark.vertices, &self.dark.indices);
            self.draw_tile_mesh(true, view_proj);
        }

        // 4. HUD
        self.hud.clear();
        // Top left: health, coins and the floor, one row each.
        let hud = state.hud();
        let health = state.player().health.current;
        self.draw_counter(0, "heart", health, hud.ticks_since_hurt);
        if let Some(coins) = &hud.coins {
            self.draw_counter(1, "coin", coins.coins, coins.ticks_since_coin);
        }
        if let Some(floor) = hud.floor {
            let text = format!("FLOOR {floor}");
            self.draw_hud_text(&text, HUD_MARGIN, hud_row_y(2), 3.0, WHITE);
        }
        state.update_and_draw_minimap(self, camera, draw_big_map);
        if let Some((darkness, floor)) = hud.floor_fade {
            self.draw_floor_fade(darkness, floor, camera);
        }
        // Over everything else on the HUD.
        if let Some(ticks) = hud.ticks_since_game_over {
            self.draw_game_over(&hud, ticks, camera);
        }
        Self::flush(
            &mut *self.ctx,
            &self.sprite_pipeline,
            &self.hud,
            &mut self.hud_gpu,
            camera.screen_proj(),
        );

        self.ctx.end_render_pass();
    }

    /// Uploads a quad batch and draws it, one draw call per texture segment.
    fn flush(
        ctx: &mut Context,
        pipeline: &Pipeline,
        batch: &QuadBatch<TextureId>,
        gpu: &mut GpuMesh,
        mvp: Mat4,
    ) {
        if batch.is_empty() {
            return;
        }
        gpu.upload(ctx, batch.vertices(), batch.indices());
        ctx.apply_pipeline(pipeline);
        for segment in batch.segments() {
            ctx.apply_bindings(&gpu.bindings(vec![segment.texture]));
            ctx.apply_uniforms(UniformsSource::table(&shaders::sprite::Uniforms {
                mvp: mvp.to_cols_array(),
            }));
            ctx.draw(segment.first_index as i32, segment.index_count as i32, 1);
        }
    }

    /// Draws the already uploaded tile mesh (or the dark mesh), one draw call per layer.
    fn draw_tile_mesh(&mut self, dark: bool, mvp: Mat4) {
        let (mesh, gpu) = if dark {
            (&self.dark, &self.dark_gpu)
        } else {
            (&self.tiles, &self.tiles_gpu)
        };
        let backgrounds = &self.textures.tile_backgrounds;
        self.ctx.apply_pipeline(&self.tile_pipeline);
        self.ctx
            .apply_bindings(&gpu.bindings(vec![self.textures.tiles.texture, backgrounds.texture]));
        for layer in &mesh.layers {
            if layer.index_count == 0 {
                continue;
            }
            let region_x = TILE_BACKGROUND_REGION * layer.layer as u32 as f32;
            self.ctx
                .apply_uniforms(UniformsSource::table(&shaders::tile::Uniforms {
                    mvp: mvp.to_cols_array(),
                    bg_region: [
                        region_x,
                        0.0,
                        TILE_BACKGROUND_REGION,
                        TILE_BACKGROUND_REGION,
                    ],
                    bg_tex_size: [backgrounds.w, backgrounds.h, 0.0, 0.0],
                }));
            self.ctx
                .draw(layer.first_index as i32, layer.index_count as i32, 1);
        }
    }

    /// A HUD counter in the top left corner: an icon (5x5 sprite) and a
    /// number, in row `row` (0 = top). With `ticks_since_pop`, it pops (grows
    /// and shrinks back over `COUNTER_POP_TICKS`).
    fn draw_counter(&mut self, row: u32, icon: &str, value: u32, ticks_since_pop: Option<u32>) {
        let k = match ticks_since_pop {
            Some(t) if t < COUNTER_POP_TICKS => 1.0 - t as f32 / COUNTER_POP_TICKS as f32,
            _ => 0.0,
        };
        let scale = HUD_SCALE * (1.0 + COUNTER_POP_GROWTH * k * k);
        // Grow around the left middle of the counter, so it stays in its corner.
        let center_y = hud_row_y(row) + FONT_FRAME_H * HUD_SCALE * 0.5;
        let y = center_y - FONT_FRAME_H * scale * 0.5;
        // The icon lines up with the glyphs (rows 1-5 of a font frame).
        self.draw_hud_sprite(icon, 0, HUD_MARGIN, y + scale, scale, WHITE);
        let text = value.to_string();
        self.draw_hud_text(&text, HUD_MARGIN + 6.0 * scale, y, scale, WHITE);
    }

    /// The black screen between floors, over everything, with the number of
    /// the floor being entered.
    fn draw_floor_fade(&mut self, darkness: f32, floor: u32, camera: &Camera) {
        let (w, h) = (camera.screen_w, camera.screen_h);
        self.draw_hud_rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, darkness]);
        let text = format!("FLOOR {floor}");
        let y = (h * 0.5 - FONT_FRAME_H * 5.0 * 0.5).round();
        self.draw_hud_text_centered(&text, w * 0.5, y, 5.0, [1.0, 1.0, 1.0, darkness]);
    }

    /// The game over screen: the run's floor, coins and seed, and how to restart.
    /// It fades in over `GAME_OVER_FADE_TICKS`.
    fn draw_game_over(&mut self, hud: &Hud, ticks: u32, camera: &Camera) {
        let fade = (ticks as f32 / GAME_OVER_FADE_TICKS as f32).min(1.0);
        let (w, h) = (camera.screen_w, camera.screen_h);
        self.draw_hud_rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.7 * fade]);

        let red = [1.0, 0.35, 0.3, fade];
        let white = [1.0, 1.0, 1.0, fade];
        let mut y = (h * 0.3).round();
        self.draw_hud_text_centered("GAME OVER", w * 0.5, y, 10.0, red);
        y += 110.0;
        if let Some(floor) = hud.floor {
            self.draw_hud_text_centered(&format!("FLOOR {floor}"), w * 0.5, y, 5.0, white);
            y += 55.0;
        }
        if let Some(counter) = &hud.coins {
            // A coin and the count, centered together.
            let scale = 5.0;
            let text = counter.coins.to_string();
            let width = 6.0 * scale + text_width(&text, scale);
            let x = (w * 0.5 - width * 0.5).round();
            self.draw_hud_sprite("coin", 0, x, y + scale, scale, white);
            self.draw_hud_text(&text, x + 6.0 * scale, y, scale, white);
            y += 55.0;
        }
        let hint = [0.75, 0.75, 0.75, fade];
        if let Some(seed) = hud.seed {
            // Up to 25 characters ("SEED" and a u64): 303 px at scale 3.
            y += 10.0;
            self.draw_hud_text_centered(&format!("SEED {seed}"), w * 0.5, y, 3.0, hint);
        }
        self.draw_hud_text_centered("PRESS Z", w * 0.5, h - 80.0, 3.0, hint);
    }

    /// Draws text centered horizontally on `center_x`.
    pub fn draw_hud_text_centered(
        &mut self,
        text: &str,
        center_x: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
    ) {
        let x = (center_x - text_width(text, scale) * 0.5).round();
        self.draw_hud_text(text, x, y, scale, color);
    }

    /// Draws an atlas sprite frame on the HUD at its own size times `scale`.
    pub fn draw_hud_sprite(
        &mut self,
        name: &str,
        frame: u32,
        x: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
    ) {
        let atlas = &self.textures.atlas;
        let rect = self.atlas_info.get_rect(name, frame as i32);
        let uv = UvRect {
            u0: rect.x as f32 / atlas.w,
            v0: rect.y as f32 / atlas.h,
            u1: (rect.x + rect.w) as f32 / atlas.w,
            v1: (rect.y + rect.h) as f32 / atlas.h,
        };
        let (w, h) = (rect.w as f32 * scale, rect.h as f32 * scale);
        self.hud.push_rect(atlas.texture, x, y, w, h, uv, color);
    }

    /// Draws text with the pixel font (`font` sprite: digits and capital
    /// letters; other characters are spaces). `(x, y)` is the top left of the
    /// first glyph's frame, including its outline.
    pub fn draw_hud_text(&mut self, text: &str, x: f32, y: f32, scale: f32, color: [f32; 4]) {
        let mut pen = x;
        for c in text.chars() {
            if let Some(frame) = font_frame(c) {
                self.draw_hud_sprite("font", frame, pen, y, scale, color);
            }
            pen += FONT_ADVANCE * scale;
        }
    }

    /// Turns a draw item (in tiles) into quads in the world batch (world pixels).
    fn push_world_item(&mut self, item: &DrawItem) {
        let white = self.textures.white.texture;
        match item {
            DrawItem::Sprite(sprite) => {
                let atlas = &self.textures.atlas;
                let rect = self.atlas_info.get_rect(sprite.name, sprite.frame as i32);
                let uv = UvRect {
                    u0: rect.x as f32 / atlas.w,
                    v0: rect.y as f32 / atlas.h,
                    u1: (rect.x + rect.w) as f32 / atlas.w,
                    v1: (rect.y + rect.h) as f32 / atlas.h,
                };
                let (x0, y0) = (sprite.x * TILE_SIZE, sprite.y * TILE_SIZE);
                let (x1, y1) = (x0 + sprite.w * TILE_SIZE, y0 + sprite.h * TILE_SIZE);
                // The texture's corners (top-left first) are put on the
                // screen's corners turned clockwise by the quarter turns.
                let screen = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
                let turns = sprite.quarter_turns as usize % 4;
                let corners = std::array::from_fn(|i| screen[(i + turns) % 4]);
                self.world.push_quad(
                    atlas.texture,
                    corners,
                    uv.flipped_x(sprite.flip),
                    // Above 1 is the flash (see the sprite shader).
                    {
                        let c = 1.0 + sprite.flash;
                        [c, c, c, sprite.alpha]
                    },
                );
            }
            &DrawItem::Rect { x, y, w, h, color } => {
                self.world.push_rect(
                    white,
                    x * TILE_SIZE,
                    y * TILE_SIZE,
                    w * TILE_SIZE,
                    h * TILE_SIZE,
                    UvRect::FULL,
                    color,
                );
            }
            &DrawItem::RotatedRect {
                x,
                y,
                w,
                h,
                pivot_x,
                pivot_y,
                angle_rad,
                color,
            } => {
                let (s, c) = angle_rad.sin_cos();
                let corner = |cx: f32, cy: f32| {
                    let dx = cx - pivot_x;
                    let dy = cy - pivot_y;
                    [
                        (pivot_x + c * dx - s * dy) * TILE_SIZE,
                        (pivot_y + s * dx + c * dy) * TILE_SIZE,
                    ]
                };
                let corners = [
                    corner(x, y),
                    corner(x + w, y),
                    corner(x + w, y + h),
                    corner(x, y + h),
                ];
                self.world.push_quad(white, corners, UvRect::FULL, color);
            }
            &DrawItem::HealthBar { x, y, w, ratio } => {
                let padding = 0.3;
                let height = 0.1;
                let max_width = w + padding + padding;
                let x = x - padding;
                let y = y - height - padding;
                for (width, color) in [
                    (max_width, [0.1, 0.1, 0.1, 1.0]),
                    (max_width * ratio, [0.65, 0.11, 0.11, 1.0]),
                ] {
                    self.push_world_item(&DrawItem::Rect {
                        x,
                        y,
                        w: width,
                        h: height,
                        color,
                    });
                }
            }
        }
    }

    /// A colored rectangle on the HUD (screen pixels).
    pub fn draw_hud_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.hud
            .push_rect(self.textures.white.texture, x, y, w, h, UvRect::FULL, color);
    }

    /// Size of the current minimap image in pixels.
    pub fn minimap_image_size(&self) -> (u32, u32) {
        (
            self.textures.minimap.w as u32,
            self.textures.minimap.h as u32,
        )
    }

    /// Replaces the minimap image and its marker layer (both RGBA8,
    /// `width * height * 4` bytes).
    pub fn set_minimap_image(&mut self, pixels: &[u8], markers: &[u8], width: u32, height: u32) {
        let resize = self.minimap_image_size() != (width, height);
        let ctx = &mut *self.ctx;
        for (texture, pixels) in [
            (&mut self.textures.minimap, pixels),
            (&mut self.textures.minimap_markers, markers),
        ] {
            if resize {
                ctx.delete_texture(texture.texture);
                *texture = texture_from_rgba8(&mut *ctx, width, height, pixels);
            } else {
                ctx.texture_update(texture.texture, pixels);
            }
        }
    }

    /// Draws part of the minimap image on the HUD (screen pixels), with its
    /// marker layer on top at opacity `markers_alpha`.
    pub fn draw_minimap_image(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv: UvRect,
        markers_alpha: f32,
    ) {
        self.hud
            .push_rect(self.textures.minimap.texture, x, y, w, h, uv, WHITE);
        let markers = self.textures.minimap_markers.texture;
        let color = [1.0, 1.0, 1.0, markers_alpha];
        self.hud.push_rect(markers, x, y, w, h, uv, color);
    }
}

#[cfg(test)]
mod tests {
    use super::{font_frame, text_width};

    #[test]
    fn font_frames_cover_digits_and_letters() {
        assert_eq!(font_frame('0'), Some(0));
        assert_eq!(font_frame('9'), Some(9));
        assert_eq!(font_frame('A'), Some(10));
        assert_eq!(font_frame('z'), Some(35));
        assert_eq!(font_frame(' '), None);
        assert_eq!(font_frame(':'), None);
    }

    #[test]
    fn text_width_includes_the_outlines() {
        assert_eq!(text_width("", 1.0), 0.0);
        assert_eq!(text_width("1", 1.0), 5.0);
        assert_eq!(text_width("12", 2.0), 18.0);
    }
}
