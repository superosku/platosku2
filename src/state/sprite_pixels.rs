//! The opaque pixels of every sprite frame, read from the atlas, so that the
//! game state can break a sprite into pixel particles without the renderer.

use crate::atlas_info::AtlasInfo;
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub struct SpritePixel {
    pub x: u32,
    pub y: u32,
    pub color: [f32; 4],
}

pub struct SpriteFrame {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<SpritePixel>,
}

/// Loaded on first use, like the renderer does, from `assets/` relative to
/// the working directory (the repo root, also for tests).
static SPRITE_PIXELS: LazyLock<BTreeMap<(String, u32), SpriteFrame>> = LazyLock::new(load);

fn load() -> BTreeMap<(String, u32), SpriteFrame> {
    let atlas_info = AtlasInfo::load_from_file();
    let atlas = image::open("assets/atlas.png")
        .unwrap_or_else(|e| panic!("failed to load assets/atlas.png: {e}"))
        .to_rgba8();
    let mut frames = BTreeMap::new();
    for (name, indices) in atlas_info.sprites() {
        for index in indices {
            let rect = atlas_info.get_rect(&name, index);
            let mut pixels = Vec::new();
            for y in 0..rect.h {
                for x in 0..rect.w {
                    let [r, g, b, a] = atlas.get_pixel(rect.x + x, rect.y + y).0;
                    if a > 0 {
                        let c = |v: u8| v as f32 / 255.0;
                        pixels.push(SpritePixel {
                            x,
                            y,
                            color: [c(r), c(g), c(b), 1.0],
                        });
                    }
                }
            }
            let frame = SpriteFrame {
                w: rect.w,
                h: rect.h,
                pixels,
            };
            frames.insert((name.clone(), index as u32), frame);
        }
    }
    frames
}

/// The frame's opaque pixels, or `None` for a sprite not in the atlas.
pub fn sprite_frame(name: &str, frame: u32) -> Option<&'static SpriteFrame> {
    SPRITE_PIXELS.get(&(name.to_string(), frame))
}
