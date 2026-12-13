# The slicer inside the program

Under the print settings, "Use gcode-cad's own slicer" slices inside
gcode-cad, without PrusaSlicer. It is written in Rust for gcode-cad
(`crates/gc-slice`), with OrcaSlicer as the measure of what a slicer
should be able to do. A few parts of it are OrcaSlicer's code translated
to Rust (the Arachne walls and some infill shapes; each file says so),
which is why the program is under the same licence, the AGPL-3.0.

At first only a few plain choices are in view: **Make it Quick, Everyday,
Good-looking or Strong**. "All settings" opens the rest in groups, with a
box to find a setting by a word (the trade's words too: scarf, ironing,
brim): the groups with a hit open, the names that hold the word get a
line under them and the first one is scrolled into view, also when it
lay far down the list. The longest
group, "How it looks", is in six parts with a heading each (the seam,
the walls, top and underside, layers, moving and speed, special). There
is a row that shows what is switched on, and warnings come with a button
that does what helps. The wide buttons at the bottom say in words what
they do.

**Painting on the part.** With the brush ("Paint on the part") you drag
over the part in the 3D view. Six kinds of paint: stronger (more infill,
another infill shape or more walls only there), the seam here, no
supports, supports here, rough skin, and a pad on the bed (a thin round
pad as big as the brush, where you paint a corner that stands on the
bed: it keeps the corner from curling up). The paint is kept in the file.

**Pressure advance that follows the flow** (Klipper). In `tuned.ini`
beside the printer settings, a line like
`pressure_advance_by_flow = 2:0.045, 8:0.036, 14:0.030` says: at 2 mm³ of
plastic a second this value, at 8 that one. Every line is then printed
with the value that suits it, a bridge with half.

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
- more infill shapes: rings, stars, lines all one way, a spiral, cross
  hatch, a lattice, a maze (one line winding through the room, the same
  in every layer), a star spiral, and two more kinds of waves that turn
  as they rise ("Diamond waves" and "Twisted waves"); "Pyramids"
  (pairs of lines that meet and part as they rise), "Cells every way"
  (closed cells stacked without a gap), "Leaning lines" and "Leaning by
  the walls" (lines that step aside as they rise, one layer left and the
  next right). Hover over a shape in the list to read what it is good
  for;
- "Less infill deep inside": all of the infill only in the few mm under
  a top, half of it under that and a quarter deeper down, each line
  that stays right over one below; a quarter less plastic and time on a
  tall part;
- "Adaptive" infill density: all of the infill near every surface (along
  the walls, under a top, above a floor) and a quarter of it deep
  inside; on a solid block a quarter less plastic;
- from one line of infill to the next inside the part the plastic is
  not pulled back: nothing shows there;
- fewer stops in the infill: loose ends are joined along the wall (as
  far as `infill_anchor_max` of your profile says, 12 mm without one),
  and the infill of a layer begins right beside where the last wall
  ended, led in along the wall, so the plastic need not be pulled back
  in between;
- behind a sloping wall closed lines are laid, as the walls of one
  layer do not lie right on those of the next; a small patch of them
  that has part right over and under it is left out (it holds nothing
  up, and the nozzle went round for each one in every layer). "Nothing
  extra behind sloping walls" (`lean-slopes`) leaves all of them out
  where the walls alone make the skin as thick as a top;
- the walls round each hole are printed together (inner ones, then the
  one that shows) before the nozzle goes on to the next hole, and the
  outside of the part comes last: the nozzle passes every hole once
  instead of twice;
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
- "Different between two heights": a slice of the part gets its own
  infill and walls;
- supports that "Come off easier": two layers of air above them;
- from your profile too: G-code of your own at every layer, how the
  top is smoothed (flow, spacing, speed), a small gap at the seam, the
  shortest hop that pulls back, how fast the plastic is pushed back,
  and the fan harder on bridges;
- "Stop at a height": the print stops before the first layer above a
  height, for another colour of filament from there on (M600) or just
  to wait while you lay a nut or a magnet in the part (PAUSE); the
  printer must know these commands;
- "Make it Quick, Everyday, Good-looking or Strong": one click sets
  the handful of settings that go with it;
- "Cut at height": only the piece under or over a level cut is printed,
  for a part too tall for the printer; with "Holes for pins" both
  pieces get holes at the same places in the cut, for bits of filament
  that line them up;
- infill "Only what holds the top up": a vault leaning in to the walls
  under every top, hollow below it (lightning infill);
- "One wall on top": no rings of inner walls in the top that shows;
- "Sunk holes": where a narrow hole stands on a wide one (a screw head's
  hole, head side down), either the first layer over the wide hole is
  laid right across it as a skin to poke through (`hole-skin`), or it
  leaves a slot and the next layer a square, each laid as bridges, so
  the hole stays open (`hole-bridges`);
- "Layer heights by hand": a small graph from the bed to the top of the
  part, with up to six points you drag or type: thin layers where the
  part must look good, thick ones where it does not show, changing
  evenly in between (`curve@0:0.2,10:0.1,20:0.28`);
- "Curves as arcs": round stretches are written as one arc (G2/G3)
  instead of many short lines, for a smaller file. Only for a printer
  that knows arcs: with Klipper, `[gcode_arcs]` must be in printer.cfg
  (`arcs` on the command line);
- "Exactly as tall as drawn": the last few layers are each made a little
  thinner or thicker, so a part of 10.1 mm comes out 10.1 mm tall and not
  10.0 or 10.2 (`exact-height` on the command line);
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

Three things it does without being asked, each learned from a real
print:

- **Small holes a little wider.** Round holes up to 5 mm across are
  widened, the smallest the most (0.1 mm all round up to 3 mm, fading to
  nothing at 5 mm): a 2 mm hole nearly closed in the print test. The
  0.1 mm is a first guess, not a measured value; once the `fit` tuning
  print has given your printer's own value, that one widens every hole
  instead. `exact-holes` (or the box under "All settings") switches it
  off.
- **A skin under holes in a roof.** A hole that begins in a roof laid
  over nothing would leave the bridge lines around it ending in the
  air. It is closed for its first two layers, so the roof is bridged
  whole; push a screw or a drill through the skin afterwards. Openings
  larger than about 120 mm² are left alone. `open-roof-holes` switches
  it off. Checked in sliced files only, not yet in plastic.
- **A word when the part lies the wrong way up.** From the terminal,
  `--slice` now says how much hangs in the air and that another side
  down would be better (the window already offered "Lay it on its best
  side"). The file is still made as asked.

What it does not do yet: more than one material. It has printed real
parts since 13 December 2026 (see [the first real print](#the-first-real-print)):
plain parts, bridges, leaning faces, thin walls and holes came out
well on one printer. Supports that come off, tree supports, the raft
and the tuning prints have not been shown in plastic yet. It is the
standard choice since 13 December 2026; PrusaSlicer, when installed, is
one untick away for a part that needs what is not proven yet.

From a terminal, with your printer profile: `gcode-cad --slice part.stl
part.gcode [quick|good-looking|strong] [20%] [supports|trees] [supports-from-bed] [supports-under30] [raft] [best-side] [smooth] [fine] [lines|squares|triangles|gyroid|cubes|honeycomb|rings|stars|aligned|spiral|cross-hatch|lattice|maze|star-spiral|diamond|twisted|pyramids|cells|leaning|leaning-skin] [lean-slopes] [vase] [ears] [polyholes] [exact-holes] [open-roof-holes] [one-top-wall] [tidy-corners] [exact-outside] [gentle-flow] [thick-infill] [change@MM|pause@MM] [seam-back|seam-front|seam-left|seam-right|seam-nearest|seam-scattered] [sandwich] [inside-travel] [light-inside|adaptive|roof-only] [slanted-seam] [rough] [three-ways|four-ways] [x3] [holes+0.1] [size150] [turn90] [mirror] [below20|above20] [pins] [also=OTHER.stl] [one-by-one] [walls3] [top5] [bottom4] [brim5] [speed80] [on-front|on-back|on-left|on-right|upside-down|on-flat1]`.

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

## A zone made differently

"A zone made differently…" in the settings of its own slicer takes an STL
file of a solid. Where that solid runs through the part, the infill (and,
if you set it, the number of walls) is as you set for the zone; the solid
itself is not printed. It lies where its file says, measured like the
part's own file, and goes along when the part is turned, mirrored or made
bigger. It works with one whole part on the bed (no copies, other parts
or a cut). On the command line: `zone=FILE.stl:40` or `zone=FILE.stl:40:5`.

With "take away" ticked the solid is taken out of the part instead: a
hole in its shape, without changing the drawing (`take-away=FILE.stl`).

---
[Back to the front page](../README.md)

## Even walls where the part is narrow

Switch: "Even walls where the part is narrow" under "How it looks" (on by
itself when the printer settings ask for Arachne walls; `even-walls` on
the command line).

Where a part is too narrow for all the walls asked for, full walls leave
a strip in the middle that is too thin or too fat for a good line. With
the switch on the walls are made by Arachne, the wall generator of
CuraEngine, PrusaSlicer and OrcaSlicer, translated to Rust from
OrcaSlicer's code (`crates/gc-slice/src/arachne`):

- the lines across a narrow part share its width, so the part is filled
  exactly, with as many lines as fit well (a 1.0 mm wall: 2 lines; 1.5
  mm: 4; 1.9 mm: 5, the middle one thinner; 2.4 mm: 6);
- the wall that shows keeps its own width where it can, and the outside
  of the part stays where it is;
- where the number of lines changes (a part that narrows, a wedge), it
  changes over a short length, not at once;
- a part thinner than two lines is one line as wide as the part, and a
  part thinner than a quarter of the nozzle gets none.

![a wedge from 3.2 to 0.6 mm, seen from above, sideways stretched](img/even-walls.png)

Checked against PrusaSlicer's Arachne with the same settings: on walls
of 1.0 to 2.9 mm the lines lie in the same places and are as wide, to a
hundredth of a millimetre, and on the wedge the number of lines changes
at the same places. The settings are the usual ones for the nozzle
(thinnest line 85 % of it, change-over as long as the nozzle is wide).
The diagram the skeleton is made from is looked over for known faults
and made again with the outline turned a little when one is found, as
OrcaSlicer does. Where the skeleton still cannot be made, or gives far
more line than the outline can hold, that island gets the plain walls.
Not tried on a printer yet.

## The first real print

On 13 December 2026 the slicer made its first part on a real printer:
the example knob from the part designer (34 mm across, 22 mm tall,
110 layers), sliced here with the owner's printer profile and sent by
the program itself to an Ender 5 S1 driven by Klipper on a Creality
Sonic Pad.

| | predicted by the program | measured by the printer |
|---|---|---|
| print time | 53 min 15 s | 54 min 0 s |
| filament | 2.52 m | 2.51 m |

What came out: the right size (34 mm by tape measure), clean flutes,
top ring, shaft hole and nut pocket. What was not right: the first
layer lay in separate lines. The first layer in the file has the same
line width, spacing and amount of plastic as PrusaSlicer's for the
same part, and the cause was on the printer: its stored bed mesh was
out of date (up to 0.26 mm off) and the nozzle stood about 0.2 mm too
high. A fresh mesh and one-layer test squares at stepped nozzle
heights, all sliced here, were used to find that.

The same day, with the fresh bed mesh and the nozzle 0.27 mm closer
saved on the printer, a second part followed: the example wall bracket
(60 x 40 x 36 mm, a flat base, an upright wall, two screw holes and a
hanging slot whose top is printed across open air, no supports).

| | predicted by the program | measured by the printer |
|---|---|---|
| print time | 1 h 34 min 1 s | 1 h 33 min 49 s |
| filament | 4.81 m | 4.81 m |

It came out clean: a closed first layer, a straight wall, round holes
and a slot without sagging. The owner's verdict: "it looks perfect".

A third part, also that day, was drawn for the purpose: the example
"print test", an 80 x 50 mm plate carrying two bridges (20 and 36 mm),
faces leaning 45 and 55 degrees, a shelf on supports, walls of 0.45,
0.8 and 1.2 mm, pins of 2 and 3 mm, holes of 2, 3 and 4 mm with a
1 mm slot, and two posts 39 mm apart to show stringing.

| | predicted by the program | measured by the printer |
|---|---|---|
| print time | 1 h 44 min 33 s | 1 h 45 min 27 s |
| filament | 5.22 m | 5.21 m |

What came out well: both bridges held (a strand or two sagging under
the longer one), both leaning faces, all three walls, the pins, the
posts without strings, the larger holes and the slot. The 2 mm hole
came out very small.

What failed: the supports would not come off. Two faults in the
slicer, both mended since. The underside over a support is laid as a
bridge, a round strand as thick as the nozzle hole, which hangs lower
than its layer; the gap was not measured from under that strand, so
it lay right on the support. And a profile's 0 for the gap under a
support that stands on the part means "the same as above it", not
"none". The mended gaps are measured in the sliced file; they still
have to be shown in plastic.

Two lessons went back into how the program is used:

- The very first attempt was stopped after a minute and a half. The
  knob had been sliced standing on its narrow collar, with the wide
  body starting in the air. The checker had said so ("an overhang:
  does this part want supports?") and the line was not taken
  seriously. Turned over (`upside-down`), the same part printed
  without supports.
- Three parts on one printer say the basics work. Supports that come
  off, and the tuning prints, still have to show themselves in
  plastic.

