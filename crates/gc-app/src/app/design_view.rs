//! The design screen: the part as a list of steps (extrude a drawing,
//! drill a hole, turn a profile, hollow out), each with sizes that can be
//! numbers or formulas, a flat drawing to drag figures around in, and the
//! solid rebuilt live next to it.

use super::icons;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui;
use gc_kernel::{Bounds, Cancel, Mesh};
use gc_model::{
    eval, name_problem, Axis, Body, Edge, Env, Feature, Head, Kind2, Model, Num, Op, Open, Place,
    Param, Pattern, Plane, Resolved, Shape2, SCREWS,
};

use super::slicing::{self, find_slicer};
use super::{App, DialogPurpose};

/// Density used for the weight shown (PLA).
const DENSITY: f64 = 1.24;
const HANDLE_REACH: f32 = 11.0;

/// A finished background build of the solid.
struct Built {
    model: Model,
    mesh: Mesh,
    /// The part cut open, when that is what the screen shows.
    opened: Option<Mesh>,
    /// Which way every triangle of the mesh on screen faces.
    normals: Vec<[f32; 3]>,
    cut: Option<f32>,
    problems: Vec<Option<String>>,
    bounds: Option<Bounds>,
    /// One per thing shown beside the part.
    beside: Vec<BesideBuilt>,
}

/// A thing beside the part as built: its surface with the way every
/// triangle faces, what is wrong with it, and where it is in the part's
/// way (mm³ of overlap and the box around it).
#[derive(Default)]
struct BesideBuilt {
    surface: Option<(Mesh, Vec<[f32; 3]>)>,
    problem: Option<String>,
    clash: Option<(f64, Bounds)>,
    /// What it is in the way of: the part, or the name of another thing
    /// beside it.
    clash_with: Option<String>,
}

/// What the list says about a thing beside the part.
#[derive(Clone, Default)]
struct BesideState {
    problem: Option<String>,
    clash: Option<(f64, Bounds)>,
    clash_with: Option<String>,
}

/// Less overlap than this (mm³) is two faces touching, not a clash.
const CLASH_FROM: f64 = 1.0;

fn box_of(mesh: &Mesh) -> Option<Bounds> {
    let first = *mesh.vertices.first()?;
    let mut b = Bounds { lo: first, hi: first };
    for v in &mesh.vertices {
        for k in 0..3 {
            b.lo[k] = b.lo[k].min(v[k]);
            b.hi[k] = b.hi[k].max(v[k]);
        }
    }
    Some(b)
}

/// Build what stands beside the part and find where it is in the way.
/// `None` when cancelled.
fn build_beside(model: &Model, part: &gc_kernel::Solid, stop: &Cancel) -> Option<Vec<BesideBuilt>> {
    let mut out = Vec::with_capacity(model.beside.len());
    // The ones built before this one, to find two of them in each
    // other's way.
    let mut earlier: Vec<(&gc_model::Beside, gc_kernel::Solid)> = Vec::new();
    for (entry, built) in model.beside.iter().zip(gc_kernel::beside(model)) {
        let mut one = BesideBuilt::default();
        match built {
            None => {}
            Some(Err(problem)) => one.problem = Some(problem),
            Some(Ok(other)) => {
                let mesh = gc_kernel::mesh(&other, 0.0, stop)?;
                let normals = gc_kernel::surface_normals(&other, &mesh);
                one.surface = Some((mesh, normals));
                let common = part.overlap(&other);
                if !entry.may_touch && !common.is_empty() {
                    let common = gc_kernel::mesh(&common, 0.0, stop)?;
                    let volume = common.volume();
                    if volume >= CLASH_FROM {
                        one.clash = box_of(&common).map(|b| (volume, b));
                    }
                }
                for (before, solid) in &earlier {
                    let common = solid.overlap(&other);
                    if one.clash.is_some() || entry.may_touch || before.may_touch || common.is_empty() {
                        continue;
                    }
                    let common = gc_kernel::mesh(&common, 0.0, stop)?;
                    let volume = common.volume();
                    if volume >= CLASH_FROM {
                        one.clash = box_of(&common).map(|b| (volume, b));
                        one.clash_with = Some(before.name.clone());
                    }
                }
                earlier.push((entry, other));
            }
        }
        out.push(one);
    }
    Some(out)
}

struct Building {
    rx: Receiver<Built>,
    cancel: Cancel,
}

/// What a run of changes belongs to; one undo step per run.
#[derive(Clone, Copy, PartialEq)]
enum Run {
    Field(egui::Id),
    Drag,
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    /// The whole figure, with where it was taken hold of relative to its
    /// anchor point.
    Move { shape: usize, offset: [f32; 2] },
    Handle { shape: usize, handle: usize },
    Pan,
}

/// What to do once a question about unsaved changes is answered.
#[derive(Clone, Copy, PartialEq)]
pub enum Leaving {
    Close,
    CloseWindow,
}

/// Where the work is: making the shape, or laying it on the bed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Design,
    Bed,
}

/// What is known about the part as it lies on the bed.
pub(super) struct LaidNote {
    pub size: [f32; 3],
    pub problem: Option<String>,
    pub hangs: f64,
    pub rests: f64,
    pub turned: bool,
}

/// The triangles of what goes on the bed, laid as they will be printed
/// and coloured for the screen: blue, or red when it cannot be printed so.
pub(super) fn bed_picture(triangles: Vec<[[f32; 3]; 3]>, s: &slicing::SliceSettings, bed: gc_view::Bed) -> (Vec<[[f32; 3]; 3]>, Vec<[u8; 4]>, LaidNote) {
    let laid = slicing::laid_out(triangles, s, bed);
    let base = if laid.problem.is_some() { [235.0, 84.0, 70.0] } else { [84.0, 158.0, 228.0] };
    let colors: Vec<[u8; 4]> = laid
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(glam::Vec3::from);
            let across = (b - a).cross(c - a);
            // (A sliver has no way it faces worth shading by.)
            let long = (b - a).length_squared().max((c - b).length_squared()).max((a - c).length_squared());
            let n = if across.length() < 0.02 * long { glam::Vec3::Z * 0.6 } else { across.normalize_or_zero() };
            let shade = (0.62 + 0.30 * n.z + 0.10 * n.x + 0.05 * n.y).clamp(0.2, 1.0);
            [(base[0] * shade) as u8, (base[1] * shade) as u8, (base[2] * shade) as u8, 255]
        })
        .collect();
    let note = LaidNote { size: laid.size, problem: laid.problem, hangs: laid.hangs, rests: laid.rests, turned: laid.turned };
    (laid.triangles, colors, note)
}

pub struct Session {
    pub model: Model,
    pub stage: Stage,
    /// What the bed on screen was laid out from.
    bed_shown: Option<(u64, slicing::SliceSettings, Vec<PathBuf>)>,
    laid: Option<LaidNote>,
    /// Counts the shapes built, to know when the bed is out of date.
    mesh_version: u64,
    /// The G-code file this design was opened from or last saved to.
    pub path: Option<PathBuf>,
    pub dirty: bool,
    undo: Vec<Model>,
    redo: Vec<Model>,
    run: Option<Run>,
    /// The selected step.
    pub selected: Option<usize>,
    /// The selected figure in its drawing.
    figure: Option<usize>,
    pub show_drawing: bool,
    resolved: Resolved,
    /// The model the solid on screen was built from.
    shown: Option<Model>,
    building: Option<Building>,
    problems: Vec<Option<String>>,
    bounds: Option<Bounds>,
    mesh: Mesh,
    fit_when_built: bool,
    /// mm² of the part that hangs in the air.
    overhang: f32,
    /// The design as last written to the recovery file, and when.
    kept: Option<Model>,
    kept_at: std::time::Instant,
    /// Look inside: the front is cut away up to this part of the depth.
    pub cut: Option<f32>,
    shown_cut: Option<f32>,
    /// The drawing's view: the point in its middle and pixels per mm.
    view: Option<([f32; 2], f32)>,
    view_for: Option<usize>,
    grab: Option<Grab>,
    /// A name being typed for a named size, kept apart until it is done.
    renaming: Option<(usize, String)>,
    slicing: Option<Receiver<Result<PathBuf, String>>>,
    slicer: Option<PathBuf>,
    pub leaving: Option<Leaving>,
    /// What is known about each thing shown beside the part.
    beside: Vec<BesideState>,
    /// The one whose place is being typed.
    beside_open: Option<usize>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(b) = &self.building {
            b.cancel.cancel();
        }
    }
}

impl Session {
    pub fn new(model: Model, path: Option<PathBuf>) -> Self {
        let resolved = model.resolve();
        let selected = (!model.features.is_empty()).then_some(0);
        Session {
            model,
            stage: Stage::Design,
            bed_shown: None,
            laid: None,
            mesh_version: 0,
            path,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            selected,
            figure: None,
            show_drawing: true,
            resolved,
            shown: None,
            building: None,
            problems: Vec::new(),
            bounds: None,
            mesh: Mesh::default(),
            fit_when_built: true,
            overhang: 0.0,
            kept: None,
            kept_at: std::time::Instant::now(),
            cut: None,
            shown_cut: None,
            view: None,
            view_for: None,
            grab: None,
            renaming: None,
            slicing: None,
            slicer: find_slicer(),
            leaving: None,
            beside: Vec::new(),
            beside_open: None,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn after_history(&mut self) {
        self.dirty = true;
        self.run = None;
        self.figure = None;
        self.renaming = None;
        if self.selected.is_some_and(|i| i >= self.model.features.len()) {
            self.selected = self.model.features.len().checked_sub(1);
        }
    }

    pub fn undo(&mut self) {
        if let Some(old) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.model, old));
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(new) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.model, new));
            self.after_history();
        }
    }

    /// Record what changed this frame. Typing in one field, or one drag,
    /// is a single undo step.
    fn commit(&mut self, before: Model, focus: Option<egui::Id>) {
        let run = if self.grab.is_some() {
            Some(Run::Drag)
        } else {
            focus.map(Run::Field)
        };
        if self.model == before {
            if run.is_none() {
                self.run = None;
            }
            return;
        }
        if run.is_none() || run != self.run {
            self.undo.push(before);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.run = run;
        self.redo.clear();
        self.dirty = true;
    }

    pub fn is_slicing(&self) -> bool {
        self.slicing.is_some()
    }

    /// True when the solid on screen is the one the model describes.
    pub fn is_current(&self) -> bool {
        self.shown.as_ref() == Some(&self.model) && self.shown_cut == self.cut
    }

    pub fn summary(&self) -> String {
        let size = self.bounds.map(|b| b.size()).unwrap_or([0.0; 3]);
        let broken = self.problems.iter().flatten().count();
        format!(
            "{} steps ({broken} with a problem), {:.1} x {:.1} x {:.1} mm, {:.2} cm3, {} triangles",
            self.model.features.len(),
            size[0],
            size[1],
            size[2],
            self.mesh.volume() / 1000.0,
            self.mesh.triangles.len()
        )
    }

    /// Give a named size a new formula (used by the self-test).
    pub fn set_param(&mut self, name: &str, value: &str) -> Result<(), String> {
        let before = self.model.clone();
        let param = self
            .model
            .params
            .iter_mut()
            .find(|p| p.name == name)
            .ok_or_else(|| format!("the design has no size called {name}"))?;
        param.value = Num::from(value);
        self.commit(before, None);
        Ok(())
    }

    pub fn select(&mut self, step: usize) {
        if step < self.model.features.len() {
            self.selected = Some(step);
            self.figure = None;
        }
    }
}

fn short(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    format!("{rounded}")
}

/// A size field: what was typed and, for a formula, what it comes to.
fn num_field(ui: &mut egui::Ui, n: &mut Num, env: &Env) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let value = eval(&n.0, env);
        let mut edit = egui::TextEdit::singleline(&mut n.0).desired_width(92.0);
        if value.is_err() {
            edit = edit.text_color(ui.visuals().error_fg_color);
        }
        let response = ui.add(edit);
        match value {
            Ok(v) => {
                if n.0.trim().parse::<f64>().is_err() {
                    ui.weak(format!("= {}", short(v)));
                }
            }
            Err(e) => {
                response.on_hover_text(&e);
                ui.colored_label(ui.visuals().error_fg_color, "?")
                    .on_hover_text(e);
            }
        }
    });
}

fn row(ui: &mut egui::Ui, label: &str, n: &mut Num, env: &Env) {
    ui.label(label);
    num_field(ui, n, env);
    ui.end_row();
}

fn row_tip(ui: &mut egui::Ui, label: &str, tip: &str, n: &mut Num, env: &Env) {
    ui.label(label).on_hover_text(tip);
    num_field(ui, n, env);
    ui.end_row();
}

/// Replace the name `old` by `new` wherever a formula uses it.
fn rename_in(text: &str, old: &str, new: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            out.push_str(if word == old { new } else { &word });
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn rename_param(model: &mut Model, index: usize, new: &str) {
    let old = model.params[index].name.clone();
    model.params[index].name = new.to_string();
    for p in model.params.iter_mut().skip(index + 1) {
        p.value.0 = rename_in(&p.value.0, &old, new);
    }
    for feature in &mut model.features {
        if let Ok(renamed) = feature.map(&mut |n: &Num| Ok(Num(rename_in(&n.0, &old, new)))) {
            *feature = renamed;
        }
    }
}

// ---- figures in a drawing ---------------------------------------------------

/// The point a figure is moved by.
fn anchor(shape: &Shape2<f32>) -> [f32; 2] {
    match &shape.kind {
        Kind2::Rect { x, y, .. } | Kind2::Circle { x, y, .. } | Kind2::Ngon { x, y, .. } => {
            [*x, *y]
        }
        Kind2::Slot { x1, y1, .. } => [*x1, *y1],
        Kind2::Poly { points } => points.first().copied().unwrap_or([0.0; 2]),
    }
}

/// Points to drag to change a figure's size or form.
fn handles(shape: &Shape2<f32>) -> Vec<[f32; 2]> {
    match &shape.kind {
        Kind2::Rect { x, y, w, h, .. } => vec![[x + w / 2.0, y + h / 2.0]],
        Kind2::Circle { x, y, d } => vec![[x + d / 2.0, *y]],
        Kind2::Ngon { x, y, d, .. } => vec![[*x, y - d / 2.0]],
        Kind2::Slot { x1, y1, x2, y2, w } => {
            let (dx, dy) = (x2 - x1, y2 - y1);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (nx, ny) = (-dy / len, dx / len);
            vec![
                [*x1, *y1],
                [*x2, *y2],
                [
                    (x1 + x2) / 2.0 + nx * w / 2.0,
                    (y1 + y2) / 2.0 + ny * w / 2.0,
                ],
            ]
        }
        Kind2::Poly { points } => points.clone(),
    }
}

fn move_figure(shape: &mut Shape2<Num>, now: &Shape2<f32>, by: [f32; 2]) {
    match (&mut shape.kind, &now.kind) {
        (Kind2::Rect { x, y, .. }, Kind2::Rect { x: ox, y: oy, .. })
        | (Kind2::Circle { x, y, .. }, Kind2::Circle { x: ox, y: oy, .. })
        | (Kind2::Ngon { x, y, .. }, Kind2::Ngon { x: ox, y: oy, .. }) => {
            *x = Num::of(ox + by[0]);
            *y = Num::of(oy + by[1]);
        }
        (
            Kind2::Slot { x1, y1, x2, y2, .. },
            Kind2::Slot {
                x1: a,
                y1: b,
                x2: c,
                y2: d,
                ..
            },
        ) => {
            *x1 = Num::of(a + by[0]);
            *y1 = Num::of(b + by[1]);
            *x2 = Num::of(c + by[0]);
            *y2 = Num::of(d + by[1]);
        }
        (Kind2::Poly { points }, _) => {
            for p in points {
                p[0] += by[0];
                p[1] += by[1];
            }
        }
        _ => {}
    }
}

fn drag_handle(shape: &mut Shape2<Num>, now: &Shape2<f32>, handle: usize, to: [f32; 2]) {
    match (&mut shape.kind, &now.kind) {
        (Kind2::Rect { w, h, .. }, Kind2::Rect { x, y, .. }) => {
            *w = Num::of(((to[0] - x) * 2.0).max(0.5));
            *h = Num::of(((to[1] - y) * 2.0).max(0.5));
        }
        (Kind2::Circle { d, .. }, Kind2::Circle { x, y, .. })
        | (Kind2::Ngon { d, .. }, Kind2::Ngon { x, y, .. }) => {
            let r = ((to[0] - x).powi(2) + (to[1] - y).powi(2)).sqrt();
            *d = Num::of((r * 2.0).max(0.5));
        }
        (
            Kind2::Slot { x1, y1, x2, y2, w },
            Kind2::Slot {
                x1: a,
                y1: b,
                x2: c,
                y2: d,
                ..
            },
        ) => match handle {
            0 => {
                *x1 = Num::of(to[0]);
                *y1 = Num::of(to[1]);
            }
            1 => {
                *x2 = Num::of(to[0]);
                *y2 = Num::of(to[1]);
            }
            _ => {
                let (dx, dy) = (c - a, d - b);
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                let across = ((to[0] - a) * -dy + (to[1] - b) * dx) / len;
                *w = Num::of((across.abs() * 2.0).max(0.5));
            }
        },
        (Kind2::Poly { points }, _) => {
            if let Some(p) = points.get_mut(handle) {
                *p = to;
            }
        }
        _ => {}
    }
}

fn inside(outline: &[[f32; 2]], p: [f32; 2]) -> bool {
    let n = outline.len();
    let mut hit = false;
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            hit = !hit;
        }
    }
    hit
}

fn new_figure(kind: &str, at: [f32; 2], size: f32) -> Shape2<Num> {
    let n = Num::of;
    let kind = match kind {
        "circle" => Kind2::Circle {
            x: n(at[0]),
            y: n(at[1]),
            d: n(size),
        },
        "slot" => Kind2::Slot {
            x1: n(at[0] - size / 2.0),
            y1: n(at[1]),
            x2: n(at[0] + size / 2.0),
            y2: n(at[1]),
            w: n((size / 3.0).max(1.0)),
        },
        "hexagon" => Kind2::Ngon {
            x: n(at[0]),
            y: n(at[1]),
            d: n(size),
            sides: 6,
        },
        "outline" => {
            let h = size / 2.0;
            Kind2::Poly {
                points: vec![
                    [at[0] - h, at[1] - h],
                    [at[0] + h, at[1] - h],
                    [at[0] + h, at[1] + h],
                    [at[0] - h, at[1] + h],
                ],
            }
        }
        _ => Kind2::Rect {
            x: n(at[0]),
            y: n(at[1]),
            w: n(size),
            h: n(size),
            r: n(0.0),
        },
    };
    Shape2 { hole: false, kind }
}

fn combo<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    choices: &[(T, &str)],
) {
    let current = choices
        .iter()
        .find(|(v, _)| v == value)
        .map_or("", |(_, label)| label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(170.0)
        .show_ui(ui, |ui| {
            for (v, label) in choices {
                ui.selectable_value(value, *v, *label);
            }
        });
}

fn across_labels(axis: Axis) -> [&'static str; 2] {
    match axis {
        Axis::X => ["Y position", "Z position"],
        Axis::Y => ["X position", "Z position"],
        Axis::Z => ["X position", "Y position"],
    }
}

const AXES: [(Axis, &str); 3] = [
    (Axis::Z, "Upright (Z)"),
    (Axis::X, "Left to right (X)"),
    (Axis::Y, "Front to back (Y)"),
];

impl App {
    pub(super) fn enter_design(&mut self, session: Session) {
        if self.blueprint.is_some() {
            self.leave_blueprint();
        }
        self.playing = false;
        self.error = None;
        self.design = Some(session);
        // A new part goes on the printer's bed, whatever bed the open
        // file was sliced for.
        self.bed = gc_view::Bed {
            min: [0.0, 0.0],
            max: [self.settings.bed[0], self.settings.bed[1]],
            height: self.settings.bed[2],
        };
        self.bed_dark = None;
        self.generation += 1;
    }

    /// Unsaved work is written here every few seconds, and offered again
    /// when the program is started after a crash or a power cut.
    pub(super) fn recovery_path() -> PathBuf {
        eframe::storage_dir("gcode-cad")
            .unwrap_or_else(std::env::temp_dir)
            .join("unsaved-design.gcode")
    }

    /// Bring back a design that was never saved, if there is one.
    pub(super) fn recover_design(&mut self) {
        let path = Self::recovery_path();
        let Ok(text) = std::fs::read(&path) else {
            return;
        };
        if let Some(model) = gc_model::extract(&text) {
            let mut session = Session::new(model, None);
            session.dirty = true;
            self.enter_design(session);
            self.say("Brought back the design you had not saved yet");
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }

    /// Keep unsaved work safe: written at most every five seconds, removed
    /// once the design is saved.
    fn keep_design_safe(&mut self) {
        if self.ephemeral {
            return;
        }
        let Some(session) = &mut self.design else {
            return;
        };
        let path = Self::recovery_path();
        if !session.dirty {
            if session.kept.take().is_some() {
                let _ = std::fs::remove_file(&path);
            }
            return;
        }
        if session.kept.as_ref() == Some(&session.model)
            || session.kept_at.elapsed() < std::time::Duration::from_secs(5)
        {
            return;
        }
        session.kept_at = std::time::Instant::now();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = format!(
            "; gcode-cad design \"{}\": not saved yet\n{}",
            session.model.name,
            gc_model::embed(&session.model)
        );
        if crate::document::write_atomically(&path, text.as_bytes()).is_ok() {
            session.kept = Some(session.model.clone());
        }
    }

    pub(super) fn leave_design(&mut self) {
        if !self.ephemeral && self.design.is_some() {
            // Left on purpose (saved, or the changes were given up).
            let _ = std::fs::remove_file(Self::recovery_path());
        }
        self.design = None;
        self.update_bed();
        self.renderer.set_mesh(&[], &[]);
        self.pending_fit = true;
        self.generation += 1;
    }

    /// Start a new design: a plain block, or the example part with that
    /// name ("example" is the bracket).
    pub(super) fn new_design(&mut self, example: Option<&str>) {
        let wanted = example.map(|e| e.replace('-', " "));
        let found = wanted.as_deref().and_then(|w| {
            gc_model::showcase::all()
                .into_iter()
                .find(|m| m.name == w || (w == "example" && m.name == "bracket"))
        });
        let example = found.is_some();
        let model = found.unwrap_or_else(|| {
            let mut model = Model::new("part");
            model.features.push(Feature::block("Block", 40.0, 30.0, 10.0));
            model
        });
        let mut session = Session::new(model, None);
        session.dirty = !example;
        self.enter_design(session);
    }

    /// The part on screen and where it stands on the bed, for painting on it.
    pub(super) fn design_solid(&self) -> Option<(&gc_blueprint::Mesh, glam::Vec3)> {
        let centre = self.bed_centre();
        let session = self.design.as_ref()?;
        Some((&session.mesh, glam::Vec3::new(centre[0], centre[1], 0.0)))
    }

    fn bed_centre(&self) -> [f32; 2] {
        [
            (self.bed.min[0] + self.bed.max[0]) / 2.0,
            (self.bed.min[1] + self.bed.max[1]) / 2.0,
        ]
    }

    /// Box of the solid as it stands on the bed.
    pub(super) fn design_bounds(&self) -> Option<(glam::Vec3, glam::Vec3)> {
        let session = self.design.as_ref()?;
        // (On the bed, the whole bed with what stands on it.)
        if session.stage == Stage::Bed {
            let high = session.laid.as_ref().map_or(10.0, |l| l.size[2]).max(10.0);
            return Some((
                glam::Vec3::new(self.bed.min[0], self.bed.min[1], 0.0),
                glam::Vec3::new(self.bed.max[0], self.bed.max[1], high),
            ));
        }
        let b = session.bounds?;
        let c = self.bed_centre();
        Some((
            glam::Vec3::new(b.lo[0] + c[0], b.lo[1] + c[1], b.lo[2]),
            glam::Vec3::new(b.hi[0] + c[0], b.hi[1] + c[1], b.hi[2]),
        ))
    }

    /// Keep the solid on screen up to date: one build at a time in the
    /// background, and another as soon as it is done if the model moved on.
    fn refresh_design(&mut self, ctx: &egui::Context) {
        self.keep_design_safe();
        let centre = self.bed_centre();
        let Some(session) = &mut self.design else {
            return;
        };
        if let Some(building) = &session.building {
            match building.rx.try_recv() {
                Ok(built) => {
                    session.building = None;
                    // A mistake that leaves no part at all: the last good
                    // shape stays on screen, greyed, so it is plain what
                    // is being repaired.
                    if built.mesh.triangles.is_empty()
                        && built.problems.iter().any(Option::is_some)
                        && !self.solid_shown.0.is_empty()
                    {
                        for colour in &mut self.solid_shown.1 {
                            let grey = ((colour[0] as u32 + colour[1] as u32 + colour[2] as u32) / 3) as u8;
                            let grey = grey / 2 + 40;
                            *colour = [grey, grey, grey, 255];
                        }
                        self.renderer.set_mesh(&self.solid_shown.0, &self.solid_shown.1);
                        self.painted_shown = None;
                        self.generation += 1;
                        session.problems = built.problems;
                        session.beside = Vec::new();
                        session.shown = Some(built.model);
                        session.shown_cut = built.cut;
                        return;
                    }
                    let mesh = built.opened.as_ref().unwrap_or(&built.mesh);
                    let mut triangles = Vec::with_capacity(mesh.triangles.len());
                    let mut colors = Vec::with_capacity(mesh.triangles.len());
                    for (t, n) in built.normals.iter().enumerate() {
                        let shade =
                            (0.62 + 0.30 * n[2] + 0.10 * n[0] + 0.05 * n[1]).clamp(0.2, 1.0);
                        colors.push([
                            (84.0 * shade) as u8,
                            (158.0 * shade) as u8,
                            (228.0 * shade) as u8,
                            255,
                        ]);
                        triangles.push(
                            mesh.corners(t)
                                .map(|p| [p[0] + centre[0], p[1] + centre[1], p[2]]),
                        );
                    }
                    // Where something is in the way, both it and the part
                    // are shown red.
                    let clashes: Vec<Bounds> = built
                        .beside
                        .iter()
                        .filter_map(|b| b.clash.map(|(_, at)| at))
                        .collect();
                    let in_clash = |t: &[[f32; 3]; 3]| {
                        let mid = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                        clashes
                            .iter()
                            .any(|b| (0..3).all(|k| mid[k] > b.lo[k] - 0.3 && mid[k] < b.hi[k] + 0.3))
                    };
                    if !clashes.is_empty() {
                        for (t, colour) in mesh.triangles.iter().enumerate().map(|(t, _)| t).zip(colors.iter_mut()) {
                            if in_clash(&mesh.corners(t)) {
                                let shade = colour[2] as f32 / 228.0;
                                *colour = [(235.0 * shade) as u8, (70.0 * shade) as u8, (60.0 * shade) as u8, 255];
                            }
                        }
                    }
                    for one in &built.beside {
                        let Some((other, normals)) = &one.surface else {
                            continue;
                        };
                        for (t, n) in normals.iter().enumerate() {
                            let corners = other.corners(t);
                            let shade =
                                (0.62 + 0.30 * n[2] + 0.10 * n[0] + 0.05 * n[1]).clamp(0.2, 1.0);
                            // Grey, or red when it is in the way of something.
                            let base = if one.clash.is_some() {
                                [235.0, 96.0, 82.0]
                            } else {
                                [176.0, 178.0, 186.0]
                            };
                            colors.push([
                                (base[0] * shade) as u8,
                                (base[1] * shade) as u8,
                                (base[2] * shade) as u8,
                                255,
                            ]);
                            triangles.push(corners.map(|p| [p[0] + centre[0], p[1] + centre[1], p[2]]));
                        }
                    }
                    session.beside = built
                        .beside
                        .iter()
                        .map(|b| BesideState {
                            problem: b.problem.clone(),
                            clash: b.clash,
                            clash_with: b.clash_with.clone(),
                        })
                        .collect();
                    self.renderer.set_mesh(&triangles, &colors);
                    (self.solid_shown, self.painted_shown) = ((triangles, colors), None);
                    self.generation += 1;
                    session.problems = built.problems;
                    session.bounds = built.bounds;
                    session.overhang = built.mesh.overhang_area();
                    session.mesh = built.mesh;
                    session.mesh_version += 1;
                    session.shown = Some(built.model);
                    session.shown_cut = built.cut;
                    if session.fit_when_built {
                        session.fit_when_built = false;
                        self.pending_fit = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                    return;
                }
                Err(_) => session.building = None,
            }
        }
        if session.is_current() {
            return;
        }
        let model = session.model.clone();
        let cut = session.cut;
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Cancel::new();
        let (stop, wake) = (cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let solid = gc_kernel::build(&model.resolve());
            if let Some(mesh) = gc_kernel::mesh(&solid, 0.0, &stop) {
                let opened_solid = cut.map(|c| solid.cut_open(c));
                let opened = opened_solid
                    .as_ref()
                    .and_then(|s| gc_kernel::mesh(s, 0.0, &stop));
                let normals = match (&opened_solid, &opened) {
                    (Some(s), Some(m)) => gc_kernel::surface_normals(s, m),
                    _ => gc_kernel::surface_normals(&solid, &mesh),
                };
                if let Some(beside) = build_beside(&model, &solid, &stop) {
                    let _ = tx.send(Built {
                        model,
                        mesh,
                        opened,
                        normals,
                        cut,
                        problems: solid.problems,
                        bounds: solid.bounds,
                        beside,
                    });
                }
            }
            wake.request_repaint();
        });
        session.building = Some(Building { rx, cancel });
    }

    /// On the bed: the part shown as it will be printed, with its copies
    /// and the other parts, instead of as it was designed.
    fn refresh_bed(&mut self) {
        let (bed, s) = (self.bed, self.settings.slice);
        let Some(session) = &mut self.design else {
            return;
        };
        if session.stage != Stage::Bed {
            // Back to the design: the shape as it was made, built again.
            if session.bed_shown.take().is_some() {
                session.shown = None;
                session.laid = None;
            }
            return;
        }
        if session.building.is_some() || !session.is_current() {
            return;
        }
        let key = (session.mesh_version, s, slicing::plate());
        if session.bed_shown.as_ref() == Some(&key) {
            return;
        }
        let first = session.bed_shown.is_none();
        let triangles = (0..session.mesh.triangles.len()).map(|t| session.mesh.corners(t)).collect();
        let (triangles, colors, note) = bed_picture(triangles, &s, bed);
        self.renderer.set_mesh(&triangles, &colors);
        session.laid = Some(note);
        (self.solid_shown, self.painted_shown) = ((triangles, colors), None);
        self.generation += 1;
        session.bed_shown = Some(key);
        if first {
            self.pending_fit = true;
        }
    }

    /// How the part lies on the bed and what is printed with it: the
    /// same in the designer and beside a blueprint.
    pub(super) fn bed_controls(ui: &mut egui::Ui, s: &mut slicing::SliceSettings, laid: Option<&LaidNote>, bed: gc_view::Bed, name: &str, has_part: bool) -> Option<slicing::ProfileAction> {
        let mut action = None;
        ui.add_space(4.0);
        super::help::heading(ui, "On the bed", "The part as it will be printed. Change how it lies until nothing is red and as little as can be hangs in the air.");
        if let Some(laid) = laid {
            ui.label(format!(
                "{:.0} × {:.0} × {:.0} mm on a bed of {:.0} × {:.0} mm",
                laid.size[0],
                laid.size[1],
                laid.size[2],
                bed.max[0] - bed.min[0],
                bed.max[1] - bed.min[1]
            ));
            if let Some(problem) = &laid.problem {
                ui.colored_label(ui.visuals().error_fg_color, format!("It does not fit. {problem}"));
            }
            if laid.problem.is_none() && laid.rests < 30.0 {
                ui.colored_label(ui.visuals().warn_fg_color, "Little of it touches the bed")
                    .on_hover_text("A part that stands on a small foot comes loose easily. Lay it on a bigger side, or give it a brim in the print settings below.");
            }
            if laid.turned {
                ui.weak("Turned onto its best side.");
            }
        } else if !has_part {
            ui.weak("There is no part yet.");
        }
        ui.add_space(6.0);
        egui::Grid::new("bed-lie").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Lying on");
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!s.best_side, |ui| {
                    egui::ComboBox::from_id_salt("bed-side-down").width(150.0).selected_text(slicing::SIDES[s.side_down.min(11) as usize]).show_ui(ui, |ui| {
                        for (n, side) in slicing::SIDES.iter().enumerate() {
                            ui.selectable_value(&mut s.side_down, n as u8, *side);
                        }
                    });
                });
            });
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut s.best_side, "Pick the best side for me").on_hover_text("The part is turned onto the side on which the least hangs in the air and the most rests on the bed, when that is clearly better.");
            ui.end_row();
            ui.label("Turned");
            ui.horizontal(|ui| {
                if ui.button("⟲ 90°").on_hover_text("A quarter turn to the left, seen from above").clicked() {
                    s.turn = (s.turn + 90.0).rem_euclid(360.0);
                }
                if ui.button("⟳ 90°").on_hover_text("A quarter turn to the right, seen from above").clicked() {
                    s.turn = (s.turn - 90.0).rem_euclid(360.0);
                }
                ui.add(egui::DragValue::new(&mut s.turn).speed(1.0).range(-360.0..=360.0).suffix("°")).on_hover_text("Any angle. A long part can fit corner to corner at 45°.");
            });
            ui.end_row();
            ui.label("Size");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.size).speed(0.5).range(1.0..=10000.0).suffix(" %")).on_hover_text("The whole part bigger or smaller: 200 % is twice as long, wide and high.");
                ui.checkbox(&mut s.mirror, "Mirrored").on_hover_text("The mirror image: a left-hand piece from a right-hand one.");
            });
            ui.end_row();
        });
        ui.add_space(10.0);

        // ---- what is printed ----
        super::help::heading(ui, "Printed together", "Everything in this list is printed in one go. Untick a part to leave it out this time.");
        ui.horizontal(|ui| {
            let mut on = true;
            ui.add_enabled(false, egui::Checkbox::without_text(&mut on));
            ui.label(if name.trim().is_empty() { "This part" } else { name.trim() });
            ui.add(egui::DragValue::new(&mut s.copies).speed(0.1).range(1..=100).prefix("× ")).on_hover_text("So many of it side by side, in one print.");
        });
        let name_of = |path: &Path| path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let mut change: Option<(usize, bool, bool)> = None;
        for (off, list) in [(false, slicing::plate()), (true, slicing::plate_off())] {
            for (n, path) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = !off;
                    if ui.add(egui::Checkbox::without_text(&mut on)).on_hover_text("Printed this time or left out").changed() {
                        change = Some((n, off, false));
                    }
                    if off {
                        ui.weak(name_of(path));
                    } else {
                        ui.label(name_of(path));
                    }
                    if icons::button(ui, "x").on_hover_text("Take it out of the list").clicked() {
                        change = Some((n, off, true));
                    }
                });
            }
        }
        match change {
            Some((n, off, true)) => slicing::plate_remove(n, off),
            Some((n, true, false)) => slicing::plate_switch_on(n),
            Some((n, false, false)) => slicing::plate_switch_off(n),
            None => {}
        }
        if ui.button("Add a part…").on_hover_text("An STL file: printed beside this part, in the same print and with the same settings.").clicked() {
            action = Some(slicing::ProfileAction::AddPart);
        }
        ui.add_space(12.0);

        action
    }

    /// Left column on the bed: how the part lies, what is printed with
    /// it, and the print settings.
    fn design_bed_left(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.design.take() else {
            return;
        };
        let bed = self.bed;
        if let Some(action) = Self::bed_controls(ui, &mut self.settings.slice, session.laid.as_ref(), bed, &session.model.name, !session.mesh.triangles.is_empty()) {
            self.profile_action = Some(action);
        }
        // ---- print settings ----
        ui.heading("Print settings");
        if session.slicer.is_none() {
            self.settings.slice.own = true;
        }
        // (What hangs and how big it is: as it lies now, not as designed.)
        let (hangs, size) = match &session.laid {
            Some(laid) => (laid.hangs as f32, laid.size),
            None => (session.overhang, session.bounds.map_or([0.0; 3], |b| b.size())),
        };
        if let Some(action) = slicing::settings_ui(ui, &mut self.settings.slice, hangs, size) {
            self.profile_action = Some(action);
        }
        super::help::guide(ui, format!("Sliced by {}. The file remembers this design: open it later and click Edit design.", if self.settings.slice.own { "gcode-cad's own slicer" } else { "PrusaSlicer" }));
        self.design = Some(session);
    }

    /// Show the design stored in another file beside this part.
    pub(super) fn design_add_beside(&mut self, path: &Path) {
        let Some(session) = &mut self.design else {
            return;
        };
        let found = std::fs::read(path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))
            .and_then(|bytes| {
                gc_model::extract(&bytes).ok_or_else(|| {
                    format!(
                        "{} holds no design made here, so it cannot be shown beside the part",
                        path.display()
                    )
                })
            });
        match found {
            Ok(other) => {
                let before = session.model.clone();
                let name = other.name.clone();
                session.model.beside.push(gc_model::Beside::part(other));
                session.beside_open = Some(session.model.beside.len() - 1);
                session.commit(before, None);
                self.say(format!("\"{name}\" is shown beside the part"));
            }
            Err(why) => self.error = Some(why),
        }
    }

    pub(super) fn design_export_stl(&mut self, path: &Path) {
        let Some(session) = &self.design else {
            return;
        };
        let path = if path.extension().is_none() {
            path.with_extension("stl")
        } else {
            path.to_path_buf()
        };
        let solid = gc_kernel::build(&session.model.resolve());
        let Some(mesh) = gc_kernel::mesh(&solid, fine_cell(solid.bounds), &Cancel::new()) else {
            return;
        };
        if mesh.triangles.is_empty() {
            self.error = Some("There is no part to save yet".into());
            return;
        }
        match crate::document::write_atomically(&path, &mesh.to_stl([0.0; 3])) {
            Ok(()) => self.say(format!("Saved {}", path.display())),
            Err(e) => self.error = Some(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// Save only the design, in a G-code file without any moves yet.
    pub(super) fn design_save_only(&mut self, path: &Path) {
        let Some(session) = &mut self.design else {
            return;
        };
        let path = if path.extension().is_none() {
            path.with_extension("gcode")
        } else {
            path.to_path_buf()
        };
        let text = format!(
            "; gcode-cad design \"{}\": not sliced yet, nothing to print\n{}",
            session.model.name,
            gc_model::embed(&session.model)
        );
        match crate::document::write_atomically(&path, text.as_bytes()) {
            Ok(()) => {
                session.dirty = false;
                session.path = Some(path.clone());
                self.settings.remember_file(&path);
                self.say(format!("Saved the design in {}", path.display()));
            }
            Err(e) => self.error = Some(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// Slice the solid with the installed PrusaSlicer and store the design
    /// inside the G-code it makes.
    pub(super) fn design_make_gcode(&mut self, path: &Path, ctx: &egui::Context) {
        let bed = self.bed;
        let Some(session) = &mut self.design else {
            return;
        };
        // (Its own slicer needs no program beside it.)
        if session.slicer.is_none() {
            self.settings.slice.own = true;
        }
        let slicer = session.slicer.clone().unwrap_or_default();
        let out = if path.extension().is_none() {
            path.with_extension("gcode")
        } else {
            path.to_path_buf()
        };
        self.print_after = std::mem::take(&mut self.print_wanted).then(|| out.clone());
        let model = session.model.clone();
        let s = self.settings.slice;
        let (tx, rx) = std::sync::mpsc::channel();
        session.slicing = Some(rx);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                let solid = gc_kernel::build(&model.resolve());
                let mesh = gc_kernel::mesh(&solid, fine_cell(solid.bounds), &Cancel::new())
                    .unwrap_or_default();
                if mesh.triangles.is_empty() {
                    return Err("There is no part to slice yet".into());
                }
                slicing::slice(
                    &slicer,
                    &mesh.to_stl([0.0; 3]),
                    &out,
                    s,
                    bed,
                    &gc_model::embed(&model),
                )
            })();
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }

    fn poll_design_slicing(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.design else {
            return;
        };
        let Some(rx) = &session.slicing else { return };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.leave_design();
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

    pub(super) fn design_keys(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.design else {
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
        } else if pressed(egui::Key::Escape) {
            session.figure = None;
        } else if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            if let (Some(step), Some(figure)) = (session.selected, session.figure) {
                let before = session.model.clone();
                if let Some(sketch) = session.model.features[step].body.sketch_mut() {
                    if figure < sketch.len() {
                        sketch.remove(figure);
                    }
                }
                session.figure = None;
                session.commit(before, None);
            }
        } else if pressed(egui::Key::F) {
            self.pending_fit = true;
        }
    }

    /// Save over the file the design came from, or ask where.
    pub(super) fn design_save(&mut self, ctx: &egui::Context) {
        let Some(session) = &self.design else {
            return;
        };
        // (A design without a part yet is kept as it is; anything else is
        // sliced into its file, by PrusaSlicer or by the program itself.)
        let has_part = !session.mesh.triangles.is_empty();
        match session.path.clone() {
            Some(path) if has_part => self.design_make_gcode(&path, ctx),
            Some(path) => self.design_save_only(&path),
            // Printing needs no question about a file: it gets a place
            // of its own, which the status line names.
            None if has_part && self.print_wanted => {
                let path = auto_path(&session.model.name);
                self.say(format!("Kept in {}", path.display()));
                self.design_make_gcode(&path, ctx);
            }
            None => self.design_ask_file(if has_part {
                DialogPurpose::DesignGcode
            } else {
                DialogPurpose::DesignSave
            }),
        }
    }

    fn design_ask_file(&mut self, purpose: DialogPurpose) {
        let Some(session) = &self.design else {
            return;
        };
        if purpose == DialogPurpose::DesignBeside {
            self.dialog_purpose = purpose;
            self.file_dialog.pick_file();
            return;
        }
        let extension = if purpose == DialogPurpose::DesignStl {
            "stl"
        } else {
            "gcode"
        };
        self.dialog_purpose = purpose;
        self.file_dialog.config_mut().default_file_name =
            format!("{}.{extension}", session.model.name);
        self.file_dialog.save_file();
    }

    pub(super) fn design_toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let has_doc = self.doc.is_some();
        ui.horizontal(|ui| {
            let back = if has_doc {
                "< Back to the G-code"
            } else {
                "Close the design"
            };
            let icon = if has_doc { "back" } else { "close" };
            if icons::named(ui, icon, back).clicked() {
                let dirty = self.design.as_ref().is_some_and(|s| s.dirty);
                if dirty {
                    if let Some(s) = &mut self.design {
                        s.leaving = Some(Leaving::Close);
                    }
                } else {
                    self.leave_design();
                }
                return;
            }
            let Some(session) = &mut self.design else {
                return;
            };
            ui.separator();
            // The way from an idea to the printer, left to right.
            if ui
                .selectable_label(session.stage == Stage::Design, "1  Design")
                .on_hover_text("Make the shape: its sizes, its steps and their drawings")
                .clicked()
            {
                session.stage = Stage::Design;
            }
            ui.weak("›");
            if ui
                .selectable_label(session.stage == Stage::Bed, "2  On the bed")
                .on_hover_text("See the part on your printer's bed: which side lies down, how many of it, what is printed with it, and the print settings")
                .clicked()
            {
                session.stage = Stage::Bed;
                self.settings.show_bed = true;
            }
            ui.weak("›");
            let mut print = false;
            if ui
                .add_enabled(session.slicing.is_none(), egui::Button::selectable(false, "3  Print"))
                .on_hover_text("Makes the G-code and opens the printer's send dialog; nothing is sent before you confirm there")
                .clicked()
            {
                print = true;
            }
            ui.separator();
            let on_bed = session.stage == Stage::Bed;
            let save_tip = match (&session.path, session.slicer.is_some()) {
                (Some(p), true) => format!("Slice again and save over {} (Ctrl+S)", p.display()),
                (Some(p), false) => format!("Save the design in {} (Ctrl+S)", p.display()),
                (None, _) => "Choose a file to save in (Ctrl+S)".to_string(),
            };
            let mut save = false;
            if icons::enabled(ui, session.dirty && session.slicing.is_none(), "Save")
                .on_hover_text(save_tip)
                .clicked()
            {
                save = true;
            }
            ui.separator();
            if icons::enabled(ui, session.can_undo(), "Undo")
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                session.undo();
            }
            if icons::enabled(ui, session.can_redo(), "Redo")
                .on_hover_text("Ctrl+Shift+Z")
                .clicked()
            {
                session.redo();
            }
            ui.separator();
            let has_sketch = session
                .selected
                .and_then(|i| session.model.features.get(i))
                .is_some_and(|f| f.body.sketch().is_some());
            if !on_bed {
                ui.add_enabled_ui(has_sketch, |ui| {
                    icons::toggle(ui, &mut session.show_drawing, "Drawing")
                        .on_hover_text("Show the flat drawing of the selected step next to the part");
                });
            }
            if icons::button(ui, "Fit").clicked() {
                self.pending_fit = true;
            }
            if !on_bed {
                icons::toggle(ui, &mut self.settings.show_bed, "Bed");
                let mut inside = session.cut.is_some();
                if icons::selectable_named(ui, inside, "look-inside", "Look inside")
                    .on_hover_text("Cut the front of the part away on screen; the part itself is not changed")
                    .clicked()
                {
                    inside = !inside;
                    session.cut = inside.then_some(0.5);
                }
                if let Some(cut) = &mut session.cut {
                    ui.add(egui::Slider::new(cut, 0.02..=0.98).show_value(false))
                        .on_hover_text("How far the cut goes, from the front to the back");
                }
            }
            if session.building.is_some() {
                ui.spinner();
            }
            if session.dirty {
                ui.weak("unsaved changes");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::widgets::global_theme_preference_buttons(ui);
                super::help::switch(ui, &mut self.settings.guide);
                if let Some((message, when)) = &self.status {
                    if when.elapsed() < std::time::Duration::from_secs(8) {
                        ui.label(message);
                    }
                }
            });
            if print {
                self.print_wanted = true;
                save = true;
            }
            if save {
                self.design_save(&ctx);
            }
        });
    }

    /// Left column: the part's name, its named sizes, the steps and the
    /// print settings.
    pub(super) fn design_left(&mut self, ui: &mut egui::Ui) {
        let Some(mut session) = self.design.take() else {
            return;
        };
        let mut ask: Option<DialogPurpose> = None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Part");
            ui.add(egui::TextEdit::singleline(&mut session.model.name).desired_width(180.0));
        });
        ui.add_space(8.0);

        // ---- named sizes ----
        super::help::heading(ui, "Sizes", "Give a size a name and use it in any field: width/2 - 5");
        let mut remove = None;
        let mut renamed: Option<(usize, String)> = None;
        egui::Grid::new("design-params")
            .num_columns(4)
            .spacing([6.0, 5.0])
            .show(ui, |ui| {
                for i in 0..session.model.params.len() {
                    let mut text = match &session.renaming {
                        Some((index, text)) if *index == i => text.clone(),
                        _ => session.model.params[i].name.clone(),
                    };
                    let response =
                        ui.add_sized([96.0, 20.0], egui::TextEdit::singleline(&mut text));
                    if response.has_focus() || response.changed() {
                        session.renaming = Some((i, text.clone()));
                    }
                    if response.lost_focus() {
                        session.renaming = None;
                        renamed = Some((i, text.trim().to_string()));
                    }
                    ui.label("=");
                    let param = &mut session.model.params[i];
                    ui.add_sized(
                        [110.0, 20.0],
                        egui::TextEdit::singleline(&mut param.value.0),
                    );
                    ui.horizontal(|ui| {
                        match &session.resolved.params.get(i) {
                            Some(Ok(v)) => {
                                if param.value.0.trim().parse::<f64>().is_err() {
                                    ui.weak(format!("= {}", short(*v as f64)));
                                }
                            }
                            Some(Err(e)) => {
                                ui.colored_label(ui.visuals().error_fg_color, "?")
                                    .on_hover_text(e);
                            }
                            None => {}
                        }
                        if icons::button(ui, "x").on_hover_text("Remove this size").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some((i, name)) = renamed {
            let taken = session
                .model
                .params
                .iter()
                .enumerate()
                .any(|(j, p)| j != i && p.name == name);
            if name != session.model.params[i].name {
                if let Some(problem) = name_problem(&name) {
                    self.error = Some(problem);
                } else if taken {
                    self.error = Some(format!("There already is a size called \"{name}\""));
                } else {
                    rename_param(&mut session.model, i, &name);
                }
            }
        }
        if let Some(i) = remove {
            session.model.params.remove(i);
            session.renaming = None;
        }
        if icons::button(ui, "+ Add a size").clicked() {
            let name = session.model.free_param_name("size");
            session.model.params.push(Param {
                name,
                value: Num::of(10.0),
            });
        }
        ui.add_space(10.0);

        // ---- steps ----
        super::help::heading(ui, "Steps", "The part is built from top to bottom.");
        let mut action: Option<(&str, usize)> = None;
        for i in 0..session.model.features.len() {
            let problem = session
                .resolved
                .features
                .get(i)
                .and_then(|f| f.as_ref().err().cloned())
                .or_else(|| session.problems.get(i).cloned().flatten());
            ui.horizontal(|ui| {
                let feature = &mut session.model.features[i];
                let mut on = !feature.off;
                if ui
                    .checkbox(&mut on, "")
                    .on_hover_text("Switch this step off to see the part without it")
                    .changed()
                {
                    feature.off = !on;
                }
                let label = format!("{}. {}", i + 1, feature.name);
                let icon = match (&feature.body, feature.op) {
                    (Body::Extrude { .. }, Op::Cut) => "cut",
                    (Body::Extrude { .. }, _) => "extrude",
                    (Body::Revolve { .. }, _) => "revolve",
                    (Body::Hole { .. }, _) => "drill",
                    (Body::Sphere { .. }, _) => "ball",
                    (Body::Shell { .. }, _) => "shell",
                };
                if let Some(image) = icons::image(ui, icon, 16.0) {
                    ui.add(image.tint(ui.visuals().text_color()))
                        .on_hover_text(feature.body.kind_label());
                }
                if ui
                    .selectable_label(session.selected == Some(i), label)
                    .clicked()
                {
                    session.selected = Some(i);
                    session.figure = None;
                }
                if let Some(problem) = &problem {
                    if problem.starts_with(gc_kernel::WAITS) {
                        // Nothing wrong with this step itself.
                        ui.weak("waits").on_hover_text(problem);
                    } else {
                        ui.colored_label(ui.visuals().error_fg_color, "problem")
                            .on_hover_text(problem);
                    }
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (label, tip, kind, icon) in [
                ("Block", "A box, or any drawing pulled up from the bed", "block", "extrude"),
                ("Cylinder", "A round bar standing on the bed", "cylinder", "cylinder"),
                ("Hole", "Drilled through, or with a screw head recess", "hole", "drill"),
                ("Cut-out", "A drawing cut out of the part", "cut", "cut"),
                ("Turned part", "A profile turned round like on a lathe", "turned", "revolve"),
                ("Ball", "A sphere", "ball", "ball"),
                ("Hollow out", "Leave only a wall of the part so far", "shell", "shell"),
            ] {
                if icons::named(ui, icon, &format!("Add a step: {label}"))
                    .on_hover_text(tip)
                    .clicked()
                {
                    action = Some((kind, 0));
                }
            }
        });
        ui.horizontal(|ui| {
            if let Some(i) = session.selected {
                if icons::enabled(ui, i > 0, "Up")
                    .on_hover_text("Do this step earlier")
                    .clicked()
                {
                    action = Some(("up", i));
                }
                if icons::enabled(ui, i + 1 < session.model.features.len(), "Down")
                    .on_hover_text("Do this step later")
                    .clicked()
                {
                    action = Some(("down", i));
                }
                if icons::button(ui, "Copy").clicked() {
                    action = Some(("copy", i));
                }
                if icons::button(ui, "Delete").clicked() {
                    action = Some(("delete", i));
                }
            }
        });
        if let Some((what, i)) = action {
            let features = &mut session.model.features;
            // New steps start on top of what is there, sized to match it.
            let size = session.bounds.map(|b| b.size()).unwrap_or([40.0, 30.0, 10.0]);
            let top = session.bounds.map_or(0.0, |b| b.hi[2]);
            let span = (size[0].min(size[1]) / 2.0).clamp(4.0, 200.0).round();
            let mut add = |mut f: Feature<Num>, on_top: bool| {
                if on_top && !features.is_empty() {
                    if let Body::Extrude { offset, .. } = &mut f.body {
                        *offset = Num::of(top);
                    }
                    if let Body::Sphere { at, .. } = &mut f.body {
                        at[2] = Num::of(top);
                    }
                }
                features.push(f);
                session.selected = Some(features.len() - 1);
                session.figure = None;
            };
            match what {
                "block" => add(Feature::block("Block", span, span, 10.0), true),
                "cylinder" => add(Feature::cylinder("Cylinder", span, 10.0), true),
                "hole" => add(Feature::hole("Hole", 0.0, 0.0, 5.0), false),
                "cut" => {
                    let mut f = Feature::block("Cut-out", span, span / 2.0, 3.0);
                    f.op = Op::Cut;
                    if let Body::Extrude { offset, height, .. } = &mut f.body {
                        *offset = Num::of(top);
                        *height = Num::of(-3.0);
                    }
                    add(f, false);
                }
                "turned" => add(Feature::turned("Turned part", span, 10.0), false),
                "ball" => add(Feature::ball("Ball", span), true),
                "shell" => add(Feature::shell("Hollow", 2.0), false),
                "up" => {
                    features.swap(i, i - 1);
                    session.selected = Some(i - 1);
                }
                "down" => {
                    features.swap(i, i + 1);
                    session.selected = Some(i + 1);
                }
                "copy" => {
                    let mut copy = features[i].clone();
                    copy.name = format!("{} copy", copy.name);
                    features.insert(i + 1, copy);
                    session.selected = Some(i + 1);
                }
                "delete" => {
                    features.remove(i);
                    session.selected = if features.is_empty() {
                        None
                    } else {
                        Some(i.min(features.len() - 1))
                    };
                    session.figure = None;
                }
                _ => {}
            }
        }
        ui.add_space(12.0);

        // ---- shown with it ----
        super::help::heading(ui, "Shown with it", "A bought part or another design, to see whether they fit together. It is not printed.");
        let current = session.is_current();
        let mut remove = None;
        for i in 0..session.model.beside.len() {
            let state = session.beside.get(i).cloned().unwrap_or_default();
            let open = session.beside_open == Some(i);
            let mut toggle = false;
            ui.horizontal(|ui| {
                let entry = &mut session.model.beside[i];
                let mut on = !entry.off;
                if ui
                    .checkbox(&mut on, "")
                    .on_hover_text("Show it beside the part")
                    .changed()
                {
                    entry.off = !on;
                }
                if ui
                    .selectable_label(open, &entry.name)
                    .on_hover_text("Its place, in numbers")
                    .clicked()
                {
                    toggle = true;
                }
                if let Some(problem) = &state.problem {
                    ui.colored_label(ui.visuals().error_fg_color, "problem")
                        .on_hover_text(problem);
                }
            });
            if toggle {
                session.beside_open = if open { None } else { Some(i) };
            }
            let entry = &session.model.beside[i];
            if let (Some((volume, at)), false, true) = (state.clash, entry.off, current) {
                let size = at.size();
                let mid = [0, 1, 2].map(|k| (at.lo[k] + at.hi[k]) / 2.0);
                let tidy = |v: f32| {
                    let v = (v * 10.0).round() / 10.0;
                    short(if v == 0.0 { 0.0 } else { v as f64 })
                };
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "In the way of {}: they overlap by {} mm³, {} x {} x {} mm around x {}, y {}, z {}. It is shown red.",
                        state.clash_with.as_ref().map_or("the part".to_string(), |name| format!("\"{name}\"")),
                        if volume >= 10.0 { format!("{volume:.0}") } else { format!("{volume:.1}") },
                        tidy(size[0]),
                        tidy(size[1]),
                        tidy(size[2]),
                        tidy(mid[0]),
                        tidy(mid[1]),
                        tidy(mid[2]),
                    ),
                );
            } else if current && !entry.off && state.problem.is_none() && !entry.may_touch {
                super::help::guide(ui, "Nothing in the way.");
            }
            if open {
                let env = &session.resolved.env.0;
                let entry = &mut session.model.beside[i];
                egui::Grid::new(("beside", i)).num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut entry.name).desired_width(170.0));
                    ui.end_row();
                    if let gc_model::What::Bought { kind, length } = &mut entry.what {
                        if kind.length().is_some() {
                            row(ui, "Length", length, env);
                        }
                    }
                    row_tip(ui, "To the right", "How far its zero point lies to the right of the part's", &mut entry.shift[0], env);
                    row_tip(ui, "To the back", "How far its zero point lies behind the part's", &mut entry.shift[1], env);
                    row_tip(ui, "Up", "How far its zero point lies above the bed", &mut entry.shift[2], env);
                    ui.label("Turned around").on_hover_text("It is turned around its own zero point first, then moved");
                    combo(
                        ui,
                        &format!("beside axis {i}"),
                        &mut entry.axis,
                        &Axis::ALL.map(|a| (a, a.label())),
                    );
                    ui.end_row();
                    row(ui, "By degrees", &mut entry.angle, env);
                });
                if let gc_model::What::Bought { kind, .. } = &entry.what {
                    super::help::guide(ui, format!("{}. Sizes from the catalogue: measure yours before trusting a tight fit.", kind.zero()));
                } else {
                    super::help::guide(ui, "A copy of the other design as it was when added. Its zero point is the middle of its footprint, on the bed.");
                }
                ui.checkbox(&mut entry.may_touch, "It sits inside the part on purpose")
                    .on_hover_text("For a pressed-in nut or a shaft in a tight socket: an overlap is then not reported");
                if icons::button(ui, "Take it away").clicked() {
                    remove = Some(i);
                }
            }
        }
        if let Some(i) = remove {
            session.model.beside.remove(i);
            session.beside_open = None;
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("add beside")
                .selected_text("Add a bought part")
                .width(170.0)
                .show_ui(ui, |ui| {
                    for kind in gc_model::Bought::ALL {
                        if ui.selectable_label(false, kind.label()).clicked() {
                            session.model.beside.push(gc_model::Beside::bought(kind));
                            session.beside_open = Some(session.model.beside.len() - 1);
                        }
                    }
                });
        });
        if icons::button(ui, "Add another design…")
            .on_hover_text("A G-code file with a design made here: shown beside this part, to see whether they fit")
            .clicked()
        {
            ask = Some(DialogPurpose::DesignBeside);
        }
        ui.add_space(12.0);

        // ---- the part as a whole ----
        ui.heading("The part");
        if let Some(b) = session.bounds {
            let size = b.size();
            let volume = session.mesh.volume() / 1000.0;
            ui.label(format!(
                "{:.1} × {:.1} × {:.1} mm",
                size[0], size[1], size[2]
            ));
            ui.label(format!(
                "{volume:.1} cm³, about {:.0} g if printed solid in PLA",
                volume * DENSITY
            ));
            let bed = self.bed;
            if size[0] > bed.max[0] - bed.min[0]
                || size[1] > bed.max[1] - bed.min[1]
                || size[2] > bed.height
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "The part does not fit on the bed.",
                );
            }
            if b.lo[2].abs() > 0.05 {
                ui.weak(format!(
                    "Its lowest point is at {:.1} mm; the slicer puts it on the bed.",
                    b.lo[2]
                ));
            }
        } else {
            ui.weak("There is no part yet.");
        }
        super::help::guide(ui, "How it lies on the bed and how it is printed: the next step, On the bed.");
        ui.add_space(4.0);
        if icons::big(ui, "Save as STL…")
            .on_hover_text("A 3D model file for any slicer")
            .clicked()
        {
            ask = Some(DialogPurpose::DesignStl);
        }

        self.design = Some(session);
        if let Some(purpose) = ask {
            self.design_ask_file(purpose);
        }
    }

    /// The way on from the design, always in sight at the foot of the
    /// left column: slice it, and print it.
    pub(super) fn design_go(&mut self, ui: &mut egui::Ui) {
        let Some(session) = &self.design else {
            return;
        };
        let mut ask: Option<DialogPurpose> = None;
        let mut save = false;
        let mut stage: Option<Stage> = None;
        ui.add_space(6.0);
        if session.slicing.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Making the G-code…");
            });
        } else if session.stage == Stage::Design {
            if ui
                .add_sized([ui.available_width(), 34.0], egui::Button::new("Next: on the bed  ›"))
                .on_hover_text("See the part on your printer's bed, choose how it lies and how it is printed")
                .clicked()
            {
                stage = Some(Stage::Bed);
            }
        } else {
            if icons::big(ui, "Make G-code and print…")
                .on_hover_text("Slices the part and opens the printer's send dialog; nothing is sent before you confirm there")
                .clicked()
            {
                self.print_wanted = true;
                save = true;
            }
            if let Some(path) = &session.path {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if ui
                    .add_sized([ui.available_width(), 26.0], egui::Button::new(format!("Make G-code in {name}")))
                    .on_hover_text("Slices the part into the file it was opened from")
                    .clicked()
                {
                    self.print_wanted = false;
                    save = true;
                }
            }
            if icons::big(ui, "Make G-code as…")
                .on_hover_text("Slices the part into a file you name, to look at its layers before printing")
                .clicked()
            {
                self.print_wanted = false;
                ask = Some(DialogPurpose::DesignGcode);
            }
        }
        ui.add_space(4.0);
        if let (Some(stage), Some(session)) = (stage, &mut self.design) {
            session.stage = stage;
            self.settings.show_bed = true;
        }
        if save {
            self.design_save(ui.ctx());
        }
        if let Some(purpose) = ask {
            self.design_ask_file(purpose);
        }
    }

    /// Right column: everything about the selected step.
    pub(super) fn design_right(&mut self, ui: &mut egui::Ui) {
        let Some(session) = &mut self.design else {
            return;
        };
        let env = session.resolved.env.0.clone();
        let Some(index) = session
            .selected
            .filter(|i| *i < session.model.features.len())
        else {
            ui.add_space(8.0);
            ui.weak("Add a step on the left, or select one to change it.");
            return;
        };
        let problem = session
            .resolved
            .features
            .get(index)
            .and_then(|f| f.as_ref().err().cloned())
            .or_else(|| session.problems.get(index).cloned().flatten());
        let feature = &mut session.model.features[index];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(feature.body.kind_label());
            ui.add(egui::TextEdit::singleline(&mut feature.name).desired_width(200.0));
        });
        if let Some(problem) = problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        ui.add_space(6.0);
        let grid = |ui: &mut egui::Ui, id: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Grid::new(id)
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| body(ui));
        };

        let is_tool = !matches!(feature.body, Body::Hole { .. } | Body::Shell { .. });
        if is_tool {
            ui.horizontal(|ui| {
                ui.label("This step");
                combo(
                    ui,
                    "design-op",
                    &mut feature.op,
                    &[
                        (Op::Add, "adds material"),
                        (Op::Cut, "cuts material away"),
                        (Op::Intersect, "keeps only the overlap"),
                    ],
                );
            });
            ui.add_space(4.0);
        }

        let mut figure_action: Option<(&str, usize)> = None;
        match &mut feature.body {
            Body::Extrude {
                plane,
                offset,
                height,
                centred,
                edge,
                edge_size,
                edge_far,
                edge_near,
                taper,
                ..
            } => {
                grid(ui, "design-extrude", &mut |ui| {
                    ui.label("Drawn");
                    combo(
                        ui,
                        "design-plane",
                        plane,
                        &Plane::ALL.map(|p| (p, p.label())),
                    );
                    ui.end_row();
                    let (at, tip) = match plane {
                        Plane::Top => ("Starts at height", "How far above the bed the drawing lies"),
                        Plane::Front => ("Starts at depth", "How far back (Y) the drawing lies"),
                        Plane::Side => ("Starts at X", "How far to the right (X) the drawing lies"),
                    };
                    row_tip(ui, at, tip, offset, &env);
                    row_tip(
                        ui,
                        "Height",
                        "How far the drawing is pulled out. Negative pulls the other way.",
                        height,
                        &env,
                    );
                    ui.label("");
                    ui.checkbox(centred, "Half to each side");
                    ui.end_row();
                    let mut lean = taper.clone().unwrap_or_default();
                    row_tip(
                        ui,
                        "Leaning sides",
                        "Degrees the sides lean inwards on the way out: a cone, or the draft of a mould. Negative leans outwards.",
                        &mut lean,
                        &env,
                    );
                    *taper = (lean.0.trim() != "0").then_some(lean);
                    ui.label("Edges");
                    combo(
                        ui,
                        "design-edge",
                        edge,
                        &[
                            (Edge::Sharp, "Sharp"),
                            (Edge::Round, "Rounded"),
                            (Edge::Chamfer, "Chamfered (cut off flat)"),
                        ],
                    );
                    ui.end_row();
                    if *edge != Edge::Sharp {
                        row(ui, "Edge size", edge_size, &env);
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(edge_far, "far end");
                            ui.checkbox(edge_near, "near end");
                        });
                        ui.end_row();
                    }
                });
            }
            Body::Revolve { axis, at, .. } => {
                grid(ui, "design-revolve", &mut |ui| {
                    ui.label("Turned around");
                    combo(ui, "design-axis", axis, &AXES);
                    ui.end_row();
                    let labels = across_labels(*axis);
                    row(ui, &format!("Axis {}", labels[0]), &mut at[0], &env);
                    row(ui, &format!("Axis {}", labels[1]), &mut at[1], &env);
                });
                super::help::guide(ui, "In the drawing, the left edge is the axis: draw the profile to the right of it.");
            }
            Body::Hole {
                axis,
                at,
                diameter,
                depth,
                flip,
                head,
                head_diameter,
                head_depth,
            } => {
                // How the screw will sit: remembered while the program runs.
                let use_id = egui::Id::unique("design screw use");
                let mut screw_use = ui
                    .data(|d| d.get_temp::<u8>(use_id))
                    .map_or(gc_model::ScrewUse::Through, |n| gc_model::ScrewUse::ALL[(n as usize).min(2)]);
                ui.horizontal(|ui| {
                    ui.label("A screw that");
                    combo(
                        ui,
                        "design-screw-use",
                        &mut screw_use,
                        &gc_model::ScrewUse::ALL.map(|u| (u, u.label())),
                    );
                });
                ui.data_mut(|d| d.insert_temp(use_id, screw_use as u8));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for (index, (name, _, head_d, head_h)) in SCREWS.iter().enumerate() {
                        let size = screw_use.hole(index);
                        let tip = match screw_use {
                            gc_model::ScrewUse::Through => format!("A {size} mm hole: an {name} screw slides through, with a little room"),
                            gc_model::ScrewUse::Bites => format!("A {size} mm hole: an {name} screw cuts its own thread in the plastic. Give it walls of 2 mm or more around"),
                            gc_model::ScrewUse::Insert => format!("A {size} mm hole for a brass {name} insert melted in with a soldering iron. Makers differ a little: check the sheet that came with yours"),
                        };
                        if ui.small_button(*name).on_hover_text(tip).clicked() {
                            *diameter = Num::of(size);
                            if screw_use == gc_model::ScrewUse::Through {
                                *head_diameter = Num::of(if *head == Head::Countersink {
                                    size * 2.0
                                } else {
                                    *head_d
                                });
                                *head_depth = Num::of(*head_h);
                            } else {
                                // The head stays outside: it sits on the other part.
                                *head = Head::Plain;
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                grid(ui, "design-hole", &mut |ui| {
                    ui.label("Direction");
                    combo(ui, "design-axis", axis, &AXES);
                    ui.end_row();
                    let labels = across_labels(*axis);
                    row(ui, labels[0], &mut at[0], &env);
                    row(ui, labels[1], &mut at[1], &env);
                    row(ui, "Diameter", diameter, &env);
                    row_tip(ui, "Depth", "0 goes all the way through", depth, &env);
                    ui.label("");
                    let side = match axis {
                        Axis::Z => "Drill from below",
                        Axis::X => "Drill from the left",
                        Axis::Y => "Drill from the front",
                    };
                    ui.checkbox(flip, side);
                    ui.end_row();
                    ui.label("Screw head");
                    combo(
                        ui,
                        "design-head",
                        head,
                        &[
                            (Head::Plain, "None"),
                            (Head::Counterbore, "Flat recess (cap screw)"),
                            (Head::Countersink, "Cone (countersunk screw)"),
                        ],
                    );
                    ui.end_row();
                    if *head != Head::Plain {
                        row(ui, "Head diameter", head_diameter, &env);
                    }
                    if *head == Head::Counterbore {
                        row(ui, "Head depth", head_depth, &env);
                    }
                });
            }
            Body::Sphere { at, diameter } => {
                grid(ui, "design-ball", &mut |ui| {
                    row(ui, "Diameter", diameter, &env);
                    row(ui, "Centre X", &mut at[0], &env);
                    row(ui, "Centre Y", &mut at[1], &env);
                    row(ui, "Centre height", &mut at[2], &env);
                });
            }
            Body::Shell { wall, open } => {
                grid(ui, "design-shell", &mut |ui| {
                    row(ui, "Wall thickness", wall, &env);
                    ui.label("Open side");
                    combo(
                        ui,
                        "design-open",
                        open,
                        &[
                            (Open::Top, "Top (a box, a cup)"),
                            (Open::Bottom, "Bottom (a cover)"),
                            (Open::Closed, "None (closed all round)"),
                        ],
                    );
                    ui.end_row();
                });
                super::help::guide(ui, "Hollows out everything the steps above it made.");
            }
        }

        // ---- the figures of the drawing ----
        if let Some(sketch) = feature.body.sketch_mut() {
            ui.add_space(10.0);
            ui.strong("Drawing");
            for (i, shape) in sketch.iter_mut().enumerate() {
                let open = session.figure == Some(i);
                let title = format!(
                    "{}. {}{}",
                    i + 1,
                    shape.label(),
                    if shape.hole { " (taken away)" } else { "" }
                );
                if ui.selectable_label(open, title).clicked() {
                    session.figure = if open { None } else { Some(i) };
                }
                if !open {
                    continue;
                }
                ui.indent(("figure", i), |ui| {
                    grid(ui, "design-figure", &mut |ui| match &mut shape.kind {
                        Kind2::Rect { x, y, w, h, r } => {
                            row(ui, "Width", w, &env);
                            row(ui, "Height", h, &env);
                            row(ui, "Corner radius", r, &env);
                            row(ui, "Centre across", x, &env);
                            row(ui, "Centre up", y, &env);
                        }
                        Kind2::Circle { x, y, d } => {
                            row(ui, "Diameter", d, &env);
                            row(ui, "Centre across", x, &env);
                            row(ui, "Centre up", y, &env);
                        }
                        Kind2::Slot { x1, y1, x2, y2, w } => {
                            row(ui, "Width", w, &env);
                            row(ui, "From across", x1, &env);
                            row(ui, "From up", y1, &env);
                            row(ui, "To across", x2, &env);
                            row(ui, "To up", y2, &env);
                        }
                        Kind2::Ngon { x, y, d, sides } => {
                            row_tip(ui, "Size", "Across the flats, as a spanner measures", d, &env);
                            ui.label("Sides");
                            ui.add(egui::DragValue::new(sides).range(3..=64));
                            ui.end_row();
                            row(ui, "Centre across", x, &env);
                            row(ui, "Centre up", y, &env);
                        }
                        Kind2::Poly { points } => {
                            ui.label("Points");
                            ui.label(format!("{}", points.len()));
                            ui.end_row();
                        }
                    });
                    if matches!(shape.kind, Kind2::Poly { .. }) {
                        super::help::guide(ui, "Drag the points in the drawing. Click a line to add a point, right-click a point to remove it.");
                    }
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut shape.hole, "Take it away from the others");
                        if icons::button(ui, "Remove").clicked() {
                            figure_action = Some(("remove", i));
                        }
                    });
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Add:");
                for (label, kind, icon) in [
                    ("Rectangle", "rect", "box"),
                    ("Circle", "circle", "circle"),
                    ("Slot", "slot", "slot"),
                    ("Hexagon", "hexagon", "hexagon"),
                    ("Free outline", "outline", "free-outline"),
                ] {
                    if icons::named(ui, icon, &format!("Add a {}", label.to_lowercase())).clicked() {
                        figure_action = Some((kind, 0));
                    }
                }
            });
        }

        // ---- rounding, copies, mirror ----
        if !matches!(feature.body, Body::Shell { .. }) {
            ui.add_space(10.0);
            ui.strong("Where it meets the part");
            grid(ui, "design-blend", &mut |ui| {
                row_tip(
                    ui,
                    "Rounding",
                    "Radius of the rounding between this step and the rest. 0 is sharp.",
                    &mut feature.blend,
                    &env,
                );
            });
            ui.add_space(10.0);
            ui.strong("Copies");
            let mut kind = match feature.pattern {
                Pattern::None => 0,
                Pattern::Line { .. } => 1,
                Pattern::Ring { .. } => 2,
            };
            let was = kind;
            combo(
                ui,
                "design-pattern",
                &mut kind,
                &[(0, "Just this one"), (1, "In a row"), (2, "In a ring")],
            );
            if kind != was {
                feature.pattern = match kind {
                    1 => Pattern::Line {
                        step: [Num::of(10.0), Num::of(0.0), Num::of(0.0)],
                        count: 3,
                    },
                    2 => Pattern::Ring {
                        axis: Axis::Z,
                        at: [Num::of(0.0), Num::of(0.0)],
                        count: 6,
                        angle: Num::of(360.0),
                    },
                    _ => Pattern::None,
                };
            }
            match &mut feature.pattern {
                Pattern::None => {}
                Pattern::Line { step, count } => grid(ui, "design-line", &mut |ui| {
                    ui.label("How many");
                    ui.add(egui::DragValue::new(count).range(1..=200));
                    ui.end_row();
                    row(ui, "Each further in X", &mut step[0], &env);
                    row(ui, "Each further in Y", &mut step[1], &env);
                    row(ui, "Each further up", &mut step[2], &env);
                }),
                Pattern::Ring {
                    axis,
                    at,
                    count,
                    angle,
                } => grid(ui, "design-ring", &mut |ui| {
                    ui.label("How many");
                    ui.add(egui::DragValue::new(count).range(1..=200));
                    ui.end_row();
                    ui.label("Around");
                    combo(ui, "design-ring-axis", axis, &AXES);
                    ui.end_row();
                    let labels = across_labels(*axis);
                    row(ui, &format!("Middle {}", labels[0]), &mut at[0], &env);
                    row(ui, &format!("Middle {}", labels[1]), &mut at[1], &env);
                    row_tip(ui, "Over angle", "360 spreads them all the way round", angle, &env);
                }),
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Mirror");
                combo(
                    ui,
                    "design-mirror",
                    &mut feature.mirror.axis,
                    &[
                        (None, "No"),
                        (Some(Axis::X), "Left to right"),
                        (Some(Axis::Y), "Front to back"),
                        (Some(Axis::Z), "Top to bottom"),
                    ],
                );
            });
            if feature.mirror.axis.is_some() {
                grid(ui, "design-mirror-at", &mut |ui| {
                    row_tip(
                        ui,
                        "Mirror line at",
                        "Position of the mirror; 0 is the middle of the part",
                        &mut feature.mirror.at,
                        &env,
                    );
                });
            }
        }

        // ---- move and turn ----
        if !matches!(feature.body, Body::Shell { .. }) {
            ui.add_space(10.0);
            ui.strong("Move and turn");
            let nothing = Place {
                shift: [Num::default(), Num::default(), Num::default()],
                axis: Axis::Z,
                angle: Num::default(),
            };
            let mut place = feature.place.clone().unwrap_or_else(|| nothing.clone());
            grid(ui, "design-place", &mut |ui| {
                row(ui, "Move right (X)", &mut place.shift[0], &env);
                row(ui, "Move back (Y)", &mut place.shift[1], &env);
                row(ui, "Move up (Z)", &mut place.shift[2], &env);
                row_tip(
                    ui,
                    "Turn",
                    "Degrees, anticlockwise, around the step's own middle",
                    &mut place.angle,
                    &env,
                );
                ui.label("Turn around");
                combo(ui, "design-place-axis", &mut place.axis, &AXES);
                ui.end_row();
            });
            let still = place.angle.0.trim() == "0" && place.shift.iter().all(|n| n.0.trim() == "0");
            feature.place = (!still).then_some(place);
        }

        if let Some((what, i)) = figure_action {
            let view = session.view;
            if let Some(sketch) = session.model.features[index].body.sketch_mut() {
                if what == "remove" {
                    sketch.remove(i);
                    session.figure = None;
                } else {
                    // In the middle of what the drawing shows, a sixth of it wide.
                    let (at, size) = match view {
                        Some((c, scale)) => (
                            [c[0].round(), c[1].round()],
                            (120.0 / scale).clamp(1.0, 500.0).round(),
                        ),
                        None => ([0.0, 0.0], 10.0),
                    };
                    let mut figure = new_figure(what, at, size);
                    figure.hole = !sketch.is_empty() && what != "rect";
                    sketch.push(figure);
                    session.figure = Some(sketch.len() - 1);
                    session.show_drawing = true;
                }
            }
        }
    }

    /// The work area: the drawing of the selected step on the left when it
    /// has one, and the solid.
    pub(super) fn design_workspace(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        self.poll_design_slicing(ui.ctx());
        self.refresh_design(ui.ctx());
        self.refresh_bed();
        let full = ui.available_rect_before_wrap();
        let with_drawing = self.design.as_ref().is_some_and(|s| {
            s.stage == Stage::Design
                && s.show_drawing
                && s.selected
                    .and_then(|i| s.model.features.get(i))
                    .is_some_and(|f| f.body.sketch().is_some())
        });
        if !with_drawing {
            self.viewport(ui, frame);
            return;
        }
        let split = full.left() + (full.width() * 0.5).round();
        let drawing = egui::Rect::from_min_max(full.min, egui::pos2(split - 1.0, full.bottom()));
        let solid = egui::Rect::from_min_max(egui::pos2(split + 1.0, full.top()), full.max);
        self.design_drawing(ui, drawing);
        ui.scope_builder(egui::UiBuilder::new().max_rect(solid), |ui| {
            self.viewport(ui, frame)
        });
        let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        ui.painter().vline(split, full.y_range(), stroke);
    }

    /// The flat drawing of the selected step, with figures that can be
    /// dragged.
    fn design_drawing(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(session) = &mut self.design else {
            return;
        };
        let Some(index) = session.selected else {
            return;
        };
        let visuals = ui.visuals().clone();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
        let font = egui::FontId::proportional(12.0);
        let weak = visuals.weak_text_color();

        let feature = &session.model.features[index];
        let (title, u_name, v_name, revolve) = match &feature.body {
            Body::Extrude { plane, .. } => match plane {
                Plane::Top => ("Seen from above", "X", "Y", false),
                Plane::Front => ("Seen from the front", "X", "Z (up)", false),
                Plane::Side => ("Seen from the side", "Y", "Z (up)", false),
            },
            Body::Revolve { .. } => ("Profile: turned around the left line", "out", "along", true),
            _ => return,
        };
        let resolved: Option<Vec<Shape2<f32>>> = session
            .resolved
            .features
            .get(index)
            .and_then(|f| f.as_ref().ok())
            .and_then(|f| f.body.sketch().cloned());
        let Some(shapes) = resolved else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "A size of this step has a mistake (see the red field on the right).",
                egui::FontId::proportional(14.0),
                visuals.error_fg_color,
            );
            return;
        };
        let outlines: Vec<Vec<[f32; 2]>> = shapes.iter().map(gc_kernel::outline).collect();

        // The part so far, seen in this drawing's plane, as a guide.
        let guide: Option<[f32; 4]> = match (&feature.body, session.bounds) {
            (Body::Extrude { plane, .. }, Some(b)) => {
                let [iu, iv, _] = plane.axes();
                Some([b.lo[iu], b.lo[iv], b.hi[iu], b.hi[iv]])
            }
            _ => None,
        };

        // Fit the view when another step is shown.
        let area = rect.shrink2(egui::vec2(30.0, 40.0));
        if session.view.is_none() || session.view_for != Some(index) {
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let mut grow = |p: [f32; 2]| {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            };
            outlines.iter().flatten().for_each(|p| grow(*p));
            if let Some(g) = guide {
                grow([g[0], g[1]]);
                grow([g[2], g[3]]);
            }
            grow([0.0, 0.0]);
            if b[2] - b[0] < 1.0 {
                (b[0], b[2]) = (b[0] - 10.0, b[2] + 10.0);
            }
            if b[3] - b[1] < 1.0 {
                (b[1], b[3]) = (b[1] - 10.0, b[3] + 10.0);
            }
            let scale = (area.width() / (b[2] - b[0]))
                .min(area.height() / (b[3] - b[1]))
                .clamp(0.05, 200.0)
                * 0.85;
            session.view = Some(([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], scale));
            session.view_for = Some(index);
        }
        let (mut centre, mut scale) = session.view.expect("just set");
        let mid = rect.center() + egui::vec2(0.0, 8.0);
        let to_screen = |p: [f32; 2], centre: [f32; 2], scale: f32| {
            egui::pos2(
                mid.x + (p[0] - centre[0]) * scale,
                mid.y - (p[1] - centre[1]) * scale,
            )
        };
        let to_mm = |at: egui::Pos2, centre: [f32; 2], scale: f32| {
            [
                centre[0] + (at.x - mid.x) / scale,
                centre[1] - (at.y - mid.y) / scale,
            ]
        };

        let response = ui.interact(
            rect,
            ui.scope_id().with("design-drawing"),
            egui::Sense::click_and_drag(),
        );

        // Zoom at the mouse, pan with the right or middle button.
        if response.hovered() {
            let (scroll, pinch, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta().y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let factor = (scroll * 0.0025).exp() * pinch;
            if factor != 1.0 {
                if let Some(at) = pointer {
                    let before = to_mm(at, centre, scale);
                    scale = (scale * factor).clamp(0.05, 400.0);
                    let after = to_mm(at, centre, scale);
                    centre = [centre[0] + before[0] - after[0], centre[1] + before[1] - after[1]];
                }
            }
        }
        if response.double_clicked() {
            session.view = None;
            ui.ctx().request_repaint();
            return;
        }

        // ---- grid ----
        let step = [0.1f32, 0.5, 1.0, 5.0, 10.0, 50.0, 100.0, 500.0]
            .into_iter()
            .find(|s| s * scale >= 9.0)
            .unwrap_or(1000.0);
        let lo = to_mm(rect.left_bottom(), centre, scale);
        let hi = to_mm(rect.right_top(), centre, scale);
        let grid_color = visuals.widgets.noninteractive.bg_stroke.color;
        let line = |strong: bool| {
            egui::Stroke::new(
                1.0,
                if strong {
                    grid_color
                } else {
                    grid_color.gamma_multiply(0.4)
                },
            )
        };
        let mut k = (lo[0] / step).floor() as i64;
        while (k as f32) * step <= hi[0] {
            let x = to_screen([k as f32 * step, 0.0], centre, scale).x;
            painter.vline(x, rect.y_range(), line(k % 10 == 0));
            k += 1;
        }
        let mut k = (lo[1] / step).floor() as i64;
        while (k as f32) * step <= hi[1] {
            let y = to_screen([0.0, k as f32 * step], centre, scale).y;
            painter.hline(rect.x_range(), y, line(k % 10 == 0));
            k += 1;
        }
        // The two zero lines.
        let origin = to_screen([0.0, 0.0], centre, scale);
        let axis_stroke = egui::Stroke::new(1.5, visuals.text_color().gamma_multiply(0.55));
        painter.vline(origin.x, rect.y_range(), axis_stroke);
        painter.hline(rect.x_range(), origin.y, axis_stroke);
        if revolve {
            painter.rect_filled(
                egui::Rect::from_min_max(rect.min, egui::pos2(origin.x, rect.bottom())),
                0.0,
                egui::Color32::from_black_alpha(70),
            );
        }
        painter.text(
            egui::pos2(rect.right() - 8.0, origin.y - 4.0),
            egui::Align2::RIGHT_BOTTOM,
            u_name,
            font.clone(),
            weak,
        );
        painter.text(
            egui::pos2(origin.x + 6.0, rect.top() + 30.0),
            egui::Align2::LEFT_TOP,
            v_name,
            font.clone(),
            weak,
        );
        if let Some(g) = guide {
            let r = egui::Rect::from_two_pos(
                to_screen([g[0], g[1]], centre, scale),
                to_screen([g[2], g[3]], centre, scale),
            );
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(1.0, visuals.text_color().gamma_multiply(0.35)),
                egui::StrokeKind::Middle,
            );
            painter.text(
                r.left_top() + egui::vec2(3.0, -3.0),
                egui::Align2::LEFT_BOTTOM,
                "the part so far",
                egui::FontId::proportional(11.0),
                weak,
            );
        }

        // ---- figures ----
        let solid_color = egui::Color32::from_rgb(84, 158, 228);
        let hole_color = egui::Color32::from_rgb(232, 96, 96);
        for (i, (shape, outline)) in shapes.iter().zip(&outlines).enumerate() {
            let color = if shape.hole { hole_color } else { solid_color };
            let selected = session.figure == Some(i);
            let mut fill = egui::Mesh::default();
            let tint = color.gamma_multiply(if selected { 0.42 } else { 0.22 });
            for triangle in gc_kernel::triangulate(outline) {
                let base = fill.vertices.len() as u32;
                for p in triangle {
                    fill.colored_vertex(to_screen(p, centre, scale), tint);
                }
                fill.add_triangle(base, base + 1, base + 2);
            }
            painter.add(egui::Shape::mesh(fill));
            let points: Vec<egui::Pos2> = outline
                .iter()
                .map(|p| to_screen(*p, centre, scale))
                .collect();
            painter.add(egui::Shape::closed_line(
                points,
                egui::Stroke::new(if selected { 2.5 } else { 1.5 }, color),
            ));
            if selected {
                for h in handles(shape) {
                    let at = to_screen(h, centre, scale);
                    painter.circle_filled(at, 5.5, visuals.extreme_bg_color);
                    painter.circle_stroke(at, 5.5, egui::Stroke::new(2.0, color));
                }
                let a = to_screen(anchor(shape), centre, scale);
                painter.circle_filled(a, 3.0, color);
                let size = match &shape.kind {
                    Kind2::Rect { w, h, .. } => format!("{} × {} mm", short(*w as f64), short(*h as f64)),
                    Kind2::Circle { d, .. } => format!("⌀ {} mm", short(*d as f64)),
                    Kind2::Ngon { d, .. } => format!("{} mm across", short(*d as f64)),
                    Kind2::Slot { x1, y1, x2, y2, w } => format!(
                        "{} long, {} wide",
                        short((((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt() + w) as f64),
                        short(*w as f64)
                    ),
                    Kind2::Poly { points } => format!("{} points", points.len()),
                };
                let top = outline.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                let middle =
                    outline.iter().map(|p| p[0]).sum::<f32>() / outline.len().max(1) as f32;
                painter.text(
                    to_screen([middle, top], centre, scale) + egui::vec2(0.0, -8.0),
                    egui::Align2::CENTER_BOTTOM,
                    size,
                    egui::FontId::proportional(13.0),
                    visuals.strong_text_color(),
                );
            }
        }

        painter.text(
            rect.left_top() + egui::vec2(12.0, 10.0),
            egui::Align2::LEFT_TOP,
            format!("{title}  ·  grid {} mm", short(step as f64)),
            egui::FontId::proportional(13.0),
            visuals.text_color(),
        );
        painter.text(
            rect.left_bottom() + egui::vec2(12.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            "drag a figure to move it, a ring to size it · wheel: zoom · right-drag: move the view · Alt: no snapping · double-click: fit",
            egui::FontId::proportional(11.0),
            weak,
        );

        // ---- mouse ----
        let mut panned = centre;
        let snap = |p: [f32; 2]| -> [f32; 2] {
            if ui.input(|i| i.modifiers.alt) {
                p
            } else {
                let grid = if step >= 5.0 { 1.0 } else { 0.5 };
                [(p[0] / grid).round() * grid, (p[1] / grid).round() * grid]
            }
        };
        let hit = |at: egui::Pos2, selected: Option<usize>| -> Option<Grab> {
            if let Some(s) = selected.filter(|s| *s < shapes.len()) {
                for (h, p) in handles(&shapes[s]).into_iter().enumerate() {
                    if to_screen(p, centre, scale).distance(at) <= HANDLE_REACH {
                        return Some(Grab::Handle { shape: s, handle: h });
                    }
                }
            }
            let mm = to_mm(at, centre, scale);
            // The figure on top is the one drawn last; holes lie on top.
            (0..shapes.len())
                .rev()
                .find(|&i| inside(&outlines[i], mm))
                .map(|i| {
                    let a = anchor(&shapes[i]);
                    Grab::Move {
                        shape: i,
                        offset: [mm[0] - a[0], mm[1] - a[1]],
                    }
                })
        };
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(at) = press {
                session.grab = hit(at, session.figure);
                match session.grab {
                    Some(Grab::Move { shape, .. }) | Some(Grab::Handle { shape, .. }) => {
                        session.figure = Some(shape)
                    }
                    _ => {}
                }
            }
        } else if response.drag_started() {
            session.grab = Some(Grab::Pan);
        }
        if response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                // A click on a line of a free outline adds a point there.
                let mut added = false;
                if let Some(s) = session.figure.filter(|s| *s < shapes.len()) {
                    if let Kind2::Poly { points } = &shapes[s].kind {
                        let on_handle = points
                            .iter()
                            .any(|p| to_screen(*p, centre, scale).distance(at) <= HANDLE_REACH);
                        let n = points.len();
                        let near = (0..n).find(|&i| {
                            let a = to_screen(points[i], centre, scale);
                            let b = to_screen(points[(i + 1) % n], centre, scale);
                            let ab = b - a;
                            let t = ((at - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
                            (a + ab * t).distance(at) <= 6.0
                        });
                        if let (false, Some(i)) = (on_handle, near) {
                            let new = snap(to_mm(at, centre, scale));
                            if let Some(Kind2::Poly { points }) = session.model.features[index]
                                .body
                                .sketch_mut()
                                .and_then(|sk| sk.get_mut(s))
                                .map(|f| &mut f.kind)
                            {
                                points.insert(i + 1, new);
                                added = true;
                            }
                        }
                    }
                }
                if !added {
                    session.figure = match hit(at, None) {
                        Some(Grab::Move { shape, .. }) => Some(shape),
                        _ => None,
                    };
                }
            }
        }
        if response.secondary_clicked() {
            // Right-click on a point of a free outline removes it.
            if let (Some(s), Some(at)) = (
                session.figure.filter(|s| *s < shapes.len()),
                response.interact_pointer_pos(),
            ) {
                if let Kind2::Poly { points } = &shapes[s].kind {
                    let near = points
                        .iter()
                        .position(|p| to_screen(*p, centre, scale).distance(at) <= HANDLE_REACH);
                    if let (Some(i), true) = (near, points.len() > 3) {
                        if let Some(Kind2::Poly { points }) = session.model.features[index]
                            .body
                            .sketch_mut()
                            .and_then(|sk| sk.get_mut(s))
                            .map(|f| &mut f.kind)
                        {
                            points.remove(i);
                        }
                    }
                }
            }
        }
        if let (Some(grab), Some(at)) = (session.grab, response.interact_pointer_pos()) {
            let mm = to_mm(at, centre, scale);
            let sketch = session.model.features[index].body.sketch_mut();
            match (grab, sketch) {
                (Grab::Pan, _) => {
                    let d = response.drag_delta();
                    panned = [centre[0] - d.x / scale, centre[1] + d.y / scale];
                }
                (Grab::Move { shape, offset }, Some(sketch)) if shape < shapes.len() => {
                    let a = anchor(&shapes[shape]);
                    let target = snap([mm[0] - offset[0], mm[1] - offset[1]]);
                    let by = [target[0] - a[0], target[1] - a[1]];
                    if by != [0.0, 0.0] {
                        move_figure(&mut sketch[shape], &shapes[shape], by);
                    }
                }
                (Grab::Handle { shape, handle }, Some(sketch)) if shape < shapes.len() => {
                    drag_handle(&mut sketch[shape], &shapes[shape], handle, snap(mm));
                }
                _ => {}
            }
        }
        if response.drag_stopped() {
            session.grab = None;
        }
        if response.hovered() && session.grab.is_none() {
            if let Some(at) = ui.input(|i| i.pointer.hover_pos()) {
                match hit(at, session.figure) {
                    Some(Grab::Handle { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                    Some(Grab::Move { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                    _ => {}
                }
            }
        }
        session.view = Some((panned, scale));
    }

    /// One frame of the design screen.
    pub(super) fn design_screen(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let before = match &mut self.design {
            Some(session) => {
                session.resolved = session.model.resolve();
                session.model.clone()
            }
            None => return,
        };
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(3.0);
            self.design_toolbar(ui);
            ui.add_space(3.0);
        });
        if self.design.is_none() {
            return;
        }
        egui::Panel::left("design-steps")
            .default_size(330.0)
            .show(ui, |ui| {
                egui::Panel::bottom("design-go").show(ui, |ui| self.design_go(ui));
                let on_bed = self.design.as_ref().is_some_and(|s| s.stage == Stage::Bed);
                egui::ScrollArea::vertical()
                    .id_salt(if on_bed { "design-bed-left" } else { "design-left" })
                    .show(ui, |ui| if on_bed { self.design_bed_left(ui) } else { self.design_left(ui) });
            });
        // (On the bed nothing of a single step is at hand: the room goes
        // to the bed.)
        if self.design.as_ref().is_some_and(|s| s.stage == Stage::Design) {
            egui::Panel::right("design-step")
                .default_size(350.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("design-right")
                        .show(ui, |ui| self.design_right(ui));
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                if self.design.is_some() {
                    self.design_workspace(ui, frame);
                }
            });
        if let Some(session) = &mut self.design {
            let focus = ctx.memory(|m| m.focused());
            session.commit(before, focus);
        }
        self.design_leaving(&ctx);
    }

    /// Ask what to do with unsaved changes before the design is closed.
    fn design_leaving(&mut self, ctx: &egui::Context) {
        let Some(leaving) = self.design.as_ref().and_then(|s| s.leaving) else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("design-unsaved")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Unsaved design");
            ui.label("The design has changes that are not saved. Closing it now throws them away.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if icons::button(ui, "Save").clicked() {
                    choice = Some(0);
                }
                if icons::button(ui, "Discard changes").clicked() {
                    choice = Some(1);
                }
                if icons::button(ui, "Keep working").clicked() {
                    choice = Some(2);
                }
            });
        });
        let Some(choice) = choice else { return };
        if let Some(session) = &mut self.design {
            session.leaving = None;
        }
        match choice {
            0 => self.design_save(ctx),
            1 => {
                self.leave_design();
                if leaving == Leaving::CloseWindow {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            _ => {}
        }
    }
}

/// Detail size for files that leave the program: finer than the screen.
/// A file for a design that was never given one: in Documents/gcode-cad
/// under its own name, and never over a file that is already there.
fn auto_path(name: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let documents = home.join("Documents");
    let folder = if documents.is_dir() { documents } else { home }.join("gcode-cad");
    let _ = std::fs::create_dir_all(&folder);
    free_name(&folder, name)
}

/// `name.gcode` in that folder, or `name-2.gcode` and so on while taken.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '-' }).collect();
    let clean = if clean.trim_matches(['.', ' ']).is_empty() { "part".to_string() } else { clean };
    (1..)
        .map(|n| folder.join(if n == 1 { format!("{clean}.gcode") } else { format!("{clean}-{n}.gcode") }))
        .find(|path| !path.exists())
        .unwrap_or_else(|| folder.join("part.gcode"))
}

fn fine_cell(bounds: Option<Bounds>) -> f32 {
    let largest = bounds
        .map(|b| b.size())
        .map_or(50.0, |s| s[0].max(s[1]).max(s[2]));
    (largest / 420.0).clamp(0.08, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_a_size_follows_it_into_every_formula() {
        let mut model = Model::example();
        let index = model.params.iter().position(|p| p.name == "thick").unwrap();
        rename_param(&mut model, index, "plate");
        let after = model.resolve();
        assert!(after.params.iter().all(Result::is_ok));
        assert!(after.features.iter().all(Result::is_ok));
        assert_eq!(after.features, Model::example().resolve().features);
        let text = serde_json_text(&model);
        assert!(text.contains("depth/2 - plate/2") && !text.contains("thick"));
    }

    fn serde_json_text(model: &Model) -> String {
        gc_model::embed(model).replace("\n; gcode-cad-model: ", "")
    }

    #[test]
    fn a_file_named_by_the_program_never_lands_on_another() {
        let folder = std::env::temp_dir().join(format!("gcode-cad-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = free_name(&folder, "servo mount");
        assert_eq!(first.file_name().unwrap(), "servo mount.gcode");
        std::fs::write(&first, "x").unwrap();
        assert_eq!(free_name(&folder, "servo mount").file_name().unwrap(), "servo mount-2.gcode");
        assert_eq!(free_name(&folder, "a/b:c").file_name().unwrap(), "a-b-c.gcode");
        assert_eq!(free_name(&folder, "  ").file_name().unwrap(), "part.gcode");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn words_are_renamed_whole() {
        assert_eq!(rename_in("w + w2*(w)", "w", "width"), "width + w2*(width)");
        assert_eq!(rename_in("max(a, 2)", "a", "b"), "max(b, 2)");
    }

    #[test]
    fn dragging_moves_and_sizes_a_figure() {
        let mut shape = new_figure("rect", [0.0, 0.0], 10.0);
        let now = shape.map(&mut |n: &Num| Ok(n.0.parse::<f32>().unwrap())).unwrap();
        move_figure(&mut shape, &now, [5.0, -2.0]);
        drag_handle(&mut shape, &now, 0, [10.0, 4.0]);
        let Kind2::Rect { x, y, w, h, .. } = &shape.kind else {
            panic!()
        };
        assert_eq!((x.0.as_str(), y.0.as_str()), ("5", "-2"));
        assert_eq!((w.0.as_str(), h.0.as_str()), ("20", "8"));
    }

    #[test]
    fn typing_in_one_field_is_one_undo_step() {
        let mut s = Session::new(Model::example(), None);
        let field = Some(egui::Id::unique("a"));
        for value in ["6", "61", "615"] {
            let before = s.model.clone();
            s.model.params[0].value = Num::from(value);
            s.commit(before, field);
        }
        assert_eq!(s.undo.len(), 1);
        let before = s.model.clone();
        s.model.params[1].value = Num::from("44");
        s.commit(before, Some(egui::Id::unique("b")));
        assert_eq!(s.undo.len(), 2);
        s.undo();
        s.undo();
        assert_eq!(s.model, Model::example());
        s.redo();
        assert_eq!(s.model.params[0].value, Num::from("615"));
    }
}
