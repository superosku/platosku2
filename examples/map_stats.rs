//! Generates many random maps from the rooms in `rooms/` and prints their shape:
//! bounding box size, aspect ratio, how much of the bounding box the rooms fill,
//! how many rooms were placed, and how often each room is used.
//!
//!     cargo run --example map_stats            # 200 seeds, floors 1 and 4
//!     cargo run --example map_stats -- 1000    # more seeds
//!     cargo run --example map_stats -- --show 14   # floor 1 of game seed 14, as ASCII
//!
//! Use it to compare map generator changes before and after. `--show` draws
//! the map of `Game::new_with_seed`: `#` wall, `.` open, `D` door between rooms,
//! a blank outside every room.

use platosku2::state::GameRng;
use platosku2::state::floor::FloorConfig;
use platosku2::state::game_state::Game;
use platosku2::state::map_like::BaseTile;
use platosku2::state::map_like::{GameMap, MapLike, Room};
use rand::{Rng, SeedableRng};

struct Stats {
    values: Vec<f32>,
}

impl Stats {
    fn new() -> Stats {
        Stats { values: Vec::new() }
    }
    fn add(&mut self, v: f32) {
        self.values.push(v);
    }
    fn summary(&self) -> String {
        let n = self.values.len() as f32;
        let avg = self.values.iter().sum::<f32>() / n;
        let min = self.values.iter().cloned().fold(f32::MAX, f32::min);
        let max = self.values.iter().cloned().fold(f32::MIN, f32::max);
        format!("avg {avg:6.2}  min {min:6.2}  max {max:6.2}")
    }
}

/// Which file a placed room came from: rooms are matched by size and door count.
fn room_name(rooms: &[(String, Room)], room: &Room) -> String {
    let matches: Vec<&String> = rooms
        .iter()
        .filter(|(_, r)| {
            !r.disabled
                && r.w == room.w
                && r.h == room.h
                && r.get_doors().len() == room.get_doors().len()
        })
        .map(|(name, _)| name)
        .collect();
    match matches.as_slice() {
        [name] => name.trim_end_matches(".json").to_string(),
        _ => format!("{}x{}?", room.w, room.h),
    }
}

fn show(seed: u64) {
    let game = Game::new_with_seed(seed);
    let map = &game.map;
    let (bx, by, bw, bh) = MapLike::get_bounds(map);
    println!("Game seed {seed}: {} rooms, {bw}x{bh}", map.rooms.len());
    for y in by..by + bh as i32 {
        let row: String = (bx..bx + bw as i32)
            .map(|x| {
                if map.is_door_at_i(x, y) {
                    'D'
                } else if map.get_room_at_i(x, y).is_none() {
                    ' '
                } else if map.get_at(x, y).0 == BaseTile::Empty {
                    '.'
                } else {
                    '#'
                }
            })
            .collect();
        println!("{}", row.trim_end());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--show") {
        let seed = args
            .get(2)
            .and_then(|s| s.parse().ok())
            .expect("--show <seed>");
        show(seed);
        return;
    }
    let seeds: u64 = args
        .get(1)
        .map(|s| s.parse().expect("seed count"))
        .unwrap_or(200);
    let rooms = Room::load_rooms_from_folder();
    let candidates: Vec<Room> = rooms.iter().map(|(_, r)| r.clone()).collect();

    for floor in [1, 4] {
        let range = FloorConfig::for_floor(floor).room_count;
        let (mut w, mut h, mut aspect, mut fill) =
            (Stats::new(), Stats::new(), Stats::new(), Stats::new());
        let (mut requested, mut placed, mut short_maps) = (0, 0, 0);
        let mut usage: Vec<(String, usize)> = Vec::new();
        let mut worst = (0.0, 0, 0, 0);

        for seed in 0..seeds {
            let mut rng = GameRng::seed_from_u64(seed);
            let room_count = rng.random_range(range.clone());
            let map = GameMap::new_random(&candidates, &mut rng, room_count);

            let (bx, by, bw, bh) = MapLike::get_bounds(&map);
            w.add(bw as f32);
            h.add(bh as f32);
            let ratio = bw.max(bh) as f32 / bw.min(bh) as f32;
            aspect.add(ratio);
            if ratio > worst.0 {
                worst = (ratio, seed, bw, bh);
            }
            let covered = (bx..bx + bw as i32)
                .flat_map(|x| (by..by + bh as i32).map(move |y| (x, y)))
                .filter(|&(x, y)| map.get_room_at_i(x, y).is_some())
                .count();
            fill.add(covered as f32 / (bw * bh) as f32);

            requested += room_count;
            placed += map.rooms.len();
            if map.rooms.len() < room_count {
                short_maps += 1;
            }
            // The first room is the start room and the last one the exit room.
            for room in &map.rooms[1..map.rooms.len() - 1] {
                let name = room_name(&rooms, room);
                match usage.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, count)) => *count += 1,
                    None => usage.push((name, 1)),
                }
            }
        }

        println!("Floor {floor}: {range:?} rooms, {seeds} seeds");
        println!("  width          {}", w.summary());
        println!("  height         {}", h.summary());
        println!("  aspect (long/short) {}", aspect.summary());
        println!(
            "    widest: seed {} ({}x{}); over 2:1 in {} maps",
            worst.1,
            worst.2,
            worst.3,
            aspect.values.iter().filter(|&&a| a > 2.0).count()
        );
        println!("  fill (room tiles / bbox) {}", fill.summary());
        println!("  rooms placed {placed} of {requested} requested ({short_maps} maps short)");
        usage.sort();
        let total: usize = usage.iter().map(|(_, c)| c).sum();
        let fair = total as f32 / usage.len() as f32;
        for (name, count) in &usage {
            println!(
                "    {name}: {count:5} ({:5.1} %, {:4.2}x fair share)",
                100.0 * *count as f32 / total as f32,
                *count as f32 / fair
            );
        }
    }
}
