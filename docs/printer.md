# Sending to the printer

- Finds Klipper printers (Moonraker) on the home network, or takes an
  address. A pad that serves several printers has one port per printer;
  the one that is ready is picked.
- Shows what the printer is doing: state, file, progress, layer,
  temperatures. Pause, resume, cancel and emergency stop (the last two
  need a second click).
- "Send and print" and "Send only" for the open file. Before anything is
  sent a dialog shows the file, time, filament and temperatures, and a
  check against the printer's own limits: a print that does not fit its
  axes, or heats beyond what it allows, is not started.
- The bed size is taken from the printer.

---
[Back to the front page](../README.md)
