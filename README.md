# Mesh-Panther

**From an idea to a part on the printer, in one program, written in
Rust from the first line to the last.**

Most 3D printing takes three programs: one to draw the part, one to
slice it, one to talk to the printer. Mesh-Panther is all three. Draw a
part with real sizes and formulas, or take a photo of the thing you want
and trace it into a blueprint. Slice it with a slicer that lives inside
the program, look at every single move the nozzle will make, change what
you do not like, and send it to a Klipper printer.

- **A CAD program that speaks plainly.** Steps from top to bottom,
  drawings with sizes you can name, bumps, pockets, rounded edges. No
  jargon in the buttons.
- **A slicer of its own.** Walls, seven infill shapes, tree supports,
  a vault of infill that only holds the roof up, slanted seams, rough
  skin, vase mode, holes that fit, parts cut in two with pin holes to
  glue them, and a brush to paint on the part: stronger here (more
  infill, another infill shape, more walls), the seam here, supports
  here, no supports there, rough skin for grip. No C or C++ underneath:
  every line that decides where the nozzle goes is in this repository.
- **A G-code viewer and editor.** Opens files of any slicer, five
  million moves without stuttering, colours by speed, flow or time, and
  edits you can undo.
- **Tuning prints that remember.** Nine small test prints for
  temperature, flow, pressure advance and more; the value that came out
  best is kept for every print after it.
- **One file.** The G-code carries the design inside it. Open the print
  and the part you drew is there again.

It is a work in progress and honest about it: the built-in slicer is
checked against PrusaSlicer on dozens of models and by its own tests,
and since 13 December 2026 it has printed for real: a knob drawn in
the part designer, sliced by the built-in slicer and sent from the
program to an Ender 5 S1 running Klipper came out as drawn, within a
minute of the predicted time, and a wall bracket followed the same
day (see [the first real print](docs/slicer.md#the-first-real-print)).
Two parts are a start, not a track record.
PrusaSlicer can be used instead with one tick. Linux desktop only.

The program itself is called `gcode-cad` (that is the command you run).

If it saves you a failed print, a coffee is welcome:

<a href="https://www.buymeacoffee.com/Eyonic" target="_blank">
  <img src="https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png" alt="Buy Me A Coffee" height="41" width="174">
</a>

## The CAD

It can start from a photo. Here a photo of a Raspberry Pi 3 B+ is opened
in the editor and "A case for it" is pressed: the program draws the
bottom of a case round the board, with a post under each of its four
holes and an opening in the wall for every plug. The sizes come from the
maker's drawing of the board; the photo lies under the drawing so you can
see that it fits.

![A case drawn round a photo of a Raspberry Pi](docs/img/pi-photo.png)

*Photo of the board: pololu.com.*

The lid that closes it, with slots for air and an opening over the pins:

![The lid of the Raspberry Pi case](docs/img/pi-case.png)


## The slicer

The bottom of that case, sliced by the slicer inside the program: every
line the nozzle will lay, coloured by what it is.

![The bottom of the Raspberry Pi case, sliced](docs/img/pi-case-sliced.png)



## Read more

| | |
|---|---|
| [Looking at G-code and changing it](docs/viewer.md) | The viewer and the editor: layers, colours, moving, speeding up, pausing |
| [From a photo, or a drawing, to a part](docs/photo-to-part.md) | Tracing a photo into a blueprint, and drawing a part like in a drawing program |
| [Designing a part in steps](docs/designer.md) | Named sizes, formulas, extrusions, holes, rounded edges, example parts |
| [The slicer inside the program](docs/slicer.md) | What its own slicer can do, how it is checked, tuning prints |
| [Sending to the printer](docs/printer.md) | Klipper (Moonraker): status, the check before sending, starting and stopping |
| [From the command line](docs/command-line.md) | Opening, slicing, editing and taking pictures without the window |
| [Unusual ways of printing](docs/experimental.md) | Layers that are not flat, strings on purpose, loops that droop: what is known and what can be used |
| [What comes next](docs/next-level.md) | Research into what would make it better, and what of that is done |
| [Compared with OrcaSlicer](docs/compared-with-orcaslicer.md) | What it has that this slicer does not have yet |
| [The plan](docs/design.md) and [the feature list](docs/features.md) | How it is put together and why |

## Example parts

![Ten example parts](docs/img/examples.png)

## Build and install

    ./install.sh          # builds, installs to ~/.local/bin, adds a menu entry

or just `cargo build --release -p gc-app` and run `target/release/gcode-cad`.

Needs a Rust toolchain and, at run time, a Vulkan (or OpenGL) driver. No C
or C++ is compiled in; the binary links only to libc. Talking to the
printer is plain HTTP written on a TCP socket, without a TLS library.

## Quick start

    gcode-cad part.gcode        # look at a print and change it
    gcode-cad new:example       # design a part, starting from the example bracket
    gcode-cad photo.jpg         # trace a photo into a blueprint
    gcode-cad --help

## Layout

| Crate | Job |
|---|---|
| `crates/gc-gcode` | Streaming parser, layers, line types, time and filament estimates |
| `crates/gc-edit` | Edits on the G-code text: transform, speed, flow, temperature, fan, insertions |
| `crates/gc-blueprint` | Photo tracing, the three-drawing blueprint, solid mesh, STL, storage in G-code comments |
| `crates/gc-model` | The part as steps with named sizes and formulas; stored in G-code comments |
| `crates/gc-kernel` | Steps to solid (distance functions on `fidget`), meshed with sharp edges |
| `crates/gc-slice` | The slicer: layers, walls, infill, supports, the G-code and its tuning prints |
| `crates/gc-printer` | Moonraker over plain HTTP: find, status, limits, upload, start, stop; the check before sending |
| `crates/gc-view` | wgpu renderer, camera, colour modes, picking |
| `crates/gc-app` | The window (egui) and command-line modes |

Tests: `cargo test --workspace`. The render test draws on the real GPU and
skips itself on a machine without one. Test G-code is partly synthetic
(`cargo run -p gc-gcode --example gen`) and partly real PrusaSlicer output.
`gcode-cad --screenshot` drives the real window through edits and saves a
picture of it.

## Licence

AGPL-3.0, see [LICENSE](LICENSE). The wall generator
(`crates/gc-slice/src/arachne`) is a Rust translation of the Arachne code
of OrcaSlicer, which has it from PrusaSlicer, which has it from CuraEngine
(Ultimaker); that code is under the AGPL-3.0, and so this program is too.
