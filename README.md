# gcode-cad

A Rust desktop app for 3D printing: G-code viewer and toolpath editor
today, CAD and printer sending later. The plan is in
[docs/design.md](docs/design.md) and [docs/features.md](docs/features.md).

![The editor](docs/img/editor.png)

**Built so far: the G-code viewer and the toolpath editor.**

Viewer

- Opens any FDM G-code (Klipper, Marlin, RepRapFirmware; PrusaSlicer,
  OrcaSlicer, Bambu Studio, Cura, Simplify3D comments) by file dialog,
  command-line argument, drag and drop or "Open with".
- 3D view with the bed, grid and build volume; rotate, move, zoom at the
  mouse, fit, and a view cube for the standard views.
- Layer slider, move-by-move scrubber and print playback; click a line in
  the 3D view to select it; seam markers.
- Colour by line type, speed, flow, fan, temperature or layer time;
  show/hide each line type, travel and retractions.
- Print time (acceleration and cornering as Klipper plans them), filament
  length, weight and cost, per line type and per layer.
- Large files load on a background thread; a 190 MB / 5.7 million move file
  parses in under a second on a desktop CPU.

Editor (every change can be undone, and the estimates update after each)

- Move, turn and scale the print on the bed, or centre it.
- Speed and flow in percent, nozzle and bed temperature, fan, for the whole
  print or a range of layers.
- Insert a pause, a filament change or your own G-code before a layer; list
  and remove them again.
- Edit the start and end G-code.
- G-code tab: the whole file as coloured text, linked both ways with the 3D
  view; find, go to line, edit, insert and delete lines.
- Save, Save as; asks before throwing away unsaved changes.
- The same edits from the terminal with `--edit`.

Photo to part ("From photo…", or drop a picture on the window)

![A photo traced into a blueprint](docs/img/blueprint.png)

- The object in the photo is found against its background and traced into
  a drawing with as few points as its shape needs.
- The blueprint is three drawings (front, side, top) and three sizes in
  mm. Every point can be dragged, added (click a line) or removed
  (right-click); holes, presets (rectangle, rounded, round), mirroring, and
  a photo per drawing.
- The part is what fits inside all three drawings, or the front drawing
  turned round like on a lathe. It is rebuilt live in the 3D view.
- "Taken from above" lays a flat part down on the bed.
- Save as STL, or make G-code with an installed PrusaSlicer. The G-code
  keeps the blueprint in comment lines, so "Edit blueprint" reopens it.

This is outline tracing, not a neural network: one photo gives one
outline, and the thickness and the other two drawings start as plain
rectangles for you to shape. It works best with a photo taken straight on
against a plain background.

Not built yet: sending to the printer, the CAD kernel, its own slicer (so
no STL import; G-code from a blueprint needs PrusaSlicer installed), the AI assistant, section view, measuring, autosave.

## Build and install

    ./install.sh          # builds, installs to ~/.local/bin, adds a menu entry

or just `cargo build --release -p gc-app` and run `target/release/gcode-cad`.

Needs a Rust toolchain and, at run time, a Vulkan (or OpenGL) driver. No C
or C++ is compiled in; the binary links only to libc.

## Use

    gcode-cad part.gcode                  # open the window
    gcode-cad --info part.gcode           # estimates in the terminal
    gcode-cad photo.jpg                   # trace a photo into a blueprint
    gcode-cad --render out.png part.gcode # picture without a window
    gcode-cad --edit part.gcode -o out.gcode centre=125,105 layers=1-3 speed=60 pause=50
    gcode-cad --help

Mouse: drag rotates, right-drag or shift-drag moves, wheel zooms,
double-click fits, click selects a move. Keys: Ctrl+O open, Ctrl+S save,
Ctrl+Shift+S save as, Ctrl+Z undo, Ctrl+Shift+Z or Ctrl+Y redo, Space
play/pause, F fit, T travel on/off, ↑/↓ layer, ←/→ move (Shift for 25 at a
time), Home/End first/last layer.

## Layout

| Crate | Job |
|---|---|
| `crates/gc-gcode` | Streaming parser, layers, line types, time and filament estimates |
| `crates/gc-edit` | Edits on the G-code text: transform, speed, flow, temperature, fan, insertions |
| `crates/gc-blueprint` | Photo tracing, the three-drawing blueprint, solid mesh, STL, storage in G-code comments |
| `crates/gc-view` | wgpu renderer, camera, colour modes, picking |
| `crates/gc-app` | The window (egui) and command-line modes |

Tests: `cargo test --workspace`. The render test draws on the real GPU and
skips itself on a machine without one. Test G-code is partly synthetic
(`cargo run -p gc-gcode --example gen`) and partly real PrusaSlicer output.
`gcode-cad --screenshot` drives the real window through edits and saves a
picture of it.
