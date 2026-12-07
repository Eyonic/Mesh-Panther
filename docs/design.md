# gcode-cad — design and plan

Working name: **gcode-cad**. A Rust desktop app to view, design and edit 3D parts and send them straight to a 3D printer, with an AI assistant that turns a photo into an editable blueprint.

Status: design proposal, 2026-12-07. Nothing is built yet.

**Decided:** printer is Klipper; the whole program is **pure Rust** — no C/C++ libraries and no bundled external slicer.

![Main window concept](img/ui-main.png)

*The three images are concept mockups generated with Codex. They show the intended look, not the final design: where a mockup shows a `.gcad` file name or an "Export G-code" button, the real app saves `.gcode` directly and has "Send to printer" instead.*

## 1. What it is

- **One file type: `.gcode`.** What you save is what the printer runs. No STL/STEP/3MF/project file to export, convert or keep in sync.
- **CAD like Fusion 360, much smaller.** Sketch → extrude/revolve/hole/fillet, a feature tree, every dimension a parameter you can change later.
- **Viewer for any G-code**, including files from other slicers: layers, line types, time and filament estimates.
- **Send to printer** from the app, with live status.
- **AI assistant:** drop in an image, get a dimensioned blueprint, adjust it, print it.

## 2. The key design decision: how "fully G-code" works

G-code is a list of nozzle moves. It does not contain the shape, so a hole diameter cannot be changed by editing the moves; the part has to be re-sliced from a model.

The solution is to **store the model inside the G-code file as comments**. Printers ignore comment lines, so the file stays a normal printable `.gcode`:

```gcode
; gcode-cad 1
; printer: voron-350  material: PETG  layer: 0.2
G28
G1 X10 Y10 Z0.2 F3000
... normal toolpath ...
M84
; gcode-cad-model-begin zstd+base64 sha256=…
; KLUv/QBYtQkA…
; gcode-cad-model-end
```

- The model block is the feature tree, parameters and print settings (compressed, typically a few kB). PrusaSlicer and OrcaSlicer already embed settings and thumbnails the same way, so firmware handles it.
- **Open a gcode-cad file** → full parametric editing. Change a dimension → the app re-slices → the same file is rewritten.
- **Open a foreign G-code file** (no model block) → viewer plus *toolpath edits* only: move/rotate/scale on the bed, change temperatures, speeds, fan, flow, insert pause or filament change at a layer, cut layers, patch start/end G-code.
- A checksum of the toolpath is stored in the block. If someone hand-edits the moves, the app detects the mismatch and asks which side wins.

Consequence: the app must contain a **G-code generator (slicer)**. It is internal: the user never sees a slicing step or another file. That is the largest piece of work (see 4.3).

**Confirmed 2026-12-07:** it stays a real CAD program (shape-based design). A slicer-free, path-first mode — drawing the nozzle path directly, for vases and special prints — is a later extra, not a replacement.

## 3. Architecture

```
┌──────────────────────────── gcode-cad (Rust) ────────────────────────────┐
│  UI: egui panels + wgpu viewport                                         │
│  ┌──────────┐  ┌───────────┐  ┌──────────┐  ┌──────────┐  ┌───────────┐  │
│  │ model    │→ │ kernel    │→ │ slicer   │→ │ gcode    │→ │ printer   │  │
│  │ feature  │  │ solid     │  │ layers,  │  │ write,   │  │ Moonraker │  │
│  │ tree     │  │ geometry  │  │ paths    │  │ parse    │  │ OctoPrint │  │
│  └────▲─────┘  └───────────┘  └──────────┘  └────┬─────┘  │ PrusaLink │  │
│       │                                          │        │ serial    │  │
│  ┌────┴─────┐                               ┌────▼─────┐  └───────────┘  │
│  │ assistant│  image → blueprint → features │ viewer   │                 │
│  └──────────┘                               └──────────┘                 │
└──────────────────────────────────────────────────────────────────────────┘
```

Cargo workspace, one crate per box, so each can be tested alone and the core works headless (CLI: `gcode-cad slice part.gcode`, `gcode-cad send part.gcode`).

| Crate | Job | Main dependencies |
|---|---|---|
| `gc-model` | Feature tree, parameters, expressions, undo/redo | serde |
| `gc-kernel` | Features → solid (implicit), mesh only for display | `fidget` |
| `gc-slicer` | Solid → layers → toolpaths | `geo`, `i_overlay` |
| `gc-gcode` | Parse/write G-code, model block, time and filament estimate | `nom`, `ruzstd`/`lz4_flex` |
| `gc-view` | Render solids and toolpaths | `wgpu` |
| `gc-printer` | Printer drivers, upload, status | `reqwest` + `rustls`, `tokio-tungstenite` |
| `gc-assist` | Image → blueprint → feature tree | Codex CLI (child process) |
| `gc-app` | The window, panels, tools | `eframe`/`egui` |

## 4. Components

### 4.1 Model (feature tree)

- Features: `Sketch` (lines, arcs, circles, rectangles, constraints), `Extrude`, `Revolve`, `Hole`, `Fillet`, `Chamfer`, `Shell`, `Pattern` (linear/circular), `Mirror`, `Boolean`, `Text`.
- Every number is a named parameter or expression (`wall = 2.4`, `width = 2*hole_d + 6`).
- Serialised as plain JSON. This same JSON is what goes in the G-code block and what the AI writes.
- Sketch constraint solver: start with dimensions and horizontal/vertical/coincident/concentric only; full solver later.

### 4.2 Geometry kernel

Pure Rust rules out Manifold and OpenCascade (both C++). The remaining choices:

| Option | Pros | Cons |
|---|---|---|
| **`fidget` (implicit / signed-distance) — recommended** | Pure Rust, fast (JIT), booleans never fail, fillets / chamfers / shell are simple offset operations, can be sliced directly without a mesh | Faces and edges are not explicit objects, so "click this edge" needs extra bookkeeping; exact sharp corners need care when meshing for display |
| `truck` (B-rep) | Pure Rust, exact faces and edges like Fusion | Booleans can fail on hard cases; fillet and shell are immature |
| Own mesh booleans | Full control | Robust mesh booleans are a research-grade problem |

Recommendation: **implicit kernel on `fidget`** behind a `Kernel` trait. Each feature (extruded sketch, revolve, hole, fillet) becomes a distance function; sketches stay exact 2D geometry, so dimensions are exact. Edge and face picking is solved by tagging which feature produced each surface region.

This must be confirmed by a **2-week prototype** before the CAD phase: one bracket with holes and fillets, modelled, displayed and sliced. If picking or accuracy turns out badly, fall back to `truck`.

### 4.3 Slicer (native Rust)

No external engine: the slicer is written in Rust from the start. This is the largest single piece of the project.

- **Input:** the implicit solid is evaluated per layer height to get exact 2D outlines, with no mesh and no mesh-repair step. Imported STL/3MF bodies go through a classic triangle-plane slicer into the same outline format.
- **2D pipeline** on `i_overlay` + `geo` (both pure Rust): offset for perimeters, top/bottom skin detection by comparing neighbouring layers, infill clipping, path ordering, seam choice, retraction and travel planning.
- **v1 scope:** perimeters with correct extrusion width, rectilinear and gyroid infill, solid top/bottom, skirt/brim, bridges detected and slowed, simple support columns under overhangs, Klipper start/end macros.
- **After v1:** tree supports, variable layer height, thin-wall (Arachne-style) perimeters, pressure-advance-aware tuning, ironing.
- **Quality bar:** a test set of ~15 parts printed and compared with OrcaSlicer output for the same settings. Until v1 passes it, the app says so plainly; it will not match a mature slicer on hard parts (steep overhangs, very thin walls) at first.

### 4.4 G-code reader / viewer

![Toolpath view concept](img/ui-toolpath.png)

- Parses Marlin, Klipper and RepRapFirmware flavours; understands the type comments PrusaSlicer, Orca and Cura write (`;TYPE:`), and guesses line types when they are missing.
- Renders extrusions as instanced tubes on the GPU; layer slider and move scrubber; colour by type, speed, flow, fan, temperature.
- Time estimate with acceleration, filament length/weight/cost.
- Must open a 200 MB file without freezing: streaming parse, level-of-detail.

### 4.5 Printer connection

| Target | How | Notes |
|---|---|---|
| **Klipper — first target (the owner's printer)** | Moonraker HTTP + WebSocket | Upload, start, live temps, progress, webcam |
| OctoPrint | REST API | Upload and start |
| Prusa | PrusaLink API | Upload and start |
| Bambu Lab | LAN mode (MQTT + FTPS) | Wants G-code wrapped in a `.gcode.3mf`; the driver would wrap it on send. Newer firmware restricts third-party sending. |

Printer profiles (bed size, nozzle, start/end G-code, limits) are TOML files. A pre-send check blocks moves outside the bed and temperatures above the profile limits.

### 4.6 AI assistant

![AI assistant concept](img/ui-ai-assistant.png)

Flow:

1. **Upload** a photo, sketch or screenshot, plus an optional note ("wall hook, screw holes 4 mm").
2. **Understand** — a vision model describes the object, picks a build strategy and estimates proportions. It asks for one real measurement to set scale ("how wide is it?") unless a reference object is visible.
3. **Blueprint** — the model returns the feature-tree JSON (schema-validated). The app shows it as front/side/top drawings with dimensions.
4. **Edit** — the user changes any dimension on the drawing, or types "make the hook 10 mm longer" and the assistant patches the JSON.
5. **Check** — the app renders the model and sends the render back to the model next to the original image for a self-correction pass; printability checks run (wall thickness, overhangs, fits the bed).
6. **Print** — slice and send.

Design rules:

- The AI **only writes the feature tree**, never raw G-code. Everything it produces is editable and passes the same safety checks as hand-made parts.
- Works well for functional parts (brackets, hooks, boxes, adapters, knobs). **Organic shapes (figurines, faces) will not work this way**; that needs an image-to-mesh model, a possible later add-on that yields a non-parametric mesh.
- **Backend: Codex CLI** (decided 2026-12-07). The app starts `codex exec` as a child process, passes the uploaded image with `--image` and the feature-tree JSON schema with `--output-schema`, and reads the JSON answer back. It uses the Codex login already on the machine, so there is no API key in the app.
- Codex's image generation is used for pictures: a preview sketch of the idea before modelling, and icons / concept art for the app and docs.
- Codex CLI is a separate installed program, not part of the binary. Without it the assistant panel is disabled and everything else works. The call sits behind a provider trait so another backend can be added.
- Limits to design around: each request takes roughly 10–60 s, and requests count against the Codex usage limit, so chat edits are batched and the render-compare check runs once per blueprint, not per edit.

### 4.7 UI

- `egui` + `wgpu` (Vulkan): one native **Linux desktop** binary, X11 and Wayland. Shipped as a single executable plus an AppImage. Windows, macOS and a web build are not targets; the stack does not block them later.
- Layout: feature tree left, viewport centre, parameters right, layer slider below, **Send to printer** top right.
- Two view modes of the same file: **Model** and **Toolpath**.

## 5. Roadmap

| Phase | Deliverable | Rough size |
|---|---|---|
| 0 | Workspace, CI, G-code parser with test corpus | 1 week |
| 1 | **Viewer**: open any G-code, layers, estimates | 2–3 weeks |
| 2 | **Send**: Moonraker (Klipper), status panel, safety checks | 1 week |
| 3 | **Toolpath edits** on foreign G-code | 2 weeks |
| 4a | **Kernel prototype**: bracket modelled, shown, sliced (go / no-go on `fidget`) | 2 weeks |
| 4b | **CAD core**: sketch, extrude, hole, boolean, pattern, fillet; model block round-trip | 6–8 weeks |
| 4c | **Native slicer v1** and test-print comparison | 8–12 weeks |
| 5 | **AI assistant**: image → blueprint → edit → print | 3–4 weeks |
| 6 | Shell, constraint solver, tree supports, variable layers, other printer drivers | open-ended |

Phases 1–2 already give a useful tool (viewer + sender). Phases 4b and 4c can overlap. Choosing pure Rust moves the first real print of a self-designed part roughly 2–3 months later than a bundled slicer would. The sizes assume one developer with AI help and are estimates, not commitments.

## 6. Risks

| Risk | Mitigation |
|---|---|
| Native slicer quality (biggest risk) | Narrow v1 scope, fixed test-print set compared with OrcaSlicer, imported G-code always still opens and sends |
| Implicit kernel: edge picking and sharp corners | 2-week prototype first; `Kernel` trait with `truck` as fallback |
| AI gets dimensions wrong | Mandatory scale input, blueprint review step, render-compare loop |
| Bad G-code damages a printer | Bounds/temperature checks, profile limits, confirm dialog with preview before every send |
| Scope ("like Fusion 360") | Fixed feature list per phase; assemblies, CAM, simulation and drawings are out of scope |
| Large embedded block on small printer boards | Block goes at the end of the file; option to strip it on send and keep it only in the local copy |

## 7. Open questions

1. ~~Which printer(s) and firmware?~~ **Decided 2026-12-07: Klipper.** Moonraker is the first and only v1 driver; G-code flavour defaults to Klipper; bed size and limits can be read from Moonraker instead of typed in. Other drivers move to phase 6.
2. ~~Desktop, web, or both?~~ **Decided 2026-12-07: desktop app for Linux only.**
3. ~~Sidecar slicer for v1?~~ **Decided 2026-12-07: Rust only.** Native slicer and pure-Rust kernel from the start.
4. ~~AI provider?~~ **Decided 2026-12-07: Codex CLI** for image understanding and image generation.
5. Is single-material FDM enough, or is multi-material/resin needed?
