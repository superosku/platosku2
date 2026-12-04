# Editor checklist

Use it after changing the editor (`src/debug_menu/`, the editor's drawing in `render/game.rs`).

## 1. Automated: the world view

```sh
cargo run --example capture -- --editor rooms/                    # every room and version -> target/claude/shots/editor/
cargo run --example capture -- --editor rooms/r_NNN.json --variant 0 --menu 0 --out target/claude/shots/editor_menu
```

Look at the PNGs: tiles, doors (arrows), enemy and item spawn icons, objects below 100 % half
transparent, a variant over its faded base, the object with an open menu highlighted, a yellow
dot on doors with a layer (door layers themselves aren't captured yet; check them by hand). Compare
with a capture of the old code when the change shouldn't alter the look (see "Rendering
refactors" in `CLAUDE.md`).

## 2. By hand: the egui parts (the user, or ask them)

`cargo run`, open the Editor in the Debug window, then check what the change touched:
- **Tool rows:** every icon shows and picks its tool (hover text); Tiles, Enemies, Items, Doors.
- **Painting:** left-drag paints; right-click never paints. Ladder on spikes or a platform (and
  the other way round) makes the combined tile, and dragging on over it keeps it.
- **Autosave:** an edited room is saved (`Autosaved r_NNN` in the log) when opening another
  room, New room, Play, switching to Game or quitting; an unchanged room isn't rewritten.
- **Undo:** Cmd+Z undoes a whole paint stroke, a slider drag or a button (New variant,
  Delete ...) as one step, Cmd+Shift+Z redoes; undo shows the variant the edit was made in;
  opening another room starts over.
- **Right-click menu:** opens at the click on an enemy or item, the object blinks, the Chance
  slider changes the transparency, Delete removes it, a left click elsewhere closes it.
- **Level list:** sorted by name, each row's icons match the room (an enemy only in a variant
  shows too), the enabled checkbox saves only the flag. Filter: a button narrows the list and
  the "N / M rooms" count, another button replaces it, clicking it again shows all; the window
  keeps its size throughout.
- **Flip:** the checkbox shows "↔" in the room's row (after it is saved), undo turns it back,
  and Play on a flippable room is mirrored about every other start (`Flipped` in the log).
- **Variants:** New / Duplicate / Delete, the selector switches the view (one variant over the base), Erase only in a
  variant or door layer; the Doors tool does nothing in one.
- **Variants in Play:** with V1 selected, Play always has V1 on and prints `Variants on: ...`;
  R rolls the other variants again; with Base selected each variant comes and goes.
- **Door layers:** right-clicking a door shows the base faded and "Door ↑" in the selector,
  painting and objects go into the layer, right-clicking the same door again (or selecting
  Base) goes back, another door switches to its layer; a door with a layer has a yellow dot;
  erasing all its tiles removes the dot; undo returns to the layer the edit was made in.
- **Play:** starts just inside one of the doors that are on (the test player's position when none
  is), R restarts with the chances, the doors and the start door rolled again
  (`Doors on: ...` in the log); doors that are on are open doorways with their layer, and
  close while the room has enemies; Edit returns to the same room with unsaved edits intact.
