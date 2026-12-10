# From the command line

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

## Checking the window without a person

`gcode-cad --screenshot OUT.png FILE --mouse 'X,Y X,Y>X2,Y2 =TEXT'` (a drag
ending in `!` keeps the button down; `^Enter`, `^Backspace`, `^Escape` press a key) plays
mouse clicks, drags and typed text in the real window before the picture
is taken. The events are the same ones a real mouse gives, so buttons,
number boxes and the drawing are exercised the way a person would.

---
[Back to the front page](../README.md)
