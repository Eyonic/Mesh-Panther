# Designing a part in steps

![The design screen](img/design.png)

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
- **Three steps, left to right at the top: 1 Design, 2 On the bed,
  3 Print.** Design is the shape. On the bed shows the part on your
  printer's bed as it will be printed: which side lies down (or let the
  program pick the best), quarter turns, size, how many of it, and
  other STL files printed along, each of which can be ticked off for
  this print without losing it. What does not fit turns red and says
  why. The print settings live in this step too. Print makes the G-code
  and opens the send dialog, without asking for a file name first: a
  part that has no file yet is kept in `Documents/gcode-cad` under its
  own name, never over a file that is already there. The layer view
  shows the same three steps, so one click goes back to the shape or to
  the bed. A blueprint has the same: open its print settings and the 3D
  view beside them shows the bed with the part as it will be printed.
  Not there yet: dragging a part to a place
  of your choice on the bed (they are laid out in rows by the program),
  and more than one designed part in one file.
- **Shown with it**: put a bought part (a servo, a linear rail and its
  carriage, a 20 x 20 profile, nuts and screws, a 608 bearing) or another
  design made here beside the part, to see whether they fit together.
  Each is placed by numbers or formulas (turned around its own zero
  point, then moved) and drawn grey. Where one is in the way of the part
  or of another, the list says by how many mm³ and where, and it turns
  red. They are never printed, sliced or saved to an STL. The bought
  parts have catalogue sizes: measure your own before trusting a tight
  fit. "It sits inside the part on purpose" silences the warning for a
  pressed-in nut. The example "servo mount" shows it. Not there yet:
  moving them with the mouse, and turning about more than one axis.
- A hole can be sized for a screw from M2 to M8 in three ways: the
  screw slides through, bites into the plastic (cuts its own thread),
  or goes in a brass insert melted in. The insert sizes are the common
  ones; makers differ.
- **The guide.** Every part of the screen comes with a line of
  explanation. The (i) button at the top right hides them all at once
  and brings them back; the same words stay in the hover text.
- The buttons that make the G-code and print stay in sight at the foot
  of the left column, however long the list above them is.
- The solid is rebuilt in the background after every change (about a
  tenth of a second for a small part) and shown next to the drawing.
- "Make G-code" slices it with gcode-cad's own slicer (or with
  PrusaSlicer, when that is installed and chosen) and stores the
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

Not built yet: STL import, the AI assistant,
clicking faces and edges of the solid,
the webcam and the files stored on the printer.

## Example parts

**New part** in the toolbar lists ten example parts made only from the
designer's steps, from a simple bracket to a gear, a honeycomb pen holder
and a fan wheel. Open one and change anything. `gcode-cad new:gear` opens
one directly; `cargo run --release -p gc-kernel --example showcase -- DIR`
builds them all and writes a `.gcode` design and an `.stl` for each.

![Ten example parts](img/examples.png)

---
[Back to the front page](../README.md)
