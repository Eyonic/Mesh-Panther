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
  here, no supports there. No C or C++ underneath: every line that decides where the
  nozzle goes is in this repository.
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
but it is new and still has to earn its place on a real printer.
PrusaSlicer can be used instead with one tick. Linux desktop only.

The program itself is called `gcode-cad` (that is the command you run).
The plan is in [docs/design.md](docs/design.md) and
[docs/features.md](docs/features.md).

If it saves you a failed print, a coffee is welcome:

<a href="https://www.buymeacoffee.com/Eyonic" target="_blank">
  <img src="https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png" alt="Buy Me A Coffee" height="41" width="174">
</a>

![The editor](docs/img/editor.png)

**Built so far: the G-code viewer, the toolpath editor, photo to part,
the part designer and sending to a Klipper printer.**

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

Designing a part ("New part")

![The design screen](docs/img/design.png)

- The part is a list of steps, done from top to bottom: a block or any
  drawing pulled out (from above, the front or the side), a cut-out, a
  hole (through or to a depth, with a recess or cone for a screw head and
  ready sizes M2 to M8), a profile turned round like on a lathe, a ball,
  hollowing out to a wall thickness.
- A drawing holds rectangles (with corner radius), circles, slots,
  regular polygons and free outlines; figures can be taken away from the
  others. Drag a figure to move it and its ring to size it; it snaps to
  half millimetres.
- Every size is a number or a formula. Sizes can be given names
  (`width = 60`) and used anywhere (`width/2 - 10`); change the name's
  value and the part follows. Renaming a size renames it in every formula.
- Ends of an extrusion can be rounded or chamfered; where a step meets the
  rest of the part the joint can be rounded; a step can be repeated in a
  row or a ring and mirrored.
- Steps can be switched off, reordered, copied and deleted; a step with a
  mistake is marked and left out, the rest still builds. Undo and redo.
- The solid is rebuilt in the background after every change (about a
  tenth of a second for a small part) and shown next to the drawing.
- "Make G-code" slices it with an installed PrusaSlicer and stores the
  design in comment lines of the file, so "Edit design" reopens it. A
  design can also be saved as STL.
- Parts are sliced with PrusaSlicer's standard settings, or exactly like
  your earlier prints: "Use the settings of an earlier print…" (or
  `gcode-cad --printer-profile FILE.gcode`) takes the full settings,
  including start and end G-code, from a file PrusaSlicer made.

The solid is a distance function built on the `fidget` crate, so adding
and cutting never fail the way surface-based CAD kernels can. The price:
there are no faces or edges to click on, rounding is per step (ends of an
extrusion, corner radius in a drawing, the joint between steps) instead of
per edge, and details smaller than about 1/200 of the part can be lost.

Sending to the printer ("Printer")

- Finds Klipper printers (Moonraker) on the home network, or takes an
  address. A pad that serves several printers has one port per printer;
  the one that is ready is picked.
- Shows what the printer is doing: state, file, progress, layer,
  temperatures. Pause, resume, cancel and emergency stop (the last two
  need a second click).
- "Send and print" and "Send only" for the open file. Before anything is
  sent a dialog shows the file, time, filament and temperatures, and a
  check against the printer's own limits: a print that does not fit its
  axes, or heats beyond what it allows, is not started.
- The bed size is taken from the printer.

Icons

- Buttons show an icon; the words are in the hover text. Menus and the
  questions before stopping a print keep their words.
- The icons are SVG line drawings in `assets/icons` (drawn by Codex from
  `assets/icons/SPEC.md`), built into the program and drawn with the
  pure-Rust `resvg` at the screen's own pixel size. After adding one, run
  `assets/icons/table.sh`.
- `docs/img/concept` holds Codex's concept images of the icon-based look.

Also in the blueprint: every drawing shows its two sizes in boxes that can
be changed; holes and details can be any plain shape (box, rounded box,
circle, oval, slot, triangle, hexagon, star), resized, turned a quarter,
copied and pasted (Ctrl+C, Ctrl+V, Ctrl+D), also between drawings.

Also in the designer: any step can be moved and turned, an extrusion's
sides can lean (cones, draft), and "Look inside" cuts the front of the
part away on screen.

Fewer steps

- The blueprint screen is laid out like a drawing program: a strip of
  tool icons beside the drawing (add a hole or bump in eight shapes;
  centre, turn, copy, delete the selected one) and three small windows
  opened from the strip (photo, shape, size and print). What is selected
  gets its own window. The arrow keys move the selection 1 mm (Shift 10,
  Alt 0.1).
- "Make G-code and print" slices and opens the printer's send dialog in
  one go; nothing is sent before the confirmation there.
- The print settings warn when part of the model hangs in the air and
  supports are off.
- An unsaved design is written to a recovery file every few seconds and
  comes back when the program is started after a crash.

Not built yet: its own slicer (G-code from a design or blueprint needs
PrusaSlicer installed, and there is no STL import), the AI assistant,
clicking faces and edges of the solid,
the webcam and the files stored on the printer.

### Selecting on the part

With the pointer, a click on the 3D part selects the bump or pocket it
lands on, or the hole it goes into (or whose wall it lands on), and shows
the drawing it is in. A click on plain material with a bump or pocket
selected puts that one there, as before.

### Pulling a bump higher on the part

A selected bump or pocket shows a yellow knob in its middle on the 3D
part. Drag the knob away from the part to make a bump higher (or a pocket
shallower), into it for the opposite; the height is shown next to it, in
tenths of a millimetre. A bump stays a bump and a pocket a pocket: the knob stops a
pocket while a thin floor is still left (type the depth, or make it a
hole, to go further).

### A ruler on the part

With the Measure tool (M), click two places on the part in the 3D view:
a line is drawn between them with the distance in mm, and how much of it
is across, back and up. A click in a round hole of the top (or on its
rim) means the middle of the hole, so hole-to-hole distances are exact.
Elsewhere a click catches on a corner of the part close to it,
or else on an edge (Alt: exactly where you click); the solid's corners
are true to about a quarter of a millimetre on a part of 100 mm.
Before you click, a ring follows the mouse and shows where the click
would land and on what: "corner", "edge" or "middle of the hole".
A third click starts a new measurement. With "Look inside" on, the inside
can be measured as well.

### Looking inside

"Look inside" in the top bar of the blueprint cuts the front of the part
away on screen (or its left side, or its top: "front", "side", "above"),
with a slider for how far: pockets, walls, holes and
hollow parts are seen from the inside. Only the picture changes; the part,
its STL and its G-code stay whole. Other parts shown with it ("Fits
with") are cut along the same line and left open, and a click lands
on what is seen: the cut face, or the inside behind what is cut away.

### Making one shape of two, and growing a shape

Select a shape, then Shift-click a second one in the same drawing. The
panel shows "Make one shape of the two":

- **Join**: one outline around both.
- **Cut out**: the first shape you picked, without what the second covers.
- **Keep the overlap**: only what is inside both.

The corners of the new shape sit exactly on the old corners and on the
places where the sides crossed. A cut that splits a shape in two leaves both
pieces, each a shape of its own. (The outside outline of the part itself
cannot be combined this way.)

With two shapes selected the panel also has **Line the second up with
the first**: left, middle, right, bottom, level, top. The second shape
you picked moves so that side (or its middle) is in line with the first.

**Several shapes at once.** With the pointer, pull a box around two or
more whole shapes: they are selected together (thick lines). Drag one to
move them all, or use the arrow keys; Delete removes them. The panel
lines them up (left, middle, right, bottom, level, top) and, for three or
more, gives them the same room between them across or up and down (the
outermost two stay). It also turns them together (a quarter turn left or
right, or any angle) and makes them bigger or smaller by a percentage,
about the middle of the group. Shift-click a shape to add it to the selection or
take it out (with two shapes picked, Shift-clicking a third selects all
three). Ctrl+D makes a copy of each; Ctrl+C, Ctrl+X and Ctrl+V copy, cut and
paste them together, also into another drawing. Esc lets go of them.

**Grow it** in the panel of a selected shape makes it wider all round by
the millimetres you type (less than 0: narrower) and rounds its outer
corners by as much: for a lid that fits around something, or a hole with
some play. A circle stays a true circle.

### Keeping shapes together

Select several shapes and press Ctrl+G (or "Keep them together" in the
panel). From then on a click on one of them selects them all and they
move, turn and line up as one. Ctrl+Shift+G lets them go; Alt-click picks
just one of them. It is saved with the part. Copies are on their own.

### Locking a shape

Ctrl+2 (or "Lock" in the right-click menu) locks what is selected: it
shows a small padlock, stays where it is, and the mouse goes past it to
whatever lies under or around it. Ctrl+Alt+2, or "Unlock everything" in
the right-click menu, unlocks all of them. It is saved with the part.

### The right-click menu and the list of keys

Right-click a shape in the drawing: it is selected and a small menu offers
copy, cut, a copy beside it, paste and delete (for several selected
shapes, all of them). Right-clicking a point still removes it.

F1, or the "?" in the top bar, opens a list of every key and mouse move
of the drawing.

### Round numbers

A shape you draw, a shape (or several) you move, a corner you drag and
every corner the pen makes lands on half millimetres (on tenths when
zoomed in far), so sizes and places come out as round numbers. Guides to other shapes still win when one is near. Hold Ctrl to
put it exactly where the mouse is. The ring that rounds a corner, and the
points of a curve of many points (a traced photo), always follow the
mouse freely.

### Zooming in on the drawing

The mouse wheel zooms the flat drawing in on the place under the mouse
(up to 40 times), for small holes and fine work; when zoomed in far
enough the grid shows every millimetre. Drag with the middle button, or
hold the space bar and drag, to move the paper. Ctrl+0 fits it again.

### Lettering

The **T** tool (key T) puts text on a part: click in a drawing where it
should begin, type it, set how high the capitals are, and choose raised
or sunk in. The whole line becomes one shape (the letters and the holes
inside them are joined by cuts of no width), so it moves, turns and
resizes like any other bump or pocket, and its height or depth is set
the same way. It stays text: under More, "Its text" lets you type it
again, keeping its place and letter height. In the drawing it is taken
hold of anywhere in its box; its many points are not shown. It uses a bold font of the computer when there is one, or any font
file found on the computer, chosen under "Font".
Letters under about 5 mm high print poorly.

### Parts that go together

**Fits with…** shows other parts with the one you are drawing, in
orange: a lid on its box, a bolt in its hole. Add a part's file (G-code
made from a drawing here, STL or STEP), then set where it sits (mm to
the right, to the back and up, measured between the lowest, leftmost,
nearest corners), turn it round, or turn it upside down like a lid. The
"Put it" buttons place it for you: on top, underneath, level, even with
the left, right, front or back, in the middle, or with its middle on a
round hole or boss of the top drawing (a bolt in its hole). A button
that is lit keeps the part there: make this part bigger or move the
hole, and the other part follows. Press it again, or type a position,
to let go. **touch faces…** places it by pointing: click a face of the
orange part in the 3D view, then the face of your part it should lie
against, and the part slides until the two touch; do it again with other
faces for the other directions. When the face of your part is slanted,
the other part is also tipped to stand square on it, with the two
clicked places together ("tipped front" and "right" can be typed too). For
each part the window says whether it runs into this one, and by how
many cm³. A part can also **move**: give it a slide (mm to
the right, back and up: a drawer, a sliding lid) or a hinge (which way
its pin lies, a place on the pin, and how far it opens: a lid, a door).
The "Move it" slider shows it anywhere along its way, and **try the
whole way** moves it from home to the end in steps and says where it
first runs into your part, or that it goes clear. When it is stopped
on the way, **let it stop just before** shortens its travel to the last
clear place, so the other part sets its limit. With more than one other part, **Rides on** lets one
be carried by another: when that one slides or swings, this one goes
with it (an arm on an arm, a knob on a drawer). The other parts are only shown: they are not saved as STL and
not printed with it. Where they sit is kept in the file.

### A drawing sheet

**Drawing sheet…** (next to Save as STL) saves an A4 page as an SVG
file: the front drawing, the view from the right and the view from
above, laid out the European way (first angle), with the main sizes, a
numbered table of the round holes and bosses (diameter, place, depth)
and a title strip with the name and scale. It opens in a browser or
Inkscape, to print or to hand to someone. The lines of every view come from the solid
itself: its outline, the edges where two faces meet at an angle, and
where a round face turns out of sight, so slopes, tilted shapes and
threads show as they are. Edges behind other parts of the solid are left
out. Shapes on the far side are dashed, as drawn. From the command line: `--stl OUT.svg`.

## Checking the window without a person

`gcode-cad --screenshot OUT.png FILE --mouse 'X,Y X,Y>X2,Y2 =TEXT'` (a drag
ending in `!` keeps the button down; `^Enter`, `^Backspace`, `^Escape` press a key) plays
mouse clicks, drags and typed text in the real window before the picture
is taken. The events are the same ones a real mouse gives, so buttons,
number boxes and the drawing are exercised the way a person would.

## Build and install

    ./install.sh          # builds, installs to ~/.local/bin, adds a menu entry

or just `cargo build --release -p gc-app` and run `target/release/gcode-cad`.

Needs a Rust toolchain and, at run time, a Vulkan (or OpenGL) driver. No C
or C++ is compiled in; the binary links only to libc. Talking to the
printer is plain HTTP written on a TCP socket, without a TLS library.

## Use

    gcode-cad part.gcode                  # open the window
    gcode-cad --info part.gcode           # estimates in the terminal
    gcode-cad photo.jpg                   # trace a photo into a blueprint
    gcode-cad new:example                 # design a part, starting from the example bracket
    gcode-cad --printer-profile ok.gcode  # slice new parts like this PrusaSlicer file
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
| `crates/gc-model` | The part as steps with named sizes and formulas; stored in G-code comments |
| `crates/gc-kernel` | Steps to solid (distance functions on `fidget`), meshed with sharp edges |
| `crates/gc-printer` | Moonraker over plain HTTP: find, status, limits, upload, start, stop; the check before sending |
| `crates/gc-view` | wgpu renderer, camera, colour modes, picking |
| `crates/gc-app` | The window (egui) and command-line modes |

Tests: `cargo test --workspace`. The render test draws on the real GPU and
skips itself on a machine without one. Test G-code is partly synthetic
(`cargo run -p gc-gcode --example gen`) and partly real PrusaSlicer output.
`gcode-cad --screenshot` drives the real window through edits and saves a
picture of it.

## Example parts

**New part** in the toolbar lists ten example parts made only from the
designer's steps, from a simple bracket to a gear, a honeycomb pen holder
and a fan wheel. Open one and change anything. `gcode-cad new:gear` opens
one directly; `cargo run --release -p gc-kernel --example showcase -- DIR`
builds them all and writes a `.gcode` design and an `.stl` for each.

![Ten example parts](docs/img/examples.png)

## Drawing a part without a photo

**New part → Drawing** starts from a plain block. The strip beside the
drawing works like a drawing program: the pointer, one shape icon with all
shapes behind it, the measure tool (click two things, type the distance),
copies in rows and in a ring, a mirrored copy, extrude (a shape that
sticks out, on one face or both) and hole depth (a hole that goes only
part-way in). **New part → Drawn examples** has eighty-seven parts made this
way; `gcode-cad new:drawing:flange` opens one directly.

![Twenty drawn parts](docs/img/drawn-examples.png)

Twenty more use bumps and pockets on any face: the front or back, the top
or underside, the right or left side.

![Twenty more drawn parts](docs/img/drawn-examples-2.png)

The last twenty are the hard ones: posts standing in a tray, round parts
with a bore and bolt holes, a chimney on a sloping roof.

![Twenty hard drawn parts](docs/img/drawn-examples-3.png)

Twenty more, harder again: round parts with holes across them, frames and
rings, posts standing in pockets, features on all six faces.

![Twenty harder drawn parts](docs/img/drawn-examples-4.png)

The last one, the engine block, uses everything at once: all three
drawings, all six faces, a bore right through, an oil gallery that begins
inside a wall, webs standing in the crankcase, gears, a ring and a boss
with a dish and a stud in it.

![The engine block](docs/img/engine-block.png)

### Finishing the solid

In the Size step, under Finish: round every outer edge of the part, fill
every inside corner with a round, and hollow the part to a wall thickness
(open at the top, or closed). The body is rounded first and its holes,
bumps and pockets are made afterwards, so those stay clean. The face the
part is printed on stays flat.

![Rounded edges, a hollow box, a filled inside corner](docs/img/finish.png)

A bump or pocket can also have slanted sides (the "slant" number next
to its height or depth): a cone, a pyramid, a countersunk screw hole, a
pocket a casting lets go of.

![Countersunk holes and a pyramid](docs/img/slant.png)

The edges can also be cut flat (a chamfer) instead of rounded.

### More for each bump or pocket

Every bump and pocket in the list has an "on" tick (off: it stays in the
drawing but is left out of the part), "earlier" and "later" buttons (where
shapes overlap the later one wins), and a "More" section:

- **Round its edge**: the top edge of a bump or the edge around the floor
  of a pocket. As much as it is high it makes a dome or a bowl.
- **Leaning**: it leans by so many degrees as it leaves the face. A hole
  drilled at an angle, a leaning leg. Copies in a ring each lean their
  own way; mirrored copies lean the other way.
- **A bar along the line**: instead of a filled shape, a round bar that
  follows the outline (a rim, a ring around a tower). In a pocket it is a
  groove. The bar can be square instead of round. It can also be higher
  or flatter than it is thick: a flat band, or a thin wall standing along
  the line (a cookie cutter). And it can have its own cross-section,
  picked from the plain shapes: a triangle for a ridge or knife edge. Or
  draw the cross-section yourself as a shape in the same drawing and pick
  it with "like a shape": the bar takes its outline and size, and that
  shape is switched off.
- **Tilted**: the shape's whole drawing plane is tilted about its middle,
  as if it were drawn on a slanted plane. It keeps its true shape: a
  tilted hole stays round and its floor is square to it (a pen hole
  drilled at a slant, a peg standing at an angle). "Leaning" instead
  shifts the shape sideways as it goes, keeping its floor level.
- **Below the face** and **Stand on the surface**: the button tilts and
  lowers the shape so it stands square on the surface of the part under
  its middle. Draw a circle from above over a sloping roof, press it, and
  the pipe stands square on the slope. The number is how far inside the
  part the shape's plane lies. A hole drawn over a pipe that
  stands this way goes into the pipe's top, along it, with the same
  button.
- **Pen (P)**: click corner after corner in a drawing to make any
  outline. Press and drag instead of clicking to make a curve through
  that place, with handles as in a drawing program. A shape drawn this way (hole, bump or bar) keeps
  its corners and curve handles: select it and they show in blue, to be
  pulled again (until its points are changed another way). Enter instead of
  closing leaves the line open and makes a raised bar along it (a hook, a
  handle, a stroke of writing); its thickness and height are under More,
  and a click on the line selects it. Click the first corner again, or double-click, to close it;
  Backspace takes the last corner back, Esc drops it. The new outline is
  a hole or a bump like any other shape, and its corners can be dragged
  and rounded afterwards.
- **Pen on the part**: with the pen in the hand, clicks on the part in
  the 3D view are corners too, on the face the first click landed on.
  Click the first or the last corner again to close it into a bump that
  stands on that face; Enter leaves it an open bar. The corners show on
  the part and in the drawing as you go.
- **Drag it over the part**: with the pointer, a drag in the 3D view that
  begins on the selected bump or pocket moves it over its face while you
  look at the part. One that stood on the surface stands on it again
  where you let go. A drag that begins anywhere else turns the view.
- **Corners on the part**: the corners of the selected bump or pocket
  show as dots on the part in the 3D view and can be dragged there. (Not
  for circles or for curves with many points; those are reshaped in the
  drawing.)
- **Click a face of the part**: with a bump or pocket selected, a click
  on the part in the 3D view puts that shape where you clicked, in the
  drawing that looks at that face (it switches to it), standing square
  on the surface there. Undo takes it back.
- **Draw on the part**: with a shape tool picked, drag from corner to
  corner on a face of the part in the 3D view. The new shape is made on
  that face (its outline and size show on the part while you drag), as a
  bump standing square on it, and is selected so its
  height or depth can be set. A drag that starts beside the part turns
  the view as usual.
- **Climbs** (for a bar along the line): the bar climbs so many mm every
  time it goes round, for so many turns: a screw thread around a shank, a
  spring, a spiral ramp.
- **open** (for a bar along the line): the bar does not go back to where
  the line began. With **Climbs**, an open bar rises that much from its
  start to its end: a ramp or a rail going up through space.
- **follows the surface**: the shape is measured from the surface of the
  part under it instead of from the flat face. A raised shape is evenly
  high on a dome, an engraving evenly deep in a curved top, and a bar
  along a line runs over the hills of the part.
- **Its height: like a front shape** (for a bar drawn from above): draw
  a shape in the front drawing whose top edge is the line the bar should
  follow in height, and pick it. The bar then runs where it is drawn
  from above and as high as that line, so its path through space is
  given by two drawings. "Placed higher" on the front shape lifts the
  line above the part.
- **Changes into**: a second shape it changes into along its height or
  depth: square to round, wide to narrow, or narrow to wide. A third
  shape can be passed halfway (a belly, a waist). The three are joined
  in one flowing curve.
- **Starts above the face**: a pocket cut into the top of a bump, such as
  the inside of a cup.
- **Turn it**: turn the shape in its drawing by any angle.
- **Placed higher** (front and side drawings): the shape is put that many
  mm higher than it is drawn, above the block: a window in the side of a
  tower.
- **Round the part's edges here**: the shape becomes a marker. Draw it
  around the edges you want rounded, in the drawing where you see them,
  and only those edges of the part are rounded, each marker by its own
  amount.

![Only the top and front edges rounded, by different amounts](docs/img/chosen-edges.png)

Above the list is **Look back**: a slider and a strip with one numbered
button per step, which show the part in 3D as it was after that many steps. A shape added while looking back goes in at
that point in the order. Saving and printing always use the whole part.

![The More section, on a part that uses it](docs/img/more-options.png)

Twenty parts made with these:

![Twenty parts with leaning, changing and swept shapes](docs/img/drawn-examples-5.png)

### Starting from an STL or STEP file

Open an STL or STEP file (File, Open, or as the program's argument) and
it becomes the body of a new part: draw holes, bumps and pockets on it,
round or hollow it, and slice it like any other part. Its outline is shown
in the three drawings to draw on. The saved part remembers where the file
is; it does not copy it. STEP sizes are read as millimetres.

STEP files are read by way of PrusaSlicer when it is installed (the same
program that slices): it turns the file into an STL kept with the
program's own files, which is then opened. Four STEP files from FreeCAD
and OpenCascade open this way, with the size and volume FreeCAD gives.
Without PrusaSlicer the built-in reader is used, which only manages plain
shapes (flat faces, straight cylinders) and refuses a file it would show
wrong. Very small parts (a few mm) come out coarse.

![An STL file opened as a part](docs/img/stl-import.png)

### Resizing and round corners

Select a shape and drag the squares around it to resize it (Shift keeps
its proportions). A round corner is one corner, not a row of points: drag
the small ring inside a corner to make it rounder (Alt: only that corner,
right-click: sharp again), or type the roundness in the panel.

![Corner rings and the resize box](docs/img/corner-handles.png)


## A slicer of its own (new)

Under the print settings, "Use gcode-cad's own slicer" slices inside
gcode-cad, without PrusaSlicer. It is written in Rust for gcode-cad
(`crates/gc-slice`), with OrcaSlicer as the measure of what a slicer
should be able to do; none of OrcaSlicer's code is in it.

What it does:

- walls, each layer's begin at the same corner at the back, slower where
  a wall hangs out over the layer below;
- one line down the middle where the part, or the room between two
  walls, is too thin for a wall on each side: as wide as the part is
  there, also when it forks, runs round or changes in width;
- a closed ring inside the walls where the outside slopes, so the skin
  of the part is nowhere thin
- crossing infill (squares, triangles) joined along the walls, small
  closed patches filled with rings
- bodies in one file that run through each other printed as one solid
- supports only where a bridge cannot carry: a span up to 60 mm from
  side to side is laid as a bridge with nothing under it
- the seam, the height of the skirt and the infill shape taken from the
  printer profile
- a part bigger than the bed or taller than the printer is refused,
  with the sizes in the message
- finer layers where the outside slopes or curves, if you tick
  "Finer layers on slopes"
- closed layers on top and below, and the top smoothed once more on
  request (ironing);
- small layers printed slower, so they have time to cool;
- infill as lines, squares, triangles, gyroid waves, cubes (standing on
  a corner: strong every way, also upward) or a honeycomb (six-sided
  cells with walls two lines thick);
- "Less infill deep inside": all of the infill only in the few mm under
  a top, half of it under that and a quarter deeper down, each line
  that stays right over one below; a quarter less plastic and time on a
  tall part;
- "Adaptive" infill density: all of the infill near every surface (along
  the walls, under a top, above a floor) and a quarter of it deep
  inside; on a solid block a quarter less plastic;
- from one line of infill to the next inside the part the plastic is
  not pulled back: nothing shows there;
- "Slanted seam": the outer wall of a layer begins low and thin, rises
  to its height over 12 mm and ends thinning out over its own
  beginning, so the seam is a long overlap and no bump;
- a wall that hangs out over the layer below goes slower the further it
  hangs: in three steps, down to well under the speed of a bridge;
- "Rough skin": the outside wall wobbles in and out a little, which
  hides layer lines and gives grip; holes and the first layer stay
  smooth;
- from your profile too: the nozzle wipes back over the line while the
  plastic is pulled back, the fan (how hard, from which layer), a
  hotter or colder first layer, and how much plastic a bridge gets;
- "Copies": so many of the part side by side in one print, as square a
  block as fits the bed (it says how many fit when it is too many);
- "Holes wider by": every hole and opening inside the part that much
  wider all round, so a screw or a shaft fits; the outside stays;
- the underside on the bed is filled from one side to the other like
  the top, and the outer wall goes first when your profile says so;
- "Vase": after the closed bottom one single wall that climbs round and
  round without stopping, so there is no seam;
- "Travel inside the part": where going straight to the next line would
  leave the part and come back in, the nozzle goes along the inside of
  the wall;
- infill as rings that follow the walls;
- from your profile too: how fast the printer speeds up (M204, gentler
  on bridges), lifting the nozzle on a hop, supports only from the bed;
- the part bigger or smaller, turned on the bed, mirrored, or lying on
  another side, without changing the design;
- with more than one copy on the bed each is named in the file, so
  Klipper can leave out one that came loose while the others go on
  (`[exclude_object]` in the printer's settings);
- the fill running two, three or four ways, layer after layer;
- the seam at the back, the front, the left or the right of the part,
  at the nearest corner, or scattered;
- "Another part on the bed": other STL files printed beside the part
  in the same print, laid out in rows, each named for Klipper;
- "Lying on": any side of the part's box, or one of its own flat
  sides, the biggest first, wherever that faces;
- supports only where they can stand on the bed, under what lies
  flatter than an angle you set, and bridges left free up to a length;
- walls, closed layers on top and underneath, a brim and the overall
  speed set for one part, or left as your printer settings say;
- "One part after the other": each part from the bed to its top before
  the next, laid far enough apart for the print head (you give its
  size), the lowest first;
- "Make it Quick, Everyday, Good-looking or Strong": one click sets
  the handful of settings that go with it;
- "Cut at height": only the piece under or over a level cut is printed,
  for a part too tall for the printer; with "Holes for pins" both
  pieces get holes at the same places in the cut, for bits of filament
  that line them up;
- infill "Only what holds the top up": a vault leaning in to the walls
  under every top, hollow below it (lightning infill);
- "One wall on top": no rings of inner walls in the top that shows;
- "Round holes with flat sides, true to size" (polyholes);
- "Pads under sharp corners" (mouse ears), and "Outer wall between the
  inner ones" (inner, outer, inner);
- from your profile too: a seam somewhere else on every layer, the
  outline a little bigger or smaller, the way the infill runs, roofs and
  floors by thickness, a skirt as high as the part against draught, and
  how fast each kind of line speeds up;
- the same part gives the very same file every time;
- how long the print takes is worked out with the speeding up and
  slowing down of your profile counted (within a few percent of what
  PrusaSlicer says for the same part);
- the top that shows is filled from one side to the other, never from
  two sides at once, so it shines evenly without ridges, and at the
  speed for tops in your profile;
- a small picture of the part in the file, which the screen of the
  printer shows beside its name, and at every layer how far the print
  is and how many minutes are left (M73);
- never more plastic a second than your profile says the hot end melts:
  lines that would ask more are printed slower;
- the first layer a little smaller all round if your profile asks for it
  (against the "elephant foot" of a squashed first layer);
- bridges: slow round lines from side to side over open air;
- supports under what hangs in the air or slopes flatter than the angle
  in your printer profile: a little wider than what they carry so they
  stand firm, close layers where they meet the part and on the bed, a
  layer of air above them; what a bridge can carry gets none;
- "Lay it on its best side": the part is turned onto the side where the
  least hangs in the air and the most lies on the bed, when that is
  clearly better than how it lies;
- supports as trees on request: a thin plate under what hangs, on
  trunks that lean together as they go down, grow thicker and keep off
  the part; about half the plastic of a block under everything;
- a raft on request: throwaway layers under the part, a little wider,
  with a tenth of a mm of air so the part comes off;
- a skirt (with more loops around a small part, until the plastic
  flows) or a brim; retraction on longer hops;
- speeds and line width from your printer profile, and its start and end
  G-code with the `{sums}` and `{if}`s filled in (a plain one when there
  is no profile, or when it cannot be read: the file then says so in its
  first line).

Tuning prints: in the Printer window, under "Tune the printer", or
`gcode-cad --tune WHAT FROM TO OUT.gcode`. A small print on which one
setting changes step by step, with a groove where each step begins:

- `temperature`: two towers with a bridge in every step;
- `pressure`: a square tower for Klipper's pressure advance;
- `pull-back`: two towers the nozzle hops between;
- `flow`: flat tiles side by side, each with its own share of plastic,
  counted from the one with the lip;
- `max-flow`: a long thin tower printed faster at every step, to find
  how much plastic a second the hot end melts;
- `corners`: a square tower with fast walls, Klipper's speed through
  sharp corners changing; `shaper`: the same for the frequency of its
  input shaper; `speed`: the walls faster at every step, to find the
  speeds without fine stripes;
- `fit` (no values): a strip with six holes from 6.0 to 6.5 mm and a
  6.0 mm peg, to find how much wider holes must be made.

The file lists the value of every step, and the screen of the printer
shows it while printing. "Keep it for new prints" (or `gcode-cad --tuned
WHAT VALUE`) writes the value that came out best into your printer
settings on this computer, so every part sliced from now on uses it.
Nothing is sent to the printer until you send it yourself.

What it does not do yet: more than one material. It has not
been proven on a real print yet, so PrusaSlicer stays the standard.

From a terminal, with your printer profile: `gcode-cad --slice part.stl
part.gcode [quick|good-looking|strong] [20%] [supports|trees] [supports-from-bed] [supports-under30] [raft] [best-side] [smooth] [fine] [lines|squares|triangles|gyroid|cubes|honeycomb|rings] [vase] [ears] [polyholes] [one-top-wall] [tidy-corners] [exact-outside] [gentle-flow] [seam-back|seam-front|seam-left|seam-right|seam-nearest|seam-scattered] [sandwich] [inside-travel] [light-inside|adaptive|roof-only] [slanted-seam] [rough] [three-ways|four-ways] [x3] [holes+0.1] [size150] [turn90] [mirror] [below20|above20] [pins] [also=OTHER.stl] [one-by-one] [walls3] [top5] [bottom4] [brim5] [speed80] [on-front|on-back|on-left|on-right|upside-down|on-flat1]`.

Two tools to judge what it makes, both in `crates/gc-slice/examples`:

- `cargo run --release -p gc-slice --example compare A.gcode B.gcode`
  lays two sliced files of the same part side by side (PrusaSlicer's and
  its own, say): per kind of line how far is printed and how much plastic
  goes in, the travel, the retractions, the layers that differ most.
- `cargo run --release -p gc-slice --example check FILE.gcode 220 220 280`
  tests whether a file is safe and sane to send: homed and hot before any
  plastic, every move on the bed, no blobs, sensible speeds and flow,
  everything switched off at the end.

Try it from a terminal: `cargo run --release -p gc-slice --example slice
part.stl part.gcode [infill%] [supports|-] [lines|grid|triangles|gyroid]`.
