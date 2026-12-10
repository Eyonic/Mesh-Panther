// Part of the Arachne translation (see mod.rs); the helpers follow
// OrcaSlicer's src/libslic3r/Geometry/VoronoiUtils.cpp and Geometry.cpp.
// Copyright (c) Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! The Voronoi diagram of the outline's pieces, as plain lists, and the
//! questions the skeleton builder asks of it.

use super::{add, dot, graph::nearest_on_infinite, perp, rotated, sub, vsize, Coord, Pt};
use boostvoronoi::prelude::*;

/// A piece of the outline: from this point to the next of its ring.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub poly: usize,
    pub point: usize,
    pub from: Pt,
    pub to: Pt,
    /// The point before `from` and the one after `to` on the ring.
    pub before: Pt,
    pub after: Pt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The cell of a piece's first point.
    Start,
    /// The cell of a piece's last point.
    End,
    /// The cell of a piece itself.
    Piece,
}

#[derive(Clone, Copy, Debug)]
pub struct VdCell {
    pub source: Source,
    pub segment: usize,
    pub incident_edge: Option<usize>,
}

impl VdCell {
    pub fn contains_point(&self) -> bool {
        self.source != Source::Piece
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VdEdge {
    pub cell: usize,
    pub twin: usize,
    pub next: usize,
    pub prev: usize,
    pub vertex0: Option<usize>,
    pub vertex1: Option<usize>,
    pub secondary: bool,
    pub curved: bool,
}

impl VdEdge {
    pub fn is_infinite(&self) -> bool {
        self.vertex0.is_none() || self.vertex1.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Vd {
    pub cells: Vec<VdCell>,
    pub edges: Vec<VdEdge>,
    /// Where each vertex lies.
    pub vertices: Vec<[f64; 2]>,
}

impl Vd {
    /// The diagram of these pieces; nothing when it cannot be made.
    ///
    /// The diagram that comes out is now and then wrong (an edge through
    /// the outline, a corner missing). It is looked over for the known
    /// faults, and when one is found the pieces are turned a little, the
    /// diagram made again and turned back: up to four angles are tried.
    pub fn build(segments: &[Segment]) -> Option<Vd> {
        if let Some(vd) = Self::raw(segments).filter(|vd| !vd.has_known_issue(segments)) {
            return Some(vd);
        }
        use std::f64::consts::PI;
        for fix_angle in [PI / 6.0, PI / 5.0, PI / 7.0, PI / 11.0] {
            let (cos_a, sin_a) = (fix_angle.cos(), fix_angle.sin());
            let turned: Vec<Segment> = segments.iter().map(|s| Segment { from: rotated(s.from, cos_a, sin_a), to: rotated(s.to, cos_a, sin_a), before: rotated(s.before, cos_a, sin_a), after: rotated(s.after, cos_a, sin_a), ..*s }).collect();
            let Some(mut vd) = Self::raw(&turned) else { continue };
            let issue = vd.has_known_issue(&turned);
            // (The corners of the outline are put back exactly where
            // they were; turning back would leave them a hair off.)
            let mut exact: Vec<Option<Pt>> = vec![None; vd.vertices.len()];
            for cell in 0..vd.cells.len() {
                if vd.cells[cell].incident_edge.is_none() || vd.cells[cell].contains_point() {
                    continue;
                }
                let (_, _, edge_begin, edge_end) = vd.segment_cell_range(cell, &turned);
                let (Some(edge_begin), Some(edge_end)) = (edge_begin, edge_end) else { continue };
                let source = &segments[vd.cells[cell].segment];
                if let Some(v) = vd.edges[edge_end].vertex1 {
                    exact[v].get_or_insert(source.from);
                }
                if let Some(v) = vd.edges[edge_begin].vertex0 {
                    exact[v].get_or_insert(source.to);
                }
            }
            for (vertex, exact) in vd.vertices.iter_mut().zip(exact) {
                *vertex = match exact {
                    Some(p) => [p[0] as f64, p[1] as f64],
                    None => [cos_a * vertex[0] + sin_a * vertex[1], cos_a * vertex[1] - sin_a * vertex[0]],
                };
            }
            if !issue {
                return Some(vd);
            }
        }
        None
    }

    /// Whether the diagram shows one of the known faults: an edge that
    /// ends nowhere it should, a bent edge between two pieces, a piece's
    /// cell that does not run from the piece's end to its beginning, or
    /// an edge on the wrong side of its piece.
    fn has_known_issue(&self, segments: &[Segment]) -> bool {
        for edge in &self.edges {
            if !edge.is_infinite() {
                let (v0, v1) = (self.vertices[edge.vertex0.unwrap()], self.vertices[edge.vertex1.unwrap()]);
                if !(v0[0].is_finite() && v0[1].is_finite() && v1[0].is_finite() && v1[1].is_finite()) {
                    return true;
                }
                if edge.curved && !self.cells[edge.cell].contains_point() && !self.cells[self.edges[edge.twin].cell].contains_point() {
                    return true;
                }
            }
        }
        for cell in 0..self.cells.len() {
            if self.cells[cell].incident_edge.is_none() || self.cells[cell].contains_point() {
                continue;
            }
            let (_, _, edge_begin, edge_end) = self.segment_cell_range(cell, segments);
            let (Some(edge_begin), Some(edge_end)) = (edge_begin, edge_end) else { return true };
            let source = &segments[self.cells[cell].segment];
            let along = [(source.to[0] - source.from[0]) as f64, (source.to[1] - source.from[1]) as f64];
            let mut edge = edge_begin;
            let mut steps = 0;
            while edge != edge_end {
                let e = &self.edges[edge];
                if e.is_infinite() {
                    return true;
                }
                let v1 = self.vertices[e.vertex1.unwrap()];
                if along[0] * (v1[1] - source.from[1] as f64) - along[1] * (v1[0] - source.from[0] as f64) < 0.0 {
                    return true;
                }
                edge = e.next;
                steps += 1;
                if steps > self.edges.len() {
                    return true;
                }
            }
        }
        false
    }

    /// The diagram as the library gives it.
    fn raw(segments: &[Segment]) -> Option<Vd> {
        let lines: Vec<[i64; 4]> = segments.iter().map(|s| [s.from[0], s.from[1], s.to[0], s.to[1]]).collect();
        let diagram = Builder::<i64>::default().with_segments(lines.iter()).ok()?.build().ok()?;
        let mut out = Vd::default();
        for vertex in diagram.vertices().iter() {
            out.vertices.push([vertex.x(), vertex.y()]);
        }
        for cell in diagram.cells().iter() {
            let source = match cell.source_category() {
                SourceCategory::SegmentStart => Source::Start,
                SourceCategory::SegmentEnd => Source::End,
                SourceCategory::Segment => Source::Piece,
                _ => return None,
            };
            out.cells.push(VdCell { source, segment: cell.source_index().usize(), incident_edge: cell.get_incident_edge().map(|e| e.usize()) });
        }
        for edge in diagram.edges().iter() {
            let id = edge.id();
            out.edges.push(VdEdge {
                cell: edge.cell().ok()?.usize(),
                twin: edge.twin().ok()?.usize(),
                next: edge.next().ok()?.usize(),
                prev: edge.prev().ok()?.usize(),
                vertex0: edge.vertex0().map(|v| v.usize()),
                vertex1: diagram.edge_get_vertex1(id).ok()?.map(|v| v.usize()),
                secondary: edge.is_secondary(),
                curved: edge.is_curved(),
            });
        }
        if out.cells.iter().any(|c| c.segment >= segments.len()) {
            return None;
        }
        Some(out)
    }

    /// Where a vertex lies, on the grid of whole units.
    pub fn point(&self, vertex: usize) -> Pt {
        let v = self.vertices[vertex];
        [v[0].round() as Coord, v[1].round() as Coord]
    }

    pub fn v0(&self, edge: usize) -> Pt {
        self.point(self.edges[edge].vertex0.expect("an edge that ends"))
    }

    pub fn v1(&self, edge: usize) -> Pt {
        self.point(self.edges[edge].vertex1.expect("an edge that ends"))
    }

    /// The point a point-cell belongs to.
    pub fn source_point(&self, cell: usize, segments: &[Segment]) -> Pt {
        let c = &self.cells[cell];
        if c.source == Source::End {
            segments[c.segment].to
        } else {
            segments[c.segment].from
        }
    }

    /// That point with the ones before and after it on its ring.
    fn source_corner(&self, cell: usize, segments: &[Segment]) -> (Pt, Pt, Pt) {
        let c = &self.cells[cell];
        let s = &segments[c.segment];
        if c.source == Source::End {
            (s.from, s.to, s.after)
        } else {
            (s.before, s.from, s.to)
        }
    }

    /// Of a piece's cell: the edge that begins at the piece's end and the
    /// one that ends at its beginning (the cell's edges inside the shape
    /// run from the one to the other).
    pub fn segment_cell_range(&self, cell: usize, segments: &[Segment]) -> (Pt, Pt, Option<usize>, Option<usize>) {
        let s = &segments[self.cells[cell].segment];
        let (from, to) = (s.from, s.to);
        let (mut edge_begin, mut edge_end) = (None, None);
        let (mut seen_possible_start, mut after_start, mut ending_edge_is_set_before_start) = (false, false, false);
        let Some(first) = self.cells[cell].incident_edge else { return (to, from, None, None) };
        let mut edge = first;
        loop {
            if !self.edges[edge].is_infinite() {
                let (v0, v1) = (self.v0(edge), self.v1(edge));
                // (The last edge that begins at the piece's end.)
                if v0 == to && !after_start {
                    edge_begin = Some(edge);
                    seen_possible_start = true;
                } else if seen_possible_start {
                    after_start = true;
                }
                if v1 == from && (edge_end.is_none() || ending_edge_is_set_before_start) {
                    ending_edge_is_set_before_start = !after_start;
                    edge_end = Some(edge);
                }
            }
            edge = self.edges[edge].next;
            if edge == first {
                break;
            }
        }
        (to, from, edge_begin, edge_end)
    }

    /// Of a point's cell: the edges that begin and end at the point, when
    /// the cell lies inside the shape.
    pub fn point_cell_range(&self, cell: usize, segments: &[Segment]) -> (Pt, Option<usize>, Option<usize>) {
        let source_point = self.source_point(cell, segments);
        let Some(first) = self.cells[cell].incident_edge else { return (source_point, None, None) };
        if self.edges[first].is_infinite() {
            return (source_point, None, None);
        }
        let (before, at, after) = self.source_corner(cell, segments);
        let (edge_v0, edge_v1) = (self.v0(first), self.v1(first));
        let edge_query_point = if edge_v0 == source_point { edge_v1 } else { edge_v0 };
        if !is_point_inside_polygon_corner(before, at, after, edge_query_point) {
            return (source_point, None, None);
        }
        let (mut edge_begin, mut edge_end) = (None, None);
        let mut edge = first;
        loop {
            if self.edges[edge].vertex1.is_some_and(|v| self.point(v) == source_point) {
                edge_begin = Some(self.edges[edge].next);
                edge_end = Some(edge);
            }
            edge = self.edges[edge].next;
            if edge == first {
                break;
            }
        }
        (source_point, edge_begin, edge_end)
    }
}

/// Whether `query_point` lies inside the corner the outline makes at `b`
/// (coming from `a`, going on to `c`).
pub fn is_point_inside_polygon_corner(a: Pt, b: Pt, c: Pt, query_point: Pt) -> bool {
    let unit = |v: Pt| -> [f64; 2] {
        let (x, y) = (v[0] as f64, v[1] as f64);
        let long = x.hypot(y);
        if long > 0.0 { [x / long, y / long] } else { [x, y] }
    };
    let (ba, bc, bq) = (unit(sub(a, b)), unit(sub(c, b)), unit(sub(query_point, b)));
    let bq_left_normal = [-bq[1], bq[0]];
    let proj_a_on_bq_normal = ba[0] * bq_left_normal[0] + ba[1] * bq_left_normal[1];
    let proj_c_on_bq_normal = bc[0] * bq_left_normal[0] + bc[1] * bq_left_normal[1];
    if (proj_a_on_bq_normal > 0.0 && proj_c_on_bq_normal <= 0.0) || (proj_a_on_bq_normal <= 0.0 && proj_c_on_bq_normal > 0.0) {
        // (Between the two sides of the corner.)
        proj_a_on_bq_normal > 0.0
    } else {
        let proj_a_on_bq = ba[0] * bq[0] + ba[1] * bq[1];
        let proj_c_on_bq = bc[0] * bq[0] + bc[1] * bq[1];
        (proj_a_on_bq_normal > 0.0 && proj_c_on_bq < proj_a_on_bq) || (proj_a_on_bq_normal <= 0.0 && proj_c_on_bq >= proj_a_on_bq)
    }
}

/// A piece of parabola (all points as far from `source_point` as from
/// the piece `a`..`b`) from `start` to `end`, as short straight steps.
pub fn discretize_parabola(source_point: Pt, a: Pt, b: Pt, start: Pt, end: Pt, approximate_step_size: Coord, transitioning_angle: f64) -> Vec<Pt> {
    let mut discretized = Vec::new();
    let ab = sub(b, a);
    let (as_, ae) = (sub(start, a), sub(end, a));
    let ab_size = vsize(ab).max(1) as i128;
    let sx = (dot(as_, ab) / ab_size) as Coord;
    let ex = (dot(ae, ab) / ab_size) as Coord;
    let sxex = ex - sx;
    let ap = sub(source_point, a);
    let px = (dot(ap, ab) / ab_size) as Coord;
    let pxx = nearest_on_infinite(a, b, source_point);
    let ppxx = sub(pxx, source_point);
    let d = vsize(ppxx);
    if d == 0 {
        return vec![start, end];
    }
    let rot = perp(ppxx);
    let rot_long = (rot[0] as f64).hypot(rot[1] as f64);
    let (rot_cos_theta, rot_sin_theta) = (rot[0] as f64 / rot_long, rot[1] as f64 / rot_long);
    let marking_bound = (transitioning_angle * 0.5).atan();
    let mut msx = (-marking_bound * d as f64) as i64;
    let mut mex = (marking_bound * d as f64) as i64;
    let marking_start_end_h = (msx as i128 * msx as i128 / (2 * d as i128)) as Coord + d / 2;
    let mut marking_start = add(rotated([msx, marking_start_end_h], rot_cos_theta, rot_sin_theta), pxx);
    let mut marking_end = add(rotated([mex, marking_start_end_h], rot_cos_theta, rot_sin_theta), pxx);
    let dir: i64 = if sx > ex { -1 } else { 1 };
    if dir < 0 {
        std::mem::swap(&mut marking_start, &mut marking_end);
        std::mem::swap(&mut msx, &mut mex);
    }
    let mut add_marking_start = msx * dir > (sx - px) * dir && msx * dir < (ex - px) * dir;
    let mut add_marking_end = mex * dir > (sx - px) * dir && mex * dir < (ex - px) * dir;
    let apex = add(rotated([0, d / 2], rot_cos_theta, rot_sin_theta), pxx);
    let mut add_apex = (sx - px) * dir < 0 && (ex - px) * dir > 0;
    let step_count = ((ex - sx).abs() as f64 / approximate_step_size as f64).round() as Coord;
    discretized.push(start);
    for step in 1..step_count {
        let x = (sx as i128 + sxex as i128 * step as i128 / step_count as i128 - px as i128) as i64;
        let y = (x as i128 * x as i128 / (2 * d as i128)) as i64 + d / 2;
        if add_marking_start && msx * dir < x * dir {
            discretized.push(marking_start);
            add_marking_start = false;
        }
        if add_apex && x * dir > 0 {
            discretized.push(apex);
            add_apex = false;
        }
        if add_marking_end && mex * dir < x * dir {
            discretized.push(marking_end);
            add_marking_end = false;
        }
        discretized.push(add(rotated([x, y], rot_cos_theta, rot_sin_theta), pxx));
    }
    if add_apex {
        discretized.push(apex);
    }
    if add_marking_end {
        discretized.push(marking_end);
    }
    discretized.push(end);
    discretized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[Pt]) -> Vec<Segment> {
        let n = points.len();
        (0..n).map(|i| Segment { poly: 0, point: i, from: points[i], to: points[(i + 1) % n], before: points[(i + n - 1) % n], after: points[(i + 2) % n] }).collect()
    }

    #[test]
    fn a_square_gives_a_diagram_with_a_cell_per_side_and_corner() {
        let s = 10_000_000;
        let segments = ring(&[[0, 0], [s, 0], [s, s], [0, s]]);
        let vd = Vd::build(&segments).expect("a diagram");
        assert_eq!(vd.cells.len(), 8);
        // Its middle is a vertex: as far from all four sides.
        assert!(vd.vertices.iter().any(|v| (v[0] - 5e6).abs() < 2.0 && (v[1] - 5e6).abs() < 2.0), "{:?}", vd.vertices);
        // Every side's cell has edges inside the square from its end to
        // its beginning.
        for (c, cell) in vd.cells.iter().enumerate().filter(|(_, c)| !c.contains_point()) {
            let (_, _, begin, end) = vd.segment_cell_range(c, &segments);
            assert!(begin.is_some() && end.is_some(), "{cell:?}");
        }
        // A convex corner's own cell lies outside the shape.
        for c in (0..vd.cells.len()).filter(|c| vd.cells[*c].contains_point()) {
            let (_, begin, end) = vd.point_cell_range(c, &segments);
            assert!(begin.is_none() && end.is_none());
        }
    }

    #[test]
    fn inside_a_corner() {
        // The corner of a square that runs against the clock, at (10, 0).
        let (a, b, c) = ([0, 0], [10, 0], [10, 10]);
        assert!(is_point_inside_polygon_corner(a, b, c, [5, 5]));
        assert!(!is_point_inside_polygon_corner(a, b, c, [15, -5]));
    }
}
