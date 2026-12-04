//! Simple text scripts that set up a game and play scripted input.
//!
//! Used by the headless script runner (`cargo run --example run_script`), by
//! tests, and later by the screenshot capture mode.
//!
//! # Format
//!
//! ```text
//! // Comments start with //. Blank lines are ignored.
//! seed 42                          // RNG seed (default 0)
//! map random                       // random map from rooms/ (default)
//! map room rooms/r_008.json    // a single room loaded from a file
//! map room rooms/r_013.json variant 1  // ... with only its first variant on (0: none)
//! map ascii                        // a single room as ASCII art (see Room::from_ascii)
//! #######
//! #S....#
//! #######
//! end
//! player 3 5                       // player start position (default: the start door)
//! carry small_stone                // what the player starts carrying (default: crate; or none)
//! item large_stone 4 5             // an extra item centered at (4, 5) (tiles); repeatable
//!
//! 30 right          // hold exactly these keys for 30 ticks (1 tick = 1/60 s)
//! 1 right jump      // keys: left right up down jump swing
//! 15 right jump     // jump/swing register a press only when they become held
//! 60                // no keys
//! snap after_jump   // a named marker (runner prints state / capture takes a screenshot)
//! ```

use crate::sim::{Key, Sim};
use crate::state::game_state::{Game, MapSetup};
use crate::state::item::ItemType;
use crate::state::map_like::Room;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Hold exactly `keys` for `ticks` ticks.
    Hold { ticks: u32, keys: Vec<Key> },
    /// A named marker between ticks.
    Snap(String),
}

#[derive(Debug, Clone)]
pub enum ScriptMap {
    Random,
    /// A room file and the variant that is on: 0 none, N the Nth.
    RoomFile(String, usize),
    Ascii(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct Script {
    pub seed: u64,
    pub map: ScriptMap,
    pub player_pos: Option<(f32, f32)>,
    /// What the player starts carrying: `None` (unset) the usual crate,
    /// `Some(None)` nothing.
    pub carry: Option<Option<ItemType>>,
    /// Extra items: type and center in tiles.
    pub items: Vec<(ItemType, f32, f32)>,
    pub steps: Vec<Step>,
}

impl Script {
    pub fn parse(text: &str) -> Result<Script, String> {
        let mut script = Script {
            seed: 0,
            map: ScriptMap::Random,
            player_pos: None,
            carry: None,
            items: Vec::new(),
            steps: Vec::new(),
        };

        let mut lines = text.lines().enumerate();
        while let Some((index, raw_line)) = lines.next() {
            let line_no = index + 1;
            let err = |msg: String| format!("line {line_no}: {msg}");

            let line = match raw_line.find("//") {
                Some(i) => &raw_line[..i],
                None => raw_line,
            }
            .trim();
            if line.is_empty() {
                continue;
            }

            let mut words = line.split_whitespace();
            let command = words.next().unwrap();
            let args: Vec<&str> = words.collect();

            match command {
                "seed" => {
                    let [seed] = args[..] else {
                        return Err(err("usage: seed <number>".into()));
                    };
                    script.seed = seed
                        .parse()
                        .map_err(|_| err(format!("bad seed {seed:?}")))?;
                }
                "player" => {
                    let [x, y] = args[..] else {
                        return Err(err("usage: player <x> <y>".into()));
                    };
                    let parse = |v: &str| {
                        v.parse::<f32>()
                            .map_err(|_| err(format!("bad number {v:?}")))
                    };
                    script.player_pos = Some((parse(x)?, parse(y)?));
                }
                "carry" => {
                    let [name] = args[..] else {
                        return Err(err(format!("usage: carry <{ITEM_NAMES}|none>")));
                    };
                    script.carry = Some(match name {
                        "none" => None,
                        _ => Some(
                            parse_item(name)
                                .ok_or_else(|| err(format!("unknown item {name:?}")))?,
                        ),
                    });
                }
                "item" => {
                    let [name, x, y] = args[..] else {
                        return Err(err(format!("usage: item <{ITEM_NAMES}> <x> <y>")));
                    };
                    let item_type =
                        parse_item(name).ok_or_else(|| err(format!("unknown item {name:?}")))?;
                    let parse = |v: &str| {
                        v.parse::<f32>()
                            .map_err(|_| err(format!("bad number {v:?}")))
                    };
                    script.items.push((item_type, parse(x)?, parse(y)?));
                }
                "map" => match args[..] {
                    ["random"] => script.map = ScriptMap::Random,
                    ["room", path] => script.map = ScriptMap::RoomFile(path.to_string(), 0),
                    ["room", path, "variant", n] => {
                        let n = n
                            .parse()
                            .map_err(|_| err(format!("bad variant number {n:?}")))?;
                        script.map = ScriptMap::RoomFile(path.to_string(), n)
                    }
                    ["ascii"] => {
                        // Read raw lines (no comment stripping: '#' and '/' are tiles) until "end".
                        let mut rows = Vec::new();
                        loop {
                            match lines.next() {
                                Some((_, row)) if row.trim() == "end" => break,
                                Some((_, row)) => rows.push(row.to_string()),
                                None => return Err(err("map ascii without a matching end".into())),
                            }
                        }
                        script.map = ScriptMap::Ascii(rows);
                    }
                    _ => {
                        return Err(err(
                            "usage: map random | map room <file> [variant N] | map ascii".into(),
                        ));
                    }
                },
                "snap" => {
                    let [name] = args[..] else {
                        return Err(err("usage: snap <name>".into()));
                    };
                    script.steps.push(Step::Snap(name.to_string()));
                }
                ticks if ticks.chars().all(|c| c.is_ascii_digit()) => {
                    let ticks: u32 = ticks
                        .parse()
                        .map_err(|_| err(format!("bad tick count {ticks:?}")))?;
                    let keys = args
                        .iter()
                        .map(|k| parse_key(k).ok_or_else(|| err(format!("unknown key {k:?}"))))
                        .collect::<Result<Vec<Key>, String>>()?;
                    script.steps.push(Step::Hold { ticks, keys });
                }
                other => return Err(err(format!("unknown command {other:?}"))),
            }
        }

        Ok(script)
    }

    pub fn load(path: &str) -> Result<Script, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        Script::parse(&text).map_err(|e| format!("{path}: {e}"))
    }

    /// Creates the game described by the script's header.
    pub fn build_game(&self) -> Result<Game, String> {
        let map = match &self.map {
            ScriptMap::Random => MapSetup::RandomFromFolder,
            ScriptMap::RoomFile(path, version) => {
                let room = Room::load_json(path).map_err(|e| format!("{path}: {e}"))?;
                if *version > room.variants.len() {
                    return Err(format!("{path} has no variant {version}"));
                }
                let on: Vec<usize> = version.checked_sub(1).into_iter().collect();
                MapSetup::SingleRoom(Box::new(room.resolve(&on)))
            }
            ScriptMap::Ascii(rows) => {
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                MapSetup::SingleRoom(Box::new(Room::from_ascii(0, 0, &rows)))
            }
        };
        let mut builder = Game::builder().seed(self.seed).map(map);
        if let Some((x, y)) = self.player_pos {
            builder = builder.player_pos(x, y);
        }
        builder = match self.carry {
            Some(Some(item_type)) => builder.carried_item(item_type),
            Some(None) => builder.empty_handed(),
            None => builder,
        };
        for &(item_type, x, y) in &self.items {
            builder = builder.item(item_type, x, y);
        }
        Ok(builder.build())
    }

    /// Total number of ticks the script runs.
    pub fn total_ticks(&self) -> u64 {
        self.steps
            .iter()
            .map(|s| match s {
                Step::Hold { ticks, .. } => *ticks as u64,
                Step::Snap(_) => 0,
            })
            .sum()
    }
}

/// The item names scripts use (`carry`, `item`).
const ITEM_NAMES: &str = "crate|small_stone|large_stone|coin";

fn parse_item(word: &str) -> Option<ItemType> {
    Some(match word {
        "crate" => ItemType::Box,
        "small_stone" => ItemType::SmallStone,
        "large_stone" => ItemType::LargeStone,
        "coin" => ItemType::Coin,
        _ => return None,
    })
}

fn parse_key(word: &str) -> Option<Key> {
    Some(match word {
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "jump" => Key::Jump,
        "swing" => Key::Swing,
        _ => return None,
    })
}

const ALL_KEYS: [Key; 6] = [
    Key::Left,
    Key::Right,
    Key::Up,
    Key::Down,
    Key::Jump,
    Key::Swing,
];

impl Sim {
    /// Makes exactly `keys` held: presses newly held keys and releases the rest.
    pub fn set_keys(&mut self, keys: &[Key]) -> &mut Self {
        for key in ALL_KEYS {
            if keys.contains(&key) {
                self.press(key);
            } else {
                self.release(key);
            }
        }
        self
    }

    /// Plays the script's steps. `on_snap` is called at every `snap` marker.
    pub fn run_script(&mut self, script: &Script, mut on_snap: impl FnMut(&Sim, &str)) {
        let mut player = ScriptPlayer::new(script);
        loop {
            match player.advance(self) {
                ScriptEvent::Ticked => {}
                ScriptEvent::Snap(name) => on_snap(self, &name),
                ScriptEvent::Done => break,
            }
        }
    }
}

/// What [`ScriptPlayer::advance`] did.
#[derive(Debug, PartialEq)]
pub enum ScriptEvent {
    /// Simulated one tick.
    Ticked,
    /// Reached a `snap` marker (no tick was simulated).
    Snap(String),
    /// The script is finished.
    Done,
}

/// Plays a script one tick at a time, e.g. so that every tick can be rendered.
pub struct ScriptPlayer {
    steps: Vec<Step>,
    index: usize,
    ticks_done: u32,
}

impl ScriptPlayer {
    pub fn new(script: &Script) -> ScriptPlayer {
        ScriptPlayer {
            steps: script.steps.clone(),
            index: 0,
            ticks_done: 0,
        }
    }

    pub fn advance(&mut self, sim: &mut Sim) -> ScriptEvent {
        loop {
            let Some(step) = self.steps.get(self.index) else {
                return ScriptEvent::Done;
            };
            match step {
                Step::Snap(name) => {
                    self.index += 1;
                    return ScriptEvent::Snap(name.clone());
                }
                Step::Hold { ticks, keys } => {
                    if self.ticks_done >= *ticks {
                        self.index += 1;
                        self.ticks_done = 0;
                        continue;
                    }
                    if self.ticks_done == 0 {
                        sim.set_keys(keys);
                    }
                    sim.run(1);
                    self.ticks_done += 1;
                    return ScriptEvent::Ticked;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_steps_and_ascii_map() {
        let script = Script::parse(
            "// a comment\n\
             seed 7\n\
             player 2 1.5\n\
             map ascii\n\
             #####\n\
             #S..#\n\
             #####\n\
             end\n\
             \n\
             30 right   // walk\n\
             1 right jump\n\
             snap peak\n\
             10\n",
        )
        .unwrap();
        assert_eq!(script.seed, 7);
        assert_eq!(script.player_pos, Some((2.0, 1.5)));
        assert!(
            matches!(&script.map, ScriptMap::Ascii(rows) if rows.len() == 3 && rows[1] == "#S..#")
        );
        assert_eq!(
            script.steps,
            vec![
                Step::Hold {
                    ticks: 30,
                    keys: vec![Key::Right]
                },
                Step::Hold {
                    ticks: 1,
                    keys: vec![Key::Right, Key::Jump]
                },
                Step::Snap("peak".into()),
                Step::Hold {
                    ticks: 10,
                    keys: vec![]
                },
            ]
        );
        assert_eq!(script.total_ticks(), 41);
    }

    #[test]
    fn a_room_file_can_be_played_as_a_variant() {
        let script = Script::parse("map room rooms/x.json variant 2\n").unwrap();
        assert!(matches!(script.map, ScriptMap::RoomFile(ref p, 2) if p == "rooms/x.json"));
        let script = Script::parse("map room rooms/x.json\n").unwrap();
        assert!(matches!(script.map, ScriptMap::RoomFile(_, 0)));
        assert!(Script::parse("map room rooms/x.json variant x\n").is_err());
    }

    #[test]
    fn sets_up_the_carried_item_and_extra_items() {
        let script = Script::parse(
            "map ascii\n#######\n#.....#\n#S....#\n#######\nend\n\
             carry large_stone\n\
             item coin 4 2\n\
             item crate 5 2\n",
        )
        .unwrap();
        assert_eq!(script.carry, Some(Some(ItemType::LargeStone)));
        let game = script.build_game().unwrap();
        let carried = game.player.item().map(|i| i.item_type());
        assert_eq!(carried, Some(ItemType::LargeStone));
        let items: Vec<_> = game
            .items
            .iter()
            .map(|i| {
                (
                    i.item_type(),
                    i.bb().x + i.bb().w / 2.0,
                    i.bb().y + i.bb().h / 2.0,
                )
            })
            .collect();
        assert_eq!(
            items,
            vec![(ItemType::Coin, 4.0, 2.0), (ItemType::Box, 5.0, 2.0)]
        );
    }

    #[test]
    fn carry_none_empties_the_hands_and_the_default_is_a_crate() {
        let room = "map ascii\n#####\n#S..#\n#####\nend\n";
        let game = Script::parse(&format!("{room}carry none\n"))
            .unwrap()
            .build_game()
            .unwrap();
        assert!(game.player.item().is_none());
        let game = Script::parse(room).unwrap().build_game().unwrap();
        assert_eq!(
            game.player.item().map(|i| i.item_type()),
            Some(ItemType::Box)
        );
    }

    #[test]
    fn bad_item_lines_are_errors() {
        for line in [
            "carry rock",
            "carry",
            "item coin 1",
            "item rock 1 2",
            "item coin x 2",
        ] {
            assert!(Script::parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn reports_errors_with_line_numbers() {
        let err = Script::parse("seed 1\n10 rigth\n").unwrap_err();
        assert!(err.contains("line 2") && err.contains("rigth"), "{err}");
        assert!(
            Script::parse("map ascii\n###\n")
                .unwrap_err()
                .contains("end")
        );
        assert!(
            Script::parse("fly 10")
                .unwrap_err()
                .contains("unknown command")
        );
    }

    #[test]
    fn held_jump_registers_one_press() {
        let script = Script::parse(
            "map ascii\n#######\n#.....#\n#.....#\n#S....#\n#######\nend\n\
             30\n20 jump\n60 jump\n",
        )
        .unwrap();
        let mut sim = Sim::new(script.build_game().unwrap());
        sim.run_script(&script, |_, _| {});
        let jumps = sim
            .sounds()
            .iter()
            .filter(|s| **s == crate::sound_handler::Sound::Jump)
            .count();
        assert_eq!(jumps, 1);
    }
}
