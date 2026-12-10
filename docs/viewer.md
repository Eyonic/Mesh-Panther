# Looking at G-code and changing it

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

---
[Back to the front page](../README.md)
