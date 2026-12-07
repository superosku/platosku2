//! Particles: single-pixel squares with gravity that bounce off the tiles.
//!
//! They are purely cosmetic, but they live in the game state (updated per
//! tick, drawn through the `DrawList`) so that captures and replays show them
//! exactly. They use their own random generator, so spawning particles never
//! changes the game's random numbers (enemy behavior, loot, maps).
//!
//! Entities don't spawn particles directly; they return an [`Effect`] in their
//! result enum and `Game` passes it to [`Particles::emit`].

use crate::state::common::TILE_SIZE;
use crate::state::draw::{DrawItem, DrawList, Sprite};
use crate::state::map_like::MapLike;
use crate::state::sprite_pixels::sprite_frame;
use crate::state::update_ctx::GameRng;
use rand::{Rng, SeedableRng};
use std::ops::Range;

/// Something that makes particles, at a position in tiles.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Dust kicked up sideways where the player lands after a long fall.
    /// `speed` is the landing speed (see `LANDING_DUST_MIN_VY`).
    LandingDust { x: f32, y: f32, speed: f32 },
    /// A bit of dirt thrown up by a digging burrower.
    Dirt { x: f32, y: f32 },
    /// A crumb of the cave's back wall scraped off by something moving
    /// over it at `(x, y)`.
    BackgroundDust { x: f32, y: f32 },
    /// Something breaking into its pixels (an enemy dying, a crate breaking):
    /// the sprites and rectangles it drew, and its velocity, which every
    /// pixel keeps.
    Shatter {
        pieces: Vec<DrawItem>,
        vx: f32,
        vy: f32,
    },
}

impl Effect {
    pub fn shatter(drawn: &DrawList, vx: f32, vy: f32) -> Effect {
        Effect::Shatter {
            pieces: drawn.items().to_vec(),
            vx,
            vy,
        }
    }
}

/// The player makes landing dust when landing at least this fast (tiles per
/// tick): a fall of 3 tiles lands at about 0.198, 2 tiles (or a full jump) at
/// about 0.17.
pub const LANDING_DUST_MIN_VY: f32 = 0.19;

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// Colors taken from the sprites, so particles match the art. Dirt skips the
/// sprites' darkest shades and adds a lighter one, so it shows up against the
/// dark background.
const DUST: &[[f32; 4]] = &[rgb(155, 173, 183), rgb(115, 110, 104)];
/// The background's greys, lighter: its own are nearly black and wouldn't
/// show against it.
const BACKGROUND: &[[f32; 4]] = &[rgb(44, 46, 50), rgb(58, 61, 66), rgb(74, 78, 85)];
const DIRT: &[[f32; 4]] = &[rgb(115, 110, 104), rgb(146, 122, 88), rgb(164, 129, 48)];

/// Extra speed of a shattering thing's outermost pixels (tiles per tick): the
/// left edge moves this much more to the left and the right edge to the
/// right; the bottom edge moves down this much and the top edge not at all.
const SHATTER_SPREAD_X: f32 = 0.03;
const SHATTER_SPREAD_Y: f32 = 0.03;
/// How much of the shattering thing's velocity its pixels keep: all of a
/// swing's knockback threw them 2 to 5 tiles away.
const SHATTER_INHERIT: f32 = 0.3;
/// Random extra speed (up to this much either way) and a random share of the
/// spread, so the pixels don't move in rows and columns.
const SHATTER_JITTER: f32 = 0.012;
const SHATTER_SPREAD_SCALE: Range<f32> = 0.6..1.4;

/// Fastest fall, in tiles per tick.
const MAX_FALL: f32 = 0.3;

#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub gravity: f32,
    /// Ticks until it disappears (all at once, no fading: pixel art).
    pub ticks_left: u32,
    pub color: [f32; 4],
    /// Drawn behind the enemies instead of in front.
    pub behind: bool,
}

impl Particle {
    fn update(&mut self, map: &dyn MapLike) {
        let solid = |x: f32, y: f32| map.is_solid_at_tile(x.floor() as i32, y.floor() as i32);
        self.vy = (self.vy + self.gravity).min(MAX_FALL);

        // Per axis, like the entity physics: hitting a wall or the ground
        // bounces back a little and loses speed.
        if solid(self.x + self.vx, self.y) {
            self.vx *= -0.3;
        } else {
            self.x += self.vx;
        }
        if solid(self.x, self.y + self.vy) {
            if self.vy > 0.0 {
                self.vx *= 0.6; // friction on the ground
            }
            self.vy *= -0.25;
        } else {
            self.y += self.vy;
        }
        self.ticks_left = self.ticks_left.saturating_sub(1);
    }
}

pub struct Particles {
    pub list: Vec<Particle>,
    rng: GameRng,
}

impl Particles {
    pub fn new(seed: u64) -> Particles {
        Particles {
            list: Vec::new(),
            rng: GameRng::seed_from_u64(seed),
        }
    }

    pub fn update(&mut self, map: &dyn MapLike) {
        for particle in &mut self.list {
            particle.update(map);
        }
        self.list.retain(|p| p.ticks_left > 0);
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn emit(&mut self, effect: &Effect, map: &dyn MapLike) {
        match effect {
            &Effect::LandingDust { x, y, speed } => {
                // Harder landings kick up more dust: 2 at the threshold, up to 5.
                let extra = ((speed - LANDING_DUST_MIN_VY) * 20.0).clamp(0.0, 3.0) as u32;
                for i in 0..2 + extra {
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let vx = side * self.rng.random_range(0.015..0.05);
                    let vy = self.rng.random_range(-0.05..-0.02);
                    // Just above the ground, so it doesn't start inside it.
                    self.spawn(x, y - 0.5 / TILE_SIZE, vx, vy, 0.002, 15..25, DUST);
                }
            }
            &Effect::Dirt { x, y } => {
                let vx = self.rng.random_range(-0.03..0.03);
                let vy = self.rng.random_range(-0.08..-0.04);
                self.spawn(x, y - 0.5 / TILE_SIZE, vx, vy, 0.007, 20..30, DIRT);
            }
            &Effect::BackgroundDust { x, y } => {
                // Crumbles off and falls, behind the body that scraped it. It
                // goes sideways too, or under a snake going up or down it
                // would fall along the body and never show.
                for _ in 0..2 {
                    let x = x + self.rng.random_range(-0.3..0.3);
                    let side = if self.rng.random_bool(0.5) { 1.0 } else { -1.0 };
                    let vx = side * self.rng.random_range(0.02..0.04);
                    let vy = self.rng.random_range(-0.02..0.0);
                    self.spawn(x, y, vx, vy, 0.006, 14..22, BACKGROUND);
                    if let Some(p) = self.list.last_mut() {
                        p.behind = true;
                    }
                }
            }
            Effect::Shatter { pieces, vx, vy } => self.shatter(pieces, *vx, *vy, map),
        }
    }

    fn shatter(&mut self, pieces: &[DrawItem], vx: f32, vy: f32, map: &dyn MapLike) {
        let pixels = pixels_of(pieces);
        let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
        let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
        for p in &pixels {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
        // 0 at the left or top edge, 1 at the right or bottom one.
        let fraction = |v: f32, min: f32, max: f32| {
            if max > min {
                (v - min) / (max - min)
            } else {
                0.5
            }
        };
        for p in pixels {
            if touches_solid(map, p.x, p.y) {
                continue;
            }
            let scale = self.rng.random_range(SHATTER_SPREAD_SCALE);
            let spread_x = (2.0 * fraction(p.x, min_x, max_x) - 1.0) * SHATTER_SPREAD_X * scale;
            let spread_y = fraction(p.y, min_y, max_y) * SHATTER_SPREAD_Y * scale;
            let jitter_x = self.rng.random_range(-SHATTER_JITTER..SHATTER_JITTER);
            let jitter_y = self.rng.random_range(-SHATTER_JITTER..SHATTER_JITTER);
            let lifetime = self.rng.random_range(40..70);
            self.list.push(Particle {
                x: p.x,
                y: p.y,
                vx: vx * SHATTER_INHERIT + spread_x + jitter_x,
                vy: vy * SHATTER_INHERIT + spread_y + jitter_y,
                gravity: 0.007,
                ticks_left: lifetime,
                color: p.color,
                behind: false,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(
        &mut self,
        x: f32,
        y: f32,
        vx: f32,
        vy: f32,
        gravity: f32,
        lifetime: Range<u32>,
        colors: &[[f32; 4]],
    ) {
        let lifetime = self.rng.random_range(lifetime);
        let color = colors[self.rng.random_range(0..colors.len())];
        self.list.push(Particle {
            x,
            y,
            vx,
            vy,
            gravity,
            ticks_left: lifetime,
            color,
            behind: false,
        });
    }

    /// One art pixel per particle, snapped to the pixel grid so it stays
    /// crisp: those drawn `behind` the enemies or the rest.
    pub fn draw(&self, out: &mut DrawList, behind: bool) {
        let px = 1.0 / TILE_SIZE;
        for p in self.list.iter().filter(|p| p.behind == behind) {
            let x = (p.x * TILE_SIZE).floor() / TILE_SIZE;
            let y = (p.y * TILE_SIZE).floor() / TILE_SIZE;
            out.rect(x, y, px, px, p.color);
        }
    }
}

struct WorldPixel {
    /// The pixel's center, in tiles.
    x: f32,
    y: f32,
    color: [f32; 4],
}

/// Every opaque art pixel of what was drawn, where it is on screen.
fn pixels_of(pieces: &[DrawItem]) -> Vec<WorldPixel> {
    let px = 1.0 / TILE_SIZE;
    let mut pixels = Vec::new();
    for piece in pieces {
        match piece {
            DrawItem::Sprite(sprite) => pixels.extend(sprite_pixels(sprite)),
            &DrawItem::Rect { x, y, w, h, color } => {
                let (nx, ny) = (
                    (w * TILE_SIZE).round() as i32,
                    (h * TILE_SIZE).round() as i32,
                );
                for j in 0..ny {
                    for i in 0..nx {
                        pixels.push(WorldPixel {
                            x: x + (i as f32 + 0.5) * px,
                            y: y + (j as f32 + 0.5) * px,
                            color,
                        });
                    }
                }
            }
            DrawItem::RotatedRect { .. } | DrawItem::HealthBar { .. } => {}
        }
    }
    pixels
}

/// The sprite's pixels in their real colors (a flash is ignored), mirrored and
/// turned the way the renderer does it.
fn sprite_pixels(sprite: &Sprite) -> Vec<WorldPixel> {
    let Some(frame) = sprite_frame(sprite.name, sprite.frame) else {
        return vec![];
    };
    frame
        .pixels
        .iter()
        .map(|p| {
            // Position within the texture, 0..1.
            let mut u = (p.x as f32 + 0.5) / frame.w as f32;
            let mut v = (p.y as f32 + 0.5) / frame.h as f32;
            if sprite.flip {
                u = 1.0 - u;
            }
            for _ in 0..sprite.quarter_turns % 4 {
                (u, v) = (1.0 - v, u);
            }
            WorldPixel {
                x: sprite.x + u * sprite.w,
                y: sprite.y + v * sprite.h,
                color: p.color,
            }
        })
        .collect()
}

/// Whether the pixel centered at `(x, y)` overlaps a solid tile. Slightly
/// smaller than a pixel, so one resting flush on the floor doesn't count.
fn touches_solid(map: &dyn MapLike, x: f32, y: f32) -> bool {
    let r = 0.45 / TILE_SIZE;
    [(-r, -r), (r, -r), (-r, r), (r, r)]
        .iter()
        .any(|(dx, dy)| map.is_solid_at_tile((x + dx).floor() as i32, (y + dy).floor() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;

    fn floor_room() -> Room {
        Room::from_ascii(0, 0, &["#####", "#...#", "#...#", "#####"])
    }

    const PX: f32 = 1.0 / TILE_SIZE;

    fn shatter(pieces: Vec<DrawItem>, vx: f32, vy: f32) -> Effect {
        Effect::Shatter { pieces, vx, vy }
    }

    /// A slime at its art size (12 x 12 pixels).
    fn slime_at(x: f32, y: f32, flip: bool) -> Vec<DrawItem> {
        vec![DrawItem::Sprite(
            Sprite::new("slime", 0, x, y, 12.0 * PX, 12.0 * PX).flipped(flip),
        )]
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<DrawItem> {
        vec![DrawItem::Rect {
            x,
            y,
            w,
            h,
            color: [1.0; 4],
        }]
    }

    /// The art pixel (in pixels) each particle is drawn at.
    fn drawn_pixels(particles: &Particles) -> Vec<(i32, i32)> {
        let mut pixels: Vec<_> = particles
            .list
            .iter()
            .map(|p| {
                (
                    (p.x * TILE_SIZE).floor() as i32,
                    (p.y * TILE_SIZE).floor() as i32,
                )
            })
            .collect();
        pixels.sort();
        pixels
    }

    #[test]
    fn a_shattered_sprite_starts_as_its_opaque_pixels() {
        let room = floor_room();
        let frame = sprite_frame("slime", 0).unwrap();
        let mut particles = Particles::new(1);
        particles.emit(&shatter(slime_at(1.0, 1.0, false), 0.0, 0.0), &room);
        let mut expected: Vec<_> = frame
            .pixels
            .iter()
            .map(|p| (16 + p.x as i32, 16 + p.y as i32))
            .collect();
        expected.sort();
        assert!(!expected.is_empty());
        assert_eq!(drawn_pixels(&particles), expected);
    }

    #[test]
    fn a_flipped_sprite_starts_mirrored() {
        let room = floor_room();
        let start = |flip| {
            let mut particles = Particles::new(1);
            particles.emit(&shatter(slime_at(1.0, 1.0, flip), 0.0, 0.0), &room);
            drawn_pixels(&particles)
        };
        // Pixel columns 16..28 mirrored.
        let mut mirrored: Vec<_> = start(false)
            .iter()
            .map(|&(x, y)| (16 + 27 - x, y))
            .collect();
        mirrored.sort();
        assert_eq!(mirrored, start(true));
    }

    #[test]
    fn shattered_pixels_keep_some_velocity_and_spread_from_the_center() {
        let room = floor_room();
        let mut particles = Particles::new(1);
        // 4 x 2 pixels.
        let (vx, vy) = (0.1, -0.05);
        particles.emit(&shatter(rect(2.0, 1.0, 4.0 * PX, 2.0 * PX), vx, vy), &room);
        assert_eq!(particles.list.len(), 8);
        // The pixel in column i and row j, minus the inherited velocity.
        let at = |i: f32, j: f32| {
            let p = particles
                .list
                .iter()
                .find(|p| p.x == 2.0 + (i + 0.5) * PX && p.y == 1.0 + (j + 0.5) * PX)
                .unwrap();
            (p.vx - vx * SHATTER_INHERIT, p.vy - vy * SHATTER_INHERIT)
        };
        let (min, max) = (SHATTER_SPREAD_SCALE.start, SHATTER_SPREAD_SCALE.end);
        let within =
            |v: f32, lo: f32, hi: f32| lo - SHATTER_JITTER <= v && v <= hi + SHATTER_JITTER;
        let (left_vx, top_vy) = at(0.0, 0.0);
        let (right_vx, bottom_vy) = at(3.0, 1.0);
        assert!(within(
            left_vx,
            -SHATTER_SPREAD_X * max,
            -SHATTER_SPREAD_X * min
        ));
        assert!(left_vx < 0.0, "the left edge moves left");
        assert!(within(top_vy, 0.0, 0.0), "the top gets no extra speed");
        assert!(within(
            right_vx,
            SHATTER_SPREAD_X * min,
            SHATTER_SPREAD_X * max
        ));
        assert!(right_vx > 0.0, "the right edge moves right");
        assert!(within(
            bottom_vy,
            SHATTER_SPREAD_Y * min,
            SHATTER_SPREAD_Y * max
        ));
        // Randomness: the two pixels of a column don't move alike.
        assert_ne!(at(0.0, 0.0).0, at(0.0, 1.0).0);
    }

    #[test]
    fn knocked_back_pixels_land_close_and_the_same_both_ways() {
        let wall = "######################";
        let inside = format!("#{}#", ".".repeat(20));
        let room = Room::from_ascii(0, 0, &[wall, &inside, &inside, &inside, wall]);
        let center_x = 11.0;
        // A slime standing on the floor at y = 4, knocked back like a swing does.
        let landed = |dir: f32| {
            let size = 12.0 * PX;
            let slime = Sprite::new("slime", 0, center_x - size / 2.0, 4.0 - size, size, size);
            let mut particles = Particles::new(1);
            let effect = shatter(vec![DrawItem::Sprite(slime)], dir * 0.12, -0.08);
            particles.emit(&effect, &room);
            for _ in 0..39 {
                particles.update(&room);
            }
            let offsets = particles.list.iter().map(|p| dir * (p.x - center_x));
            let back = offsets.clone().fold(f32::MAX, f32::min);
            let ahead = offsets.fold(f32::MIN, f32::max);
            (back, ahead)
        };
        let (right_back, right_ahead) = landed(1.0);
        let (left_back, left_ahead) = landed(-1.0);
        assert!(right_ahead < 2.0, "lands within 2 tiles, got {right_ahead}");
        assert!(
            right_back > -0.75,
            "hardly any fly backwards, got {right_back}"
        );
        assert!((right_ahead - left_ahead).abs() < 0.3);
        assert!((right_back - left_back).abs() < 0.3);
    }

    #[test]
    fn pixels_touching_a_wall_are_dropped() {
        let room = floor_room();
        let mut particles = Particles::new(1);
        // 4 x 4 pixels, the left column inside the wall at x < 1 and the
        // bottom row resting on the floor at y = 3.
        particles.emit(
            &shatter(rect(1.0 - PX, 3.0 - 4.0 * PX, 4.0 * PX, 4.0 * PX), 0.0, 0.0),
            &room,
        );
        assert_eq!(particles.list.len(), 12);
        // Slightly into the floor: the bottom row goes too.
        let mut particles = Particles::new(1);
        let y = 3.0 - 4.0 * PX + 0.2 * PX;
        particles.emit(&shatter(rect(1.0, y, 4.0 * PX, 4.0 * PX), 0.0, 0.0), &room);
        assert_eq!(particles.list.len(), 12);
    }

    #[test]
    fn particles_stay_out_of_walls_and_disappear() {
        let room = floor_room();
        let mut particles = Particles::new(1);
        particles.emit(&shatter(slime_at(2.0, 1.5, false), 0.05, -0.1), &room);
        assert!(!particles.list.is_empty());
        for _ in 0..40 {
            particles.update(&room);
            for p in &particles.list {
                assert!(!room.is_solid_at_tile(p.x.floor() as i32, p.y.floor() as i32));
            }
        }
        for _ in 0..40 {
            particles.update(&room);
        }
        assert!(particles.list.is_empty(), "gone after their lifetime");
    }

    #[test]
    fn the_same_seed_gives_the_same_particles() {
        let room = floor_room();
        let run = |seed| {
            let mut particles = Particles::new(seed);
            particles.emit(&shatter(slime_at(2.0, 1.5, false), 0.0, 0.0), &room);
            for _ in 0..10 {
                particles.update(&room);
            }
            particles.list
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }

    #[test]
    fn harder_landings_make_more_dust() {
        let room = floor_room();
        let count = |speed| {
            let mut particles = Particles::new(0);
            let dust = Effect::LandingDust {
                x: 2.5,
                y: 3.0,
                speed,
            };
            particles.emit(&dust, &room);
            particles.list.len()
        };
        assert_eq!(count(LANDING_DUST_MIN_VY), 2);
        assert!(count(0.3) > count(0.24));
        assert_eq!(count(1.0), 5);
    }
}
