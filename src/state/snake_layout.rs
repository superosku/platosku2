//! The editor's snake optimizer: turns background tiles into wood and wood
//! into background so that the room's snakes go over its tiles as evenly as
//! they can. The designer chooses what may change by what they paint as
//! background or wood (and may turn the wood into stone afterwards).

use crate::state::enemies::snake::{Tile, walk};
use crate::state::update_ctx::GameRng;
use rand::Rng;

/// Games each snake plays for a score, as many as the path preview shows.
const RUNS: u64 = 20;

/// Which tiles of a rectangle are solid. Outside it nothing is free.
pub struct Grid {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    solid: Vec<bool>,
}

impl Grid {
    pub fn new(x: i32, y: i32, w: u32, h: u32, solid: impl Fn(Tile) -> bool) -> Grid {
        let (w, h) = (w as i32, h as i32);
        let solid = (0..w * h).map(|i| solid((x + i % w, y + i / w))).collect();
        Grid { x, y, w, h, solid }
    }

    fn index(&self, (tx, ty): Tile) -> Option<usize> {
        let (rx, ry) = (tx - self.x, ty - self.y);
        (rx >= 0 && ry >= 0 && rx < self.w && ry < self.h).then(|| (rx + ry * self.w) as usize)
    }

    pub fn is_solid(&self, tile: Tile) -> bool {
        self.index(tile).is_none_or(|i| self.solid[i])
    }

    fn set_solid(&mut self, tile: Tile, solid: bool) {
        if let Some(i) = self.index(tile) {
            self.solid[i] = solid;
        }
    }

    fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        (0..self.w * self.h).map(|i| (self.x + i % self.w, self.y + i / self.w))
    }
}

/// Changes `grid` with `tries` random flips of the `changeable` tiles
/// (solid to free or back), keeping each that leaves the snakes placed at
/// `snakes` going over the tiles no less evenly (see [`unevenness`]).
/// Returns the tiles it changed, each with whether it is now solid.
pub fn optimize(
    grid: &mut Grid,
    snakes: &[(f32, f32)],
    changeable: &[Tile],
    steps: usize,
    tries: u32,
    rng: &mut GameRng,
) -> Vec<(Tile, bool)> {
    if changeable.is_empty() || snakes.is_empty() {
        return vec![];
    }
    let start: Vec<bool> = changeable.iter().map(|&t| grid.is_solid(t)).collect();
    // The tiles that should be gone over: those free now and those that
    // could be. A tile made solid counts as never gone over.
    let targets: Vec<Tile> = grid
        .tiles()
        .filter(|&t| !grid.is_solid(t) || changeable.contains(&t))
        .collect();
    let mut best = unevenness(grid, snakes, &targets, steps);
    for _ in 0..tries {
        let tile = changeable[rng.random_range(0..changeable.len())];
        let solid = grid.is_solid(tile);
        grid.set_solid(tile, !solid);
        let score = unevenness(grid, snakes, &targets, steps);
        // Equal scores are kept too, so it can drift across flat stretches.
        if score <= best {
            best = score;
        } else {
            grid.set_solid(tile, solid);
        }
    }
    changeable
        .iter()
        .zip(start)
        .filter(|&(&t, was)| grid.is_solid(t) != was)
        .map(|(&t, was)| (t, !was))
        .collect()
}

/// How unevenly the snakes go over `targets`: the spread of the visits to
/// each tile relative to their mean (0: every tile equally often). Tiles
/// they never reach count, so walling much off doesn't pay.
pub fn unevenness(grid: &Grid, snakes: &[(f32, f32)], targets: &[Tile], steps: usize) -> f32 {
    let mut visits = vec![0u32; grid.solid.len()];
    let free = |t: Tile| !grid.is_solid(t);
    for &(x, y) in snakes {
        for seed in 0..RUNS {
            walk(&free, x, y, seed, steps, |_, to| {
                if let Some(i) = grid.index(to) {
                    visits[i] += 1;
                }
            });
        }
    }
    let counts: Vec<f32> = targets
        .iter()
        .filter_map(|&t| grid.index(t))
        .map(|i| visits[i] as f32)
        .collect();
    let n = counts.len() as f32;
    let mean = counts.iter().sum::<f32>() / n.max(1.0);
    if mean == 0.0 {
        return f32::MAX;
    }
    let variance = counts.iter().map(|c| (c - mean) * (c - mean)).sum::<f32>() / n;
    variance.sqrt() / mean
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    /// A grid from ASCII rows (`#` solid), at (0, 0).
    fn grid(rows: &[&str]) -> Grid {
        let (w, h) = (rows[0].len() as u32, rows.len() as u32);
        Grid::new(0, 0, w, h, |(x, y)| {
            rows[y as usize].as_bytes()[x as usize] == b'#'
        })
    }

    const OPEN: [&str; 8] = [
        "############",
        "#..........#",
        "#..........#",
        "#..........#",
        "#..........#",
        "#..........#",
        "#..........#",
        "############",
    ];

    fn inside(g: &Grid) -> Vec<Tile> {
        g.tiles()
            .filter(|&(x, y)| !g.is_solid((x, y)) && (x, y) != (5, 6))
            .collect()
    }

    #[test]
    fn it_spreads_a_snake_over_an_open_room_more_evenly() {
        let mut g = grid(&OPEN);
        let changeable = inside(&g);
        let targets = changeable.clone();
        let snakes = [(5.0, 6.0)];
        let before = unevenness(&g, &snakes, &targets, 500);
        let mut rng = GameRng::seed_from_u64(1);
        let changed = optimize(&mut g, &snakes, &changeable, 500, 300, &mut rng);
        let after = unevenness(&g, &snakes, &targets, 500);
        assert!(!changed.is_empty());
        assert!(after < before * 0.8, "{before} -> {after}");
    }

    #[test]
    fn it_changes_only_the_changeable_tiles_and_reports_them() {
        let mut g = grid(&OPEN);
        let start = grid(&OPEN);
        // Only the left half; the snake's own tile stays free.
        let changeable: Vec<Tile> = inside(&g).into_iter().filter(|t| t.0 < 6).collect();
        let mut rng = GameRng::seed_from_u64(2);
        let changed = optimize(&mut g, &[(5.0, 6.0)], &changeable, 300, 200, &mut rng);
        for t in start.tiles() {
            let flipped = g.is_solid(t) != start.is_solid(t);
            assert_eq!(flipped, changed.contains(&(t, g.is_solid(t))), "{t:?}");
            assert!(!flipped || changeable.contains(&t), "{t:?}");
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_room() {
        let run = || {
            let mut g = grid(&OPEN);
            let changeable = inside(&g);
            let mut rng = GameRng::seed_from_u64(3);
            optimize(&mut g, &[(5.0, 6.0)], &changeable, 300, 100, &mut rng)
        };
        assert_eq!(run(), run());
    }
}
