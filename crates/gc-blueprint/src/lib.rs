//! Blueprints: a part described by three flat drawings (front, side, top)
//! and three sizes. A photo is traced into the front drawing; the solid is
//! whatever fits inside all three drawings at once, or the front drawing
//! turned around its middle like on a lathe.
//!
//! Everything in a drawing is a point that can be moved, so the model stays
//! simple enough to change by hand.

mod embed;
mod solid;
pub mod combine;
pub mod corners;
pub mod fit;
pub mod import;
mod objects;
pub mod sheet;
pub mod text;
pub mod tidy;
mod trace;

use serde::{Deserialize, Serialize};

pub use embed::{embed, extract, strip};
pub use solid::{auto_cell, build, build_cut, Mesh, stand_on};
pub use trace::{trace, trace_painted, TraceOptions, Traced};

pub type Point = [f32; 2];

/// A flat drawing: closed outlines with points in 0..=1 across the view
/// (x to the right, y up). The first outline is the outside; the others
/// are holes. A point is inside when it is inside an odd number of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub loops: Vec<Vec<Point>>,
}

impl Shape {
    pub fn rectangle() -> Self {
        Shape {
            loops: vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]],
        }
    }

    pub fn ellipse() -> Self {
        let n = 48;
        let outline = (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]
            })
            .collect();
        Shape {
            loops: vec![outline],
        }
    }

    /// A rectangle with rounded corners; `radius` is a fraction of the
    /// view (0..=0.5).
    pub fn rounded(radius: f32) -> Self {
        let r = radius.clamp(0.01, 0.5);
        let per_corner = 8;
        let mut outline = Vec::new();
        for (corner, (cx, cy)) in [(1.0 - r, 1.0 - r), (r, 1.0 - r), (r, r), (1.0 - r, r)]
            .into_iter()
            .enumerate()
        {
            for i in 0..=per_corner {
                let a =
                    (corner as f32 + i as f32 / per_corner as f32) * std::f32::consts::FRAC_PI_2;
                outline.push([cx + r * a.cos(), cy + r * a.sin()]);
            }
        }
        Shape {
            loops: vec![outline],
        }
    }

    /// The left half mirrored onto the right, for parts that should be
    /// exactly symmetric.
    pub fn mirrored(&self) -> Self {
        let mut loops = Vec::new();
        for outline in &self.loops {
            let left = clip_left(outline);
            if left.len() < 2 {
                continue;
            }
            let mut full = left.clone();
            full.extend(left.iter().rev().map(|p| [1.0 - p[0], p[1]]));
            full.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5);
            if full.len() >= 3 {
                loops.push(full);
            }
        }
        if loops.is_empty() {
            self.clone()
        } else {
            Shape { loops }
        }
    }

    pub fn point_count(&self) -> usize {
        self.loops.iter().map(Vec::len).sum()
    }

    pub fn contains(&self, p: Point) -> bool {
        let mut inside = false;
        for outline in &self.loops {
            let n = outline.len();
            for i in 0..n {
                let (a, b) = (outline[i], outline[(i + 1) % n]);
                if (a[1] > p[1]) != (b[1] > p[1])
                    && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// Stretch the drawing so its outside outline touches all four edges
    /// of the view again.
    pub fn fit_to_view(&mut self) {
        let Some(outer) = self.loops.first() else {
            return;
        };
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in outer {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if hi[0] - lo[0] < 1e-4 || hi[1] - lo[1] < 1e-4 {
            return;
        }
        for p in self.loops.iter_mut().flatten() {
            for k in 0..2 {
                p[k] = (p[k] - lo[k]) / (hi[k] - lo[k]);
            }
        }
    }
}

/// The part of a closed outline with x <= 0.5, as an open run of points
/// from its top crossing of the middle line to its bottom crossing.
fn clip_left(outline: &[Point]) -> Vec<Point> {
    let n = outline.len();
    let mut runs: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    // Start at a point on the right so runs are not split by the seam.
    let Some(start) = (0..n).find(|&i| outline[i][0] > 0.5) else {
        return Vec::new();
    };
    for step in 0..=n {
        let a = outline[(start + step) % n];
        let b = outline[(start + step + 1) % n];
        if a[0] <= 0.5 {
            current.push(a);
        }
        if (a[0] <= 0.5) != (b[0] <= 0.5) {
            let t = (0.5 - a[0]) / (b[0] - a[0]);
            let cross = [0.5, a[1] + (b[1] - a[1]) * t];
            if a[0] <= 0.5 {
                current.push(cross);
                runs.push(std::mem::take(&mut current));
            } else {
                current.push(cross);
            }
        }
    }
    let mut longest = runs.into_iter().max_by_key(Vec::len).unwrap_or_default();
    // Top to bottom, so mirroring gives one closed outline.
    if longest.first().map(|p| p[1]) < longest.last().map(|p| p[1]) {
        longest.reverse();
    }
    longest
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    Front,
    Side,
    Top,
}

impl View {
    pub const ALL: [View; 3] = [View::Front, View::Side, View::Top];

    pub fn label(self) -> &'static str {
        match self {
            View::Front => "Front",
            View::Side => "Side",
            View::Top => "Top",
        }
    }
}

/// How the drawings become a solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Build {
    /// Everything that fits inside the front, side and top drawings.
    Views,
    /// The front drawing turned around its vertical middle line (a vase, a
    /// knob, a wheel). The side and top drawings are not used.
    Turned,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blueprint {
    /// Size in mm: X (left-right in the front view), Y (front-back), Z (up).
    pub width: f32,
    pub depth: f32,
    pub height: f32,
    pub front: Shape,
    pub side: Shape,
    pub top: Shape,
    pub build: Build,
    /// Details standing out of (or sunk into) the face that `detail_view`
    /// looks at: camera bumps, buttons, pockets.
    #[serde(default)]
    pub details: Vec<Detail>,
    #[serde(default = "default_detail_view")]
    pub detail_view: View,
    /// A body from an STL file, in place of the plain block.
    #[serde(default)]
    pub body: Option<import::Body>,
    /// Round every outer edge of the part by this many mm (0: sharp).
    /// The face it stands on stays flat, and walls too thin for it keep
    /// their sharp edges.
    #[serde(default)]
    pub edge: f32,
    /// The edges are cut flat (a chamfer) instead of rounded. Upright
    /// corners are still rounded.
    #[serde(default)]
    pub edge_flat: bool,
    /// Fill every inside corner with a round of this many mm (0: sharp),
    /// the way a milling cutter or a fillet weld leaves it. Stronger.
    #[serde(default)]
    pub inner: f32,
    /// Hollow the part, leaving walls this thick (0: solid).
    #[serde(default)]
    pub shell: f32,
    /// The hollow is open at the top, like a box, instead of closed.
    #[serde(default)]
    pub shell_open: bool,
    /// Holes drawn with the pen: the drawing, and the corners with their
    /// curve handles as in `More::pen`. Found again by their shape, so
    /// the handles of such a hole can be pulled later.
    #[serde(default)]
    pub curves: Vec<(View, Vec<[f32; 4]>)>,
    /// Other parts shown with this one, to see how they go together.
    /// They are not part of it: not saved as STL, not printed.
    #[serde(default)]
    pub with: Vec<Other>,
    /// Holes that are kept together (selected and moved as one): the
    /// drawing, which of its outlines, and the number of the group. Bumps
    /// and pockets carry theirs in `More::group`.
    #[serde(default)]
    pub hole_groups: Vec<(View, usize, u32)>,
    /// Holes that are locked: seen, but the mouse goes past them. Bumps
    /// and pockets carry theirs in `More::locked`.
    #[serde(default)]
    pub hole_locks: Vec<(View, usize)>,
    /// What this object is called among the objects of its project.
    #[serde(default)]
    pub name: String,
    /// The how-manieth object of the project it was made as: the tabs
    /// stay in that order.
    #[serde(default)]
    pub made: u32,
    /// Print only the object being drawn, not all objects of the project.
    #[serde(default)]
    pub print_one: bool,
    /// The other objects of the project, each with its own drawings.
    /// Each is shown with this one through an entry in `with` whose
    /// file is `OBJECT` followed by its name.
    #[serde(default)]
    pub objects: Vec<Object>,
}

/// How the file of an `Other` begins when it is an object of the project.
pub const OBJECT: &str = "object:";

/// Another object of the same project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    pub bp: Box<Blueprint>,
}

/// Another part shown with this one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Other {
    /// Its file: G-code with a drawing inside, STL or STEP.
    pub file: String,
    /// Where the lowest, leftmost, nearest corner of the room it takes
    /// is, in mm from that corner of this part's block.
    pub at: [f32; 3],
    /// Turned round, in degrees, seen from above.
    #[serde(default)]
    pub turn: f32,
    /// Turned upside down, like a lid.
    #[serde(default)]
    pub over: bool,
    /// Kept in place when this part changes, for right, back and up:
    /// 0 free; 1 even with the left / front / standing on top; 2 even
    /// with the right / back / hanging underneath; 3 in the middle /
    /// level with the underside; 4 its middle on round hole `hole`.
    #[serde(default)]
    pub stay: [u8; 3],
    /// Which round hole or boss of the top drawing, counted from 0.
    #[serde(default)]
    pub hole: u32,
    /// Tipped over, in degrees: towards the front, and to the right. So
    /// it can stand square on a slope.
    #[serde(default)]
    pub tip: [f32; 2],
    /// It can slide: how far, in mm to the right, to the back and up.
    #[serde(default)]
    pub slide: [f32; 3],
    /// It can swing on a hinge: 0 no; the hinge pin lies 1 left to right,
    /// 2 front to back, 3 upright.
    #[serde(default)]
    pub hinge: u8,
    /// A place on the hinge pin, in mm from this part's block corner.
    #[serde(default)]
    pub pivot: [f32; 3],
    /// How far it swings open, in degrees.
    #[serde(default)]
    pub swing: f32,
    /// How far along its slide and swing it is shown: 0 home, 1 all the way.
    #[serde(default)]
    pub pose: f32,
    /// It rides on another of the parts shown (counted from 1; 0: none):
    /// when that one slides or swings, this one goes with it.
    #[serde(default)]
    pub rides: u32,
}

impl Other {
    /// A part at `at` that is not turned, kept or moving.
    pub fn new(file: String, at: [f32; 3]) -> Self {
        Other { file, at, turn: 0.0, over: false, stay: [0; 3], hole: 0, tip: [0.0; 2], slide: [0.0; 3], hinge: 0, pivot: [0.0; 3], swing: 0.0, pose: 0.0, rides: 0 }
    }

    pub fn moves(&self) -> bool {
        self.slide != [0.0; 3] || (self.hinge != 0 && self.swing != 0.0)
    }
}

fn default_detail_view() -> View {
    View::Top
}

/// The less common options of a bump or pocket.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct More {
    /// Switched off: kept in the drawing, left out of the part.
    #[serde(default)]
    pub off: bool,
    /// Its own edge rounded by this many mm: the top edge of a bump, the
    /// edge around the floor of a pocket.
    #[serde(default)]
    pub round: f32,
    /// A second outline it changes into along its height or depth (a
    /// loft): what the top of a bump or the floor of a pocket looks like.
    /// Given in the box around the outline (see `tidy::within`), so it
    /// moves, grows and is copied along with it.
    #[serde(default)]
    pub top: Vec<Point>,
    /// Not filled: a round bar of this many mm thick that follows the
    /// outline (a sweep). `raise` is how high the middle of the bar lies
    /// above the face; at or below the face it is a groove instead.
    #[serde(default)]
    pub sweep: f32,
    /// Leaning: degrees across and up in its drawing that it shifts for
    /// every mm it goes out of (or into) the face. A hole drilled at an
    /// angle, a leaning post.
    #[serde(default)]
    pub lean: [f32; 2],
    /// Tilted: its whole drawing plane is turned by these degrees about
    /// the middle of its outline (to the right, and upwards). Unlike
    /// `lean` it stays true to shape: a tilted hole is round across its
    /// own axis and its floor is square to it, as if drawn on a slanted
    /// plane.
    #[serde(default)]
    pub tilt: [f32; 2],
    /// Its drawing plane lies this many mm below the face it is drawn
    /// on (inside the part): where a sloping surface under it is. Less
    /// than nothing is above the face: on top of a bump.
    #[serde(default)]
    pub sink: f32,
    /// The bar of a sweep is this many mm high (out of the face) where
    /// `sweep` is how wide it is: a flat band, a wall along the line.
    /// Nothing: as high as it is wide.
    #[serde(default)]
    pub sweep_tall: f32,
    /// The cross-section of the bar of a sweep, as an outline in 0..1 of
    /// its thickness (from the inside of the line to the outside) and of
    /// its height (from low to high). Empty: round or square.
    #[serde(default)]
    pub profile: Vec<Point>,
    /// The bar of a sweep climbs this many mm for every time round the
    /// outline (a screw thread, a spring, a spiral ramp)...
    #[serde(default)]
    pub climb: f32,
    /// ...and goes round this many times (nothing: once).
    #[serde(default)]
    pub turns: f32,
    /// The line of a sweep is open: the bar does not go back from the
    /// last point to the first (a hook, a handle, a stroke of writing).
    #[serde(default)]
    pub open: bool,
    /// It follows the surface of the part under it instead of the flat
    /// face: a bump of even height on a dome, an engraving of even depth
    /// in a curved top, a bar that runs over a hill.
    #[serde(default)]
    pub drape: bool,
    /// For a bar drawn from above: how high its middle lies along the
    /// width of the part, as points (share of the width, mm above the
    /// underside), taken from a line drawn in the front drawing. Its path
    /// through space is then given by two drawings. Empty: level.
    #[serde(default)]
    pub rise: Vec<Point>,
    /// Lettering: the text this outline was made from, so it can be
    /// typed again. Empty for any other shape.
    #[serde(default)]
    pub words: String,
    /// Lettering: the font file it was made with (empty: the usual one).
    #[serde(default)]
    pub font: String,
    /// Kept together with the other shapes that have this number (0: on
    /// its own).
    #[serde(default)]
    pub group: u32,
    /// Locked: seen, but the mouse goes past it.
    #[serde(default)]
    pub locked: bool,
    /// Drawn with the pen: its corners with their curve handles, as
    /// (across, up, handle across, handle up) in 0..1 of the drawing. The
    /// outline is made from these, so the handles can be pulled again.
    #[serde(default)]
    pub pen: Vec<[f32; 4]>,
    /// The bar of a sweep is square instead of round.
    #[serde(default)]
    pub sweep_square: bool,
    /// A third outline for a loft, passed halfway up (or down): given
    /// like `top`, in the box around the outline.
    #[serde(default)]
    pub mid: Vec<Point>,
    /// A shape in the front or side drawing placed this many mm higher
    /// than it is drawn: above the block, on the side of a tall bump.
    #[serde(default)]
    pub up: f32,
    /// Not a bump or pocket at all: the edges of the part itself that lie
    /// inside this shape are rounded by this many mm (chosen edges).
    #[serde(default)]
    pub fillet: f32,
    /// A pocket that begins this many mm above the face: cut into the
    /// top of a bump that stands there (the inside of a cup).
    #[serde(default)]
    pub lift: f32,
}

impl More {
    /// For a mirrored copy: what it leans to and changes into, mirrored
    /// left to right (`x`) and/or bottom to top (`y`).
    pub fn flip(&mut self, x: bool, y: bool) {
        for (a, flip) in [x, y].into_iter().enumerate() {
            if flip {
                self.pen.clear();
                self.lean[a] = -self.lean[a];
                self.tilt[a] = -self.tilt[a];
                for p in &mut self.top {
                    p[a] = 1.0 - p[a];
                }
            }
        }
        if x != y {
            self.top.reverse();
        }
    }
}

/// A closed outline on one face that is raised (positive) or sunk
/// (negative) by `raise` mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    pub outline: Vec<Point>,
    pub raise: f32,
    /// Also on the opposite face (the back, the underside, the left).
    #[serde(default)]
    pub both: bool,
    /// On the opposite face only.
    #[serde(default)]
    pub far: bool,
    /// A pocket normally only takes material away. With this it instead
    /// leaves material standing up to its level, inside a deeper pocket
    /// made before it: a post, a rib or a divider.
    #[serde(default)]
    pub pin: bool,
    /// A pocket that begins this many mm below the face instead of at it:
    /// a hole in the middle of the part that leaves the outer wall whole.
    #[serde(default)]
    pub start: f32,
    /// Slanted sides, in degrees from straight: a bump gets narrower
    /// towards its top (a cone, a pyramid), a pocket towards its bottom
    /// (a countersink, a mould that lets go).
    #[serde(default)]
    pub slant: f32,
    /// The less common options.
    #[serde(default)]
    pub more: More,
    /// The drawing it is drawn in: its near face is the front (front
    /// drawing), the top (top drawing) or the right side (side drawing).
    /// None in older files: the blueprint's `detail_view`.
    #[serde(default)]
    pub view: Option<View>,
}

impl Blueprint {
    /// Hole `l` of a drawing is taken out: the holes after it are one
    /// earlier from now on, and the groups follow.
    pub fn remove_hole(&mut self, view: View, l: usize) -> Vec<Point> {
        self.hole_groups.retain(|g| !(g.0 == view && g.1 == l));
        for g in self.hole_groups.iter_mut().filter(|g| g.0 == view && g.1 > l) {
            g.1 -= 1;
        }
        self.hole_locks.retain(|g| !(g.0 == view && g.1 == l));
        for g in self.hole_locks.iter_mut().filter(|g| g.0 == view && g.1 > l) {
            g.1 -= 1;
        }
        self.shape_mut(view).loops.remove(l)
    }
}

impl Detail {
    /// On the face the drawing looks at, and on the one opposite it.
    pub fn faces(&self) -> (bool, bool) {
        (self.both || !self.far, self.both || self.far)
    }
}

impl Default for Blueprint {
    fn default() -> Self {
        Blueprint {
            width: 60.0,
            depth: 20.0,
            height: 40.0,
            front: Shape::rectangle(),
            side: Shape::rectangle(),
            top: Shape::rectangle(),
            build: Build::Views,
            details: Vec::new(),
            detail_view: View::Top,
            body: None,
            edge: 0.0,
            edge_flat: false,
            inner: 0.0,
            shell: 0.0,
            shell_open: false,
            curves: Vec::new(),
            with: Vec::new(),
            hole_groups: Vec::new(),
            hole_locks: Vec::new(),
            name: String::new(),
            made: 0,
            print_one: false,
            objects: Vec::new(),
        }
    }
}

impl Blueprint {
    /// The drawing a detail is drawn in.
    pub fn face_of(&self, detail: &Detail) -> View {
        detail.view.unwrap_or(self.detail_view)
    }

    /// Which of `details` are drawn in `view`, in order.
    pub fn details_in(&self, view: View) -> Vec<usize> {
        (0..self.details.len())
            .filter(|&i| self.face_of(&self.details[i]) == view)
            .collect()
    }

    pub fn shape(&self, view: View) -> &Shape {
        match view {
            View::Front => &self.front,
            View::Side => &self.side,
            View::Top => &self.top,
        }
    }

    pub fn shape_mut(&mut self, view: View) -> &mut Shape {
        match view {
            View::Front => &mut self.front,
            View::Side => &mut self.side,
            View::Top => &mut self.top,
        }
    }

    /// Width and height of a view in mm.
    pub fn view_size(&self, view: View) -> [f32; 2] {
        match view {
            View::Front => [self.width, self.height],
            View::Side => [self.depth, self.height],
            View::Top => [self.width, self.depth],
        }
    }

    /// Make a view `new` mm wide and high. Unlike typing a size, nothing
    /// is stretched: holes, bumps and pockets keep their own size and
    /// place, and the outside keeps its corners as round as they were.
    /// `from_low` says, per direction, that the part grows at its left or
    /// bottom side (what is drawn then stays put against the other side).
    pub fn resize_view(&mut self, view: View, new: [f32; 2], from_low: [bool; 2]) {
        // Which of width, depth and height each direction of a view is.
        let dims = |v: View| match v {
            View::Front => [0, 2],
            View::Top => [0, 1],
            View::Side => [1, 2],
        };
        let old = [self.width, self.depth, self.height];
        let mut now = old;
        let mut low = [false; 3];
        for a in 0..2 {
            now[dims(view)[a]] = new[a].clamp(1.0, 1000.0);
            low[dims(view)[a]] = from_low[a];
        }
        let moved = |p: Point, v: View| -> Point {
            let d = dims(v);
            let mut q = p;
            for a in 0..2 {
                let shift = if low[d[a]] { now[d[a]] - old[d[a]] } else { 0.0 };
                q[a] = ((p[a] * old[d[a]] + shift) / now[d[a]]).clamp(0.0, 1.0);
            }
            q
        };
        for v in [View::Front, View::Top, View::Side] {
            let d = dims(v);
            let (was, will) = ([old[d[0]], old[d[1]]], [now[d[0]], now[d[1]]]);
            if was == will {
                continue;
            }
            let shape = self.shape_mut(v);
            for (l, outline) in shape.loops.iter_mut().enumerate() {
                if l == 0 {
                    // The outside grows with the part, corner by corner.
                    let mut nodes = corners::nodes(outline, was);
                    for node in &mut nodes {
                        for a in 0..2 {
                            node.at[a] *= will[a] / was[a];
                        }
                    }
                    *outline = corners::outline(&nodes, will);
                } else {
                    for p in outline.iter_mut() {
                        *p = moved(*p, v);
                    }
                }
            }
        }
        for i in 0..self.details.len() {
            let v = self.face_of(&self.details[i]);
            for p in self.details[i].outline.iter_mut() {
                *p = moved(*p, v);
            }
        }
        (self.width, self.depth, self.height) = (now[0], now[1], now[2]);
    }

    /// Keep sizes and drawings within what can be built.
    pub fn sanitize(&mut self) {
        for size in [&mut self.width, &mut self.depth, &mut self.height] {
            *size = if size.is_finite() {
                size.clamp(1.0, 1000.0)
            } else {
                20.0
            };
        }
        if self.build == Build::Turned {
            self.depth = self.width;
        }
        self.details.retain(|d| d.outline.len() >= 3);
        for detail in &mut self.details {
            detail.raise = if detail.raise.is_finite() {
                detail.raise.clamp(-1000.0, 500.0)
            } else {
                0.0
            };
            for c in detail.outline.iter_mut().flatten() {
                *c = if c.is_finite() {
                    c.clamp(0.0, 1.0)
                } else {
                    0.5
                };
            }
        }
        if self.detail_view == View::Side {
            self.detail_view = View::Top;
        }
        for detail in &mut self.details {
            detail.view.get_or_insert(self.detail_view);
        }
        for view in View::ALL {
            let shape = self.shape_mut(view);
            shape.loops.retain(|l| l.len() >= 3);
            for p in shape.loops.iter_mut().flatten() {
                for c in p.iter_mut() {
                    *c = if c.is_finite() {
                        c.clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                }
            }
            if shape.loops.is_empty() {
                *shape = Shape::rectangle();
            }
        }
    }
}
