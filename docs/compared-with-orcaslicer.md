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
| Supports: gap above and below, pattern where they touch, tree settings | one layer of air, fixed; nothing to set | medium |
| Walls of changing width everywhere (Arachne) | one line down the middle in thin places only | large |
| Pull-back details: speed of pushing back, extra on restart, least travel, on layer change, hop only above a height | length, speed, wipe and lift along a slope | small |
| Seam: gap, inner seams staggered, wipe along the loop, slanted seam only where it helps | places, paint and one fixed slanted seam | small to medium |
| Bridges: thick bridges, density, a second bridge layer over infill, counterbore holes | flow, speed and acceleration only | medium |
| Overhangs: slow for curled walls, extra walls, every other layer reversed | slowing in steps only | medium |
| Ironing: pattern, flow, spacing, inset, speed | one switch | small |
| G-code of your own at every layer and at a filament change; scripts afterwards; name of the file | start and end only | small |
| Layer heights set by hand | automatic only | medium |
| Modifier bodies, settings per height range, bodies that take away | paint and a few values per part | medium |
| Flow slowing down ahead of a slower line | climbing only | medium |
| Pressure advance by acceleration too, with its own tuning print | by flow, table written by hand | medium |
| Line width per kind of line (first layer, infill, supports) | general, outer wall, top | small |
| Cornering per kind of line, travel acceleration | not there | small |
| Speeds: first-layer infill, number of slow layers, where supports touch | not there | small |
| Pattern of top and bottom, flow of the top, overlap of infill and wall | lines from one side only | small |
| More infill shapes (about 20) | 7, plus adaptive and the vault | small each |
| Rough skin: kinds of noise, on holes, on all walls | one kind, outside or painted | small |
| Brim: inside only, gap to the part, painted ears | width and automatic ears | small |
| Vase: smooth spiral, flow at begin and end | plain spiral | small |
| Fan for where supports touch and for ironing, kick-start | not there | small |
| Raft: gap and how much wider | fixed | small |
| Bed mesh only under the print | not there (little gain) | small |
| Exact Z height, one extra wall every other layer, infill first, direction of the walls, timelapse | not there | small each |
| Arcs (G2/G3), pull-back by the firmware | not there (little gain on Klipper) | small |

Nothing of all this, done or not, has been proven on a real print yet.

---
[Back to the front page](../README.md)
