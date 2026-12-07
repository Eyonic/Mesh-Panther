//! The blueprint screen: a photo traced into a front drawing, three
//! drawings that can be changed point by point, and the solid they make.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui;
use gc_blueprint::{Blueprint, Build, Detail, Mesh, Shape, TraceOptions, View};

use super::{App, DialogPurpose};

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
const HANDLE_REACH: f32 = 10.0;
const EDGE_REACH: f32 = 7.0;
/// Density used for the weight shown (PLA).
const DENSITY: f64 = 1.24;

pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURES.contains(&e.to_ascii_lowercase().as_str()))
}

struct Photo {
    path: PathBuf,
    rgba: Vec<u8>,
    size: [usize; 2],
    /// The view it was traced into.
    view: View,
    /// Where the object is in the picture: left, top, right, bottom, 0..1.
    bounds: [f32; 4],
    texture: Option<egui::TextureHandle>,
}

#[derive(Clone, Copy, PartialEq)]
struct SliceSettings {
    layer: f32,
    infill: f32,
    nozzle: f32,
    bed: f32,
    supports: bool,
}

/// A point in a drawing: view, outline, index.
type PointRef = (View, usize, usize);

pub struct Session {
    pub bp: Blueprint,
    name: String,
    photo: Option<Photo>,
    trace: TraceOptions,
    show_photo: bool,
    keep_proportions: bool,
    undo: Vec<Blueprint>,
    redo: Vec<Blueprint>,
    drag: Option<PointRef>,
    selected: Option<PointRef>,
    /// What the mesh on screen was built from, and how finely.
    built: Option<(Blueprint, bool)>,
    mesh: Mesh,
    slice: SliceSettings,
    slicing: Option<Receiver<Result<PathBuf, String>>>,
    slicer: Option<PathBuf>,
}

impl Session {
    pub fn new(bp: Blueprint, name: String) -> Self {
        Session {
            bp,
            name,
            photo: None,
            trace: TraceOptions::default(),
            show_photo: true,
            keep_proportions: true,
            undo: Vec::new(),
            redo: Vec::new(),
            drag: None,
            selected: None,
            built: None,
            mesh: Mesh::default(),
            slice: SliceSettings {
                layer: 0.2,
                infill: 15.0,
                nozzle: 210.0,
                bed: 60.0,
                supports: false,
            },
            slicing: None,
            slicer: find_slicer(),
        }
    }

    /// Remember the drawing as it is now, before changing it.
    fn checkpoint(&mut self) {
        if self.undo.last() != Some(&self.bp) {
            self.undo.push(self.bp.clone());
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(old) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.bp, old));
            self.selected = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(new) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.bp, new));
            self.selected = None;
        }
    }

    /// Swap the front and top drawings: a photo taken from the front
    /// becomes one taken from above, and back.
    pub fn lay_flat(&mut self) {
        let bp = &mut self.bp;
        std::mem::swap(&mut bp.front, &mut bp.top);
        std::mem::swap(&mut bp.height, &mut bp.depth);
        bp.detail_view = if bp.detail_view == View::Top {
            View::Front
        } else {
            View::Top
        };
        if let Some(photo) = &mut self.photo {
            photo.view = match photo.view {
                View::Front => View::Top,
                View::Top => View::Front,
                View::Side => View::Side,
            };
        }
        self.selected = None;
    }

    /// Set the width (the photo's other side follows) and the thickness
    /// (the side the photo does not show).
    pub fn resize(&mut self, width: Option<f32>, thickness: Option<f32>) {
        let from_above = self.photo.as_ref().is_some_and(|p| p.view == View::Top);
        let bp = &mut self.bp;
        if let Some(width) = width.filter(|w| *w > 0.0) {
            let k = width / bp.width;
            bp.width = width;
            if from_above {
                bp.depth *= k;
            } else {
                bp.height *= k;
            }
        }
        if let Some(t) = thickness.filter(|t| *t > 0.0) {
            if from_above {
                bp.height = t;
            } else {
                bp.depth = t;
            }
        }
        bp.sanitize();
    }

    pub fn is_slicing(&self) -> bool {
        self.slicing.is_some()
    }

    fn remove_point(&mut self, (view, outline, index): PointRef) {
        let own = self.bp.shape(view).loops.len();
        let Some(points) = loop_mut(&mut self.bp, view, outline) else {
            return;
        };
        if points.len() > 3 {
            points.remove(index.min(points.len() - 1));
        } else if outline >= own {
            self.bp.details.remove(outline - own);
        } else if outline > 0 {
            // A hole with fewer than three points is no hole.
            self.bp.shape_mut(view).loops.remove(outline);
        }
        self.selected = None;
    }
}

/// Every outline that can be edited in a view: the drawing's own (outside
/// first, then holes), followed by the details on that face.
fn all_loops(bp: &Blueprint, view: View) -> Shape {
    let mut shape = bp.shape(view).clone();
    if bp.detail_view == view && bp.build == Build::Views {
        shape
            .loops
            .extend(bp.details.iter().map(|d| d.outline.clone()));
    }
    shape
}

/// Outline `index` of `all_loops`.
fn loop_mut(bp: &mut Blueprint, view: View, index: usize) -> Option<&mut Vec<[f32; 2]>> {
    let own = bp.shape(view).loops.len();
    if index < own {
        bp.shape_mut(view).loops.get_mut(index)
    } else if bp.detail_view == view {
        bp.details.get_mut(index - own).map(|d| &mut d.outline)
    } else {
        None
    }
}

/// How far a detail found in a photo is raised to begin with.
const DETAIL_RAISE: f32 = 1.5;

fn find_slicer() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| ["prusa-slicer", "PrusaSlicer"].map(|name| dir.join(name)))
        .find(|p| p.is_file())
}

fn load_picture(path: &Path) -> Result<(Vec<u8>, [usize; 2]), String> {
    use image::ImageDecoder;
    let fail = |e: &dyn std::fmt::Display| format!("Could not read {}: {e}", path.display());
    let reader = image::ImageReader::open(path)
        .map_err(|e| fail(&e))?
        .with_guessed_format()
        .map_err(|e| fail(&e))?;
    let mut decoder = reader.into_decoder().map_err(|e| fail(&e))?;
    // Phone photos are often stored sideways with a note on how to turn them.
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(|e| fail(&e))?;
    picture.apply_orientation(orientation);
    // Tracing works on a small copy anyway; this keeps memory and the
    // preview texture modest.
    let picture = if picture.width().max(picture.height()) > 1600 {
        picture.resize(1600, 1600, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok((rgba.into_raw(), size))
}

/// Trace `path` into `view` of the blueprint.
fn trace_into(session: &mut Session, view: View, path: &Path) -> Result<(), String> {
    let (rgba, size) = load_picture(path)?;
    session.photo = Some(Photo {
        path: path.to_path_buf(),
        rgba,
        size,
        view,
        bounds: [0.0, 0.0, 1.0, 1.0],
        texture: None,
    });
    retrace(session, true)
}

/// Trace the current photo again with the current settings. With
/// `resize`, the blueprint takes the proportions of the traced object.
fn retrace(session: &mut Session, resize: bool) -> Result<(), String> {
    let Some(photo) = &mut session.photo else {
        return Ok(());
    };
    let traced = gc_blueprint::trace(&photo.rgba, photo.size[0], photo.size[1], &session.trace)?;
    photo.bounds = traced.bounds;
    let view = photo.view;
    *session.bp.shape_mut(view) = traced.shape;
    if view != View::Side {
        // Keep the heights the user already gave to details that are found again in the same order.
        let old: Vec<f32> = session.bp.details.iter().map(|d| d.raise).collect();
        session.bp.detail_view = view;
        session.bp.details = traced
            .details
            .into_iter()
            .enumerate()
            .map(|(i, outline)| Detail {
                outline,
                raise: old.get(i).copied().unwrap_or(DETAIL_RAISE),
            })
            .collect();
    }
    if resize {
        match view {
            View::Front => session.bp.height = session.bp.width * traced.aspect,
            View::Side => session.bp.depth = session.bp.height / traced.aspect,
            View::Top => session.bp.depth = session.bp.width * traced.aspect,
        }
    }
    session.bp.sanitize();
    session.selected = None;
    Ok(())
}

impl App {
    /// Start a blueprint from a photo.
    pub(super) fn blueprint_from_photo(&mut self, path: &Path) {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "part".into());
        let mut session = Session::new(Blueprint::default(), name);
        match trace_into(&mut session, View::Front, path) {
            Ok(()) => {
                // A sensible first guess for the thickness.
                session.bp.depth = (session.bp.width.min(session.bp.height) * 0.4).max(2.0);
                self.error = None;
                self.enter_blueprint(session);
                self.say("Traced the photo. Drag the points to correct the drawing.");
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn enter_blueprint(&mut self, session: Session) {
        self.playing = false;
        self.blueprint = Some(session);
        self.pending_fit = true;
        self.generation += 1;
    }

    pub(super) fn leave_blueprint(&mut self) {
        self.blueprint = None;
        self.renderer.set_mesh(&[], &[]);
        self.pending_fit = true;
        self.generation += 1;
    }

    /// Rebuild the solid when the drawing changed.
    fn refresh_mesh(&mut self) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let coarse = session.drag.is_some();
        if session
            .built
            .as_ref()
            .is_some_and(|(bp, c)| *bp == session.bp && *c == coarse)
        {
            return;
        }
        let cell = gc_blueprint::auto_cell(&session.bp) * if coarse { 2.0 } else { 1.0 };
        session.mesh = gc_blueprint::build(&session.bp, cell);
        session.built = Some((session.bp.clone(), coarse));
        // Stand it in the middle of the bed.
        let offset = [
            (self.bed.min[0] + self.bed.max[0]) / 2.0 - session.bp.width / 2.0,
            (self.bed.min[1] + self.bed.max[1]) / 2.0 - session.bp.depth / 2.0,
        ];
        let mesh = &session.mesh;
        let mut triangles = Vec::with_capacity(mesh.triangles.len());
        let mut colors = Vec::with_capacity(mesh.triangles.len());
        for t in 0..mesh.triangles.len() {
            let n = mesh.normal(t);
            let shade = (0.62 + 0.30 * n[2] + 0.10 * n[0] + 0.05 * n[1]).clamp(0.2, 1.0);
            colors.push([
                (70.0 * shade) as u8,
                (150.0 * shade) as u8,
                (235.0 * shade) as u8,
                255,
            ]);
            triangles.push(
                mesh.corners(t)
                    .map(|p| [p[0] + offset[0], p[1] + offset[1], p[2]]),
            );
        }
        self.renderer.set_mesh(&triangles, &colors);
        self.generation += 1;
    }

    /// Box of the solid as it stands on the bed.
    pub(super) fn blueprint_bounds(&self) -> Option<(glam::Vec3, glam::Vec3)> {
        let session = self.blueprint.as_ref()?;
        let centre = [
            (self.bed.min[0] + self.bed.max[0]) / 2.0,
            (self.bed.min[1] + self.bed.max[1]) / 2.0,
        ];
        let half = [session.bp.width / 2.0, session.bp.depth / 2.0];
        Some((
            glam::Vec3::new(centre[0] - half[0], centre[1] - half[1], 0.0),
            glam::Vec3::new(centre[0] + half[0], centre[1] + half[1], session.bp.height),
        ))
    }

    pub(super) fn export_stl(&mut self, path: &Path) {
        let Some(session) = &self.blueprint else {
            return;
        };
        let path = if path.extension().is_none() {
            path.with_extension("stl")
        } else {
            path.to_path_buf()
        };
        // Always at full detail, even if the screen shows a rough one.
        let mesh = gc_blueprint::build(&session.bp, 0.0);
        match crate::document::write_atomically(&path, &mesh.to_stl([0.0; 3])) {
            Ok(()) => self.say(format!("Saved {}", path.display())),
            Err(e) => self.error = Some(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// Slice the solid with the installed PrusaSlicer and store the
    /// blueprint inside the G-code it makes.
    pub(super) fn make_gcode(&mut self, path: &Path, ctx: &egui::Context) {
        let bed = self.bed;
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let Some(slicer) = session.slicer.clone() else {
            return;
        };
        let out = if path.extension().is_none() {
            path.with_extension("gcode")
        } else {
            path.to_path_buf()
        };
        let bp = session.bp.clone();
        let s = session.slice;
        let (tx, rx) = std::sync::mpsc::channel();
        session.slicing = Some(rx);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                let stl =
                    std::env::temp_dir().join(format!("gcode-cad-{}.stl", std::process::id()));
                let mesh = gc_blueprint::build(&bp, 0.0);
                std::fs::write(&stl, mesh.to_stl([0.0; 3]))
                    .map_err(|e| format!("Could not write {}: {e}", stl.display()))?;
                let (w, d) = (bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]);
                let mut cmd = std::process::Command::new(&slicer);
                cmd.args([
                    "--export-gcode",
                    "--loglevel",
                    "1",
                    "--gcode-flavor",
                    "klipper",
                ])
                .arg(format!("--layer-height={}", s.layer))
                .arg(format!("--first-layer-height={}", s.layer))
                .arg(format!("--fill-density={}%", s.infill))
                .arg(format!("--temperature={}", s.nozzle))
                .arg(format!("--first-layer-temperature={}", s.nozzle))
                .arg(format!("--bed-temperature={}", s.bed))
                .arg(format!("--first-layer-bed-temperature={}", s.bed))
                .arg(format!("--bed-shape=0x0,{w}x0,{w}x{d},0x{d}"))
                .arg(format!("--center={},{}", w / 2.0, d / 2.0));
                if s.supports {
                    cmd.arg("--support-material");
                }
                let run = cmd.arg(&stl).arg("-o").arg(&out).output();
                let _ = std::fs::remove_file(&stl);
                let run = run.map_err(|e| format!("Could not start {}: {e}", slicer.display()))?;
                if !run.status.success() {
                    let text = String::from_utf8_lossy(&run.stderr);
                    let last = text
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("no message");
                    return Err(format!("PrusaSlicer could not slice the part: {last}"));
                }
                let gcode = std::fs::read_to_string(&out)
                    .map_err(|e| format!("Could not read {}: {e}", out.display()))?;
                let mut gcode = gc_blueprint::strip(&gcode);
                gcode.push_str(&gc_blueprint::embed(&bp));
                crate::document::write_atomically(&out, gcode.as_bytes())
                    .map_err(|e| format!("Could not save {}: {e}", out.display()))?;
                Ok(out)
            })();
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }

    fn poll_slicing(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let Some(rx) = &session.slicing else { return };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.leave_blueprint();
                self.open(&path, ctx);
            }
            Ok(Err(e)) => {
                session.slicing = None;
                self.error = Some(e);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(_) => session.slicing = None,
        }
    }

    pub(super) fn blueprint_keys(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |key: egui::Key| ctx.input(|i| i.key_pressed(key));
        if cmd && pressed(egui::Key::Z) {
            if shift {
                session.redo();
            } else {
                session.undo();
            }
        } else if cmd && pressed(egui::Key::Y) {
            session.redo();
        } else if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            if let Some(point) = session.selected {
                session.checkpoint();
                session.remove_point(point);
            }
        } else if pressed(egui::Key::F) {
            self.pending_fit = true;
        }
    }

    pub(super) fn blueprint_toolbar(&mut self, ui: &mut egui::Ui) {
        let has_doc = self.doc.is_some();
        ui.horizontal(|ui| {
            let back = if has_doc {
                "← Back to the G-code"
            } else {
                "Close the blueprint"
            };
            if ui.button(back).clicked() {
                self.leave_blueprint();
                return;
            }
            if ui
                .button("Other photo…")
                .on_hover_text("Start again from another photo")
                .clicked()
            {
                self.dialog_purpose = DialogPurpose::Photo(None);
                self.photo_dialog.pick_file();
            }
            ui.separator();
            let Some(session) = &mut self.blueprint else {
                return;
            };
            if ui
                .add_enabled(session.can_undo(), egui::Button::new("Undo"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                session.undo();
            }
            if ui
                .add_enabled(session.can_redo(), egui::Button::new("Redo"))
                .on_hover_text("Ctrl+Shift+Z")
                .clicked()
            {
                session.redo();
            }
            ui.separator();
            if ui.button("Fit").clicked() {
                self.pending_fit = true;
            }
            ui.checkbox(&mut self.settings.show_bed, "Bed");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::widgets::global_theme_preference_buttons(ui);
                if let Some((message, when)) = &self.status {
                    if when.elapsed() < std::time::Duration::from_secs(8) {
                        ui.label(message);
                    }
                }
            });
        });
    }

    /// The settings column of the blueprint screen.
    pub(super) fn blueprint_panel(&mut self, ui: &mut egui::Ui) {
        let Some(mut session) = self.blueprint.take() else {
            return;
        };
        let before = session.bp.clone();
        let mut error = None;
        let mut pick_photo: Option<View> = None;
        let mut save_stl = false;
        let mut make_gcode = false;
        let mut flip_fit = false;

        ui.heading("Blueprint");
        ui.weak("Drag a point to move it. Click a line to add a point. Right-click a point to remove it.");
        ui.add_space(6.0);

        egui::CollapsingHeader::new("Photo").default_open(true).show(ui, |ui| {
            match &session.photo {
                Some(photo) => {
                    let name = photo.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(format!("{name}, traced into the {} drawing", photo.view.label().to_lowercase()));
                    // A part lying on a table was photographed from above.
                    if photo.view != View::Side && session.bp.build == Build::Views {
                        let mut from_above = photo.view == View::Top;
                        ui.horizontal(|ui| {
                            ui.label("Taken from");
                            ui.radio_value(&mut from_above, false, "the front");
                            ui.radio_value(&mut from_above, true, "above (part lies flat)");
                        });
                        if from_above != (photo.view == View::Top) {
                            session.checkpoint();
                            session.lay_flat();
                            flip_fit = true;
                        }
                    }
                    let Some(photo) = &session.photo else { return };
                    let _ = photo;
                    let old = session.trace;
                    let mut auto = session.trace.threshold == 0.0;
                    ui.checkbox(&mut auto, "Find the object automatically");
                    if auto {
                        session.trace.threshold = 0.0;
                    } else {
                        if session.trace.threshold == 0.0 {
                            session.trace.threshold = 0.25;
                        }
                        ui.add(egui::Slider::new(&mut session.trace.threshold, 0.02..=0.9).text("sensitivity"))
                            .on_hover_text("How different from the background a spot must be to belong to the object");
                    }
                    ui.add(egui::Slider::new(&mut session.trace.tolerance, 0.5..=12.0).text("simplify"))
                        .on_hover_text("Higher gives fewer points, which is easier to edit");
                    ui.checkbox(&mut session.trace.invert, "The object looks like the edge of the photo")
                        .on_hover_text("Swap object and background");
                    ui.checkbox(&mut session.trace.holes, "Keep holes");
                    ui.checkbox(&mut session.show_photo, "Show the photo behind the drawing");
                    if old != session.trace {
                        // Tracing again replaces hand edits in that view,
                        // so it goes on the undo list first.
                        session.checkpoint();
                        if let Err(e) = retrace(&mut session, false) {
                            session.trace = old;
                            error = Some(e);
                        }
                    }
                }
                None => {
                    ui.weak("No photo. Pick one for a view below, or draw by hand.");
                }
            }
        });

        egui::CollapsingHeader::new("Size")
            .default_open(true)
            .show(ui, |ui| {
                let bp = &mut session.bp;
                let turned = bp.build == Build::Turned;
                let (w0, h0, d0) = (bp.width, bp.height, bp.depth);
                let from_above = session.photo.as_ref().is_some_and(|p| p.view == View::Top);
                egui::Grid::new("bp-size")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(if turned { "Diameter" } else { "Width" });
                        ui.add(
                            egui::DragValue::new(&mut bp.width)
                                .speed(0.5)
                                .range(1.0..=1000.0)
                                .suffix(" mm"),
                        );
                        ui.end_row();
                        if !turned {
                            ui.label("Depth");
                            ui.add(
                                egui::DragValue::new(&mut bp.depth)
                                    .speed(0.5)
                                    .range(1.0..=1000.0)
                                    .suffix(" mm"),
                            );
                            ui.end_row();
                        }
                        ui.label("Height");
                        ui.add(
                            egui::DragValue::new(&mut bp.height)
                                .speed(0.5)
                                .range(1.0..=1000.0)
                                .suffix(" mm"),
                        );
                        ui.end_row();
                    });
                ui.checkbox(
                    &mut session.keep_proportions,
                    if from_above {
                        "Width and depth change together"
                    } else {
                        "Width and height change together"
                    },
                );
                if session.keep_proportions && from_above {
                    if bp.width != w0 {
                        bp.depth = d0 * bp.width / w0;
                    } else if bp.depth != d0 {
                        bp.width = w0 * bp.depth / d0;
                    }
                } else if session.keep_proportions {
                    if bp.width != w0 {
                        bp.height = h0 * bp.width / w0;
                    } else if bp.height != h0 {
                        bp.width = w0 * bp.height / h0;
                    }
                }
            });

        egui::CollapsingHeader::new("How the drawings become a part")
            .default_open(true)
            .show(ui, |ui| {
                ui.radio_value(
                    &mut session.bp.build,
                    Build::Views,
                    "What fits inside all three drawings",
                );
                ui.radio_value(
                    &mut session.bp.build,
                    Build::Turned,
                    "The front drawing turned round (vase, knob, wheel)",
                );
            });

        egui::CollapsingHeader::new("Drawings")
            .default_open(true)
            .show(ui, |ui| {
                let turned = session.bp.build == Build::Turned;
                for view in View::ALL {
                    if turned && view != View::Front {
                        continue;
                    }
                    ui.label(format!(
                        "{} ({} points)",
                        view.label(),
                        session.bp.shape(view).point_count()
                    ));
                    let mut new_shape: Option<Shape> = None;
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Rectangle").clicked() {
                            new_shape = Some(Shape::rectangle());
                        }
                        if ui.small_button("Rounded").clicked() {
                            new_shape = Some(Shape::rounded(0.2));
                        }
                        if ui.small_button("Round").clicked() {
                            new_shape = Some(Shape::ellipse());
                        }
                        if ui
                            .small_button("Mirror")
                            .on_hover_text("Copy the left half onto the right")
                            .clicked()
                        {
                            new_shape = Some(session.bp.shape(view).mirrored());
                        }
                        if ui
                            .small_button("Smooth")
                            .on_hover_text("Round the corners of every outline in this drawing")
                            .clicked()
                        {
                            let mut shape = session.bp.shape(view).clone();
                            for outline in &mut shape.loops {
                                *outline = gc_blueprint::tidy::smooth(outline);
                            }
                            new_shape = Some(shape);
                        }
                        if ui
                            .small_button("Fewer points")
                            .on_hover_text(
                                "Drop the points that matter least; click again for fewer",
                            )
                            .clicked()
                        {
                            let mut shape = session.bp.shape(view).clone();
                            for outline in &mut shape.loops {
                                *outline = gc_blueprint::tidy::fewer_points(outline);
                            }
                            new_shape = Some(shape);
                        }
                        if ui.small_button("Add hole").clicked() {
                            let mut shape = session.bp.shape(view).clone();
                            shape
                                .loops
                                .push(vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]]);
                            new_shape = Some(shape);
                        }
                        if view == View::Side && ui.small_button("Same as front").clicked() {
                            new_shape = Some(session.bp.front.clone());
                        }
                        if ui
                            .small_button("Photo…")
                            .on_hover_text("Trace a photo into this drawing")
                            .clicked()
                        {
                            pick_photo = Some(view);
                        }
                    });
                    if let Some(shape) = new_shape {
                        session.checkpoint();
                        *session.bp.shape_mut(view) = shape;
                        session.selected = None;
                    }
                    ui.add_space(4.0);
                }
                if let Some((view, outline, _)) = session.selected {
                    if let Some(current) = all_loops(&session.bp, view).loops.get(outline).cloned()
                    {
                        use gc_blueprint::tidy;
                        let own = session.bp.shape(view).loops.len();
                        let size = session.bp.view_size(view);
                        let mut replacement = None;
                        let mut delete = false;
                        ui.separator();
                        ui.label(format!("Selected outline ({} points)", current.len()));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Smooth")
                                .on_hover_text("Round its corners")
                                .clicked()
                            {
                                replacement = Some(tidy::smooth(&current));
                            }
                            if ui
                                .small_button("Fewer points")
                                .on_hover_text("Drop the points that matter least")
                                .clicked()
                            {
                                replacement = Some(tidy::fewer_points(&current));
                            }
                            if ui
                                .small_button("Circle")
                                .on_hover_text("A plain circle of the same size")
                                .clicked()
                            {
                                replacement = Some(tidy::circle(&current, size));
                            }
                            if ui
                                .small_button("Oval")
                                .on_hover_text("An oval filling the same box")
                                .clicked()
                            {
                                replacement = Some(tidy::oval(&current));
                            }
                            if ui
                                .small_button("Box")
                                .on_hover_text("A rectangle around it")
                                .clicked()
                            {
                                replacement = Some(tidy::rectangle(&current));
                            }
                            if outline > 0 && ui.small_button("Remove outline").clicked() {
                                delete = true;
                            }
                        });
                        if let Some(new) = replacement {
                            if let Some(points) = loop_mut(&mut session.bp, view, outline) {
                                *points = new;
                            }
                            session.selected = Some((view, outline, 0));
                        }
                        if delete {
                            if outline >= own {
                                session.bp.details.remove(outline - own);
                            } else {
                                session.bp.shape_mut(view).loops.remove(outline);
                            }
                            session.selected = None;
                        }
                    }
                }
                if let Some((view, outline, index)) = session.selected {
                    let size = session.bp.view_size(view);
                    if let Some(mut p) = all_loops(&session.bp, view)
                        .loops
                        .get(outline)
                        .and_then(|l| l.get(index))
                        .copied()
                    {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Selected point");
                            let mut mm = [p[0] * size[0], p[1] * size[1]];
                            let a = ui.add(
                                egui::DragValue::new(&mut mm[0])
                                    .speed(0.1)
                                    .range(0.0..=size[0])
                                    .suffix(" mm"),
                            );
                            let b = ui.add(
                                egui::DragValue::new(&mut mm[1])
                                    .speed(0.1)
                                    .range(0.0..=size[1])
                                    .suffix(" mm"),
                            );
                            if a.changed() || b.changed() {
                                if a.drag_started()
                                    || b.drag_started()
                                    || a.gained_focus()
                                    || b.gained_focus()
                                {
                                    session.checkpoint();
                                }
                                p = [mm[0] / size[0], mm[1] / size[1]];
                                if let Some(point) = loop_mut(&mut session.bp, view, outline)
                                    .and_then(|o| o.get_mut(index))
                                {
                                    *point = p;
                                }
                            }
                            if ui.small_button("Remove").clicked() {
                                session.checkpoint();
                                session.remove_point((view, outline, index));
                            }
                        });
                    }
                }
            });

        if session.bp.build == Build::Views {
            egui::CollapsingHeader::new("Details (raised or sunk)").default_open(true).show(ui, |ui| {
                let face = if session.bp.detail_view == View::Front { "front" } else { "top" };
                ui.weak(format!(
                    "Green outlines in the {face} drawing. Above 0 stands out of the part, below 0 is a pocket, 0 is flat."
                ));
                let mut remove = None;
                let mut all: Option<f32> = None;
                let detail_size = session.bp.view_size(session.bp.detail_view);
                for (i, detail) in session.bp.details.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}", i + 1));
                        ui.add(egui::DragValue::new(&mut detail.raise).speed(0.1).range(-50.0..=50.0).suffix(" mm"));
                        ui.weak(format!("{} points", detail.outline.len()));
                        if ui.small_button("Circle").on_hover_text("Replace by a plain circle of the same size").clicked() {
                            detail.outline = gc_blueprint::tidy::circle(&detail.outline, detail_size);
                        }
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    session.bp.details.remove(i);
                    session.selected = None;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Add detail").clicked() {
                        session.bp.details.push(Detail {
                            outline: vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]],
                            raise: DETAIL_RAISE,
                        });
                    }
                    if !session.bp.details.is_empty() {
                        if ui.small_button("All circles").clicked() {
                            for detail in &mut session.bp.details {
                                detail.outline = gc_blueprint::tidy::circle(&detail.outline, detail_size);
                            }
                        }
                        if ui.small_button("All raised").clicked() {
                            all = Some(DETAIL_RAISE);
                        }
                        if ui.small_button("All sunk").clicked() {
                            all = Some(-DETAIL_RAISE);
                        }
                        if ui.small_button("Remove all").clicked() {
                            session.bp.details.clear();
                            session.selected = None;
                        }
                    }
                });
                if let Some(raise) = all {
                    for detail in &mut session.bp.details {
                        detail.raise = raise;
                    }
                }
            });
        }

        egui::CollapsingHeader::new("Result")
            .default_open(true)
            .show(ui, |ui| {
                let bp = &session.bp;
                let volume = session.mesh.volume() / 1000.0;
                ui.label(format!(
                    "{:.1} × {:.1} × {:.1} mm",
                    bp.width, bp.depth, bp.height
                ));
                ui.label(format!(
                    "{volume:.1} cm³, about {:.0} g solid in PLA",
                    volume * DENSITY
                ));
                ui.weak(format!("{} triangles", session.mesh.triangles.len()));
                let bed = self.bed;
                if bp.width > bed.max[0] - bed.min[0]
                    || bp.depth > bed.max[1] - bed.min[1]
                    || bp.height > bed.height
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "The part is larger than the printer bed.",
                    );
                }
                if ui
                    .button("Save as STL…")
                    .on_hover_text("For any slicer")
                    .clicked()
                {
                    save_stl = true;
                }
            });

        egui::CollapsingHeader::new("Make G-code").default_open(true).show(ui, |ui| {
            if session.slicer.is_none() {
                ui.weak("gcode-cad has no slicer of its own yet. Install PrusaSlicer to make G-code here, or save an STL for your slicer.");
                return;
            }
            let s = &mut session.slice;
            egui::Grid::new("bp-slice").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Layer height");
                ui.add(egui::DragValue::new(&mut s.layer).speed(0.01).range(0.05..=0.6).suffix(" mm"));
                ui.end_row();
                ui.label("Infill");
                ui.add(egui::DragValue::new(&mut s.infill).speed(1.0).range(0.0..=100.0).suffix(" %"));
                ui.end_row();
                ui.label("Nozzle");
                ui.add(egui::DragValue::new(&mut s.nozzle).speed(1.0).range(150.0..=320.0).suffix(" °C"));
                ui.end_row();
                ui.label("Bed");
                ui.add(egui::DragValue::new(&mut s.bed).speed(1.0).range(0.0..=120.0).suffix(" °C"));
                ui.end_row();
            });
            ui.checkbox(&mut s.supports, "Supports");
            if session.slicing.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Slicing…");
                });
            } else if ui.button("Make G-code…").on_hover_text("Sliced by the installed PrusaSlicer with its standard settings; the blueprint is stored in the file").clicked() {
                make_gcode = true;
            }
            ui.weak("Sliced by PrusaSlicer with its standard printer settings. The file keeps the blueprint, so it can be opened and changed again.");
        });

        if session.bp != before {
            // A change made with a button or a number box.
            session.bp.sanitize();
            if session.undo.last() != Some(&before) && session.drag.is_none() {
                session.undo.push(before);
                session.redo.clear();
            }
        }
        let name = session.name.clone();
        self.blueprint = Some(session);
        if flip_fit {
            self.pending_fit = true;
        }
        if let Some(e) = error {
            self.error = Some(e);
        }
        if let Some(view) = pick_photo {
            self.dialog_purpose = DialogPurpose::Photo(Some(view));
            self.photo_dialog.pick_file();
        }
        if save_stl {
            self.dialog_purpose = DialogPurpose::SaveStl;
            self.file_dialog.config_mut().default_file_name = format!("{name}.stl");
            self.file_dialog.save_file();
        }
        if make_gcode {
            self.dialog_purpose = DialogPurpose::BlueprintGcode;
            self.file_dialog.config_mut().default_file_name = format!("{name}.gcode");
            self.file_dialog.save_file();
        }
    }

    /// A photo was picked for `view` (None: start a new blueprint).
    pub(super) fn photo_picked(&mut self, view: Option<View>, path: &Path) {
        let (Some(view), Some(session)) = (view, &mut self.blueprint) else {
            self.blueprint_from_photo(path);
            return;
        };
        session.checkpoint();
        let backup = session.bp.clone();
        if let Err(e) = trace_into(session, view, path) {
            session.bp = backup;
            self.error = Some(e);
        }
    }

    /// The four-part work area: three drawings and the solid.
    pub(super) fn blueprint_workspace(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        self.poll_slicing(ui.ctx());
        let full = ui.available_rect_before_wrap();
        let mid = full.center();
        let gap = 1.0;
        let quads = [
            (
                View::Front,
                egui::Rect::from_min_max(full.min, mid - egui::vec2(gap, gap)),
            ),
            (
                View::Side,
                egui::Rect::from_min_max(
                    egui::pos2(mid.x + gap, full.top()),
                    egui::pos2(full.right(), mid.y - gap),
                ),
            ),
            (
                View::Top,
                egui::Rect::from_min_max(
                    egui::pos2(full.left(), mid.y + gap),
                    egui::pos2(mid.x - gap, full.bottom()),
                ),
            ),
        ];
        for (view, rect) in quads {
            self.drawing(ui, rect, view);
        }
        self.refresh_mesh();
        let solid = egui::Rect::from_min_max(mid + egui::vec2(gap, gap), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(solid), |ui| {
            self.viewport(ui, frame)
        });
        let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        ui.painter().hline(full.x_range(), mid.y, stroke);
        ui.painter().vline(mid.x, full.y_range(), stroke);
    }

    /// One editable drawing.
    fn drawing(&mut self, ui: &mut egui::Ui, rect: egui::Rect, view: View) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let visuals = ui.visuals().clone();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
        let unused = session.bp.build == Build::Turned && view != View::Front;
        let title = match view {
            View::Front => "Front  (width × height)",
            View::Side => "Side  (depth × height)",
            View::Top => "Top  (width × depth)",
        };
        painter.text(
            rect.left_top() + egui::vec2(10.0, 8.0),
            egui::Align2::LEFT_TOP,
            title,
            egui::FontId::proportional(13.0),
            visuals.text_color(),
        );
        if unused {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Not used for a turned part",
                egui::FontId::proportional(14.0),
                visuals.weak_text_color(),
            );
            return;
        }

        // Fit the view's millimetres into the panel.
        let size = session.bp.view_size(view);
        let room = egui::vec2(
            (rect.width() - 90.0).max(20.0),
            (rect.height() - 80.0).max(20.0),
        );
        let scale = (room.x / size[0]).min(room.y / size[1]);
        let paper = egui::Rect::from_center_size(
            rect.center() + egui::vec2(8.0, 6.0),
            egui::vec2(size[0], size[1]) * scale,
        );
        let to_screen = |p: [f32; 2]| {
            egui::pos2(
                paper.left() + p[0] * paper.width(),
                paper.bottom() - p[1] * paper.height(),
            )
        };
        let from_screen = |p: egui::Pos2| -> [f32; 2] {
            [
                ((p.x - paper.left()) / paper.width()).clamp(0.0, 1.0),
                ((paper.bottom() - p.y) / paper.height()).clamp(0.0, 1.0),
            ]
        };

        // Paper, photo, grid, sizes.
        painter.rect_filled(paper, 0.0, visuals.faint_bg_color);
        if let Some(photo) = session
            .photo
            .as_mut()
            .filter(|p| p.view == view && session.show_photo)
        {
            let texture = photo.texture.get_or_insert_with(|| {
                let image = egui::ColorImage::from_rgba_unmultiplied(photo.size, &photo.rgba);
                ui.ctx()
                    .load_texture("blueprint-photo", image, egui::TextureOptions::LINEAR)
            });
            let b = photo.bounds;
            let uv = egui::Rect::from_min_max(egui::pos2(b[0], b[1]), egui::pos2(b[2], b[3]));
            painter.image(
                texture.id(),
                paper,
                uv,
                egui::Color32::from_white_alpha(110),
            );
        }
        let grid = visuals.weak_text_color().gamma_multiply(0.25);
        let step = if size[0].max(size[1]) > 200.0 {
            50.0
        } else {
            10.0
        };
        let mut x = step;
        while x < size[0] {
            painter.vline(
                paper.left() + x * scale,
                paper.y_range(),
                egui::Stroke::new(1.0, grid),
            );
            x += step;
        }
        let mut y = step;
        while y < size[1] {
            painter.hline(
                paper.x_range(),
                paper.bottom() - y * scale,
                egui::Stroke::new(1.0, grid),
            );
            y += step;
        }
        painter.rect_stroke(
            paper,
            0.0,
            egui::Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.6)),
            egui::StrokeKind::Outside,
        );
        let small = egui::FontId::proportional(12.0);
        painter.text(
            paper.center_bottom() + egui::vec2(0.0, 8.0),
            egui::Align2::CENTER_TOP,
            format!("{:.1} mm", size[0]),
            small.clone(),
            visuals.weak_text_color(),
        );
        painter.text(
            paper.left_center() - egui::vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            format!("{:.1}", size[1]),
            small.clone(),
            visuals.weak_text_color(),
        );
        painter.text(
            rect.right_top() + egui::vec2(-10.0, 8.0),
            egui::Align2::RIGHT_TOP,
            format!("grid {step:.0} mm"),
            small,
            visuals.weak_text_color().gamma_multiply(0.7),
        );

        // Mouse.
        let response = ui.interact(
            rect,
            ui.scope_id().with(("drawing", view.label())),
            egui::Sense::click_and_drag(),
        );
        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let nearest_handle = |shape: &Shape, at: egui::Pos2| -> Option<(usize, usize)> {
            let mut best = (HANDLE_REACH, None);
            for (l, outline) in shape.loops.iter().enumerate() {
                for (i, p) in outline.iter().enumerate() {
                    let d = to_screen(*p).distance(at);
                    if d < best.0 {
                        best = (d, Some((l, i)));
                    }
                }
            }
            best.1
        };
        // Nearest place on a line: outline, index to insert at, the point.
        let nearest_edge = |shape: &Shape, at: egui::Pos2| -> Option<(usize, usize, [f32; 2])> {
            let mut best = (EDGE_REACH, None);
            for (l, outline) in shape.loops.iter().enumerate() {
                for i in 0..outline.len() {
                    let (a, b) = (
                        to_screen(outline[i]),
                        to_screen(outline[(i + 1) % outline.len()]),
                    );
                    let ab = b - a;
                    let t = if ab.length_sq() > 0.0 {
                        ((at - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let on = a + ab * t;
                    if on.distance(at) < best.0 {
                        best = (on.distance(at), Some((l, i + 1, from_screen(on))));
                    }
                }
            }
            best.1
        };

        let own_loops = session.bp.shape(view).loops.len();
        let shape_now = all_loops(&session.bp, view);
        let hover_handle = pointer.and_then(|p| nearest_handle(&shape_now, p));
        let hover_edge = if hover_handle.is_none() {
            pointer.and_then(|p| nearest_edge(&shape_now, p))
        } else {
            None
        };

        if response.drag_started() || response.clicked() {
            if let Some((l, i)) = hover_handle {
                if response.drag_started() {
                    session.checkpoint();
                    session.drag = Some((view, l, i));
                }
                session.selected = Some((view, l, i));
            } else if let Some((l, i, p)) = hover_edge {
                session.checkpoint();
                if let Some(points) = loop_mut(&mut session.bp, view, l) {
                    points.insert(i, p);
                }
                session.selected = Some((view, l, i));
                if response.drag_started() {
                    session.drag = Some((view, l, i));
                }
            } else if response.clicked() {
                session.selected = None;
            }
        }
        if let (Some((v, l, i)), Some(at)) = (session.drag, response.interact_pointer_pos()) {
            if v == view && response.dragged() {
                if let Some(p) = loop_mut(&mut session.bp, view, l).and_then(|o| o.get_mut(i)) {
                    *p = from_screen(at);
                }
            }
        }
        if response.drag_stopped() && session.drag.is_some_and(|d| d.0 == view) {
            session.drag = None;
        }
        if response.secondary_clicked() {
            if let Some((l, i)) = hover_handle {
                session.checkpoint();
                session.remove_point((view, l, i));
            }
        }
        if hover_handle.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        } else if hover_edge.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        // The drawing itself.
        let line = egui::Stroke::new(2.0, visuals.selection.bg_fill);
        let hole_line = egui::Stroke::new(2.0, visuals.warn_fg_color);
        let detail_line = egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 200, 120));
        let shape = all_loops(&session.bp, view);
        for (l, outline) in shape.loops.iter().enumerate() {
            let stroke = if l == 0 {
                line
            } else if l < own_loops {
                hole_line
            } else {
                detail_line
            };
            let points: Vec<egui::Pos2> = outline.iter().map(|p| to_screen(*p)).collect();
            painter.add(egui::Shape::closed_line(points.clone(), stroke));
            for (i, at) in points.iter().enumerate() {
                let selected = session.selected == Some((view, l, i));
                let hot = selected || (hover_handle == Some((l, i)) && response.hovered());
                let radius = if hot {
                    5.5
                } else if l < own_loops {
                    3.5
                } else {
                    2.5
                };
                let fill = if selected {
                    visuals.strong_text_color()
                } else {
                    visuals.extreme_bg_color
                };
                painter.circle(*at, radius, fill, egui::Stroke::new(1.5, stroke.color));
            }
            if l >= own_loops {
                // Number it, to match the list in the panel.
                let n = points.len() as f32;
                let mid = points
                    .iter()
                    .fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2())
                    / n;
                painter.text(
                    mid.to_pos2(),
                    egui::Align2::CENTER_CENTER,
                    l - own_loops + 1,
                    egui::FontId::proportional(12.0),
                    stroke.color,
                );
            }
        }
        if let (Some((_, _, p)), true) = (hover_edge, response.hovered()) {
            painter.circle_stroke(
                to_screen(p),
                4.0,
                egui::Stroke::new(1.0, visuals.strong_text_color()),
            );
        }
    }
}
