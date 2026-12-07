# gcode-cad — feature list

Companion to [design.md](design.md). Priority: **M** = must have for v1, **S** = should have soon after, **L** = later.

## 1. Files

| # | Feature | Prio |
|---|---|---|
| 1.1 | Save and open one file type: `.gcode` with the model embedded as comments | M |
| 1.2 | Open any G-code from other slicers (Klipper, Marlin, RepRapFirmware flavours) | M |
| 1.3 | Detect hand-edited toolpaths (checksum mismatch) and ask which side wins | M |
| 1.4 | Autosave, crash recovery, recent files | M |
| 1.5 | Version history inside the file (previous parameter sets) | S |
| 1.6 | Embedded thumbnail so Klipper screens and web UIs show a preview | S |
| 1.7 | Import STL / 3MF / STEP as a non-parametric body | S |
| 1.8 | Parts library (screws, nuts, standard holes, own saved parts) | L |

## 2. 3D viewer

| # | Feature | Prio |
|---|---|---|
| 2.1 | Orbit / pan / zoom, view cube, standard views, fit to part | M |
| 2.2 | Printer bed with grid and build volume shown | M |
| 2.3 | Two modes on the same file: **Model** and **Toolpath** | M |
| 2.4 | Toolpath view: layer slider and move-by-move scrubber | M |
| 2.5 | Colour by line type, speed, flow, fan, temperature, layer time | M |
| 2.6 | Show/hide travel moves, retractions, supports, seams | M |
| 2.7 | Print time, filament length / weight / cost estimates | M |
| 2.8 | Open 200 MB files without freezing | M |
| 2.9 | Section view (cut the part with a plane) | S |
| 2.10 | Measure tool: distance, angle, diameter | S |
| 2.11 | Print simulation (animated nozzle playback) | S |
| 2.12 | Compare two G-code files side by side | L |

## 3. CAD modelling

| # | Feature | Prio |
|---|---|---|
| 3.1 | 2D sketch: line, rectangle, circle, arc, slot, polygon | M |
| 3.2 | Sketch dimensions and basic constraints (horizontal, vertical, coincident, concentric, equal) | M |
| 3.3 | Extrude (add / cut), revolve | M |
| 3.4 | Hole (plain, counterbore, countersink) with standard screw sizes | M |
| 3.5 | Boolean: union, subtract, intersect | M |
| 3.6 | Linear and circular pattern, mirror | M |
| 3.7 | Feature tree: reorder, suppress, rename, edit any step later | M |
| 3.8 | Named parameters and expressions (`width = 2*hole_d + 6`) | M |
| 3.9 | Undo / redo | M |
| 3.10 | Fillet and chamfer | M |
| 3.11 | Shell (hollow out), draft angle | S |
| 3.12 | Text and embossed / engraved labels | S |
| 3.13 | Full constraint solver (tangent, parallel, perpendicular, symmetric) | S |
| 3.14 | Sweep and loft | S |
| 3.15 | Threads that actually print (with tolerance presets) | S |
| 3.16 | Multiple bodies on one bed, arrange / auto-arrange | S |
| 3.165 | Path-first mode: design the nozzle path directly (vases, spirals, textures), no slicing | L |
| 3.17 | Snap-fits, hinges, print-in-place joints as ready-made features | L |
| 3.18 | Assemblies with fit checking | L |

## 4. Slicing

| # | Feature | Prio |
|---|---|---|
| 4.0 | Native Rust slicer, no external engine | M |
| 4.1 | Automatic re-slice in the background after every model change | M |
| 4.2 | Profiles for printer, filament and quality | M |
| 4.3 | Layer height, walls, top/bottom, infill pattern and density | M |
| 4.4 | Supports (auto and off), brim / skirt / raft | M |
| 4.5 | Klipper-flavoured output: `START_PRINT` / `END_PRINT` macros with parameters | M |
| 4.6 | Automatic orientation suggestion (least support, best strength) | S |
| 4.7 | Support painting, seam placement, tree supports | S |
| 4.8 | Per-region settings (stronger infill around holes) | S |
| 4.9 | Variable layer height | S |
| 4.10 | Klipper extras: `EXCLUDE_OBJECT` labels, firmware retraction, arc moves, adaptive bed mesh area | S |
| 4.11 | Multi-material / filament change | L |

## 5. Toolpath editing (works on any G-code)

| # | Feature | Prio |
|---|---|---|
| 5.1 | Move, rotate, scale the print on the bed | M |
| 5.2 | Change temperatures, speeds, fan, flow — whole file or a layer range | M |
| 5.3 | Insert pause, filament change or custom G-code at a layer | M |
| 5.4 | Edit start and end G-code | M |
| 5.5 | Built-in text editor with syntax highlight, linked to the 3D view (click a line ↔ see the move) | M |
| 5.6 | Cut the print at a height / resume a failed print from layer N | S |
| 5.7 | Duplicate the print into a grid on the bed | S |
| 5.8 | Convert between firmware flavours | L |

## 6. Printer (Klipper / Moonraker)

| # | Feature | Prio |
|---|---|---|
| 6.1 | Connect by address, optional API key; auto-discover on the network | M |
| 6.2 | **Send to printer**: upload and start in one click, or upload only | M |
| 6.3 | Live status: temperatures, progress, layer, time left | M |
| 6.4 | Pause, resume, cancel, emergency stop | M |
| 6.5 | Read bed size, limits and macros from the printer | M |
| 6.6 | Pre-send safety check: inside the bed, temperatures within limits, right filament | M |
| 6.7 | Confirm dialog with preview before every send | M |
| 6.8 | Webcam view | S |
| 6.9 | Live nozzle position shown on the toolpath | S |
| 6.10 | Browse, re-open and delete files stored on the printer | S |
| 6.11 | Print queue and print history with outcomes | S |
| 6.12 | Notification when the print finishes or fails | S |
| 6.13 | Show the bed mesh; manual jog, home, preheat, console | S |
| 6.14 | Several printers | L |
| 6.15 | Other firmware: OctoPrint, PrusaLink, Bambu | L |

## 7. AI assistant

| # | Feature | Prio |
|---|---|---|
| 7.05 | Runs on the installed Codex CLI, no API key; assistant panel disabled when Codex is missing | M |
| 7.1 | Upload a photo, sketch or screenshot → dimensioned blueprint (front / side / top) | M |
| 7.2 | Ask for one real measurement to set the scale | M |
| 7.3 | Blueprint dimensions are editable fields; changes update the 3D model live | M |
| 7.4 | Result is a normal feature tree, fully editable by hand | M |
| 7.5 | Chat edits: "make the hook 10 mm longer", "add two 4 mm screw holes" | M |
| 7.6 | Text-only start: "a box 80×50×30 with a lid" | M |
| 7.7 | Self-check: compare a render of the model with the original image and correct | M |
| 7.8 | Printability advice: thin walls, overhangs, orientation, does it fit the bed | S |
| 7.9 | Several photos of the same object for better accuracy | S |
| 7.10 | Suggest print settings for the part's purpose (strong / fast / pretty) | S |
| 7.11 | Explain a G-code file or a failed print from a photo | S |
| 7.12 | Fit-to-object: "a holder for this", using a photo with a reference object | L |
| 7.13 | Organic shapes via an image-to-mesh model (non-parametric) | L |
| 7.135 | Generated preview picture of the idea before modelling (Codex image generation) | S |
| 7.14 | Other AI backends (API or local model) next to Codex CLI | L |

## 8. App and usability

| # | Feature | Prio |
|---|---|---|
| 8.1 | Native Linux desktop app (X11 and Wayland), single binary + AppImage; dark and light theme | M |
| 8.15 | Open `.gcode` from the file manager (file association, drag and drop) | M |
| 8.2 | Keyboard shortcuts, command palette | M |
| 8.3 | Units in mm, optional inch | M |
| 8.35 | Pure Rust: one self-contained binary, no C/C++ libraries, no bundled tools | M |
| 8.4 | Settings and profiles as plain text files (easy to back up) | M |
| 8.5 | Command-line mode: slice and send without the window | S |
| 8.6 | Dutch and English interface | S |
| 8.7 | Windows / macOS builds, web version | L |
| 8.8 | 3D mouse support | L |
| 8.9 | Plugin / scripting interface | L |

## Not planned

CNC milling and laser toolpaths, resin printers, stress simulation, technical drawings (PDF), rendering/animation, cloud accounts.
