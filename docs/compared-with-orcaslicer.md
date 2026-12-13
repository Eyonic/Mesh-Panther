# Compared with OrcaSlicer

A check done on 2026-12-10 against OrcaSlicer's public wiki (its
documentation; since then one part of its code, the Arachne wall
generator, was translated to Rust and is used here, which is why this
program is under the AGPL-3.0 as OrcaSlicer is), for one printer with one
nozzle running Klipper. About 95 of its features were found here. This
is what was **not**, most important first. More than one material is
left out on purpose.

| What (OrcaSlicer's name) | State here | Work |
|---|---|---|
| Fan harder on bridges and overhangs | **done** (from `bridge_fan_speed` in the profile) | |
| Pause or filament change at a height | **done** ("Stop at a height") | |
| Supports: gap above and below, pattern where they touch, tree settings | air above ("Come off easier", or the contact distance of the profile), air below ("Air under supports on the part", or `support_material_bottom_contact_distance`) and rings where they touch ("Touch in rings", or `support_material_interface_pattern = concentric`) and of trees the lean, distance, tip and trunk thickness (`support_tree_angle`, `support_tree_branch_distance`, `support_tree_tip_diameter`, `support_tree_branch_diameter`) **done**, from the profile; lean and distance also beside "As trees" | |
| Walls of changing width everywhere (Arachne) | **done** ("Even walls where the part is narrow", or Arachne walls in the profile): the real Arachne, translated to Rust from OrcaSlicer's code. Lines lie where PrusaSlicer's Arachne puts them, as wide, to 0.01 mm (walls of 1.0 to 2.9 mm and a wedge). Its fine settings come from the profile (`min_bead_width`, `min_feature_size`, `wall_transition_length`, `wall_transition_angle`, `wall_transition_filter_deviation`, `wall_distribution_count`) | |
| Pull-back details: speed of pushing back, extra on restart, least travel | and lifting only between two heights (`retract_lift_above`, `retract_lift_below`) and pulling back left to the printer (`use_firmware_retraction`: G10/G11) and pulling back at every change of layer (`retract_layer_change`) and none between lines of infill in the same room (`only_retract_when_crossing_perimeters`, or OrcaSlicer's `reduce_infill_retraction`) **done** (from the profile) | |
| Seam: gap, inner seams staggered, wipe along the loop, slanted seam only where it helps | gap (`seam_gap` in the profile), a step inward at the end ("Tuck the seam in"), inner seams staggered ("Inner seams not in one line", or `staggered_inner_seams`) and the wipe along the loop while pulling back (`wipe`) **done**, and the slanted seam only where it helps (not where the seam lies in a corner sharper than 155°, `seam_slope_conditional` and `scarf_angle_threshold`) **done** | |
| Bridges: thick bridges, density, a second bridge layer over infill, counterbore holes | round thick lines, flow, speed, acceleration, tops over infill laid as bridges, and how close the lines lie (`bridge_density`) **done**; and counterbore holes: a thin skin across the wide hole under a narrow one, to poke through ("Sunk holes: a skin to poke through", or `counterbore_hole_bridging = sacrificiallayer`) **done**; and the other way, a slot and then a square laid as bridges so the hole stays open ("Bridges, the hole stays open", or `partiallybridge`) **done** | |
| Overhangs: slow for curled walls, extra walls, every other layer reversed | slowing in steps, slower over an edge that curls, and two walls more where a layer hangs over ("More walls where it hangs over", or `extra_perimeters_on_overhangs` in the profile) and every other layer of a wall that hangs over reversed (`overhang_reverse`) **done** | |
| Ironing: pattern, flow, spacing, inset, speed | flow, spacing and speed **done** (from the profile) | |
| G-code of your own at every layer and at a filament change; scripts afterwards; name of the file | at every layer **done** (`before_layer_gcode`, `layer_gcode` with the layer's number and height) and at a filament change or a stop (`color_change_gcode`, `pause_print_gcode`) **done**; scripts afterwards on purpose not (the printer settings can come out of a G-code file someone else made, and a script in it would then run on this computer); a pattern for the file's name on purpose not either (the G-code file is the project here, model and all, and its name is the one you gave it) | |
| Layer heights set by hand | automatic, or a height of its own between two levels ("Different between two heights") **done**; and a curve set by hand ("Layer heights by hand": up to six points of height and layer height in a graph, dragged or typed, changing evenly in between, with the layers it gives drawn under the graph; `curve@0:0.2,10:0.1`) **done**. OrcaSlicer draws its curve on a bar beside the part and colours the part by layer height while you drag; here the part shows its layers once it is sliced | |
| Modifier bodies, settings per height range, bodies that take away | paint, a few values per part, infill and walls between two heights, and modifier bodies for infill and walls ("A zone made differently…": an STL that lies where the part needs more; `zone=FILE.stl:40:5` on the command line) and bodies that take away ("take away" on a zone; `take-away=FILE.stl`) **done**, with one whole part on the bed | |
| Flow slowing down ahead of a slower line | **done** (with "Slow down and speed up in steps"), where the next line begins where the last one stopped | |
| Pressure advance by acceleration too, with its own tuning print | by flow and by acceleration **done**, the table by flow filled by the tuning print done at more than one wall speed ("Walls at … % of their speed" under Tune the printer), the one by acceleration written by hand (`pressure_advance_by_acceleration` in tuned.ini) | |
| Line width per kind of line (first layer, infill, supports) | general, outer wall, top, infill and supports **done** (`infill_extrusion_width`, `support_material_extrusion_width` in the profile) and the first layer (`first_layer_extrusion_width`) **done** | |
| Cornering per kind of line, travel acceleration | travel acceleration (`travel_acceleration`) and cornering on the outer wall against the rest (`outer_wall_jerk`, `default_jerk`, written as Klipper's square corner velocity) **done**, from the profile or the rows under "Walls and speed" | |
| Speeds: first-layer infill, number of slow layers, where supports touch | slow layers ("Full speed from layer") and the filling of the first layer (`first_layer_infill_speed`) and where supports touch (`support_material_interface_speed`) **done** | |
| Pattern of top and bottom, flow of the top, overlap of infill and wall | lines from one side, or rings (`top_fill_pattern = concentric`), flow of the top (`top_solid_infill_flow_ratio`) and the overlap (`infill_overlap`) and rings for the underside (`bottom_fill_pattern = concentric`) **done**, all from the profile | |
| More infill shapes (about 20) | 20 (stars, lines all one way, spiral, cross hatch, lattice, maze (Hilbert curve), star spiral (octagram), the diamond and twisted waves (TPMS-D, TPMS-FK), pyramids (quarter cubic), cells every way (3D honeycomb, without its closed tops), leaning lines (cross zag) and leaning by the walls (locked zag, with one density for both zones) added), plus adaptive and the vault **done**; every shape says in the list what it is good for | |
| Rough skin: kinds of noise, on holes, on all walls | five kinds: loose specks, flowing waves, bumps, ridges and patches (the list beside "Rough skin", or `fuzzy_skin_noise_type` with its scale, octaves and persistence); outside, painted, in holes too (`fuzzy_skin = all`), on all walls (`allwalls`) and on the first layer (`fuzzy_skin_first_layer`) **done** | |
| Brim: inside only, gap to the part, painted ears | width, automatic ears, the gap (`brim_separation`) and inside holes only or too (`brim_type = inner_only`, `outer_and_inner`, `no_brim`) **done**, from the profile; and ears painted by hand (the brush "Pad on the bed": a round pad on the bed as big as the brush, where the paint reaches the bed) **done** | |
| Vase: smooth spiral, flow at begin and end | **done**: the wall slides sideways from one round to the next where it leans (no step where a layer begins), swells from nothing on the first round, and goes round once more at the top with the plastic thinning out, for a level rim; the amounts are fixed | |
| Fan for where supports touch and for ironing, kick-start | for ironing and where supports touch **done** (`ironing_fan_speed`, `support_material_interface_fan_speed` in the profile); on purpose not: kick-start (that is Klipper's own `kick_start_time`, set in printer.cfg) | |
| Raft: gap and how much wider | gap (`raft_contact_distance`) and how much wider (`raft_expansion`) **done**, from the profile | |
| Bed mesh only under the print | **done**: the start code of the profile can use `first_layer_print_min`, `_max`, `_size` and `adaptive_bed_mesh_min`, `_max` (for `BED_MESH_CALIBRATE MESH_MIN=… MESH_MAX=…`) | |
| Exact Z height, one extra wall every other layer, infill first, direction of the walls, timelapse | infill first ("Infill before the walls", or `infill_first`) and the direction of the walls (`wall_direction = cw`) and one wall more every other layer ("One wall more every other layer", or `alternate_extra_wall`) **done**; and a photo at every layer for a timelapse ("A photo at every layer": Klipper's `TIMELAPSE_TAKE_FRAME`) **done**; and the exact height ("Exactly as tall as drawn", or `precise_z_height`: what the height is off from whole layers is spread over the last few) **done** | |
| Arcs (G2/G3), pull-back by the firmware | pull-back by the firmware **done**; arcs **done** ("Curves as arcs", `arcs`, or `arc_fitting = emit_center` / `enable_arc_fitting`: off unless asked for, because Klipper needs `[gcode_arcs]`; a Benchy's file is a third smaller, same plastic and time) | |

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

Looked at again later that day, counting how often the plastic is pulled
back: over all models fewer times than PrusaSlicer (0.89), but on plain
boxy parts up to 2.2 times as often (a bracket, a holder with holes).
Three causes, all three taken away:

- a part with holes had its walls printed in two rounds (all inner
  walls, then all outer ones), so the nozzle went past every hole twice.
  Now the walls round each hole are printed together and the outside
  comes last;
- the infill lay in more loose pieces than PrusaSlicer's. Loose ends are
  now joined along the wall, up to the length the profile gives
  (`infill_anchor_max`);
- the infill began a few mm from where the last wall ended, which cost a
  pull-back in every layer. It is now led in along the wall from right
  beside that place.

On the same 64 models: pull-backs went from 88,077 to 78,136
(PrusaSlicer: 98,613), moving without printing from 98.6 % to 91.5 % of
PrusaSlicer's, plastic from 0.75 % to 0.88 % more than PrusaSlicer (the
joins along the wall). The bracket went from 179 pull-backs to 76
(PrusaSlicer 80), the holder from 528 to 275 (323), the table from 1139
to 585 (995). 60 models pass every check, the same 4 known flags remain.

The numbers on this page come from sliced files, not from plastic. The
slicer has printed real parts since 13 December 2026, on one printer
(see [the first real print](slicer.md#the-first-real-print)): the
basics hold up there. Most of the single features listed here have
still not been tried on a printer one by one.

---
[Back to the front page](../README.md)
