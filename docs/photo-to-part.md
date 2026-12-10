# From a photo, or a drawing, to a part

![A photo traced into a blueprint](img/blueprint.png)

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

## On the blueprint screen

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

## Drawing a part without a photo

**New part → Drawing** starts from a plain block. The strip beside the
drawing works like a drawing program: the pointer, one shape icon with all
shapes behind it, the measure tool (click two things, type the distance),
copies in rows and in a ring, a mirrored copy, extrude (a shape that
sticks out, on one face or both) and hole depth (a hole that goes only
part-way in). **New part → Drawn examples** has eighty-seven parts made this
way; `gcode-cad new:drawing:flange` opens one directly.

![Twenty drawn parts](img/drawn-examples.png)

Twenty more use bumps and pockets on any face: the front or back, the top
or underside, the right or left side.

![Twenty more drawn parts](img/drawn-examples-2.png)

The last twenty are the hard ones: posts standing in a tray, round parts
with a bore and bolt holes, a chimney on a sloping roof.

![Twenty hard drawn parts](img/drawn-examples-3.png)

Twenty more, harder again: round parts with holes across them, frames and
rings, posts standing in pockets, features on all six faces.

![Twenty harder drawn parts](img/drawn-examples-4.png)

The last one, the engine block, uses everything at once: all three
drawings, all six faces, a bore right through, an oil gallery that begins
inside a wall, webs standing in the crankcase, gears, a ring and a boss
with a dish and a stud in it.

![The engine block](img/engine-block.png)

### Finishing the solid

In the Size step, under Finish: round every outer edge of the part, fill
every inside corner with a round, and hollow the part to a wall thickness
(open at the top, or closed). The body is rounded first and its holes,
bumps and pockets are made afterwards, so those stay clean. The face the
part is printed on stays flat.

![Rounded edges, a hollow box, a filled inside corner](img/finish.png)

A bump or pocket can also have slanted sides (the "slant" number next
to its height or depth): a cone, a pyramid, a countersunk screw hole, a
pocket a casting lets go of.

![Countersunk holes and a pyramid](img/slant.png)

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

![Only the top and front edges rounded, by different amounts](img/chosen-edges.png)

Above the list is **Look back**: a slider and a strip with one numbered
button per step, which show the part in 3D as it was after that many steps. A shape added while looking back goes in at
that point in the order. Saving and printing always use the whole part.

![The More section, on a part that uses it](img/more-options.png)

Twenty parts made with these:

![Twenty parts with leaning, changing and swept shapes](img/drawn-examples-5.png)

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

![An STL file opened as a part](img/stl-import.png)

### Resizing and round corners

Select a shape and drag the squares around it to resize it (Shift keeps
its proportions). A round corner is one corner, not a row of points: drag
the small ring inside a corner to make it rounder (Alt: only that corner,
right-click: sharp again), or type the roundness in the panel.

![Corner rings and the resize box](img/corner-handles.png)

## More than one object in a project

Above the drawing, beside the three views, are the tabs of the objects
in the project. **+** makes a new object with drawings of its own and
goes to it; a click on a tab goes to that object. The one you are drawing
is blue, the others are shown in orange where they lie, so you can see
whether everything fits.

![Two objects in one project](img/objects.png)

- **Move another object**: drag it in the 3D view and it slides over the
  bed; with Shift it goes up and down. "places…" opens the list with exact
  places, turned, upside down, and how much one runs into the other.
- **Name**: double-click the tab of the object you are drawing and type.
- **Copy**: right-click that tab.
- **show all**: shows the other objects with the one you are drawing, or
  only that one.
- **Take one out**: right-click its tab.

Everything stays where it is when you go from one object to another.
All objects are kept in the one file. Making G-code (and saving an STL)
takes all objects together: each as it is drawn, laid beside the others
on the bed. Untick "All objects in one print" for only the one you are
drawing.


---
[Back to the front page](../README.md)

## A case for the thing in the photo

Under the photo step there is "A case for it". Set the real size of the
thing first, then press:

- **Box** and **Its lid**: a plain box with 0.7 mm of room round the
  thing, 2 mm walls and a lid with a lip that drops in.
- **Case** and **Its lid** under "It is a Raspberry Pi 3 B+": the same,
  with a post and a pin under each of the four mounting holes and an
  opening for every plug (power, HDMI, sound, network, USB, memory card),
  and a lid with slots for air and an opening over the row of pins. The
  measurements are the maker's own.

Either button makes one project with two objects, **Bottom** and **Lid**
(their tabs are above the drawing): the lid lies on the bottom, upside
down, so you see the case closed. "Its lid" begins at the lid.

The photo stays under the drawing, moved to where the thing will lie, so
you can see whether the openings are where the plugs are. Everything is an
ordinary drawing afterwards: move an opening, add one, change a wall.

Not yet tried with a real board in a printed case: measure before you
trust it. The place of the memory card slot is the least certain.

From the command line, for a picture or an STL:
`gcode-cad --screenshot out.png photo.jpg --width 87 --flat --case pi --stl case.stl`
(`pi`, `pi-lid`, `box`, `box-lid`).
