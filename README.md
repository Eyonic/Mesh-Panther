# gcode-cad

A Rust desktop app for 3D printing: G-code viewer today, CAD and printer
sending later. The plan is in [docs/design.md](docs/design.md) and
[docs/features.md](docs/features.md).

**Built so far (roadmap phases 0 and 1): the G-code viewer.**

- Opens any FDM G-code (Klipper, Marlin, RepRapFirmware; PrusaSlicer,
  OrcaSlicer, Bambu Studio, Cura, Simplify3D comments) by file dialog,
  command-line argument, drag and drop or "Open with".
- 3D view with the bed, grid and build volume; rotate, move, zoom, fit and
  standard views.
- Layer slider and move-by-move scrubber; colour by line type, speed, flow,
  fan, temperature or layer time; show/hide each line type, travel and
  retractions.
- Print time (acceleration and cornering as Klipper plans them), filament
  length, weight and cost, per line type and per layer.
- Large files load on a background thread; a 190 MB / 5.7 million move file
  parses in under a second on a desktop CPU.

Not built yet: sending to the printer, toolpath editing, the CAD kernel,
the slicer, the AI assistant, section view, measuring, seam markers.

## Build and install

    ./install.sh          # builds, installs to ~/.local/bin, adds a menu entry

or just `cargo build --release -p gc-app` and run `target/release/gcode-cad`.

Needs a Rust toolchain and, at run time, a Vulkan (or OpenGL) driver. No C
or C++ is compiled in; the binary links only to libc.

## Use

    gcode-cad part.gcode                  # open the window
    gcode-cad --info part.gcode           # estimates in the terminal
    gcode-cad --render out.png part.gcode # picture without a window
    gcode-cad --help

Mouse: drag rotates, right-drag or shift-drag moves, wheel zooms,
double-click fits. Keys: Ctrl+O open, F fit, T travel on/off, ↑/↓ layer,
←/→ move (Shift for 25 at a time), Home/End first/last layer.

## Layout

| Crate | Job |
|---|---|
| `crates/gc-gcode` | Streaming parser, layers, line types, time and filament estimates |
| `crates/gc-view` | wgpu renderer, camera, colour modes |
| `crates/gc-app` | The window (egui) and command-line modes |

Tests: `cargo test --workspace`. The render test draws on the real GPU and
skips itself on a machine without one. Test G-code is synthetic, made by
`cargo run -p gc-gcode --example gen`.
