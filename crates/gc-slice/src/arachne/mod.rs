// Translated to Rust from OrcaSlicer (src/libslic3r/Arachne), which took
// it from PrusaSlicer, which took it from CuraEngine.
// Copyright (c) 2022 Ultimaker B.V.; Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! Arachne: walls of changing width. The middle line (skeleton) of the
//! shape is worked out from its Voronoi diagram; along it the number of
//! lines that fits is decided, and the lines are laid from the outline
//! inward with widths that fill the shape exactly.

pub mod beading;
pub mod graph;
pub mod trapezoid;
pub mod vd;
pub mod walls;

pub use graph::ExtrusionJunction;

/// A line to print whose width changes along it.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtrusionLine {
    /// Which wall, counted from the outside.
    pub inset_idx: usize,
    /// Whether it is the one line down the middle of a thin part (and
    /// not one of a pair of walls).
    pub is_odd: bool,
    /// Whether it runs round.
    pub is_closed: bool,
    pub junctions: Vec<ExtrusionJunction>,
}

impl ExtrusionLine {
    pub fn new(inset_idx: usize, is_odd: bool) -> Self {
        ExtrusionLine { inset_idx, is_odd, is_closed: false, junctions: Vec::new() }
    }
}

/// Lengths as whole numbers: a millionth of a mm each (as in the original).
pub type Coord = i64;
/// A point in those units.
pub type Pt = [Coord; 2];

/// Millimetres as a length in whole units.
pub fn scaled(mm: f64) -> Coord {
    (mm * 1e6) as Coord
}

/// A length in whole units as millimetres.
pub fn unscaled(c: Coord) -> f64 {
    c as f64 * 1e-6
}

/// How far two points lie apart (rounded down, as the original does).
pub fn dist(a: Pt, b: Pt) -> Coord {
    vsize([a[0] - b[0], a[1] - b[1]])
}

/// How long a step is.
pub fn vsize(v: Pt) -> Coord {
    ((v[0] as i128 * v[0] as i128 + v[1] as i128 * v[1] as i128) as f64).sqrt() as Coord
}

pub fn vsize2(v: Pt) -> i128 {
    v[0] as i128 * v[0] as i128 + v[1] as i128 * v[1] as i128
}

pub fn dot(a: Pt, b: Pt) -> i128 {
    a[0] as i128 * b[0] as i128 + a[1] as i128 * b[1] as i128
}

/// Whether a step is shorter than `len`.
pub fn shorter_than(v: Pt, len: Coord) -> bool {
    if v[0].abs() >= len || v[1].abs() >= len {
        return false;
    }
    vsize2(v) < len as i128 * len as i128
}

pub fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

/// A quarter turn to the left.
pub fn perp(v: Pt) -> Pt {
    [-v[1], v[0]]
}

/// Turned by the angle with this cosine and sine.
pub fn rotated(p: Pt, cos_a: f64, sin_a: f64) -> Pt {
    let (x, y) = (p[0] as f64, p[1] as f64);
    [(cos_a * x - sin_a * y).round() as Coord, (cos_a * y + sin_a * x).round() as Coord]
}
