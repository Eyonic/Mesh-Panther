//! Features to solid. Every feature becomes a distance function (negative
//! inside the material); adding, cutting and intersecting are min and max
//! of those, so they cannot fail the way surface-based booleans can. The
//! function is then meshed with sharp edges kept (fidget's manifold dual
//! contouring) for the screen, STL and slicing.

pub mod sketch;

use std::f32::consts::FRAC_1_SQRT_2;

use fidget_core::context::Tree;
use fidget_core::render::CancelToken;
use fidget_jit::JitShape;
use fidget_mesh::{Octree, Settings};
use gc_model::{Axis, Body, Edge, Feature, Head, Op, Open, Pattern, Resolved};

pub use gc_blueprint::Mesh;
pub use sketch::{outline, triangulate};

/// An axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl Bounds {
    fn union(self, other: Bounds) -> Bounds {
        let mut out = self;
        for k in 0..3 {
            out.lo[k] = out.lo[k].min(other.lo[k]);
            out.hi[k] = out.hi[k].max(other.hi[k]);
        }
        out
    }

    fn intersection(self, other: Bounds) -> Bounds {
        let mut out = self;
        for k in 0..3 {
            out.lo[k] = out.lo[k].max(other.lo[k]);
            out.hi[k] = out.hi[k].min(other.hi[k]).max(out.lo[k]);
        }
        out
    }

    pub fn size(&self) -> [f32; 3] {
        [0, 1, 2].map(|k| self.hi[k] - self.lo[k])
    }

    fn corners(&self) -> [[f32; 3]; 8] {
        let mut out = [[0.0; 3]; 8];
        for (c, corner) in out.iter_mut().enumerate() {
            for k in 0..3 {
                corner[k] = if (c >> k) & 1 == 0 {
                    self.lo[k]
                } else {
                    self.hi[k]
                };
            }
        }
        out
    }

    fn of_points(points: impl IntoIterator<Item = [f32; 3]>) -> Option<Bounds> {
        let mut out: Option<Bounds> = None;
        for p in points {
            let one = Bounds { lo: p, hi: p };
            out = Some(out.map_or(one, |b| b.union(one)));
        }
        out
    }

    fn field(&self) -> Tree {
        let (x, y, z) = Tree::axes();
        let mut f = (x.clone() - self.hi[0]).max(Tree::from(self.lo[0]) - x);
        f = f.max(y.clone() - self.hi[1]).max(Tree::from(self.lo[1]) - y);
        f.max(z.clone() - self.hi[2]).max(Tree::from(self.lo[2]) - z)
    }
}

/// The part as a distance function, with the box it fits in.
#[derive(Clone)]
pub struct Solid {
    tree: Option<Tree>,
    pub bounds: Option<Bounds>,
    /// One per feature: what is wrong with it, if anything. Features with
    /// a problem are left out of the part.
    pub problems: Vec<Option<String>>,
}

impl Solid {
    pub fn is_empty(&self) -> bool {
        self.tree.is_none()
    }

    /// The part with its front cut away, to look inside: only what lies
    /// behind `fraction` (0..1) of its depth is kept.
    pub fn cut_open(&self, fraction: f32) -> Solid {
        let (Some(tree), Some(b)) = (&self.tree, self.bounds) else {
            return Solid {
                tree: None,
                bounds: None,
                problems: Vec::new(),
            };
        };
        let at = b.lo[1] + (b.hi[1] - b.lo[1]) * fraction.clamp(0.02, 0.98);
        let [_, y, _] = axes();
        let mut bounds = b;
        bounds.lo[1] = at;
        Solid {
            tree: Some(tree.clone().max(Tree::from(at) - y)),
            bounds: Some(bounds),
            problems: Vec::new(),
        }
    }
}

/// A body being added or cut: its function and, when it is finite, its box.
struct Tool {
    tree: Tree,
    bounds: Option<Bounds>,
}

fn axes() -> [Tree; 3] {
    let (x, y, z) = Tree::axes();
    [x, y, z]
}

/// Both `a` and `b`, with the edge where they meet rounded to radius `r`.
fn round_both(a: Tree, b: Tree, r: f32) -> Tree {
    let (qa, qb) = (a + r, b + r);
    let outside = (qa.max(0.0).square() + qb.max(0.0).square()).sqrt();
    outside + qa.max(qb).min(0.0) - r
}

/// Either `a` or `b`, with the inside corner where they meet filled in to
/// radius `r`.
fn round_either(a: Tree, b: Tree, r: f32) -> Tree {
    let (qa, qb) = (Tree::from(r) - a.clone(), Tree::from(r) - b.clone());
    let fill = (qa.max(0.0).square() + qb.max(0.0).square()).sqrt();
    a.min(b).max(r) - fill
}

/// Both `a` and `b`, with the edge where they meet cut off flat.
fn chamfer_both(a: Tree, b: Tree, c: f32) -> Tree {
    let cut = (a.clone() + b.clone() + c) * FRAC_1_SQRT_2;
    a.max(b).max(cut)
}

fn tool_for(feature: &Feature<f32>, so_far: Option<Bounds>) -> Result<Tool, String> {
    let c = axes();
    match &feature.body {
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
            sketch,
        } => {
            if height.abs() < 0.01 {
                return Err("The height is zero".into());
            }
            let [iu, iv, iw] = plane.axes();
            let (flat, box2) = sketch::field(sketch, &c[iu], &c[iv])?;
            let (mut w0, mut w1) = if *centred {
                (offset - height.abs() / 2.0, offset + height.abs() / 2.0)
            } else {
                (*offset, offset + height)
            };
            // A negative height pulls the other way; the far end is still
            // the one away from the drawing.
            let flipped = w1 < w0;
            if flipped {
                std::mem::swap(&mut w0, &mut w1);
            }
            let high = c[iw].clone() - w1;
            let low = Tree::from(w0) - c[iw].clone();
            // Leaning sides: the drawing shrinks (or grows) with the
            // distance from where it was drawn.
            let lean = taper.unwrap_or(0.0);
            if lean.abs() >= 80.0 {
                return Err("The sides can lean 80 degrees at most".into());
            }
            let slope = lean.to_radians().tan();
            let (flat, box2) = if slope.abs() > 1e-5 {
                let along = if flipped {
                    Tree::from(w1) - c[iw].clone()
                } else {
                    c[iw].clone() - w0
                };
                let grow = (-slope * (w1 - w0)).max(0.0);
                (
                    // Scaled so it stays a fair distance for the meshing.
                    (flat + along * slope) * (1.0 / (1.0 + slope * slope).sqrt()),
                    [box2[0] - grow, box2[1] - grow, box2[2] + grow, box2[3] + grow],
                )
            } else {
                (flat, box2)
            };
            let (far, near) = if flipped { (low, high) } else { (high, low) };
            let ends = (*edge_far as u8 + *edge_near as u8).max(1) as f32;
            let size = edge_size.min((w1 - w0) / ends - 0.01);
            let join = |a: Tree, b: Tree, treated: bool| -> Tree {
                match edge {
                    Edge::Round if treated && size > 0.01 => round_both(a, b, size),
                    Edge::Chamfer if treated && size > 0.01 => chamfer_both(a, b, size),
                    _ => a.max(b),
                }
            };
            if *edge != Edge::Sharp && *edge_size < 0.0 {
                return Err("The edge size is negative".into());
            }
            let tree = join(join(flat, far, *edge_far), near, *edge_near);
            let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
            (lo[iu], hi[iu]) = (box2[0], box2[2]);
            (lo[iv], hi[iv]) = (box2[1], box2[3]);
            (lo[iw], hi[iw]) = (w0, w1);
            Ok(Tool {
                tree,
                bounds: Some(Bounds { lo, hi }),
            })
        }
        Body::Revolve { axis, at, sketch } => {
            let ia = axis.index();
            let [ip, iq] = axis.across();
            let radius =
                ((c[ip].clone() - at[0]).square() + (c[iq].clone() - at[1]).square()).sqrt();
            let (tree, box2) = sketch::field_turned(sketch, &radius, &c[ia])?;
            let reach = box2[2];
            if reach <= 0.0 {
                return Err(
                    "The drawing lies left of the axis; draw it to the right of the line".into(),
                );
            }
            let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
            (lo[ip], hi[ip]) = (at[0] - reach, at[0] + reach);
            (lo[iq], hi[iq]) = (at[1] - reach, at[1] + reach);
            (lo[ia], hi[ia]) = (box2[1], box2[3]);
            Ok(Tool {
                tree,
                bounds: Some(Bounds { lo, hi }),
            })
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
            let Some(body) = so_far else {
                return Err("There is nothing to drill into yet".into());
            };
            if *diameter <= 0.0 {
                return Err("The diameter must be more than zero".into());
            }
            let ia = axis.index();
            let [ip, iq] = axis.across();
            let radius =
                ((c[ip].clone() - at[0]).square() + (c[iq].clone() - at[1]).square()).sqrt();
            // How deep a point lies below the face the drill starts on.
            let below = if *flip {
                c[ia].clone() - body.lo[ia]
            } else {
                Tree::from(body.hi[ia]) - c[ia].clone()
            };
            let mut tree = radius.clone() - diameter / 2.0;
            if *depth > 0.0 {
                tree = tree.max(below.clone() - *depth);
            }
            match head {
                Head::Plain => {}
                Head::Counterbore => {
                    if *head_diameter <= *diameter || *head_depth <= 0.0 {
                        return Err(
                            "The head must be wider than the hole and have a depth".into()
                        );
                    }
                    let bore = (radius - head_diameter / 2.0).max(below - *head_depth);
                    tree = tree.min(bore);
                }
                Head::Countersink => {
                    if *head_diameter <= *diameter {
                        return Err("The head must be wider than the hole".into());
                    }
                    let cone = (radius + below - head_diameter / 2.0) * FRAC_1_SQRT_2;
                    tree = tree.min(cone);
                }
            }
            Ok(Tool { tree, bounds: None })
        }
        Body::Sphere { at, diameter } => {
            if *diameter <= 0.0 {
                return Err("The diameter must be more than zero".into());
            }
            let r = diameter / 2.0;
            let tree = ((c[0].clone() - at[0]).square()
                + (c[1].clone() - at[1]).square()
                + (c[2].clone() - at[2]).square())
            .sqrt()
                - r;
            Ok(Tool {
                tree,
                bounds: Some(Bounds {
                    lo: at.map(|v| v - r),
                    hi: at.map(|v| v + r),
                }),
            })
        }
        Body::Shell { .. } => unreachable!("hollowing is not a tool"),
    }
}

/// The tool with its copies and mirror image.
fn repeated(feature: &Feature<f32>, tool: Tool) -> Result<Tool, String> {
    let c = axes();
    let mut tool = tool;
    if let Some(place) = &feature.place {
        let [ip, iq] = place.axis.across();
        let (sin, cos) = place.angle.to_radians().sin_cos();
        // Turned around its own middle (a hole has no box: around the origin).
        let mid = tool
            .bounds
            .map_or([0.0; 3], |b| [0, 1, 2].map(|k| (b.lo[k] + b.hi[k]) / 2.0));
        let by = place.shift;
        // The value at a point is the original's at the point moved and
        // turned back.
        let back = [0, 1, 2].map(|k| c[k].clone() - by[k]);
        let (dp, dq) = (back[ip].clone() - mid[ip], back[iq].clone() - mid[iq]);
        let mut from = back.clone();
        from[ip] = dp.clone() * cos + dq.clone() * sin + mid[ip];
        from[iq] = dq * cos - dp * sin + mid[iq];
        let [fx, fy, fz] = from;
        tool.tree = tool.tree.remap_xyz(fx, fy, fz);
        if let Some(b) = &mut tool.bounds {
            let moved = b.corners().map(|mut p| {
                let (dp, dq) = (p[ip] - mid[ip], p[iq] - mid[iq]);
                p[ip] = mid[ip] + dp * cos - dq * sin;
                p[iq] = mid[iq] + dp * sin + dq * cos;
                [0, 1, 2].map(|k| p[k] + by[k])
            });
            *b = Bounds::of_points(moved).expect("eight corners");
        }
    }
    match &feature.pattern {
        Pattern::None => {}
        Pattern::Line { step, count } => {
            let count = (*count).clamp(1, 200);
            if count > 1 && step.iter().all(|s| s.abs() < 1e-4) {
                return Err("The copies need a distance between them".into());
            }
            let (first, first_box) = (tool.tree.clone(), tool.bounds);
            for i in 1..count {
                let by = step.map(|s| s * i as f32);
                let copy = first.remap_xyz(
                    c[0].clone() - by[0],
                    c[1].clone() - by[1],
                    c[2].clone() - by[2],
                );
                tool.tree = tool.tree.min(copy);
                if let (Some(all), Some(b)) = (&mut tool.bounds, first_box) {
                    *all = all.union(Bounds {
                        lo: [0, 1, 2].map(|k| b.lo[k] + by[k]),
                        hi: [0, 1, 2].map(|k| b.hi[k] + by[k]),
                    });
                }
            }
        }
        Pattern::Ring {
            axis,
            at,
            count,
            angle,
        } => {
            let count = (*count).clamp(1, 200);
            let [ip, iq] = axis.across();
            let full = (angle.abs() - 360.0).abs() < 1e-3;
            let (first, first_box) = (tool.tree.clone(), tool.bounds);
            for i in 1..count {
                let turn = if full {
                    angle * i as f32 / count as f32
                } else {
                    angle * i as f32 / (count - 1) as f32
                }
                .to_radians();
                let (sin, cos) = turn.sin_cos();
                // The copy's value at a point is the original's at the
                // point turned back.
                let (dp, dq) = (c[ip].clone() - at[0], c[iq].clone() - at[1]);
                let mut from = c.clone();
                from[ip] = dp.clone() * cos + dq.clone() * sin + at[0];
                from[iq] = dq * cos - dp * sin + at[1];
                let [fx, fy, fz] = from;
                tool.tree = tool.tree.min(first.remap_xyz(fx, fy, fz));
                if let (Some(all), Some(b)) = (&mut tool.bounds, first_box) {
                    let turned = b.corners().map(|mut p| {
                        let (dp, dq) = (p[ip] - at[0], p[iq] - at[1]);
                        p[ip] = at[0] + dp * cos - dq * sin;
                        p[iq] = at[1] + dp * sin + dq * cos;
                        p
                    });
                    *all = all.union(Bounds::of_points(turned).expect("eight corners"));
                }
            }
        }
    }
    if let Some(axis) = feature.mirror.axis {
        let ia = axis.index();
        let at = feature.mirror.at;
        let mut from = c.clone();
        from[ia] = Tree::from(2.0 * at) - c[ia].clone();
        let [fx, fy, fz] = from;
        tool.tree = tool.tree.clone().min(tool.tree.remap_xyz(fx, fy, fz));
        if let Some(b) = &mut tool.bounds {
            let mut other = *b;
            other.lo[ia] = 2.0 * at - b.hi[ia];
            other.hi[ia] = 2.0 * at - b.lo[ia];
            *b = b.union(other);
        }
    }
    Ok(tool)
}

impl Solid {
    /// The solid turned around the zero point by `angle` degrees about
    /// `axis`, then moved by `shift`.
    pub fn placed(&self, shift: [f32; 3], axis: Axis, angle: f32) -> Solid {
        let (Some(tree), Some(b)) = (&self.tree, self.bounds) else {
            return self.clone();
        };
        let c = axes();
        let [ip, iq] = axis.across();
        let (sin, cos) = angle.to_radians().sin_cos();
        // The value at a point is the original's at the point moved and
        // turned back.
        let back = [0, 1, 2].map(|k| c[k].clone() - shift[k]);
        let mut from = back.clone();
        from[ip] = back[ip].clone() * cos + back[iq].clone() * sin;
        from[iq] = back[iq].clone() * cos - back[ip].clone() * sin;
        let [fx, fy, fz] = from;
        let bounds = Bounds::of_points(b.corners().map(|p| {
            let mut q = p;
            q[ip] = p[ip] * cos - p[iq] * sin;
            q[iq] = p[iq] * cos + p[ip] * sin;
            [0, 1, 2].map(|k| q[k] + shift[k])
        }));
        Solid {
            tree: Some(tree.remap_xyz(fx, fy, fz)),
            bounds,
            problems: self.problems.clone(),
        }
    }

    /// What two solids have in common: where they would be in each
    /// other's way. Empty when their boxes do not even meet.
    pub fn overlap(&self, other: &Solid) -> Solid {
        let nothing = Solid {
            tree: None,
            bounds: None,
            problems: Vec::new(),
        };
        let (Some(a), Some(b), Some(ba), Some(bb)) =
            (&self.tree, &other.tree, self.bounds, other.bounds)
        else {
            return nothing;
        };
        if (0..3).any(|k| ba.lo[k] >= bb.hi[k] || bb.lo[k] >= ba.hi[k]) {
            return nothing;
        }
        Solid {
            tree: Some(a.clone().max(b.clone())),
            bounds: Some(ba.intersection(bb)),
            problems: Vec::new(),
        }
    }
}

/// The things shown beside the part, each built and put in its place:
/// one per entry of `model.beside`, `None` for one that is switched off.
pub fn beside(model: &gc_model::Model) -> Vec<Option<Result<Solid, String>>> {
    let env = model.resolve().env.0;
    model
        .beside
        .iter()
        .map(|b| {
            if b.off {
                return None;
            }
            Some(b.placed(&env).and_then(|placed| {
                let solid = build(&placed.model.resolve());
                if let Some(problem) = solid.problems.iter().flatten().next() {
                    return Err(problem.clone());
                }
                if solid.is_empty() {
                    return Err("There is nothing in it".into());
                }
                Ok(solid.placed(placed.shift, placed.axis, placed.angle))
            }))
        })
        .collect()
}

/// Build the part from its features, in order.
pub fn build(resolved: &Resolved) -> Solid {
    let mut tree: Option<Tree> = None;
    let mut bounds: Option<Bounds> = None;
    let mut problems = Vec::with_capacity(resolved.features.len());
    // The first step that went wrong while there was no part yet: the
    // steps after it that fail for want of a part say so, instead of
    // each looking like a mistake of its own.
    let mut root: Option<usize> = None;
    for (index, feature) in resolved.features.iter().enumerate() {
        let feature = match feature {
            Ok(f) => f,
            Err(e) => {
                if tree.is_none() && root.is_none() {
                    root = Some(index);
                }
                problems.push(Some(e.clone()));
                continue;
            }
        };
        if feature.off {
            problems.push(None);
            continue;
        }
        let result = apply(feature, tree.as_ref(), bounds);
        match result {
            Ok((t, b)) => {
                tree = Some(t);
                bounds = Some(b);
                problems.push(None);
            }
            Err(e) => match root {
                Some(first) if tree.is_none() && feature.op != Op::Add => {
                    problems.push(Some(format!("{WAITS} {}: there is no part yet to work on", first + 1)));
                }
                _ => {
                    if tree.is_none() && root.is_none() {
                        root = Some(index);
                    }
                    problems.push(Some(e));
                }
            },
        }
    }
    Solid {
        tree,
        bounds,
        problems,
    }
}

/// How the problem of a step begins when nothing is wrong with the step
/// itself: an earlier step has to be put right first.
pub const WAITS: &str = "Waits for step";

fn apply(
    feature: &Feature<f32>,
    body: Option<&Tree>,
    bounds: Option<Bounds>,
) -> Result<(Tree, Bounds), String> {
    if feature.blend < 0.0 {
        return Err("The rounding is negative".into());
    }
    if let Body::Shell { wall, open } = &feature.body {
        let (Some(body), Some(b)) = (body, bounds) else {
            return Err("There is nothing to hollow out yet".into());
        };
        if *wall <= 0.0 {
            return Err("The wall must be more than zero".into());
        }
        let [x, y, z] = axes();
        // Above (or below) the last full wall the hollow keeps its shape,
        // which leaves that side open.
        let inside = match open {
            Open::Closed => body.clone(),
            Open::Top => body.remap_xyz(x, y, z.min(b.hi[2] - wall * 1.01 - 0.01)),
            Open::Bottom => body.remap_xyz(x, y, z.max(b.lo[2] + wall * 1.01 + 0.01)),
        };
        return Ok((body.clone().max(-(inside + *wall)), b));
    }
    let op = if matches!(feature.body, Body::Hole { .. }) {
        Op::Cut
    } else {
        feature.op
    };
    let tool = repeated(feature, tool_for(feature, bounds)?)?;
    let r = feature.blend;
    let (Some(body), Some(b)) = (body, bounds) else {
        return match (op, tool.bounds) {
            (Op::Add, Some(tb)) => Ok((tool.tree, tb)),
            (Op::Cut, _) => Err("There is nothing to cut from yet".into()),
            _ => Err("There is nothing to combine with yet".into()),
        };
    };
    Ok(match op {
        Op::Add => {
            let all = tool.bounds.map_or(b, |tb| b.union(tb));
            if r > 0.01 {
                // Rounding fills inside corners; where two faces are flush
                // it would bulge outwards, which the box of both prevents.
                let filled = round_either(body.clone(), tool.tree, r);
                (filled.max(all.field()), all)
            } else {
                (body.clone().min(tool.tree), all)
            }
        }
        Op::Cut => {
            if r > 0.01 {
                (round_both(body.clone(), -tool.tree, r), b)
            } else {
                (body.clone().max(-tool.tree), b)
            }
        }
        Op::Intersect => {
            let both = tool.bounds.map_or(b, |tb| b.intersection(tb));
            if r > 0.01 {
                (round_both(body.clone(), tool.tree, r), both)
            } else {
                (body.clone().max(tool.tree), both)
            }
        }
    })
}

/// A way to stop a mesh that is no longer wanted.
#[derive(Clone, Default)]
pub struct Cancel(CancelToken);

impl Cancel {
    pub fn new() -> Self {
        Cancel(CancelToken::new())
    }

    pub fn cancel(&self) {
        self.0.cancel();
    }
}

/// The surface of the solid as triangles. `cell` is the size in mm of the
/// smallest detail kept (0 picks one for the part's size); flat faces and
/// straight edges are exact at any setting. Returns `None` when cancelled.
pub fn mesh(solid: &Solid, cell: f32, cancel: &Cancel) -> Option<Mesh> {
    let (Some(tree), Some(b)) = (&solid.tree, solid.bounds) else {
        return Some(Mesh::default());
    };
    let size = b.size();
    let largest = size[0].max(size[1]).max(size[2]).max(0.1);
    let cell = if cell > 0.0 {
        cell
    } else {
        (largest / 200.0).clamp(0.1, 2.0)
    };
    // The octree covers a cube; a little room around the part keeps its
    // faces off the cube's walls.
    let half = largest / 2.0 + 2.0 * cell + largest * 0.03;
    let depth = ((2.0 * half / cell).log2().ceil() as i32).clamp(4, 9) as u8;
    let centre = [0, 1, 2].map(|k| (b.lo[k] + b.hi[k]) / 2.0);
    // Not exactly symmetric, so no flat face lies on a cell boundary.
    let centre = [
        centre[0] + half * 0.0117,
        centre[1] + half * 0.0071,
        centre[2] + half * 0.0093,
    ];
    let world_to_model = nalgebra::Matrix4::new_translation(&nalgebra::Vector3::new(
        centre[0], centre[1], centre[2],
    )) * nalgebra::Matrix4::new_scaling(half);

    let shape = JitShape::from(tree.clone());
    let bound = shape.try_into().ok()?;
    let settings = Settings {
        depth,
        world_to_model,
        cancel: cancel.0.clone(),
        ..Default::default()
    };
    let octree = Octree::build(&bound, &settings)?;
    let raw = octree.walk_dual();
    let mut out = Mesh {
        vertices: raw.vertices.iter().map(|v| [v.x, v.y, v.z]).collect(),
        triangles: raw
            .triangles
            .iter()
            .map(|t| [t.x as u32, t.y as u32, t.z as u32])
            .collect(),
    };
    if out.volume() < 0.0 {
        for t in &mut out.triangles {
            t.swap(1, 2);
        }
    }
    Some(out)
}

/// The direction the true surface faces at the middle of every triangle
/// of `mesh`, for shading. The mesh's own triangles are a little noisy
/// where the surface bends; the solid itself is not. A triangle keeps its
/// own direction where the solid has none to give.
pub fn surface_normals(solid: &Solid, mesh: &Mesh) -> Vec<[f32; 3]> {
    use fidget_core::shape::EzShape;
    use fidget_core::types::Grad;
    // Needle-thin triangles have no trustworthy direction of their own;
    // these are already taken from the surface around them.
    let own = mesh.shading_normals();
    let Some(tree) = &solid.tree else {
        return own;
    };
    let middles: Vec<[f32; 3]> = (0..mesh.triangles.len())
        .map(|t| {
            let [a, b, c] = mesh.corners(t);
            [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)
        })
        .collect();
    let shape = JitShape::from(tree.clone());
    let tape = shape.ez_grad_slice_tape();
    let mut eval = JitShape::new_grad_slice_eval();
    let xs: Vec<Grad> = middles.iter().map(|p| Grad::new(p[0], 1.0, 0.0, 0.0)).collect();
    let ys: Vec<Grad> = middles.iter().map(|p| Grad::new(p[1], 0.0, 1.0, 0.0)).collect();
    let zs: Vec<Grad> = middles.iter().map(|p| Grad::new(p[2], 0.0, 0.0, 1.0)).collect();
    let Ok(found) = eval.eval(&tape, &xs, &ys, &zs) else {
        return own;
    };
    found
        .iter()
        .zip(&own)
        .map(|(g, own)| {
            let len = (g.dx * g.dx + g.dy * g.dy + g.dz * g.dz).sqrt();
            let n = [g.dx / len, g.dy / len, g.dz / len];
            // Facing the same way as the triangle, or it is not this
            // surface's direction (a point just past a sharp edge).
            let agree = n[0] * own[0] + n[1] * own[1] + n[2] * own[2];
            if len.is_finite() && len > 1e-6 && (agree > 0.3 || *own == [0.0; 3]) {
                n
            } else {
                *own
            }
        })
        .collect()
}

/// Shorthand for a hole's drilling axis in messages and lists.
pub fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "X",
        Axis::Y => "Y",
        Axis::Z => "Z",
    }
}
