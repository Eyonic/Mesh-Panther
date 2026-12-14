//! The blueprint screen: a photo traced into a front drawing, three
//! drawings that can be changed point by point, and the solid they make.

use super::icons;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui;
use gc_blueprint::{Blueprint, Build, Detail, Mesh, Shape, TraceOptions, View};

use super::slicing::{self, find_slicer};
use super::{App, DialogPurpose};

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
const HANDLE_REACH: f32 = 12.0;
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
    /// Corrections painted over the photo, oldest first.
    strokes: Vec<BrushStroke>,
}

#[path = "blueprint_examples.rs"]
pub(super) mod examples;

/// The tool of the strip that is in the hand, as in a drawing program:
/// it stays chosen until another one is picked.
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    /// Select, move and reshape what is there.
    Pointer,
    /// Drag on the drawing to draw this shape.
    Shape(gc_blueprint::tidy::Basic),
    /// Click two things, then type the distance between them.
    Measure,
    /// Click corner after corner to draw a free outline.
    Pen,
    /// Click where a line of lettering should begin.
    Text,
}

#[derive(Clone, Copy, PartialEq)]
enum BrushMode {
    Off,
    Draw,
    Erase,
}

struct BrushStroke {
    /// 1 object, 2 not object, 3 detail, 4 not detail.
    code: u8,
    /// Brush radius as a fraction of the photo's width.
    radius: f32,
    /// Path in photo coordinates, 0..1 from the top left.
    points: Vec<[f32; 2]>,
}

/// Handles of an outline that is a circle: its middle and a point on the rim.
const CENTRE: usize = usize::MAX - 1;
const RIM: usize = usize::MAX;
/// Handles that are not points of the outline. In a shape with round
/// corners, corner k is held at `CORNER + k`. The small ring that sets
/// how round corner k is, is `ROUND + k`, and the eight handles of the box
/// around the selected shape are `BOX + 0..8` (from bottom left, going
/// round anticlockwise).
const CORNER: usize = usize::MAX / 2;
const ROUND: usize = CORNER + (1 << 24);
const BOX: usize = ROUND + (1 << 24);
/// How far (on screen) a roundness ring sits past the middle of its round,
/// and how far the resize handles sit outside the shape.
const RING_GAP: f32 = 16.0;
const BOX_GAP: f32 = 12.0;

/// A shape being pulled by a corner, a roundness ring or a resize handle:
/// the corners it had when the pull began, and which rings move together.
#[derive(Clone)]
struct Shaping {
    view: View,
    outline: usize,
    handle: usize,
    nodes: Vec<gc_blueprint::corners::Node>,
    together: Vec<usize>,
    lo: [f32; 2],
    hi: [f32; 2],
    /// Where on screen the pull began and how many pixels a mm was then.
    press: egui::Pos2,
    scale: f32,
    /// The whole part as it was, when its outside is being resized.
    before: Option<Box<Blueprint>>,
}

/// Which side of a box each of its eight handles moves, across and up:
/// -1 the low one, 1 the high one, 0 neither.
const BOX_SIDES: [[i8; 2]; 8] = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];

impl Shaping {
    fn begin(
        view: View,
        outline: usize,
        handle: usize,
        nodes: Vec<gc_blueprint::corners::Node>,
        points: &[[f32; 2]],
        size: [f32; 2],
        alone: bool,
    ) -> Option<Self> {
        use gc_blueprint::corners;
        let k = match handle {
            h if h >= BOX => 0,
            h if h >= ROUND => h - ROUND,
            h => h.checked_sub(CORNER)?,
        };
        if handle < BOX && k >= nodes.len() {
            return None;
        }
        // Rings of corners that are equally round move together.
        let together = if (ROUND..BOX).contains(&handle) && !alone {
            (0..nodes.len())
                .filter(|&j| {
                    (nodes[j].radius - nodes[k].radius).abs() < 0.01
                        && corners::bisector(&nodes, j).is_some()
                })
                .collect()
        } else if (ROUND..BOX).contains(&handle) {
            vec![k]
        } else {
            Vec::new()
        };
        let (lo, hi) = gc_blueprint::tidy::box_mm(points, size);
        Some(Shaping {
            view,
            outline,
            handle,
            nodes,
            together,
            lo,
            hi,
            press: egui::Pos2::ZERO,
            scale: 1.0,
            before: None,
        })
    }

    /// The outline with the handle pulled to `to` mm. `gap` is how far a
    /// roundness ring sits past the middle of its round, in mm.
    fn pulled(&self, to: [f32; 2], even: bool, gap: f32, size: [f32; 2]) -> Vec<[f32; 2]> {
        use gc_blueprint::corners;
        let to = [to[0].clamp(0.0, size[0]), to[1].clamp(0.0, size[1])];
        let mut nodes = self.nodes.clone();
        if self.handle >= BOX {
            let (lo, hi) = pulled_box(self.lo, self.hi, self.handle - BOX, to, even);
            for node in &mut nodes {
                for a in 0..2 {
                    let was = (self.hi[a] - self.lo[a]).max(1e-3);
                    node.at[a] = lo[a] + (node.at[a] - self.lo[a]) * (hi[a] - lo[a]) / was;
                }
            }
        } else if self.handle >= ROUND {
            let k = self.handle - ROUND;
            if let Some((toward, sin_half)) = corners::bisector(&self.nodes, k) {
                let at = self.nodes[k].at;
                let far = (to[0] - at[0]) * toward[0] + (to[1] - at[1]) * toward[1] - gap;
                let radius = ((far * sin_half).max(0.0) * 10.0).round() / 10.0;
                for &j in &self.together {
                    nodes[j].radius = radius;
                    nodes[j].segments = 0;
                }
            }
        } else {
            nodes[self.handle - CORNER].at = to;
        }
        corners::outline(&nodes, size)
    }
}

/// When only the sizes of a part were changed (typed), the part as it
/// should be: bigger or smaller, with what is drawn in it unstretched.
fn unstretched(old: &Blueprint, now: &Blueprint) -> Option<Blueprint> {
    let mut same = old.clone();
    (same.width, same.depth, same.height) = (now.width, now.depth, now.height);
    let sized = (old.width, old.depth, old.height) != (now.width, now.depth, now.height);
    if !sized || same != *now || old.build != Build::Views {
        return None;
    }
    let mut new = old.clone();
    new.resize_view(View::Front, [now.width, now.height], [false; 2]);
    new.resize_view(View::Top, [now.width, now.depth], [false; 2]);
    Some(new)
}

/// How far a shape whose low edge, middle and high edge are at `mine`
/// is pulled to catch on the nearest of `lines`, and that line. None when
/// nothing is within `reach`.
fn caught(mine: [f32; 3], lines: &[f32], reach: f32) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    for &line in lines {
        for &c in &mine {
            if (line - c).abs() < best.map_or(reach, |b| b.0.abs()) {
                best = Some((line - c, line));
            }
        }
    }
    best
}

/// The box `lo`..`hi` after handle `k` is pulled to `to` (all in mm).
/// `even` keeps its proportions.
fn pulled_box(lo: [f32; 2], hi: [f32; 2], k: usize, to: [f32; 2], even: bool) -> ([f32; 2], [f32; 2]) {
    let side = BOX_SIDES[k % 8];
    let (mut new_lo, mut new_hi) = (lo, hi);
    for a in 0..2 {
        match side[a] {
            -1 => new_lo[a] = to[a].min(hi[a] - 0.5),
            1 => new_hi[a] = to[a].max(lo[a] + 0.5),
            _ => {}
        }
    }
    if even {
        let was = [hi[0] - lo[0], hi[1] - lo[1]];
        let grow = (0..2)
            .filter(|&a| side[a] != 0 && was[a] > 1e-3)
            .map(|a| (new_hi[a] - new_lo[a]) / was[a])
            .fold(0.0f32, f32::max);
        for a in 0..2 {
            let long = was[a] * grow;
            match side[a] {
                -1 => new_lo[a] = hi[a] - long,
                1 => new_hi[a] = lo[a] + long,
                _ => {
                    let mid = (lo[a] + hi[a]) / 2.0;
                    (new_lo[a], new_hi[a]) = (mid - long / 2.0, mid + long / 2.0);
                }
            }
        }
    }
    (new_lo, new_hi)
}

/// The strokes as one byte per photo pixel (empty when there are none).
fn paint_mask(photo: &Photo) -> Vec<u8> {
    if photo.strokes.is_empty() {
        return Vec::new();
    }
    let [w, h] = photo.size;
    let mut mask = vec![0u8; w * h];
    for stroke in &photo.strokes {
        let r = (stroke.radius * w as f32).max(1.0);
        let mut stamp = |u: [f32; 2]| {
            let (cx, cy) = (u[0] * w as f32, u[1] * h as f32);
            let (x0, x1) = (
                (cx - r).floor().max(0.0) as usize,
                ((cx + r).ceil() as usize).min(w.saturating_sub(1)),
            );
            let (y0, y1) = (
                (cy - r).floor().max(0.0) as usize,
                ((cy + r).ceil() as usize).min(h.saturating_sub(1)),
            );
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if (x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2) <= r * r {
                        mask[y * w + x] = stroke.code;
                    }
                }
            }
        };
        for pair in stroke.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let len =
                (((b[0] - a[0]) * w as f32).powi(2) + ((b[1] - a[1]) * h as f32).powi(2)).sqrt();
            let steps = (len / (r * 0.5)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                stamp([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if let [only] = stroke.points[..] {
            stamp(only);
        }
    }
    mask
}


/// A point in a drawing: view, outline, index.
type PointRef = (View, usize, usize);

pub struct Session {
    pub bp: Blueprint,
    name: String,
    photo: Option<Photo>,
    trace: TraceOptions,
    show_photo: bool,
    /// A case was asked for: for a Raspberry Pi 3 B+ (or a plain box), and
    /// the lid instead of the bottom.
    case_wanted: Option<(bool, bool)>,
    keep_proportions: bool,
    undo: Vec<Blueprint>,
    redo: Vec<Blueprint>,
    drag: Option<PointRef>,
    /// Points that follow the dragged one, and how much: the ones between
    /// it and the next handle on each side, so a traced line bends
    /// smoothly.
    soft: Vec<(usize, f32)>,
    /// The outline of an imported body in each drawing (front, top, side).
    body_lines: [Vec<[[f32; 2]; 2]>; 3],
    /// How far the shape being moved was pulled onto a guide line.
    snapped: [f32; 2],
    shaping: Option<Shaping>,
    selected: Option<PointRef>,
    /// Several points selected together (with a box or Shift-click).
    multi: Vec<PointRef>,
    /// Asked for from the right-click menu: 1 copy, 2 cut, 3 paste,
    /// 4 a copy beside it, 5 delete, 6 lock, 7 unlock everything, 8 keep
    /// together, 9 let go.
    menu_do: Option<u8>,
    /// The last right-click was not on a point (which it removes), so
    /// the menu may show.
    menu_ok: bool,
    /// And it was on a shape, not on empty paper.
    menu_on_shape: bool,
    /// The list of keys is open.
    keys_open: bool,
    /// Several shapes copied together: each outline in mm, and what it
    /// was when it was a bump or pocket.
    clip_group: Vec<(Vec<[f32; 2]>, Option<gc_blueprint::Detail>)>,
    /// Several whole shapes selected together (by a box pulled around
    /// them): the drawing they are in and which of its outlines.
    group: (View, Vec<usize>),
    /// What "Turn them" and "make them bigger" are set to (degrees and
    /// percent), and whether the last try did not fit.
    group_turn: f32,
    group_times: f32,
    group_note: bool,
    /// The group being moved, with the last mouse position.
    drag_group: Option<[f32; 2]>,
    /// A selection box being dragged, from where it started on screen.
    band: Option<(View, egui::Pos2)>,
    /// The selected points being moved together, with the last mouse position.
    drag_multi: Option<(View, [f32; 2])>,
    /// A second outline picked with Shift-click, to set a distance to it.
    second: Option<(View, usize)>,
    /// The outline being worked on: view and index in `all_loops`.
    outline: Option<(View, usize)>,
    /// A copied outline: its points in mm, and how far it was raised if
    /// it was a detail.
    clip: Option<(Vec<[f32; 2]>, Option<f32>)>,
    /// mm² of the part that hangs in the air.
    overhang: f32,
    /// The window of step `step` (photo, shape, size and print) is open.
    pub panel_open: bool,
    /// The shapes of the tool strip add bumps instead of holes.
    add_bumps: bool,
    /// The print settings tab is shown in place of the drawing.
    pub print_tab: bool,
    /// With that tab open, the 3D view shows the bed as it will be
    /// printed: whether it does now, what it was laid out from, and what
    /// came of it.
    bed_on: bool,
    bed_key: Option<(Blueprint, slicing::SliceSettings, Vec<PathBuf>)>,
    laid: Option<super::design_view::LaidNote>,
    tool: Tool,
    /// How wide the wall of a frame is made.
    frame_wall: f32,
    /// What the copies box holds: how many across and how far apart, how
    /// many rows and how far apart, and how many in a ring.
    copies: (usize, f32, usize, f32, usize),
    /// The shape the strip's one shape icon stands for: the last one used.
    last_shape: gc_blueprint::tidy::Basic,
    /// Open the list of shapes (the self-test does, to show it).
    open_shapes: bool,
    /// The things clicked with the measure tool (at most two), what was
    /// typed as their distance, and which distance: 0 straight, 1 across,
    /// 2 up and down.
    measure: Vec<Thing>,
    measure_text: String,
    measure_way: u8,
    /// A shape being drawn with the mouse: its view, its index in
    /// `all_loops` and where the mouse went down.
    drawing_new: Option<(View, usize, [f32; 2])>,
    /// A hole or detail being moved as a whole, with the last mouse position.
    drag_whole: Option<(View, usize, [f32; 2])>,
    brush: BrushMode,
    /// The brush works on details instead of the part's outline.
    brush_detail: bool,
    /// Brush radius on screen.
    brush_size: f32,
    /// Something that went wrong while drawing, to show in the window.
    pending_error: Option<String>,
    /// Which step of the guide is open (0..STEPS.len()).
    step: usize,
    /// The drawing shown large.
    shown: View,
    /// What the mesh on screen was built from, and how finely.
    built: Option<(Blueprint, bool)>,
    /// Looking back: only this many of the bumps and pockets are shown in
    /// the 3D view (none: all of them), and what the view was built with.
    upto: Option<usize>,
    built_upto: Option<usize>,
    /// Look inside: the front is cut away on screen up to this part of
    /// the depth. The part itself is not changed.
    cut: Option<f32>,
    /// From where: 0 the left side, 1 the front, 2 above.
    cut_from: usize,
    /// What that leaves out of the part: the axis, at so many mm, and
    /// whether it is what lies above that.
    cut_away: Option<(usize, f32, bool)>,
    /// The ruler on the part: the one or two places clicked, in mm from
    /// the part's corner.
    ruler: Vec<glam::Vec3>,
    /// The part as it is shown then, with its cut closed.
    opened: Option<gc_blueprint::Mesh>,
    built_cut: Option<(f32, usize)>,
    /// The corners clicked so far with the pen, and in which drawing.
    pen: (View, Vec<([f32; 2], [f32; 2])>),
    /// A bump or pocket being dragged over the part in the 3D view: which,
    /// where on the part the drag began, and where it is in its drawing.
    move_on_part: Option<(usize, glam::Vec3, [f32; 2])>,
    /// A corner of a bump or pocket being dragged on the part in the 3D
    /// view: which shape, which corner, and where on the part it was.
    corner_on_part: Option<(usize, usize, glam::Vec3)>,
    /// The height knob of a bump or pocket being dragged on the part: the
    /// detail, its height when the drag began, where the drag began on
    /// screen, and how far the mouse goes there for a millimetre outwards.
    height_on_part: Option<(usize, f32, egui::Pos2, egui::Vec2)>,
    /// The solids of the other parts shown with this one, by file.
    others: Vec<(String, Result<gc_blueprint::Mesh, String>)>,
    /// Of the other objects of the project: what their solids were made from.
    object_stamps: Vec<(String, u64)>,
    /// The photos of the objects that are not being drawn, by name, and
    /// whose the photo in `photo` is.
    photos: Vec<(String, Photo)>,
    photo_owner: String,
    /// The name of an object being typed.
    object_name: Option<String>,
    object_name_fresh: bool,
    /// Another part being dragged in the 3D view: which, where it was
    /// grabbed, and where it was then.
    moving_other: Option<(usize, glam::Vec3, [f32; 3])>,
    /// The view should take everything in again once the solids are there.
    refit_wanted: bool,
    /// The other parts are left out of the 3D view for now.
    hide_others: bool,
    /// For each of them: how much runs into this part, in mm3.
    clash: Vec<Option<f32>>,
    /// Making two faces touch: which other part, and the place clicked on
    /// it (which of its triangles, and where on it) once that is done.
    touch: Option<(usize, Option<(usize, f32, f32)>)>,
    /// What trying the whole way of a moving part found: which, and what.
    travel: Option<(usize, String)>,
    /// How far everything stands above the bed because one of them hangs
    /// below this part.
    raised: f32,
    /// The window that lists them is open.
    pub fit_open: bool,
    /// How much "Grow it" makes the selected outline wider, in mm.
    grow_by: f32,
    /// How far the flat drawing is zoomed in (1: it fits), and how far its
    /// paper is dragged from the middle, on the screen.
    zoom: f32,
    pan: egui::Vec2,
    /// Lettering being typed: the drawing and the place it begins.
    text_at: Option<(View, [f32; 2])>,
    /// The font file chosen for lettering (empty: the usual one), and the
    /// fonts found on this computer once they were looked for.
    text_font: String,
    fonts: Option<Vec<(String, String)>>,
    /// What is typed, how high its capitals are (mm), and sunk or raised.
    text_draft: (String, f32, bool),
    /// A corner (0) or handle end (1, -1) of a pen-drawn shape being pulled.
    curve_drag: Option<(usize, i8)>,
    /// The pen began on a face of the part in the 3D view: its near face?
    pen_face: Option<bool>,
    /// A shape being drawn on the part in the 3D view: where on the
    /// screen and on the part the drag began, and on which face.
    draw_on_part: Option<(egui::Pos2, glam::Vec3, View, bool)>,
    mesh: Mesh,
    slicing: Option<Receiver<Result<PathBuf, String>>>,
    slicer: Option<PathBuf>,
}

impl Session {
    pub fn new(mut bp: Blueprint, name: String) -> Self {
        // A part made from an STL file: read that file again.
        if let Some(body) = &mut bp.body {
            body.load();
        }
        let body_lines = [View::Front, View::Top, View::Side].map(|v| {
            bp.body
                .as_ref()
                .map_or(Vec::new(), |b| gc_blueprint::import::silhouette(b, v))
        });
        Session {
            bp,
            name,
            photo: None,
            trace: TraceOptions::default(),
            show_photo: true,
            case_wanted: None,
            keep_proportions: true,
            undo: Vec::new(),
            redo: Vec::new(),
            drag: None,
            soft: Vec::new(),
            body_lines,
            snapped: [0.0; 2],
            shaping: None,
            selected: None,
            outline: None,
            clip: None,
            overhang: 0.0,
            panel_open: false,
            add_bumps: false,
            print_tab: false,
            bed_on: false,
            bed_key: None,
            laid: None,
            tool: Tool::Pointer,
            frame_wall: 2.0,
            copies: (3, 10.0, 1, 10.0, 6),
            last_shape: gc_blueprint::tidy::Basic::Box,
            open_shapes: false,
            measure: Vec::new(),
            measure_text: String::new(),
            measure_way: 0,
            drawing_new: None,
            drag_whole: None,
            multi: Vec::new(),
            second: None,
            menu_do: None,
            menu_ok: false,
            menu_on_shape: false,
            keys_open: false,
            clip_group: Vec::new(),
            group: (View::Top, Vec::new()),
            group_turn: 0.0,
            group_times: 100.0,
            group_note: false,
            drag_group: None,
            band: None,
            drag_multi: None,
            brush: BrushMode::Off,
            brush_detail: false,
            brush_size: 14.0,
            pending_error: None,
            step: 0,
            shown: View::Front,
            built: None,
            upto: None,
            built_upto: None,
            cut: None,
            cut_from: 1,
            cut_away: None,
            ruler: Vec::new(),
            opened: None,
            built_cut: None,
            draw_on_part: None,
            pen: (View::Top, Vec::new()),
            pen_face: None,
            grow_by: 0.0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            text_at: None,
            text_draft: (String::new(), 8.0, false),
            text_font: String::new(),
            fonts: None,
            others: Vec::new(),
            object_stamps: Vec::new(),
            photos: Vec::new(),
            photo_owner: String::new(),
            object_name: None,
            object_name_fresh: false,
            moving_other: None,
            refit_wanted: false,
            hide_others: false,
            clash: Vec::new(),
            touch: None,
            travel: None,
            raised: 0.0,
            fit_open: false,
            curve_drag: None,
            move_on_part: None,
            corner_on_part: None,
            height_on_part: None,
            mesh: Mesh::default(),
            slicing: None,
            slicer: find_slicer(),
        }
    }

    /// A new hole of a plain shape in the drawing on screen, selected.
    fn add_hole(&mut self, kind: gc_blueprint::tidy::Basic) {
        let view = self.shown;
        let size = self.bp.view_size(view);
        self.checkpoint();
        self.add_outline(view, new_basic(kind, size));
    }

    /// Add an outline to a drawing as a hole (or a bump, when the strip
    /// says so) and select it. Gives its index in `all_loops`.
    fn add_outline(&mut self, view: View, points: Vec<[f32; 2]>) -> usize {
        let index = if self.add_bumps {
            self.bp.details.push(Detail {
                outline: points,
                raise: DETAIL_RAISE,
                both: false,
                far: false,
                pin: false,
                start: 0.0,
                slant: 0.0,
                more: Default::default(),
                view: Some(view),
            });
            self.bp.shape(view).loops.len() + self.bp.details_in(view).len() - 1
        } else {
            let loops = &mut self.bp.shape_mut(view).loops;
            loops.push(points);
            loops.len() - 1
        };
        self.outline = Some((view, index));
        self.selected = None;
        self.multi.clear();
        index
    }

    /// The selected bump or pocket.
    fn selected_detail(&self) -> Option<&Detail> {
        let (view, l) = self.outline?;
        self.bp.details.get(detail_at(&self.bp, view, l)?)
    }

    /// Make the pen's corners into a shape: a closed outline, or an open
    /// line with a bar along it. Begun on a face of the part, it becomes
    /// a bump on that face, standing on the surface there.
    fn pen_done(&mut self, closed: bool) {
        let view = self.pen.0;
        let size = self.bp.view_size(view);
        let mut nodes = std::mem::take(&mut self.pen.1);
        let face = self.pen_face.take();
        let made = |nodes: &[([f32; 2], [f32; 2])]| -> Vec<[f32; 2]> {
            pen_line(nodes, closed).into_iter().map(|p| p.map(|c| c.clamp(0.0, 1.0))).collect()
        };
        let mut points = made(&nodes);
        if points.len() < 2 {
            return;
        }
        self.checkpoint();
        let detail = |outline: Vec<[f32; 2]>, raise: f32, more: gc_blueprint::More| Detail {
            outline,
            raise,
            both: false,
            far: face == Some(false),
            pin: false,
            start: 0.0,
            slant: 0.0,
            more,
            view: Some(view),
        };
        if closed {
            // Wound the same way round as the plain shapes are.
            let area = |p: &[[f32; 2]]| -> f32 {
                (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum()
            };
            let like = gc_blueprint::tidy::basic(gc_blueprint::tidy::Basic::Box, [0.0, 0.0], size, size);
            if (area(&points) > 0.0) != (area(&like) > 0.0) {
                // (The corners the other way round, so they stay in step
                // with the outline made from them.)
                nodes.reverse();
                for node in &mut nodes {
                    node.1 = [-node.1[0], -node.1[1]];
                }
                points = made(&nodes);
            }
            if face.is_some() {
                self.bp.details.push(detail(points, DETAIL_RAISE, Default::default()));
                self.outline = loop_of_detail(&self.bp, self.bp.details.len() - 1);
            } else {
                let index = self.add_outline(view, points);
                self.outline = Some((view, index));
            }
        } else {
            if points.len() == 2 {
                // (An outline has three points at least.)
                let middle = [0, 1].map(|k| (points[0][k] + points[1][k]) / 2.0);
                points.insert(1, middle);
            }
            let more = gc_blueprint::More { sweep: 2.0, open: true, ..Default::default() };
            self.bp.details.push(detail(points, 1.0, more));
            self.outline = loop_of_detail(&self.bp, self.bp.details.len() - 1);
        }
        if face.is_some() {
            let i = self.bp.details.len() - 1;
            if let Some((tilt, sink, lift)) = gc_blueprint::stand_on(&self.bp, i) {
                let more = &mut self.bp.details[i].more;
                (more.tilt, more.sink, more.lift) = (tilt, sink, lift);
            }
        }
        // A bump or bar keeps its corners and handles, to pull them again.
        let curved = nodes.iter().any(|n| n.1 != [0.0; 2]);
        let kept: Vec<[f32; 4]> = nodes.iter().map(|(at, pull)| [at[0], at[1], pull[0], pull[1]]).collect();
        match self.outline.and_then(|(v, l)| detail_at(&self.bp, v, l)) {
            Some(d) if curved => self.bp.details[d].more.pen = kept,
            // (A hole: kept beside the drawing, and found by its shape.)
            None if curved && closed => {
                if self.bp.curves.len() >= 60 {
                    self.bp.curves.remove(0);
                }
                self.bp.curves.push((view, kept));
            }
            _ => {}
        }
        self.selected = None;
        self.tool = Tool::Pointer;
    }

    fn selected_detail_mut(&mut self) -> Option<&mut Detail> {
        let (view, l) = self.outline?;
        let i = detail_at(&self.bp, view, l)?;
        self.bp.details.get_mut(i)
    }

    /// How far the selected shape sticks out of the face (below zero: how
    /// deep it is sunk in). None for a hole that goes through, or when
    /// nothing fitting is selected.
    fn extrusion(&self) -> Option<f32> {
        self.selected_detail().map(|d| d.raise)
    }

    /// Turn the selected hole into a shape that sticks out `height` mm
    /// (below zero: a pocket that deep), or change one that already does.
    fn extrude_selected(&mut self, height: f32) -> Result<(), String> {
        let Some((view, l)) = self.outline.filter(|o| o.1 > 0) else {
            return Err("Click a hole or shape in the drawing first".into());
        };

        if let Some(d) = self.selected_detail_mut() {
            d.raise = height;
            return Ok(());
        }
        let outline = self.bp.remove_hole(view, l);
        self.bp.details.push(Detail {
            outline,
            raise: height,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: Some(view),
        });
        let index = self.bp.shape(view).loops.len() + self.bp.details_in(view).len() - 1;
        self.outline = Some((view, index));
        self.selected = None;
        self.multi.clear();
        Ok(())
    }

    /// The small box beside the extrude and hole-depth icons: how far,
    /// one face or both, and back to a hole right through.
    fn depth_box(&mut self, ui: &mut egui::Ui, sunk: bool) {
        let Some(height) = self.extrusion() else {
            ui.close();
            return;
        };
        ui.horizontal(|ui| {
            ui.label(if sunk { "Deep" } else { "Sticks out" });
            let mut amount = height.abs().max(0.1);
            let field = ui.add(
                egui::DragValue::new(&mut amount)
                    .speed(0.1)
                    .range(0.1..=if sunk { 200.0 } else { 50.0 })
                    .suffix(" mm")
                    .max_decimals(1),
            );
            if field.drag_started() || field.gained_focus() {
                self.checkpoint();
            }
            if field.changed() {
                let _ = self.extrude_selected(if sunk { -amount } else { amount });
            }
            // Which face: the one the drawing looks at, the one opposite, or both.
            let (near, far) = match self.outline.map(|o| o.0) {
                Some(View::Front) => ("front", "back"),
                Some(View::Side) => ("right", "left"),
                _ => ("top", "underside"),
            };
            let was = self.selected_detail().map_or(0, |d| if d.both { 2 } else { d.far as u8 });
            let mut face = was;
            ui.selectable_value(&mut face, 0, near)
                .on_hover_text(format!("Only on the {near} of the part"));
            ui.selectable_value(&mut face, 1, far)
                .on_hover_text(format!("Only on the {far} of the part"));
            ui.selectable_value(&mut face, 2, "both")
                .on_hover_text(format!("The same on the {near} and on the {far}"));
            if face != was {
                self.checkpoint();
                self.set_faces(face);
            }
            {
                let was = self.selected_detail().map_or(0.0, |d| d.slant);
                let mut slant = was;
                ui.label("slant");
                let field = ui
                    .add(
                        egui::DragValue::new(&mut slant)
                            .speed(0.5)
                            .range(0.0..=80.0)
                            .suffix("°")
                            .max_decimals(0),
                    )
                    .on_hover_text("Slanted sides. 0: straight. A bump gets narrower towards its top (a cone, a pyramid); a pocket towards its bottom (45° for a countersunk screw).");
                if field.drag_started() || field.gained_focus() {
                    self.checkpoint();
                }
                if slant != was {
                    if let Some(d) = self.selected_detail_mut() {
                        d.slant = slant;
                    }
                }
            }
            if sunk {
                let was = self.selected_detail().map_or(0.0, |d| d.start);
                let mut start = was;
                ui.label("from");
                let field = ui
                    .add(
                        egui::DragValue::new(&mut start)
                            .speed(0.1)
                            .range(0.0..=(amount - 0.1).max(0.0))
                            .suffix(" mm")
                            .max_decimals(1),
                    )
                    .on_hover_text("Where it begins, measured in from the face. 0: at the face. More: a hole inside the part that leaves the outer wall whole.");
                if field.drag_started() || field.gained_focus() {
                    self.checkpoint();
                }
                if start != was {
                    if let Some(d) = self.selected_detail_mut() {
                        d.start = start;
                    }
                }
                let was = self.selected_detail().is_some_and(|d| d.pin);
                let mut pin = was;
                ui.checkbox(&mut pin, "stands")
                    .on_hover_text("Instead of cutting, leave material standing up to this depth inside a deeper pocket drawn before it: a post, a rib or a divider");
                if pin != was {
                    self.checkpoint();
                    if let Some(d) = self.selected_detail_mut() {
                        d.pin = pin;
                    }
                }
            }
            ui.separator();
            if ui
                .button("frame")
                .on_hover_text("Keep only an edge this wide: the middle goes back level with the face. A bump becomes a frame or a ring, a pocket becomes a groove.")
                .clicked()
            {
                let wall = self.frame_wall;
                if !self.frame_selected(wall) {
                    self.pending_error = Some("The shape is too small for a frame that wide".into());
                }
            }
            ui.add(
                egui::DragValue::new(&mut self.frame_wall)
                    .speed(0.1)
                    .range(0.4..=50.0)
                    .suffix(" mm")
                    .max_decimals(1),
            );
            ui.separator();
            if icons::named(ui, "through-hole", "Make it a hole right through again").clicked() {
                self.checkpoint();
                self.make_hole_again();
                ui.close();
            }
        });
    }

    /// Make every corner of the selected shape `radius` mm round (0: sharp).
    fn round_selected(&mut self, radius: f32) -> bool {
        let Some((view, l)) = self.outline else {
            return false;
        };
        let size = self.bp.view_size(view);
        self.checkpoint();
        match loop_mut(&mut self.bp, view, l) {
            Some(points) => {
                *points = gc_blueprint::corners::rounded(points, radius, size);
                true
            }
            None => false,
        }
    }

    /// Pull the selected shape by a handle (see `CORNER`, `ROUND`, `BOX`)
    /// to `to` mm, as the mouse does.
    fn pull(&mut self, handle: usize, to: [f32; 2], even: bool, alone: bool, gap: f32) -> bool {
        let Some((view, l)) = self.outline else {
            return false;
        };
        let size = self.bp.view_size(view);
        let Some(points) = loop_mut(&mut self.bp, view, l).map(|p| p.clone()) else {
            return false;
        };
        let nodes = gc_blueprint::corners::nodes(&points, size);
        let Some(shaping) = Shaping::begin(view, l, handle, nodes, &points, size, alone) else {
            return false;
        };
        let new = shaping.pulled(to, even, gap, size);
        if let Some(points) = loop_mut(&mut self.bp, view, l) {
            *points = new;
        }
        true
    }

    /// Make the selected bump a frame (or the selected pocket a groove)
    /// `wall` mm wide: the same shape, that much smaller, is put inside it
    /// level with the face. False when it is too small for that.
    fn frame_selected(&mut self, wall: f32) -> bool {
        let Some((view, mm, Some(detail))) = self.selected_shape() else {
            return false;
        };
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &mm {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        if wall <= 0.0 || w <= 2.0 * wall + 0.2 || h <= 2.0 * wall + 0.2 {
            return false;
        }
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let k = [(w - 2.0 * wall) / w, (h - 2.0 * wall) / h];
        let inner: Vec<[f32; 2]> = mm
            .iter()
            .map(|p| [c[0] + (p[0] - c[0]) * k[0], c[1] + (p[1] - c[1]) * k[1]])
            .collect();
        self.checkpoint();
        // Inside the frame the face is put back: cut down for a bump,
        // left standing (a pocket only takes away unless told to) for a
        // pocket.
        let level = Detail {
            raise: 0.0,
            pin: detail.raise < 0.0,
            ..detail
        };
        self.add_copy(view, &inner, Some(&level))
    }

    /// Which face the selected bump or pocket is on: 0 the one the
    /// drawing looks at, 1 the opposite one, 2 both.
    fn set_faces(&mut self, face: u8) {
        if let Some(d) = self.selected_detail_mut() {
            d.both = face == 2;
            d.far = face == 1;
        }
    }

    /// Turn the selected bump or pocket back into a hole right through.
    fn make_hole_again(&mut self) {
        let Some((view, l)) = self.outline else {
            return;
        };
        let Some(i) = detail_at(&self.bp, view, l) else {
            return;
        };
        let detail = self.bp.details.remove(i);
        let loops = &mut self.bp.shape_mut(view).loops;
        loops.push(detail.outline);
        self.outline = Some((view, loops.len() - 1));
        self.selected = None;
        self.multi.clear();
    }

    /// The selected hole, bump or pocket: its points in mm and, for a bump
    /// or pocket, how far it is raised and whether on both faces.
    #[allow(clippy::type_complexity)]
    fn selected_shape(&self) -> Option<(View, Vec<[f32; 2]>, Option<Detail>)> {
        let (view, l) = self.outline.filter(|o| o.1 > 0)?;
        let size = self.bp.view_size(view);
        let own = self.bp.shape(view).loops.len();
        let points = all_loops(&self.bp, view).loops.get(l)?.clone();
        let _ = own;
        let detail = self.selected_detail().cloned();
        let mm = points.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
        Some((view, mm, detail))
    }

    /// Add a shape given in mm, as a hole or as a bump or pocket like the
    /// one it was copied from. False when it does not lie in the drawing.
    fn add_copy(&mut self, view: View, mm: &[[f32; 2]], detail: Option<&Detail>) -> bool {
        let size = self.bp.view_size(view);
        let fits = mm
            .iter()
            .all(|p| (-0.01..=size[0] + 0.01).contains(&p[0]) && (-0.01..=size[1] + 0.01).contains(&p[1]));
        if !fits {
            return false;
        }
        let outline: Vec<[f32; 2]> = mm
            .iter()
            .map(|p| [(p[0] / size[0]).clamp(0.0, 1.0), (p[1] / size[1]).clamp(0.0, 1.0)])
            .collect();
        match detail {
            Some(like) => self.bp.details.push(Detail {
                outline,
                view: Some(view),
                ..like.clone()
            }),
            None => self.bp.shape_mut(view).loops.push(outline),
        }
        true
    }

    /// Copies of the selected shape in rows: `across` of them `step[0]` mm
    /// apart, `up` rows `step[1]` mm apart (the selected one is the first).
    /// Gives how many were added; copies that fall off the drawing are left out.
    fn copies_grid(&mut self, across: usize, up: usize, step: [f32; 2]) -> usize {
        let Some((view, mm, detail)) = self.selected_shape() else {
            return 0;
        };
        self.checkpoint();
        let mut added = 0;
        for j in 0..up.max(1) {
            for i in 0..across.max(1) {
                if i == 0 && j == 0 {
                    continue;
                }
                let shift = [i as f32 * step[0], j as f32 * step[1]];
                let moved: Vec<[f32; 2]> =
                    mm.iter().map(|p| [p[0] + shift[0], p[1] + shift[1]]).collect();
                added += self.add_copy(view, &moved, detail.as_ref()) as usize;
            }
        }
        added
    }

    /// Copies of the selected shape in a ring around `centre` (mm), `count`
    /// in all with the selected one. Gives how many were added.
    fn copies_ring(&mut self, count: usize, centre: [f32; 2]) -> usize {
        let Some((view, mm, detail)) = self.selected_shape() else {
            return 0;
        };
        self.checkpoint();
        let mut added = 0;
        for i in 1..count.max(1) {
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / count as f32).sin_cos();
            let turned: Vec<[f32; 2]> = mm
                .iter()
                .map(|p| {
                    let (x, y) = (p[0] - centre[0], p[1] - centre[1]);
                    [centre[0] + x * cos - y * sin, centre[1] + x * sin + y * cos]
                })
                .collect();
            if self.add_copy(view, &turned, detail.as_ref()) {
                added += 1;
                let size = self.bp.view_size(view);
                if let (Some(like), Some(copy)) = (&detail, self.bp.details.last_mut()) {
                    // What it leans to and changes into turns along.
                    let [a, b] = like.more.lean.map(|d| d.to_radians().tan());
                    copy.more.lean = [a * cos - b * sin, a * sin + b * cos].map(|t| t.atan().to_degrees());
                    let [a, b] = like.more.tilt.map(|d| d.to_radians().tan());
                    copy.more.tilt = [a * cos - b * sin, a * sin + b * cos].map(|t| t.atan().to_degrees());
                    if !like.more.top.is_empty() {
                        let top = gc_blueprint::tidy::placed(&like.more.top, &like.outline, size);
                        let degrees = i as f32 * 360.0 / count as f32;
                        let around: Vec<[f32; 2]> = {
                            let (lo, hi) = gc_blueprint::tidy::box_mm(&like.outline, size);
                            let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
                            let (lo, hi) = gc_blueprint::tidy::box_mm(&copy.outline, size);
                            let to = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
                            let (sin, cos) = degrees.to_radians().sin_cos();
                            top.iter()
                                .map(|p| {
                                    let (x, y) = (p[0] * size[0] - c[0], p[1] * size[1] - c[1]);
                                    [(to[0] + x * cos - y * sin) / size[0], (to[1] + x * sin + y * cos) / size[1]]
                                })
                                .collect()
                        };
                        copy.more.top = gc_blueprint::tidy::within(&around, &copy.outline, size);
                    }
                }
            }
        }
        added
    }

    /// A mirrored copy of the selected shape on the other half of the
    /// drawing: left to right when `across`, else top to bottom.
    fn mirror_copy(&mut self, across: bool) -> bool {
        let Some((view, mm, detail)) = self.selected_shape() else {
            return false;
        };
        let size = self.bp.view_size(view);
        self.checkpoint();
        let mut flipped: Vec<[f32; 2]> = mm
            .iter()
            .map(|p| if across { [size[0] - p[0], p[1]] } else { [p[0], size[1] - p[1]] })
            .collect();
        flipped.reverse();
        let added = self.add_copy(view, &flipped, detail.as_ref());
        if let (true, Some(_), Some(copy)) = (added, &detail, self.bp.details.last_mut()) {
            copy.more.flip(across, !across);
        }
        added
    }

    /// Mirrored copies in the three other corners of the drawing.
    fn mirror_four(&mut self) -> bool {
        let Some((view, mm, detail)) = self.selected_shape() else {
            return false;
        };
        let size = self.bp.view_size(view);
        self.checkpoint();
        let mut all = true;
        for (fx, fy) in [(true, false), (false, true), (true, true)] {
            let mut copy: Vec<[f32; 2]> = mm
                .iter()
                .map(|p| {
                    [
                        if fx { size[0] - p[0] } else { p[0] },
                        if fy { size[1] - p[1] } else { p[1] },
                    ]
                })
                .collect();
            if fx != fy {
                copy.reverse();
            }
            let added = self.add_copy(view, &copy, detail.as_ref());
            if let (true, Some(_), Some(copy)) = (added, &detail, self.bp.details.last_mut()) {
                copy.more.flip(fx, fy);
            }
            all &= added;
        }
        all
    }

    /// While looking back (`upto`): when one shape was added since there
    /// were `before` of them, it goes in at the point looked back to, not
    /// at the end, and is shown.
    fn place_added(&mut self, before: usize) -> bool {
        let Some(steps) = self.upto else {
            return false;
        };
        if self.bp.details.len() != before + 1 || steps >= before {
            return false;
        }
        let added = self.bp.details.pop().expect("one was added");
        self.bp.details.insert(steps, added);
        self.upto = Some(steps + 1);
        self.outline = None;
        self.selected = None;
        true
    }

    /// Make the outside of a drawing a plain shape that fills it.
    fn set_outside(&mut self, view: View, kind: gc_blueprint::tidy::Basic) {
        let size = self.bp.view_size(view);
        self.checkpoint();
        self.bp.shape_mut(view).loops[0] = gc_blueprint::tidy::basic(kind, [0.0, 0.0], size, size);
    }

    /// The distance between the two measured things, the way it is
    /// measured now.
    fn measured(&self) -> Option<f32> {
        let [a, b] = self.measure[..] else {
            return None;
        };
        let (a, b) = (thing_pos(&self.bp, a)?, thing_pos(&self.bp, b)?);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        Some(match self.measure_way {
            1 => dx.abs(),
            2 => dy.abs(),
            _ => (dx * dx + dy * dy).sqrt(),
        })
    }

    /// Make the distance between the two measured things `wanted` mm:
    /// the second one moves. False when that cannot be done.
    fn set_measured(&mut self, wanted: f32) -> bool {
        let [a, b] = self.measure[..] else {
            return false;
        };
        let (Some(pa), Some(pb)) = (thing_pos(&self.bp, a), thing_pos(&self.bp, b)) else {
            return false;
        };
        if !wanted.is_finite() || wanted < 0.0 {
            return false;
        }
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
        let delta = match self.measure_way {
            1 => [sign(dx) * wanted - dx, 0.0],
            2 => [0.0, sign(dy) * wanted - dy],
            _ => {
                let d = (dx * dx + dy * dy).sqrt();
                if d < 0.01 {
                    return false;
                }
                let k = wanted / d - 1.0;
                [dx * k, dy * k]
            }
        };
        self.checkpoint();
        move_thing(&mut self.bp, b, delta);
        true
    }

    /// The box in mm a shape is drawn in, from where the mouse went down
    /// to where it is now (both 0..1 of the drawing). `even` makes it as
    /// high as it is wide; `from_middle` grows it around the first point.
    fn drawn_box(
        size: [f32; 2],
        start: [f32; 2],
        now: [f32; 2],
        even: bool,
        from_middle: bool,
    ) -> ([f32; 2], [f32; 2]) {
        let a = [start[0] * size[0], start[1] * size[1]];
        let b = [now[0] * size[0], now[1] * size[1]];
        let mut d = [b[0] - a[0], b[1] - a[1]];
        if even {
            let side = d[0].abs().max(d[1].abs());
            d = [side.copysign(d[0]), side.copysign(d[1])];
        }
        let (p, q) = if from_middle {
            ([a[0] - d[0], a[1] - d[1]], [a[0] + d[0], a[1] + d[1]])
        } else {
            (a, [a[0] + d[0], a[1] + d[1]])
        };
        (
            [p[0].min(q[0]), p[1].min(q[1])],
            [p[0].max(q[0]), p[1].max(q[1])],
        )
    }

    /// Move the selected outline by millimetres (it stays inside the drawing).
    /// Move the shapes of the group together, by a part of the drawing;
    /// they stop together at the edge of the paper.
    fn shift_group(&mut self, by: [f32; 2]) {
        let (view, group) = self.group.clone();
        let loops = all_loops(&self.bp, view).loops;
        let (mut dx, mut dy) = (by[0], by[1]);
        for q in group.iter().filter_map(|&l| loops.get(l)).flatten() {
            dx = dx.clamp(-q[0], 1.0 - q[0]);
            dy = dy.clamp(-q[1], 1.0 - q[1]);
        }
        for &l in &group {
            if let Some(points) = loop_mut(&mut self.bp, view, l) {
                for q in points.iter_mut() {
                    *q = [q[0] + dx, q[1] + dy];
                }
            }
        }
    }

    /// The low side, middle and high side of each shape of the group,
    /// across (`k` 0) or up and down (1), as parts of the drawing.
    fn group_spans(&self, k: usize) -> Vec<(usize, [f32; 3])> {
        let loops = all_loops(&self.bp, self.group.0).loops;
        self.group
            .1
            .iter()
            .filter_map(|&l| {
                let (lo, hi) = loops.get(l)?.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
                Some((l, [lo, (lo + hi) / 2.0, hi]))
            })
            .collect()
    }

    /// Line the shapes of the group up: their low sides (`which` 0),
    /// middles (1) or high sides (2) in one line, that of the group.
    fn align_group(&mut self, k: usize, which: usize) {
        let spans = self.group_spans(k);
        let (lo, hi) = spans.iter().fold((f32::MAX, f32::MIN), |(lo, hi), s| (lo.min(s.1[0]), hi.max(s.1[2])));
        let goal = [lo, (lo + hi) / 2.0, hi][which];
        self.checkpoint();
        let view = self.group.0;
        for (l, span) in spans {
            if let Some(points) = loop_mut(&mut self.bp, view, l) {
                for q in points.iter_mut() {
                    q[k] += goal - span[which];
                }
            }
        }
    }

    /// Turn the shapes of the group together about the middle of the
    /// group, by so many degrees (left is more), and make them `times`
    /// as big from there. Nothing happens when they would leave the paper.
    fn turn_group(&mut self, degrees: f32, times: f32) -> bool {
        let (view, group) = self.group.clone();
        let size = self.bp.view_size(view);
        let loops = all_loops(&self.bp, view).loops;
        let all: Vec<[f32; 2]> =
            group.iter().filter_map(|&l| loops.get(l)).flatten().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
        if all.is_empty() {
            return false;
        }
        let (lo, hi) = all.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
        });
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let (sin, cos) = degrees.to_radians().sin_cos();
        let moved = |p: [f32; 2]| {
            let (x, y) = ((p[0] * size[0] - middle[0]) * times, (p[1] * size[1] - middle[1]) * times);
            [(middle[0] + x * cos - y * sin) / size[0], (middle[1] + x * sin + y * cos) / size[1]]
        };
        let fits = group
            .iter()
            .filter_map(|&l| loops.get(l))
            .flatten()
            .all(|p| moved(*p).iter().all(|c| (-1e-4..=1.0001).contains(c)));
        if !fits {
            return false;
        }
        self.checkpoint();
        for &l in &group {
            if let Some(points) = loop_mut(&mut self.bp, view, l) {
                for q in points.iter_mut() {
                    *q = moved(*q).map(|c| c.clamp(0.0, 1.0));
                }
            }
        }
        true
    }

    /// The same room between each shape of the group and the next; the
    /// two outermost stay where they are.
    fn space_group(&mut self, k: usize) {
        let mut spans = self.group_spans(k);
        if spans.len() < 3 {
            return;
        }
        spans.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
        let (from, to) = (spans[0].1[0], spans[spans.len() - 1].1[2]);
        let taken: f32 = spans.iter().map(|s| s.1[2] - s.1[0]).sum();
        let room = (to - from - taken) / (spans.len() - 1) as f32;
        self.checkpoint();
        let view = self.group.0;
        let mut at = from;
        for (l, span) in spans {
            if let Some(points) = loop_mut(&mut self.bp, view, l) {
                for q in points.iter_mut() {
                    q[k] += at - span[0];
                }
            }
            at += span[2] - span[0] + room;
        }
    }

    /// Remember the shapes of the group, for pasting. False without a group.
    fn copy_group(&mut self) -> bool {
        let (view, group) = self.group.clone();
        if group.len() < 2 {
            return false;
        }
        let size = self.bp.view_size(view);
        let loops = all_loops(&self.bp, view).loops;
        self.clip_group = group
            .iter()
            .filter_map(|&l| {
                let mm = loops.get(l)?.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
                Some((mm, detail_at(&self.bp, view, l).map(|d| self.bp.details[d].clone())))
            })
            .collect();
        self.clip = None;
        true
    }

    /// Put the copied shapes into the drawing on screen, a little beside
    /// where they came from (made smaller together when they do not fit),
    /// and select them. False when no group was copied.
    fn paste_group(&mut self) -> bool {
        if self.clip_group.is_empty() {
            return false;
        }
        let view = self.shown;
        let size = self.bp.view_size(view);
        let (lo, hi) = self.clip_group.iter().flat_map(|c| c.0.iter()).fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
        });
        let fit = (size[0] * 0.9 / (hi[0] - lo[0]).max(1e-3)).min(size[1] * 0.9 / (hi[1] - lo[1]).max(1e-3)).min(1.0);
        let step = (size[0].min(size[1]) * 0.08).clamp(0.5, 4.0);
        let mut shift = [step, -step];
        let far = [lo[0] + (hi[0] - lo[0]) * fit, lo[1] + (hi[1] - lo[1]) * fit];
        for k in 0..2 {
            if far[k] + shift[k] > size[k] || lo[k] + shift[k] < 0.0 {
                shift[k] = -shift[k];
            }
            shift[k] = shift[k].clamp(-lo[k], (size[k] - far[k]).max(-lo[k]));
        }
        self.checkpoint();
        let (mut holes, mut details) = (0, 0);
        for (mm, detail) in self.clip_group.clone() {
            let points: Vec<[f32; 2]> = mm
                .iter()
                .map(|p| {
                    let at = [lo[0] + (p[0] - lo[0]) * fit + shift[0], lo[1] + (p[1] - lo[1]) * fit + shift[1]];
                    [(at[0] / size[0]).clamp(0.0, 1.0), (at[1] / size[1]).clamp(0.0, 1.0)]
                })
                .collect();
            match detail {
                Some(mut twin) => {
                    twin.outline = points;
                    twin.view = Some(view);
                    twin.more.group = 0;
                    twin.more.locked = false;
                    self.bp.details.push(twin);
                    details += 1;
                }
                None => {
                    self.bp.shape_mut(view).loops.push(points);
                    holes += 1;
                }
            }
        }
        let own = self.bp.shape(view).loops.len();
        let all = own + self.bp.details_in(view).len();
        self.group = (view, (own - holes..own).chain(all - details..all).collect());
        (self.outline, self.second, self.selected) = (None, None, None);
        self.multi.clear();
        true
    }

    /// Keep the selected shapes together from now on (`keep`), or let
    /// them go: each on its own again.
    fn keep_together(&mut self, keep: bool) {
        let (view, group) = self.group.clone();
        if group.len() < 2 {
            return;
        }
        self.checkpoint();
        let number = if keep {
            let used = self.bp.hole_groups.iter().map(|g| g.2).chain(self.bp.details.iter().map(|d| d.more.group));
            used.max().unwrap_or(0) + 1
        } else {
            0
        };
        for l in group {
            set_group(&mut self.bp, view, l, number);
        }
    }

    /// Lock what is selected: it stays where it is and the mouse goes
    /// past it. False when nothing is selected.
    fn lock_selected(&mut self) -> bool {
        let (view, mut which) = self.group.clone();
        let view = match self.outline.filter(|o| which.len() < 2 && o.1 > 0) {
            Some((v, l)) => {
                which = vec![l];
                v
            }
            None => view,
        };
        if which.is_empty() || which.contains(&0) {
            return false;
        }
        self.checkpoint();
        for l in which {
            match detail_at(&self.bp, view, l) {
                Some(d) => self.bp.details[d].more.locked = true,
                None => self.bp.hole_locks.push((view, l)),
            }
        }
        self.group.1.clear();
        self.multi.clear();
        (self.outline, self.second, self.selected) = (None, None, None);
        true
    }

    /// Nothing is locked any more.
    fn unlock_all(&mut self) {
        if !self.any_locked() {
            return;
        }
        self.checkpoint();
        self.bp.hole_locks.clear();
        for d in &mut self.bp.details {
            d.more.locked = false;
        }
    }

    fn any_locked(&self) -> bool {
        !self.bp.hole_locks.is_empty() || self.bp.details.iter().any(|d| d.more.locked)
    }

    /// Whether the selected shapes are all of one kept-together group.
    fn is_kept(&self) -> bool {
        let (view, group) = &self.group;
        let number = group.first().map_or(0, |&l| group_number(&self.bp, *view, l));
        number != 0 && group.iter().all(|&l| group_number(&self.bp, *view, l) == number)
    }

    /// A copy of every shape of the group, a little aside; the copies
    /// are the group from then on. False when there is no group.
    fn duplicate_group(&mut self) -> bool {
        let (view, group) = self.group.clone();
        if group.len() < 2 {
            return false;
        }
        let size = self.bp.view_size(view);
        let loops = all_loops(&self.bp, view).loops;
        // A few millimetres aside, the other way when that leaves the paper.
        let step = (size[0].min(size[1]) * 0.08).clamp(0.5, 4.0);
        let mut by = [step / size[0], -step / size[1]];
        for k in 0..2 {
            let leaves = group.iter().filter_map(|&l| loops.get(l)).flatten().any(|q| q[k] + by[k] > 1.0 || q[k] + by[k] < 0.0);
            if leaves {
                by[k] = -by[k];
            }
        }
        self.checkpoint();
        let (mut holes, mut details) = (0, 0);
        for &l in &group {
            let Some(points) = loops.get(l) else { continue };
            let moved: Vec<[f32; 2]> =
                points.iter().map(|p| [(p[0] + by[0]).clamp(0.0, 1.0), (p[1] + by[1]).clamp(0.0, 1.0)]).collect();
            match detail_at(&self.bp, view, l) {
                Some(d) => {
                    let mut twin = self.bp.details[d].clone();
                    twin.outline = moved;
                    twin.view = Some(view);
                    twin.more.group = 0;
                    twin.more.locked = false;
                    self.bp.details.push(twin);
                    details += 1;
                }
                None => {
                    self.bp.shape_mut(view).loops.push(moved);
                    holes += 1;
                }
            }
        }
        let own = self.bp.shape(view).loops.len();
        let all = own + self.bp.details_in(view).len();
        self.group.1 = (own - holes..own).chain(all - details..all).collect();
        true
    }

    /// Delete every shape of the group.
    fn delete_group(&mut self) {
        let view = self.group.0;
        let mut group = std::mem::take(&mut self.group.1);
        self.checkpoint();
        group.sort_unstable_by(|a, b| b.cmp(a));
        for l in group {
            self.outline = Some((view, l));
            self.delete_outline();
        }
    }

    fn nudge(&mut self, delta: [f32; 2]) -> bool {
        if self.group.1.len() > 1 {
            let size = self.bp.view_size(self.group.0);
            self.checkpoint();
            self.shift_group([delta[0] / size[0], delta[1] / size[1]]);
            return true;
        }
        let Some((view, l)) = self.outline else {
            return false;
        };
        self.checkpoint();
        move_thing(&mut self.bp, Thing::Outline(view, l), delta);
        true
    }

    /// Put the selected outline in the middle of the drawing, across
    /// (`across`) or up and down.
    fn centre_outline(&mut self, across: bool) {
        let Some((view, l)) = self.outline else {
            return;
        };
        let size = self.bp.view_size(view);
        let Some(points) = all_loops(&self.bp, view).loops.get(l).cloned() else {
            return;
        };
        let (lo, hi) = gc_blueprint::tidy::box_mm(&points, size);
        let k = if across { 0 } else { 1 };
        let mut delta = [0.0; 2];
        delta[k] = size[k] / 2.0 - (lo[k] + hi[k]) / 2.0;
        self.nudge(delta);
    }

    /// Turn the selected outline a quarter.
    fn turn_outline(&mut self, quarters: i32) {
        let Some((view, l)) = self.outline else {
            return;
        };
        let size = self.bp.view_size(view);
        let Some(points) = all_loops(&self.bp, view).loops.get(l).cloned() else {
            return;
        };
        if let Some(turned) = gc_blueprint::tidy::quarter_turn(&points, quarters, size) {
            self.checkpoint();
            if let Some(target) = loop_mut(&mut self.bp, view, l) {
                *target = turned;
            }
        }
    }

    /// Remove the selected hole or detail (never the outside).
    /// Make one shape of the two that are selected: the first takes the
    /// new outline, the second is gone. False when there is nothing to do.
    fn combine(&mut self, how: gc_blueprint::combine::How) -> bool {
        let (Some((view, a)), Some((other, b))) = (self.outline, self.second) else {
            return false;
        };
        if view != other || a == 0 || b == 0 || a == b {
            return false;
        }
        let size = self.bp.view_size(view);
        let loops = all_loops(&self.bp, view).loops;
        let (Some(first), Some(second)) = (loops.get(a), loops.get(b)) else {
            return false;
        };
        let mm = |l: &[[f32; 2]]| -> Vec<[f32; 2]> { l.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect() };
        let way = signed_area(first) > 0.0;
        let mut pieces = gc_blueprint::combine::combined(&mm(first), &mm(second), how).into_iter().map(|piece| {
            let mut new: Vec<[f32; 2]> =
                piece.iter().map(|p| [(p[0] / size[0]).clamp(0.0, 1.0), (p[1] / size[1]).clamp(0.0, 1.0)]).collect();
            if (signed_area(&new) > 0.0) != way {
                new.reverse();
            }
            new
        });
        let Some(new) = pieces.next() else {
            return false;
        };
        // (Cut in two or more: every further piece is a shape of its own.)
        let rest: Vec<Vec<[f32; 2]>> = pieces.collect();
        self.checkpoint();
        if let Some(points) = loop_mut(&mut self.bp, view, a) {
            *points = new;
        }
        // (An ordinary outline from here on.)
        if let Some(d) = detail_at(&self.bp, view, a) {
            let more = &mut self.bp.details[d].more;
            more.pen.clear();
            more.words.clear();
        }
        self.outline = Some((view, b));
        self.delete_outline();
        let a = if b < a { a - 1 } else { a };
        match detail_at(&self.bp, view, a) {
            Some(d) => {
                for piece in rest {
                    let mut twin = self.bp.details[d].clone();
                    twin.outline = piece;
                    self.bp.details.push(twin);
                }
            }
            None => self.bp.shape_mut(view).loops.extend(rest),
        }
        self.outline = Some((view, a));
        self.second = None;
        self.selected = None;
        true
    }

    fn delete_outline(&mut self) {
        let Some((view, l)) = self.outline else {
            return;
        };
        let own = self.bp.shape(view).loops.len();
        if l >= own {
            remove_detail(&mut self.bp, view, l);
        } else if l > 0 {
            self.bp.remove_hole(view, l);
        } else {
            return;
        }
        self.selected = None;
        self.outline = None;
    }

    /// Copy the selected outline. False when none is selected.
    fn copy_outline(&mut self) -> bool {
        let Some((view, l)) = self.outline else {
            return false;
        };
        let size = self.bp.view_size(view);
        let own = self.bp.shape(view).loops.len();
        let Some(points) = all_loops(&self.bp, view).loops.get(l).cloned() else {
            return false;
        };
        let _ = own;
        let raise = self.selected_detail().map(|d| d.raise);
        let mm = points
            .iter()
            .map(|p| [p[0] * size[0], p[1] * size[1]])
            .collect();
        self.clip = Some((mm, raise));
        self.clip_group.clear();
        true
    }

    /// Put the copied outline into the drawing on screen, a little beside
    /// where it came from, and select it. False when nothing was copied.
    fn paste_outline(&mut self) -> bool {
        let Some((mut mm, raise)) = self.clip.clone() else {
            return false;
        };
        let view = self.shown;
        let size = self.bp.view_size(view);
        let bounds = |mm: &[[f32; 2]]| {
            mm.iter().fold(
                ([f32::MAX; 2], [f32::MIN; 2]),
                |(lo, hi), p| {
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                },
            )
        };
        // Made smaller when it does not fit this drawing.
        let (lo, hi) = bounds(&mm);
        let fit = (size[0] * 0.9 / (hi[0] - lo[0]).max(1e-3))
            .min(size[1] * 0.9 / (hi[1] - lo[1]).max(1e-3))
            .min(1.0);
        for p in &mut mm {
            *p = [lo[0] + (p[0] - lo[0]) * fit, lo[1] + (p[1] - lo[1]) * fit];
        }
        // A few millimetres aside, and kept inside the drawing.
        let (lo, hi) = bounds(&mm);
        let step = (size[0].min(size[1]) * 0.08).clamp(0.5, 4.0);
        let mut shift = [step, -step];
        for k in 0..2 {
            if hi[k] + shift[k] > size[k] || lo[k] + shift[k] < 0.0 {
                shift[k] = -shift[k];
            }
            shift[k] = shift[k].clamp(-lo[k], size[k] - hi[k]);
        }
        for p in &mut mm {
            *p = [p[0] + shift[0], p[1] + shift[1]];
        }
        self.checkpoint();
        let points: Vec<[f32; 2]> = mm
            .iter()
            .map(|p| [(p[0] / size[0]).clamp(0.0, 1.0), (p[1] / size[1]).clamp(0.0, 1.0)])
            .collect();
        let as_detail = true;
        let index = match raise {
            Some(raise) if as_detail => {
                self.bp.details.push(gc_blueprint::Detail {
                    outline: points,
                    raise,
                    both: false,
                    far: false,
                    pin: false,
                    start: 0.0,
                    slant: 0.0,
                    more: Default::default(),
                    view: Some(view),
                });
                self.bp.shape(view).loops.len() + self.bp.details_in(view).len() - 1
            }
            _ => {
                let loops = &mut self.bp.shape_mut(view).loops;
                loops.push(points);
                loops.len() - 1
            }
        };
        // The next paste lands beside this one.
        self.clip = Some((mm, raise));
        self.outline = Some((view, index));
        self.selected = None;
        self.multi.clear();
        true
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
            self.multi.clear();
        }
    }

    pub fn redo(&mut self) {
        if let Some(new) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.bp, new));
            self.selected = None;
            self.multi.clear();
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
        // What was drawn on the front is now drawn on the top, and back.
        for d in &mut bp.details {
            d.view = match d.view {
                Some(View::Front) => Some(View::Top),
                Some(View::Top) => Some(View::Front),
                other => other,
            };
        }
        if let Some(body) = &mut bp.body {
            body.lay_flat();
            self.body_lines.swap(0, 1);
            self.body_lines[2] = gc_blueprint::import::silhouette(body, View::Side);
        }
        self.shown = bp.detail_view;
        self.outline = None;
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

    /// Open step `n` (1-based) of the guide.
    pub fn set_step(&mut self, n: usize) {
        if n == 6 {
            self.open_shapes = true;
            return;
        }
        if n == 8 {
            // For the self-test: a box drawn, its corners rounded with the
            // ring, made wider by a handle, and left selected.
            let view = self.shown;
            let size = self.bp.view_size(view);
            let (w, h) = (size[0], size[1]);
            self.add_outline(
                view,
                gc_blueprint::tidy::basic(gc_blueprint::tidy::Basic::Box, [w * 0.25, h * 0.3], [w * 0.55, h * 0.7], size),
            );
            self.pull(ROUND, [w * 0.25 + 6.0, h * 0.3 + 6.0], false, false, 0.0);
            self.pull(BOX + 3, [w * 0.75, h * 0.5], false, false, 0.0);
            return;
        }
        if n == 7 {
            // For the self-test: the first hole extruded.
            self.outline = Some((self.shown, 1));
            let _ = self.extrude_selected(DETAIL_RAISE);
            self.set_faces(2);
            return;
        }
        if n == 5 {
            // For the self-test: the measure tool with the first hole and
            // a corner of the outside picked.
            self.tool = Tool::Measure;
            self.measure = vec![Thing::Outline(self.shown, 1), Thing::Point(self.shown, 0, 0)];
            self.measure_text = self.measured().map_or(String::new(), |d| format!("{d:.1}"));
            return;
        }
        // One past the last step: the print settings tab.
        self.print_tab = n > STEPS.len();
        self.step = n.clamp(1, STEPS.len()) - 1;
        self.panel_open = !self.print_tab;
    }

    /// Remove all the points selected together. An outline keeps at least
    /// three points; a hole or detail that would have fewer goes entirely.
    fn remove_selected_points(&mut self) {
        let mut groups: std::collections::BTreeMap<(usize, usize), Vec<usize>> =
            std::collections::BTreeMap::new();
        let view_index = |v: View| View::ALL.iter().position(|x| *x == v).unwrap_or(0);
        for &(view, l, i) in &self.multi {
            if i < CORNER {
                groups.entry((view_index(view), l)).or_default().push(i);
            }
        }
        // Later outlines first, so removing one does not renumber the rest.
        for ((v, l), mut indices) in groups.into_iter().rev() {
            let view = View::ALL[v];
            let own = self.bp.shape(view).loops.len();
            indices.sort_unstable();
            indices.dedup();
            let Some(points) = loop_mut(&mut self.bp, view, l) else {
                continue;
            };
            if points.len() - indices.len().min(points.len()) >= 3 {
                for i in indices.into_iter().rev() {
                    if i < points.len() {
                        points.remove(i);
                    }
                }
            } else if l >= own {
                remove_detail(&mut self.bp, view, l);
            } else if l > 0 {
                self.bp.remove_hole(view, l);
            } else {
                for i in indices.into_iter().rev() {
                    if points.len() > 3 && i < points.len() {
                        points.remove(i);
                    }
                }
            }
        }
        self.multi.clear();
        self.selected = None;
        self.outline = None;
    }

    /// What measurements apply to: two things (the distance between them,
    /// the second one moves) or one thing (its place on the paper).
    fn picked(&self) -> Vec<Thing> {
        let as_thing = |(v, l, i): PointRef| {
            if i >= CENTRE {
                Thing::Outline(v, l)
            } else {
                Thing::Point(v, l, i)
            }
        };
        let things: Vec<Thing> = if self.tool == Tool::Measure {
            self.measure.clone()
        } else if let [a, b] = self.multi[..] {
            vec![as_thing(a), as_thing(b)]
        } else if self.multi.len() > 2 {
            Vec::new()
        } else if let (Some(a), Some(b)) = (self.outline, self.second) {
            vec![Thing::Outline(a.0, a.1), Thing::Outline(b.0, b.1)]
        } else if let Some(point) = self.selected {
            vec![as_thing(point)]
        } else if let Some((v, l)) = self.outline.filter(|o| o.1 > 0) {
            vec![Thing::Outline(v, l)]
        } else {
            Vec::new()
        };
        let same_view = things.windows(2).all(|w| w[0].view() == w[1].view());
        if same_view && things.iter().all(|t| thing_pos(&self.bp, *t).is_some()) {
            things
        } else {
            Vec::new()
        }
    }

    pub fn is_slicing(&self) -> bool {
        self.slicing.is_some()
    }

    fn remove_point(&mut self, (view, outline, index): PointRef) {
        if index >= CORNER {
            return; // a circle's handles are not points
        }
        let own = self.bp.shape(view).loops.len();
        let Some(points) = loop_mut(&mut self.bp, view, outline) else {
            return;
        };
        if points.len() > 3 {
            points.remove(index.min(points.len() - 1));
        } else if outline >= own {
            remove_detail(&mut self.bp, view, outline);
        } else if outline > 0 {
            // A hole with fewer than three points is no hole.
            self.bp.remove_hole(view, outline);
        }
        self.selected = None;
    }
}

/// Every outline that can be edited in a view: the drawing's own (outside
/// first, then holes), followed by the details on that face.
fn all_loops(bp: &Blueprint, view: View) -> Shape {
    let mut shape = bp.shape(view).clone();
    for i in bp.details_in(view) {
        shape.loops.push(bp.details[i].outline.clone());
    }
    shape
}

/// A row of the plain shapes as icons; the one that was clicked.
/// Choose the shape a bump or pocket (`w` by `h` mm) changes into, and
/// how wide that is. `target` is kept in the box around the outline.
fn loft_shape(ui: &mut egui::Ui, what: &str, target: &mut Vec<[f32; 2]>, w: f32, h: f32) {
    use gc_blueprint::tidy;
    let across = |top: &[[f32; 2]]| {
        let lo = top.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
        let hi = top.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        ((hi - lo) * 100.0).round().max(1.0)
    };
    let mut share = if target.is_empty() { 50.0 } else { across(target) };
    let was = share;
    let picked = palette(ui, what);
    ui.horizontal(|ui| {
        let sized = !target.is_empty()
            && ui
                .add(egui::DragValue::new(&mut share).speed(1.0).range(5.0..=300.0).suffix(" % as wide"))
                .changed();
        if sized {
            for p in target.iter_mut() {
                *p = [0, 1].map(|a| 0.5 + (p[a] - 0.5) * share / was);
            }
        }
        if !target.is_empty() && ui.button("nothing").clicked() {
            target.clear();
        }
    });
    if let Some(kind) = picked {
        let half = [w * share / 200.0, h * share / 200.0];
        // (Drawn in a roomy drawing, so one wider than the shape is not
        // cut off.)
        let room = [w.max(h) * 8.0; 2];
        let mid = [room[0] / 2.0, room[1] / 2.0];
        let frame = tidy::basic(
            tidy::Basic::Box,
            [mid[0] - w / 2.0, mid[1] - h / 2.0],
            [mid[0] + w / 2.0, mid[1] + h / 2.0],
            room,
        );
        let shape = tidy::basic(
            kind,
            [mid[0] - half[0], mid[1] - half[1]],
            [mid[0] + half[0], mid[1] + half[1]],
            room,
        );
        *target = tidy::within(&shape, &frame, room);
    }
}

fn palette(ui: &mut egui::Ui, what: &str) -> Option<gc_blueprint::tidy::Basic> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for kind in gc_blueprint::tidy::Basic::ALL {
            let icon = icons::for_label(kind.label()).unwrap_or("box");
            if icons::named(ui, icon, &format!("{what}: {}", kind.label().to_lowercase()))
                .clicked()
            {
                picked = Some(kind);
            }
        }
    });
    picked
}

/// A new plain shape in the middle of a view of `size` mm.
fn new_basic(kind: gc_blueprint::tidy::Basic, size: [f32; 2]) -> Vec<[f32; 2]> {
    let [w, h] = kind.first_size(size);
    let c = [size[0] / 2.0, size[1] / 2.0];
    gc_blueprint::tidy::basic(
        kind,
        [c[0] - w / 2.0, c[1] - h / 2.0],
        [c[0] + w / 2.0, c[1] + h / 2.0],
        size,
    )
}

/// The part's sizes changed: outlines that were true circles stay true
/// circles of the same diameter, at the same place in proportion.
fn keep_circles(before: &Blueprint, bp: &mut Blueprint) {
    for view in View::ALL {
        let (old, new) = (before.view_size(view), bp.view_size(view));
        if old == new {
            continue;
        }
        let fix = |outline: &mut Vec<[f32; 2]>| {
            if let Some((c, r)) = gc_blueprint::tidy::as_circle(outline, old) {
                let c = [c[0] / old[0] * new[0], c[1] / old[1] * new[1]];
                *outline = gc_blueprint::tidy::circle_at(c, r, new);
            }
        };
        bp.shape_mut(view).loops.iter_mut().for_each(fix);
        for i in bp.details_in(view) {
            fix(&mut bp.details[i].outline);
        }
    }
}

/// The line through the pen's corners: straight between plain corners,
/// a curve where a corner was pulled (its handle goes out one way and in
/// the opposite way, as in a drawing program). `closed`: back to the first.
fn pen_line(nodes: &[([f32; 2], [f32; 2])], closed: bool) -> Vec<[f32; 2]> {
    let n = nodes.len();
    let mut line = Vec::new();
    for i in 0..n {
        let (a, out) = nodes[i];
        line.push(a);
        if i + 1 == n && !closed {
            break;
        }
        let (b, pull) = nodes[(i + 1) % n];
        if out == [0.0; 2] && pull == [0.0; 2] {
            continue;
        }
        let (c1, c2) = ([a[0] + out[0], a[1] + out[1]], [b[0] - pull[0], b[1] - pull[1]]);
        for step in 1..16 {
            let t = step as f32 / 16.0;
            let u = 1.0 - t;
            line.push([0, 1].map(|k| {
                u * u * u * a[k] + 3.0 * u * u * t * c1[k] + 3.0 * u * t * t * c2[k] + t * t * t * b[k]
            }));
        }
    }
    line
}

/// The top edge of a shape in the front drawing, as the height line of a
/// bar: points of (share of the part's width, mm above the underside).
fn rise_from(bp: &Blueprint, front_shape: usize) -> Vec<[f32; 2]> {
    let shape = &bp.details[front_shape];
    let size = bp.view_size(View::Front);
    let points: Vec<[f32; 2]> = shape.outline.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
    let lo = points.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    let hi = points.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    let n = points.len();
    (0..=48)
        .filter_map(|s| {
            // (Just inside its ends, where its sides are.)
            let x = lo + (hi - lo) * (s as f32 * 0.998 + 0.048) / 48.1;
            let top = (0..n)
                .filter_map(|e| {
                    let (a, b) = (points[e], points[(e + 1) % n]);
                    ((a[0] <= x) != (b[0] <= x)).then(|| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
                })
                .fold(f32::MIN, f32::max);
            (top > f32::MIN).then(|| [x / size[0], top + shape.more.up.max(0.0)])
        })
        .collect()
}

/// A place of a drawing (in 0..1 of it) on the part as it stands on the
/// bed: on the surface there, or on the flat face where there is none.
fn on_part(session: &Session, bed: &super::Bed, view: View, near: bool, p: [f32; 2]) -> glam::Vec3 {
    let size = session.bp.view_size(view);
    let offset = part_offset(session, bed);
    let (u, v) = (p[0] * size[0], p[1] * size[1]);
    let out = if near { 1.0e4 } else { -1.0e4 };
    let block = [session.bp.width, session.bp.depth, session.bp.height];
    let (above, toward, level) = match view {
        View::Top => (glam::Vec3::new(u, v, out), -glam::Vec3::Z, glam::Vec3::new(u, v, if near { block[2] } else { 0.0 })),
        View::Front => (glam::Vec3::new(u, -out, v), glam::Vec3::Y, glam::Vec3::new(u, if near { 0.0 } else { block[1] }, v)),
        View::Side => (glam::Vec3::new(out, u, v), -glam::Vec3::X, glam::Vec3::new(if near { block[0] } else { 0.0 }, u, v)),
    };
    let toward = if near { toward } else { -toward };
    offset + hit_whole(session, bed, above + offset, toward).map_or(level, |h| h.0)
}

/// The outline made from a pen's corners and handles.
fn curve_line(nodes: &[[f32; 4]], closed: bool) -> Vec<[f32; 2]> {
    let nodes: Vec<([f32; 2], [f32; 2])> = nodes.iter().map(|n| ([n[0], n[1]], [n[2], n[3]])).collect();
    pen_line(&nodes, closed).into_iter().map(|p| p.map(|c| c.clamp(0.0, 1.0))).collect()
}

/// The pen's corners as they are now that their outline was moved or
/// resized; None when the outline was changed in any other way.
fn curve_fit(nodes: &[[f32; 4]], outline: &[[f32; 2]], closed: bool) -> Option<Vec<[f32; 4]>> {
    let was = curve_line(nodes, closed);
    if was == outline {
        return Some(nodes.to_vec());
    }
    if was.len() != outline.len() {
        return None;
    }
    let boxed = |p: &[[f32; 2]]| {
        let lo = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MAX, f32::min));
        let hi = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MIN, f32::max));
        (lo, hi)
    };
    let ((alo, ahi), (blo, bhi)) = (boxed(&was), boxed(outline));
    let mut nodes = nodes.to_vec();
    for node in &mut nodes {
        for k in 0..2 {
            let scale = (bhi[k] - blo[k]) / (ahi[k] - alo[k]).max(1e-6);
            node[k] = blo[k] + (node[k] - alo[k]) * scale;
            node[k + 2] *= scale;
        }
    }
    let now = curve_line(&nodes, closed);
    now.iter()
        .zip(outline)
        .all(|(a, b)| (a[0] - b[0]).abs() < 0.004 && (a[1] - b[1]).abs() < 0.004)
        .then_some(nodes)
}

/// The font files on this computer, by name, for the lettering window.
fn fonts_here() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut folders = vec![std::path::PathBuf::from("/usr/share/fonts"), std::path::PathBuf::from("/usr/local/share/fonts")];
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(Path::new(&home).join(".local/share/fonts"));
        folders.push(Path::new(&home).join(".fonts"));
    }
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf")) {
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                found.push((name, path.to_string_lossy().into_owned()));
            }
        }
    }
    found.sort();
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

/// The font lettering is made from: a bold one of the computer's when
/// there is one (thick strokes print well), else the app's own.
fn lettering_font(chosen: &str) -> Vec<u8> {
    if let Some(bytes) = Some(chosen).filter(|c| !c.is_empty()).and_then(|c| std::fs::read(c).ok()) {
        return bytes;
    }
    [
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ]
    .iter()
    .find_map(|path| std::fs::read(path).ok())
    .unwrap_or_else(|| epaint_default_fonts::UBUNTU_LIGHT.to_vec())
}

/// Twice the area of an outline, with the sign of the way it is wound.
fn signed_area(p: &[[f32; 2]]) -> f32 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum()
}

/// The round holes and bosses of the top drawing: middle and radius, mm.
fn top_rounds(bp: &Blueprint) -> Vec<([f32; 2], f32)> {
    let size = bp.view_size(View::Top);
    let mut rounds: Vec<([f32; 2], f32)> =
        bp.top.loops.iter().skip(1).filter_map(|l| gc_blueprint::tidy::as_circle(l, size)).collect();
    for i in bp.details_in(View::Top) {
        let d = &bp.details[i];
        if !d.more.off && d.more.sweep == 0.0 {
            rounds.extend(gc_blueprint::tidy::as_circle(&d.outline, size));
        }
    }
    rounds
}

/// The room another part takes as it is turned, from its corner.
fn room_of(solid: &gc_blueprint::Mesh, other: &gc_blueprint::Other) -> [f32; 3] {
    let mut most = [f32::MIN; 3];
    // (At home, not along its slide or swing.)
    let home = gc_blueprint::Other { pose: 0.0, ..other.clone() };
    for p in gc_blueprint::fit::placed(solid, &home).iter().flatten() {
        for k in 0..3 {
            most[k] = most[k].max(p[k] - other.at[k]);
        }
    }
    most
}

/// Where a part that is kept in place belongs now.
fn kept_at(other: &gc_blueprint::Other, room: [f32; 3], low: [f32; 3], high: [f32; 3], rounds: &[([f32; 2], f32)]) -> [f32; 3] {
    let mut at = other.at;
    for k in 0..3 {
        at[k] = match (other.stay[k], k) {
            (1, 2) => high[2],
            (2, 2) => low[2] - room[2],
            (3, 2) | (1, _) => low[k],
            (2, _) => high[k] - room[k],
            (3, _) => (low[k] + high[k] - room[k]) / 2.0,
            (4, 0 | 1) => match rounds.get(other.hole as usize) {
                Some((middle, _)) => middle[k] - room[k] / 2.0,
                None => at[k],
            },
            _ => at[k],
        };
    }
    at
}

/// Where the part stands on the bed.
fn part_offset(session: &Session, bed: &super::Bed) -> glam::Vec3 {
    glam::Vec3::new(
        (bed.min[0] + bed.max[0]) / 2.0 - session.bp.width / 2.0,
        (bed.min[1] + bed.max[1]) / 2.0 - session.bp.depth / 2.0,
        session.mesh.bounds().map_or(0.0, |(lo, _)| (-lo[2]).max(0.0)) + session.raised,
    )
}

impl super::App {
    /// The part on screen and where it stands on the bed, for painting on it.
    pub(super) fn blueprint_solid(&self) -> Option<(&gc_blueprint::Mesh, glam::Vec3)> {
        let session = self.blueprint.as_ref()?;
        Some((&session.mesh, part_offset(session, &self.bed)))
    }
}

/// A place of the part in the drawing `view`, in mm.
fn in_view(view: View, p: glam::Vec3) -> [f32; 2] {
    match view {
        View::Top => [p.x, p.y],
        View::Front => [p.x, p.z],
        View::Side => [p.y, p.z],
    }
}

/// Where a ray (in bed coordinates) first meets the part: the place, the
/// drawing that looks at that face most squarely, whether it is that
/// drawing's near face, and the place in that drawing.
/// Where a ray (in bed coordinates) first meets the part, in the part's
/// own coordinates, and which way the face there looks.
fn ray_hit(session: &Session, bed: &super::Bed, eye: glam::Vec3, toward: glam::Vec3) -> Option<(glam::Vec3, glam::Vec3)> {
    ray_hit_in(session, bed, eye, toward, true)
}

/// The same; `seen`: on the part as it is on screen, with what "Look
/// inside" cuts away left out, instead of on the whole part.
fn ray_hit_in(
    session: &Session,
    bed: &super::Bed,
    eye: glam::Vec3,
    toward: glam::Vec3,
    seen: bool,
) -> Option<(glam::Vec3, glam::Vec3)> {
    let eye = eye - part_offset(session, bed);
    let mesh = session.opened.as_ref().filter(|_| seen).unwrap_or(&session.mesh);
    let mut best: Option<(f32, glam::Vec3)> = None;
    for t in 0..mesh.triangles.len() {
        let [a, b, c] = mesh.corners(t).map(glam::Vec3::from);
        let (ab, ac) = (b - a, c - a);
        let p = toward.cross(ac);
        let det = ab.dot(p);
        if det.abs() < 1e-9 {
            continue;
        }
        let s = eye - a;
        let u = s.dot(p) / det;
        let q = s.cross(ab);
        let v = toward.dot(q) / det;
        let far = ac.dot(q) / det;
        if u < 0.0 || v < 0.0 || u + v > 1.0 || far <= 0.0 {
            continue;
        }
        if best.is_none_or(|(d, _)| far < d) {
            best = Some((far, ab.cross(ac).normalize_or_zero()));
        }
    }
    let (far, mut normal) = best?;
    if normal.dot(toward) > 0.0 {
        normal = -normal;
    }
    Some((eye + toward * far, normal))
}

fn hit_part(
    session: &Session,
    bed: &super::Bed,
    eye: glam::Vec3,
    toward: glam::Vec3,
) -> Option<(glam::Vec3, View, bool, [f32; 2])> {
    hit_of(ray_hit(session, bed, eye, toward)?)
}

/// The same on the whole part, whatever is cut away on screen: for
/// working out where things stand.
fn hit_whole(
    session: &Session,
    bed: &super::Bed,
    eye: glam::Vec3,
    toward: glam::Vec3,
) -> Option<(glam::Vec3, View, bool, [f32; 2])> {
    hit_of(ray_hit_in(session, bed, eye, toward, false)?)
}

fn hit_of((hit, normal): (glam::Vec3, glam::Vec3)) -> Option<(glam::Vec3, View, bool, [f32; 2])> {
    let n = normal.abs();
    let (view, near) = if n.z >= n.x && n.z >= n.y {
        (View::Top, normal.z > 0.0)
    } else if n.y >= n.x {
        (View::Front, normal.y < 0.0)
    } else {
        (View::Side, normal.x > 0.0)
    };
    Some((hit, view, near, in_view(view, hit)))
}

/// Whether outline `l` of a drawing is locked.
fn is_locked(bp: &Blueprint, view: View, l: usize) -> bool {
    match detail_at(bp, view, l) {
        Some(d) => bp.details[d].more.locked,
        None => bp.hole_locks.contains(&(view, l)),
    }
}

/// The number of the group outline `l` of a drawing is kept in (0: none).
fn group_number(bp: &Blueprint, view: View, l: usize) -> u32 {
    match detail_at(bp, view, l) {
        Some(d) => bp.details[d].more.group,
        None => bp.hole_groups.iter().find(|g| g.0 == view && g.1 == l).map_or(0, |g| g.2),
    }
}

/// The outlines of a drawing that are kept together with outline `l`,
/// itself included; empty when it is on its own.
fn kept_together(bp: &Blueprint, view: View, l: usize) -> Vec<usize> {
    let number = group_number(bp, view, l);
    if number == 0 {
        return Vec::new();
    }
    let all = all_loops(bp, view).loops.len();
    let members: Vec<usize> = (1..all).filter(|&m| group_number(bp, view, m) == number).collect();
    if members.len() > 1 { members } else { Vec::new() }
}

/// Put outline `l` of a drawing in a group (0: on its own again).
fn set_group(bp: &mut Blueprint, view: View, l: usize, number: u32) {
    match detail_at(bp, view, l) {
        Some(d) => bp.details[d].more.group = number,
        None => {
            bp.hole_groups.retain(|g| !(g.0 == view && g.1 == l));
            if number != 0 {
                bp.hole_groups.push((view, l, number));
            }
        }
    }
}

/// The hole or detail of a drawing that a place (in mm) is in, or within
/// 0.6 mm of the line of (the wall of a hole is on its line): the smallest.
fn shape_under(bp: &Blueprint, view: View, at: [f32; 2]) -> Option<usize> {
    let size = bp.view_size(view);
    let p = [at[0] / size[0], at[1] / size[1]];
    let on_line = |outline: &[[f32; 2]]| {
        (0..outline.len()).any(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            let (a, b) = ([a[0] * size[0], a[1] * size[1]], [b[0] * size[0], b[1] * size[1]]);
            let (d, w) = ([b[0] - a[0], b[1] - a[1]], [at[0] - a[0], at[1] - a[1]]);
            let k = ((w[0] * d[0] + w[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
            ((w[0] - d[0] * k).powi(2) + (w[1] - d[1] * k).powi(2)).sqrt() <= 0.6
        })
    };
    let box_of = |o: &[[f32; 2]]| {
        let (lo, hi) = o.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
        });
        (hi[0] - lo[0]) * (hi[1] - lo[1])
    };
    all_loops(bp, view)
        .loops
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(l, _)| !is_locked(bp, view, *l))
        .filter(|(_, o)| o.len() >= 3 && (Shape { loops: vec![o.to_vec()] }.contains(p) || on_line(o)))
        .min_by(|a, b| box_of(a.1).total_cmp(&box_of(b.1)))
        .map(|(l, _)| l)
}

/// The points of a solid within `reach` mm of a place where its surface
/// has a sharp edge, and whether three or more faces meet there (a corner).
fn sharp_near(mesh: &gc_blueprint::Mesh, at: glam::Vec3, reach: f32) -> Vec<(glam::Vec3, bool)> {
    // The ways the faces around each nearby point look.
    let mut around: std::collections::HashMap<u32, Vec<glam::Vec3>> = std::collections::HashMap::new();
    for (t, triangle) in mesh.triangles.iter().enumerate() {
        let near: Vec<u32> =
            triangle.iter().copied().filter(|&v| glam::Vec3::from(mesh.vertices[v as usize]).distance(at) <= reach).collect();
        if near.is_empty() {
            continue;
        }
        let normal = glam::Vec3::from(mesh.normal(t));
        for v in near {
            let ways = around.entry(v).or_default();
            if ways.iter().all(|w| w.dot(normal) < 0.85) {
                ways.push(normal);
            }
        }
    }
    around
        .into_iter()
        .filter(|(_, ways)| ways.len() >= 2)
        .map(|(v, ways)| (glam::Vec3::from(mesh.vertices[v as usize]), ways.len() >= 3))
        .collect()
}

/// What is left of a triangle when everything on one side of a flat cut
/// (along an axis, below so many mm, or above it) is taken away.
fn kept_of(t: [[f32; 3]; 3], (axis, at, above): (usize, f32, bool)) -> Vec<[[f32; 3]; 3]> {
    let side = |p: [f32; 3]| if above { at - p[axis] } else { p[axis] - at };
    let mut kept: Vec<[f32; 3]> = Vec::with_capacity(4);
    for i in 0..3 {
        let (p, q) = (t[i], t[(i + 1) % 3]);
        let (a, b) = (side(p), side(q));
        if a >= 0.0 {
            kept.push(p);
        }
        if (a >= 0.0) != (b >= 0.0) {
            let k = a / (a - b);
            kept.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k, p[2] + (q[2] - p[2]) * k]);
        }
    }
    (1..kept.len().saturating_sub(1)).map(|i| [kept[0], kept[i], kept[i + 1]]).collect()
}

/// Which of the blueprint's details outline `index` of `all_loops` is.
fn detail_at(bp: &Blueprint, view: View, index: usize) -> Option<usize> {
    let own = bp.shape(view).loops.len();
    bp.details_in(view).get(index.checked_sub(own)?).copied()
}

/// Where detail `i` is in `all_loops`: its drawing and its outline there.
fn loop_of_detail(bp: &Blueprint, i: usize) -> Option<(View, usize)> {
    let view = bp.face_of(bp.details.get(i)?);
    let at = bp.details_in(view).iter().position(|&d| d == i)?;
    Some((view, bp.shape(view).loops.len() + at))
}

/// Outline `index` of `all_loops`.
fn loop_mut(bp: &mut Blueprint, view: View, index: usize) -> Option<&mut Vec<[f32; 2]>> {
    let own = bp.shape(view).loops.len();
    if index < own {
        bp.shape_mut(view).loops.get_mut(index)
    } else {
        let i = detail_at(bp, view, index)?;
        bp.details.get_mut(i).map(|d| &mut d.outline)
    }
}

/// Take outline `index` of `all_loops` away when it is a bump or pocket.
fn remove_detail(bp: &mut Blueprint, view: View, index: usize) {
    if let Some(i) = detail_at(bp, view, index) {
        bp.details.remove(i);
    }
}

/// How far a detail found in a photo is raised to begin with.
const DETAIL_RAISE: f32 = 1.5;

/// Something a measurement can be taken from: a point, or a whole outline
/// (measured at its middle).
#[derive(Clone, Copy, PartialEq)]
enum Thing {
    Point(View, usize, usize),
    Outline(View, usize),
}

impl Thing {
    fn view(self) -> View {
        match self {
            Thing::Point(v, ..) | Thing::Outline(v, _) => v,
        }
    }
}

/// Where a thing is in its drawing, in mm from the bottom left.
fn thing_pos(bp: &Blueprint, thing: Thing) -> Option<[f32; 2]> {
    let size = bp.view_size(thing.view());
    let loops = all_loops(bp, thing.view()).loops;
    match thing {
        Thing::Point(_, l, i) => loops
            .get(l)?
            .get(i)
            .map(|p| [p[0] * size[0], p[1] * size[1]]),
        Thing::Outline(_, l) => {
            let outline = loops.get(l)?;
            if let Some((c, _)) = gc_blueprint::tidy::as_circle(outline, size) {
                return Some(c);
            }
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for p in outline {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k] * size[k]);
                    hi[k] = hi[k].max(p[k] * size[k]);
                }
            }
            Some([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
        }
    }
}

/// Move a thing by `delta` mm, stopping at the edge of the paper.
fn move_thing(bp: &mut Blueprint, thing: Thing, delta: [f32; 2]) {
    let size = bp.view_size(thing.view());
    let (mut dx, mut dy) = (delta[0] / size[0], delta[1] / size[1]);
    match thing {
        Thing::Point(view, l, i) => {
            if let Some(p) = loop_mut(bp, view, l).and_then(|o| o.get_mut(i)) {
                *p = [(p[0] + dx).clamp(0.0, 1.0), (p[1] + dy).clamp(0.0, 1.0)];
            }
        }
        Thing::Outline(view, l) => {
            if let Some(points) = loop_mut(bp, view, l) {
                for q in points.iter() {
                    dx = dx.clamp(-q[0], 1.0 - q[0]);
                    dy = dy.clamp(-q[1], 1.0 - q[1]);
                }
                for q in points.iter_mut() {
                    *q = [q[0] + dx, q[1] + dy];
                }
            }
        }
    }
}

const STEPS: [&str; 3] = ["Photo", "Shape", "Size"];

/// Which part of the blueprint's controls to show.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Panel {
    /// The window of the open step: photo, shape or size.
    Step,
    /// What can be done with the selection.
    Selected,
    /// The print settings tab.
    Print,
}

/// What a detail does to the surface.
#[derive(Clone, Copy, PartialEq)]
enum DetailKind {
    Raised,
    Flat,
    Sunk,
    Hole,
}

/// A pocket this deep goes through any part.
const THROUGH: f32 = -1000.0;

fn detail_kind(raise: f32) -> DetailKind {
    if raise > 0.0 {
        DetailKind::Raised
    } else if raise == 0.0 {
        DetailKind::Flat
    } else if raise <= THROUGH / 2.0 {
        DetailKind::Hole
    } else {
        DetailKind::Sunk
    }
}

/// Size of an outline's box, to pick the innermost of nested shapes.
fn span(outline: &[[f32; 2]]) -> f32 {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in outline {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (hi[0] - lo[0]) * (hi[1] - lo[1])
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
        strokes: Vec::new(),
    });
    retrace(session, true)
}

/// Trace the current photo again with the current settings. With
/// `resize`, the blueprint takes the proportions of the traced object.
fn retrace(session: &mut Session, resize: bool) -> Result<(), String> {
    let Some(photo) = &mut session.photo else {
        return Ok(());
    };
    let paint = paint_mask(photo);
    let traced = gc_blueprint::trace_painted(
        &photo.rgba,
        photo.size[0],
        photo.size[1],
        &session.trace,
        &paint,
    )?;
    photo.bounds = traced.bounds;
    let view = photo.view;
    *session.bp.shape_mut(view) = traced.shape;
    if view != View::Side {
        // Keep the heights the user already gave to details that are found again in the same order.
        let old: Vec<f32> = session
            .bp
            .details_in(view)
            .iter()
            .map(|&i| session.bp.details[i].raise)
            .collect();
        let bp = &mut session.bp;
        let default = bp.detail_view;
        bp.details.retain(|d| d.view.unwrap_or(default) != view);
        bp.detail_view = view;
        bp.details.extend(traced.details.into_iter().enumerate().map(|(i, outline)| Detail {
            outline,
            raise: old.get(i).copied().unwrap_or(DETAIL_RAISE),
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: Some(view),
        }));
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

/// The solid of another part shown with this one: an object of the
/// same project, or a file.
fn load_other(bp: &Blueprint, file: &str) -> Result<gc_blueprint::Mesh, String> {
    match bp.object_of(file) {
        Some(object) => Ok(gc_blueprint::build(object, gc_blueprint::auto_cell(object) * 1.5)),
        None if file.starts_with(gc_blueprint::OBJECT) => Err("This object is no longer in the project".into()),
        None => gc_blueprint::fit::load(Path::new(file)),
    }
}

/// What another part is called in lists: an object by its name, a file
/// by its file name.
fn shown_name(file: &str) -> String {
    match file.strip_prefix(gc_blueprint::OBJECT) {
        Some(name) => name.to_string(),
        None => Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

impl Session {
    /// The drawing now belongs to another object than before (a switch,
    /// or one undone): nothing is selected, and the photo behind the
    /// drawing is that object's own.
    fn settle_object(&mut self) {
        let name = self.bp.own_name();
        if self.photo_owner == name {
            return;
        }
        if self.photo_owner.is_empty() {
            // (The first time: the photo is this object's.)
            self.photo_owner = name;
            return;
        }
        if let Some(photo) = self.photo.take() {
            self.photos.retain(|p| p.0 != self.photo_owner);
            self.photos.push((std::mem::take(&mut self.photo_owner), photo));
        }
        if let Some(at) = self.photos.iter().position(|p| p.0 == name) {
            self.photo = Some(self.photos.remove(at).1);
        }
        self.photo_owner = name;
        (self.selected, self.outline, self.touch, self.travel) = (None, None, None, None);
        self.multi.clear();
        self.measure.clear();
        self.tool = Tool::Pointer;
        self.others.retain(|o| !o.0.starts_with(gc_blueprint::OBJECT));
        self.object_stamps.clear();
        self.refit_wanted = true;
    }

    /// Draw another object of the project from now on.
    pub fn switch_object(&mut self, name: &str) -> bool {
        self.settle_object();
        let file = format!("{}{name}", gc_blueprint::OBJECT);
        let Some(which) = self.bp.with.iter().position(|o| o.file == file) else {
            return false;
        };
        self.checkpoint();
        let all = self.bp.clone();
        let own = gc_blueprint::build(&all, gc_blueprint::auto_cell(&all) * 1.5);
        let known = &self.others;
        let solid = |file: &str| match known.iter().find(|o| o.0 == file) {
            Some((_, solid)) => solid.as_ref().ok().cloned(),
            None => load_other(&all, file).ok(),
        };
        let done = self.bp.switch_object(which, &own, &solid);
        self.settle_object();
        done
    }

    /// A new object in the project, beside this one, and go and draw it.
    /// `like`: a copy of this one instead of a plain block.
    pub fn new_object(&mut self, like: bool) -> String {
        self.settle_object();
        self.checkpoint();
        let bp = if like {
            self.bp.clone()
        } else {
            Blueprint { width: 40.0, depth: 30.0, height: 20.0, ..Blueprint::default() }
        };
        // Beside everything that is there, a little apart.
        let far = self
            .bp
            .with
            .iter()
            .filter_map(|other| {
                let solid = self.others.iter().find(|o| o.0 == other.file)?.1.as_ref().ok()?;
                Some(other.at[0] + room_of(solid, other)[0])
            })
            .fold(self.bp.width, f32::max);
        let stem = if like { self.bp.own_name() } else { String::new() };
        let which = self.bp.add_object(&stem, bp, [far + 10.0, 0.0, 0.0]);
        let name = self.bp.with[which].file[gc_blueprint::OBJECT.len()..].to_string();
        self.photo_owner = self.bp.own_name();
        self.switch_object(&name);
        // (One step back undoes both the making and the going there.)
        self.undo.pop();
        self.shown = View::Top;
        name
    }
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
                session.shown = View::Front;
                self.error = None;
                self.enter_blueprint(session);
                self.say("Traced the photo. Drag the points to correct the drawing.");
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Start a blueprint without a photo: a plain block to draw in, or
    /// the example with that name.
    pub(super) fn new_blueprint(&mut self, example: Option<&str>) {
        let session = match example.and_then(examples::make) {
            Some(session) => session,
            None => {
                let mut session = Session::new(Blueprint::default(), "part".into());
                session.shown = View::Top;
                session
            }
        };
        self.error = None;
        self.enter_blueprint(session);
        self.say("Pick a shape in the strip and drag on the drawing. The sizes below and beside it can be typed.");
    }

    /// Open an STL file as the body of a new part: holes, bumps, pockets
    /// and the finishes can then be added to it.
    pub(super) fn blueprint_from_stl(&mut self, path: &std::path::Path) {
        // A STEP file goes by way of PrusaSlicer when that is installed:
        // it reads real CAD files, which the built-in reader mostly cannot.
        let is_step = path
            .extension()
            .is_some_and(|e| ["step", "stp"].contains(&e.to_string_lossy().to_lowercase().as_str()));
        let converted = is_step.then(|| super::slicing::step_as_stl(path)).flatten();
        let opened = match &converted {
            Some(stl) => gc_blueprint::import::Body::open(stl).or_else(|_| gc_blueprint::import::Body::open(path)),
            None => gc_blueprint::import::Body::open(path),
        };
        match opened {
            Ok(body) => {
                let bp = Blueprint {
                    width: body.size[0],
                    depth: body.size[1],
                    height: body.size[2],
                    body: Some(body),
                    ..Blueprint::default()
                };
                let name = path
                    .file_stem()
                    .map_or("part".into(), |n| n.to_string_lossy().into_owned());
                let mut session = Session::new(bp, name);
                session.shown = View::Top;
                self.error = None;
                self.enter_blueprint(session);
                self.say("Opened the part. Draw holes, bumps and pockets on it, or use the finishes in the Size step.");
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
        let coarse =
            session.drag.is_some()
                || session.drag_whole.is_some()
                || session.drag_multi.is_some()
                || session.shaping.is_some();
        if session
            .built
            .as_ref()
            .is_some_and(|(bp, c)| *bp == session.bp && *c == coarse)
            && session.built_upto == session.upto
            && session.built_cut == session.cut.map(|c| (c, session.cut_from))
        {
            return;
        }
        // A size that was typed (nothing else changed): the part gets
        // bigger or smaller, but what is drawn in it is not stretched.
        // Not for a traced photo or a round part, which scale as a whole.
        if let Some((old, _)) = &session.built {
            if session.photo.is_none() {
                if let Some(new) = unstretched(old, &session.bp) {
                    session.bp = new;
                }
            }
        }
        let cell = gc_blueprint::auto_cell(&session.bp) * if coarse { 3.0 } else { 1.0 };
        // A shape added while looking back goes in at that point in the
        // order, not at the end, and is shown.
        if let Some(before) = session.built.as_ref().map(|b| b.0.details.len()) {
            session.place_added(before);
        }
        session.upto = session.upto.filter(|n| *n < session.bp.details.len());
        session.mesh = match session.upto {
            // Looking back: the part as it was after that many steps.
            Some(steps) => {
                let mut earlier = session.bp.clone();
                earlier.details.truncate(steps);
                gc_blueprint::build(&earlier, cell)
            }
            None => gc_blueprint::build(&session.bp, cell),
        };
        session.built_upto = session.upto;
        session.built_cut = session.cut.map(|c| (c, session.cut_from));
        // Looking inside: what is shown has its front cut away.
        session.cut_away = None;
        let mut plane = None;
        let opened = session.cut.map(|part| {
            let mut shown = session.bp.clone();
            if let Some(steps) = session.upto {
                shown.details.truncate(steps);
            }
            let axis = session.cut_from.min(2);
            // (Measured over the whole part, bumps that stick out included.)
            let (lo, hi) = session.mesh.bounds().map_or((0.0, 1.0), |(lo, hi)| (lo[axis], hi[axis]));
            let cut = if axis == 2 {
                (axis, hi - part * (hi - lo), true)
            } else {
                (axis, lo + part * (hi - lo), false)
            };
            plane = Some(cut);
            gc_blueprint::build_cut(&shown, cell, Some(cut))
        });
        session.cut_away = plane;
        session.overhang = session.mesh.overhang_area();
        // The other objects of the project: built again when their
        // drawings are no longer the ones their solids were made from.
        let stamps: Vec<(String, u64)> = session
            .bp
            .objects
            .iter()
            .map(|o| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                gc_blueprint::embed(&o.bp).hash(&mut h);
                (o.name.clone(), h.finish())
            })
            .collect();
        if stamps != session.object_stamps {
            session.others.retain(|o| !o.0.starts_with(gc_blueprint::OBJECT));
            session.object_stamps = stamps;
        }
        // Parts shown with it that are kept in place follow its changes.
        if session.bp.with.iter().any(|o| o.stay != [0; 3]) {
            let (low, high) = session.mesh.bounds().unwrap_or(([0.0; 3], [session.bp.width, session.bp.depth, session.bp.height]));
            let rounds = top_rounds(&session.bp);
            for i in 0..session.bp.with.len() {
                let file = session.bp.with[i].file.clone();
                if !session.others.iter().any(|o| o.0 == file) {
                    let solid = load_other(&session.bp, &file);
                    session.others.push((file.clone(), solid));
                }
                if let Some((_, Ok(solid))) = session.others.iter().find(|o| o.0 == file) {
                    let other = &session.bp.with[i];
                    let at = kept_at(other, room_of(solid, other), low, high, &rounds);
                    session.bp.with[i].at = at;
                }
            }
        }
        session.built = Some((session.bp.clone(), coarse));
        // Stand it in the middle of the bed.
        let offset = [
            (self.bed.min[0] + self.bed.max[0]) / 2.0 - session.bp.width / 2.0,
            (self.bed.min[1] + self.bed.max[1]) / 2.0 - session.bp.depth / 2.0,
        ];
        // What hangs below the part's underside stands on the bed, as it
        // will when it is printed.
        let lift = session.mesh.bounds().map_or(0.0, |(lo, _)| (-lo[2]).max(0.0));
        session.opened = opened;
        let mesh = session.opened.as_ref().unwrap_or(&session.mesh);
        let block = [session.bp.width, session.bp.depth, session.bp.height];
        let smooth = mesh.smooth_normals();
        let mut triangles = Vec::with_capacity(mesh.triangles.len());
        let mut colors = Vec::with_capacity(mesh.triangles.len());
        for t in 0..mesh.triangles.len() {
            let n = smooth[t];
            let flat = mesh.normal(t);
            let mut shade = (0.62 + 0.30 * n[2] + 0.10 * n[0] + 0.05 * n[1]).clamp(0.2, 1.0);
            // A flat face that is not one of the block's own six faces is
            // the top of a bump (drawn lighter) or the floor of a pocket
            // (darker), so thin raised and sunk shapes can be told apart.
            let [a, b, c] = mesh.corners(t);
            for k in 0..3 {
                // Only truly flat faces: the facets of a round corner are not.
                let _ = flat;
                if n[k].abs() < 0.999 {
                    continue;
                }
                let at = (a[k] + b[k] + c[k]) / 3.0;
                let most = [block[0], block[1], block[2]][k];
                if at < -0.05 || at > most + 0.05 {
                    shade = (shade * 1.22).min(1.0) + 0.04;
                } else if at > 0.05 && at < most - 0.05 {
                    shade *= 0.72;
                }
            }
            colors.push([
                (70.0 * shade).min(255.0) as u8,
                (150.0 * shade).min(255.0) as u8,
                (235.0 * shade).min(255.0) as u8,
                255,
            ]);
            triangles.push(
                mesh.corners(t)
                    .map(|p| [p[0] + offset[0], p[1] + offset[1], p[2] + lift]),
            );
        }
        // The other parts shown with it, in another colour.
        session.clash.clear();
        if !session.bp.with.is_empty() {
            let own: Vec<[[f32; 3]; 3]> = (0..mesh.triangles.len()).map(|t| mesh.corners(t)).collect();
            for (index, other) in session.bp.with.iter().enumerate() {
                if !session.others.iter().any(|o| o.0 == other.file) {
                    let solid = load_other(&session.bp, &other.file);
                    session.others.push((other.file.clone(), solid));
                }
                let Some((_, Ok(solid))) = session.others.iter().find(|o| o.0 == other.file) else {
                    session.clash.push(None);
                    continue;
                };
                let placed = gc_blueprint::fit::placed_among(solid, index, &session.bp.with);
                session.clash.push(Some(gc_blueprint::fit::overlap(&own, &placed)));
                if session.hide_others {
                    continue;
                }
                // (Cut away with this part when looking inside; left open.)
                let seen: Vec<[[f32; 3]; 3]> = match session.cut_away {
                    Some(away) => placed.iter().flat_map(|t| kept_of(*t, away)).collect(),
                    None => placed,
                };
                for t in seen {
                    let [a, b, c] = t.map(glam::Vec3::from);
                    let n = (b - a).cross(c - a).normalize_or_zero();
                    let shade = (0.62 + 0.30 * n.z + 0.10 * n.x + 0.05 * n.y).clamp(0.2, 1.0);
                    colors.push([(235.0 * shade) as u8, (150.0 * shade) as u8, (60.0 * shade) as u8, 255]);
                    triangles.push(t.map(|p| [p[0] + offset[0], p[1] + offset[1], p[2] + lift]));
                }
            }
        }
        // Another part that hangs below this one: all of it stands higher,
        // so nothing is under the bed.
        let lowest = triangles.iter().flatten().map(|p| p[2]).fold(0.0, f32::min);
        session.raised = -lowest;
        if lowest < 0.0 {
            for p in triangles.iter_mut().flatten() {
                p[2] -= lowest;
            }
        }
        self.renderer.set_mesh(&triangles, &colors);
        if std::mem::take(&mut session.refit_wanted) {
            self.pending_fit = true;
        }
        (self.solid_shown, self.painted_shown) = ((triangles, colors), None);
        self.generation += 1;
        // (The bed, when it is what should be on screen, is laid out anew.)
        session.bed_key = None;
    }

    /// With the print settings open, the 3D view shows the whole bed and
    /// the part on it as it will be printed, instead of the part as drawn.
    fn refresh_blueprint_bed(&mut self) {
        let (bed, s) = (self.bed, self.settings.slice);
        let Some(session) = &mut self.blueprint else {
            return;
        };
        if !session.print_tab {
            // Back to the drawing: the part as it is drawn, built again.
            if std::mem::take(&mut session.bed_on) {
                session.built = None;
                session.laid = None;
                session.refit_wanted = true;
            }
            return;
        }
        let plate = slicing::plate();
        if session.bed_key.as_ref().is_some_and(|k| k.0 == session.bp && k.1 == s && k.2 == plate) {
            return;
        }
        // One object as it is on screen; several as they are put beside
        // each other for the print.
        let mesh = if session.bp.objects.is_empty() || session.bp.print_one {
            None
        } else {
            Some(session.bp.plate(gc_blueprint::auto_cell(&session.bp), bed.max[0] - bed.min[0], 6.0))
        };
        let mesh = mesh.as_ref().unwrap_or(&session.mesh);
        let triangles = (0..mesh.triangles.len()).map(|t| mesh.corners(t)).collect();
        let (triangles, colors, note) = super::design_view::bed_picture(triangles, &s, bed);
        self.renderer.set_mesh(&triangles, &colors);
        (self.solid_shown, self.painted_shown) = ((triangles, colors), None);
        self.generation += 1;
        session.laid = Some(note);
        session.bed_key = Some((session.bp.clone(), s, plate));
        if !std::mem::replace(&mut session.bed_on, true) {
            self.pending_fit = true;
            self.settings.show_bed = true;
        }
    }

    /// Show another part's file with this one.
    pub(super) fn fit_with(&mut self, path: &Path) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let file = path.to_string_lossy().into_owned();
        session.others.retain(|o| o.0 != file);
        match gc_blueprint::fit::load(path) {
            Ok(solid) => {
                session.checkpoint();
                session.others.push((file.clone(), Ok(solid)));
                // Beside this part to begin with, a little apart.
                let at = [session.bp.width + 5.0, 0.0, 0.0];
                session.bp.with.push(gc_blueprint::Other::new(file, at));
                session.fit_open = true;
            }
            Err(e) => self.error = Some(format!("Could not show {}: {e}", path.display())),
        }
    }

    /// The small window in which lettering is typed.
    fn text_window(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let Some((view, at)) = session.text_at else {
            return;
        };
        let (mut add, mut open) = (false, true);
        egui::Window::new("Lettering").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            let typed = ui.add(egui::TextEdit::singleline(&mut session.text_draft.0).hint_text("Type the text").desired_width(240.0));
            if !typed.has_focus() && session.text_draft.0.is_empty() {
                typed.request_focus();
            }
            add |= typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut session.text_draft.1).speed(0.1).range(1.0..=500.0).suffix(" mm").prefix("capitals "))
                    .on_hover_text("How high a capital letter is");
                ui.selectable_value(&mut session.text_draft.2, false, "raised");
                ui.selectable_value(&mut session.text_draft.2, true, "sunk in");
            });
            ui.horizontal(|ui| {
                ui.label("Font");
                let fonts = session.fonts.get_or_insert_with(fonts_here);
                let shown = fonts.iter().find(|f| f.1 == session.text_font).map_or("the usual bold one", |f| f.0.as_str()).to_string();
                egui::ComboBox::from_id_salt("lettering font").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut session.text_font, String::new(), "the usual bold one");
                    for (name, path) in fonts.iter() {
                        ui.selectable_value(&mut session.text_font, path.clone(), name);
                    }
                });
            });
            ui.horizontal(|ui| {
                add |= ui.add_enabled(!session.text_draft.0.trim().is_empty(), egui::Button::new("Add")).clicked();
                ui.label("Letters under about 5 mm high print poorly.");
            });
        });
        if !open {
            session.text_at = None;
            session.tool = Tool::Pointer;
            return;
        }
        if !add {
            return;
        }
        let (words, high, sunk) = session.text_draft.clone();
        let font = session.text_font.clone();
        let made = gc_blueprint::text::outline(words.trim(), &lettering_font(&font));
        let Some((letters, room)) = made else {
            self.error = Some("These letters could not be drawn.".into());
            return;
        };
        let size = session.bp.view_size(view);
        // As high as asked, or as big as fits the drawing; inside it.
        let scale = high.min(size[0] * 0.98 / room[0].max(1e-6)).min(size[1] * 0.98 / room[1].max(1e-6));
        let from = [0, 1].map(|k| (at[k] * size[k]).min(size[k] - room[k] * scale).max(0.0));
        let mut points: Vec<[f32; 2]> =
            letters.iter().map(|p| [(from[0] + p[0] * scale) / size[0], (from[1] + p[1] * scale) / size[1]]).collect();
        // Wound the same way round as the plain shapes are.
        let area = |p: &[[f32; 2]]| -> f32 {
            (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum()
        };
        let like = gc_blueprint::tidy::basic(gc_blueprint::tidy::Basic::Box, [0.0, 0.0], size, size);
        if (area(&points) > 0.0) != (area(&like) > 0.0) {
            points.reverse();
        }
        session.checkpoint();
        session.bp.details.push(Detail {
            outline: points,
            raise: if sunk { -1.0 } else { 1.0 },
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: gc_blueprint::More { words: words.trim().to_string(), font, ..Default::default() },
            view: Some(view),
        });
        session.outline = loop_of_detail(&session.bp, session.bp.details.len() - 1);
        session.selected = None;
        session.text_at = None;
        session.tool = Tool::Pointer;
        if scale < high * 0.999 {
            self.say(format!("Made smaller to fit the drawing: capitals {:.1} mm high.", scale));
        }
    }

    /// The window that lists the other parts shown with this one.
    fn fit_window(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        if !session.fit_open {
            return;
        }
        let mut open = true;
        let mut add = false;
        let mut remove = None;
        let mut with = session.bp.with.clone();
        let mut touch = session.touch;
        let mut try_travel = None;
        // The room this part takes, and each of the others; the round
        // holes and bosses of the top drawing, to put a part in or on.
        let rooms: Vec<Option<[f32; 3]>> = with
            .iter()
            .map(|other| {
                let solid = session.others.iter().find(|o| o.0 == other.file)?.1.as_ref().ok()?;
                Some(room_of(solid, other))
            })
            .collect();
        let rounds = top_rounds(&session.bp);
        let names: Vec<String> = with
            .iter()
            .map(|o| shown_name(&o.file))
            .collect();
        egui::Window::new("Fits with")
            .open(&mut open)
            .resizable(false)
            .default_pos([860.0, 90.0])
            .show(ctx, |ui| {
                ui.label("Other parts shown with this one (orange), to see how they go together. They are not printed with it. A lit \"Put it\" button keeps the part there when this one changes.");
                for (i, other) in with.iter_mut().enumerate() {
                    ui.separator();
                    let name = shown_name(&other.file);
                    ui.horizontal(|ui| {
                        ui.strong(name);
                        if ui.small_button("remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.horizontal(|ui| {
                        for (k, label) in ["right", "back", "up"].into_iter().enumerate() {
                            if ui
                                .add(egui::DragValue::new(&mut other.at[k]).speed(0.1).suffix(" mm").prefix(format!("{label} ")))
                                .on_hover_text("Where its lowest, leftmost, nearest corner is, measured from that corner of this part's block. Setting it by hand lets go of what kept it in place in this direction.")
                                .changed()
                            {
                                other.stay[k] = 0;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut other.turn).speed(1.0).suffix("°").prefix("turned "));
                        ui.add(egui::DragValue::new(&mut other.tip[0]).speed(1.0).suffix("°").prefix("tipped front "))
                            .on_hover_text("Tipped over towards the front");
                        ui.add(egui::DragValue::new(&mut other.tip[1]).speed(1.0).suffix("°").prefix("right "))
                            .on_hover_text("Tipped over to the right");
                        ui.checkbox(&mut other.over, "upside down").on_hover_text("Turned over, like a lid");
                    });
                    if let Some(room) = rooms[i] {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Put it");
                            // A lit button keeps it there when this part
                            // changes; pressing it again lets go.
                            let mut put = |ui: &mut egui::Ui, label: &str, hint: &str, k: usize, code: u8| {
                                let lit = other.stay[k] == code;
                                if ui.add(egui::Button::new(label).small().selected(lit)).on_hover_text(hint).clicked() {
                                    other.stay[k] = if lit { 0 } else { code };
                                }
                            };
                            put(ui, "on top", "Standing on this part's highest point", 2, 1);
                            put(ui, "underneath", "Hanging under this part's lowest point", 2, 2);
                            put(ui, "level", "Its underside level with this part's", 2, 3);
                            put(ui, "left", "Its left side even with this part's", 0, 1);
                            put(ui, "right", "Its right side even with this part's", 0, 2);
                            put(ui, "front", "Its front even with this part's", 1, 1);
                            put(ui, "back", "Its back even with this part's", 1, 2);
                            let middle = other.stay[0] == 3 && other.stay[1] == 3;
                            if ui.add(egui::Button::new("middle").small().selected(middle)).on_hover_text("In the middle of this part, seen from above").clicked() {
                                (other.stay[0], other.stay[1]) = if middle { (0, 0) } else { (3, 3) };
                            }
                            if !rounds.is_empty() {
                                let on_hole = other.stay[0] == 4 && other.stay[1] == 4;
                                let label = if on_hole { format!("on round hole {}", other.hole + 1) } else { "on a round hole…".into() };
                                ui.menu_button(if on_hole { egui::RichText::new(label).strong() } else { egui::RichText::new(label) }, |ui| {
                                    for (n, (at, r)) in rounds.iter().enumerate() {
                                        if ui.button(format!("{}: ⌀{:.1} at {:.1}, {:.1}", n + 1, r * 2.0, at[0], at[1])).clicked() {
                                            (other.stay[0], other.stay[1], other.hole) = (4, 4, n as u32);
                                        }
                                    }
                                    if on_hole && ui.button("let go").clicked() {
                                        (other.stay[0], other.stay[1]) = (0, 0);
                                    }
                                })
                                .response
                                .on_hover_text("Its middle on the middle of a round hole or boss of the top drawing: a bolt in its hole, a cap on a post. It follows the hole when you move it.");
                            }
                        });
                        let _ = room;
                        let picking = touch.is_some_and(|t| t.0 == i);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(egui::Button::new("touch faces…").small().selected(picking))
                                .on_hover_text("Click a face of this orange part in the 3D view, then the face of your part it should lie against. The part slides until the two faces touch. On a slanted face it is also tipped to stand square on it.")
                                .clicked()
                            {
                                touch = if picking { None } else { Some((i, None)) };
                            }
                            if picking {
                                ui.label(match touch {
                                    Some((_, None)) => "Click a face of the orange part…",
                                    _ => "…now the face of your part it should touch.",
                                });
                            }
                        });
                    }
                    // How it moves, and a try of the whole way.
                    if names.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label("Rides on");
                            let shown = match other.rides as usize {
                                0 => "nothing".to_string(),
                                n => names.get(n - 1).cloned().unwrap_or_default(),
                            };
                            egui::ComboBox::from_id_salt(("rides", i)).selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(&mut other.rides, 0, "nothing");
                                for (n, name) in names.iter().enumerate().filter(|(n, _)| *n != i) {
                                    ui.selectable_value(&mut other.rides, n as u32 + 1, format!("{}: {name}", n + 1));
                                }
                            })
                            .response
                            .on_hover_text("Another of these parts that carries this one: when that one slides or swings, this one goes with it. An arm on an arm, a knob on a drawer.");
                        });
                    }
                    if let Some(room) = rooms[i] {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Slides");
                            for (k, label) in ["right", "back", "up"].into_iter().enumerate() {
                                ui.add(egui::DragValue::new(&mut other.slide[k]).speed(0.2).suffix(" mm").prefix(format!("{label} ")))
                                    .on_hover_text("How far it can slide in this direction: a drawer, a sliding lid");
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Hinge");
                            let was = other.hinge;
                            egui::ComboBox::from_id_salt(("hinge", i))
                                .selected_text(["none", "pin left to right", "pin front to back", "pin upright"][other.hinge.min(3) as usize])
                                .show_ui(ui, |ui| {
                                    for (code, label) in ["none", "pin left to right", "pin front to back", "pin upright"].into_iter().enumerate() {
                                        ui.selectable_value(&mut other.hinge, code as u8, label);
                                    }
                                });
                            if other.hinge != was && other.hinge != 0 {
                                // To begin with: along its back lower edge (a
                                // lid), or its back left edge (a door).
                                other.pivot = [other.at[0], other.at[1] + room[1], other.at[2]];
                                if other.swing == 0.0 {
                                    other.swing = 90.0;
                                }
                            }
                            if other.hinge != 0 {
                                ui.add(egui::DragValue::new(&mut other.swing).speed(1.0).range(-360.0..=360.0).suffix("°").prefix("opens "));
                            }
                        });
                        if other.hinge != 0 {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Pin at");
                                for (k, label) in ["right", "back", "up"].into_iter().enumerate() {
                                    ui.add(egui::DragValue::new(&mut other.pivot[k]).speed(0.1).suffix(" mm").prefix(format!("{label} ")))
                                        .on_hover_text("A place on the hinge pin, measured from the lowest, leftmost, nearest corner of this part's block");
                                }
                            });
                        }
                        if other.moves() {
                            ui.horizontal(|ui| {
                                ui.label("Move it");
                                ui.add(egui::Slider::new(&mut other.pose, 0.0..=1.0).show_value(false))
                                    .on_hover_text("From home to the end of its slide and swing");
                                if ui.small_button("try the whole way").on_hover_text("Moves it from home to the end in steps and says where it first runs into this part").clicked() {
                                    try_travel = Some(i);
                                }
                            });
                            if let Some((_, note)) = session.travel.as_ref().filter(|t| t.0 == i) {
                                ui.label(note);
                                // Stopped on the way: its travel can end there.
                                if other.pose > 0.0 && note.starts_with("Runs into this part after") {
                                    if ui
                                        .small_button("let it stop just before")
                                        .on_hover_text("Shortens its slide and swing to the last place where it is still clear of this part")
                                        .clicked()
                                    {
                                        let keep = (other.pose - 1.0 / 16.0).max(0.0);
                                        for v in &mut other.slide {
                                            *v *= keep;
                                        }
                                        other.swing *= keep;
                                        other.pose = 1.0;
                                    }
                                }
                            }
                        } else {
                            other.pose = 0.0;
                        }
                    }
                    match session.clash.get(i) {
                        Some(Some(shared)) if *shared > 1.0 => {
                            ui.colored_label(
                                egui::Color32::from_rgb(230, 90, 70),
                                format!("Runs into this part: {:.2} cm³ is in the same place", shared / 1000.0),
                            );
                        }
                        Some(Some(_)) => {
                            ui.label("Does not run into this part.");
                        }
                        _ => {
                            ui.colored_label(egui::Color32::from_rgb(230, 90, 70), "Its file could not be read.");
                        }
                    }
                }
                ui.separator();
                if ui.button("Add a part…").on_hover_text("A G-code file made here, or an STL or STEP file").clicked() {
                    add = true;
                }
            });
        if let Some(i) = remove {
            with.remove(i);
            // (What rode on it rides on nothing; the numbers after it move up.)
            for other in &mut with {
                other.rides = match (other.rides as usize).cmp(&(i + 1)) {
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => other.rides - 1,
                    std::cmp::Ordering::Less => other.rides,
                };
            }
        }
        if let Some(i) = try_travel {
            let own: Vec<[[f32; 3]; 3]> = (0..session.mesh.triangles.len()).map(|t| session.mesh.corners(t)).collect();
            let solid = with.get(i).and_then(|o| session.others.iter().find(|s| s.0 == o.file)).and_then(|s| s.1.as_ref().ok());
            if let (Some(solid), Some(other)) = (solid, with.get_mut(i)) {
                let note = match gc_blueprint::fit::travel(&own, solid, other) {
                    None => "Goes clear all the way.".to_string(),
                    Some((pose, shared)) => {
                        // (Shown where it is stopped.)
                        other.pose = pose;
                        let mut at = Vec::new();
                        let far = other.slide.iter().map(|v| v * v).sum::<f32>().sqrt() * pose;
                        if far > 0.0 {
                            at.push(format!("{far:.1} mm"));
                        }
                        if other.hinge != 0 && other.swing != 0.0 {
                            at.push(format!("{:.0}°", other.swing * pose));
                        }
                        if pose == 0.0 {
                            format!("Runs into this part already at home ({:.2} cm³).", shared / 1000.0)
                        } else {
                            format!("Runs into this part after {} ({:.2} cm³ there).", at.join(" and "), shared / 1000.0)
                        }
                    }
                };
                session.travel = Some((i, note));
            }
        } else if with != session.bp.with {
            session.travel = None;
        }
        if with != session.bp.with {
            session.checkpoint();
            session.bp.with = with;
            // (An object of the project taken off the list is gone from it.)
            let shown: Vec<String> = session.bp.with.iter().filter_map(|o| o.file.strip_prefix(gc_blueprint::OBJECT).map(String::from)).collect();
            session.bp.objects.retain(|o| shown.contains(&o.name));
        }
        session.fit_open = open;
        session.touch = touch.filter(|t| open && t.0 < session.bp.with.len());
        if add {
            self.dialog_purpose = DialogPurpose::FitWith;
            self.file_dialog.pick_file();
        }
    }

    /// A click on the part in the 3D view, as a ray in bed coordinates:
    /// the selected bump or pocket is put where the click landed, in the
    /// drawing that looks at that face, standing square on it.
    pub(super) fn blueprint_click(&mut self, eye: glam::Vec3, toward: glam::Vec3) -> bool {
        let bed = self.bed.clone();
        let Some(session) = self.blueprint.as_mut() else {
            return false;
        };
        // Making two faces touch: first a face of the other part, then
        // the face of this part it should lie against.
        if let Some((which, first)) = session.touch {
            let Some(other) = session.bp.with.get(which).cloned() else {
                session.touch = None;
                return false;
            };
            match first {
                None => {
                    let origin = part_offset(session, &bed);
                    let solid = session.others.iter().find(|o| o.0 == other.file).and_then(|o| o.1.as_ref().ok());
                    let mut nearest: Option<(f32, usize, f32, f32)> = None;
                    for (index, t) in solid.map(|s| gc_blueprint::fit::placed_among(s, which, &session.bp.with)).unwrap_or_default().into_iter().enumerate() {
                        let [a, b, c] = t.map(|p| glam::Vec3::from(p) + origin);
                        let (ab, ac) = (b - a, c - a);
                        let p = toward.cross(ac);
                        let det = ab.dot(p);
                        if det.abs() < 1e-9 {
                            continue;
                        }
                        let s = eye - a;
                        let u = s.dot(p) / det;
                        let q = s.cross(ab);
                        let v = toward.dot(q) / det;
                        let far = ac.dot(q) / det;
                        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0 && nearest.is_none_or(|d| far < d.0) {
                            nearest = Some((far, index, u, v));
                        }
                    }
                    match nearest {
                        Some((_, index, u, v)) => {
                            session.touch = Some((which, Some((index, u, v))));
                            self.say("Now click the face of this part (blue) it should lie against.");
                        }
                        None => self.say("Click a face of the orange part first."),
                    }
                }
                Some((index, u, v)) => match ray_hit(session, &bed, eye, toward) {
                    Some((hit, normal)) => {
                        let Some(solid) = session.others.iter().find(|o| o.0 == other.file).and_then(|o| o.1.as_ref().ok()).cloned() else {
                            session.touch = None;
                            return true;
                        };
                        // Where the place clicked on the other part is now.
                        let clicked = |other: &gc_blueprint::Other| {
                            let home = gc_blueprint::Other { pose: 0.0, ..other.clone() };
                            gc_blueprint::fit::placed(&solid, &home).get(index).map(|t| {
                                let [a, b, c] = t.map(glam::Vec3::from);
                                a + (b - a) * u + (c - a) * v
                            })
                        };
                        session.checkpoint();
                        let n = normal.abs();
                        let square = n.max_element() > 0.996;
                        let mut moved = other.clone();
                        if square {
                            // A face that looks straight along one
                            // direction: slide in that direction only.
                            let k = if n.z >= n.x && n.z >= n.y { 2 } else if n.y >= n.x { 1 } else { 0 };
                            if let Some(on_other) = clicked(&moved) {
                                moved.at[k] += hit[k] - on_other[k];
                                moved.stay[k] = 0;
                            }
                        } else {
                            // A slanted face: it stands square on it, the
                            // clicked places together.
                            let up = if normal.z < 0.0 { -normal } else { normal };
                            moved.tip = [(-up.y).clamp(-1.0, 1.0).asin().to_degrees(), up.x.atan2(up.z).to_degrees()];
                            if let Some(on_other) = clicked(&moved) {
                                for k in 0..3 {
                                    moved.at[k] += hit[k] - on_other[k];
                                }
                                moved.stay = [0; 3];
                            }
                        }
                        session.bp.with[which] = moved;
                        session.touch = None;
                        self.say(if square {
                            "The two faces touch. Do it again with other faces for the other directions."
                        } else {
                            "It stands square on the slanted face, the two clicked places together."
                        });
                    }
                    None => self.say("Click a face of this part (blue)."),
                },
            }
            return true;
        }
        // A click on a hole, bump or pocket other than the selected one
        // selects it, as a click in the drawing does.
        if session.tool == Tool::Pointer {
            // Through the mouth of a hole in the top: that hole, whatever
            // lies behind it.
            let from = eye - part_offset(session, &bed);
            let top = session.bp.height;
            let own = session.bp.shape(View::Top).loops.len();
            let mouth = (toward.z < -1e-4)
                .then(|| from + toward * ((top - from.z) / toward.z))
                .and_then(|p| shape_under(&session.bp, View::Top, [p.x, p.y]))
                .filter(|l| *l < own)
                .map(|l| (View::Top, l));
            let found = mouth.or_else(|| {
                let (hit, view, ..) = hit_part(session, &bed, eye, toward)?;
                let others = [View::Top, View::Front, View::Side].into_iter().filter(|v| *v != view);
                std::iter::once(view).chain(others).find_map(|v| shape_under(&session.bp, v, in_view(v, hit)).map(|l| (v, l)))
            });
            if let Some((view, l)) = found.filter(|f| session.outline != Some(*f)) {
                session.shown = view;
                session.group.1.clear();
                session.multi.clear();
                (session.outline, session.second, session.selected) = (Some((view, l)), None, None);
                return true;
            }
        }
        // Else it puts the selected bump or pocket where the click is.
        let Some(i) = session.outline.and_then(|(view, l)| detail_at(&session.bp, view, l)) else {
            return false;
        };
        let Some((_, view, near, at)) = hit_part(session, &bed, eye, toward) else {
            return false;
        };
        session.checkpoint();
        let old = session.bp.view_size(session.bp.face_of(&session.bp.details[i]));
        let new = session.bp.view_size(view);
        let detail = &mut session.bp.details[i];
        let (lo, hi) = gc_blueprint::tidy::box_mm(&detail.outline, old);
        let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        for p in &mut detail.outline {
            *p = [0, 1].map(|a| (p[a] * old[a] - centre[a] + at[a]) / new[a]);
        }
        detail.view = Some(view);
        (detail.both, detail.far) = (false, !near);
        detail.more.up = 0.0;
        if let Some((tilt, sink, lift)) = gc_blueprint::stand_on(&session.bp, i) {
            let more = &mut session.bp.details[i].more;
            (more.tilt, more.sink, more.lift) = (tilt, sink, lift);
        }
        session.shown = view;
        session.outline = loop_of_detail(&session.bp, i);
        session.selected = None;
        true
    }

    /// Drawing a new shape straight on the part in the 3D view, with a
    /// shape tool: drag from corner to corner on a face. `rays` gives the
    /// ray (eye, direction) through a place on the screen. True while it
    /// uses the drag, so the camera stays still.
    pub(super) fn blueprint_draw_on_part(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rays: impl Fn(egui::Pos2) -> (glam::Vec3, glam::Vec3),
        on_screen: impl Fn(glam::Vec3) -> Option<egui::Pos2>,
    ) -> bool {
        let bed = self.bed.clone();
        let Some(session) = self.blueprint.as_mut() else {
            return false;
        };
        if session.tool == Tool::Pen {
            // The pen on the part: every click on it is a corner, in the
            // drawing that looks at the face the first click was on.
            let size_of = |session: &Session| session.bp.view_size(session.pen.0);
            let place = |session: &Session, p: [f32; 2]| -> Option<egui::Pos2> {
                let (view, near) = (session.pen.0, session.pen_face.unwrap_or(true));
                let size = size_of(session);
                let offset = part_offset(session, &bed);
                let (u, v) = (p[0] * size[0], p[1] * size[1]);
                let out = if near { 1.0e4 } else { -1.0e4 };
                let block = [session.bp.width, session.bp.depth, session.bp.height];
                let (above, toward, level) = match view {
                    View::Top => (glam::Vec3::new(u, v, out), -glam::Vec3::Z, glam::Vec3::new(u, v, if near { block[2] } else { 0.0 })),
                    View::Front => (glam::Vec3::new(u, -out, v), glam::Vec3::Y, glam::Vec3::new(u, if near { 0.0 } else { block[1] }, v)),
                    View::Side => (glam::Vec3::new(out, u, v), -glam::Vec3::X, glam::Vec3::new(if near { block[0] } else { 0.0 }, u, v)),
                };
                let toward = if near { toward } else { -toward };
                on_screen(offset + hit_whole(session, &bed, above + offset, toward).map_or(level, |h| h.0))
            };
            if response.clicked() {
                if let Some(at) = response.interact_pointer_pos() {
                    let (eye, toward) = rays(at);
                    if let Some((hit, view, near, _)) = hit_part(session, &bed, eye, toward) {
                        if session.pen.1.is_empty() || session.pen_face.is_none() {
                            session.pen = (view, Vec::new());
                            session.pen_face = Some(near);
                            session.shown = view;
                        }
                        let size = size_of(session);
                        let uv = in_view(session.pen.0, hit);
                        let p = [(uv[0] / size[0]).clamp(0.0, 1.0), (uv[1] / size[1]).clamp(0.0, 1.0)];
                        let close_to = |session: &Session, node: Option<&([f32; 2], [f32; 2])>| {
                            node.and_then(|n| place(session, n.0)).is_some_and(|s| s.distance(at) < 10.0)
                        };
                        let (on_first, on_last) =
                            (close_to(session, session.pen.1.first()), close_to(session, session.pen.1.last()));
                        if session.pen.1.len() >= 3 && (on_first || on_last) {
                            session.pen_done(true);
                        } else if !on_last {
                            session.pen.1.push((p, [0.0; 2]));
                        }
                    }
                }
            }
            if session.pen_face.is_some() && !session.pen.1.is_empty() {
                let painter = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("pen on part")))
                    .with_clip_rect(response.rect);
                let stroke = egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 200, 120));
                let mut line: Vec<egui::Pos2> =
                    pen_line(&session.pen.1, false).into_iter().filter_map(|p| place(session, p)).collect();
                for (at, _) in &session.pen.1 {
                    if let Some(at) = place(session, *at) {
                        painter.circle_filled(at, 3.0, stroke.color);
                    }
                }
                if let Some(now) = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered()) {
                    line.push(now);
                }
                painter.add(egui::Shape::line(line, stroke));
            }
            return false;
        }
        if session.tool == Tool::Measure {
            // The ruler on the part: click two places on it, and the
            // distance between them is shown. A third click starts anew.
            // What a click at a place on screen means: the middle of a
            // round hole (or boss) of the top when it is in or on the rim
            // of one; else a corner of the part close to it, or an edge
            // (Alt: just where the click is).
            let free = ui.input(|i| i.modifiers.alt);
            let aim = |session: &Session, at: egui::Pos2| -> Option<(glam::Vec3, &'static str)> {
                let (eye, toward) = rays(at);
                let offset = part_offset(session, &bed);
                let top = session.bp.height;
                let from = eye - offset;
                let round = (toward.z.abs() > 1e-4 && !free)
                    .then(|| from + toward * ((top - from.z) / toward.z))
                    .and_then(|on_top| {
                        top_rounds(&session.bp)
                            .into_iter()
                            .filter(|(c, r)| ((on_top.x - c[0]).powi(2) + (on_top.y - c[1]).powi(2)).sqrt() <= r * 1.15 + 0.5)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(c, _)| glam::Vec3::new(c[0], c[1], top))
                    });
                if let Some(middle) = round {
                    return Some((middle, "middle of the hole"));
                }
                let hit = ray_hit(session, &bed, eye, toward)?.0;
                if free {
                    return Some((hit, ""));
                }
                let mesh = session.opened.as_ref().unwrap_or(&session.mesh);
                let reach = (session.bp.width.max(session.bp.depth).max(session.bp.height) * 0.06).max(1.5);
                let mut best: Option<(f32, glam::Vec3, bool)> = None;
                for (place, corner) in sharp_near(mesh, hit, reach) {
                    let Some(there) = on_screen(place + offset) else { continue };
                    let far = there.distance(at);
                    // (A corner wins over an edge that is a little nearer.)
                    let (within, score) = if corner { (14.0, far - 8.0) } else { (8.0, far) };
                    if far <= within && best.is_none_or(|b| score < b.0) {
                        best = Some((score, place, corner));
                    }
                }
                Some(match best {
                    Some((_, place, true)) => (place, "corner"),
                    Some((_, place, false)) => (place, "edge"),
                    None => (hit, ""),
                })
            };
            if response.clicked() {
                if let Some((hit, _)) = response.interact_pointer_pos().and_then(|at| aim(session, at)) {
                    if session.ruler.len() >= 2 {
                        session.ruler.clear();
                    }
                    session.ruler.push(hit);
                }
            }
            // Before the click: a mark where it would land, and on what.
            let aimed = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered()).and_then(|at| aim(session, at));
            let offset = part_offset(session, &bed);
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("ruler on part")))
                .with_clip_rect(response.rect);
            let colour = egui::Color32::from_rgb(255, 210, 60);
            let places: Vec<Option<egui::Pos2>> = session.ruler.iter().map(|p| on_screen(*p + offset)).collect();
            for at in places.iter().flatten() {
                painter.circle_filled(*at, 4.0, colour);
                painter.circle_stroke(*at, 4.0, egui::Stroke::new(1.0, egui::Color32::BLACK));
            }
            if let ([a, b], [Some(from), Some(to)]) = (&session.ruler[..], &places[..]) {
                painter.line_segment([*from, *to], egui::Stroke::new(2.0, colour));
                let d = *b - *a;
                let text = format!(
                    "{:.2} mm\nacross {:.2} · back {:.2} · up {:.2}",
                    d.length(),
                    d.x.abs(),
                    d.y.abs(),
                    d.z.abs()
                );
                let middle = from.lerp(*to, 0.5) + egui::vec2(0.0, -26.0);
                let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), egui::Color32::WHITE);
                let frame = egui::Rect::from_center_size(middle, galley.size() + egui::vec2(12.0, 8.0));
                painter.rect_filled(frame, 4.0, egui::Color32::from_black_alpha(210));
                painter.galley(frame.min + egui::vec2(6.0, 4.0), galley, egui::Color32::WHITE);
            }
            if let Some((place, what)) = aimed {
                if let Some(there) = on_screen(place + offset) {
                    if let ([_], [Some(from)]) = (&session.ruler[..], &places[..]) {
                        painter.line_segment([*from, there], egui::Stroke::new(1.0, colour));
                    }
                    painter.circle_stroke(there, 6.0, egui::Stroke::new(2.0, colour));
                    if !what.is_empty() {
                        painter.circle_filled(there, 2.5, colour);
                        let galley = painter.layout_no_wrap(what.to_string(), egui::FontId::proportional(12.0), egui::Color32::WHITE);
                        let frame = egui::Rect::from_min_size(there + egui::vec2(10.0, 8.0), galley.size() + egui::vec2(8.0, 4.0));
                        painter.rect_filled(frame, 3.0, egui::Color32::from_black_alpha(200));
                        painter.galley(frame.min + egui::vec2(4.0, 2.0), galley, egui::Color32::WHITE);
                    }
                }
            }
            return false;
        }
        session.ruler.clear();
        if session.tool == Tool::Pointer {
            // The pointer on the part: a drag that begins on the selected
            // bump or pocket moves it over its face.
            let pressed = ui.input(|i| i.pointer.press_origin());
            let chosen = session.outline.and_then(|(view, l)| detail_at(&session.bp, view, l));
            // The corners of the selected shape show on the part and can
            // be dragged there (not a circle's, nor a curve's many points).
            let corners: Vec<(usize, egui::Pos2, glam::Vec3)> = chosen
                .map(|i| {
                    let d = &session.bp.details[i];
                    let view = session.bp.face_of(d);
                    let plain = d.outline.len() <= 24
                        && gc_blueprint::tidy::as_circle(&d.outline, session.bp.view_size(view)).is_none();
                    let near = d.faces().0;
                    d.outline
                        .iter()
                        .enumerate()
                        .filter(|_| plain)
                        .filter_map(|(k, p)| {
                            let at = on_part(session, &bed, view, near, *p);
                            on_screen(at).map(|s| (k, s, at))
                        })
                        .collect()
                })
                .unwrap_or_default();
            // A knob in the middle of the selected bump or pocket: drag it
            // away from the part or into it to make the bump higher or
            // the pocket deeper.
            let knob: Option<(usize, egui::Pos2, egui::Vec2)> = chosen.and_then(|i| {
                let d = &session.bp.details[i];
                if d.raise == 0.0 || d.raise.abs() > 500.0 {
                    return None;
                }
                let view = session.bp.face_of(d);
                let near = d.faces().0;
                let n = d.outline.len().max(1) as f32;
                let middle = [d.outline.iter().map(|p| p[0]).sum::<f32>() / n, d.outline.iter().map(|p| p[1]).sum::<f32>() / n];
                let at = on_part(session, &bed, view, near, middle);
                let out = match view {
                    View::Top => glam::Vec3::Z,
                    View::Front => -glam::Vec3::Y,
                    View::Side => glam::Vec3::X,
                } * if near { 1.0 } else { -1.0 };
                let (here, there) = (on_screen(at)?, on_screen(at + out * 10.0)?);
                // (How far the mouse goes on screen for a millimetre outwards.)
                let per_mm = (there - here) / 10.0;
                (per_mm.length() > 0.05).then_some((i, here, per_mm))
            });
            if let Some((i, at, per_mm)) = knob {
                let painter = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("height knob")))
                    .with_clip_rect(response.rect);
                let hot = session.height_on_part.is_some()
                    || ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| h.distance(at) < 11.0);
                let colour = egui::Color32::from_rgb(255, 210, 60);
                let way = per_mm.normalized();
                painter.line_segment([at - way * 14.0, at + way * 14.0], egui::Stroke::new(2.0, colour));
                painter.circle(at, if hot { 7.5 } else { 5.5 }, colour, egui::Stroke::new(1.5, egui::Color32::BLACK));
                if hot {
                    let raise = session.bp.details[i].raise;
                    let text = if raise > 0.0 { format!("{raise:.1} mm high") } else { format!("{:.1} mm deep", -raise) };
                    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), egui::Color32::WHITE);
                    let frame = egui::Rect::from_min_size(at + egui::vec2(12.0, -22.0), galley.size() + egui::vec2(8.0, 4.0));
                    painter.rect_filled(frame, 3.0, egui::Color32::from_black_alpha(200));
                    painter.galley(frame.min + egui::vec2(4.0, 2.0), galley, egui::Color32::WHITE);
                }
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                session.height_on_part = None;
                if let (Some((i, at, per_mm)), Some(from)) = (knob, pressed) {
                    if at.distance(from) < 11.0 {
                        session.checkpoint();
                        session.height_on_part = Some((i, session.bp.details[i].raise, from, per_mm));
                    }
                }
            }
            if let Some((i, began, from, per_mm)) = session.height_on_part {
                if !response.dragged_by(egui::PointerButton::Primary) || i >= session.bp.details.len() {
                    session.height_on_part = None;
                    return response.drag_stopped();
                }
                if let Some(now) = ui.input(|i| i.pointer.latest_pos()) {
                    // In tenths of a millimetre; a bump stays a bump and a
                    // pocket a pocket.
                    let mm = (now - from).dot(per_mm) / per_mm.length_sq();
                    let raise = ((began + mm) * 10.0).round() / 10.0;
                    // (The knob stops a pocket just short of going right
                    // through the part; a hole is its own kind.)
                    let thick = match session.bp.face_of(&session.bp.details[i]) {
                        View::Top => session.bp.height,
                        View::Front => session.bp.depth,
                        View::Side => session.bp.width,
                    };
                    // (The floor left is one that still shows and prints.)
                    let floor = (2.5 * gc_blueprint::auto_cell(&session.bp)).max(0.8);
                    let deepest = (thick - floor).max(0.1).max(-began);
                    session.bp.details[i].raise = if began > 0.0 { raise.clamp(0.1, 500.0) } else { raise.clamp(-deepest, -0.1) };
                }
                return true;
            }
            if !corners.is_empty() {
                let painter = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("corners on part")))
                    .with_clip_rect(response.rect);
                let hover = ui.input(|i| i.pointer.hover_pos());
                for (k, at, _) in &corners {
                    let hot = session.corner_on_part.is_some_and(|c| c.1 == *k)
                        || hover.is_some_and(|h| h.distance(*at) < 9.0);
                    painter.circle(
                        *at,
                        if hot { 6.5 } else { 4.5 },
                        ui.visuals().extreme_bg_color,
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(90, 200, 120)),
                    );
                }
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                session.corner_on_part = None;
                if let (Some(i), Some(from)) = (chosen, pressed) {
                    let nearest = corners
                        .iter()
                        .filter(|c| c.1.distance(from) < 9.0)
                        .min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)));
                    if let Some((k, _, at)) = nearest {
                        session.checkpoint();
                        session.corner_on_part = Some((i, *k, *at - part_offset(session, &bed)));
                    }
                }
            }
            if let Some((i, k, hit)) = session.corner_on_part {
                let alive = session.bp.details.get(i).is_some_and(|d| k < d.outline.len());
                if !response.dragged_by(egui::PointerButton::Primary) || !alive {
                    session.corner_on_part = None;
                    return response.drag_stopped();
                }
                let view = session.bp.face_of(&session.bp.details[i]);
                if let Some(now) = ui.input(|i| i.pointer.latest_pos()) {
                    let (eye, toward) = rays(now);
                    let eye = eye - part_offset(session, &bed);
                    let axis = match view {
                        View::Top => glam::Vec3::Z,
                        View::Front => glam::Vec3::Y,
                        View::Side => glam::Vec3::X,
                    };
                    let down = toward.dot(axis);
                    if down.abs() > 1e-4 {
                        let at = in_view(view, eye + toward * ((hit - eye).dot(axis) / down));
                        let size = session.bp.view_size(view);
                        session.bp.details[i].outline[k] =
                            [(at[0] / size[0]).clamp(0.0, 1.0), (at[1] / size[1]).clamp(0.0, 1.0)];
                    }
                }
                return true;
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                session.move_on_part = None;
                if let (Some(i), Some(from)) = (chosen, pressed) {
                    let (eye, toward) = rays(from);
                    if let Some((hit, ..)) = hit_part(session, &bed, eye, toward) {
                        let view = session.bp.face_of(&session.bp.details[i]);
                        let size = session.bp.view_size(view);
                        let at = in_view(view, hit);
                        let on_it = Shape { loops: vec![session.bp.details[i].outline.clone()] }
                            .contains([at[0] / size[0], at[1] / size[1]]);
                        if on_it {
                            session.checkpoint();
                            session.move_on_part = Some((i, hit, at));
                        }
                    }
                }
            }
            let Some((i, hit, last)) = session.move_on_part else {
                return false;
            };
            if !response.dragged_by(egui::PointerButton::Primary) || i >= session.bp.details.len() {
                // Let go: one that stood on the surface stands on it again
                // where it is now.
                if let Some(more) = session.bp.details.get(i).map(|d| d.more.clone()) {
                    if (more.tilt != [0.0; 2] || more.sink != 0.0) && more.lift == 0.0 {
                        if let Some((tilt, sink, _)) = gc_blueprint::stand_on(&session.bp, i) {
                            let more = &mut session.bp.details[i].more;
                            (more.tilt, more.sink) = (tilt, sink);
                        }
                    }
                }
                session.move_on_part = None;
                return response.drag_stopped();
            }
            let view = session.bp.face_of(&session.bp.details[i]);
            if let Some(now) = ui.input(|i| i.pointer.latest_pos()) {
                // Where the mouse is in the plane the drag began in.
                let (eye, toward) = rays(now);
                let eye = eye - part_offset(session, &bed);
                let axis = match view {
                    View::Top => glam::Vec3::Z,
                    View::Front => glam::Vec3::Y,
                    View::Side => glam::Vec3::X,
                };
                let down = toward.dot(axis);
                if down.abs() > 1e-4 {
                    let at = in_view(view, eye + toward * ((hit - eye).dot(axis) / down));
                    let size = session.bp.view_size(view);
                    let outline = &mut session.bp.details[i].outline;
                    // (It stays in its drawing.)
                    let mut by = [(at[0] - last[0]) / size[0], (at[1] - last[1]) / size[1]];
                    for k in 0..2 {
                        let lo = outline.iter().map(|p| p[k]).fold(f32::MAX, f32::min);
                        let hi = outline.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
                        by[k] = by[k].clamp(-lo, 1.0 - hi);
                    }
                    for p in outline.iter_mut() {
                        *p = [p[0] + by[0], p[1] + by[1]];
                    }
                    session.move_on_part = Some((i, hit, [last[0] + by[0] * size[0], last[1] + by[1] * size[1]]));
                }
            }
            return true;
        }
        let Tool::Shape(kind) = session.tool else {
            session.draw_on_part = None;
            return false;
        };
        let (origin, now) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        if response.drag_started_by(egui::PointerButton::Primary) {
            session.draw_on_part = origin.and_then(|from| {
                let (eye, toward) = rays(from);
                hit_part(session, &bed, eye, toward).map(|(hit, view, near, _)| (from, hit, view, near))
            });
        }
        let Some((from, hit, view, near)) = session.draw_on_part else {
            return false;
        };
        // The corner under the mouse now, in the plane of the first one.
        let corner = |to: egui::Pos2, session: &Session| -> Option<[f32; 2]> {
            let (eye, toward) = rays(to);
            // (On the part itself when the mouse is still over it.)
            if let Some((there, ..)) = hit_part(session, &bed, eye, toward) {
                return Some(in_view(view, there));
            }
            let offset = part_offset(session, &bed);
            let axis = match view {
                View::Top => glam::Vec3::Z,
                View::Front => glam::Vec3::Y,
                View::Side => glam::Vec3::X,
            };
            let down = toward.dot(axis);
            if down.abs() < 1e-4 {
                return None;
            }
            let p = eye - offset + toward * ((hit - (eye - offset)).dot(axis) / down);
            Some(in_view(view, p))
        };
        if response.dragged_by(egui::PointerButton::Primary) {
            // The shape as it will lie on the face, drawn on the part.
            let _ = from;
            if let Some(b) = now.and_then(|now| corner(now, session)) {
                let a = in_view(view, hit);
                let size = session.bp.view_size(view);
                let lo = [0, 1].map(|k| a[k].min(b[k]).clamp(0.0, size[k]));
                let hi = [0, 1].map(|k| a[k].max(b[k]).clamp(0.0, size[k]));
                let offset = part_offset(session, &bed);
                let points: Vec<egui::Pos2> = gc_blueprint::tidy::basic(kind, lo, hi, size)
                    .iter()
                    .filter_map(|p| {
                        let (u, v) = (p[0] * size[0], p[1] * size[1]);
                        // On the surface itself where there is one (a
                        // slope), else level with where the drag began.
                        let out = if near { 1.0e4 } else { -1.0e4 };
                        let (above, toward, level) = match view {
                            View::Top => (glam::Vec3::new(u, v, out), -glam::Vec3::Z, glam::Vec3::new(u, v, hit.z)),
                            View::Front => (glam::Vec3::new(u, -out, v), glam::Vec3::Y, glam::Vec3::new(u, hit.y, v)),
                            View::Side => (glam::Vec3::new(out, u, v), -glam::Vec3::X, glam::Vec3::new(hit.x, u, v)),
                        };
                        let toward = if near { toward } else { -toward };
                        let on = hit_whole(session, &bed, above + offset, toward).map_or(level, |h| h.0);
                        on_screen(offset + on)
                    })
                    .collect();
                let stroke = egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 200, 120));
                // (Above the picture of the part, which is painted later.)
                let painter = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("draw on part")));
                painter.add(egui::Shape::closed_line(points, stroke));
                let text = format!("{:.1} × {:.1} mm", hi[0] - lo[0], hi[1] - lo[1]);
                if let Some(now) = now {
                    painter.text(
                        now + egui::vec2(14.0, 14.0),
                        egui::Align2::LEFT_TOP,
                        text,
                        egui::FontId::proportional(13.0),
                        ui.visuals().strong_text_color(),
                    );
                }
            }
            return true;
        }
        if response.drag_stopped() {
            session.draw_on_part = None;
            let (Some(to), a) = (now, in_view(view, hit)) else {
                return true;
            };
            let Some(b) = corner(to, session) else {
                return true;
            };
            let size = session.bp.view_size(view);
            let lo = [0, 1].map(|k| a[k].min(b[k]).clamp(0.0, size[k]));
            let hi = [0, 1].map(|k| a[k].max(b[k]).clamp(0.0, size[k]));
            if hi[0] - lo[0] < 1.0 || hi[1] - lo[1] < 1.0 {
                return true;
            }
            session.checkpoint();
            session.bp.details.push(Detail {
                outline: gc_blueprint::tidy::basic(kind, lo, hi, size),
                raise: DETAIL_RAISE,
                both: false,
                far: !near,
                pin: false,
                start: 0.0,
                slant: 0.0,
                more: Default::default(),
                view: Some(view),
            });
            let i = session.bp.details.len() - 1;
            if let Some((tilt, sink, lift)) = gc_blueprint::stand_on(&session.bp, i) {
                let more = &mut session.bp.details[i].more;
                (more.tilt, more.sink, more.lift) = (tilt, sink, lift);
            }
            session.shown = view;
            session.outline = loop_of_detail(&session.bp, i);
            session.selected = None;
            session.tool = Tool::Pointer;
            return true;
        }
        session.draw_on_part = None;
        false
    }

    /// The pen is in the hand: clicks in the 3D view are its corners.
    pub(super) fn blueprint_penning(&self) -> bool {
        self.blueprint.as_ref().is_some_and(|s| s.tool == Tool::Pen)
    }

    /// Box of the solid as it stands on the bed.
    pub(super) fn blueprint_bounds(&self) -> Option<(glam::Vec3, glam::Vec3)> {
        let session = self.blueprint.as_ref()?;
        // (With the bed shown: the whole bed and what stands on it.)
        if session.bed_on {
            let high = session.laid.as_ref().map_or(10.0, |l| l.size[2]).max(10.0);
            return Some((
                glam::Vec3::new(self.bed.min[0], self.bed.min[1], 0.0),
                glam::Vec3::new(self.bed.max[0], self.bed.max[1], high),
            ));
        }
        let centre = [
            (self.bed.min[0] + self.bed.max[0]) / 2.0,
            (self.bed.min[1] + self.bed.max[1]) / 2.0,
        ];
        let half = [session.bp.width / 2.0, session.bp.depth / 2.0];
        // As high (and as far below the face) as its bumps reach.
        let (low, high) = session
            .mesh
            .bounds()
            .map_or((0.0, session.bp.height), |(lo, hi)| {
                let lift = (-lo[2]).max(0.0);
                (0.0, hi[2].max(session.bp.height) + lift)
            });
        let (mut min, mut max) = (
            glam::Vec3::new(centre[0] - half[0], centre[1] - half[1], low),
            glam::Vec3::new(centre[0] + half[0], centre[1] + half[1], high),
        );
        // (And the other parts shown with it.)
        let origin = part_offset(session, &self.bed);
        for (index, other) in session.bp.with.iter().enumerate().filter(|_| !session.hide_others) {
            if let Some((_, Ok(solid))) = session.others.iter().find(|o| o.0 == other.file) {
                for p in gc_blueprint::fit::placed_among(solid, index, &session.bp.with).iter().flatten() {
                    let p = glam::Vec3::from(*p) + origin;
                    (min, max) = (min.min(p), max.max(p));
                }
            }
        }
        Some((min, max))
    }

    /// A drag that begins on another part in the 3D view slides that
    /// part over the bed. `ray`: from a place on screen into the scene.
    pub(super) fn blueprint_move_other(&mut self, response: &egui::Response, ray: impl Fn(egui::Pos2) -> (glam::Vec3, glam::Vec3)) -> bool {
        let bed = self.bed.clone();
        let Some(session) = self.blueprint.as_mut() else {
            return false;
        };
        if session.bp.with.is_empty() || session.hide_others || session.touch.is_some() || session.tool != Tool::Pointer {
            session.moving_other = None;
            return false;
        }
        let origin = part_offset(session, &bed);
        let hit = |from: glam::Vec3, toward: glam::Vec3, t: [[f32; 3]; 3], shift: glam::Vec3| -> Option<f32> {
            let [a, b, c] = t.map(|p| glam::Vec3::from(p) + shift);
            let (ab, ac) = (b - a, c - a);
            let p = toward.cross(ac);
            let det = ab.dot(p);
            if det.abs() < 1e-9 {
                return None;
            }
            let s = from - a;
            let u = s.dot(p) / det;
            let q = s.cross(ab);
            let v = toward.dot(q) / det;
            let far = ac.dot(q) / det;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0).then_some(far)
        };
        if response.drag_started_by(egui::PointerButton::Primary) {
            session.moving_other = None;
            if let Some(pos) = response.interact_pointer_pos() {
                let (from, toward) = ray(pos);
                // The nearest thing under the mouse: this part, or another.
                let own = (0..session.mesh.triangles.len()).filter_map(|t| hit(from, toward, session.mesh.corners(t), origin)).fold(f32::MAX, f32::min);
                let mut best: Option<(usize, f32)> = None;
                for (index, other) in session.bp.with.iter().enumerate() {
                    if let Some((_, Ok(solid))) = session.others.iter().find(|o| o.0 == other.file) {
                        for t in gc_blueprint::fit::placed_among(solid, index, &session.bp.with) {
                            if let Some(far) = hit(from, toward, t, origin) {
                                if far < own && best.is_none_or(|b| far < b.1) {
                                    best = Some((index, far));
                                }
                            }
                        }
                    }
                }
                if let Some((index, far)) = best {
                    session.checkpoint();
                    session.moving_other = Some((index, from + toward * far, session.bp.with[index].at));
                }
            }
        }
        let Some((index, grabbed, was)) = session.moving_other else {
            return false;
        };
        if !response.dragged_by(egui::PointerButton::Primary) || index >= session.bp.with.len() {
            session.moving_other = None;
            return response.drag_stopped();
        }
        if let Some(pos) = response.interact_pointer_pos() {
            let (from, toward) = ray(pos);
            // Over the level it was grabbed at; with Shift, straight up and down.
            let up = response.ctx.input(|i| i.modifiers.shift);
            let other = &mut session.bp.with[index];
            if up {
                // (The point on the upright line through the grab nearest the ray.)
                let (w, d) = (from - grabbed, toward);
                let (b, e) = (d.z, d.dot(w));
                let along = (w.z - b * e) / (1.0 - b * b).max(1e-6);
                other.at[2] = ((was[2] + along) * 10.0).round() / 10.0;
                other.stay[2] = 0;
            } else if toward.z.abs() > 1e-4 {
                let there = from + toward * ((grabbed.z - from.z) / toward.z);
                for k in 0..2 {
                    other.at[k] = ((was[k] + there[k] - grabbed[k]) * 10.0).round() / 10.0;
                    other.stay[k] = 0;
                }
            }
        }
        true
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
        // A drawing sheet instead, when asked for one by its name.
        let bytes = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
            let solid = gc_blueprint::build(&session.bp, 0.0);
            gc_blueprint::sheet::svg_of(&session.bp, &session.name, &solid).into_bytes()
        } else {
            // Always at full detail, even if the screen shows a rough one.
            session.bp.plate(0.0, self.bed.max[0] - self.bed.min[0], 6.0).to_stl([0.0; 3])
        };
        match crate::document::write_atomically(&path, &bytes) {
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
        let bp = session.bp.clone();
        let s = self.settings.slice;
        let (tx, rx) = std::sync::mpsc::channel();
        session.slicing = Some(rx);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                let mesh = bp.plate(0.0, bed.max[0] - bed.min[0], 6.0);
                if let (false, Some((lo, hi))) = (bp.objects.is_empty() || bp.print_one, mesh.bounds()) {
                    let (need, have) = ([hi[0] - lo[0], hi[1] - lo[1]], [bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]]);
                    if need[0] > have[0] || need[1] > have[1] {
                        return Err(format!(
                            "All objects beside each other need {:.0} × {:.0} mm, and the bed is {:.0} × {:.0} mm. Untick \"All objects in one print\" and print them one at a time.",
                            need[0], need[1], have[0], have[1]
                        ));
                    }
                }
                slicing::slice(
                    &slicer,
                    &mesh.to_stl([0.0; 3]),
                    &out,
                    s,
                    bed,
                    &gc_blueprint::embed(&bp),
                )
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

    /// Replace the drawing by a case round what it shows: for a Raspberry
    /// Pi 3 B+ with `pi`, else a plain box; the lid or the bottom. The
    /// photo stays under the drawing, where the thing will lie.
    pub(super) fn case_around(&mut self, pi: bool, lid: bool) {
        let Some(old) = self.blueprint.take() else {
            return;
        };
        let from_above = old.photo.as_ref().is_none_or(|p| p.view == View::Top);
        let board = if pi {
            examples::pi_3b_plus()
        } else if from_above {
            examples::Board::plain([old.bp.width, old.bp.depth], old.bp.height)
        } else {
            examples::Board::plain([old.bp.width, old.bp.height], old.bp.depth)
        };
        // One project with two objects: the bottom, and the lid lying on
        // it upside down, its lip inside the rim.
        let name = format!("{} case", old.name);
        let mut session = examples::case(&name, &board, false);
        let top = examples::case(&name, &board, true).bp;
        session.bp.name = "Bottom".into();
        let rim = session.bp.height;
        let which = session.bp.add_object("Lid", top, [0.0, 0.0, rim - 3.0]);
        session.bp.with[which].over = true;
        if let Some(mut photo) = old.photo {
            // Where the board itself is in the picture, and from there
            // where the outside of the case comes.
            let (b, e, around) = (photo.bounds, board.beyond, examples::Board::AROUND);
            let per = [
                (b[2] - b[0]) / (board.size[0] + e[0] + e[2]),
                (b[3] - b[1]) / (board.size[1] + e[1] + e[3]),
            ];
            photo.bounds = [
                b[0] + (e[0] - around) * per[0],
                b[1] + (e[3] - around) * per[1],
                b[2] - (e[2] - around) * per[0],
                b[3] - (e[1] - around) * per[1],
            ];
            photo.view = View::Top;
            photo.strokes.clear();
            session.photo = Some(photo);
            session.photo_owner = "Bottom".into();
        }
        if lid {
            session.switch_object("Lid");
            session.undo.clear();
        }
        self.enter_blueprint(session);
        self.say(if lid {
            "This is the lid, as it is printed. The bottom is the other object: its tab is above the drawing."
        } else {
            "This is the bottom of the case, with the lid on it in orange. The lid is the other object: its tab is above the drawing."
        });
    }

    pub(super) fn blueprint_keys(&mut self, ctx: &egui::Context) {
        if let Some((pi, lid)) = self.blueprint.as_mut().and_then(|s| s.case_wanted.take()) {
            self.case_around(pi, lid);
        }
        if self.blueprint.is_none() || ctx.egui_wants_keyboard_input() {
            return;
        }
        // V or Esc: back to the pointer, as in a drawing program.
        if ctx.input(|i| {
            i.key_pressed(egui::Key::Escape) || (i.modifiers.is_none() && i.key_pressed(egui::Key::V))
        }) {
            if let Some(session) = &mut self.blueprint {
                session.tool = Tool::Pointer;
            }
        }
        if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::P)) {
            if let Some(session) = &mut self.blueprint {
                session.tool = Tool::Pen;
                session.pen.1.clear();
            }
        }
        if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::T)) && !ctx.egui_wants_keyboard_input() {
            if let Some(session) = &mut self.blueprint {
                session.tool = Tool::Text;
            }
        }
        if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::M)) {
            if let Some(session) = &mut self.blueprint {
                session.tool = Tool::Measure;
                session.measure.clear();
            }
        }
        // Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D on the selected hole or detail.
        let (copy, cut, paste, twice) = ctx.input(|i| {
            let has = |f: &dyn Fn(&egui::Event) -> bool| i.events.iter().any(f);
            (
                has(&|e| matches!(e, egui::Event::Copy)),
                has(&|e| matches!(e, egui::Event::Cut)),
                has(&|e| matches!(e, egui::Event::Paste(_))),
                i.modifiers.command && i.key_pressed(egui::Key::D),
            )
        });
        let wish = self.blueprint.as_mut().and_then(|s| s.menu_do.take());
        let (copy, cut, paste, twice) = (copy || wish == Some(1), cut || wish == Some(2), paste || wish == Some(3), twice || wish == Some(4));
        if let (Some(w @ 6..=9), Some(session)) = (wish, self.blueprint.as_mut()) {
            match w {
                6 => drop(session.lock_selected()),
                7 => session.unlock_all(),
                8 => session.keep_together(true),
                _ => session.keep_together(false),
            }
        }
        // Ctrl+2 locks what is selected; Ctrl+Alt+2 unlocks everything.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::Num2)) {
            if let Some(session) = self.blueprint.as_mut() {
                session.unlock_all();
            }
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num2)) {
            if let Some(session) = self.blueprint.as_mut() {
                session.lock_selected();
            }
        }
        if wish == Some(5) {
            if let Some(session) = self.blueprint.as_mut() {
                if session.group.1.len() > 1 {
                    session.delete_group();
                } else {
                    session.checkpoint();
                    session.delete_outline();
                }
            }
        }
        // Ctrl+G keeps the selected shapes together; Ctrl+Shift+G lets go.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::G)) {
            if let Some(session) = self.blueprint.as_mut() {
                session.keep_together(false);
            }
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::G)) {
            if let Some(session) = self.blueprint.as_mut() {
                session.keep_together(true);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            if let Some(session) = self.blueprint.as_mut() {
                session.keys_open = !session.keys_open;
            }
        }
        if copy || cut || paste || twice {
            let session = self.blueprint.as_mut().unwrap();
            let message = if session.group.1.len() > 1 && !paste {
                if twice {
                    session.duplicate_group();
                    "Copied. Drag the copies into place."
                } else {
                    session.copy_group();
                    ctx.copy_text("gcode-cad outline".to_string());
                    if cut {
                        session.delete_group();
                        "Cut. Ctrl+V puts them back, in any drawing."
                    } else {
                        "Copied. Ctrl+V pastes them, in any drawing."
                    }
                }
            } else if paste && session.paste_group() {
                "Pasted. Drag them into place."
            } else if paste {
                if session.paste_outline() {
                    "Pasted. Drag it into place."
                } else {
                    "Nothing copied yet: click a hole or detail and press Ctrl+C first."
                }
            } else if !session.copy_outline() {
                "Click a hole or detail first, then copy it."
            } else if twice {
                session.paste_outline();
                "Copied. Drag the copy into place."
            } else {
                // Something in the clipboard, so Ctrl+V reaches this window.
                ctx.copy_text("gcode-cad outline".to_string());
                if cut {
                    session.checkpoint();
                    session.delete_outline();
                    "Cut. Ctrl+V puts it back, in any drawing."
                } else {
                    "Copied. Ctrl+V pastes it, in any drawing."
                }
            };
            self.say(message);
            return;
        }
        let Some(session) = &mut self.blueprint else {
            return;
        };
        // Arrow keys move the selected hole or detail: 1 mm, with Shift 10,
        // with Alt a tenth.
        let step = ctx.input(|i| {
            let by = if i.modifiers.shift {
                10.0
            } else if i.modifiers.alt {
                0.1
            } else {
                1.0
            };
            let key = |k: egui::Key| i.key_pressed(k) as i32 as f32;
            [
                (key(egui::Key::ArrowRight) - key(egui::Key::ArrowLeft)) * by,
                (key(egui::Key::ArrowUp) - key(egui::Key::ArrowDown)) * by,
            ]
        });
        if step != [0.0, 0.0] && session.nudge(step) {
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
        } else if cmd && pressed(egui::Key::A) {
            // Every point of the drawing on screen (circles keep their handles).
            let view = session.shown;
            let size = session.bp.view_size(view);
            session.multi.clear();
            for (l, outline) in session.bp.shape(view).loops.iter().enumerate() {
                if gc_blueprint::tidy::as_circle(outline, size).is_none() {
                    session
                        .multi
                        .extend((0..outline.len()).map(|i| (view, l, i)));
                }
            }
        } else if pressed(egui::Key::Escape) {
            session.multi.clear();
            session.group.1.clear();
            session.selected = None;
        } else if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            if session.group.1.len() > 1 {
                session.delete_group();
            } else if session.multi.len() > 1 {
                session.checkpoint();
                session.remove_selected_points();
            } else if let Some(point) = session.selected {
                session.checkpoint();
                session.remove_point(point);
            }
        } else if pressed(egui::Key::F) {
            self.pending_fit = true;
        }
    }

    /// Where "Send to the printer" keeps the G-code it makes: the file the
    /// blueprint came from, or next to the photo under the part's name,
    /// never over a file that is not a blueprint of this program.
    fn blueprint_gcode_path(&self) -> Option<PathBuf> {
        let session = self.blueprint.as_ref()?;
        if let (Some(doc), true) = (&self.doc, self.doc_blueprint.is_some()) {
            return Some(doc.path.clone());
        }
        let dir = session
            .photo
            .as_ref()
            .and_then(|p| p.path.parent().map(Path::to_path_buf))
            .filter(|d| d.is_dir())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
        let name = if session.name.trim().is_empty() {
            "part"
        } else {
            session.name.trim()
        };
        (1..100)
            .map(|n| match n {
                1 => dir.join(format!("{name}.gcode")),
                n => dir.join(format!("{name}-{n}.gcode")),
            })
            .find(|path| match std::fs::read(path) {
                Ok(text) => gc_blueprint::extract(&text).is_some(),
                Err(_) => true,
            })
    }

    pub(super) fn blueprint_toolbar(&mut self, ui: &mut egui::Ui) {
        let has_doc = self.doc.is_some();
        // What was asked for in the toolbar: G-code to a file, to the
        // printer, or an STL.
        let mut wanted: Option<&str> = None;
        let mut other_side = false;
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let back = if has_doc {
                "< Back to the G-code"
            } else {
                "Close the blueprint"
            };
            let icon = if has_doc { "back" } else { "close" };
            if icons::named(ui, icon, back).clicked() {
                self.leave_blueprint();
                return;
            }
            if icons::button(ui, "Other photo…")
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
            if icons::named(ui, "other-side", "Look at the part from the other side: the back and the underside")
                .clicked()
            {
                other_side = true;
            }
            if icons::button(ui, "Fit").clicked() {
                self.pending_fit = true;
            }
            icons::toggle(ui, &mut self.settings.show_bed, "Bed");
            ui.separator();
            let busy = session.slicing.is_some();
            // (Its own slicer is always there; PrusaSlicer is only another choice.)
            let can_slice = !busy;
            if busy {
                ui.spinner();
            }
            ui.add_enabled_ui(can_slice, |ui| {
                if icons::named(ui, "send-print", "Send to the printer")
                    .on_hover_text("Makes the G-code and opens the printer's send dialog; nothing is sent before you confirm there")
                    .on_disabled_hover_text("The G-code is being made")
                    .clicked()
                {
                    wanted = Some("print");
                }
                if icons::named(ui, "make-gcode", "Make G-code…")
                    .on_hover_text("Save the sliced part as a G-code file")
                    .on_disabled_hover_text("The G-code is being made")
                    .clicked()
                {
                    wanted = Some("gcode");
                }
            });
            if icons::named(ui, "stl", "Save as STL…")
                .on_hover_text("A 3D model file for any slicer")
                .clicked()
            {
                wanted = Some("stl");
            }
            if icons::named(ui, "copy", "Fits with…")
                .on_hover_text("Show another part with this one, to see how they go together and whether they run into each other")
                .clicked()
            {
                wanted = Some("fit");
            }
            if icons::named(ui, "drawing", "Drawing sheet…")
                .on_hover_text("An A4 page with the front, side and top drawings, the main sizes and a table of the round holes (SVG: opens in a browser or Inkscape, to print or to hand to someone)")
                .clicked()
            {
                wanted = Some("sheet");
            }
            if let Some(session) = &mut self.blueprint {
                if ui.selectable_label(session.keys_open, " ? ").on_hover_text("The keys and mouse moves, in one list (F1)").clicked() {
                    session.keys_open = !session.keys_open;
                }
                let mut inside = session.cut.is_some();
                if icons::selectable_named(ui, inside, "look-inside", "Look inside")
                    .on_hover_text("Cut the front of the part away on screen, to see pockets, walls and holes from the inside; the part itself is not changed")
                    .clicked()
                {
                    inside = !inside;
                    session.cut = inside.then_some(0.5);
                }
                if let Some(cut) = &mut session.cut {
                    ui.add(egui::Slider::new(cut, 0.02..=0.98).show_value(false))
                        .on_hover_text("How far the cut goes");
                    for (from, label, tip) in [
                        (1, "front", "Cut away from the front towards the back"),
                        (0, "side", "Cut away from the left side towards the right"),
                        (2, "above", "Cut away from the top down"),
                    ] {
                        if ui.selectable_label(session.cut_from == from, label).on_hover_text(tip).clicked() {
                            session.cut_from = from;
                        }
                    }
                }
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
        });
        if other_side {
            // Half a turn round, and from below when it was from above.
            self.camera.yaw += std::f32::consts::PI;
            self.camera.pitch = -self.camera.pitch;
        }
        self.fit_window(&ctx);
        self.text_window(&ctx);
        if let Some(session) = &mut self.blueprint {
            let mut open = session.keys_open;
            egui::Window::new("Keys and mouse").open(&mut open).resizable(false).default_pos([420.0, 110.0]).show(&ctx, |ui| {
                egui::Grid::new("bp-keys").num_columns(2).spacing([18.0, 5.0]).striped(true).show(ui, |ui| {
                    for (keys, what) in [
                        ("V or Esc", "The pointer: select, move, reshape"),
                        ("M", "Measure: in the drawing, or two clicks on the 3D part"),
                        ("T", "Lettering"),
                        ("Click a shape", "Select it; drag to move it"),
                        ("Click the 3D part", "Select the bump, pocket or hole there; on plain material: put the selected one there"),
                        ("Drag the yellow knob on the part", "A bump higher, a pocket deeper"),
                        ("Shift-click", "A second shape (distance, join, cut, line up); a third makes a group"),
                        ("Drag over empty paper", "Select the shapes (or points) inside the box"),
                        ("Right-click a shape", "Copy, cut, paste, delete"),
                        ("Right-click a point", "Remove it; on a round corner: sharp again"),
                        ("Arrow keys", "Move the selection 1 mm (Shift 10, Alt 0.1)"),
                        ("Ctrl+C, X, V, D", "Copy, cut, paste, a copy beside it"),
                        ("Ctrl+Z, Ctrl+Y", "Undo, redo"),
                        ("Ctrl+A", "Every point of the drawing"),
                        ("Delete", "Remove what is selected"),
                        ("Mouse wheel", "Zoom the drawing in on the mouse"),
                        ("Middle button, or Space + drag", "Move the paper"),
                        ("Ctrl+0", "Fit the drawing again"),
                        ("Shift while drawing", "Keep the shape even (a square, a circle)"),
                        ("Alt while drawing", "Draw from the middle"),
                        ("Ctrl while drawing or moving", "Exactly under the mouse, not on half millimetres"),
                        ("Alt while moving", "No guides to other shapes"),
                        ("Ctrl+G, Ctrl+Shift+G", "Keep the selected shapes together; let them go"),
                        ("Ctrl+2, Ctrl+Alt+2", "Lock what is selected (the mouse goes past it); unlock everything"),
                        ("F1", "This list"),
                    ] {
                        ui.strong(keys);
                        ui.label(what);
                        ui.end_row();
                    }
                });
            });
            session.keys_open = open;
        }
        let name = self
            .blueprint
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        match wanted {
            Some("print") => match self.blueprint_gcode_path() {
                Some(path) => {
                    self.print_wanted = true;
                    self.make_gcode(&path, &ctx);
                }
                None => self.error = Some("Could not find a place to keep the G-code".into()),
            },
            Some("gcode") => {
                self.print_wanted = false;
                self.dialog_purpose = DialogPurpose::BlueprintGcode;
                self.file_dialog.config_mut().default_file_name = format!("{name}.gcode");
                self.file_dialog.save_file();
            }
            Some("fit") => {
                if let Some(session) = &mut self.blueprint {
                    session.fit_open = !session.fit_open;
                }
            }
            Some("sheet") => {
                self.dialog_purpose = DialogPurpose::SaveStl;
                self.file_dialog.config_mut().default_file_name = format!("{name}.svg");
                self.file_dialog.save_file();
            }
            Some("stl") => {
                self.dialog_purpose = DialogPurpose::SaveStl;
                self.file_dialog.config_mut().default_file_name = format!("{name}.stl");
                self.file_dialog.save_file();
            }
            _ => {}
        }
    }

    /// The guide column of the blueprint screen: five steps, one open at a time.
    /// The contents of one window of the blueprint screen: the open step
    /// (photo, shape, size and print), or with `selected_only` what can
    /// be done with the selected outline or points.
    pub(super) fn blueprint_panel(&mut self, ui: &mut egui::Ui, what: Panel) {
        let selected_only = what == Panel::Selected;
        use gc_blueprint::tidy;
        let Some(mut session) = self.blueprint.take() else {
            return;
        };
        let before = session.bp.clone();
        let mut error = None;
        let mut pick_photo: Option<Option<View>> = None;
        let mut save_stl = false;
        let mut make_gcode = false;
        let mut refit = false;
        let bed = self.bed;

        let from_above = session.bp.detail_view == View::Top;
        let turned = session.bp.build == Build::Turned;

        // Each step of the guide shows one or two parts of the panel.
        let own_loops = session.bp.shape(session.shown).loops.len();
        let detail_chosen = session
            .outline
            .is_some_and(|o| o.0 == session.shown && o.1 >= own_loops);
        let parts: &[usize] = match (what, session.step) {
            (Panel::Selected, _) if detail_chosen => &[2],
            (Panel::Selected, _) => &[],
            (Panel::Print, _) => &[4],
            (Panel::Step, 0) => &[0],
            (Panel::Step, 1) => &[1, 2],
            (Panel::Step, _) => &[3],
        };
        for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            ui.add_space(10.0);
            ui.separator();
        }
        match *part {
            // ---- 1. Photo ------------------------------------------------
            0 => {
                
                match &session.photo {
                    Some(photo) => {
                        let name = photo
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(name);
                    }
                    None => {
                        ui.label("No photo: this blueprint is drawn by hand.");
                    }
                }
                if icons::big(ui, "Choose another photo…").clicked() {
                    pick_photo = Some(None);
                }
                ui.add_space(10.0);
                if session.photo.is_some() && !turned {
                    ui.strong("How was the photo taken?");
                    let mut above = from_above;
                    icons::value(ui, &mut above, true, "From above: the part lies flat")
                        .on_hover_text(
                            "For flat things: a bracket, a phone, a key. It is printed lying down.",
                        );
                    icons::value(ui, &mut above, false, "From the front: the part stands up")
                        .on_hover_text("For things that stand: a vase, a figure, a bottle.");
                    if above != from_above {
                        session.checkpoint();
                        session.lay_flat();
                        refit = true;
                    }
                    ui.add_space(10.0);
                }
                if session.photo.is_some() {
                    egui::CollapsingHeader::new("The outline is wrong?")
                        .default_open(false)
                        .show(ui, |ui| {
                            let old = session.trace;
                            let mut auto = session.trace.threshold == 0.0;
                            ui.checkbox(&mut auto, "Find the object automatically");
                            if auto {
                                session.trace.threshold = 0.0;
                            } else {
                                if session.trace.threshold == 0.0 {
                                    session.trace.threshold = 0.25;
                                }
                                ui.label("How different from the background must it be?");
                                ui.add(
                                    egui::Slider::new(&mut session.trace.threshold, 0.02..=0.9)
                                        .show_value(false),
                                );
                            }
                            ui.label("Left: fewer points. Right: follow the edge closely.");
                            let mut close = 12.5 - session.trace.tolerance;
                            ui.add(egui::Slider::new(&mut close, 0.5..=12.0).show_value(false));
                            session.trace.tolerance = 12.5 - close;
                            ui.checkbox(&mut session.trace.invert, "Swap object and background");
                            ui.checkbox(&mut session.trace.holes, "Keep holes that go through");
                            if old != session.trace {
                                session.checkpoint();
                                if let Err(e) = retrace(&mut session, false) {
                                    session.trace = old;
                                    error = Some(e);
                                }
                            }
                            ui.weak(
                                "Changing these traces the photo again and replaces the drawing.",
                            );
                        });
                    ui.checkbox(&mut session.show_photo, "Show the photo behind the drawing");
                    ui.add_space(10.0);
                    ui.strong("A case for it");
                    super::help::guide(ui, "Makes a box that the thing in the photo fits in, with a lid. Set its real size first.");
                    ui.horizontal(|ui| {
                        if ui.button("Box").on_hover_text("A plain box with room for it").clicked() {
                            session.case_wanted = Some((false, false));
                        }
                        if ui.button("Its lid").clicked() {
                            session.case_wanted = Some((false, true));
                        }
                    });
                    ui.label("It is a Raspberry Pi 3 B+:");
                    ui.horizontal(|ui| {
                        let tip = "Posts under its four holes and an opening for every plug, from the maker's measurements";
                        if ui.button("Case").on_hover_text(tip).clicked() {
                            session.case_wanted = Some((true, false));
                        }
                        if ui.button("Its lid").on_hover_text("With slots for air and an opening over the pins").clicked() {
                            session.case_wanted = Some((true, true));
                        }
                    });
                    ui.add_space(10.0);
                    ui.strong("Fix the photo with a brush");
                    ui.horizontal(|ui| {
                        icons::value(ui, &mut session.brush, BrushMode::Off, "Pointer")
                            .on_hover_text("No brush: the mouse moves the points");
                        icons::value(ui, &mut session.brush, BrushMode::Draw, "Draw");
                        icons::value(ui, &mut session.brush, BrushMode::Erase, "Erase");
                    });
                    if session.brush != BrushMode::Off {
                        let verb = if session.brush == BrushMode::Draw {
                            "Draw"
                        } else {
                            "Erase"
                        };
                        ui.radio_value(
                            &mut session.brush_detail,
                            false,
                            format!("{verb} the part itself"),
                        );
                        ui.radio_value(
                            &mut session.brush_detail,
                            true,
                            format!("{verb} a detail (camera, button)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut session.brush_size, 3.0..=60.0)
                                .text("brush size")
                                .show_value(false),
                        );
                        super::help::guide(ui, "Paint on the photo in the middle. Draw adds what the tracing missed; Erase removes what does not belong. Every stroke traces the photo again, so use the brush before moving points by hand.");
                    }
                    let strokes = session.photo.as_ref().map_or(0, |p| p.strokes.len());
                    if strokes > 0 {
                        let mut redo_trace = false;
                        ui.horizontal(|ui| {
                            if icons::button(ui, "Undo last stroke").clicked() {
                                if let Some(photo) = &mut session.photo {
                                    photo.strokes.pop();
                                }
                                redo_trace = true;
                            }
                            if icons::button(ui, "Remove all strokes").clicked() {
                                if let Some(photo) = &mut session.photo {
                                    photo.strokes.clear();
                                }
                                redo_trace = true;
                            }
                        });
                        if redo_trace {
                            session.checkpoint();
                            if let Err(e) = retrace(&mut session, false) {
                                error = Some(e);
                            }
                        }
                    }
                }
            }

            // ---- 2. Shape ------------------------------------------------
            1 => {
                ui.label("The blue line is the outside of the part.")
                    .on_hover_text("Select a shape and drag the squares around it to resize it (Shift keeps its proportions). Drag the small ring inside a corner to round it (Alt: only that corner; right-click: sharp again). Drag a point to move it. Click the line to add a point. Right-click a point to remove it. Drag a box over empty space to select several points (Shift-click adds one), then drag one to move them all or press Delete. Click a hole, then Ctrl+C and Ctrl+V to copy it (Ctrl+D does both); it can be pasted in another drawing. The arrow keys move the selected hole 1 mm (Shift: 10, Alt: 0.1).");
                ui.add_space(8.0);
                let view = session.shown;
                ui.strong(format!("Tidy the {} drawing", view.label().to_lowercase()));
                let mut new_shape: Option<Shape> = None;
                let added: Option<usize> = None;
                let add_hole = None;
                let shape = session.bp.shape(view).clone();
                #[allow(clippy::type_complexity)]
                let all = |f: &dyn Fn(&[[f32; 2]]) -> Vec<[f32; 2]>| Shape {
                    loops: shape.loops.iter().map(|o| f(o)).collect(),
                };
                ui.columns(2, |cols| {
                    if icons::big(&mut cols[0], "Smoother")
                        .on_hover_text("Round the corners")
                        .clicked()
                    {
                        new_shape = Some(all(&|o| tidy::smooth(o)));
                    }
                    if icons::big(&mut cols[1], "Fewer points")
                        .on_hover_text("Keep only the points that matter; click again for fewer")
                        .clicked()
                    {
                        new_shape = Some(all(&|o| tidy::fewer_points(o)));
                    }
                    if icons::big(&mut cols[0], "Make symmetric")
                        .on_hover_text("Copy the left half onto the right")
                        .clicked()
                    {
                        new_shape = Some(shape.mirrored());
                    }
                });
                ui.add_space(6.0);
                ui.label(format!("{} points", shape.point_count()));
                ui.add_space(8.0);
                let size = session.bp.view_size(view);
                ui.strong("The outside as a plain shape");
                if let Some(kind) = palette(ui, "Start again from") {
                    let mut s = shape.clone();
                    let outside = tidy::basic(kind, [0.0, 0.0], size, size);
                    match s.loops.first_mut() {
                        Some(first) => *first = outside,
                        None => s.loops.push(outside),
                    }
                    new_shape = Some(s);
                }
                if view == View::Side && icons::button(ui, "Same as the front drawing").clicked() {
                    new_shape = Some(session.bp.front.clone());
                }
                if icons::button(ui, "Trace a photo into this drawing…").clicked() {
                    pick_photo = Some(Some(view));
                }
                if let Some(s) = new_shape {
                    *session.bp.shape_mut(view) = s;
                    session.selected = None;
                    session.outline = added.map(|l| (view, l));
                }
                if let Some(kind) = add_hole {
                    session.add_hole(kind);
                }
            }

            // ---- 3. Details ----------------------------------------------
            2 => {
                ui.strong("Details");
                if !turned && session.bp.details.len() > 1 {
                    // Looking back through the steps, like a timeline.
                    let all = session.bp.details.len();
                    let mut steps = session.upto.unwrap_or(all);
                    ui.horizontal(|ui| {
                        ui.label("Look back");
                        if ui
                            .add(egui::Slider::new(&mut steps, 0..=all).suffix(format!(" of {all} steps")))
                            .on_hover_text("Shows the part in 3D as it was after that many bumps and pockets, in the order they were made (all drawings together). A shape you add while looking back goes in at that point in the order. Saving, exporting and printing always use the whole part.")
                            .changed()
                        {
                            session.upto = (steps < all).then_some(steps);
                        }
                    });
                    // The steps as a strip: click one to see the part as it
                    // was right after it; the last one shows everything.
                    let shown = session.upto.unwrap_or(all);
                    let mut pick = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, d) in session.bp.details.iter().enumerate() {
                            let kind = if d.more.fillet > 0.0 {
                                "round"
                            } else if d.more.sweep > 0.0 {
                                "bar"
                            } else if d.raise > 0.0 {
                                "bump"
                            } else if d.raise < 0.0 {
                                "pocket"
                            } else {
                                "flat"
                            };
                            let face = match d.view.unwrap_or(session.bp.detail_view) {
                                View::Front => "front",
                                View::Top => "top",
                                View::Side => "side",
                            };
                            let mut text = egui::RichText::new(format!("{}", i + 1)).small();
                            if d.more.off || i >= shown {
                                text = text.weak();
                            }
                            if ui
                                .selectable_label(i + 1 == shown, text)
                                .on_hover_text(format!("Step {}: a {kind} in the {face} drawing{}. Click to see the part as it was right after this step.", i + 1, if d.more.off { " (switched off)" } else { "" }))
                                .clicked()
                            {
                                pick = Some(i + 1);
                            }
                        }
                    });
                    if let Some(steps) = pick {
                        session.upto = (steps < all).then_some(steps);
                    }
                    if session.upto.is_some() {
                        ui.colored_label(ui.visuals().warn_fg_color, "Looking back: the 3D view is not the whole part.");
                    }
                }
                if turned {
                    ui.label("A turned part has no details.");
                } else {
                    let dv = session.shown;
                    ui.label(format!(
                        "Green shapes in the {} drawing: bumps, pockets and holes.",
                        dv.label().to_lowercase()
                    ));
                    super::help::guide(ui, "• Drag inside a shape to move it\n• Drag its points to reshape it");
                    ui.add_space(6.0);
                    let size = session.bp.view_size(dv);
                    let own = session.bp.shape(dv).loops.len();
                    let in_view = session.bp.details_in(dv);
                    let chosen = session
                        .outline
                        .filter(|o| o.0 == dv)
                        .and_then(|o| detail_at(&session.bp, dv, o.1));
                    let mut remove = None;
                    let mut choose = None;
                    // A step moved earlier (false) or later (true) in the order.
                    let mut shift: Option<(usize, bool)> = None;
                    let mut stand: Option<usize> = None;
                    let mut section_like: Option<(usize, usize)> = None;
                    let mut retype: Option<(usize, String)> = None;
                    let mut rise_like: Option<(usize, usize)> = None;
                    let in_front = session.bp.details_in(View::Front);
                    for (i, detail) in session.bp.details.iter_mut().enumerate() {
                        let Some(number) = in_view.iter().position(|&d| d == i) else {
                            continue;
                        };
                        let frame = if chosen == Some(i) {
                            egui::Frame::group(ui.style()).fill(ui.visuals().faint_bg_color)
                        } else {
                            egui::Frame::group(ui.style())
                        };
                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        chosen == Some(i),
                                        format!("Detail {}", number + 1),
                                    )
                                    .clicked()
                                {
                                    choose = Some(i);
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icons::button(ui, "Delete").clicked() {
                                            remove = Some(i);
                                        }
                                        if tidy::roundness(&detail.outline, size) < 0.995
                                            && icons::button(ui, "Make circle").clicked()
                                        {
                                            detail.outline = tidy::circle(&detail.outline, size);
                                        }
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                let mut kind = detail_kind(detail.raise);
                                let old = kind;
                                icons::value(ui, &mut kind, DetailKind::Raised, "Bump");
                                icons::value(ui, &mut kind, DetailKind::Sunk, "Pocket");
                                icons::value(ui, &mut kind, DetailKind::Hole, "Hole");
                                icons::value(ui, &mut kind, DetailKind::Flat, "Flat")
                                    .on_hover_text("Switched off");
                                if kind != old {
                                    let depth = if detail.raise.abs() > 0.0
                                        && detail.raise > THROUGH / 2.0
                                    {
                                        detail.raise.abs()
                                    } else {
                                        DETAIL_RAISE
                                    };
                                    detail.raise = match kind {
                                        DetailKind::Raised => depth,
                                        DetailKind::Sunk => -depth,
                                        DetailKind::Hole => THROUGH,
                                        DetailKind::Flat => 0.0,
                                    };
                                }
                                match kind {
                                    DetailKind::Raised => {
                                        ui.add(
                                            egui::DragValue::new(&mut detail.raise)
                                                .speed(0.1)
                                                .range(0.1..=500.0)
                                                .suffix(" mm high"),
                                        );
                                    }
                                    DetailKind::Sunk => {
                                        let mut deep = -detail.raise;
                                        ui.add(
                                            egui::DragValue::new(&mut deep)
                                                .speed(0.1)
                                                .range(0.1..=500.0)
                                                .suffix(" mm deep"),
                                        );
                                        detail.raise = -deep;
                                    }
                                    _ => {}
                                }
                            });
                            ui.horizontal(|ui| {
                                let mut on = !detail.more.off;
                                if ui
                                    .checkbox(&mut on, "on")
                                    .on_hover_text("Switched off it stays in the drawing but is left out of the part")
                                    .changed()
                                {
                                    detail.more.off = !on;
                                }
                                if ui
                                    .small_button("earlier")
                                    .on_hover_text("Make it earlier. Later shapes win where they overlap.")
                                    .clicked()
                                {
                                    shift = Some((i, false));
                                }
                                if ui.small_button("later").on_hover_text("Make it later in the order").clicked() {
                                    shift = Some((i, true));
                                }
                            });
                            ui.push_id(("more", i), |ui| {
                                let used = detail.more != gc_blueprint::More::default();
                                egui::CollapsingHeader::new("More").default_open(used).show(ui, |ui| {
                                    let more = &mut detail.more;
                                    egui::Grid::new("more").num_columns(2).show(ui, |ui| {
                                        ui.label("Round its edge")
                                            .on_hover_text("The top edge of a bump, or the edge around the floor of a pocket");
                                        ui.add(
                                            egui::DragValue::new(&mut more.round)
                                                .speed(0.1)
                                                .range(0.0..=50.0)
                                                .suffix(" mm")
                                                .max_decimals(1),
                                        );
                                        ui.end_row();
                                        ui.label("Leaning")
                                            .on_hover_text("Degrees it leans to the right and upwards in this drawing as it goes out of (or into) the face: a hole drilled at an angle, a leaning post");
                                        ui.horizontal(|ui| {
                                            for lean in &mut more.lean {
                                                ui.add(
                                                    egui::DragValue::new(lean)
                                                        .speed(0.5)
                                                        .range(-75.0..=75.0)
                                                        .suffix("°")
                                                        .max_decimals(0),
                                                );
                                            }
                                        });
                                        ui.end_row();
                                        ui.label("Tilted")
                                            .on_hover_text("Degrees its whole drawing plane is tilted to the right and upwards, about the middle of the shape. It keeps its true shape: a tilted hole stays round and its floor square to it, as if drawn on a slanted plane");
                                        ui.horizontal(|ui| {
                                            for tilt in &mut more.tilt {
                                                ui.add(
                                                    egui::DragValue::new(tilt)
                                                        .speed(0.5)
                                                        .range(-75.0..=75.0)
                                                        .suffix("°")
                                                        .max_decimals(0),
                                                );
                                            }
                                        });
                                        ui.end_row();
                                        ui.label("Below the face")
                                            .on_hover_text("How far inside the part its drawing plane lies: where a lower or sloping surface under it is. Less than nothing is above the face, on top of a bump");
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::DragValue::new(&mut more.sink)
                                                    .speed(0.2)
                                                    .range(-500.0..=500.0)
                                                    .suffix(" mm")
                                                    .max_decimals(1),
                                            );
                                            if ui
                                                .button("Stand on the surface")
                                                .on_hover_text("Tilts and lowers this shape so it stands square on the surface of the part under its middle: a chimney on a sloping roof, a hole square into a slanted face. A hole over a bump that already stands this way goes into its top, along it")
                                                .clicked()
                                            {
                                                stand = Some(i);
                                            }
                                        });
                                        ui.end_row();
                                        ui.label("");
                                        ui.checkbox(&mut more.drape, "follows the surface")
                                            .on_hover_text("Measured from the surface of the part under it instead of from the flat face: a raised shape of even height on a dome, an engraving of even depth in a curved top, a bar that runs over a hill");
                                        ui.end_row();
                                        ui.label("A bar along the line")
                                            .on_hover_text("Not filled in: a round bar this thick that follows the outline (a rim, a handle ring). In a pocket or flat shape it is a groove instead. The height is where the middle of the bar lies.");
                                        ui.add(
                                            egui::DragValue::new(&mut more.sweep)
                                                .speed(0.1)
                                                .range(0.0..=500.0)
                                                .suffix(" mm")
                                                .max_decimals(1),
                                        );
                                        ui.end_row();
                                        if more.sweep > 0.0 {
                                            ui.label("");
                                            ui.horizontal(|ui| {
                                                ui.checkbox(&mut more.sweep_square, "square bar")
                                                    .on_hover_text("The bar (or groove) is square instead of round");
                                                ui.checkbox(&mut more.open, "open")
                                                    .on_hover_text("The line is open: the bar does not go back from its last point to its first (a hook, a handle, a stroke of writing)");
                                            });
                                            ui.end_row();
                                            ui.label("");
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::DragValue::new(&mut more.sweep_tall)
                                                        .speed(0.1)
                                                        .range(0.0..=500.0)
                                                        .suffix(" mm high")
                                                        .max_decimals(1),
                                                )
                                                .on_hover_text("How high the bar is, when that is not the same as its thickness: a flat band, or a thin wall standing along the line. Nothing: as high as it is thick.");
                                            });
                                            ui.end_row();
                                            ui.label("Climbs")
                                                .on_hover_text("The bar climbs this many mm every time it goes round the line, for this many turns: a screw thread, a spring, a spiral ramp. Along an open line it climbs this much from its start to its end: a ramp, a rail going up");
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::DragValue::new(&mut more.climb)
                                                        .speed(0.1)
                                                        .range(0.0..=200.0)
                                                        .suffix(if more.open { " mm in all" } else { " mm a turn" })
                                                        .max_decimals(1),
                                                );
                                                if more.climb > 0.0 && !more.open {
                                                    more.turns = more.turns.max(1.0);
                                                    ui.add(
                                                        egui::DragValue::new(&mut more.turns)
                                                            .speed(0.05)
                                                            .range(1.0..=60.0)
                                                            .suffix(" turns")
                                                            .max_decimals(0),
                                                    );
                                                }
                                            });
                                            ui.end_row();
                                            if dv == View::Top {
                                                ui.label("Its height")
                                                    .on_hover_text("Draw a shape in the front drawing whose top edge is the line the bar should follow in height, and pick it here. The bar then runs where it is drawn from above, as high as that line: its path through space is given by the two drawings. That shape is switched off.");
                                                ui.horizontal(|ui| {
                                                    ui.menu_button("like a front shape", |ui| {
                                                        if in_front.is_empty() {
                                                            ui.label("There is no shape in the front drawing yet.");
                                                        }
                                                        for (n, &other) in in_front.iter().enumerate() {
                                                            if ui.button(format!("Front shape {}", n + 1)).clicked() {
                                                                rise_like = Some((i, other));
                                                            }
                                                        }
                                                    });
                                                    if !more.rise.is_empty() && ui.button("level").clicked() {
                                                        more.rise.clear();
                                                    }
                                                });
                                                ui.end_row();
                                            }
                                            ui.label("Its cross-section")
                                                .on_hover_text("The shape of the bar when cut through: from the inside of the line (left) to the outside, and from low to high. A triangle gives a ridge or a knife edge, a half-round shape a bead.");
                                            ui.vertical(|ui| {
                                                ui.set_max_width(190.0);
                                                ui.push_id("section", |ui| {
                                                    if let Some(kind) = palette(ui, "Its cross-section is a") {
                                                        more.profile = gc_blueprint::tidy::basic(kind, [0.0, 0.0], [1.0, 1.0], [1.0, 1.0]);
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                if !more.profile.is_empty() && ui.button("plain").clicked() {
                                                    more.profile.clear();
                                                }
                                                ui.menu_button("like a shape", |ui| {
                                                    for (n, &other) in in_view.iter().enumerate() {
                                                        if other != i && ui.button(format!("Detail {}", n + 1)).clicked() {
                                                            section_like = Some((i, other));
                                                        }
                                                    }
                                                })
                                                .response
                                                .on_hover_text("Draw the cross-section yourself as a shape in this drawing and pick it here: the bar takes its outline and its size, and that shape is switched off");
                                                });
                                            });
                                            ui.end_row();
                                        }
                                        if dv != View::Top {
                                            ui.label("Placed higher")
                                                .on_hover_text("The shape is put this many mm higher than it is drawn: above the block, for a window or a knob on the side of a tall bump.");
                                            ui.add(
                                                egui::DragValue::new(&mut more.up)
                                                    .speed(0.5)
                                                    .range(0.0..=500.0)
                                                    .suffix(" mm")
                                                    .max_decimals(1),
                                            );
                                            ui.end_row();
                                        }
                                        ui.label("Round the part's edges here")
                                            .on_hover_text("Draw this shape around the edges you want rounded (in the drawing where you see them), then set how round. The shape then does nothing else: it only marks where the part's own edges are rounded.");
                                        ui.add(
                                            egui::DragValue::new(&mut more.fillet)
                                                .speed(0.1)
                                                .range(0.0..=20.0)
                                                .suffix(" mm")
                                                .max_decimals(1),
                                        );
                                        ui.end_row();
                                        if detail.raise < 0.0 {
                                            ui.label("Starts above the face")
                                                .on_hover_text("For a pocket in the top of a bump (the inside of a cup): how high above the face it begins. Its depth is counted down from there.");
                                            ui.add(
                                                egui::DragValue::new(&mut more.lift)
                                                    .speed(0.5)
                                                    .range(0.0..=500.0)
                                                    .suffix(" mm")
                                                    .max_decimals(1),
                                            );
                                            ui.end_row();
                                        }
                                        if !more.words.is_empty() {
                                            ui.label("Its text")
                                                .on_hover_text("Type other text; it keeps its place and the height of its letters. Turning it or pulling its points before this is undone by it.");
                                            let mut words = more.words.clone();
                                            if ui.add(egui::TextEdit::singleline(&mut words).desired_width(150.0)).changed() && !words.trim().is_empty() {
                                                retype = Some((i, words));
                                            }
                                            ui.end_row();
                                        }
                                        ui.label("Turn it");
                                        let mut turn = 0.0f32;
                                        if ui
                                            .add(egui::DragValue::new(&mut turn).speed(1.0).suffix("°"))
                                            .on_hover_text("Drag to turn the shape, or type an angle to turn it that much")
                                            .changed()
                                        {
                                            let top = tidy::placed(&more.top, &detail.outline, size);
                                            detail.outline = tidy::turned(&detail.outline, turn, size);
                                            more.top = tidy::within(&tidy::turned(&top, turn, size), &detail.outline, size);
                                        }
                                        ui.end_row();
                                    });
                                    // A loft: what it changes into, and
                                    // (once that is chosen) by way of what.
                                    let (lo, hi) = tidy::box_mm(&detail.outline, size);
                                    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
                                    ui.label("Changes into, at its top or floor:")
                                        .on_hover_text("Pick a shape: the bump or pocket changes smoothly from its outline into that shape (square to round, wide to narrow)");
                                    ui.push_id("into", |ui| loft_shape(ui, "Changes into a", &mut more.top, w, h));
                                    if more.top.is_empty() {
                                        more.mid.clear();
                                    } else {
                                        ui.label("By way of, halfway:")
                                            .on_hover_text("A third shape it passes halfway: a waist, a belly, a neck");
                                        ui.push_id("mid", |ui| loft_shape(ui, "Halfway it is a", &mut more.mid, w, h));
                                    }
                                });
                            });
                        });
                    }
                    if let Some(i) = choose {
                        session.outline = loop_of_detail(&session.bp, i);
                        session.selected = None;
                    }
                    if let Some((i, words)) = retype {
                        // The new text where the old was, its letters as high.
                        let font = lettering_font(&session.bp.details[i].more.font);
                        let old = gc_blueprint::text::outline(session.bp.details[i].more.words.trim(), &font);
                        let new = gc_blueprint::text::outline(words.trim(), &font);
                        if let (Some((_, was)), Some((letters, room))) = (old, new) {
                            let size = session.bp.view_size(session.bp.face_of(&session.bp.details[i]));
                            let (lo, hi) = gc_blueprint::tidy::box_mm(&session.bp.details[i].outline, size);
                            let scale = ((hi[1] - lo[1]) / was[1].max(1e-6))
                                .min(size[0] * 0.98 / room[0].max(1e-6));
                            let from = [0, 1].map(|k| lo[k].min(size[k] - room[k] * scale).max(0.0));
                            let mut points: Vec<[f32; 2]> = letters
                                .iter()
                                .map(|p| [(from[0] + p[0] * scale) / size[0], (from[1] + p[1] * scale) / size[1]])
                                .collect();
                            let area = |p: &[[f32; 2]]| -> f32 {
                                (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum()
                            };
                            if (area(&points) > 0.0) != (area(&session.bp.details[i].outline) > 0.0) {
                                points.reverse();
                            }
                            session.bp.details[i].outline = points;
                        }
                        session.bp.details[i].more.words = words;
                    }
                    if let Some((i, other)) = rise_like {
                        session.bp.details[i].more.rise = rise_from(&session.bp, other);
                        session.bp.details[other].more.off = true;
                        session.outline = None;
                    }
                    if let Some((i, other)) = section_like {
                        let size = session.bp.view_size(dv);
                        let outline = session.bp.details[other].outline.clone();
                        let (lo, hi) = gc_blueprint::tidy::box_mm(&outline, size);
                        let more = &mut session.bp.details[i].more;
                        more.profile = gc_blueprint::tidy::within(&outline, &outline, size);
                        (more.sweep, more.sweep_tall) = ((hi[0] - lo[0]).max(0.2), (hi[1] - lo[1]).max(0.2));
                        session.bp.details[other].more.off = true;
                        session.outline = None;
                    }
                    if let Some(i) = stand {
                        match gc_blueprint::stand_on(&session.bp, i) {
                            Some((tilt, sink, lift)) => {
                                session.bp.details[i].more.tilt = tilt;
                                session.bp.details[i].more.sink = sink;
                                session.bp.details[i].more.lift = lift;
                                session.outline = None;
                            }
                            // (Nothing of the part under its middle: left as it is.)
                            None => {}
                        }
                    }
                    if let Some((i, later)) = shift {
                        if let Some(at) = in_view.iter().position(|&d| d == i) {
                            let other = if later { in_view.get(at + 1) } else { at.checked_sub(1).map(|a| &in_view[a]) };
                            if let Some(&other) = other {
                                session.bp.details.swap(i, other);
                                session.outline = None;
                            }
                        }
                    }
                    if let Some(i) = remove {
                        session.bp.details.remove(i);
                        session.selected = None;
                        session.outline = None;
                    }
                    if in_view.is_empty() {
                        ui.weak("No details yet.");
                    }
                    ui.add_space(6.0);
                    ui.strong("Add a detail");
                    super::help::guide(ui, "Starts as a bump; choose bump, pocket or hole above.");
                    if let Some(kind) = palette(ui, "Add a detail") {
                        session.bp.details.push(Detail {
                            outline: new_basic(kind, size),
                            raise: DETAIL_RAISE,
                            both: false,
                            far: false,
                            pin: false,
                            start: 0.0,
                            slant: 0.0,
                            more: Default::default(),
                            view: Some(dv),
                        });
                        session.outline = Some((dv, own + session.bp.details_in(dv).len() - 1));
                    }
                    if !in_view.is_empty() {
                        ui.columns(2, |cols| {
                            if icons::button(&mut cols[0], "Make all circles").clicked() {
                                for &i in &in_view {
                                    let d = &mut session.bp.details[i];
                                    d.outline = tidy::circle(&d.outline, size);
                                }
                            }
                            if icons::button(&mut cols[1], "Delete all").clicked() {
                                let default = session.bp.detail_view;
                                session.bp.details.retain(|d| d.view.unwrap_or(default) != dv);
                                session.outline = None;
                                session.selected = None;
                            }
                        });
                    }
                }
            }

            // ---- 4. Size -------------------------------------------------
            3 => {
                
                ui.label("Measure the real thing and type it in.");
                super::help::guide(ui, "Every drawing also shows its own two sizes, below it and to its left; they can be changed there too.");
                ui.add_space(6.0);
                let bp = &mut session.bp;
                let (w0, h0, d0) = (bp.width, bp.height, bp.depth);
                let field = |ui: &mut egui::Ui, label: &str, value: &mut f32| {
                    ui.label(label);
                    ui.add(
                        egui::DragValue::new(value)
                            .speed(0.5)
                            .range(1.0..=1000.0)
                            .suffix(" mm")
                            .min_decimals(1)
                            .max_decimals(1),
                    );
                    ui.end_row();
                };
                egui::Grid::new("bp-size")
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        if turned {
                            field(ui, "Diameter", &mut bp.width);
                            field(ui, "Height", &mut bp.height);
                        } else if from_above {
                            field(ui, "Width  (left to right)", &mut bp.width);
                            field(ui, "Length  (bottom to top of the photo)", &mut bp.depth);
                            field(ui, "Thickness", &mut bp.height);
                        } else {
                            field(ui, "Width  (left to right)", &mut bp.width);
                            field(ui, "Height", &mut bp.height);
                            field(ui, "Thickness  (front to back)", &mut bp.depth);
                        }
                    });
                ui.checkbox(
                    &mut session.keep_proportions,
                    "Keep the shape of the photo (the two sizes change together)",
                );
                if session.keep_proportions && !turned {
                    if from_above {
                        if bp.width != w0 {
                            bp.depth = d0 * bp.width / w0;
                        } else if bp.depth != d0 {
                            bp.width = w0 * bp.depth / d0;
                        }
                    } else if bp.width != w0 {
                        bp.height = h0 * bp.width / w0;
                    } else if bp.height != h0 {
                        bp.width = w0 * bp.height / h0;
                    }
                }
                if bp.width > bed.max[0] - bed.min[0]
                    || bp.depth > bed.max[1] - bed.min[1]
                    || bp.height > bed.height
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "This is larger than the printer bed.",
                    );
                }
                ui.add_space(12.0);
                ui.strong("Finish");
                egui::Grid::new("bp-finish")
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Round the edges")
                            .on_hover_text("Every outer edge of the part is rounded this much. The face it is printed on stays flat. Walls thinner than twice this keep sharp edges.");
                        ui.add(
                            egui::DragValue::new(&mut bp.edge)
                                .speed(0.1)
                                .range(0.0..=20.0)
                                .suffix(" mm")
                                .max_decimals(1),
                        );
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut bp.edge_flat, "cut flat instead")
                            .on_hover_text("The edges are cut off flat (a chamfer) instead of rounded");
                        ui.end_row();
                        ui.label("Round the inside corners")
                            .on_hover_text("Every inside corner is filled with a round this big, which makes the part stronger there.");
                        ui.add(
                            egui::DragValue::new(&mut bp.inner)
                                .speed(0.1)
                                .range(0.0..=20.0)
                                .suffix(" mm")
                                .max_decimals(1),
                        );
                        ui.end_row();
                        ui.label("Hollow, with walls of")
                            .on_hover_text("Empty the inside of the part, leaving walls this thick. 0: solid.");
                        ui.add(
                            egui::DragValue::new(&mut bp.shell)
                                .speed(0.1)
                                .range(0.0..=50.0)
                                .suffix(" mm")
                                .max_decimals(1),
                        );
                        ui.end_row();
                    });
                if bp.shell > 0.0 {
                    ui.checkbox(&mut bp.shell_open, "Open at the top (a box or a cup)");
                }
                ui.add_space(12.0);
                ui.strong("Kind of part");
                icons::value(ui, &mut bp.build, Build::Views, "Normal")
                    .on_hover_text(
                        "The outline with a thickness; the other two drawings can cut it further",
                    );
                icons::value(ui, &mut bp.build, Build::Turned, "Round, like a vase or a knob")
                    .on_hover_text("The front drawing is turned around its middle");
                if bp.build == Build::Turned && !turned {
                    if from_above {
                        session.lay_flat();
                    }
                    session.bp.front = session.bp.front.mirrored();
                    // Seen from above a round part is a circle.
                    session.bp.depth = session.bp.width;
                    let size = session.bp.view_size(View::Top);
                    session.bp.top.loops[0] =
                        tidy::basic(tidy::Basic::Circle, [0.0, 0.0], size, size);
                    session.shown = View::Front;
                    refit = true;
                }
            }

            // ---- 5. Print ------------------------------------------------
            _ => {
                ui.strong("Print");
                let bp = &session.bp;
                let volume = session.mesh.volume() / 1000.0;
                ui.label(format!(
                    "{:.1} × {:.1} × {:.1} mm",
                    bp.width, bp.depth, bp.height
                ));
                ui.label(format!(
                    "{volume:.1} cm³, about {:.0} g if printed solid in PLA",
                    volume * DENSITY
                ));
                ui.add_space(8.0);
                // On the bed: shown in the 3D view beside this, as it lies.
                if session.print_tab {
                    if let Some(action) = App::bed_controls(ui, &mut self.settings.slice, session.laid.as_ref(), self.bed, &session.name, !session.mesh.triangles.is_empty()) {
                        self.profile_action = Some(action);
                    }
                    ui.strong("How it is printed");
                }
                if session.slicer.is_some() || self.settings.slice.own {
                    let (hangs, size) = match &session.laid {
                        Some(laid) if session.print_tab => (laid.hangs as f32, laid.size),
                        _ => (session.overhang, [session.bp.width, session.bp.depth, session.bp.height]),
                    };
                    if let Some(action) = slicing::settings_ui(ui, &mut self.settings.slice, hangs, size) {
                        self.profile_action = Some(action);
                    }
                    ui.add_space(6.0);
                    if !session.bp.objects.is_empty() {
                        let mut all = !session.bp.print_one;
                        let count = session.bp.objects.len() + 1;
                        if ui.checkbox(&mut all, format!("All {count} objects in one print"))
                            .on_hover_text("Each object is printed as it is drawn, beside the others on the bed. Off: only the object you are drawing. Saving an STL follows this too.")
                            .changed()
                        {
                            session.bp.print_one = !all;
                        }
                    }
                    if session.slicing.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Making the G-code…");
                        });
                    } else {
                        if icons::big(ui, "Make G-code…").clicked() {
                            self.print_wanted = false;
                            make_gcode = true;
                        }
                        if icons::big(ui, "Make G-code and print…")
                            .on_hover_text("Slices the part and opens the printer's send dialog; nothing is sent before you confirm there")
                            .clicked()
                        {
                            self.print_wanted = true;
                            make_gcode = true;
                        }
                    }
                    super::help::guide(ui, format!("Sliced by {}. The file remembers this blueprint, so you can open it later and click Edit blueprint.", if self.settings.slice.own { "gcode-cad's own slicer" } else { "PrusaSlicer" }));
                } else {
                    ui.weak("Tick \"Use gcode-cad's own slicer\" above to make G-code here, or install PrusaSlicer.");
                }
                ui.add_space(8.0);
                if icons::big(ui, "Save as STL…")
                    .on_hover_text("A 3D model file for any slicer")
                    .clicked()
                {
                    save_stl = true;
                }
            }
        }
        }

        if session.multi.len() > 1 && selected_only {
            ui.add_space(10.0);
            ui.separator();
            ui.strong(format!("{} points selected", session.multi.len()));
            super::help::guide(ui, "Drag one of them to move them all.");
            ui.horizontal(|ui| {
                if icons::button(ui, "Delete these points")
                    .on_hover_text("Or press Delete")
                    .clicked()
                {
                    session.remove_selected_points();
                }
                if icons::button(ui, "Deselect")
                    .on_hover_text("Or press Esc")
                    .clicked()
                {
                    session.multi.clear();
                }
            });
        }

        if session.group.1.len() > 1 && selected_only {
            ui.add_space(10.0);
            ui.separator();
            ui.strong(format!("{} shapes selected", session.group.1.len()));
            super::help::guide(ui, "Drag one of them to move them all; the arrow keys move them 1 mm.");
            ui.label("Line them up");
            ui.horizontal_wrapped(|ui| {
                for (label, k, which, tip) in [
                    ("left", 0, 0, "Their left sides in one line"),
                    ("middle", 0, 1, "One above the other"),
                    ("right", 0, 2, "Their right sides in one line"),
                    ("bottom", 1, 0, "Their bottoms in one line"),
                    ("level", 1, 1, "Side by side at one height"),
                    ("top", 1, 2, "Their tops in one line"),
                ] {
                    if ui.button(label).on_hover_text(tip).clicked() {
                        session.align_group(k, which);
                    }
                }
            });
            if session.group.1.len() > 2 {
                ui.label("The same room between them");
                ui.horizontal(|ui| {
                    if ui.button("across").on_hover_text("The outermost two stay; the others are spread evenly between them, left to right").clicked() {
                        session.space_group(0);
                    }
                    if ui.button("up and down").on_hover_text("The outermost two stay; the others are spread evenly between them, bottom to top").clicked() {
                        session.space_group(1);
                    }
                });
            }
            let kept = session.is_kept();
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(kept, "Keep them together")
                    .on_hover_text("From now on a click on one of them selects them all, and they move as one (Ctrl+G). Click again to let them go (Ctrl+Shift+G). Alt-click picks just one of them.")
                    .clicked()
                {
                    session.keep_together(!kept);
                }
            });
            ui.label("Turn them, or make them bigger");
            let mut done = None;
            ui.horizontal(|ui| {
                if ui.button("⟲ 90°").on_hover_text("A quarter turn to the left, about the middle of the group").clicked() {
                    done = Some(session.turn_group(90.0, 1.0));
                }
                if ui.button("⟳ 90°").on_hover_text("A quarter turn to the right, about the middle of the group").clicked() {
                    done = Some(session.turn_group(-90.0, 1.0));
                }
                ui.add(egui::DragValue::new(&mut session.group_turn).speed(1.0).range(-360.0..=360.0).suffix("°"))
                    .on_hover_text("An angle to turn them by; to the left is more");
                ui.add(egui::DragValue::new(&mut session.group_times).speed(1.0).range(5.0..=2000.0).suffix(" %"))
                    .on_hover_text("How big they become: 100 % is as they are, 200 % twice as big, from the middle of the group");
                let wanted = session.group_turn != 0.0 || session.group_times != 100.0;
                if ui.add_enabled(wanted, egui::Button::new("apply")).clicked() {
                    done = Some(session.turn_group(session.group_turn, session.group_times / 100.0));
                    if done == Some(true) {
                        (session.group_turn, session.group_times) = (0.0, 100.0);
                    }
                }
            });
            if done == Some(false) {
                session.group_note = true;
            } else if done == Some(true) {
                session.group_note = false;
            }
            if session.group_note {
                ui.weak("That would not fit in the drawing.");
            }
            ui.horizontal(|ui| {
                if icons::button(ui, "Delete these shapes").on_hover_text("Or press Delete").clicked() {
                    session.delete_group();
                }
                if icons::button(ui, "Deselect").on_hover_text("Or press Esc").clicked() {
                    session.group.1.clear();
                }
            });
        }

        // Measurements, like dimensions in a CAD sketch.
        let things = session.picked();
        if selected_only {
            let positions: Vec<[f32; 2]> = things
                .iter()
                .filter_map(|t| thing_pos(&session.bp, *t))
                .collect();
            let number = |ui: &mut egui::Ui, label: &str, value: &mut f32| -> bool {
                ui.label(label);
                let changed = ui
                    .add(
                        egui::DragValue::new(value)
                            .speed(0.1)
                            .suffix(" mm")
                            .min_decimals(1)
                            .max_decimals(2),
                    )
                    .changed();
                ui.end_row();
                changed
            };
            match positions[..] {
                [a, b] => {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.strong("Distance between the two");
                    super::help::guide(ui, "Type a number; the second one you picked moves.");
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let d = (dx * dx + dy * dy).sqrt();
                    let mut delta = None;
                    egui::Grid::new("bp-distance")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            let mut straight = d;
                            if number(ui, "Straight", &mut straight) && d > 0.01 {
                                let k = straight.max(0.0) / d - 1.0;
                                delta = Some([dx * k, dy * k]);
                            }
                            let mut across = dx.abs();
                            if number(ui, "Across", &mut across) {
                                let sign = if dx < 0.0 { -1.0 } else { 1.0 };
                                delta = Some([sign * across.max(0.0) - dx, 0.0]);
                            }
                            let mut up = dy.abs();
                            if number(ui, "Up and down", &mut up) {
                                let sign = if dy < 0.0 { -1.0 } else { 1.0 };
                                delta = Some([0.0, sign * up.max(0.0) - dy]);
                            }
                        });
                    if let Some(delta) = delta {
                        move_thing(&mut session.bp, things[1], delta);
                    }
                    // Two shapes of one drawing can be made into one.
                    let pair = session.outline.zip(session.second).filter(|(a, b)| a.0 == b.0 && a.1 > 0 && b.1 > 0 && a.1 != b.1);
                    if pair.is_some() {
                        ui.add_space(6.0);
                        ui.strong("Make one shape of the two");
                        let mut how = None;
                        ui.horizontal_wrapped(|ui| {
                            use gc_blueprint::combine::How;
                            if ui.button("Join").on_hover_text("One outline around both").clicked() {
                                how = Some(How::Join);
                            }
                            if ui.button("Cut out").on_hover_text("The first shape you picked, without what the second covers. The second is gone.").clicked() {
                                how = Some(How::Cut);
                            }
                            if ui.button("Keep the overlap").on_hover_text("Only what is inside both").clicked() {
                                how = Some(How::Common);
                            }
                        });
                        // Or the second lined up with the first.
                        if let Some(((view, a), (_, b))) = pair {
                            let size = session.bp.view_size(view);
                            let loops = all_loops(&session.bp, view).loops;
                            if let (Some(first), Some(second)) = (loops.get(a), loops.get(b)) {
                                let span = |o: &[[f32; 2]], k: usize| {
                                    let (lo, hi) = o.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
                                    [lo * size[k], (lo + hi) / 2.0 * size[k], hi * size[k]]
                                };
                                ui.add_space(4.0);
                                ui.strong("Line the second up with the first");
                                let mut delta = None;
                                ui.horizontal_wrapped(|ui| {
                                    for (label, k, which, tip) in [
                                        ("left", 0, 0, "Their left sides in one line"),
                                        ("middle", 0, 1, "One above the other"),
                                        ("right", 0, 2, "Their right sides in one line"),
                                        ("bottom", 1, 0, "Their bottoms in one line"),
                                        ("level", 1, 1, "Side by side at one height"),
                                        ("top", 1, 2, "Their tops in one line"),
                                    ] {
                                        if ui.button(label).on_hover_text(tip).clicked() {
                                            let by = span(first, k)[which] - span(second, k)[which];
                                            delta = Some(if k == 0 { [by, 0.0] } else { [0.0, by] });
                                        }
                                    }
                                });
                                if let Some(delta) = delta {
                                    session.checkpoint();
                                    move_thing(&mut session.bp, things[1], delta);
                                }
                            }
                        }
                        if let Some(how) = how {
                            if !session.combine(how) {
                                ui.weak("Nothing would be left.");
                            }
                        }
                    }
                }
                [a] => {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.strong("Where it is");
                    let mut delta = None;
                    egui::Grid::new("bp-place")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            let mut x = a[0];
                            if number(ui, "From the left edge", &mut x) {
                                delta = Some([x - a[0], 0.0]);
                            }
                            let mut y = a[1];
                            if number(ui, "From the bottom edge", &mut y) {
                                delta = Some([0.0, y - a[1]]);
                            }
                        });
                    if let Some(delta) = delta {
                        move_thing(&mut session.bp, things[0], delta);
                    }
                    super::help::guide(ui, "Shift-click a second shape (or select two points) to set the distance between them.");
                }
                _ => {}
            }
        }

        // Tools for the outline that is selected in the drawing.
        let chosen = session
            .outline
            .filter(|(view, l)| all_loops(&session.bp, *view).loops.len() > *l);
        if let (Some((view, l)), true) = (chosen, selected_only) {
            let own = session.bp.shape(view).loops.len();
            let current = all_loops(&session.bp, view).loops[l].clone();
            let size = session.bp.view_size(view);
            let what = if l == 0 {
                "the outside".to_string()
            } else if l < own {
                "a hole".to_string()
            } else {
                format!("detail {}", l - own + 1)
            };
            ui.add_space(10.0);
            ui.separator();
            let round = tidy::as_circle(&current, size);
            match round {
                Some(_) => ui.strong(format!("Selected: {what} (a circle)")),
                None => ui.strong(format!("Selected: {what} ({} points)", current.len())),
            };
            if let Some((c, r)) = round {
                ui.horizontal(|ui| {
                    ui.label("Diameter");
                    let mut d = r * 2.0;
                    let widest = size[0].min(size[1]);
                    if ui
                        .add(
                            egui::DragValue::new(&mut d)
                                .speed(0.1)
                                .range(0.5..=widest)
                                .suffix(" mm"),
                        )
                        .changed()
                    {
                        if let Some(points) = loop_mut(&mut session.bp, view, l) {
                            *points = tidy::circle_at(c, d / 2.0, size);
                        }
                    }
                });
            }
            let mut replacement = None;
            let mut delete = false;
            let mut copy = false;
            let mut centre = None;
            ui.horizontal_wrapped(|ui| {
                if icons::button(ui, "Smoother").clicked() {
                    replacement = Some(tidy::smooth(&current));
                }
                if icons::button(ui, "Fewer points").clicked() {
                    replacement = Some(tidy::fewer_points(&current));
                }
                if l > 0 {
                    if icons::named(ui, "align-h", "Put it in the middle, left to right").clicked() {
                        centre = Some(true);
                    }
                    if icons::named(ui, "align-v", "Put it in the middle, top to bottom").clicked() {
                        centre = Some(false);
                    }
                }
                if icons::named(ui, "rotate-left", "Turn a quarter to the left").clicked() {
                    replacement = tidy::quarter_turn(&current, 1, size);
                }
                if icons::named(ui, "rotate-right", "Turn a quarter to the right").clicked() {
                    replacement = tidy::quarter_turn(&current, -1, size);
                }
                if l > 0 && icons::button(ui, "Delete").clicked() {
                    delete = true;
                }
                if icons::button(ui, "Make a copy")
                    .on_hover_text("Ctrl+D. Or Ctrl+C here and Ctrl+V in any drawing.")
                    .clicked()
                {
                    copy = true;
                }
            });
            if copy && session.copy_outline() {
                session.paste_outline();
            }
            if let Some(across) = centre {
                session.centre_outline(across);
            }
            // Its size, and any plain shape in its place.
            let (lo, hi) = tidy::box_mm(&current, size);
            let (mut w, mut h) = (hi[0] - lo[0], hi[1] - lo[1]);
            if round.is_none() {
            ui.horizontal(|ui| {
                let field = |ui: &mut egui::Ui, value: &mut f32, most: f32, tip: &str| {
                    ui.add(
                        egui::DragValue::new(value)
                            .speed(0.1)
                            .range(0.2..=most)
                            .suffix(" mm")
                            .max_decimals(2),
                    )
                    .on_hover_text(tip)
                    .changed()
                };
                let wide = field(ui, &mut w, size[0], "How wide it is");
                ui.label("×");
                let high = field(ui, &mut h, size[1], "How high it is");
                if wide || high {
                    replacement = Some(tidy::resized(&current, w, h, size));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Turn it");
                let mut turn = 0.0f32;
                if ui
                    .add(egui::DragValue::new(&mut turn).speed(1.0).suffix("°"))
                    .on_hover_text("Drag to turn the shape, or type an angle to turn it that much")
                    .changed()
                {
                    replacement = Some(tidy::turned(&current, turn, size));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Round corners");
                let mut r = gc_blueprint::corners::roundest(&current, size);
                if ui
                    .add(
                        egui::DragValue::new(&mut r)
                            .speed(0.1)
                            .range(0.0..=w.min(h) / 2.0)
                            .suffix(" mm")
                            .max_decimals(1),
                    )
                    .on_hover_text("How round its corners are; 0 is sharp. On the drawing you can also drag the small ring inside a corner (Alt: only that corner).")
                    .changed()
                {
                    replacement = Some(gc_blueprint::corners::rounded(&current, r, size));
                }
            });
            }
            ui.horizontal(|ui| {
                ui.label("Grow it");
                ui.add(egui::DragValue::new(&mut session.grow_by).speed(0.1).range(-200.0..=200.0).suffix(" mm").max_decimals(2))
                    .on_hover_text("How much wider it gets all round; less than 0 makes it narrower. Its outer corners are rounded by as much. Good for a lid that must fit around something, or a hole with some play.");
                if ui.add_enabled(session.grow_by != 0.0, egui::Button::new("apply")).clicked() {
                    let mm: Vec<[f32; 2]> = current.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
                    if let Some((centre, radius)) = tidy::as_circle(&current, size) {
                        // (A circle stays a true circle.)
                        if radius + session.grow_by > 0.05 {
                            replacement = Some(tidy::circle_at(centre, radius + session.grow_by, size));
                        }
                    } else if let Some(piece) = gc_blueprint::combine::grown(&mm, session.grow_by).into_iter().next() {
                        let mut new: Vec<[f32; 2]> =
                            piece.iter().map(|p| [(p[0] / size[0]).clamp(0.0, 1.0), (p[1] / size[1]).clamp(0.0, 1.0)]).collect();
                        if (signed_area(&new) > 0.0) != (signed_area(&current) > 0.0) {
                            new.reverse();
                        }
                        replacement = Some(new);
                    }
                }
            });
            ui.weak("Make it a plain shape:");
            if let Some(kind) = palette(ui, "Make it a") {
                replacement = Some(tidy::basic(kind, lo, hi, size));
            }
            if let Some(new) = replacement {
                if let Some(points) = loop_mut(&mut session.bp, view, l) {
                    *points = new;
                }
                session.selected = None;
            }
            if delete {
                if l >= own {
                    remove_detail(&mut session.bp, view, l);
                } else {
                    session.bp.remove_hole(view, l);
                }
                session.selected = None;
                session.outline = None;
            }
        }

        if session.bp != before {
            // A change made with a button or a number box.
            session.bp.sanitize();
            keep_circles(&before, &mut session.bp);
            if session.undo.last() != Some(&before)
                && session.drag.is_none()
                && session.drag_whole.is_none()
                && session.drag_multi.is_none()
            {
                session.undo.push(before);
                session.redo.clear();
            }
        }
        if let Some(e) = session.pending_error.take() {
            error = Some(e);
        }
        let name = session.name.clone();
        self.blueprint = Some(session);
        if refit {
            self.pending_fit = true;
        }
        if let Some(e) = error {
            self.error = Some(e);
        }
        if let Some(view) = pick_photo {
            self.dialog_purpose = DialogPurpose::Photo(view);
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

    /// The work area: one large drawing on the left, the solid on the right.
    pub(super) fn blueprint_workspace(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        self.poll_slicing(ui.ctx());
        let full = ui.available_rect_before_wrap();
        let split = full.left() + (full.width() * 0.55).round();
        let tabs = egui::Rect::from_min_max(full.min, egui::pos2(split - 1.0, full.top() + 34.0));
        // A strip of tools beside the drawing, like in a drawing program.
        let strip = egui::Rect::from_min_max(
            egui::pos2(full.left(), tabs.bottom()),
            egui::pos2(full.left() + 38.0, full.bottom()),
        );
        let drawing = egui::Rect::from_min_max(
            egui::pos2(strip.right(), tabs.bottom()),
            egui::pos2(split - 1.0, full.bottom()),
        );
        if let Some(session) = &mut self.blueprint {
            ui.painter()
                .rect_filled(strip, 0.0, ui.visuals().extreme_bg_color);
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(strip.shrink2(egui::vec2(5.0, 6.0))),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let _turned = session.bp.build == Build::Turned;
                    // The three windows: photo, shape, size and print.
                    for (i, name) in STEPS.iter().enumerate() {
                        let icon = ["photo", "step-shape", "step-size"][i];
                        let open = session.panel_open && session.step == i;
                        if icons::selectable_named(ui, open, icon, name).clicked() {
                            session.panel_open = !open;
                            session.step = i;
                        }
                    }
                    ui.separator();
                    icons::selectable_named(ui, !session.add_bumps, "through-hole", "The shapes below make holes")
                        .clicked()
                        .then(|| session.add_bumps = false);
                    icons::selectable_named(ui, session.add_bumps, "bump", "The shapes below make bumps (details); a bump can be turned into a pocket")
                        .clicked()
                        .then(|| session.add_bumps = true);
                    if icons::selectable_named(
                        ui,
                        session.tool == Tool::Pointer,
                        "pointer",
                        "Pointer (V): select, move and reshape what is there",
                    )
                    .clicked()
                    {
                        session.tool = Tool::Pointer;
                    }
                    // One icon for all the shapes: it shows the last one
                    // used, and pressing it lists them all beside it.
                    let last = session.last_shape;
                    let shapes = ui
                        .add_enabled_ui(true, |ui| {
                            icons::selectable_named(
                                ui,
                                matches!(session.tool, Tool::Shape(_)),
                                icons::for_label(last.label()).unwrap_or("box"),
                                "Shapes: press to choose one, then drag on the drawing to draw it or click to place one. Shift keeps it even, Alt draws from the middle. It lands on half millimetres; Ctrl: exactly where the mouse is.",
                            )
                        })
                        .inner;
                    if shapes.clicked() {
                        session.tool = Tool::Shape(last);
                    }
                    // A small corner mark: there is more behind this icon.
                    let corner = shapes.rect.right_bottom() - egui::vec2(2.0, 2.0);
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![corner, corner - egui::vec2(5.0, 0.0), corner - egui::vec2(0.0, 5.0)],
                        ui.visuals().text_color(),
                        egui::Stroke::NONE,
                    ));
                    if std::mem::take(&mut session.open_shapes) {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shapes));
                        session.tool = Tool::Shape(last);
                    }
                    egui::Popup::menu(&shapes)
                        .align(egui::RectAlign::RIGHT_START)
                        .show(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for kind in gc_blueprint::tidy::Basic::ALL {
                                    let icon = icons::for_label(kind.label()).unwrap_or("box");
                                    let on = session.tool == Tool::Shape(kind);
                                    if icons::selectable_named(ui, on, icon, kind.label()).clicked() {
                                        session.tool = Tool::Shape(kind);
                                        session.last_shape = kind;
                                        ui.close();
                                    }
                                }
                            });
                        });
                    if icons::selectable_named(
                        ui,
                        session.tool == Tool::Measure,
                        "measure",
                        "Measure (M): click a point or shape, click a second one, then type the distance between them. The second one moves.",
                    )
                    .clicked()
                    {
                        session.tool = Tool::Measure;
                        session.measure.clear();
                    }
                    if icons::selectable_named(
                        ui,
                        session.tool == Tool::Pen,
                        "free-outline",
                        "Pen (P): click corner after corner to draw any outline; press and drag instead to make a curve there. Click the first corner again, or double-click, to close it; Enter leaves it open, as a bar along the line. Backspace takes the last corner back.",
                    )
                    .clicked()
                    {
                        session.tool = Tool::Pen;
                        session.pen.1.clear();
                    }
                    if icons::selectable_named(
                        ui,
                        session.tool == Tool::Text,
                        "text",
                        "Lettering (T): click in the drawing where the text should begin, type it and set how high the letters are. It becomes one shape, raised or sunk, that you can move, turn and resize.",
                    )
                    .clicked()
                    {
                        session.tool = Tool::Text;
                    }
                    ui.separator();
                    let chosen = session.outline.is_some_and(|o| o.0 == session.shown);
                    let movable = session.outline.is_some_and(|o| o.0 == session.shown && o.1 > 0);
                    ui.add_enabled_ui(movable, |ui| {
                        if icons::named(ui, "align-h", "Put it in the middle, left to right").clicked() {
                            session.centre_outline(true);
                        }
                        if icons::named(ui, "align-v", "Put it in the middle, top to bottom").clicked() {
                            session.centre_outline(false);
                        }
                    });
                    ui.add_enabled_ui(chosen, |ui| {
                        if icons::named(ui, "rotate-left", "Turn a quarter to the left").clicked() {
                            session.turn_outline(1);
                        }
                        if icons::named(ui, "rotate-right", "Turn a quarter to the right").clicked() {
                            session.turn_outline(-1);
                        }
                        if icons::named(ui, "copy", "Make a copy (Ctrl+D)").clicked()
                            && session.copy_outline()
                        {
                            session.paste_outline();
                        }
                    });
                    // Copies in rows, copies in a ring, a mirrored copy.
                    let rows = ui
                        .add_enabled_ui(movable, |ui| {
                            icons::named(ui, "pattern-row", "Copies in rows: the selected shape repeated across and up, a set distance apart")
                        })
                        .inner;
                    egui::Popup::menu(&rows)
                        .align(egui::RectAlign::RIGHT_START)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            let (mut across, mut dx, mut up, mut dy, ring) = session.copies;
                            egui::Grid::new("bp-copies").num_columns(4).show(ui, |ui| {
                                ui.label("Across");
                                ui.add(egui::DragValue::new(&mut across).range(1..=50));
                                ui.label("every");
                                ui.add(egui::DragValue::new(&mut dx).speed(0.1).suffix(" mm").max_decimals(1));
                                ui.end_row();
                                ui.label("Rows");
                                ui.add(egui::DragValue::new(&mut up).range(1..=50));
                                ui.label("every");
                                ui.add(egui::DragValue::new(&mut dy).speed(0.1).suffix(" mm").max_decimals(1));
                                ui.end_row();
                            });
                            session.copies = (across, dx, up, dy, ring);
                            if ui.button(format!("Make {} copies", across * up - 1)).clicked() {
                                let made = session.copies_grid(across, up, [dx, dy]);
                                if made < across * up - 1 {
                                    session.pending_error = Some(format!(
                                        "{} of the copies fell outside the drawing and were left out",
                                        across * up - 1 - made
                                    ));
                                }
                                ui.close();
                            }
                        });
                    let ring = ui
                        .add_enabled_ui(movable, |ui| {
                            icons::named(ui, "pattern-ring", "Copies in a ring around the middle of the drawing")
                        })
                        .inner;
                    egui::Popup::menu(&ring)
                        .align(egui::RectAlign::RIGHT_START)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("In all");
                                ui.add(egui::DragValue::new(&mut session.copies.4).range(2..=72));
                                if ui.button("Make the ring").clicked() {
                                    let size = session.bp.view_size(session.shown);
                                    let count = session.copies.4;
                                    session.copies_ring(count, [size[0] / 2.0, size[1] / 2.0]);
                                    ui.close();
                                }
                            });
                        });
                    let mirror = ui
                        .add_enabled_ui(movable, |ui| {
                            icons::named(ui, "mirror", "Mirrored copy on the other half of the drawing")
                        })
                        .inner;
                    egui::Popup::menu(&mirror)
                        .align(egui::RectAlign::RIGHT_START)
                        .show(|ui| {
                            ui.horizontal(|ui| {
                                if icons::named(ui, "align-h", "To the other side, left to right").clicked() {
                                    session.mirror_copy(true);
                                    ui.close();
                                }
                                if icons::named(ui, "align-v", "To the other side, top to bottom").clicked() {
                                    session.mirror_copy(false);
                                    ui.close();
                                }
                                if icons::named(ui, "symmetric", "To all four corners").clicked() {
                                    session.mirror_four();
                                    ui.close();
                                }
                            });
                        });
                    // Extrude: the selected hole becomes a shape that sticks
                    // out. Hole depth: it goes only so deep, from one face
                    // or from both. A small box beside the icon sets how far.
                    for sunk in [false, true] {
                        let now = session.extrusion();
                        let on = now.is_some_and(|h| (h < 0.0) == sunk && h != 0.0);
                        let (icon, tip) = if sunk {
                            ("pocket", "Hole depth: the selected hole goes only part-way into the part. Type how deep, and choose the face. Tick stands to leave a post standing in a deeper pocket instead.")
                        } else {
                            ("extrude", "Extrude: the selected hole sticks out of the part instead. Type how far, and choose one face or both.")
                        };
                        let button = ui
                            .add_enabled_ui(movable, |ui| {
                                icons::selectable_named(ui, on, icon, tip)
                            })
                            .inner;
                        if button.clicked() && !on {
                            session.checkpoint();
                            let first = match now {
                                Some(h) if h != 0.0 => -h,
                                _ if sunk => -DETAIL_RAISE,
                                _ => DETAIL_RAISE,
                            };
                            if let Err(e) = session.extrude_selected(first) {
                                session.pending_error = Some(e);
                            }
                        }
                        egui::Popup::menu(&button)
                            .align(egui::RectAlign::RIGHT_START)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| session.depth_box(ui, sunk));
                    }
                    ui.add_enabled_ui(movable, |ui| {
                        if icons::named(ui, "delete", "Delete it").clicked() {
                            session.checkpoint();
                            session.delete_outline();
                        }
                    });
                },
            );
        }

        let solid = egui::Rect::from_min_max(egui::pos2(split + 1.0, full.top()), full.max);
        // The windows over the drawing.
        let ctx = ui.ctx().clone();
        let (panel, step, picked) = self.blueprint.as_ref().map_or((false, 0, false), |s| {
            (
                s.panel_open,
                s.step,
                s.outline.is_some() || s.selected.is_some() || s.multi.len() > 1 || s.group.1.len() > 1,
            )
        });
        if let Some(session) = &mut self.blueprint {
            if !(panel && step == 0) {
                // The brush belongs to the photo window; otherwise the mouse edits points.
                session.brush = BrushMode::Off;
            }
        }
        if panel {
            let mut open = true;
            egui::Window::new(STEPS[step])
                .id(egui::Id::unique("blueprint-step"))
                .open(&mut open)
                .default_pos(drawing.left_top() + egui::vec2(8.0, 30.0))
                .default_width(330.0)
                // (Never wider than its rows need, whatever it was before.)
                .max_width(440.0)
                .resizable(false)
                .show(&ctx, |ui| self.blueprint_panel(ui, Panel::Step));
            if !open {
                if let Some(session) = &mut self.blueprint {
                    session.panel_open = false;
                }
            }
        }
        if picked && !self.blueprint.as_ref().is_some_and(|s| s.print_tab) {
            egui::Window::new("Selected")
                .id(egui::Id::unique("blueprint-selected"))
                .default_pos(drawing.right_top() + egui::vec2(-330.0, 30.0))
                .default_width(300.0)
                .resizable(false)
                .show(&ctx, |ui| self.blueprint_panel(ui, Panel::Selected));
        }

        // Which drawing is shown.
        if let Some(session) = &mut self.blueprint {
            let _turned = session.bp.build == Build::Turned;

            ui.painter()
                .rect_filled(tabs, 0.0, ui.visuals().extreme_bg_color);
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(tabs.shrink2(egui::vec2(10.0, 5.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        for view in View::ALL {
                            let main = session
                                .photo
                                .as_ref()
                                .map(|p| p.view)
                                .unwrap_or(session.bp.detail_view)
                                == view;
                            let label = if main {
                                format!("{} drawing (the photo)", view.label())
                            } else {
                                format!("{} drawing", view.label())
                            };
                            let icon = match view {
                                View::Front => "view-front",
                                View::Side => "view-side",
                                View::Top => "view-top",
                            };
                            if icons::selectable_named(
                                ui,
                                session.shown == view && !session.print_tab,
                                icon,
                                &label,
                            )
                            .clicked()
                            {
                                session.print_tab = false;
                                session.shown = view;
                                session.selected = None;
                                session.multi.clear();
                                session.outline = None;
                            }
                        }
                        ui.separator();
                        if icons::selectable_named(ui, session.print_tab, "profile", "Print settings")
                            .on_hover_text("Infill, layer height, temperatures, supports and the printer")
                            .clicked()
                        {
                            session.print_tab = !session.print_tab;
                        }
                        // The objects of the project: the one being drawn,
                        // and the others to go to.
                        ui.separator();
                        session.settle_object();
                        let own = session.bp.own_name();
                        let (mut go, mut gone, mut add) = (None, None, None);
                        for name in session.bp.objects_in_order() {
                            if name == own {
                                // (Its name being typed: in the tab itself.)
                                if let Some(typing) = &mut session.object_name {
                                    let typed = ui.add(egui::TextEdit::singleline(typing).desired_width(110.0));
                                    if std::mem::take(&mut session.object_name_fresh) {
                                        typed.request_focus();
                                    } else if typed.lost_focus() {
                                        let new = session.object_name.take().unwrap_or_default();
                                        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && new.trim() != own {
                                            session.checkpoint();
                                            if session.bp.rename_object(&own, &new) {
                                                session.photo_owner = session.bp.own_name();
                                            }
                                        }
                                    }
                                    continue;
                                }
                                let tab = ui.selectable_label(true, &own).on_hover_text(
                                    "The object you are drawing. Double-click to give it a name; right-click for a copy. The other objects are shown in orange: drag one in the 3D view to move it (with Shift: up and down).",
                                );
                                if tab.double_clicked() {
                                    (session.object_name, session.object_name_fresh) = (Some(own.clone()), true);
                                }
                                tab.context_menu(|ui| {
                                    if ui.button("Give it a name").clicked() {
                                        (session.object_name, session.object_name_fresh) = (Some(own.clone()), true);
                                        ui.close();
                                    }
                                    if ui.button("A copy of it as a new object").clicked() {
                                        add = Some(true);
                                        ui.close();
                                    }
                                });
                                continue;
                            }
                            let tab = ui.selectable_label(false, &name).on_hover_text("Go and draw this object. Right-click to take it out of the project.");
                            if tab.clicked() {
                                go = Some(name.clone());
                            }
                            tab.context_menu(|ui| {
                                if ui.button("Take it out of the project").clicked() {
                                    gone = Some(name.clone());
                                    ui.close();
                                }
                            });
                        }
                        if ui.button("+").on_hover_text("A new object in this project, with its own drawings. All objects are shown together, so you can see whether they fit.").clicked() {
                            add = Some(false);
                        }
                        if !session.bp.with.is_empty() {
                            let mut all = !session.hide_others;
                            if ui.toggle_value(&mut all, "show all").on_hover_text("Show the other objects with the one you are drawing, or only that one").changed() {
                                session.hide_others = !all;
                                session.built = None;
                                session.refit_wanted = true;
                            }
                        }
                        if session.bp.objects.len() > 0 && ui.small_button("places…").on_hover_text("Opens \"Fits with\": where every other object is, turned or upside down, and whether it runs into this one.").clicked() {
                            session.fit_open = true;
                        }
                        if let Some(name) = go {
                            session.switch_object(&name);
                            session.refit_wanted = true;
                        }
                        if let Some(name) = gone {
                            session.checkpoint();
                            session.bp.remove_object(&name);
                            session.photos.retain(|p| p.0 != name);
                        }
                        if let Some(like) = add {
                            session.new_object(like);
                            session.refit_wanted = true;
                        }
                    });
                },
            );
        }
        let shown = self
            .blueprint
            .as_ref()
            .map(|s| s.shown)
            .unwrap_or(View::Front);
        if self.blueprint.as_ref().is_some_and(|s| s.print_tab) {
            // The print settings take the place of the drawing.
            ui.painter()
                .rect_filled(drawing, 0.0, ui.visuals().extreme_bg_color);
            let mut page = drawing.shrink2(egui::vec2(24.0, 16.0));
            page.set_width(page.width().min(420.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Print settings");
                    ui.add_space(6.0);
                    self.blueprint_panel(ui, Panel::Print);
                    ui.add_space(12.0);
                    ui.separator();
                    ui.strong("Printer");
                    let address = self.printer.address.trim();
                    ui.weak(if address.is_empty() {
                        "No printer chosen yet.".to_string()
                    } else {
                        format!("At {address}")
                    });
                    if icons::with_text(ui, "Printer")
                        .on_hover_text("Find the printer, see what it is doing, send this part to it")
                        .clicked()
                    {
                        self.printer.open = true;
                    }
                });
            });
        } else {
            self.drawing(ui, drawing, shown);
        }
        self.refresh_mesh();
        self.refresh_blueprint_bed();
        ui.scope_builder(egui::UiBuilder::new().max_rect(solid), |ui| {
            self.viewport(ui, frame)
        });
        let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        ui.painter().vline(split, full.y_range(), stroke);
    }

    /// One editable drawing.
    fn drawing(&mut self, ui: &mut egui::Ui, rect: egui::Rect, view: View) {
        let Some(session) = &mut self.blueprint else {
            return;
        };
        let visuals = ui.visuals().clone();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
        let unused = false;
        if session.bp.build == Build::Turned && view != View::Front {
            painter.text(
                rect.left_top() + egui::vec2(10.0, 26.0),
                egui::Align2::LEFT_TOP,
                "A round part: its shape comes from the front drawing. Holes, bumps and pockets drawn here count.",
                egui::FontId::proportional(12.0),
                visuals.weak_text_color(),
            );
        }
        let title = match view {
            View::Front => "Seen from the front: width × height",
            View::Side => "Seen from the side: depth × height",
            View::Top => "Seen from above: width × depth",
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
            (rect.width() - 200.0).max(20.0),
            (rect.height() - 110.0).max(20.0),
        );
        let fitted = (room.x / size[0]).min(room.y / size[1]);
        // The wheel zooms in on the place under the mouse; the middle
        // button (or the space bar held) drags the paper; Ctrl+0 fits it.
        let home = rect.center() + egui::vec2(38.0, 0.0);
        // (While the paper is being dragged, nothing on it is touched.)
        let mut panning = false;
        if ui.rect_contains_pointer(rect) {
            let (wheel, pinch, at, moved, middle, space, fit) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                    i.pointer.delta(),
                    i.pointer.middle_down(),
                    i.key_down(egui::Key::Space) && i.pointer.primary_down(),
                    false,
                )
            });
            let fit = fit || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0));
            let factor = pinch * (wheel * 0.004).exp();
            if (factor - 1.0).abs() > 1e-4 {
                let new = (session.zoom * factor).clamp(1.0, 40.0);
                if let Some(at) = at {
                    let middle = home + session.pan;
                    session.pan = at - (at - middle) * (new / session.zoom) - home;
                }
                session.zoom = new;
            }
            if middle || space {
                session.pan += moved;
                panning = true;
            }
            if fit || session.zoom <= 1.0 {
                (session.zoom, session.pan) = (1.0, egui::Vec2::ZERO);
            }
        }
        let scale = fitted * session.zoom;
        // (Some of the paper always stays in sight.)
        let reach = (egui::vec2(size[0], size[1]) * scale + rect.size()) / 2.0 - egui::vec2(60.0, 60.0);
        session.pan = session.pan.clamp(-reach, reach);
        let paper = egui::Rect::from_center_size(home + session.pan, egui::vec2(size[0], size[1]) * scale);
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

        let brushing = session.brush != BrushMode::Off
            && session.photo.as_ref().is_some_and(|p| p.view == view);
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
            if brushing {
                // The whole photo, so things outside the outline can be added.
                let (bw, bh) = ((b[2] - b[0]).max(1e-4), (b[3] - b[1]).max(1e-4));
                let whole = egui::Rect::from_min_max(
                    egui::pos2(
                        paper.left() - b[0] / bw * paper.width(),
                        paper.top() - b[1] / bh * paper.height(),
                    ),
                    egui::pos2(
                        paper.left() + (1.0 - b[0]) / bw * paper.width(),
                        paper.top() + (1.0 - b[1]) / bh * paper.height(),
                    ),
                );
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(
                    texture.id(),
                    whole,
                    uv,
                    egui::Color32::from_white_alpha(215),
                );
            } else {
                let uv = egui::Rect::from_min_max(egui::pos2(b[0], b[1]), egui::pos2(b[2], b[3]));
                painter.image(
                    texture.id(),
                    paper,
                    uv,
                    egui::Color32::from_white_alpha(110),
                );
            }
        }
        let grid = visuals.weak_text_color().gamma_multiply(0.25);
        let step = if scale > 14.0 {
            // (Zoomed in: a line for every millimetre.)
            1.0
        } else if size[0].max(size[1]) > 200.0 && scale < 3.0 {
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
            rect.right_top() + egui::vec2(-10.0, 8.0),
            egui::Align2::RIGHT_TOP,
            if session.zoom > 1.0 {
                format!("grid {step:.0} mm · zoom ×{:.1} (Ctrl+0 fits)", session.zoom)
            } else {
                format!("grid {step:.0} mm")
            },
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

        // The two sizes of this drawing, to type or drag right where they
        // are shown. They sit on top of the drawing's own mouse area.
        let (across, upward) = match view {
            View::Front => ("Width of the part", "Height of the part"),
            View::Side => ("Depth of the part, front to back", "Height of the part"),
            View::Top => ("Width of the part", "Depth of the part, front to back"),
        };
        let mut new_size = size;
        let mut grabbed = false;
        for (k, at, tip) in [
            (
                0,
                egui::Rect::from_center_size(
                    paper.center_bottom() + egui::vec2(0.0, 20.0),
                    egui::vec2(90.0, 22.0),
                ),
                across,
            ),
            (
                1,
                egui::Rect::from_center_size(
                    paper.left_center() - egui::vec2(54.0, 0.0),
                    egui::vec2(90.0, 22.0),
                ),
                upward,
            ),
        ] {
            // (While a drawing tool is in hand the sizes are only shown:
            // a shape begun beside the part must not stretch the part.)
            if session.tool != Tool::Pointer {
                ui.put(at, egui::Label::new(format!("{:.1} mm", new_size[k])).selectable(false).sense(egui::Sense::hover()))
                    .on_hover_text("Pick the pointer (V) to change this size.");
                continue;
            }
            let field = ui.put(
                at,
                egui::DragValue::new(&mut new_size[k])
                    .speed(0.5)
                    .range(1.0..=1000.0)
                    .suffix(" mm")
                    .max_decimals(1),
            );
            grabbed |= field.drag_started() || field.gained_focus();
            field.on_hover_text(format!("{tip}. Drag sideways or click to type."));
        }
        if grabbed {
            session.checkpoint();
        }
        if new_size != size {
            let before = session.bp.clone();
            let bp = &mut session.bp;
            match view {
                View::Front => (bp.width, bp.height) = (new_size[0], new_size[1]),
                View::Side => (bp.depth, bp.height) = (new_size[0], new_size[1]),
                View::Top => (bp.width, bp.depth) = (new_size[0], new_size[1]),
            }
            bp.sanitize();
            keep_circles(&before, bp);
            self.pending_fit = true;
        }
        if brushing {
            let code = match (session.brush, session.brush_detail) {
                (BrushMode::Draw, false) => 1,
                (BrushMode::Erase, false) => 2,
                (BrushMode::Draw, true) => 3,
                _ => 4,
            };
            let size_px = session.brush_size;
            let mut finished = false;
            if let Some(photo) = &mut session.photo {
                let b = photo.bounds;
                let (bw, bh) = ((b[2] - b[0]).max(1e-4), (b[3] - b[1]).max(1e-4));
                let to_uv = |p: egui::Pos2| {
                    [
                        (b[0] + (p.x - paper.left()) / paper.width() * bw).clamp(0.0, 1.0),
                        (b[1] + (p.y - paper.top()) / paper.height() * bh).clamp(0.0, 1.0),
                    ]
                };
                let from_uv = |u: [f32; 2]| {
                    egui::pos2(
                        paper.left() + (u[0] - b[0]) / bw * paper.width(),
                        paper.top() + (u[1] - b[1]) / bh * paper.height(),
                    )
                };
                if let Some(at) = response.interact_pointer_pos() {
                    if response.drag_started() || response.clicked() {
                        photo.strokes.push(BrushStroke {
                            code,
                            radius: size_px / paper.width() * bw,
                            points: vec![to_uv(at)],
                        });
                    } else if response.dragged() {
                        if let Some(stroke) = photo.strokes.last_mut() {
                            stroke.points.push(to_uv(at));
                        }
                    }
                }
                finished = response.drag_stopped() || response.clicked();
                for stroke in &photo.strokes {
                    let color = match stroke.code {
                        1 => egui::Color32::from_rgba_unmultiplied(60, 140, 255, 110),
                        3 => egui::Color32::from_rgba_unmultiplied(70, 220, 110, 120),
                        _ => egui::Color32::from_rgba_unmultiplied(255, 70, 70, 110),
                    };
                    let width = stroke.radius / bw * paper.width() * 2.0;
                    let points: Vec<egui::Pos2> =
                        stroke.points.iter().map(|u| from_uv(*u)).collect();
                    if let [only] = points[..] {
                        painter.circle_filled(only, width / 2.0, color);
                    } else {
                        painter.add(egui::Shape::line(points, egui::Stroke::new(width, color)));
                    }
                }
                if let Some(at) = response.hover_pos() {
                    painter.circle_stroke(
                        at,
                        size_px,
                        egui::Stroke::new(1.5, egui::Color32::WHITE),
                    );
                    painter.circle_stroke(
                        at,
                        size_px + 1.5,
                        egui::Stroke::new(1.0, egui::Color32::BLACK),
                    );
                    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                }
            }
            if finished {
                // Trace the photo again with the new stroke.
                session.checkpoint();
                let backup = session.bp.clone();
                if let Err(e) = retrace(session, false) {
                    if let Some(photo) = &mut session.photo {
                        photo.strokes.pop();
                    }
                    session.bp = backup;
                    session.pending_error = Some(e);
                }
            }
        }
        // A shape tool in the hand: the mouse draws that shape.
        // A place put on round numbers: half millimetres, or tenths when
        // zoomed in far (Ctrl: left exactly where it is).
        let grid_step = if ui.input(|i| i.modifiers.command) {
            0.0
        } else if scale > 14.0 {
            0.1
        } else {
            0.5
        };
        let rounded = |p: [f32; 2]| {
            if grid_step > 0.0 {
                [
                    ((p[0] * size[0] / grid_step).round() * grid_step / size[0]).clamp(0.0, 1.0),
                    ((p[1] * size[1] / grid_step).round() * grid_step / size[1]).clamp(0.0, 1.0),
                ]
            } else {
                p
            }
        };
        let placing = match session.tool {
            Tool::Shape(kind) if !brushing => Some(kind),
            _ => None,
        };
        if let Some(kind) = placing {
            let (even, from_middle) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
            // What is drawn lands on round numbers: half millimetres, or
            // tenths when zoomed in far (Ctrl: exactly where the mouse is).
            let step = if ui.input(|i| i.modifiers.command) {
                0.0
            } else if scale > 14.0 {
                0.1
            } else {
                0.5
            };
            let from_screen = |at: egui::Pos2| {
                let p = from_screen(at);
                if step > 0.0 {
                    [(p[0] * size[0] / step).round() * step / size[0], (p[1] * size[1] / step).round() * step / size[1]]
                } else {
                    p
                }
            };
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            // (Drawing begins: the list of shapes gets out of the way.)
            if response.drag_started() || response.clicked() {
                egui::Popup::close_all(ui.ctx());
            }
            if response.drag_started() {
                let start = ui.input(|i| i.pointer.press_origin()).or(pointer);
                if let Some(start) = start.map(from_screen) {
                    session.checkpoint();
                    let (lo, hi) = Session::drawn_box(size, start, start, even, from_middle);
                    let index =
                        session.add_outline(view, gc_blueprint::tidy::basic(kind, lo, hi, size));
                    session.drawing_new = Some((view, index, start));
                }
            }
            if let (Some((v, index, start)), Some(at)) =
                (session.drawing_new, response.interact_pointer_pos())
            {
                if v == view && response.dragged() {
                    let (lo, hi) =
                        Session::drawn_box(size, start, from_screen(at), even, from_middle);
                    if let Some(points) = loop_mut(&mut session.bp, view, index) {
                        *points = gc_blueprint::tidy::basic(kind, lo, hi, size);
                    }
                }
            }
            // A click, or a drag too small to be meant: one of the usual
            // size, with its middle where the mouse is.
            let first = kind.first_size(size);
            let usual = |at: [f32; 2]| {
                let c = [at[0] * size[0], at[1] * size[1]];
                gc_blueprint::tidy::basic(
                    kind,
                    [c[0] - first[0] / 2.0, c[1] - first[1] / 2.0],
                    [c[0] + first[0] / 2.0, c[1] + first[1] / 2.0],
                    size,
                )
            };
            if response.drag_stopped() {
                if let Some((v, index, start)) = session.drawing_new.take() {
                    let made = loop_mut(&mut session.bp, v, index).map(|p| span(p));
                    if made.is_some_and(|area| area * size[0] * size[1] < 1.0) {
                        if let Some(points) = loop_mut(&mut session.bp, v, index) {
                            *points = usual(start);
                        }
                    }
                }
            } else if response.clicked() {
                if let Some(at) = response.interact_pointer_pos() {
                    session.checkpoint();
                    session.add_outline(view, usual(from_screen(at)));
                }
            }
        }
        // The pen: every click is a corner of a new outline; a drag makes
        // it a curve through that place, pulled the way the mouse goes.
        let penning = session.tool == Tool::Pen && !brushing;
        if !penning || session.pen.0 != view {
            session.pen = (view, Vec::new());
        }
        if penning {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                session.pen.1.pop();
            }
            let first = session.pen.1.first().map(|n| to_screen(n.0));
            let enough = session.pen.1.len() >= 3;
            let mut finish = false;
            if session.pen.1.is_empty() && (response.drag_started() || response.clicked()) {
                // (Begun in the drawing, not on a face of the part.)
                session.pen_face = None;
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                    session.pen.1.push((rounded(from_screen(at).map(|c| c.clamp(0.0, 1.0))), [0.0; 2]));
                }
            } else if response.dragged_by(egui::PointerButton::Primary) {
                if let (Some(at), Some(node)) = (response.interact_pointer_pos(), session.pen.1.last_mut()) {
                    let to = from_screen(at);
                    node.1 = [to[0] - node.0[0], to[1] - node.0[1]];
                }
            } else if response.clicked() {
                if let Some(at) = response.interact_pointer_pos() {
                    if enough && first.is_some_and(|f| f.distance(at) < 10.0) {
                        finish = true;
                    } else {
                        let p = rounded(from_screen(at).map(|c| c.clamp(0.0, 1.0)));
                        // A second click on the last corner (a double-click,
                        // fast or slow) closes the outline.
                        if session.pen.1.last().is_none_or(|l| to_screen(l.0).distance(at) > 3.0) {
                            session.pen.1.push((p, [0.0; 2]));
                            finish = response.double_clicked() && session.pen.1.len() >= 3;
                        } else {
                            finish = session.pen.1.len() >= 3;
                        }
                    }
                }
            }
            // Enter: not closed, but left as a line: a bar along it.
            if session.pen.1.len() >= 2 && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                session.pen_done(false);
            } else if finish {
                session.pen_done(true);
            } else if !session.pen.1.is_empty() {
                let above = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("pen")))
                    .with_clip_rect(response.rect);
                let stroke = egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 200, 120));
                let thin = egui::Stroke::new(1.0, stroke.color.gamma_multiply(0.6));
                for (at, pull) in &session.pen.1 {
                    above.circle_filled(to_screen(*at), 3.0, stroke.color);
                    if *pull != [0.0; 2] {
                        // The two handles of a curved corner.
                        let ends = [1.0, -1.0].map(|k| to_screen([at[0] + pull[0] * k, at[1] + pull[1] * k]));
                        above.line_segment(ends, thin);
                        for end in ends {
                            above.circle_stroke(end, 2.5, thin);
                        }
                    }
                }
                let mut line: Vec<egui::Pos2> =
                    pen_line(&session.pen.1, false).into_iter().map(to_screen).collect();
                if let Some(now) = pointer.filter(|_| response.hovered() && !response.dragged()) {
                    line.push(now);
                    // The first corner lights up when a click would close it.
                    if enough && first.is_some_and(|f| f.distance(now) < 10.0) {
                        above.circle_stroke(line[0], 7.0, stroke);
                    }
                }
                above.add(egui::Shape::line(line, stroke));
            }
        }
        // Lettering: a click says where it begins; the rest is typed.
        let texting = session.tool == Tool::Text && !brushing;
        if texting {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
            if response.clicked() {
                if let Some(at) = response.interact_pointer_pos() {
                    session.text_at = Some((view, from_screen(at).map(|c| c.clamp(0.0, 1.0))));
                }
            }
        }
        // A shape drawn with the pen, selected: its corners and curve
        // handles can be pulled again.
        let mut curving = false;
        // (0: the bump or bar with that number; 1: the hole with that
        // outline number, its handles kept in that entry of the list.)
        let chosen = (session.tool == Tool::Pointer && !brushing)
            .then(|| session.outline.filter(|o| o.0 == view))
            .flatten();
        let curve: Option<((u8, usize, usize), Vec<[f32; 4]>, bool)> = chosen.and_then(|(v, l)| {
            match detail_at(&session.bp, v, l) {
                Some(d) => {
                    let detail = &session.bp.details[d];
                    let closed = !detail.more.open;
                    (detail.more.pen.len() >= 2).then(|| {
                        ((0, d, 0), curve_fit(&detail.more.pen, &detail.outline, closed).unwrap_or_default(), closed)
                    })
                }
                None => {
                    let outline = session.bp.shape(v).loops.get(l)?;
                    session.bp.curves.iter().enumerate().filter(|(_, c)| c.0 == v).find_map(|(e, c)| {
                        curve_fit(&c.1, outline, true).map(|nodes| ((1, l, e), nodes, true))
                    })
                }
            }
        });
        if let Some((target, mut nodes, closed)) = curve {
            let made = |nodes: &[[f32; 4]]| curve_line(nodes, closed);
            if nodes.is_empty() {
                // Changed in some other way since: an ordinary outline now.
                session.bp.details[target.1].more.pen.clear();
            } else if target.0 == 0 {
                session.bp.details[target.1].more.pen = nodes.clone();
            } else {
                session.bp.curves[target.2].1 = nodes.clone();
            }
            if !nodes.is_empty() {
                // Every corner, and the two ends of its handle.
                let mut grips: Vec<(usize, i8, egui::Pos2)> = Vec::new();
                for (k, n) in nodes.iter().enumerate() {
                    if n[2] != 0.0 || n[3] != 0.0 {
                        grips.push((k, 1, to_screen([n[0] + n[2], n[1] + n[3]])));
                        grips.push((k, -1, to_screen([n[0] - n[2], n[1] - n[3]])));
                    }
                    grips.push((k, 0, to_screen([n[0], n[1]])));
                }
                let near = |at: egui::Pos2| {
                    grips
                        .iter()
                        .filter(|g| g.2.distance(at) < 9.0)
                        .min_by(|a, b| a.2.distance(at).total_cmp(&b.2.distance(at)))
                        .map(|g| (g.0, g.1))
                };
                if response.drag_started_by(egui::PointerButton::Primary) {
                    session.curve_drag = ui.input(|i| i.pointer.press_origin()).and_then(near);
                    if session.curve_drag.is_some() {
                        session.checkpoint();
                    }
                }
                if !response.dragged_by(egui::PointerButton::Primary) && !response.drag_started() {
                    session.curve_drag = None;
                }
                if let (Some((k, which)), Some(at)) = (session.curve_drag, response.interact_pointer_pos()) {
                    let to = from_screen(at);
                    let node = &mut nodes[k];
                    match which {
                        0 => (node[0], node[1]) = (to[0].clamp(0.0, 1.0), to[1].clamp(0.0, 1.0)),
                        1 => (node[2], node[3]) = (to[0] - node[0], to[1] - node[1]),
                        _ => (node[2], node[3]) = (node[0] - to[0], node[1] - to[1]),
                    }
                    if target.0 == 0 {
                        session.bp.details[target.1].outline = made(&nodes);
                        session.bp.details[target.1].more.pen = nodes.clone();
                    } else {
                        if let Some(points) = loop_mut(&mut session.bp, view, target.1) {
                            *points = made(&nodes);
                        }
                        session.bp.curves[target.2].1 = nodes.clone();
                    }
                }
                let hot = session.curve_drag.or(pointer.filter(|_| response.hovered()).and_then(near));
                curving = hot.is_some();
                let above = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("curve handles")))
                    .with_clip_rect(response.rect);
                let colour = egui::Color32::from_rgb(120, 220, 255);
                let thin = egui::Stroke::new(1.0, colour.gamma_multiply(0.7));
                for n in &nodes {
                    if n[2] != 0.0 || n[3] != 0.0 {
                        above.line_segment(
                            [to_screen([n[0] + n[2], n[1] + n[3]]), to_screen([n[0] - n[2], n[1] - n[3]])],
                            thin,
                        );
                    }
                }
                for (k, which, at) in &grips {
                    let lit = hot == Some((*k, *which));
                    if *which == 0 {
                        above.rect_filled(egui::Rect::from_center_size(*at, egui::Vec2::splat(if lit { 10.0 } else { 7.0 })), 1.0, colour);
                    } else {
                        above.circle(*at, if lit { 5.5 } else { 3.5 }, visuals.extreme_bg_color, egui::Stroke::new(1.5, colour));
                    }
                }
            }
        }
        // While brushing or drawing a shape, the mouse does not touch the points.
        let measuring = session.tool == Tool::Measure && !brushing;
        if !measuring {
            session.measure.clear();
        }
        let raw_pointer = pointer;
        let pointer = if brushing || placing.is_some() || measuring || penning || curving || texting || panning {
            None
        } else if response.drag_started() {
            // A drag takes hold of what was under the mouse when it was
            // pressed, not of where it has got to since: a small hole is
            // easily left behind.
            ui.input(|i| i.pointer.press_origin()).or(pointer)
        } else {
            pointer
        };
        // Holes and details show their points only while selected; until
        // then a click inside selects them.
        let active = session.outline.filter(|o| o.0 == view).map(|o| o.1);
        let shape_now = all_loops(&session.bp, view);
        // Every outline as corners (not circles: those have their own handles).
        let corner_lists: Vec<Option<Vec<gc_blueprint::corners::Node>>> = shape_now
            .loops
            .iter()
            .enumerate()
            .map(|(l, o)| {
                let _ = l;
                gc_blueprint::tidy::as_circle(o, size).is_none().then(|| gc_blueprint::corners::nodes(o, size))
            })
            .collect();
        let mm_screen = |m: [f32; 2]| to_screen([m[0] / size[0], m[1] / size[1]]);
        // The roundness rings of an outline: (corner, where on screen).
        let rings = |l: usize, nodes: &[gc_blueprint::corners::Node], active: Option<usize>| -> Vec<(usize, egui::Pos2)> {
            let shown = active == Some(l) || (l == 0 && active.is_none());
            if !shown || nodes.len() > 40 {
                return Vec::new();
            }
            let n = nodes.len();
            (0..n)
                .filter_map(|k| {
                    let (toward, sin_half) = gc_blueprint::corners::bisector(nodes, k)?;
                    let room = |j: usize| mm_screen(nodes[j].at).distance(mm_screen(nodes[k].at));
                    // Not where the line hardly bends, nor where there is no room.
                    if sin_half > 0.99
                        || (nodes[k].radius <= 0.0
                            && (room((k + 1) % n) < 36.0 || room((k + n - 1) % n) < 36.0))
                    {
                        return None;
                    }
                    let far = RING_GAP / scale + nodes[k].radius / sin_half;
                    Some((
                        k,
                        mm_screen([
                            nodes[k].at[0] + toward[0] * far,
                            nodes[k].at[1] + toward[1] * far,
                        ]),
                    ))
                })
                .collect()
        };
        // The eight resize handles around the selected hole or detail.
        let box_handles = |l: usize, outline: &[[f32; 2]], active: Option<usize>| -> Option<[egui::Pos2; 8]> {
            if active != Some(l) {
                return None;
            }
            let (lo, hi) = gc_blueprint::tidy::box_mm(outline, size);
            let xs = [lo[0], (lo[0] + hi[0]) / 2.0, hi[0]];
            let ys = [lo[1], (lo[1] + hi[1]) / 2.0, hi[1]];
            const WHERE: [(usize, usize); 8] =
                [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)];
            let middle = mm_screen([xs[1], ys[1]]);
            Some(WHERE.map(|(i, j)| {
                let at = mm_screen([xs[i], ys[j]]);
                let out = egui::vec2(
                    if i == 1 { 0.0 } else { (at.x - middle.x).signum() },
                    if j == 1 { 0.0 } else { (at.y - middle.y).signum() },
                );
                at + out * BOX_GAP
            }))
        };
        // Which points of an outline are shown as handles. A line traced
        // from a photo has hundreds of points; only its corners and one
        // point every so often are held, and the rest follow.
        let handle_flags = |outline: &[[f32; 2]]| -> Vec<bool> {
            let n = outline.len();
            if n <= 8 {
                return vec![true; n];
            }
            let at: Vec<egui::Pos2> = outline.iter().map(|p| to_screen(*p)).collect();
            let sharp = |i: usize| {
                let (a, b) = (at[i] - at[(i + n - 1) % n], at[(i + 1) % n] - at[i]);
                (a.x * b.y - a.y * b.x).atan2(a.dot(b)).abs() > 0.44
            };
            let first = (0..n).find(|&i| sharp(i)).unwrap_or(0);
            let mut flags = vec![false; n];
            flags[first] = true;
            let mut since = 0.0;
            for step in 1..n {
                let i = (first + step) % n;
                since += at[i].distance(at[(i + n - 1) % n]);
                if (sharp(i) && since >= 18.0) || since >= 44.0 {
                    flags[i] = true;
                    since = 0.0;
                }
            }
            // Still a crowd (a gear, a saw edge): one every so often will do.
            if flags.iter().filter(|f| **f).count() > 48 {
                flags.fill(false);
                let mut since = f32::MAX;
                for i in 0..n {
                    since += at[i].distance(at[(i + n - 1) % n]);
                    if since >= 44.0 {
                        flags[i] = true;
                        since = 0.0;
                    }
                }
            }
            flags
        };
        // The points that follow point `i` when it is dragged.
        let followers = |outline: &[[f32; 2]], i: usize| -> Vec<(usize, f32)> {
            let n = outline.len();
            let flags = handle_flags(outline);
            let mut soft = Vec::new();
            for way in [1, n - 1] {
                let reach = (1..n / 2)
                    .find(|&s| flags[(i + s * way) % n])
                    .unwrap_or(1);
                for s in 1..reach {
                    soft.push(((i + s * way) % n, 1.0 - s as f32 / reach as f32));
                }
            }
            soft
        };
        let nearest_handle = |shape: &Shape, at: egui::Pos2| -> Option<(usize, usize)> {
            let mut best = (HANDLE_REACH, None);
            for (l, outline) in shape.loops.iter().enumerate() {
                if l > 0 && active != Some(l) {
                    continue;
                }
                if let Some((c, r)) = gc_blueprint::tidy::as_circle(outline, size) {
                    // A circle is held by its middle and one point on the rim.
                    let middle = to_screen([c[0] / size[0], c[1] / size[1]]);
                    for (i, p) in [(RIM, middle + egui::vec2(r * scale, 0.0)), (CENTRE, middle)] {
                        if p.distance(at) < best.0 {
                            best = (p.distance(at), Some((l, i)));
                        }
                    }
                    continue;
                }
                let Some(nodes) = corner_lists.get(l).and_then(|n| n.as_ref()) else {
                    continue;
                };
                if l > 0 && gc_blueprint::tidy::is_oval(outline, size) {
                    // An oval is resized by its box, not point by point.
                } else if gc_blueprint::corners::any_round(nodes) {
                    // Round corners: one handle each, where the sides would meet.
                    for (k, node) in nodes.iter().enumerate() {
                        let d = mm_screen(node.at).distance(at);
                        if d < best.0 {
                            best = (d, Some((l, CORNER + k)));
                        }
                    }
                } else {
                    let flags = handle_flags(outline);
                    for (i, p) in outline.iter().enumerate() {
                        let d = to_screen(*p).distance(at);
                        if flags[i] && d < best.0 {
                            best = (d, Some((l, i)));
                        }
                    }
                }
                for (k, p) in rings(l, nodes, active) {
                    if p.distance(at) < best.0 {
                        best = (p.distance(at), Some((l, ROUND + k)));
                    }
                }
                for (k, p) in box_handles(l, outline, active).iter().flatten().enumerate() {
                    if p.distance(at) < best.0 {
                        best = (p.distance(at), Some((l, BOX + k)));
                    }
                }
            }
            best.1
        };
        // Nearest place on a line: outline, index to insert at, the point.
        let nearest_edge = |shape: &Shape, at: egui::Pos2| -> Option<(usize, usize, [f32; 2])> {
            let mut best = (EDGE_REACH, None);
            let onto = |a: egui::Pos2, b: egui::Pos2| {
                let ab = b - a;
                let t = if ab.length_sq() > 0.0 {
                    ((at - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                a + ab * t
            };
            for (l, outline) in shape.loops.iter().enumerate() {
                if gc_blueprint::tidy::as_circle(outline, size).is_some() {
                    continue; // no extra points on a circle
                }
                if (l > 0 && active != Some(l)) || (l > 0 && gc_blueprint::tidy::is_oval(outline, size)) {
                    continue;
                }
                if let Some(nodes) = corner_lists
                    .get(l)
                    .and_then(|n| n.as_ref())
                    .filter(|n| gc_blueprint::corners::any_round(n))
                {
                    // Round corners: only the straight sides take a new corner.
                    for k in 0..nodes.len() {
                        let a = mm_screen(gc_blueprint::corners::ends(nodes, k).1);
                        let b = mm_screen(gc_blueprint::corners::ends(nodes, (k + 1) % nodes.len()).0);
                        let on = onto(a, b);
                        if a.distance(b) > 2.0 && on.distance(at) < best.0 {
                            best = (on.distance(at), Some((l, CORNER + k + 1, from_screen(on))));
                        }
                    }
                    continue;
                }
                for i in 0..outline.len() {
                    let on = onto(
                        to_screen(outline[i]),
                        to_screen(outline[(i + 1) % outline.len()]),
                    );
                    if on.distance(at) < best.0 {
                        best = (on.distance(at), Some((l, i + 1, from_screen(on))));
                    }
                }
            }
            best.1
        };

        let own_loops = session.bp.shape(view).loops.len();
        // Lettering is handled as a whole: its many points are not shown
        // or pulled, and anywhere in its box takes hold of it.
        let lettered: Vec<bool> = (0..shape_now.loops.len())
            .map(|l| detail_at(&session.bp, view, l).is_some_and(|d| !session.bp.details[d].more.words.is_empty()))
            .collect();
        // A locked shape is seen, but the mouse goes past it.
        let locked: Vec<bool> = (0..shape_now.loops.len()).map(|l| is_locked(&session.bp, view, l)).collect();
        let hover_handle = pointer
            .and_then(|p| nearest_handle(&shape_now, p))
            .filter(|h| (!lettered[h.0] || h.1 >= BOX) && !locked[h.0]);
        let hover_edge = if hover_handle.is_none() {
            pointer.and_then(|p| nearest_edge(&shape_now, p)).filter(|e| !lettered[e.0] && !locked[e.0])
        } else {
            None
        };

        // The smallest hole or detail the mouse is inside of.
        let hover_inside = pointer
            .filter(|_| hover_handle.is_none() && hover_edge.is_none())
            .and_then(|at| {
                let u = from_screen(at);
                (1..shape_now.loops.len())
                    .filter(|&l| !locked[l])
                    .filter(|&l| {
                        // An open line has no inside: near it counts.
                        let open = detail_at(&session.bp, view, l)
                            .is_some_and(|d| session.bp.details[d].more.open);
                        if open {
                            return shape_now.loops[l].windows(2).any(|pair| {
                                let (a, b) = (to_screen(pair[0]), to_screen(pair[1]));
                                let along = ((at - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
                                (a + (b - a) * along).distance(at) < 7.0
                            });
                        }
                        if lettered[l] {
                            let points = &shape_now.loops[l];
                            return (0..2).all(|k| {
                                let lo = points.iter().map(|p| p[k]).fold(f32::MAX, f32::min);
                                let hi = points.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
                                u[k] >= lo && u[k] <= hi
                            });
                        }
                        Shape {
                            loops: vec![shape_now.loops[l].clone()],
                        }
                        .contains(u)
                    })
                    .min_by(|&a, &b| {
                        span(&shape_now.loops[a]).total_cmp(&span(&shape_now.loops[b]))
                    })
            });
        let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        // (The group belongs to one drawing, and to shapes that are still there.)
        if session.group.0 != view {
            session.group = (view, Vec::new());
        }
        session.group.1.retain(|&l| l > 0 && l < shape_now.loops.len());
        let in_group = session.group.1.len() > 1 && hover_inside.is_some_and(|l| session.group.1.contains(&l));
        if placing.is_none() && !measuring && !penning && !curving && !texting && !panning && (response.drag_started() || response.clicked()) {
            let moving = in_group && response.drag_started();
            // Shift-click a shape: into the group, or out of it. With two
            // shapes picked already, a third makes them a group.
            let joining = hover_inside.filter(|&l| {
                    session.group.1.len() > 1
                        || (session.outline.is_some_and(|o| o.0 == view && o.1 > 0 && o.1 != l)
                            && session.second.is_some_and(|o| o.0 == view && o.1 != l))
                });
            let joining = joining.filter(|_| response.clicked() && adding);
            if !moving && joining.is_none() {
                session.group.1.clear();
            }
            if let Some(l) = joining {
                if session.group.1.is_empty() {
                    session.group.1 = session.outline.iter().chain(session.second.iter()).map(|o| o.1).collect();
                }
                match session.group.1.iter().position(|&g| g == l) {
                    Some(at) => {
                        session.group.1.remove(at);
                    }
                    None => session.group.1.push(l),
                }
                (session.outline, session.second, session.selected) = (None, None, None);
                session.multi.clear();
                if let [only] = session.group.1[..] {
                    session.outline = Some((view, only));
                    session.group.1.clear();
                }
            } else if moving {
                // One of several selected shapes: they all move.
                session.checkpoint();
                let start = ui.input(|i| i.pointer.press_origin()).or(pointer);
                session.drag_group = start.map(from_screen);
            } else if let Some((l, i)) = hover_handle.filter(|h| (CORNER..CENTRE).contains(&h.1)) {
                // A corner, a roundness ring or a resize handle.
                session.multi.clear();
                session.selected = None;
                session.second = None;
                session.outline = Some((view, l));
                if response.drag_started() {
                    if let Some(nodes) = corner_lists.get(l).cloned().flatten() {
                        session.checkpoint();
                        let alone = ui.input(|i| i.modifiers.alt);
                        session.shaping =
                            Shaping::begin(view, l, i, nodes, &shape_now.loops[l], size, alone);
                        let whole = (l == 0 && i >= BOX).then(|| Box::new(session.bp.clone()));
                        if let (Some(shaping), Some(at)) = (session.shaping.as_mut(), pointer) {
                            shaping.press = at;
                            shaping.scale = scale;
                            shaping.before = whole;
                        }
                    }
                }
            } else if let Some((l, i)) = hover_handle {
                let me = (view, l, i);
                let in_group = session.multi.len() > 1 && session.multi.contains(&me);
                if response.clicked() && adding && i < CORNER {
                    // Shift-click adds a point to the selection, or takes it out.
                    if let Some(at) = session.multi.iter().position(|p| *p == me) {
                        session.multi.remove(at);
                    } else {
                        if session.multi.is_empty() {
                            session
                                .multi
                                .extend(session.selected.filter(|s| s.0 == view && s.2 < CORNER));
                        }
                        session.multi.push(me);
                    }
                } else if response.drag_started() && in_group {
                    // Dragging one of the selected points moves them all.
                    session.checkpoint();
                    session.drag_multi = pointer.map(|at| (view, from_screen(at)));
                } else {
                    if response.drag_started() {
                        session.checkpoint();
                        session.drag = Some(me);
                        session.soft = if i < CORNER {
                            followers(&shape_now.loops[l], i)
                        } else {
                            Vec::new()
                        };
                    }
                    session.multi.clear();
                }
                session.selected = Some(me);
                session.outline = Some((view, l));
            } else if let Some((l, i, p)) = hover_edge.filter(|e| e.1 >= CORNER) {
                // A new corner on a straight side of a shape with round corners.
                if let Some(mut nodes) = corner_lists.get(l).cloned().flatten() {
                    session.checkpoint();
                    let k = (i - CORNER).min(nodes.len());
                    nodes.insert(
                        k,
                        gc_blueprint::corners::Node {
                            at: [p[0] * size[0], p[1] * size[1]],
                            radius: 0.0,
                            segments: 0,
                        },
                    );
                    let new = gc_blueprint::corners::outline(&nodes, size);
                    if let Some(points) = loop_mut(&mut session.bp, view, l) {
                        *points = new.clone();
                    }
                    session.multi.clear();
                    session.selected = None;
                    session.outline = Some((view, l));
                    if response.drag_started() {
                        session.shaping =
                            Shaping::begin(view, l, CORNER + k, nodes, &new, size, false);
                    }
                }
            } else if let Some((l, i, p)) = hover_edge {
                session.checkpoint();
                if let Some(points) = loop_mut(&mut session.bp, view, l) {
                    points.insert(i, p);
                }
                session.multi.clear();
                session.selected = Some((view, l, i));
                session.outline = Some((view, l));
                if response.drag_started() {
                    session.drag = Some((view, l, i));
                    session.soft = loop_mut(&mut session.bp, view, l)
                        .map(|points| followers(points, i))
                        .unwrap_or_default();
                }
            } else if let (Some(l), Some(members)) = (
                hover_inside,
                hover_inside
                    .map(|l| kept_together(&session.bp, view, l))
                    .filter(|m| !m.is_empty() && !adding && !ui.input(|i| i.modifiers.alt)),
            ) {
                // One of shapes that are kept together: all of them (Alt:
                // just this one).
                let _ = l;
                session.multi.clear();
                (session.outline, session.second, session.selected) = (None, None, None);
                session.group = (view, members);
                if response.drag_started() {
                    session.checkpoint();
                    let start = ui.input(|i| i.pointer.press_origin()).or(pointer);
                    session.drag_group = start.map(from_screen);
                }
            } else if let (Some(l), Some(at)) = (hover_inside, pointer) {
                // Inside a hole or detail: select it, and move it when dragged.
                session.multi.clear();
                session.selected = None;
                let first = session
                    .outline
                    .filter(|o| o.0 == view && o.1 != l && o.1 > 0);
                if let (true, Some(_)) = (response.clicked() && adding, first) {
                    // Shift-click a second shape: measure between the two.
                    session.second = Some((view, l));
                } else {
                    session.outline = Some((view, l));
                    session.second = None;
                }
                if response.drag_started() {
                    session.checkpoint();
                    session.drag_whole = Some((view, l, from_screen(at)));
                    session.snapped = [0.0; 2];
                }
            } else if response.drag_started() && pointer.is_some() {
                // Empty paper: pull a box around the points to select.
                if !adding {
                    session.multi.clear();
                }
                let start = ui.input(|i| i.pointer.press_origin()).or(pointer);
                session.band = start.map(|at| (view, at));
                session.selected = None;
            } else if response.clicked() {
                session.multi.clear();
                session.selected = None;
                session.outline = None;
                session.second = None;
            }
        }
        if let (Some((v, start)), Some(at)) = (session.band, response.interact_pointer_pos()) {
            if v == view {
                let band = egui::Rect::from_two_pos(start, at);
                painter.rect(
                    band,
                    0.0,
                    visuals.selection.bg_fill.gamma_multiply(0.25),
                    egui::Stroke::new(1.0, visuals.selection.bg_fill),
                    egui::StrokeKind::Inside,
                );
                if response.drag_stopped() {
                    for (l, outline) in shape_now.loops.iter().enumerate() {
                        if (l > 0 && active != Some(l))
                            || gc_blueprint::tidy::as_circle(outline, size).is_some()
                        {
                            continue;
                        }
                        for (i, p) in outline.iter().enumerate() {
                            if band.contains(to_screen(*p))
                                && !session.multi.contains(&(view, l, i))
                            {
                                session.multi.push((view, l, i));
                            }
                        }
                    }
                    // Whole shapes inside the box: selected as shapes.
                    let whole: Vec<usize> = shape_now
                        .loops
                        .iter()
                        .enumerate()
                        .skip(1)
                        .filter(|(l, outline)| !locked[*l] && outline.iter().all(|p| band.contains(to_screen(*p))))
                        .map(|(l, _)| l)
                        .collect();
                    if whole.len() > 1 {
                        session.multi.clear();
                        session.selected = None;
                        session.outline = None;
                        session.second = None;
                        session.group = (view, whole);
                    } else if let ([only], true) = (&whole[..], session.multi.is_empty()) {
                        session.outline = Some((view, *only));
                    }
                    if let [only] = session.multi[..] {
                        session.selected = Some(only);
                        session.outline = Some((only.0, only.1));
                    }
                }
            }
        }
        if let (Some((v, last)), Some(at)) = (session.drag_multi, response.interact_pointer_pos()) {
            if v == view && response.dragged() {
                let now = from_screen(at);
                let (mut dx, mut dy) = (now[0] - last[0], now[1] - last[1]);
                let chosen: Vec<PointRef> = session.multi.clone();
                // Stop at the edge of the paper instead of squashing the group.
                for &(pv, l, i) in &chosen {
                    if let Some(q) = loop_mut(&mut session.bp, pv, l).and_then(|o| o.get(i)) {
                        dx = dx.clamp(-q[0], 1.0 - q[0]);
                        dy = dy.clamp(-q[1], 1.0 - q[1]);
                    }
                }
                for &(pv, l, i) in &chosen {
                    if let Some(q) = loop_mut(&mut session.bp, pv, l).and_then(|o| o.get_mut(i)) {
                        *q = [q[0] + dx, q[1] + dy];
                    }
                }
                session.drag_multi = Some((view, now));
            }
        }
        if response.drag_stopped() {
            session.band = None;
            session.drag_multi = None;
        }
        if let (Some(last), Some(at)) = (session.drag_group, response.interact_pointer_pos()) {
            if response.dragged() {
                // (Their lower left corner lands on round numbers.)
                let now = from_screen(at);
                let mut by = [now[0] - last[0], now[1] - last[1]];
                if grid_step > 0.0 {
                    for k in 0..2 {
                        let low = session.group_spans(k).iter().map(|s| s.1[0]).fold(f32::MAX, f32::min);
                        let step = grid_step / size[k];
                        by[k] = ((low + by[k]) / step).round() * step - low;
                    }
                }
                session.shift_group(by);
                session.drag_group = Some([last[0] + by[0], last[1] + by[1]]);
            }
        }
        if response.drag_stopped() {
            session.drag_group = None;
        }

        if let (Some((v, l, i)), Some(at)) = (session.drag, response.interact_pointer_pos()) {
            if v == view && response.dragged() {
                if i >= CENTRE {
                    let u = from_screen(at);
                    let m = [u[0] * size[0], u[1] * size[1]];
                    if let Some(points) = loop_mut(&mut session.bp, view, l) {
                        if let Some((c, r)) = gc_blueprint::tidy::as_circle(points, size) {
                            *points = if i == CENTRE {
                                gc_blueprint::tidy::circle_at(m, r, size)
                            } else {
                                let radius = ((m[0] - c[0]).powi(2) + (m[1] - c[1]).powi(2)).sqrt();
                                gc_blueprint::tidy::circle_at(c, radius, size)
                            };
                        }
                    }
                } else {
                    let soft = session.soft.clone();
                    if let Some(points) = loop_mut(&mut session.bp, view, l) {
                        if let Some(old) = points.get(i).copied() {
                            // (A corner of a plain outline lands on round
                            // numbers; a point of a curve of many points,
                            // such as a traced photo, follows the mouse.)
                            let new = if points.len() <= 12 { rounded(from_screen(at)) } else { from_screen(at) };
                            points[i] = new;
                            for (j, weight) in soft {
                                if let Some(q) = points.get_mut(j) {
                                    for a in 0..2 {
                                        q[a] = (q[a] + (new[a] - old[a]) * weight).clamp(0.0, 1.0);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let (Some(shaping), Some(at)) = (session.shaping.clone(), response.interact_pointer_pos()) {
            let even = ui.input(|i| i.modifiers.shift);
            if let (true, true, Some(before)) =
                (shaping.view == view, response.dragged(), shaping.before.as_ref())
            {
                // The outside: the part itself gets bigger or smaller, and
                // what is drawn in it keeps its size and place.
                let k = shaping.handle - BOX;
                let side = BOX_SIDES[k % 8];
                let mut to = [0.0; 2];
                for a in 0..2 {
                    let held = match side[a] {
                        -1 => shaping.lo[a],
                        1 => shaping.hi[a],
                        _ => (shaping.lo[a] + shaping.hi[a]) / 2.0,
                    };
                    let pulled = if a == 0 { at.x - shaping.press.x } else { shaping.press.y - at.y };
                    to[a] = held + pulled / shaping.scale;
                }
                let (lo, hi) = pulled_box(shaping.lo, shaping.hi, k, to, even);
                let was = before.view_size(view);
                let mut bp = (**before).clone();
                let new = [0, 1].map(|a| {
                    let grow = (hi[a] - lo[a]) / (shaping.hi[a] - shaping.lo[a]).max(1e-3);
                    ((was[a] * grow) * 2.0).round() / 2.0
                });
                bp.resize_view(view, new, [side[0] == -1, side[1] == -1]);
                session.bp = bp;
            } else if shaping.view == view && response.dragged() {
                // (Corners and sides land on round numbers too; the ring
                // that sets a corner's roundness follows the mouse.)
                let u = if (ROUND..BOX).contains(&shaping.handle) { from_screen(at) } else { rounded(from_screen(at)) };
                let new = shaping.pulled(
                    [u[0] * size[0], u[1] * size[1]],
                    even,
                    RING_GAP / scale,
                    size,
                );
                if let Some(points) = loop_mut(&mut session.bp, view, shaping.outline) {
                    *points = new;
                }
            }
        }
        if response.drag_stopped() && session.shaping.as_ref().is_some_and(|s| s.view == view) {
            session.shaping = None;
        }
        if let (Some((v, l, last)), Some(at)) =
            (session.drag_whole, response.interact_pointer_pos())
        {
            if v == view && response.dragged() {
                let now = from_screen(at);
                if let Some(points) = loop_mut(&mut session.bp, view, l) {
                    // Stop at the edge of the paper instead of squashing the shape.
                    let (mut dx, mut dy) = (now[0] - last[0], now[1] - last[1]);
                    // Guides: its edges and middle catch on the middle and
                    // edges of the drawing and of the other shapes (Alt: not).
                    dx -= session.snapped[0];
                    dy -= session.snapped[1];
                    session.snapped = [0.0; 2];
                    if !ui.input(|i| i.modifiers.alt) {
                        let span = |o: &[[f32; 2]], a: usize| {
                            let (lo, hi) = o.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                                (lo.min(p[a]), hi.max(p[a]))
                            });
                            [lo, (lo + hi) / 2.0, hi]
                        };
                        for a in 0..2 {
                            let moved = if a == 0 { dx } else { dy };
                            let mine = span(points, a).map(|c| c + moved);
                            let mut lines = vec![0.0, 0.5, 1.0];
                            for (other, outline) in shape_now.loops.iter().enumerate().skip(1) {
                                if other != l {
                                    lines.extend(span(outline, a));
                                }
                            }
                            let reach = 6.0 / (scale * size[a]);
                            let guide = caught(mine, &lines, reach);
                            if guide.is_none() && !ui.input(|i| i.modifiers.command) {
                                // No guide near: its lower left corner
                                // lands on half millimetres (tenths when
                                // zoomed in far; Ctrl: anywhere).
                                let step = if scale > 14.0 { 0.1 } else { 0.5 } / size[a];
                                let pull = (mine[0] / step).round() * step - mine[0];
                                session.snapped[a] = pull;
                                if a == 0 {
                                    dx += pull;
                                } else {
                                    dy += pull;
                                }
                            }
                            if let Some((pull, line)) = guide {
                                session.snapped[a] = pull;
                                if a == 0 {
                                    dx += pull;
                                } else {
                                    dy += pull;
                                }
                                let (from, to) = if a == 0 {
                                    (to_screen([line, 0.0]), to_screen([line, 1.0]))
                                } else {
                                    (to_screen([0.0, line]), to_screen([1.0, line]))
                                };
                                painter.line_segment(
                                    [from, to],
                                    egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 80, 200)),
                                );
                            }
                        }
                    }
                    for q in points.iter() {
                        dx = dx.clamp(-q[0], 1.0 - q[0]);
                        dy = dy.clamp(-q[1], 1.0 - q[1]);
                    }
                    for q in points.iter_mut() {
                        *q = [q[0] + dx, q[1] + dy];
                    }
                }
                session.drag_whole = Some((view, l, now));
            }
        }
        if response.drag_stopped() {
            if session.drag.is_some_and(|d| d.0 == view) {
                session.drag = None;
            }
            if session.drag_whole.is_some_and(|d| d.0 == view) {
                session.drag_whole = None;
            }
        }
        if hover_inside.is_some() && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        // A right-click on a shape selects it and opens a small menu.
        if response.secondary_clicked() {
            session.menu_ok = hover_handle.is_none();
            session.menu_on_shape = hover_inside.is_some();
            if let (true, Some(l)) = (session.menu_ok, hover_inside) {
                if !(session.group.1.len() > 1 && session.group.1.contains(&l)) {
                    session.group.1.clear();
                    session.multi.clear();
                    (session.outline, session.second, session.selected) = (Some((view, l)), None, None);
                }
            }
        }
        // (On empty paper the menu only pastes.)
        let several = session.menu_on_shape && session.group.1.len() > 1;
        let one = session.menu_on_shape && session.outline.is_some_and(|o| o.0 == view && o.1 > 0);
        let copied = session.clip.is_some() || !session.clip_group.is_empty();
        let any_locked = session.any_locked();
        let kept = several && session.is_kept();
        if session.menu_ok && (several || one || copied || any_locked) {
            response.context_menu(|ui| {
                let what = if several { "these shapes" } else { "this shape" };
                let mut wish = None;
                if several || one {
                    if ui.button(format!("Copy {what}   Ctrl+C")).clicked() {
                        wish = Some(1);
                    }
                    if ui.button(format!("Cut {what}   Ctrl+X")).clicked() {
                        wish = Some(2);
                    }
                    if ui.button("A copy beside it   Ctrl+D").clicked() {
                        wish = Some(4);
                    }
                }
                if ui.add_enabled(copied, egui::Button::new("Paste   Ctrl+V")).clicked() {
                    wish = Some(3);
                }
                if several || one {
                    ui.separator();
                    if several && ui.button(if kept { "Let them go   Ctrl+Shift+G" } else { "Keep them together   Ctrl+G" }).clicked() {
                        wish = Some(if kept { 9 } else { 8 });
                    }
                    if ui.button(format!("Lock {what}   Ctrl+2")).clicked() {
                        wish = Some(6);
                    }
                }
                if any_locked && ui.button("Unlock everything   Ctrl+Alt+2").clicked() {
                    wish = Some(7);
                }
                if several || one {
                    ui.separator();
                    if ui.button(format!("Delete {what}   Del")).clicked() {
                        wish = Some(5);
                    }
                }
                if wish.is_some() {
                    session.menu_do = wish;
                    ui.close();
                }
            });
        }
        if response.secondary_clicked() {
            if let Some((l, i)) = hover_handle.filter(|h| h.1 < CORNER) {
                session.checkpoint();
                session.remove_point((view, l, i));
            } else if let Some((l, i)) = hover_handle.filter(|h| h.1 < BOX) {
                // A corner goes; a roundness ring makes its corner sharp again.
                if let Some(mut nodes) = corner_lists.get(l).cloned().flatten() {
                    session.checkpoint();
                    if i >= ROUND {
                        if let Some(node) = nodes.get_mut(i - ROUND) {
                            node.radius = 0.0;
                        }
                    } else if nodes.len() > 3 && i - CORNER < nodes.len() {
                        nodes.remove(i - CORNER);
                    }
                    if let Some(points) = loop_mut(&mut session.bp, view, l) {
                        *points = gc_blueprint::corners::outline(&nodes, size);
                    }
                    session.selected = None;
                }
            }
        }
        if let Some((_, i)) = hover_handle.filter(|h| (BOX..CENTRE).contains(&h.1)) {
            ui.ctx().set_cursor_icon(match (i - BOX) % 4 {
                0 => egui::CursorIcon::ResizeNeSw,
                1 => egui::CursorIcon::ResizeVertical,
                2 => egui::CursorIcon::ResizeNwSe,
                _ => egui::CursorIcon::ResizeHorizontal,
            });
        } else if hover_handle.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        } else if hover_edge.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        // The measure tool: what is under the mouse, and picking it.
        let mut measure_marks: Vec<egui::Pos2> = Vec::new();
        if measuring {
            let under = raw_pointer.filter(|_| response.hovered()).and_then(|at| {
                // A point (of any outline) first, then the shape the mouse is in.
                let mut best: (f32, Option<Thing>) = (HANDLE_REACH, None);
                for (l, outline) in shape_now.loops.iter().enumerate() {
                    if let Some((c, _)) = gc_blueprint::tidy::as_circle(outline, size) {
                        let d = to_screen([c[0] / size[0], c[1] / size[1]]).distance(at);
                        if d < best.0 && l > 0 {
                            best = (d, Some(Thing::Outline(view, l)));
                        }
                        continue;
                    }
                    for (i, p) in outline.iter().enumerate() {
                        let d = to_screen(*p).distance(at);
                        if d < best.0 {
                            best = (d, Some(Thing::Point(view, l, i)));
                        }
                    }
                }
                best.1.or_else(|| {
                    let u = from_screen(at);
                    (1..shape_now.loops.len())
                        .filter(|&l| {
                            Shape {
                                loops: vec![shape_now.loops[l].clone()],
                            }
                            .contains(u)
                        })
                        .min_by(|&a, &b| {
                            span(&shape_now.loops[a]).total_cmp(&span(&shape_now.loops[b]))
                        })
                        .map(|l| Thing::Outline(view, l))
                })
            });
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if response.clicked() {
                match under {
                    Some(thing) => {
                        if session.measure.len() >= 2
                            || session.measure.first().is_some_and(|f| f.view() != view)
                        {
                            session.measure.clear();
                        }
                        if !session.measure.contains(&thing) {
                            session.measure.push(thing);
                        }
                        if session.measure.len() == 2 {
                            session.measure_text = session
                                .measured()
                                .map_or(String::new(), |d| format!("{d:.1}"));
                        }
                    }
                    None => session.measure.clear(),
                }
            }
            let mark = |t: &Thing| {
                thing_pos(&session.bp, *t).map(|p| to_screen([p[0] / size[0], p[1] / size[1]]))
            };
            measure_marks.extend(under.iter().filter_map(mark));
            measure_marks.extend(
                session
                    .measure
                    .iter()
                    .filter(|t| t.view() == view)
                    .filter_map(mark),
            );
            let hint = match session.measure.len() {
                0 => "Measure: click a point or a shape",
                1 => "Now click the second point or shape",
                _ => "Type the distance and press Enter; the second one moves",
            };
            painter.text(
                rect.center_bottom() - egui::vec2(0.0, 10.0),
                egui::Align2::CENTER_BOTTOM,
                hint,
                egui::FontId::proportional(13.0),
                visuals.strong_text_color(),
            );
        }

        // What an imported body looks like from here, to draw on.
        let seen = match view {
            View::Front => 0,
            View::Top => 1,
            View::Side => 2,
        };
        let ghost = egui::Stroke::new(1.0, visuals.selection.bg_fill.gamma_multiply(0.6));
        for [a, b] in &session.body_lines[seen] {
            painter.line_segment([to_screen(*a), to_screen(*b)], ghost);
        }
        // A shape that is placed higher than it is drawn: shown faintly
        // where it really ends up, above the drawing.
        if view != View::Top {
            let size = session.bp.view_size(view);
            let faint = egui::Stroke::new(1.0, egui::Color32::from_rgb(90, 200, 120).gamma_multiply(0.55));
            for d in session.bp.details.iter().filter(|d| {
                d.more.up > 0.0 && d.view.unwrap_or(session.bp.detail_view) == view
            }) {
                let lift = d.more.up / size[1];
                let points: Vec<egui::Pos2> =
                    d.outline.iter().map(|p| to_screen([p[0], p[1] + lift])).collect();
                painter.add(egui::Shape::closed_line(points, faint));
            }
        }
        // The drawing itself.
        let line = egui::Stroke::new(2.0, visuals.selection.bg_fill);
        let hole_line = egui::Stroke::new(2.0, visuals.warn_fg_color);
        let detail_line = egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 200, 120));
        let shape = all_loops(&session.bp, view);
        // A hole is empty: nothing of the paper or the photo shows in it.
        let empty = visuals.extreme_bg_color;
        // (Not while fixing the photo with the brush: then all of it is needed.)
        for outline in shape.loops.iter().take(if brushing { 0 } else { own_loops }).skip(1) {
            if let Some((c, r)) = gc_blueprint::tidy::as_circle(outline, size) {
                painter.circle_filled(to_screen([c[0] / size[0], c[1] / size[1]]), r * scale, empty);
            } else if {
                // A shape without dents (a slot, a box) is filled in one go.
                let on_screen: Vec<egui::Pos2> = outline.iter().map(|p| to_screen(*p)).collect();
                let n = on_screen.len();
                let turn = |i: usize| {
                    let (a, b, c) = (on_screen[i], on_screen[(i + 1) % n], on_screen[(i + 2) % n]);
                    (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
                };
                let convex = n >= 3
                    && ((0..n).all(|i| turn(i) >= -0.01) || (0..n).all(|i| turn(i) <= 0.01));
                if convex {
                    painter.add(egui::Shape::convex_polygon(on_screen, empty, egui::Stroke::new(1.0, empty)));
                }
                convex
            } {
            } else {
                // A shape with dents: filled row by row, between where
                // its outline crosses each row of the screen.
                let on_screen: Vec<egui::Pos2> = outline.iter().map(|p| to_screen(*p)).collect();
                let n = on_screen.len();
                let top = on_screen.iter().map(|p| p.y).fold(f32::MAX, f32::min).floor();
                let bottom = on_screen.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil();
                let mut y = top + 0.5;
                while y < bottom && n >= 3 && bottom - top < 6000.0 {
                    let mut across: Vec<f32> = (0..n)
                        .filter_map(|e| {
                            let (a, b) = (on_screen[e], on_screen[(e + 1) % n]);
                            ((a.y <= y) != (b.y <= y)).then(|| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
                        })
                        .collect();
                    across.sort_by(f32::total_cmp);
                    for pair in across.chunks_exact(2) {
                        painter.rect_filled(
                            egui::Rect::from_min_max(egui::pos2(pair[0], y - 0.5), egui::pos2(pair[1], y + 0.5)),
                            0.0,
                            empty,
                        );
                    }
                    y += 1.0;
                }
            }
        }
        for (l, outline) in shape.loops.iter().enumerate() {
            let stroke = if l == 0 {
                line
            } else if l < own_loops {
                hole_line
            } else {
                detail_line
            };
            if let Some((c, r)) = gc_blueprint::tidy::as_circle(outline, size) {
                // Drawn as what it is: a circle with a middle and a size.
                let chosen = session.outline == Some((view, l));
                let middle = to_screen([c[0] / size[0], c[1] / size[1]]);
                let rim = middle + egui::vec2(r * scale, 0.0);
                painter.circle_stroke(
                    middle,
                    r * scale,
                    egui::Stroke::new(if chosen { 3.5 } else { 2.0 }, stroke.color),
                );
                if l == 0 || chosen {
                    painter.line_segment(
                        [middle, rim],
                        egui::Stroke::new(1.0, stroke.color.gamma_multiply(0.6)),
                    );
                    for (i, at) in [(CENTRE, middle), (RIM, rim)] {
                        let hot = hover_handle == Some((l, i)) && response.hovered();
                        painter.circle(
                            at,
                            if hot { 7.0 } else { 5.0 },
                            visuals.extreme_bg_color,
                            egui::Stroke::new(1.5, stroke.color),
                        );
                    }
                    painter.text(
                        middle - egui::vec2(0.0, r * scale + 6.0),
                        egui::Align2::CENTER_BOTTOM,
                        format!("Ø {:.1} mm", r * 2.0),
                        egui::FontId::proportional(12.0),
                        stroke.color,
                    );
                } else if l >= own_loops {
                    painter.text(
                        middle,
                        egui::Align2::CENTER_CENTER,
                        l - own_loops + 1,
                        egui::FontId::proportional(12.0),
                        stroke.color,
                    );
                }
                continue;
            }
            let points: Vec<egui::Pos2> = outline.iter().map(|p| to_screen(*p)).collect();
            let chosen = session.outline == Some((view, l));
            let stroke = if chosen || (session.group.0 == view && session.group.1.contains(&l)) {
                egui::Stroke::new(3.5, stroke.color)
            } else {
                stroke
            };
            // (An open line is not drawn back to its start.)
            let open = detail_at(&session.bp, view, l).is_some_and(|d| session.bp.details[d].more.open);
            if open {
                painter.add(egui::Shape::line(points.clone(), stroke));
            } else {
                painter.add(egui::Shape::closed_line(points.clone(), stroke));
            }
            let mut shown_handles: Vec<bool> = Vec::new();
            // (Lettering is kept whole: no corners to pull.)
            let nodes_here = if lettered.get(l).copied().unwrap_or(false) {
                Vec::new()
            } else {
                gc_blueprint::corners::nodes(outline, size)
            };
            let round_here = gc_blueprint::corners::any_round(&nodes_here);
            let now_active = session.outline.filter(|o| o.0 == view).map(|o| o.1);
            if round_here && (l == 0 || chosen) {
                // One handle for each corner, where its sides would meet.
                for (k, node) in nodes_here.iter().enumerate() {
                    let at = mm_screen(node.at);
                    let hot = hover_handle == Some((l, CORNER + k)) && response.hovered();
                    if node.radius > 0.0 {
                        let (a, b) = gc_blueprint::corners::ends(&nodes_here, k);
                        let faint = egui::Stroke::new(1.0, stroke.color.gamma_multiply(0.45));
                        painter.line_segment([mm_screen(a), at], faint);
                        painter.line_segment([at, mm_screen(b)], faint);
                    }
                    painter.circle(
                        at,
                        if hot { 7.0 } else { 4.5 },
                        visuals.extreme_bg_color,
                        egui::Stroke::new(1.5, stroke.color),
                    );
                }
            }
            for (i, at) in points.iter().enumerate() {
                if (l > 0 && !chosen) || round_here || (l > 0 && gc_blueprint::tidy::is_oval(outline, size)) {
                    break;
                }
                let selected =
                    session.selected == Some((view, l, i)) || session.multi.contains(&(view, l, i));
                let hot = selected || (hover_handle == Some((l, i)) && response.hovered());
                // Of a line with very many points only some are held; the
                // others follow (see `handle_flags`).
                if i == 0 {
                    shown_handles = handle_flags(outline);
                }
                if !selected && !shown_handles.get(i).copied().unwrap_or(true) {
                    continue;
                }
                if lettered.get(l).copied().unwrap_or(false) {
                    continue;
                }
                let radius = if hot {
                    7.0
                } else if chosen || l < own_loops {
                    4.5
                } else {
                    3.0
                };
                let fill = if selected {
                    visuals.strong_text_color()
                } else {
                    visuals.extreme_bg_color
                };
                painter.circle(*at, radius, fill, egui::Stroke::new(1.5, stroke.color));
            }
            // The rings that set how round each corner is.
            let pulling = session
                .shaping
                .as_ref()
                .filter(|s| s.view == view && s.outline == l)
                .map(|s| s.handle);
            for (k, at) in rings(l, &nodes_here, now_active) {
                let hot = (hover_handle == Some((l, ROUND + k)) && response.hovered())
                    || pulling == Some(ROUND + k);
                painter.circle(
                    at,
                    if hot { 7.0 } else { 5.0 },
                    visuals.extreme_bg_color,
                    egui::Stroke::new(1.5, visuals.strong_text_color()),
                );
                painter.circle_filled(at, 2.0, visuals.strong_text_color());
                if hot {
                    painter.text(
                        at + egui::vec2(10.0, -10.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("corner {:.1} mm · drag to round", nodes_here[k].radius),
                        egui::FontId::proportional(12.0),
                        visuals.strong_text_color(),
                    );
                }
            }
            // The box to resize it by.
            if let Some(handles) = box_handles(l, outline, now_active) {
                let faint = egui::Stroke::new(1.0, visuals.strong_text_color().gamma_multiply(0.5));
                painter.add(egui::Shape::closed_line(
                    vec![handles[0], handles[2], handles[4], handles[6]],
                    faint,
                ));
                for (k, at) in handles.iter().enumerate() {
                    let hot = (hover_handle == Some((l, BOX + k)) && response.hovered())
                        || pulling == Some(BOX + k);
                    painter.rect(
                        egui::Rect::from_center_size(*at, egui::Vec2::splat(if hot { 11.0 } else { 8.0 })),
                        1.0,
                        visuals.extreme_bg_color,
                        egui::Stroke::new(1.5, visuals.strong_text_color()),
                        egui::StrokeKind::Inside,
                    );
                }
                let (lo, hi) = gc_blueprint::tidy::box_mm(outline, size);
                if l > 0 {
                painter.text(
                    handles[5] - egui::vec2(0.0, 8.0),
                    egui::Align2::CENTER_BOTTOM,
                    format!("{:.1} × {:.1} mm", hi[0] - lo[0], hi[1] - lo[1]),
                    egui::FontId::proportional(12.0),
                    visuals.strong_text_color(),
                );
                }
            }
            if locked[l] {
                // A small padlock on a locked shape.
                let n = points.len().max(1) as f32;
                let c = (points.iter().fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2()) / n).to_pos2() + egui::vec2(0.0, 14.0);
                let grey = egui::Color32::from_gray(190);
                painter.circle_stroke(c + egui::vec2(0.0, -3.0), 3.5, egui::Stroke::new(1.5, grey));
                painter.rect_filled(egui::Rect::from_center_size(c + egui::vec2(0.0, 2.0), egui::vec2(11.0, 8.0)), 1.5, grey);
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
        // Measurements for what is selected.
        let things = session.picked();
        if things.first().is_some_and(|t| t.view() == view) {
            let dim = egui::Stroke::new(1.0, visuals.strong_text_color());
            let font = egui::FontId::proportional(12.0);
            let at = |m: [f32; 2]| to_screen([m[0] / size[0], m[1] / size[1]]);
            let label = |pos: egui::Pos2, text: String| {
                let galley =
                    painter.layout_no_wrap(text, font.clone(), visuals.strong_text_color());
                let rect = egui::Rect::from_center_size(pos, galley.size() + egui::vec2(8.0, 4.0));
                painter.rect_filled(rect, 3.0, visuals.extreme_bg_color.gamma_multiply(0.9));
                painter.galley(
                    rect.min + egui::vec2(4.0, 2.0),
                    galley,
                    visuals.strong_text_color(),
                );
            };
            let positions: Vec<[f32; 2]> = things
                .iter()
                .filter_map(|t| thing_pos(&session.bp, *t))
                .collect();
            match positions[..] {
                [a, b] => {
                    let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                    painter.line_segment([at(a), at(b)], dim);
                    painter.circle_filled(at(a), 3.0, dim.color);
                    painter.circle_filled(at(b), 3.0, dim.color);
                    label(at(a) + (at(b) - at(a)) * 0.5, format!("{d:.1} mm"));
                }
                [a] => {
                    let faint =
                        egui::Stroke::new(1.0, visuals.strong_text_color().gamma_multiply(0.5));
                    painter.line_segment([at([0.0, a[1]]), at(a)], faint);
                    painter.line_segment([at([a[0], 0.0]), at(a)], faint);
                    label(at([a[0] / 2.0, a[1]]), format!("{:.1}", a[0]));
                    label(at([a[0], a[1] / 2.0]), format!("{:.1}", a[1]));
                }
                _ => {}
            }
        }
        if let (Some((_, _, p)), true) = (hover_edge, response.hovered()) {
            painter.circle_stroke(
                to_screen(p),
                4.0,
                egui::Stroke::new(1.0, visuals.strong_text_color()),
            );
        }
        for at in &measure_marks {
            painter.circle_stroke(*at, 7.0, egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 170, 40)));
        }
        // The distance to type, right on the line between the two.
        let ends: Vec<egui::Pos2> = session
            .measure
            .iter()
            .filter(|t| t.view() == view)
            .filter_map(|t| thing_pos(&session.bp, *t))
            .map(|p| to_screen([p[0] / size[0], p[1] / size[1]]))
            .collect();
        if let (true, [a, b]) = (measuring, &ends[..]) {
            let middle = *a + (*b - *a) * 0.5;
            let mut apply = false;
            let mut cancel = false;
            let before = session.measure_way;
            egui::Area::new(egui::Id::unique("bp-measure-field"))
                .order(egui::Order::Foreground)
                .fixed_pos(middle + egui::vec2(-70.0, 12.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let field = ui.add(
                                egui::TextEdit::singleline(&mut session.measure_text)
                                    .desired_width(56.0),
                            );
                            ui.label("mm");
                            for (way, icon, tip) in [
                                (0, "measure", "Straight from one to the other"),
                                (1, "align-h", "Only across, left to right"),
                                (2, "align-v", "Only up and down"),
                            ] {
                                if icons::selectable_named(ui, session.measure_way == way, icon, tip)
                                    .clicked()
                                {
                                    session.measure_way = way;
                                }
                            }
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            apply = enter && (field.lost_focus() || field.has_focus());
                            if !field.has_focus() && !apply && !cancel && !ui.ctx().egui_wants_keyboard_input() {
                                field.request_focus();
                            }
                        });
                    });
                });
            if session.measure_way != before {
                session.measure_text = session
                    .measured()
                    .map_or(String::new(), |d| format!("{d:.1}"));
            }
            if cancel {
                session.measure.clear();
            } else if apply {
                match session.measure_text.trim().replace(',', ".").parse::<f32>() {
                    Ok(wanted) if session.set_measured(wanted) => session.measure.clear(),
                    _ => {
                        session.pending_error =
                            Some("Type the distance as a number, for example 12.5".into())
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gc_blueprint::tidy;

    /// A copied hole is pasted as a hole of the same size, also in another
    /// drawing, and undo takes it away again.
    #[test]
    fn the_corners_and_edges_of_a_block_are_found() {
        let bp = Blueprint { width: 40.0, depth: 30.0, height: 20.0, ..Blueprint::default() };
        let mesh = gc_blueprint::build(&bp, 0.5);
        // Near the top front right corner: that corner, and edge points.
        let found = sharp_near(&mesh, glam::Vec3::new(39.0, 1.0, 20.0), 3.0);
        let corner = found.iter().filter(|f| f.1).map(|f| f.0).min_by(|a, b| {
            a.distance(glam::Vec3::new(40.0, 0.0, 20.0)).total_cmp(&b.distance(glam::Vec3::new(40.0, 0.0, 20.0)))
        });
        assert!(corner.is_some_and(|c| c.distance(glam::Vec3::new(40.0, 0.0, 20.0)) < 0.4), "{corner:?}");
        assert!(found.iter().any(|f| !f.1));
        // In the middle of the top there is nothing sharp.
        assert!(sharp_near(&mesh, glam::Vec3::new(20.0, 15.0, 20.0), 3.0).is_empty());
    }

    /// (How long the ruler's mark takes on a big, finely built part.)
    #[test]
    fn the_ruler_mark_is_quick_on_a_big_part() {
        let bp = Blueprint { width: 200.0, depth: 200.0, height: 200.0, ..Blueprint::default() };
        let mut session = Session::new(bp.clone(), "block".to_string());
        session.mesh = gc_blueprint::build(&bp, gc_blueprint::auto_cell(&bp));
        let bed = crate::app::Bed { min: [0.0, 0.0], max: [200.0, 200.0], height: 250.0 };
        let began = std::time::Instant::now();
        let (hit, _) = ray_hit(&session, &bed, glam::Vec3::new(199.0, -50.0, 199.0), glam::Vec3::Y).unwrap();
        let found = sharp_near(&session.mesh, hit, 12.0);
        let took = began.elapsed();
        eprintln!("{} triangles, {} sharp points, {:?}", session.mesh.triangles.len(), found.len(), took);
        assert!(took.as_millis() < 250, "{took:?}");
    }

    #[test]
    fn a_group_is_turned_and_made_bigger_about_its_middle() {
        let bp = Blueprint { width: 100.0, depth: 100.0, height: 5.0, ..Blueprint::default() };
        let mut session = Session::new(bp, "plate".to_string());
        let square = |x: f32, y: f32| vec![[x, y], [x + 0.1, y], [x + 0.1, y + 0.1], [x, y + 0.1]];
        // Two 10 mm squares side by side, 20 mm apart, around the middle.
        session.bp.shape_mut(View::Top).loops.extend([square(0.3, 0.45), square(0.6, 0.45)]);
        let first = session.bp.shape(View::Top).loops.len() - 2;
        session.group = (View::Top, vec![first, first + 1]);
        let middle = |session: &Session, l: usize| {
            let o = &session.bp.shape(View::Top).loops[l];
            [o.iter().map(|p| p[0]).sum::<f32>() / 4.0 * 100.0, o.iter().map(|p| p[1]).sum::<f32>() / 4.0 * 100.0]
        };
        // A quarter turn to the left: one above the other, the first below.
        assert!(session.turn_group(90.0, 1.0));
        let (a, b) = (middle(&session, first), middle(&session, first + 1));
        assert!((a[0] - 50.0).abs() < 0.01 && (a[1] - 35.0).abs() < 0.01, "{a:?}");
        assert!((b[0] - 50.0).abs() < 0.01 && (b[1] - 65.0).abs() < 0.01, "{b:?}");
        // Twice as big: twice as far from the middle of the group.
        assert!(session.turn_group(0.0, 2.0));
        let a = middle(&session, first);
        assert!((a[1] - 20.0).abs() < 0.01, "{a:?}");
        // Five times as big does not fit: nothing changes.
        assert!(!session.turn_group(0.0, 5.0));
        assert_eq!(middle(&session, first), a);
        // And it is one step to undo.
        session.undo();
        assert!((middle(&session, first)[1] - 35.0).abs() < 0.01);
    }

    #[test]
    fn the_shape_under_a_place_is_found() {
        let mut bp = Blueprint { width: 100.0, depth: 100.0, height: 5.0, ..Blueprint::default() };
        let square = |x: f32, y: f32, s: f32| vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
        // A big hole with a small one inside it.
        bp.shape_mut(View::Top).loops.extend([square(0.2, 0.2, 0.4), square(0.3, 0.3, 0.1)]);
        let first = bp.shape(View::Top).loops.len() - 2;
        assert_eq!(shape_under(&bp, View::Top, [50.0, 50.0]), Some(first));
        assert_eq!(shape_under(&bp, View::Top, [35.0, 35.0]), Some(first + 1));
        // On the wall of the big hole (its line), just outside it.
        assert_eq!(shape_under(&bp, View::Top, [19.6, 50.0]), Some(first));
        assert_eq!(shape_under(&bp, View::Top, [10.0, 10.0]), None);
    }

    #[test]
    fn shapes_kept_together_stay_so_when_another_goes() {
        let bp = Blueprint { width: 100.0, depth: 100.0, height: 5.0, ..Blueprint::default() };
        let mut session = Session::new(bp, "plate".to_string());
        let square = |x: f32| vec![[x, 0.4], [x + 0.1, 0.4], [x + 0.1, 0.5], [x, 0.5]];
        session.bp.shape_mut(View::Top).loops.extend([square(0.1), square(0.3), square(0.5)]);
        let first = session.bp.shape(View::Top).loops.len() - 3;
        // A bump as well, kept together with the last two holes.
        session.bp.details.push(Detail {
            outline: square(0.7),
            raise: 2.0,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: Some(View::Top),
        });
        let bump = session.bp.shape(View::Top).loops.len();
        session.group = (View::Top, vec![first + 1, first + 2, bump]);
        session.keep_together(true);
        assert!(session.is_kept());
        assert_eq!(kept_together(&session.bp, View::Top, first + 2), vec![first + 1, first + 2, bump]);
        assert!(kept_together(&session.bp, View::Top, first).is_empty());
        // The first hole goes: the others are one earlier, still together.
        session.outline = Some((View::Top, first));
        session.delete_outline();
        assert_eq!(kept_together(&session.bp, View::Top, first), vec![first, first + 1, bump - 1]);
        // It is saved with the part and comes back.
        let again = gc_blueprint::extract(gc_blueprint::embed(&session.bp).as_bytes()).unwrap();
        assert_eq!(kept_together(&again, View::Top, first), vec![first, first + 1, bump - 1]);
        // Let go: each on its own.
        session.group = (View::Top, vec![first, first + 1, bump - 1]);
        session.keep_together(false);
        assert!(kept_together(&session.bp, View::Top, first).is_empty());
        assert!(session.bp.hole_groups.is_empty());
    }

    #[test]
    fn a_locked_shape_stays_locked_when_another_goes() {
        let bp = Blueprint { width: 100.0, depth: 100.0, height: 5.0, ..Blueprint::default() };
        let mut session = Session::new(bp, "plate".to_string());
        let square = |x: f32| vec![[x, 0.4], [x + 0.1, 0.4], [x + 0.1, 0.5], [x, 0.5]];
        session.bp.shape_mut(View::Top).loops.extend([square(0.1), square(0.3)]);
        let first = session.bp.shape(View::Top).loops.len() - 2;
        assert!(!session.lock_selected());
        session.outline = Some((View::Top, first + 1));
        assert!(session.lock_selected());
        assert!(session.outline.is_none() && is_locked(&session.bp, View::Top, first + 1));
        session.outline = Some((View::Top, first));
        session.delete_outline();
        assert!(is_locked(&session.bp, View::Top, first));
        let again = gc_blueprint::extract(gc_blueprint::embed(&session.bp).as_bytes()).unwrap();
        assert!(is_locked(&again, View::Top, first));
        session.unlock_all();
        assert!(!session.any_locked() && !is_locked(&session.bp, View::Top, first));
    }

    #[test]
    fn a_click_lands_on_what_look_inside_shows() {
        let bp = Blueprint { width: 40.0, depth: 30.0, height: 20.0, ..Blueprint::default() };
        let mut session = Session::new(bp.clone(), "block".to_string());
        session.mesh = gc_blueprint::build(&bp, 0.5);
        let bed = crate::app::Bed { min: [0.0, 0.0], max: [40.0, 30.0], height: 100.0 };
        let (eye, toward) = (glam::Vec3::new(20.0, -50.0, 10.0), glam::Vec3::Y);
        // The whole block: its front face.
        let (hit, _) = ray_hit(&session, &bed, eye, toward).unwrap();
        assert!(hit.y.abs() < 0.3, "{hit}");
        // The front half cut away: the cut face, half way back.
        session.opened = Some(gc_blueprint::build_cut(&bp, 0.5, Some((1, 15.0, false))));
        let (hit, normal) = ray_hit(&session, &bed, eye, toward).unwrap();
        assert!((hit.y - 15.0).abs() < 0.3 && normal.y < -0.9, "{hit} {normal}");
        // Working out where things stand still uses the whole part.
        let (hit, ..) = hit_whole(&session, &bed, eye, toward).unwrap();
        assert!(hit.y.abs() < 0.3, "{hit}");
    }

    #[test]
    fn a_shape_is_drawn_in_the_dragged_box() {
        let same = |got: ([f32; 2], [f32; 2]), want: [f32; 4]| {
            let got = [got.0[0], got.0[1], got.1[0], got.1[1]];
            assert!(
                got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3),
                "{got:?} is not {want:?}"
            );
        };
        let size = [100.0, 50.0];
        same(
            Session::drawn_box(size, [0.2, 0.2], [0.5, 0.6], false, false),
            [20.0, 10.0, 50.0, 30.0],
        );
        // Shift: as high as wide. Dragging up and to the left works too.
        same(
            Session::drawn_box(size, [0.5, 0.6], [0.2, 0.4], true, false),
            [20.0, 0.0, 50.0, 30.0],
        );
        // Alt: around the first point.
        same(
            Session::drawn_box(size, [0.5, 0.5], [0.6, 0.6], false, true),
            [40.0, 20.0, 60.0, 30.0],
        );
    }

    #[test]
    fn the_measure_tool_sets_the_distance_between_two_holes() {
        let mut bp = Blueprint {
            width: 100.0,
            depth: 10.0,
            height: 60.0,
            ..Blueprint::default()
        };
        let size = bp.view_size(View::Front);
        for x in [20.0, 50.0] {
            bp.shape_mut(View::Front)
                .loops
                .push(gc_blueprint::tidy::circle_at([x, 30.0], 4.0, size));
        }
        let mut s = Session::new(bp, "t".into());
        s.tool = Tool::Measure;
        s.measure = vec![Thing::Outline(View::Front, 1), Thing::Outline(View::Front, 2)];
        assert!((s.measured().unwrap() - 30.0).abs() < 0.05);
        assert!(s.set_measured(45.0));
        // The second hole moved, the first one stayed.
        let first = thing_pos(&s.bp, s.measure[0]).unwrap();
        let second = thing_pos(&s.bp, s.measure[1]).unwrap();
        assert!((first[0] - 20.0).abs() < 0.05, "{first:?}");
        assert!((second[0] - 65.0).abs() < 0.05, "{second:?}");
        assert!((second[1] - 30.0).abs() < 0.05);
        s.undo();
        assert!((s.measured().unwrap() - 30.0).abs() < 0.05);
    }

    #[test]
    fn a_hole_is_extruded_and_made_a_hole_again() {
        let mut bp = Blueprint {
            width: 100.0,
            depth: 10.0,
            height: 60.0,
            ..Blueprint::default()
        };
        let size = bp.view_size(View::Front);
        bp.shape_mut(View::Front)
            .loops
            .push(gc_blueprint::tidy::circle_at([30.0, 30.0], 5.0, size));
        let mut s = Session::new(bp, "t".into());
        s.outline = Some((View::Front, 1));
        assert_eq!(s.extrusion(), None);
        s.extrude_selected(4.0).unwrap();
        assert_eq!(s.bp.shape(View::Front).loops.len(), 1);
        assert_eq!(s.bp.details.len(), 1);
        assert_eq!(s.bp.details[0].view, Some(View::Front));
        assert_eq!(s.extrusion(), Some(4.0));
        // Changing the height keeps it one shape.
        s.extrude_selected(-2.0).unwrap();
        assert_eq!((s.bp.details.len(), s.extrusion()), (1, Some(-2.0)));
        s.make_hole_again();
        assert!(s.bp.details.is_empty());
        assert_eq!(s.bp.shape(View::Front).loops.len(), 2);
        assert_eq!(s.outline, Some((View::Front, 1)));
    }

    #[test]
    fn a_shape_is_rounded_by_its_ring_and_resized_by_its_box() {
        use gc_blueprint::corners;
        let mut session = Session::new(Blueprint::default(), "test".into());
        let view = View::Front;
        session.shown = view;
        let size = session.bp.view_size(view);
        let l = session.add_outline(view, tidy::basic(tidy::Basic::Box, [10.0, 10.0], [30.0, 20.0], size));
        session.outline = Some((view, l));
        // The ring of the corner at (10, 10), pulled 3 mm in along both
        // sides: all four corners become 3 mm round.
        assert!(session.pull(ROUND, [13.0, 13.0], false, false, 0.0));
        let points = session.bp.shape(view).loops[l].clone();
        let nodes = corners::nodes(&points, size);
        assert_eq!(nodes.len(), 4, "still four corners");
        assert!(nodes.iter().all(|n| (n.radius - 3.0).abs() < 0.06), "{nodes:?}");
        assert!(points.len() > 20, "drawn with short lines");
        // The handle in the middle of the right side, pulled to 50 mm:
        // twice as wide, and the corners are as round as they were.
        assert!(session.pull(BOX + 3, [50.0, 15.0], false, false, 0.0));
        let points = session.bp.shape(view).loops[l].clone();
        let (lo, hi) = tidy::box_mm(&points, size);
        assert!((lo[0] - 10.0).abs() < 0.02 && (hi[0] - 50.0).abs() < 0.02, "{lo:?} {hi:?}");
        assert!((hi[1] - lo[1] - 10.0).abs() < 0.02);
        let nodes = corners::nodes(&points, size);
        assert!(nodes.len() == 4 && nodes.iter().all(|n| (n.radius - 3.0).abs() < 0.06));
        // A corner handle with Shift keeps the proportions.
        assert!(session.pull(BOX + 4, [90.0, 16.0], true, false, 0.0));
        let (lo, hi) = tidy::box_mm(&session.bp.shape(view).loops[l], size);
        assert!(((hi[0] - lo[0]) / (hi[1] - lo[1]) - 4.0).abs() < 0.02, "{lo:?} {hi:?}");
        // One corner alone (Alt), then one corner moved: still four corners.
        assert!(session.pull(ROUND, [lo[0] + 1.0, lo[1] + 1.0], false, true, 0.0));
        let nodes = corners::nodes(&session.bp.shape(view).loops[l], size);
        assert_eq!(nodes.iter().filter(|n| (n.radius - 1.0).abs() < 0.06).count(), 1, "{nodes:?}");
        assert!(session.pull(CORNER + 2, [hi[0] + 5.0, hi[1] + 5.0], false, false, 0.0));
        assert_eq!(corners::nodes(&session.bp.shape(view).loops[l], size).len(), 4);
        // And all sharp again with the number.
        assert!(session.round_selected(0.0));
        assert_eq!(session.bp.shape(view).loops[l].len(), 4);
    }

    #[test]
    fn a_shape_added_while_looking_back_goes_in_there() {
        let mut session = super::examples::make("lamp foot").unwrap();
        let all = session.bp.details.len();
        assert!(all >= 4);
        // Not looking back: nothing moves.
        let mut bump = session.bp.details[0].clone();
        bump.raise = 1.25;
        session.bp.details.push(bump.clone());
        assert!(!session.place_added(all));
        session.bp.details.pop();
        // Looking back to after step 2: the new one becomes step 3 and is shown.
        session.upto = Some(2);
        session.bp.details.push(bump);
        assert!(session.place_added(all));
        assert_eq!(session.bp.details.len(), all + 1);
        assert_eq!(session.bp.details[2].raise, 1.25);
        assert_eq!(session.upto, Some(3));
        // An edit that adds nothing moves nothing.
        assert!(!session.place_added(all + 1));
    }

    #[test]
    fn a_typed_size_does_not_stretch_a_hole_and_a_moved_shape_catches_on_guides() {
        let mut old = Blueprint::default();
        let size = old.view_size(View::Top);
        old.top.loops.push(tidy::circle_at([20.0, 10.0], 3.0, size));
        let mut now = old.clone();
        now.width = 120.0;
        let new = unstretched(&old, &now).expect("only the size changed");
        let (c, r) = tidy::as_circle(&new.top.loops[1], new.view_size(View::Top)).expect("a circle");
        assert!((r - 3.0).abs() < 0.01 && (c[0] - 20.0).abs() < 0.01);
        assert_eq!(new.width, 120.0);
        // Something else changed as well: left alone.
        now.top.loops.pop();
        assert!(unstretched(&old, &now).is_none());
        assert!(unstretched(&old, &old).is_none());

        // The middle (0.48) catches on the middle of the drawing.
        let (pull, line) = caught([0.4, 0.48, 0.56], &[0.0, 0.5, 1.0], 0.03).unwrap();
        assert!((pull - 0.02).abs() < 1e-6 && line == 0.5);
        assert!(caught([0.2, 0.3, 0.4], &[0.0, 0.5, 1.0], 0.03).is_none());
    }

    #[test]
    fn a_hole_is_copied_and_pasted() {
        let mut session = Session::new(Blueprint::default(), "test".into());
        let view = View::Front;
        session.shown = view;
        let size = session.bp.view_size(view);
        session
            .bp
            .shape_mut(view)
            .loops
            .push(tidy::circle_at([20.0, 20.0], 4.0, size));
        assert!(!session.paste_outline(), "nothing copied yet");
        session.outline = Some((view, 1));
        assert!(session.copy_outline());
        assert!(session.paste_outline());
        let loops = &session.bp.shape(view).loops;
        assert_eq!(loops.len(), 3);
        let (c, r) = tidy::as_circle(&loops[2], size).expect("the copy is a circle");
        assert!((r - 4.0).abs() < 0.01);
        assert!((c[0] - 20.0).abs() > 0.4, "the copy lies beside the first");
        assert_eq!(session.outline, Some((view, 2)));

        session.shown = View::Top;
        assert!(session.paste_outline());
        let top = session.bp.view_size(View::Top);
        let pasted = session.bp.shape(View::Top).loops.last().unwrap();
        let (_, r) = tidy::as_circle(pasted, top).expect("a circle in the other drawing");
        assert!((r - 4.0).abs() < 0.01);

        session.undo();
        session.undo();
        assert_eq!(session.bp.shape(View::Front).loops.len(), 2);
    }
}
