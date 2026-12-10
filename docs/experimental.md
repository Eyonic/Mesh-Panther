# Three unusual ways of printing: can this slicer use them?

Research done on 2026-12-11, from papers and from the documentation of
other programs. No code of other slicers was read into this project.
Items marked *unverified* could not be confirmed from a source.

## 1. Layers that are not flat

**What it is.** The nozzle moves up and down while it prints, so a top
that slopes or bulges has no steps in it.

**Who did what.**
- Ahlers (University of Hamburg, 2019): the top shells of a part follow
  its surface, on an ordinary three-axis printer.
  https://tams-www.informatik.uni-hamburg.de/publications/2019/case_ahlers_2019.pdf
- Z contouring ("Z anti-aliasing"): each point of a top line is put at
  the true height of the shape there, at most about one layer away. This
  is the recent progress; OrcaSlicer documents it at
  https://www.orcaslicer.com/wiki/print_settings/quality/quality_settings_z_contouring
- Scripts that wave the infill up and down, or iron a curved top with a
  heated ball (needs an extra tool).
- Slicing along cones or for a printer with a fourth axis: needs other
  hardware, not for an ordinary printer.

**What a slicer must do.**
- Following the surface over several layers (Ahlers): take the top faces
  flatter than a greatest angle, make flat paths, then put every point on
  the surface. Plastic per stretch times cos(arctan(rise / length)). Two
  numbers guard against the head hitting the part: the greatest angle and
  the greatest height. For the whole head about 8 degrees, for the nozzle
  tip alone about 45 degrees up to 7.5 mm (their printer).
- Z contouring: the same within one layer, so nothing can be hit. Only
  surfaces that face up; walls are never raised. Printed slowly, about
  20 mm/s.
- Every stretch becomes a move of the Z axis: on a slope the speed is
  held back to (greatest Z speed) / tan(slope).

**For this slicer.**
1. Z contouring on tops: much gained, moderate work, no risk of hitting
   the part. **Built**: "Sloping tops without steps" (`follow-shape`).
2. Following the surface over several layers: much work, and a blunt
   print head allows only a small angle (to be measured on the real
   head, *unverified* 8 to 15 degrees).
3. Cones, fourth axis, ironing with a ball: not for this printer.

## 2. Strings on purpose

**What it is.** Thin threads, drawn through the air where another slicer
would try to prevent them.

**Who did what.**
- 3D Printed Hair (Carnegie Mellon, 2015): a dab of plastic, then the
  nozzle pulls away fast; length and thickness follow from how much
  plastic and how fast. https://www.figlab.com/research/2015/3d-printed-hair
- The hairy lion and other furry models: the hairs are single lines laid
  as bridges to a wall that is cut off afterwards.
  https://all3dp.com/hairy-lion-3d-printing/
- String art (Santa's sleigh, 2023): drawn in the model itself, printed
  as ordinary bridges.
- Fabric from threads between rows of pillars (2019), and a tulle-like
  cloth by printing with too little plastic on purpose (MIT, 2020).
- No slicer or script from 2024 to 2026 was found that makes supports or
  a texture out of drawn threads.

**What a slicer must do.** A dab to hold on to, a move without pulling
the plastic back and with little or no plastic, a dab at the other end;
fan on. Temperatures and speeds: *unverified*, and they differ by
filament.

**For this slicer.**
1. A painted "fur" patch: single lines laid as bridges from the painted
   face to a wall the slicer adds itself, to be cut off. Ordinary
   bridging, so it comes out the same every time. Moderate work.
2. Loose hairs by a dab and a fast pull: little work, but has to be tuned
   for every filament.
3. Supports out of threads: no sign that it works. Not to build.

## 3. Loops that droop

**What it is.** Plastic pushed out in the air on purpose, so it sags
into loops or curls up into coils.

**Who did what.**
- Drooloops (Mark Peeters, 2014): flowers whose petals are single lines
  printed out into the air and back. Layers of 0.2 mm, fan off for even
  petals. https://www.youmagine.com/designs/drooloop-flowers-customizable
- Viscous thread printing (2023 to 2024): with the nozzle a few mm above
  the part, the thread coils by itself and makes a foam; done on ordinary
  printers with TPU and PLA. https://arxiv.org/abs/2407.06051
  Two numbers steer it: head speed over the speed the plastic leaves the
  nozzle (0.15 gives stiff foam, 0.40 soft), and the height of the
  nozzle. https://arxiv.org/abs/2204.12357 measured: the coils are wider
  the higher the nozzle, about linearly from 2.5 to 15 mm.

**What a slicer must do.** An ordinary flat path, printed with the
nozzle raised 2 to 6 mm and with several times the usual plastic. Which
height and how much has to be found for each filament: a test print with
a grid of the two.

**For this slicer.**
1. "Coiled" fill for a part or a painted patch, with a test print for the
   two numbers. Little work. For looks, or soft filling in TPU.
2. Drooping petals: single lines out over the air and back, fan off.
   Very little work, only for art.
3. Loops of a size known beforehand in PLA without a test print: not
   realistic.

## What may be used

The papers' ideas and formulas may be built. The slicers and scripts
that do these things are under the GPL or AGPL: their documentation was
read, their code was not.
