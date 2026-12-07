//! The snake: a row of one-tile balls that glides through the air like the
//! snake of the old phone game. The head goes straight from tile to tile and
//! picks a new way only at walls; the balls follow the path the head took.
//! Each ball takes its own hits, and a broken ball in the middle splits the
//! snake in two.

use crate::state::common::{BoundingBox, Health, Pos, TILE_SIZE};
use crate::state::draw::{DrawList, Sprite};
use crate::state::enemies::Enemy;
use crate::state::enemies::common::{
    ENEMY_DAMAGE_INSET, EnemyHitResult, EnemyHitType, EnemyUpdateResult, HitFeedback,
};
use crate::state::map_like::{GameMap, MapLike};
use crate::state::particles::Effect;
use crate::state::update_ctx::{GameRng, UpdateCtx};
use rand::{Rng, SeedableRng};
use std::collections::BTreeMap;

/// Balls in a new snake, the head included.
pub const LENGTH: usize = 7;
/// Hits each ball takes.
pub const BALL_HEALTH: u32 = 3;
/// Ticks to glide one tile. Positions are worked out from the whole ticks
/// moved (never added up), so the head lands exactly on each tile's center;
/// even, so the filler balls sit exactly halfway.
pub const TICKS_PER_TILE: u32 = 12;
/// Ticks a thrown item can't hit again: it overlaps the snake for several
/// ticks. Swings hit once each anyway.
const PROJECTILE_IMMUNITY_TICKS: u32 = 20;

/// A tile, or a step from one tile to the next.
pub type Tile = (i32, i32);

const UP: Tile = (0, -1);
/// Ticks between two crumbs of back-wall dust, each from the next ball in
/// turn.
const DUST_EVERY_TICKS: u32 = 1;

pub struct Snake {
    /// The tiles the head has passed, newest first: `trail[0]` is the last
    /// one it reached. Always one longer than `balls`, so every ball sits
    /// between two of them.
    trail: Vec<Tile>,
    /// Ticks the head has moved from `trail[0]` towards the next tile.
    step: u32,
    dir: Tile,
    /// The balls from the head back; a ball with no health left breaks at
    /// the snake's next update.
    balls: Vec<Health>,
    /// The room it stays in, found at its first update.
    room: Option<usize>,
    /// The head's box.
    bb: BoundingBox,
    feedback: HitFeedback,
    /// The ball that flashes white (`feedback.flash_ticks`).
    hit_ball: Option<usize>,
    immunity_ticks: u32,
    /// Ticks lived: the sway and the dust count them.
    ticks: u32,
}

impl Snake {
    /// A snake coiled up on the tile at `(x, y)`, all its balls on it: it
    /// uncoils as it moves, always starting upwards (so the room's designer
    /// knows where it goes first).
    pub fn new(x: f32, y: f32) -> Self {
        let tile = ((x + 0.5).floor() as i32, (y + 0.5).floor() as i32);
        Snake::from_trail(
            vec![tile; LENGTH + 1],
            0,
            UP,
            vec![Health::new(BALL_HEALTH); LENGTH],
            None,
        )
    }

    fn from_trail(
        mut trail: Vec<Tile>,
        step: u32,
        dir: Tile,
        balls: Vec<Health>,
        room: Option<usize>,
    ) -> Self {
        let last = *trail.last().expect("a trail");
        trail.resize(balls.len() + 1, last);
        let mut snake = Snake {
            trail,
            step,
            dir,
            balls,
            room,
            bb: ball_box(&Pos { x: 0.0, y: 0.0 }),
            feedback: HitFeedback::default(),
            hit_ball: None,
            immunity_ticks: 0,
            ticks: 0,
        };
        snake.bb = snake.ball_box(0);
        snake
    }

    /// The center of the point `behind` ticks of movement behind the head,
    /// along its path.
    fn center_at(&self, behind: u32) -> Pos {
        let t = TICKS_PER_TILE as f32;
        if behind <= self.step {
            let along = (self.step - behind) as f32 / t;
            let (x, y) = self.trail[0];
            return Pos {
                x: x as f32 + 0.5 + self.dir.0 as f32 * along,
                y: y as f32 + 0.5 + self.dir.1 as f32 * along,
            };
        }
        let r = behind - self.step;
        let last = self.trail.len() - 1;
        let k = ((r / TICKS_PER_TILE) as usize).min(last);
        let frac = (r % TICKS_PER_TILE) as f32 / t;
        let (a, b) = (self.trail[k], self.trail[(k + 1).min(last)]);
        Pos {
            x: a.0 as f32 + 0.5 + (b.0 - a.0) as f32 * frac,
            y: a.1 as f32 + 0.5 + (b.1 - a.1) as f32 * frac,
        }
    }

    fn ball_center(&self, ball: usize) -> Pos {
        self.center_at(ball as u32 * TICKS_PER_TILE)
    }

    fn ball_box(&self, ball: usize) -> BoundingBox {
        ball_box(&self.ball_center(ball))
    }

    /// Picks the way on at a tile's center (see `next_dir`). Returns false
    /// if it is walled in.
    fn choose_dir(&mut self, map: &GameMap, room: usize, rng: &mut GameRng) -> bool {
        // An open door is an empty tile, but going through it would leave
        // the room, where the snake no longer updates.
        let free = |t: Tile| {
            !map.is_solid_at_tile(t.0, t.1)
                && !map.is_door_at_i(t.0, t.1)
                && room_at(map, t) == Some(room)
        };
        match next_dir(self.trail[0], self.dir, free, rng) {
            Some(dir) => {
                self.dir = dir;
                true
            }
            None => false,
        }
    }

    /// Removes the broken balls (each bursts into pieces) and splits the
    /// snake where they were: it keeps the first run of whole balls, the
    /// other runs become new snakes.
    fn break_balls(&mut self) -> Vec<EnemyUpdateResult> {
        let broken = |h: &Health| h.is_empty();
        if !self.balls.iter().any(broken) || self.balls.iter().all(broken) {
            return vec![];
        }
        let mut results = vec![];
        let mut runs: Vec<(usize, usize)> = vec![];
        for (i, ball) in self.balls.iter().enumerate() {
            if ball.is_empty() {
                let mut drawn = DrawList::new();
                self.draw_ball(i, &mut drawn);
                results.push(EnemyUpdateResult::Effect(Effect::shatter(&drawn, 0.0, 0.0)));
            } else if let Some(run) = runs.last_mut().filter(|(s, n)| s + n == i) {
                run.1 += 1;
            } else {
                runs.push((i, 1));
            }
        }
        let mut pieces = runs.into_iter().map(|(start, len)| self.piece(start, len));
        let first = pieces.next().expect("a whole ball");
        for piece in pieces {
            results.push(EnemyUpdateResult::SpawnEnemy {
                enemy: Box::new(piece),
                max_in_room: usize::MAX,
            });
        }
        let (feedback, immunity_ticks) = (self.feedback, self.immunity_ticks);
        *self = first;
        self.feedback = feedback;
        self.immunity_ticks = immunity_ticks;
        results
    }

    /// A snake of the `len` balls from `start` on, where they are now: its
    /// first ball becomes the head and keeps going the way it was moving.
    fn piece(&self, start: usize, len: usize) -> Snake {
        let balls = self.balls[start..start + len].to_vec();
        let behind = start as u32 * TICKS_PER_TILE;
        if behind <= self.step {
            return Snake::from_trail(self.trail.clone(), self.step, self.dir, balls, self.room);
        }
        let r = behind - self.step;
        let k = (r / TICKS_PER_TILE) as usize;
        let rem = r % TICKS_PER_TILE;
        let (to, from) = (self.trail[k], self.trail[k + 1]);
        let dir = (to.0 - from.0, to.1 - from.1);
        if dir == (0, 0) {
            // Still coiled on that tile.
            Snake::from_trail(self.trail[k..].to_vec(), 0, self.dir, balls, self.room)
        } else if rem == 0 {
            Snake::from_trail(self.trail[k..].to_vec(), 0, dir, balls, self.room)
        } else {
            let step = TICKS_PER_TILE - rem;
            Snake::from_trail(self.trail[k + 1..].to_vec(), step, dir, balls, self.room)
        }
    }

    /// A crumb of the back wall from under one ball, each ball in turn.
    fn background_dust(&self) -> Vec<EnemyUpdateResult> {
        if !self.ticks.is_multiple_of(DUST_EVERY_TICKS) {
            return vec![];
        }
        let ball = (self.ticks / DUST_EVERY_TICKS) as usize % self.balls.len();
        let c = self.ball_center(ball);
        vec![EnemyUpdateResult::Effect(Effect::BackgroundDust {
            x: c.x,
            y: c.y,
        })]
    }

    /// Ball `ball`'s outline and fill, flashing white if it was just hit.
    fn draw_ball(&self, ball: usize, out: &mut DrawList) {
        let start = out.len();
        out.sprite(self.ball_sprite(ball, 1));
        out.sprite(self.ball_sprite(ball, 2));
        self.flash_ball(ball, start, out);
    }

    fn ball_sprite(&self, ball: usize, frame: u32) -> Sprite {
        let name = if ball == 0 {
            "snake_head"
        } else {
            "snake_ball"
        };
        self.body_sprite(name, frame, ball as u32 * TICKS_PER_TILE)
    }

    /// The small ball between ball `ball` and the one behind it.
    fn filler_sprite(&self, ball: usize, frame: u32) -> Sprite {
        let behind = ball as u32 * TICKS_PER_TILE + TICKS_PER_TILE / 2;
        self.body_sprite("snake_filler", frame, behind)
    }

    /// A body sprite `behind` ticks behind the head, turned the way that part
    /// of the body moves. The snake is seen from above, its spine along the
    /// middle; the sprites look right.
    fn body_sprite(&self, name: &'static str, frame: u32, behind: u32) -> Sprite {
        let mut bb = ball_box(&self.center_at(behind));
        let dir = self.dir_at(behind);
        // A wave runs down the body: each part sways across the way it moves,
        // a little after the one ahead of it. Whole pixels, so it stays crisp.
        let tau = 2.0 * std::f32::consts::PI;
        let phase = self.ticks as f32 / 48.0 - behind as f32 / (3 * TICKS_PER_TILE) as f32;
        let shake = (1.2 * libm::sinf(tau * phase)).round();
        bb.x += -dir.1 as f32 * shake / TILE_SIZE;
        bb.y += dir.0 as f32 * shake / TILE_SIZE;
        let sprite = Sprite::new(name, frame, bb.x, bb.y, bb.w, bb.h);
        sprite.turned(match dir {
            (0, 1) => 1,
            (-1, 0) => 2,
            (0, -1) => 3,
            _ => 0,
        })
    }

    /// The way the body moves at the point `behind` ticks behind the head.
    fn dir_at(&self, behind: u32) -> Tile {
        if behind <= self.step {
            return self.dir;
        }
        let r = behind - self.step;
        let last = self.trail.len() - 1;
        let k = ((r / TICKS_PER_TILE) as usize).min(last);
        let (to, from) = (self.trail[k], self.trail[(k + 1).min(last)]);
        match (to.0 - from.0, to.1 - from.1) {
            (0, 0) => self.dir,
            dir => dir,
        }
    }

    fn flash_ball(&self, ball: usize, start: usize, out: &mut DrawList) {
        if self.hit_ball == Some(ball) && self.feedback.flash_ticks > 0 {
            out.flash_since(start, 1.0);
        }
    }

    #[cfg(test)]
    fn ball_tiles(&self) -> Vec<(f32, f32)> {
        (0..self.balls.len())
            .map(|i| {
                let c = self.ball_center(i);
                (c.x - 0.5, c.y - 0.5)
            })
            .collect()
    }
}

fn ball_box(center: &Pos) -> BoundingBox {
    BoundingBox {
        x: center.x - 0.5,
        y: center.y - 0.5,
        w: 1.0,
        h: 1.0,
        vx: 0.0,
        vy: 0.0,
    }
}

/// The way on from tile `at` going `dir`: straight on if the next tile is
/// `free`, else a random free side, else back. `None` if walled in.
fn next_dir(at: Tile, dir: Tile, free: impl Fn(Tile) -> bool, rng: &mut GameRng) -> Option<Tile> {
    let free_way = |d: Tile| free((at.0 + d.0, at.1 + d.1));
    if free_way(dir) {
        return Some(dir);
    }
    let (dx, dy) = dir;
    let sides: Vec<Tile> = [(-dy, dx), (dy, -dx)]
        .into_iter()
        .filter(|&d| free_way(d))
        .collect();
    match sides.len() {
        0 if free_way((-dx, -dy)) => Some((-dx, -dy)),
        0 => None,
        n => Some(sides[rng.random_range(0..n)]),
    }
}

/// For the editor's path preview: how many times a snake placed at
/// `(x, y)` in `map` goes between each pair of neighbouring tiles, over
/// `runs` games (seeds 0, 1, ...) of `steps` tiles each. A pair is keyed
/// with its smaller tile first.
pub fn path_counts(
    map: &dyn MapLike,
    x: f32,
    y: f32,
    runs: u64,
    steps: usize,
) -> BTreeMap<(Tile, Tile), u32> {
    let mut counts = BTreeMap::new();
    let free = |t: Tile| !map.is_solid_at_tile(t.0, t.1);
    for seed in 0..runs {
        walk(&free, x, y, seed, steps, |at, next| {
            *counts.entry((at.min(next), at.max(next))).or_insert(0) += 1;
        });
    }
    counts
}

/// The way a snake placed at `(x, y)` goes in a game with `seed`, for the
/// editor: `on_step(from, to)` for each of up to `steps` tiles, through the
/// tiles that are `free`.
pub fn walk(
    free: &impl Fn(Tile) -> bool,
    x: f32,
    y: f32,
    seed: u64,
    steps: usize,
    mut on_step: impl FnMut(Tile, Tile),
) {
    let mut rng = GameRng::seed_from_u64(seed);
    let snake = Snake::new(x, y);
    let (mut at, mut dir) = (snake.trail[0], snake.dir);
    for _ in 0..steps {
        let Some(d) = next_dir(at, dir, free, &mut rng) else {
            return;
        };
        dir = d;
        let next = (at.0 + d.0, at.1 + d.1);
        on_step(at, next);
        at = next;
    }
}

fn room_at(map: &GameMap, tile: Tile) -> Option<usize> {
    map.get_room_at_i(tile.0, tile.1).map(|(i, _)| i)
}

impl Enemy for Snake {
    fn bb(&self) -> &BoundingBox {
        &self.bb
    }

    fn bb_mut(&mut self) -> &mut BoundingBox {
        &mut self.bb
    }

    fn feedback(&self) -> &HitFeedback {
        &self.feedback
    }

    fn feedback_mut(&mut self) -> &mut HitFeedback {
        &mut self.feedback
    }

    fn can_be_knocked_back(&self) -> bool {
        false
    }

    fn flashes_whole_body(&self) -> bool {
        false
    }

    fn parts(&self) -> Vec<BoundingBox> {
        (0..self.balls.len()).map(|i| self.ball_box(i)).collect()
    }

    fn damage_boxes(&self) -> Vec<BoundingBox> {
        (0..self.balls.len())
            .filter(|&i| !self.balls[i].is_empty())
            .map(|i| self.ball_box(i).inset(ENEMY_DAMAGE_INSET))
            .collect()
    }

    fn update(
        &mut self,
        map: &GameMap,
        _player: &BoundingBox,
        ctx: &mut UpdateCtx,
    ) -> Vec<EnemyUpdateResult> {
        self.immunity_ticks = self.immunity_ticks.saturating_sub(1);
        let mut results = self.break_balls();
        if self.feedback.flash_ticks == 0 {
            self.hit_ball = None;
        }
        let Some(room) = self.room.or_else(|| room_at(map, self.trail[0])) else {
            return results;
        };
        self.room = Some(room);
        if self.step > 0 || self.choose_dir(map, room, ctx.rng) {
            self.step += 1;
            if self.step == TICKS_PER_TILE {
                let (x, y) = self.trail[0];
                self.trail.insert(0, (x + self.dir.0, y + self.dir.1));
                self.trail.pop();
                self.step = 0;
            }
        }
        self.bb = self.ball_box(0);
        self.ticks += 1;
        results.extend(self.background_dust());
        results
    }

    fn maybe_got_hit(&mut self, hit_type: EnemyHitType) -> EnemyHitResult {
        self.maybe_got_hit_at(0, hit_type)
    }

    fn maybe_got_hit_at(&mut self, part: usize, hit_type: EnemyHitType) -> EnemyHitResult {
        let projectile = matches!(hit_type, EnemyHitType::Projectile);
        if matches!(hit_type, EnemyHitType::Stomp) || (projectile && self.immunity_ticks > 0) {
            return EnemyHitResult::DidNotHit;
        }
        let Some(ball) = self.balls.get_mut(part).filter(|b| !b.is_empty()) else {
            return EnemyHitResult::DidNotHit;
        };
        ball.decrease();
        self.hit_ball = Some(part);
        if projectile {
            self.immunity_ticks = PROJECTILE_IMMUNITY_TICKS;
        }
        EnemyHitResult::GotHit
    }

    fn maybe_damage_player(&self) -> Option<u32> {
        Some(1)
    }

    fn draw(&self, out: &mut DrawList) {
        // All outlines first, then the fills from the tail to the head: each
        // fill covers the outlines where balls meet, so the body reads as one.
        let n = self.balls.len();
        for frame in [1, 2] {
            for ball in (0..n).rev() {
                let start = out.len();
                out.sprite(self.ball_sprite(ball, frame));
                self.flash_ball(ball, start, out);
                if ball > 0 {
                    out.sprite(self.filler_sprite(ball - 1, frame));
                }
            }
        }
    }

    fn health_bars(&self) -> Vec<(BoundingBox, f32)> {
        (0..self.balls.len())
            .filter(|&i| {
                let h = self.balls[i];
                !h.is_empty() && h.current < h.max
            })
            .map(|i| (self.ball_box(i), self.balls[i].ratio()))
            .collect()
    }

    fn should_remove(&self) -> bool {
        self.balls.iter().all(|b| b.is_empty())
    }

    fn kill(&mut self) {
        for ball in &mut self.balls {
            ball.current = 0;
        }
    }

    fn get_health(&self) -> Health {
        Health {
            current: self.balls.iter().map(|b| b.current).sum(),
            max: self.balls.iter().map(|b| b.max).sum(),
        }
    }

    fn debug_state(&self) -> &'static str {
        match self.dir {
            (1, 0) => "right",
            (-1, 0) => "left",
            (0, 1) => "down",
            _ => "up",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_handler::NullSound;
    use crate::state::map_like::Room;

    fn map(rows: &[&str]) -> GameMap {
        GameMap::from_single_room(Room::from_ascii(0, 0, rows))
    }

    fn snake_at(x: i32, y: i32, dir: Tile) -> Snake {
        let mut snake = Snake::new(x as f32, y as f32);
        snake.dir = dir;
        snake
    }

    fn run(snake: &mut Snake, map: &GameMap, ticks: u32) -> Vec<EnemyUpdateResult> {
        let mut rng = GameRng::seed_from_u64(1);
        let mut ctx = UpdateCtx {
            sound: &NullSound,
            rng: &mut rng,
        };
        let player = ball_box(&Pos { x: -10.0, y: -10.0 });
        let mut results = vec![];
        for _ in 0..ticks {
            results.extend(snake.update(map, &player, &mut ctx));
        }
        results
    }

    const T: u32 = TICKS_PER_TILE;

    #[test]
    fn it_uncoils_from_one_tile_and_the_balls_follow_the_head() {
        let m = map(&["##########", "#........#", "##########"]);
        let mut snake = snake_at(1, 1, (1, 0));
        assert_eq!(snake.ball_tiles(), vec![(1.0, 1.0); LENGTH]);
        run(&mut snake, &m, 2 * T);
        let mut expected = vec![(3.0, 1.0), (2.0, 1.0)];
        expected.resize(LENGTH, (1.0, 1.0));
        assert_eq!(snake.ball_tiles(), expected);
        run(&mut snake, &m, T / 2);
        assert_eq!(snake.ball_tiles()[0], (3.5, 1.0));
        assert_eq!(snake.ball_tiles()[2], (1.5, 1.0));
    }

    #[test]
    fn at_a_corner_it_turns_the_only_free_way_and_the_body_follows_the_turn() {
        let m = map(&["#####", "#...#", "#.###", "#.###", "#####"]);
        // Heading up the column at x 1, it can only turn right at the top.
        let mut snake = snake_at(1, 3, (0, -1));
        run(&mut snake, &m, 3 * T);
        assert_eq!(snake.dir, (1, 0));
        assert_eq!(
            snake.ball_tiles()[..3],
            [(2.0, 1.0), (1.0, 1.0), (1.0, 2.0)]
        );
    }

    #[test]
    fn at_a_wall_it_turns_to_a_free_side() {
        let m = map(&["#####", "#...#", "#...#", "#...#", "#####"]);
        let mut snake = snake_at(1, 2, (-1, 0));
        run(&mut snake, &m, 1);
        assert!(
            snake.dir == (0, 1) || snake.dir == (0, -1),
            "{:?}",
            snake.dir
        );
    }

    #[test]
    fn in_a_dead_end_it_goes_back_over_itself() {
        let m = map(&["######", "#....#", "######"]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 3 * T);
        assert_eq!(snake.ball_tiles()[0], (4.0, 1.0));
        run(&mut snake, &m, T);
        assert_eq!(snake.dir, (-1, 0));
        assert_eq!(
            snake.ball_tiles()[..3],
            [(3.0, 1.0), (4.0, 1.0), (3.0, 1.0)]
        );
    }

    #[test]
    fn it_stays_in_its_room() {
        // The opening on the right leads out of the room.
        let m = map(&["####", "#...", "####"]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 2 * T);
        assert_eq!(snake.ball_tiles()[0].0, 3.0);
        run(&mut snake, &m, 1);
        assert_eq!(snake.dir, (-1, 0));
        assert_eq!(snake.ball_tiles()[0].0, 3.0 - 1.0 / T as f32);
    }

    #[test]
    fn dust_comes_from_under_each_ball_in_turn() {
        let m = map(&["##########", "#........#", "##########"]);
        let mut snake = snake_at(1, 1, (1, 0));
        let mut balls = vec![];
        for _ in 0..LENGTH as u32 * DUST_EVERY_TICKS {
            for r in run(&mut snake, &m, 1) {
                if let EnemyUpdateResult::Effect(Effect::BackgroundDust { x, y }) = r {
                    let ball = (0..LENGTH).rev().find(|&i| {
                        let c = snake.ball_center(i);
                        (c.x, c.y) == (x, y)
                    });
                    balls.push(ball.expect("under a ball"));
                }
            }
        }
        // Coiled balls share a center, so the tail end is all that tells
        // them apart; the last ball still shows each one gets its turn.
        assert_eq!(balls.len(), LENGTH);
        assert!(balls.contains(&(LENGTH - 1)));
    }

    #[test]
    fn it_treats_an_open_door_as_a_wall() {
        let room = Room::from_ascii(0, 0, &["#####", "#...>", "#####"]);
        let m = GameMap::from_single_room_with_open_doors(room, &[0]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 2 * T);
        assert_eq!(snake.ball_tiles()[0].0, 3.0);
        run(&mut snake, &m, 1);
        assert_eq!(snake.dir, (-1, 0));
    }

    #[test]
    fn each_ball_takes_its_own_hits_and_a_stomp_does_nothing() {
        let mut snake = snake_at(1, 1, (1, 0));
        assert!(matches!(
            snake.maybe_got_hit_at(0, EnemyHitType::Stomp),
            EnemyHitResult::DidNotHit
        ));
        for _ in 0..BALL_HEALTH {
            snake.maybe_got_hit_at(2, EnemyHitType::Swing);
        }
        assert!(snake.balls[2].is_empty());
        assert_eq!(snake.balls[1].current, BALL_HEALTH);
        assert!(matches!(
            snake.maybe_got_hit_at(2, EnemyHitType::Swing),
            EnemyHitResult::DidNotHit
        ));
    }

    #[test]
    fn a_broken_middle_ball_splits_the_snake() {
        let m = map(&["############", "#..........#", "############"]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 5 * T + T / 4);
        let before = snake.ball_tiles();
        for _ in 0..BALL_HEALTH {
            snake.maybe_got_hit_at(2, EnemyHitType::Swing);
        }
        let results = run(&mut snake, &m, 1);
        let spawned: Vec<Vec<BoundingBox>> = results
            .iter()
            .filter_map(|r| match r {
                EnemyUpdateResult::SpawnEnemy { enemy, .. } => Some(enemy.parts()),
                _ => None,
            })
            .collect();
        // The front keeps the head and ball 1 and moves on this tick; the
        // back two are a new snake (it moves from its own first update).
        let step = 1.0 / T as f32;
        assert_eq!(snake.balls.len(), 2);
        assert_eq!(snake.ball_tiles()[0], (before[0].0 + step, 1.0));
        assert_eq!(snake.ball_tiles()[1], (before[1].0 + step, 1.0));
        assert_eq!(spawned.len(), 1);
        let back: Vec<(f32, f32)> = spawned[0].iter().map(|b| (b.x, b.y)).collect();
        assert_eq!(back, before[3..].to_vec());
    }

    #[test]
    fn the_back_piece_starts_where_its_balls_were_and_keeps_going() {
        let m = map(&["############", "#..........#", "############"]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 5 * T + T / 4);
        let before = snake.ball_tiles();
        let back = snake.piece(3, LENGTH - 3);
        assert_eq!(back.ball_tiles(), before[3..].to_vec());
        assert_eq!(back.dir, (1, 0));
        let mut back = back;
        run(&mut back, &m, T);
        assert_eq!(back.ball_tiles()[0], (before[3].0 + 1.0, 1.0));
    }

    #[test]
    fn losing_the_head_makes_the_next_ball_the_head() {
        let m = map(&["############", "#..........#", "############"]);
        let mut snake = snake_at(1, 1, (1, 0));
        run(&mut snake, &m, 5 * T);
        let before = snake.ball_tiles();
        for _ in 0..BALL_HEALTH {
            snake.maybe_got_hit_at(0, EnemyHitType::Swing);
        }
        let results = run(&mut snake, &m, 1);
        assert!(
            !results
                .iter()
                .any(|r| matches!(r, EnemyUpdateResult::SpawnEnemy { .. }))
        );
        assert_eq!(snake.balls.len(), LENGTH - 1);
        let step = 1.0 / T as f32;
        assert_eq!(snake.ball_tiles()[0], (before[1].0 + step, 1.0));
    }

    #[test]
    fn the_path_preview_counts_the_steps_it_takes() {
        // In a corridor it can only go back and forth: every step between
        // the tiles, about equally often.
        let room = Room::from_ascii(0, 0, &["######", "#....#", "######"]);
        let counts = path_counts(&room, 1.0, 1.0, 2, 30);
        let keys: Vec<_> = counts.keys().copied().collect();
        assert_eq!(keys, [((1, 1), (2, 1)), ((2, 1), (3, 1)), ((3, 1), (4, 1))]);
        assert_eq!(counts.values().sum::<u32>(), 60);
    }

    #[test]
    fn it_dies_when_every_ball_is_broken() {
        let mut snake = snake_at(1, 1, (1, 0));
        snake.kill();
        assert!(snake.should_remove());
    }
}
