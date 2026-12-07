//! Checks on the game content in `rooms/` and on map generation. These catch a
//! broken room saved from the editor before it shows up as a weird bug in play.

use platosku2::state::GameRng;
use platosku2::state::map_like::connector::{
    CONNECTOR_MAX_SIZE, CONNECTOR_MIN_ROOM_DISTANCE, CONNECTOR_WIDEN,
};
use platosku2::state::map_like::{GameMap, MapLike, ObjectTemplateType, Room};
use rand::SeedableRng;

fn all_rooms() -> Vec<(String, Room)> {
    Room::load_rooms_from_folder()
}

/// Every version of every room (every combination of its variants), resolved,
/// named `r_NNN.json` (base) or `r_NNN.json variants 1 3`, each also with all its
/// door layers applied (`... all doors`), as if every door were connected.
/// A flippable room adds all of them flipped too (`r_NNN.json flipped ...`).
fn all_versions() -> Vec<(String, Room)> {
    all_rooms()
        .into_iter()
        .flat_map(|(name, room)| {
            let mut sides = vec![(name.clone(), room.clone())];
            if room.flippable {
                sides.push((format!("{name} flipped"), room.flipped()));
            }
            sides
        })
        .flat_map(|(name, room)| {
            room.variant_combinations()
                .into_iter()
                .flat_map(|on| {
                    let name = if on.is_empty() {
                        name.clone()
                    } else {
                        let numbers: Vec<String> = on.iter().map(|i| (i + 1).to_string()).collect();
                        format!("{name} variants {}", numbers.join(" "))
                    };
                    let resolved = room.resolve(&on);
                    let mut all_doors = resolved.clone();
                    all_doors.apply_door_layers(|_| true);
                    [
                        (name.clone(), resolved),
                        (format!("{name} all doors"), all_doors),
                    ]
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn room_candidates() -> Vec<Room> {
    all_rooms().into_iter().map(|(_, room)| room).collect()
}

/// The test dummy is only for automated tests: no room places it.
#[test]
fn no_room_has_the_test_dummy() {
    for (name, room) in all_versions() {
        assert!(
            !room.has_enemy(ObjectTemplateType::Dummy),
            "{name} has the test dummy"
        );
    }
}

#[test]
fn all_rooms_load_and_have_doors() {
    let rooms = all_versions();
    assert!(!rooms.is_empty(), "no rooms found in rooms/");
    for (name, room) in &rooms {
        assert!(!room.get_doors().is_empty(), "{name} has no doors");
        assert!(room.w > 0 && room.h > 0, "{name} is empty");
    }
}

#[test]
fn object_chances_are_between_0_and_1() {
    for (name, room) in all_versions() {
        for template in &room.object_templates {
            assert!(
                (0.0..=1.0).contains(&template.chance),
                "{name}: {:?} has chance {}",
                template.object_type(),
                template.chance
            );
        }
    }
}

/// An enemy or item placed (even a pixel or two) inside a wall can't move, or
/// gets stuck in a loop (a mimic 2 px in the floor never hopped). The editor
/// should snap objects to the floor, but one dragged by hand can end up
/// inside it, so check every version of every room, with all its doors
/// connected too (a door's layer can fill tiles).
#[test]
fn nothing_is_placed_inside_a_wall() {
    let mut inside = Vec::new();
    for (name, room) in all_versions() {
        for template in &room.object_templates {
            let bb = template.get_bb();
            // A hair smaller: a one-tile box (the snake) placed exactly on its
            // tile only touches the walls around it.
            let inner = bb.inset(0.001);
            if room.overlaps_solid(inner.x, inner.y, inner.w, inner.h) {
                inside.push(format!(
                    "{name}: {:?} (its box: x {:.3} to {:.3}, y {:.3} to {:.3})",
                    template.object_type(),
                    bb.x,
                    bb.x + bb.w,
                    bb.y,
                    bb.y + bb.h
                ));
            }
        }
    }
    assert!(inside.is_empty(), "inside a wall:\n{}", inside.join("\n"));
}

#[test]
fn some_enabled_room_has_a_start_door() {
    let start_rooms: Vec<String> = all_rooms()
        .into_iter()
        .filter(|(_, room)| !room.disabled && room.get_start_pos().is_some())
        .map(|(name, _)| name)
        .collect();
    assert!(!start_rooms.is_empty(), "no enabled room has a start door");
}

#[test]
fn doors_face_out_of_the_room() {
    use platosku2::state::BaseTile;
    use platosku2::state::map_like::DoorDir;
    for (name, room) in all_versions() {
        let (rx, ry) = room.get_pos();
        for door in room.get_doors() {
            let (dx, dy) = match door.dir {
                DoorDir::Left => (-1, 0),
                DoorDir::Right => (1, 0),
                DoorDir::Up => (0, -1),
                DoorDir::Down => (0, 1),
            };
            let (x, y) = (rx + door.x as i32, ry + door.y as i32);
            let inside = (rx + door.x as i32 - dx, ry + door.y as i32 - dy);
            let outside = (x + dx, y + dy);

            let outside_tile = room.get_relative(outside.0, outside.1).map(|t| t.0);
            assert!(
                matches!(outside_tile, None | Some(BaseTile::NotPartOfRoom)),
                "{name}: door {door:?} does not lead out of the room (beyond it: {outside_tile:?})"
            );
            let inside_tile = room.get_relative(inside.0, inside.1).map(|t| t.0);
            assert!(
                matches!(inside_tile, Some(t) if t != BaseTile::NotPartOfRoom),
                "{name}: door {door:?} has no room tile behind it"
            );
        }
    }
}

#[test]
fn some_enabled_room_has_an_exit_door() {
    let exit_rooms: Vec<String> = all_rooms()
        .into_iter()
        .filter(|(_, room)| !room.disabled && room.get_exit_pos().is_some())
        .map(|(name, _)| name)
        .collect();
    assert!(!exit_rooms.is_empty(), "no enabled room has an exit door");
}

#[test]
fn no_room_has_both_a_start_and_an_exit_door() {
    for (name, room) in all_versions() {
        assert!(
            room.get_start_pos().is_none() || room.get_exit_pos().is_none(),
            "{name} has both a start and an exit door"
        );
    }
}

/// The generator classifies a room by its base (start, exit or normal), so
/// every variant and door layer must keep the base's start and exit doors.
#[test]
fn variants_keep_the_start_and_exit_doors_of_their_room() {
    for (name, room) in all_rooms() {
        for (version, resolved) in all_versions()
            .into_iter()
            .filter(|(version, _)| version.starts_with(&name))
        {
            let base = if version.starts_with(&format!("{name} flipped")) {
                room.flipped().resolve(&[])
            } else {
                room.resolve(&[])
            };
            assert_eq!(
                (resolved.get_start_pos(), resolved.get_exit_pos()),
                (base.get_start_pos(), base.get_exit_pos()),
                "{version}: start or exit door differs from the base"
            );
        }
    }
}

/// Variants and door layers only change the inside of a room: they paint
/// only on the room's own tiles, never cut tiles out of it and never paint
/// over a door. So the room looks the same from outside whatever version is
/// picked and whichever doors get connected.
#[test]
fn variants_and_door_layers_stay_inside_the_room() {
    use platosku2::state::BaseTile;
    for (name, room) in all_rooms() {
        let doors: Vec<(i32, i32)> = room
            .get_doors()
            .iter()
            .map(|door| room.rel_to_abs((door.x, door.y)))
            .collect();
        let variants = room
            .variants
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("variant {}", i + 1), v));
        let layers = room.get_doors().iter().map(|door| {
            (
                format!("door {:?} at ({}, {})", door.dir, door.x, door.y),
                &door.layer,
            )
        });
        for (what, layer) in variants.chain(layers) {
            for (x, y) in layer.painted_cells() {
                let base = room.get_relative(x, y).map(|t| t.0);
                assert!(
                    matches!(base, Some(t) if t != BaseTile::NotPartOfRoom),
                    "{name} {what}: paints ({x}, {y}) outside the room"
                );
                assert_ne!(
                    layer.get(x, y).0,
                    Some(BaseTile::NotPartOfRoom),
                    "{name} {what}: cuts ({x}, {y}) out of the room"
                );
                assert!(
                    !doors.contains(&(x, y)),
                    "{name} {what}: paints over the door at ({x}, {y})"
                );
            }
        }
    }
}

/// Saving a room (from the editor) writes what was loaded, so room files
/// without variants stay as they were (old files without `disabled` get it).
#[test]
fn room_files_save_as_they_were_loaded() {
    use serde_json::Value;
    for (name, room) in all_rooms() {
        let text = std::fs::read_to_string(format!("rooms/{name}")).unwrap();
        let mut file: Value = serde_json::from_str(&text).unwrap();
        file.as_object_mut()
            .unwrap()
            .entry("disabled")
            .or_insert(Value::Bool(false));
        // Through text, so f32 positions compare as written
        let saved: Value = serde_json::from_str(&serde_json::to_string(&room).unwrap()).unwrap();
        assert_eq!(file, saved, "{name} would change when saved again");
    }
}

const SEEDS: u64 = 200;
/// Seeds for `every_room_is_used_about_equally_often`.
const USAGE_SEEDS: u64 = 1000;

#[test]
fn map_generation_works_for_many_seeds() {
    check_generated_maps(&room_candidates());
}

/// Rooms are flippable one by one in the editor; this checks maps where all
/// of them are, so turning it on for any room can't break map generation.
#[test]
fn map_generation_works_with_every_room_flippable() {
    let mut candidates = room_candidates();
    for room in &mut candidates {
        room.flippable = true;
    }
    check_generated_maps(&candidates);
}

fn check_generated_maps(candidates: &[Room]) {
    for seed in 0..SEEDS {
        let mut rng = GameRng::seed_from_u64(seed);
        // Every room count the floors use (see `FloorConfig`).
        let room_count = 5 + (seed % 6) as usize;
        let map = GameMap::new_random(candidates, &mut rng, room_count);
        assert!(
            map.rooms.iter().all(|room| !room.disabled),
            "seed {seed}: a disabled room was used"
        );

        assert_eq!(
            map.room_count_without_connectors(),
            room_count,
            "seed {seed}: expected {room_count} rooms (connectors come on top)"
        );
        // Every added room comes with one door, every connector with one
        // per room it joins (at least two).
        let connector_doors: usize = map
            .rooms
            .iter()
            .filter(|room| room.connector)
            .map(|room| {
                assert!(room.get_doors().len() >= 2, "seed {seed}: connector doors");
                room.get_doors().len()
            })
            .sum();
        assert_eq!(
            map.doors.len(),
            room_count - 1 + connector_doors,
            "seed {seed}: doors"
        );

        // Exactly one exit, in the last room added that isn't a connector
        // (connectors may still join it afterwards).
        let exits: Vec<usize> = (0..map.rooms.len())
            .filter(|&i| map.rooms[i].get_exit_pos().is_some())
            .collect();
        let last_room = map.rooms.iter().rposition(|room| !room.connector).unwrap();
        assert_eq!(exits, vec![last_room], "seed {seed}: exit rooms");
        let (ex, ey) = map.exit_pos().unwrap();
        assert!(
            !map.is_solid_at_tile(ex, ey) && map.is_solid_at_tile(ex, ey + 1),
            "seed {seed}: the exit door should be open, with ground below it"
        );

        // The player must start in open space.
        let (sx, sy) = map.player_start_pos();
        assert!(
            !map.is_solid_at_tile(sx as i32, sy as i32),
            "seed {seed}: player starts inside a solid tile"
        );

        // Every door must connect two rooms, open on both sides.
        for door in &map.doors {
            let (a, b) = if door.goes_up_down {
                ((door.x, door.y - 1), (door.x, door.y + 1))
            } else {
                ((door.x - 1, door.y), (door.x + 1, door.y))
            };
            assert!(
                !map.is_solid_at_tile(door.x, door.y),
                "seed {seed}: door at ({}, {}) is solid",
                door.x,
                door.y
            );
            for side in [a, b] {
                assert!(
                    !map.is_solid_at_tile(side.0, side.1),
                    "seed {seed}: door at ({}, {}) is blocked at {side:?}",
                    door.x,
                    door.y
                );
            }
            let (room_a, room_b) = (map.get_room_at_i(a.0, a.1), map.get_room_at_i(b.0, b.1));
            assert!(
                room_a.is_some() && room_b.is_some(),
                "seed {seed}: door at ({}, {}) does not connect two rooms",
                door.x,
                door.y
            );
            // The exit room is never right next to the start room.
            let pair = [room_a.unwrap().0, room_b.unwrap().0];
            assert!(
                !(pair.contains(&0) && pair.contains(&last_room)),
                "seed {seed}: the exit room is attached to the start room"
            );
        }
    }
}

#[test]
fn generated_maps_have_no_stacked_duplicate_rooms() {
    let candidates = room_candidates();
    for seed in 0..SEEDS {
        let mut rng = GameRng::seed_from_u64(seed);
        let map = GameMap::new_random(&candidates, &mut rng, 10);
        let positions: Vec<((i32, i32), u32, u32)> =
            map.rooms.iter().map(|r| (r.get_pos(), r.w, r.h)).collect();
        for (i, a) in positions.iter().enumerate() {
            for b in &positions[i + 1..] {
                assert_ne!(
                    a, b,
                    "seed {seed}: two identical rooms at the same position"
                );
            }
        }
    }
}

/// Rooms on a generated map are copies; this tells which room file one came
/// from, by size and door count.
fn room_signature(room: &Room) -> (u32, u32, usize) {
    (room.w, room.h, room.get_doors().len())
}

#[test]
fn every_room_is_used_about_equally_often() {
    let candidates = room_candidates();
    // The signatures of each normal room's versions (a variant can change
    // the room's size and doors).
    let normal: Vec<Vec<(u32, u32, usize)>> = candidates
        .iter()
        .filter(|r| !r.disabled && r.get_start_pos().is_none() && r.get_exit_pos().is_none())
        .map(|r| {
            (r.variant_combinations().iter())
                .map(|on| room_signature(&r.resolve(on)))
                .collect()
        })
        .collect();
    let mut used = vec![0.0f32; normal.len()];
    // More seeds than the other tests: with many rooms, each is used only
    // ~50 times in 200 maps, too few to tell a bias from chance.
    for seed in 0..USAGE_SEEDS {
        let mut rng = GameRng::seed_from_u64(seed);
        let room_count = 5 + (seed % 6) as usize;
        let map = GameMap::new_random(&candidates, &mut rng, room_count);
        // The first room is the start room; skip the exit room and connectors.
        for room in &map.rooms[1..] {
            if room.connector || room.get_exit_pos().is_some() {
                continue;
            }
            let sig = room_signature(room);
            // Rooms with a version of the same signature share the count.
            let owners: Vec<usize> = (0..normal.len())
                .filter(|&i| normal[i].contains(&sig))
                .collect();
            for &i in &owners {
                used[i] += 1.0 / owners.len() as f32;
            }
        }
    }
    let total = used.iter().sum::<f32>();
    let fair = total / normal.len() as f32;
    // Each room is picked uniformly and always fits, so its count is
    // binomial around `fair` (standard deviation about `sqrt(fair)`, ~5 % at
    // 20 rooms). A fixed share limit fails by chance as rooms are added: any
    // new room reshuffles the random picks. Four deviations almost never
    // fail by chance and still catch a real bias (the generator before
    // compact maps gave 0.78-1.58).
    let allowed = 4.0 * fair.sqrt() / fair;
    for (i, sigs) in normal.iter().enumerate() {
        let share = used[i] / fair;
        assert!(
            (share - 1.0).abs() <= allowed,
            "room {sigs:?} is used {share:.2}x its fair share, allowed 1 ± {allowed:.2} ({used:?})"
        );
    }
}

#[test]
fn generated_maps_are_roughly_square() {
    let candidates = room_candidates();
    let mut ratios = Vec::new();
    for seed in 0..SEEDS {
        let mut rng = GameRng::seed_from_u64(seed);
        let room_count = 5 + (seed % 6) as usize;
        let map = GameMap::new_random(&candidates, &mut rng, room_count);
        let (_, _, w, h) = MapLike::get_bounds(&map);
        ratios.push(w.max(h) as f32 / w.min(h) as f32);
    }
    let average = ratios.iter().sum::<f32>() / ratios.len() as f32;
    let beyond_2_1 = ratios.iter().filter(|&&r| r > 2.0).count();
    // Measured: average 1.54, 8 of 200 beyond 2:1 (the generator before
    // compact maps: average 2.04, 84 beyond 2:1).
    assert!(average < 1.7, "average aspect ratio {average:.2}");
    assert!(beyond_2_1 <= 15, "{beyond_2_1} maps are wider than 2:1");
}

/// Connector rooms (`map_like::connector`) make loops on most maps, stay
/// room sized, and only join rooms that weren't close before.
#[test]
fn connectors_make_loops_on_most_maps() {
    let candidates = room_candidates();
    let mut maps_with_loops = 0;
    for seed in 0..SEEDS {
        let mut rng = GameRng::seed_from_u64(seed);
        let room_count = 5 + (seed % 6) as usize;
        let map = GameMap::new_random(&candidates, &mut rng, room_count);
        // A connector with n doors closes n - 1 loops (a T connector two).
        let loops: usize = map
            .rooms
            .iter()
            .filter(|room| room.connector)
            .map(|room| room.get_doors().len() - 1)
            .sum();
        assert_eq!(map.loop_count(), loops, "seed {seed}: loops");
        if map.loop_count() > 0 {
            maps_with_loops += 1;
        }
        for (index, room) in map.rooms.iter().enumerate() {
            if !room.connector {
                continue;
            }
            // Found in a window of at most CONNECTOR_MAX_SIZE, then widened
            // by at most CONNECTOR_WIDEN tiles on each side.
            let max = CONNECTOR_MAX_SIZE + 2 * CONNECTOR_WIDEN as u32;
            assert!(
                room.w <= max && room.h <= max,
                "seed {seed}: a {}x{} connector",
                room.w,
                room.h
            );
            // Without this connector (and the later ones), at least two of
            // its rooms were CONNECTOR_MIN_ROOM_DISTANCE doors apart.
            let joined: Vec<usize> = map
                .links
                .iter()
                .filter(|link| link.1 == index)
                .map(|link| link.0)
                .collect();
            let earlier: Vec<(usize, usize)> = map
                .links
                .iter()
                .copied()
                .filter(|&(a, b)| a < index && b < index)
                .collect();
            let far_apart = joined.iter().enumerate().any(|(i, &a)| {
                joined[i + 1..]
                    .iter()
                    .any(|&b| distance(&earlier, a, b) >= CONNECTOR_MIN_ROOM_DISTANCE)
            });
            assert!(
                far_apart,
                "seed {seed}: connector {index} joins only rooms that were close ({joined:?})"
            );
        }
    }
    // Measured: 120 of 200 maps (after door layers).
    assert!(
        maps_with_loops >= SEEDS / 2,
        "only {maps_with_loops} of {SEEDS} maps have a loop"
    );
}

/// How many links it takes to get from room `a` to room `b`.
fn distance(links: &[(usize, usize)], a: usize, b: usize) -> usize {
    let mut reached = vec![a];
    let mut steps = 0;
    while !reached.contains(&b) {
        let next: Vec<usize> = links
            .iter()
            .filter_map(|&(x, y)| match () {
                _ if reached.contains(&x) && !reached.contains(&y) => Some(y),
                _ if reached.contains(&y) && !reached.contains(&x) => Some(x),
                _ => None,
            })
            .collect();
        if next.is_empty() {
            return usize::MAX;
        }
        reached.extend(next);
        steps += 1;
    }
    steps
}
