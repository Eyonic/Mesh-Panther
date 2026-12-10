# What would take the slicer to the next level

Research done on 2026-12-10, from the OrcaSlicer wiki, the Arachne paper
(Kuipers et al. 2020), the Klipper documentation, CNC Kitchen's
measurements and forum threads. It describes what each thing does and
why; no code of other slicers was read into this project. Items marked
*unverified* were not confirmed from a source.

The list is in order of how much it should matter for the print or for
the person using the program. **Done** marks what is in the program.

| # | What | Matters | Work | State |
|---|------|---------|------|-------|
| 1 | Less plastic on very short lines of a closed layer (small area flow compensation) | high | small |**done** (a switch, off unless asked) |
| 2 | Closed tops filled from one side to the other (monotonic) | high | small | **done** |
| 3 | Never more plastic a second than the hot end melts, and the flow changing gently (extrusion rate smoothing) | high | medium | **done** along a line, and climbing from the line before when the next one begins where it stopped (not yet slowing down ahead of a slower line) |
| 4 | Print time as Klipper plans the moves | high | medium | **done** (acceleration and corners; not yet read from the printer) |
| 5 | A few plain questions instead of settings, and a list of what was changed | high | medium | **done**: quick choices first, all settings behind one button, a row of what is switched on, a search box |
| 6 | Outer wall not pushed out by the inner one (precise wall); inner, outer, inner order | high | small | **done** |
| 7 | Cooling: slow down the inside first, leave the outer wall alone; fan by layer time | high | small |**done** |
| 8 | Warnings that say the cause and offer the remedy in one click | high | medium | five warnings, each with its button **done** |
| 9 | Walls of changing width in thin places (Arachne), simplified | high | large | thin places only |
| 10 | Pressure advance that follows flow and acceleration (adaptive) | medium | small |by flow **done** (the table is written by hand in tuned.ini: `pressure_advance_by_flow = 2:0.045, 8:0.036`) |
| 11 | Overhang speed blended by how much hangs | medium | small | in steps **done** |
| 12 | Closed skin kept thick enough on slopes; tiny infill islands made solid | medium | medium | **done**: a closed skin counts the layers above and below it, so a slope stays closed; small rooms of infill are filled solid |
| 13 | Infill ends hooked along the wall; thick infill every few layers | medium | small |both **done**: the ends are joined along the wall, thick infill every other layer |
| 14 | Top surfaces following the true shape between layers (Z contouring) | medium | large |**done** (a switch, off unless asked; walls are not lowered yet) |
| 15 | Nozzle lifted along a slope or spiral; height made exact; slanted seam only where it helps | low | small | lift along a slope **done** |

## Notes for building them

**1. Short lines.** A short line of a closed layer gets too much plastic
because the nozzle is still pushing out what the last line left. The
flow is multiplied by a factor that depends on the length of the line:
0.2 mm 0.44, 0.4 mm 0.61, 0.6 mm 0.71, 0.8 mm 0.76, 1.5 mm 0.86, 2 mm
0.89, 3 mm 0.92, 5 mm 0.95, 10 mm and longer 1. In between, a curve
through the points that never overshoots.

**3. Gentle flow.** The limit is how fast the plastic a second may
change, in mm³/s². Where a slow line is followed by a fast one, the fast
one is cut into pieces of 1 to 3 mm whose speed steps up. It only does
something below what acceleration already allows: about 120 mm³/s² for a
0.42 × 0.16 mm line at 2000 mm/s², scaling with acceleration and with
the size of the line. Start at 60 to 80 % of that.

**4. Klipper's planning.** Corner speed from the square corner velocity
(default 5 mm/s): junction deviation = scv² × (√2 − 1) / acceleration;
at a corner of angle θ, with s = sin(θ/2), v² ≤ jd × a × s / (1 − s).
A backward and a forward pass over the moves. Short moves are also held
back by the minimum cruise ratio (default 0.5). Reported error of a
careful estimate: under a minute on a twelve hour print; of a naive one,
20 to 35 %.

**7. Cooling.** The time a layer must take is found by slowing the inner
walls and the infill first; the wall that shows keeps its speed, so it
looks the same all the way up. The fan goes from its lowest to its
highest between two layer times.

**9. Changing widths.** With d the width of the part at a place and w
the usual line: the number of lines is round(d / w), each d / n wide.
The outer walls keep their width; only the lines in the middle take up
the difference. Where the number changes, the change is spread over
about one line width of length. Widths stay between 0.75 w and 1.5 w.
Classic walls stay better where size matters and for the wall that shows.

**10. Adaptive pressure advance.** A handful of measured values
(pressure advance at a flow and an acceleration); in between, by
interpolation. Sent to the printer only where it changes by more than
0.001. For bridges about half.

**14. Z contouring.** The lines of a top that slopes are cut into short
pieces and each point is put at the true height of the shape there, at
most half a layer off; the flow follows the height. Printed slowly.

**Measured elsewhere.** Brick layers (every other wall half a layer
higher): +14 % layer strength in PLA, +10 % in PETG at 0.25 mm layers
and four walls, and it needs about 110 % flow. Arcs and waves over open
air work but are slow and warp. Arc commands (G2/G3) gain nothing on
Klipper.

## What people like and dislike in slicers

Liked: picking a material and a quality and being done; a clean first
screen; built-in tuning prints; a preview that shows speed and flow.

Disliked: hundreds of settings; a "save, discard or transfer?" window
that nobody understands; many nearly identical profiles; a project file
that silently changes your settings; small text.

What follows for this program: a few plain questions; one set of
settings per printer and material; the technical word findable but not
in front; a search box over all settings; warnings with a remedy; tuning
prints in a fixed order that write their result back; ready to slice
within a minute of first starting it.

## Sources

- https://arxiv.org/abs/2004.13497 (Arachne)
- https://github.com/OrcaSlicer/OrcaSlicer/wiki and https://www.orcaslicer.com/wiki/
- https://www.klipper3d.org/Kinematics.html, https://www.klipper3d.org/Config_Reference.html
- https://github.com/Annex-Engineering/klipper_estimator
- https://arxiv.org/abs/1609.03032 (anti-aliased tops)
- https://www.cnckitchen.com/blog/brick-layers-make-3d-prints-stronger
- https://ellis3dp.com/Print-Tuning-Guide/
