//! Particles: single-pixel squares with gravity that bounce off the tiles.
//!
//! They are purely cosmetic, but they live in the game state (updated per
//! tick, drawn through the `DrawList`) so that captures and replays show them
//! exactly. They use their own random generator, so spawning particles never
//! changes the game's random numbers (enemy behavior, loot, maps).
//!
//! Entities don't spawn particles directly; they return an [`Effect`] in their
//! result enum and `Game` passes it to [`Particles::emit`].

use crate::state::common::{TILE_SIZE, random_unit_vector};
use crate::state::draw::DrawList;
use crate::state::map_like::MapLike;
use crate::state::update_ctx::GameRng;
use rand::{Rng, SeedableRng};
use std::ops::Range;

/// Something that makes particles, at a position in tiles.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Wood chips flying up from a broken crate.
    WoodChips { x: f32, y: f32 },
    /// Dust kicked up sideways where the player lands after a long fall.
    /// `speed` is the landing speed (see `LANDING_DUST_MIN_VY`).
    LandingDust { x: f32, y: f32, speed: f32 },
    /// A bit of dirt thrown up by a digging burrower.
    Dirt { x: f32, y: f32 },
    /// A burst in all directions in the given colors (an enemy dying).
    Burst {
        x: f32,
        y: f32,
        colors: &'static [[f32; 4]],
    },
}

/// The player makes landing dust when landing at least this fast (tiles per
/// tick): a fall of 3 tiles lands at about 0.198, 2 tiles (or a full jump) at
/// about 0.17.
pub const LANDING_DUST_MIN_VY: f32 = 0.19;

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// Colors taken from the sprites, so particles match the art. Wood and dirt
/// skip the sprites' darkest shades and add a lighter one, so they show up
/// against the dark background.
const WOOD: &[[f32; 4]] = &[rgb(143, 86, 59), rgb(184, 118, 72), rgb(102, 57, 49)];
const DUST: &[[f32; 4]] = &[rgb(155, 173, 183), rgb(115, 110, 104)];
const DIRT: &[[f32; 4]] = &[rgb(115, 110, 104), rgb(146, 122, 88), rgb(164, 129, 48)];
pub const SLIME_COLORS: &[[f32; 4]] = &[rgb(55, 148, 110), rgb(97, 167, 123), rgb(40, 108, 97)];
pub const BAT_COLORS: &[[f32; 4]] = &[rgb(118, 66, 138), rgb(148, 93, 146), rgb(86, 48, 120)];
pub const WORM_COLORS: &[[f32; 4]] = &[rgb(142, 12, 222), rgb(111, 10, 188), rgb(158, 44, 220)];
pub const BURROWER_COLORS: &[[f32; 4]] = &[rgb(164, 129, 48), rgb(181, 148, 76), rgb(138, 111, 52)];

/// Fastest fall, in tiles per tick.
const MAX_FALL: f32 = 0.3;

#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub gravity: f32,
    /// Ticks until it disappears; it fades out during the last third.
    pub ticks_left: u32,
    pub lifetime: u32,
    pub color: [f32; 4],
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

    fn alpha(&self) -> f32 {
        let fade_ticks = (self.lifetime / 3).max(1);
        (self.ticks_left as f32 / fade_ticks as f32).min(1.0)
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

    pub fn emit(&mut self, effect: &Effect) {
        match *effect {
            Effect::WoodChips { x, y } => {
                for _ in 0..10 {
                    let vx = self.rng.random_range(-0.06..0.06);
                    let vy = self.rng.random_range(-0.13..-0.04);
                    self.spawn(x, y, vx, vy, 0.007, 30..50, WOOD);
                }
            }
            Effect::LandingDust { x, y, speed } => {
                // Harder landings kick up more dust: 4 at the threshold, up to 10.
                let extra = ((speed - LANDING_DUST_MIN_VY) * 40.0).clamp(0.0, 6.0) as u32;
                for i in 0..4 + extra {
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let vx = side * self.rng.random_range(0.015..0.05);
                    let vy = self.rng.random_range(-0.05..-0.02);
                    // Just above the ground, so it doesn't start inside it.
                    self.spawn(x, y - 0.5 / TILE_SIZE, vx, vy, 0.002, 15..25, DUST);
                }
            }
            Effect::Dirt { x, y } => {
                for _ in 0..2 {
                    let vx = self.rng.random_range(-0.03..0.03);
                    let vy = self.rng.random_range(-0.1..-0.05);
                    self.spawn(x, y - 0.5 / TILE_SIZE, vx, vy, 0.007, 20..30, DIRT);
                }
            }
            Effect::Burst { x, y, colors } => {
                for _ in 0..14 {
                    let (dx, dy) = random_unit_vector(&mut self.rng, |_, _| true);
                    let speed = self.rng.random_range(0.03..0.08);
                    let (vx, vy) = (dx * speed, dy * speed - 0.03);
                    self.spawn(x, y, vx, vy, 0.005, 25..40, colors);
                }
            }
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
            lifetime,
            color,
        });
    }

    /// One art pixel per particle, snapped to the pixel grid so it stays crisp.
    pub fn draw(&self, out: &mut DrawList) {
        let px = 1.0 / TILE_SIZE;
        for p in &self.list {
            let x = (p.x * TILE_SIZE).floor() / TILE_SIZE;
            let y = (p.y * TILE_SIZE).floor() / TILE_SIZE;
            let [r, g, b, _] = p.color;
            out.rect(x, y, px, px, [r, g, b, p.alpha()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::map_like::Room;

    fn floor_room() -> Room {
        Room::from_ascii(0, 0, &["#####", "#...#", "#...#", "#####"])
    }

    #[test]
    fn particles_stay_out_of_walls_and_disappear() {
        let room = floor_room();
        let mut particles = Particles::new(1);
        particles.emit(&Effect::WoodChips { x: 2.5, y: 2.5 });
        assert_eq!(particles.list.len(), 10);
        // They never end up inside the walls or the floor.
        for _ in 0..25 {
            particles.update(&room);
            for p in &particles.list {
                assert!(!room.is_solid_at_tile(p.x.floor() as i32, p.y.floor() as i32));
            }
        }
        for _ in 0..50 {
            particles.update(&room);
        }
        assert!(particles.list.is_empty(), "gone after their lifetime");
    }

    #[test]
    fn the_same_seed_gives_the_same_particles() {
        let room = floor_room();
        let run = |seed| {
            let mut particles = Particles::new(seed);
            particles.emit(&Effect::Burst {
                x: 2.5,
                y: 2.0,
                colors: SLIME_COLORS,
            });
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
        let count = |speed| {
            let mut particles = Particles::new(0);
            particles.emit(&Effect::LandingDust {
                x: 2.5,
                y: 3.0,
                speed,
            });
            particles.list.len()
        };
        assert_eq!(count(LANDING_DUST_MIN_VY), 4);
        assert!(count(0.3) > count(0.24));
        assert_eq!(count(1.0), 10);
    }
}
