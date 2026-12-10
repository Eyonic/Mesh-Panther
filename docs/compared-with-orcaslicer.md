# Compared with OrcaSlicer

A check done on 2026-12-10 against OrcaSlicer's public wiki (its
documentation only; none of its code was read), for one printer with one
nozzle running Klipper. About 95 of its features were found here. This
is what was **not**, most important first. More than one material is
left out on purpose.

| What (OrcaSlicer's name) | State here | Work |
|---|---|---|
| Fan harder on bridges and overhangs | **done** (from `bridge_fan_speed` in the profile) | |
| Pause or filament change at a height | **done** ("Stop at a height") | |
| Supports: gap above and below, pattern where they touch, tree settings | air above ("Come off easier", or the contact distance of the profile), air below ("Air under supports on the part", or `support_material_bottom_contact_distance`) and rings where they touch ("Touch in rings", or `support_material_interface_pattern = concentric`) and of trees the lean, distance, tip and trunk thickness (`support_tree_angle`, `support_tree_branch_distance`, `support_tree_tip_diameter`, `support_tree_branch_diameter`) **done**, from the profile; lean and distance also beside "As trees" | medium |
| Walls of changing width everywhere (Arachne) | **mostly done** ("Even walls where the part is narrow", or Arachne walls in the profile): where the part is too narrow for all its walls, the lines across share the width evenly, with one line more or fewer than asked (a 1.5 mm wall: 4 even lines; 1.9 mm: 5; 2.4 mm: 6), the walls moving over to make room; a wedge changes its number of lines piece by piece. Without the switch: rings of one width and one line as wide as the strip that is left. Not: the smooth hand-over over a length where the number of lines changes (it changes at once), and walls of changing width where nothing is narrow (corners) | small |
| Pull-back details: speed of pushing back, extra on restart, least travel | and lifting only between two heights (`retract_lift_above`, `retract_lift_below`) and pulling back left to the printer (`use_firmware_retraction`: G10/G11) **done** (from the profile); not: on layer change | |
| Seam: gap, inner seams staggered, wipe along the loop, slanted seam only where it helps | gap (`seam_gap` in the profile), a step inward at the end ("Tuck the seam in"), inner seams staggered ("Inner seams not in one line", or `staggered_inner_seams`) and the wipe along the loop while pulling back (`wipe`) **done**; not: the slanted seam only where it helps | small |
| Bridges: thick bridges, density, a second bridge layer over infill, counterbore holes | round thick lines, flow, speed, acceleration, tops over infill laid as bridges, and how close the lines lie (`bridge_density`) **done**; not: counterbore holes | small |
| Overhangs: slow for curled walls, extra walls, every other layer reversed | slowing in steps, slower over an edge that curls, and two walls more where a layer hangs over ("More walls where it hangs over", or `extra_perimeters_on_overhangs` in the profile) and every other layer of a wall that hangs over reversed (`overhang_reverse`) **done** | |
| Ironing: pattern, flow, spacing, inset, speed | flow, spacing and speed **done** (from the profile) | |
| G-code of your own at every layer and at a filament change; scripts afterwards; name of the file | at every layer **done** (`before_layer_gcode`, `layer_gcode` with the layer's number and height) and at a filament change or a stop (`color_change_gcode`, `pause_print_gcode`) **done**; scripts afterwards on purpose not (the printer settings can come out of a G-code file someone else made, and a script in it would then run on this computer); a pattern for the file's name not | small |
| Layer heights set by hand | automatic, or a height of its own between two levels ("Different between two heights") **done**; no curve drawn by hand | medium |
| Modifier bodies, settings per height range, bodies that take away | paint, a few values per part, infill and walls between two heights, and modifier bodies for infill and walls ("A zone made differently…": an STL that lies where the part needs more; `zone=FILE.stl:40:5` on the command line) and bodies that take away ("take away" on a zone; `take-away=FILE.stl`) **done**, with one whole part on the bed | |
| Flow slowing down ahead of a slower line | **done** (with "Slow down and speed up in steps"), where the next line begins where the last one stopped | |
| Pressure advance by acceleration too, with its own tuning print | by flow and by acceleration **done**, the table by flow filled by the tuning print done at more than one wall speed ("Walls at … % of their speed" under Tune the printer), the one by acceleration written by hand (`pressure_advance_by_acceleration` in tuned.ini) | |
| Line width per kind of line (first layer, infill, supports) | general, outer wall, top, infill and supports **done** (`infill_extrusion_width`, `support_material_extrusion_width` in the profile); first layer not | small |
| Cornering per kind of line, travel acceleration | travel acceleration (`travel_acceleration`) and cornering on the outer wall against the rest (`outer_wall_jerk`, `default_jerk`, written as Klipper's square corner velocity) **done**, from the profile or the rows under "Walls and speed" | small |
| Speeds: first-layer infill, number of slow layers, where supports touch | slow layers ("Full speed from layer") and the filling of the first layer (`first_layer_infill_speed`) and where supports touch (`support_material_interface_speed`) **done** | |
| Pattern of top and bottom, flow of the top, overlap of infill and wall | lines from one side, or rings (`top_fill_pattern = concentric`), flow of the top (`top_solid_infill_flow_ratio`) and the overlap (`infill_overlap`) and rings for the underside (`bottom_fill_pattern = concentric`) **done**, all from the profile | small |
| More infill shapes (about 20) | 12 (stars, lines all one way, spiral, cross hatch and lattice added), plus adaptive and the vault | small each |
| Rough skin: kinds of noise, on holes, on all walls | one kind; outside, painted, or in holes too (`fuzzy_skin = all`) **done** | small |
| Brim: inside only, gap to the part, painted ears | width, automatic ears, and the gap **done** (`brim_separation` in the profile) | small |
| Vase: smooth spiral, flow at begin and end | plain spiral | small |
| Fan for where supports touch and for ironing, kick-start | for ironing and where supports touch **done** (`ironing_fan_speed`, `support_material_interface_fan_speed` in the profile); not: kick-start (that is Klipper's own `kick_start_time`) | small |
| Raft: gap and how much wider | gap **done** (`raft_contact_distance` in the profile) | small |
| Bed mesh only under the print | **done**: the start code of the profile can use `first_layer_print_min`, `_max`, `_size` and `adaptive_bed_mesh_min`, `_max` (for `BED_MESH_CALIBRATE MESH_MIN=… MESH_MAX=…`) | |
| Exact Z height, one extra wall every other layer, infill first, direction of the walls, timelapse | infill first ("Infill before the walls", or `infill_first`) and the direction of the walls (`wall_direction = cw`) and one wall more every other layer ("One wall more every other layer", or `alternate_extra_wall`) **done**; and a photo at every layer for a timelapse ("A photo at every layer": Klipper's `TIMELAPSE_TAKE_FRAME`) **done**; exact Z height not | small |
| Arcs (G2/G3), pull-back by the firmware | pull-back by the firmware **done**; arcs not (little gain on Klipper) | small |

## Measured against PrusaSlicer (2026-12-10)

The same 64 models sliced by both, same profile: 60 pass every check of
`check`, 4 have one known flag each. Plastic: 0.5 % more here. Moving
without printing: 3 % more here over all models, but up to 1.9 times as
much on a few (a table, a holder). On those most of it is the move to
where the sparse infill of a layer begins (18 m against 7 m on the
table), and the move to the wall that shows. A first try (inner walls
beginning beside the coming seam) changed next to nothing and was taken
out again. Looked at layer by layer on the table: the walls follow each
other without a move; the extra is two or three moves of about 30 mm a
layer from the end of one piece of sparse infill to the beginning of the
next.

Done about it since: up to seven pieces of filling in a row are laid in
the order, and each the way round, that takes the least moving in all
(before: always the nearest next). On the worst models that took 1 to 18 %
off the moving; the table hardly gained, its pieces simply end far apart. Over
all 64 models the moving went from 3.4 % to 0.8 % more than PrusaSlicer's,
no model got worse, and the same 4 known flags remain.

Nothing of all this, done or not, has been proven on a real print yet.

---
[Back to the front page](../README.md)
