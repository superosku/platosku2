//! Editor icons cut from the sprite atlas at runtime, so an enemy needs no
//! icon file of its own (`ui_sprite_creator.py` makes the others).

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Mutex, OnceLock};

/// Side of an icon in pixels; the sprite is centered in it.
const ICON_SIZE: u32 = 24;

/// A sprite's frame 0 centered in a transparent 24x24 PNG (as
/// `ui_sprite_creator.py` makes icons). Made once per sprite, then cached.
pub fn atlas_icon(sprite: &'static str) -> egui::ImageSource<'static> {
    static ICONS: OnceLock<Mutex<BTreeMap<&'static str, &'static [u8]>>> = OnceLock::new();
    let mut icons = ICONS.get_or_init(Default::default).lock().unwrap();
    let bytes = *icons
        .entry(sprite)
        .or_insert_with(|| Box::leak(icon_png(sprite).into_boxed_slice()));
    egui::ImageSource::Bytes {
        uri: format!("bytes://atlas_icon/{sprite}.png").into(),
        bytes: egui::load::Bytes::Static(bytes),
    }
}

fn icon_png(sprite: &str) -> Vec<u8> {
    let image = icon_image(sprite);
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding an icon");
    png
}

fn icon_image(sprite: &str) -> image::RgbaImage {
    let atlas = crate::atlas_info::AtlasInfo::load_from_file();
    let rect = atlas.get_rect(sprite, 0);
    let atlas_image = image::open("assets/atlas.png")
        .expect("assets/atlas.png")
        .to_rgba8();
    let frame = image::imageops::crop_imm(&atlas_image, rect.x, rect.y, rect.w, rect.h).to_image();
    let mut icon = image::RgbaImage::new(ICON_SIZE, ICON_SIZE);
    let offset = |size: u32| (ICON_SIZE as i64 - size as i64).div_euclid(2);
    image::imageops::replace(&mut icon, &frame, offset(rect.w), offset(rect.h));
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_is_the_sprite_centered_in_24_pixels() {
        let atlas = crate::atlas_info::AtlasInfo::load_from_file();
        let rect = atlas.get_rect("slime", 0);
        let (w, h) = (rect.w, rect.h);
        let icon = icon_image("slime");
        assert_eq!(icon.dimensions(), (ICON_SIZE, ICON_SIZE));
        let opaque: Vec<(u32, u32)> = icon
            .enumerate_pixels()
            .filter(|(_, _, p)| p[3] > 0)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!opaque.is_empty());
        let (x0, y0) = ((ICON_SIZE - w) / 2, (ICON_SIZE - h) / 2);
        for (x, y) in opaque {
            assert!((x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y));
        }
    }
}
