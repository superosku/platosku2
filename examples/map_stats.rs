//! Generates many random maps from the rooms in `rooms/` and prints their shape:
//! bounding box size, aspect ratio, how much of the bounding box the rooms fill,
//! how many rooms were placed, how often each room is used, and the loops
//! (connector rooms, see `map_like::connector`).
//!
//!     cargo run --example map_stats            # 200 seeds, floors 1 and 4
//!     cargo run --example map_stats -- 1000    # more seeds
//!     cargo run --example map_stats -- --show 14   # floor 1 of game seed 14, as ASCII
//!
//! Use it to compare map generator changes before and after. `--show` draws
//! the map of `Game::new_with_seed`: `#` wall, `.` open, `D` door between rooms,
//! `:` open and `%` wall in a connector room, `H` a ladder, a blank outside every room.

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
    println!(
        "Game seed {seed}: {} rooms + {} connectors, {} loops, {bw}x{bh} from ({bx}, {by})",
        map.room_count_without_connectors(),
        map.rooms.len() - map.room_count_without_connectors(),
        map.loop_count()
    );
    for y in by..by + bh as i32 {
        let row: String = (bx..bx + bw as i32)
            .map(|x| {
                let open = map.get_at(x, y).0 == BaseTile::Empty;
                match map.get_room_at_i(x, y) {
                    _ if map.is_door_at_i(x, y) => 'D',
                    _ if map.is_ladder_at(x, y) => 'H',
                    None => ' ',
                    Some((_, room)) if room.connector => {
                        if open {
                            ':'
                        } else {
                            '%'
                        }
                    }
                    Some(_) if open => '.',
                    Some(_) => '#',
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
        let (mut loops, mut connectors) = (Stats::new(), Stats::new());
        let mut maps_without_loops = 0;
        // Maps with 0, 1, 2 and 3+ loops; connectors joining 2, 3 and 4 doors.
        let mut loop_histogram = [0; 4];
        let mut connector_doors = [0; 3];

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

            loops.add(map.loop_count() as f32);
            loop_histogram[map.loop_count().min(3)] += 1;
            for room in map.rooms.iter().filter(|room| room.connector) {
                connector_doors[(room.get_doors().len() - 2).min(2)] += 1;
            }
            if map.loop_count() == 0 {
                maps_without_loops += 1;
            }
            let real_rooms = map.room_count_without_connectors();
            connectors.add((map.rooms.len() - real_rooms) as f32);
            requested += room_count;
            placed += real_rooms;
            if real_rooms < room_count {
                short_maps += 1;
            }
            // The first room is the start room; the exit room is the last
            // one that isn't a connector.
            let exit = map.rooms.iter().rposition(|room| !room.connector).unwrap();
            for (index, room) in map.rooms.iter().enumerate().skip(1) {
                if index == exit || room.connector {
                    continue;
                }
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
        println!(
            "  loops          {} ({maps_without_loops} maps without)",
            loops.summary()
        );
        println!("  connectors     {}", connectors.summary());
        let [none, one, two, more] = loop_histogram;
        println!("    maps with 0 / 1 / 2 / 3+ loops: {none} / {one} / {two} / {more}");
        let [two, three, four] = connector_doors;
        println!("    connectors joining 2 / 3 / 4 doors: {two} / {three} / {four}");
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
