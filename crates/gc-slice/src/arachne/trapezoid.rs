// Translated to Rust from OrcaSlicer (src/libslic3r/Arachne/SkeletalTrapezoidation.*),
// which took it from PrusaSlicer, which took it from CuraEngine.
// Copyright (c) 2022 Ultimaker B.V.; Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! The skeleton of a shape cut into trapezoids (a piece of skeleton with
//! the pieces of outline it belongs to), and from it the lines to print.

use std::collections::HashMap;

use super::beading::{Beading, Strategy};
use super::graph::*;
use super::vd::{discretize_parabola, Segment, Vd};
use super::*;

/// Lines of changing width, one list per wall counted from the outside.
pub type VariableWidthLines = Vec<ExtrusionLine>;

pub struct SkeletalTrapezoidation<'a> {
    pub graph: Graph,
    /// Outline corners sharper than this get no change-over.
    transitioning_angle: f64,
    /// How long the straight steps of a curved skeleton edge are.
    discretization_step_size: Coord,
    /// Changes in the number of lines closer together than this are
    /// taken out.
    transition_filter_dist: Coord,
    /// How much a line's width may be off for that.
    allowed_filter_deviation: Coord,
    /// Over what length the lines of one place go over into those of
    /// the next.
    beading_propagation_transition_dist: Coord,
    beading_strategy: &'a Strategy,
    vd_edge_to_he_edge: HashMap<usize, EdgeId>,
    vd_node_to_he_node: HashMap<usize, NodeId>,
    /// Whether the skeleton could be made.
    pub valid: bool,
}

impl<'a> SkeletalTrapezoidation<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        polys: &[Vec<Pt>],
        beading_strategy: &'a Strategy,
        transitioning_angle: f64,
        discretization_step_size: Coord,
        transition_filter_dist: Coord,
        allowed_filter_deviation: Coord,
        beading_propagation_transition_dist: Coord,
    ) -> Self {
        let mut st = SkeletalTrapezoidation {
            graph: Graph::default(),
            transitioning_angle,
            discretization_step_size,
            transition_filter_dist,
            allowed_filter_deviation,
            beading_propagation_transition_dist,
            beading_strategy,
            vd_edge_to_he_edge: HashMap::new(),
            vd_node_to_he_node: HashMap::new(),
            valid: false,
        };
        st.construct_from_polygons(polys);
        st
    }

    fn make_node(&mut self, vd_node: usize, p: Pt) -> NodeId {
        if let Some(node) = self.vd_node_to_he_node.get(&vd_node) {
            return *node;
        }
        let node = self.graph.nodes.push_front(Node::new(p));
        self.vd_node_to_he_node.insert(vd_node, node);
        node
    }

    /// Takes one edge of the Voronoi diagram over into the graph, cut in
    /// short steps where it is curved, with a rib to the outline between
    /// the steps.
    #[allow(clippy::too_many_arguments)]
    fn transfer_edge(&mut self, vd: &Vd, from: Pt, to: Pt, vd_edge: usize, prev_edge: &mut Option<EdgeId>, start_source_point: Pt, end_source_point: Pt, segments: &[Segment]) {
        if let Some(source_twin) = self.vd_edge_to_he_edge.get(&vd.edges[vd_edge].twin).copied() {
            // The twin's pieces were made already: the same ones, the
            // other way round.
            let Some(end_node) = vd.edges[vd_edge].vertex1.and_then(|v| self.vd_node_to_he_node.get(&v).copied()) else { return };
            let mut twin = source_twin;
            loop {
                let edge = self.graph.edges.push_front(Edge::new(EdgeType::Normal));
                let (twin_from, twin_to) = (self.graph.edges[twin].from, self.graph.edges[twin].to);
                self.graph.edges[edge].from = twin_to;
                self.graph.edges[edge].to = twin_from;
                self.graph.edges[edge].twin = Some(twin);
                self.graph.edges[twin].twin = Some(edge);
                self.graph.nodes[twin_to].incident_edge = Some(edge);
                if let Some(prev) = *prev_edge {
                    self.graph.edges[edge].prev = Some(prev);
                    self.graph.edges[prev].next = Some(edge);
                }
                *prev_edge = Some(edge);
                if self.graph.edges[edge].to == end_node {
                    return;
                }
                // (Forth rib, back rib, and the piece before along the curve.)
                let before = self.graph.edges[twin].prev.and_then(|p| self.graph.edges[p].twin).and_then(|t| self.graph.edges[t].prev);
                let Some(before) = before else { return };
                let mut prev = edge;
                self.graph.make_rib(&mut prev, start_source_point, end_source_point);
                *prev_edge = Some(prev);
                twin = before;
            }
        } else {
            let discretized = self.discretize(vd, vd_edge, segments);
            if discretized.len() < 2 {
                return;
            }
            let mut v0 = match *prev_edge {
                Some(prev) => self.graph.edges[prev].to,
                None => match vd.edges[vd_edge].vertex0 {
                    Some(v) => self.make_node(v, from),
                    None => return,
                },
            };
            for p1_idx in 1..discretized.len() {
                let p1 = discretized[p1_idx];
                let v1 = if p1_idx < discretized.len() - 1 {
                    self.graph.nodes.push_front(Node::new(p1))
                } else {
                    match vd.edges[vd_edge].vertex1 {
                        Some(v) => self.make_node(v, to),
                        None => return,
                    }
                };
                let edge = self.graph.edges.push_front(Edge::new(EdgeType::Normal));
                self.graph.edges[edge].from = v0;
                self.graph.edges[edge].to = v1;
                self.graph.nodes[v0].incident_edge = Some(edge);
                if let Some(prev) = *prev_edge {
                    self.graph.edges[edge].prev = Some(prev);
                    self.graph.edges[prev].next = Some(edge);
                }
                *prev_edge = Some(edge);
                v0 = v1;
                // (The rib after the last step is made by the caller.)
                if p1_idx < discretized.len() - 1 {
                    let mut prev = edge;
                    self.graph.make_rib(&mut prev, start_source_point, end_source_point);
                    *prev_edge = Some(prev);
                }
            }
            if let Some(prev) = *prev_edge {
                self.vd_edge_to_he_edge.insert(vd_edge, prev);
            }
        }
    }

    /// An edge of the Voronoi diagram as short straight steps. (Spoken of
    /// as if the edge ran from left to right.)
    fn discretize(&self, vd: &Vd, vd_edge: usize, segments: &[Segment]) -> Vec<Pt> {
        let e = &vd.edges[vd_edge];
        let (left_cell, right_cell) = (e.cell, vd.edges[e.twin].cell);
        let (start, end) = (vd.v0(vd_edge), vd.v1(vd_edge));
        let point_left = vd.cells[left_cell].contains_point();
        let point_right = vd.cells[right_cell].contains_point();
        if (!point_left && !point_right) || e.secondary {
            // Between two pieces, or from a point straight to its piece.
            return vec![start, end];
        }
        if point_left != point_right {
            // A parabola between a point and a piece.
            let p = vd.source_point(if point_left { left_cell } else { right_cell }, segments);
            let s = &segments[vd.cells[if point_left { right_cell } else { left_cell }].segment];
            return discretize_parabola(p, s.from, s.to, start, end, self.discretization_step_size, self.transitioning_angle);
        }
        // Straight between two points; cut up all the same, since the
        // part gets narrower between them and may need other lines along
        // the way.
        let left_point = vd.source_point(left_cell, segments);
        let right_point = vd.source_point(right_cell, segments);
        let d = dist(right_point, left_point);
        let middle = [(left_point[0] + right_point[0]) / 2, (left_point[1] + right_point[1]) / 2];
        let x_axis_dir = perp(sub(right_point, left_point));
        let x_axis_length = vsize(x_axis_dir).max(1) as i128;
        let projected_x = |from: Pt| -> Coord { (dot(sub(from, middle), x_axis_dir) / x_axis_length) as Coord };
        let start_x = projected_x(start);
        let end_x = projected_x(end);
        let bound = (0.5 / ((std::f64::consts::PI - self.transitioning_angle) * 0.5).tan()) as f32;
        let mut marking_start_x = (-(d as f32) * bound) as i64;
        let mut marking_end_x = (d as f32 * bound) as i64;
        let along = |x: i64| -> Pt { [middle[0] + (x_axis_dir[0] as i128 * x as i128 / x_axis_length) as Coord, middle[1] + (x_axis_dir[1] as i128 * x as i128 / x_axis_length) as Coord] };
        let mut marking_start = along(marking_start_x);
        let mut marking_end = along(marking_end_x);
        let mut direction: i64 = 1;
        if start_x > end_x {
            direction = -1;
            std::mem::swap(&mut marking_start, &mut marking_end);
            std::mem::swap(&mut marking_start_x, &mut marking_end_x);
        }
        let (a, b) = (start, end);
        let mut ret = vec![a];
        let mut add_marking_start = marking_start_x * direction > start_x * direction;
        let mut add_marking_end = marking_end_x * direction > start_x * direction;
        let ab = sub(b, a);
        let ab_size = vsize(ab);
        let mut step_count = (ab_size + self.discretization_step_size / 2) / self.discretization_step_size;
        if step_count % 2 == 1 {
            // (So that there is a point in the middle.)
            step_count += 1;
        }
        for step in 1..step_count {
            let here = [a[0] + (ab[0] as i128 * step as i128 / step_count as i128) as Coord, a[1] + (ab[1] as i128 * step as i128 / step_count as i128) as Coord];
            let x_here = projected_x(here);
            if add_marking_start && marking_start_x * direction < x_here * direction {
                ret.push(marking_start);
                add_marking_start = false;
            }
            if add_marking_end && marking_end_x * direction < x_here * direction {
                ret.push(marking_end);
                add_marking_end = false;
            }
            ret.push(here);
        }
        if add_marking_end && marking_end_x * direction < end_x * direction {
            ret.push(marking_end);
        }
        ret.push(b);
        ret
    }

    fn construct_from_polygons(&mut self, polys: &[Vec<Pt>]) {
        self.vd_edge_to_he_edge.clear();
        self.vd_node_to_he_node.clear();
        let mut segments: Vec<Segment> = Vec::new();
        for (poly_idx, poly) in polys.iter().enumerate() {
            let n = poly.len();
            for point_idx in 0..n {
                segments.push(Segment { poly: poly_idx, point: point_idx, from: poly[point_idx], to: poly[(point_idx + 1) % n], before: poly[(point_idx + n - 1) % n], after: poly[(point_idx + 2) % n] });
            }
        }
        let Some(vd) = Vd::build(&segments) else { return };
        for cell in 0..vd.cells.len() {
            if vd.cells[cell].incident_edge.is_none() {
                continue;
            }
            let (start_source_point, end_source_point, starting_voronoi_edge, ending_voronoi_edge);
            if vd.cells[cell].contains_point() {
                let (source_point, begin, end) = vd.point_cell_range(cell, &segments);
                (start_source_point, end_source_point, starting_voronoi_edge, ending_voronoi_edge) = (source_point, source_point, begin, end);
                if begin.is_none() || end.is_none() {
                    continue;
                }
            } else {
                let (start, end, begin, last) = vd.segment_cell_range(cell, &segments);
                (start_source_point, end_source_point, starting_voronoi_edge, ending_voronoi_edge) = (start, end, begin, last);
            }
            let (Some(starting_voronoi_edge), Some(ending_voronoi_edge)) = (starting_voronoi_edge, ending_voronoi_edge) else {
                // (Each cell should begin and end in a point of the outline.)
                continue;
            };
            if vd.edges[starting_voronoi_edge].is_infinite() || vd.edges[ending_voronoi_edge].is_infinite() {
                continue;
            }
            let mut prev_edge: Option<EdgeId> = None;
            self.transfer_edge(&vd, start_source_point, vd.v1(starting_voronoi_edge), starting_voronoi_edge, &mut prev_edge, start_source_point, end_source_point, &segments);
            let Some(starting_node) = vd.edges[starting_voronoi_edge].vertex0.and_then(|v| self.vd_node_to_he_node.get(&v).copied()) else { continue };
            self.graph.nodes[starting_node].data.distance_to_boundary = 0;
            let Some(mut prev) = prev_edge else { continue };
            self.graph.make_rib(&mut prev, start_source_point, end_source_point);
            prev_edge = Some(prev);
            let mut vd_edge = vd.edges[starting_voronoi_edge].next;
            let mut broken = false;
            while vd_edge != ending_voronoi_edge {
                if vd.edges[vd_edge].is_infinite() {
                    broken = true;
                    break;
                }
                let (v1, v2) = (vd.v0(vd_edge), vd.v1(vd_edge));
                self.transfer_edge(&vd, v1, v2, vd_edge, &mut prev_edge, start_source_point, end_source_point, &segments);
                let Some(mut prev) = prev_edge else {
                    broken = true;
                    break;
                };
                self.graph.make_rib(&mut prev, start_source_point, end_source_point);
                prev_edge = Some(prev);
                vd_edge = vd.edges[vd_edge].next;
            }
            if broken {
                continue;
            }
            self.transfer_edge(&vd, vd.v0(ending_voronoi_edge), end_source_point, ending_voronoi_edge, &mut prev_edge, start_source_point, end_source_point, &segments);
            if let Some(prev) = prev_edge {
                let to = self.graph.edges[prev].to;
                self.graph.nodes[to].data.distance_to_boundary = 0;
            }
        }
        self.separate_pointy_quad_end_nodes();
        self.graph.collapse_small_edges(5);
        // Set [incident_edge] the first possible edge that way we can
        // iterate over all reachable edges from node.incident_edge,
        // without needing to iterate backward.
        for edge in self.graph.edges.ids() {
            if self.graph.edges[edge].prev.is_none() {
                let from = self.graph.edges[edge].from;
                self.graph.nodes[from].incident_edge = Some(edge);
            }
        }
        self.valid = !self.graph.edges.is_empty();
    }

    /// Where two cells begin in the same joint on the outline, each gets
    /// a joint of its own.
    fn separate_pointy_quad_end_nodes(&mut self) {
        let mut visited_nodes = std::collections::HashSet::new();
        for edge in self.graph.edges.ids() {
            if self.graph.edges[edge].prev.is_some() {
                continue;
            }
            let quad_start = edge;
            let from = self.graph.edges[quad_start].from;
            if visited_nodes.insert(from) {
                continue;
            }
            let copy = self.graph.nodes[from].clone();
            let new_node = self.graph.nodes.push_back(copy);
            self.graph.nodes[new_node].incident_edge = Some(quad_start);
            self.graph.edges[quad_start].from = new_node;
            if let Some(twin) = self.graph.edges[quad_start].twin {
                self.graph.edges[twin].to = new_node;
            }
        }
    }
}

fn central_filter_dist() -> Coord {
    scaled(0.02)
}

fn snap_dist() -> Coord {
    scaled(0.02)
}

/// A step of length `len` the way `p0` points.
fn normal(p0: Pt, len: Coord) -> Pt {
    let long = vsize(p0);
    if long < 1 {
        return [len, 0];
    }
    [(p0[0] as i128 * len as i128 / long as i128) as Coord, (p0[1] as i128 * len as i128 / long as i128) as Coord]
}

/// A change-over on an edge: which edge, and which one of its list (told
/// by the number of lines below it, of which an edge has one each).
#[derive(Clone, Copy, Debug)]
struct TransitionMidRef {
    edge: EdgeId,
    lower_bead_count: i32,
}

impl<'a> SkeletalTrapezoidation<'a> {
    /// The edges going out of where `edge` ends, round that joint, up to
    /// its own twin.
    fn outgoing(&self, edge: EdgeId) -> Vec<EdgeId> {
        let mut out = Vec::new();
        let twin = self.graph.edges[edge].twin;
        let mut next = self.graph.edges[edge].next;
        while let Some(e) = next {
            if Some(e) == twin || out.len() > 10_000 {
                break;
            }
            out.push(e);
            next = self.graph.edges[e].twin.and_then(|t| self.graph.edges[t].next);
        }
        out
    }

    fn edge_len(&self, edge: EdgeId) -> Coord {
        let e = &self.graph.edges[edge];
        dist(self.graph.nodes[e.from].p, self.graph.nodes[e.to].p)
    }

    fn dtb(&self, node: NodeId) -> Coord {
        self.graph.nodes[node].data.distance_to_boundary
    }

    /// Marks the edges that run down the middle of the shape (between
    /// two sides that are nearly opposite each other).
    fn update_is_central(&mut self) {
        let outer_edge_filter_length = self.beading_strategy.transition_thickness(0) / 2;
        let cap = (self.beading_strategy.transitioning_angle() * 0.5).sin() as f32;
        for edge in self.graph.edges.ids() {
            let Some(twin) = self.graph.edges[edge].twin else { continue };
            let (from, to) = (self.graph.edges[edge].from, self.graph.edges[edge].to);
            let central = if self.graph.edges[twin].data.central_is_set() {
                self.graph.edges[twin].data.is_central()
            } else if self.graph.edges[edge].data.kind == EdgeType::ExtraVd {
                false
            } else if self.dtb(from).max(self.dtb(to)) < outer_edge_filter_length {
                false
            } else {
                let d_r = (self.dtb(to) - self.dtb(from)).abs();
                let d_d = self.edge_len(edge);
                (d_r as f32) < d_d as f32 * cap
            };
            self.graph.edges[edge].data.set_is_central(central);
        }
    }

    /// (In the original this takes short middle pieces out, but its
    /// test can never hold, so it does nothing; kept the same.)
    fn filter_central(&mut self, _max_length: Coord) {}

    fn filter_outer_central(&mut self) {
        for edge in self.graph.edges.ids() {
            if self.graph.edges[edge].prev.is_none() {
                self.graph.edges[edge].data.set_is_central(false);
                if let Some(twin) = self.graph.edges[edge].twin {
                    self.graph.edges[twin].data.set_is_central(false);
                }
            }
        }
    }

    /// How many lines fit at every joint of the middle.
    fn update_bead_count(&mut self) {
        for edge in self.graph.edges.ids() {
            if self.graph.edges[edge].data.is_central() {
                let to = self.graph.edges[edge].to;
                self.graph.nodes[to].data.bead_count = self.beading_strategy.optimal_bead_count(self.dtb(to) * 2);
            }
        }
        // (A joint further from the outline than all round it may not
        // lie on a middle edge.)
        for node in self.graph.nodes.ids() {
            if self.graph.node_is_local_maximum(node, false) {
                if self.dtb(node) < 0 {
                    let mut least = Coord::MAX;
                    let start = self.graph.nodes[node].incident_edge;
                    let mut edge = start;
                    while let Some(e) = edge {
                        least = least.min(self.dtb(self.graph.edges[e].to) + self.edge_len(e));
                        edge = self.graph.edges[e].twin.and_then(|t| self.graph.edges[t].next);
                        if edge == start {
                            break;
                        }
                    }
                    self.graph.nodes[node].data.distance_to_boundary = least;
                }
                self.graph.nodes[node].data.bead_count = self.beading_strategy.optimal_bead_count(self.dtb(node) * 2);
            }
        }
    }

    fn is_end_of_central(&self, edge_to: EdgeId) -> bool {
        if !self.graph.edges[edge_to].data.is_central() {
            return false;
        }
        if self.graph.edges[edge_to].next.is_none() {
            return true;
        }
        !self.outgoing(edge_to).into_iter().any(|e| self.graph.edges[e].data.is_central())
    }

    /// Short stretches that are not middle, between middle stretches with
    /// the same number of lines, become middle too.
    fn filter_noncentral_regions(&mut self) {
        for edge in self.graph.edges.ids() {
            if !self.is_end_of_central(edge) {
                continue;
            }
            let bead_count = self.graph.nodes[self.graph.edges[edge].to].data.bead_count;
            let max_dist = scaled(0.4);
            self.filter_noncentral_regions_from(edge, bead_count, 0, max_dist);
        }
    }

    fn filter_noncentral_regions_from(&mut self, to_edge: EdgeId, bead_count: Coord, traveled_dist: Coord, max_dist: Coord) -> bool {
        let r = self.dtb(self.graph.edges[to_edge].to);
        // (Only walk upward.)
        let next_edge = self.outgoing(to_edge).into_iter().find(|e| {
            let (from, to) = (self.graph.edges[*e].from, self.graph.edges[*e].to);
            self.dtb(to) >= r || shorter_than(sub(self.graph.nodes[to].p, self.graph.nodes[from].p), scaled(0.01))
        });
        let Some(next_edge) = next_edge else { return false };
        let length = self.edge_len(next_edge);
        let to = self.graph.edges[next_edge].to;
        let to_count = self.graph.nodes[to].data.bead_count;
        let dissolve = if to_count == bead_count {
            true
        } else if to_count < 0 {
            self.filter_noncentral_regions_from(next_edge, bead_count, traveled_dist + length, max_dist)
        } else {
            // (Another number of lines further up.)
            traveled_dist + length < max_dist && (to_count - bead_count).abs() == 1
        };
        if dissolve {
            self.graph.edges[next_edge].data.set_is_central(true);
            if let Some(twin) = self.graph.edges[next_edge].twin {
                self.graph.edges[twin].data.set_is_central(true);
            }
            self.graph.nodes[to].data.bead_count = self.beading_strategy.optimal_bead_count(self.dtb(to) * 2);
            self.graph.nodes[to].data.transition_ratio = 0.0;
        }
        dissolve
    }

    /// Where the number of lines changes along the middle: finds the
    /// places, drops those too close together, and cuts the graph there.
    fn generate_transitioning_ribs(&mut self) {
        self.generate_transition_mids();
        self.filter_transition_mids();
        self.generate_all_transition_ends();
        self.apply_transitions();
    }

    fn generate_transition_mids(&mut self) {
        for edge in self.graph.edges.ids() {
            if !self.graph.edges[edge].data.is_central() {
                continue;
            }
            let (from, to) = (self.graph.edges[edge].from, self.graph.edges[edge].to);
            let (start_r, end_r) = (self.dtb(from), self.dtb(to));
            let start_bead_count = self.graph.nodes[from].data.bead_count as i32;
            let end_bead_count = self.graph.nodes[to].data.bead_count as i32;
            // (Only the half that runs from low to high; and nothing
            // where both ends lie as far from the outline.)
            if start_r >= end_r || start_bead_count == end_bead_count {
                continue;
            }
            let edge_size = self.edge_len(edge);
            for transition_lower_bead_count in start_bead_count..end_bead_count {
                let mid_r = (self.beading_strategy.transition_thickness(transition_lower_bead_count as Coord) / 2).clamp(start_r, end_r);
                let mid_pos = (edge_size as i128 * (mid_r - start_r) as i128 / (end_r - start_r) as i128) as Coord;
                self.graph.edges[edge].data.transitions.get_or_insert_with(Vec::new).push(TransitionMiddle { pos: mid_pos, lower_bead_count: transition_lower_bead_count, feature_radius: mid_r });
            }
        }
    }

    fn erase_transition(&mut self, r: TransitionMidRef) {
        if let Some(list) = self.graph.edges[r.edge].data.transitions.as_mut() {
            if let Some(at) = list.iter().position(|t| t.lower_bead_count == r.lower_bead_count) {
                list.remove(at);
            }
        }
    }

    fn filter_transition_mids(&mut self) {
        for edge in self.graph.edges.ids() {
            if !self.graph.edges[edge].data.has_transitions(false) {
                continue;
            }
            let ab_size = self.edge_len(edge);
            let back = |st: &Self| st.graph.edges[edge].data.transitions.as_ref().and_then(|t| t.last().copied());
            let front = |st: &Self| st.graph.edges[edge].data.transitions.as_ref().and_then(|t| t.first().copied());
            let Some(last) = back(self) else { continue };
            let to_be_dissolved_back = self.dissolve_nearby_transitions(edge, last, ab_size - last.pos, self.transition_filter_dist, true);
            let mut should_dissolve_back = !to_be_dissolved_back.is_empty();
            for r in to_be_dissolved_back {
                if let Some(last) = back(self) {
                    self.dissolve_bead_count_region(edge, (last.lower_bead_count + 1) as Coord, last.lower_bead_count as Coord);
                }
                self.erase_transition(r);
            }
            if let Some(last) = back(self) {
                let trans_bead_count = last.lower_bead_count as Coord;
                let upper_transition_half_length = ((1.0 - self.beading_strategy.transition_anchor_pos(trans_bead_count) as f64) * self.beading_strategy.transitioning_length(trans_bead_count) as f64) as Coord;
                should_dissolve_back |= self.filter_end_of_central_transition(edge, ab_size - last.pos, upper_transition_half_length, trans_bead_count);
            }
            if should_dissolve_back {
                if let Some(list) = self.graph.edges[edge].data.transitions.as_mut() {
                    list.pop();
                }
            }
            let Some(first) = front(self) else { continue };
            let Some(twin) = self.graph.edges[edge].twin else { continue };
            let to_be_dissolved_front = self.dissolve_nearby_transitions(twin, first, first.pos, self.transition_filter_dist, false);
            let mut should_dissolve_front = !to_be_dissolved_front.is_empty();
            for r in to_be_dissolved_front {
                if let Some(first) = front(self) {
                    self.dissolve_bead_count_region(twin, first.lower_bead_count as Coord, (first.lower_bead_count + 1) as Coord);
                }
                self.erase_transition(r);
            }
            if let Some(first) = front(self) {
                let trans_bead_count = first.lower_bead_count as Coord;
                let lower_transition_half_length = (self.beading_strategy.transition_anchor_pos(trans_bead_count) * self.beading_strategy.transitioning_length(trans_bead_count) as f32) as Coord;
                should_dissolve_front |= self.filter_end_of_central_transition(twin, first.pos, lower_transition_half_length, trans_bead_count + 1);
            }
            if should_dissolve_front {
                if let Some(list) = self.graph.edges[edge].data.transitions.as_mut() {
                    if !list.is_empty() {
                        list.remove(0);
                    }
                }
            }
        }
    }

    /// The change-overs near `origin_transition` that undo it (the
    /// number of lines goes up and soon down again, or the other way).
    fn dissolve_nearby_transitions(&self, edge_to_start: EdgeId, origin_transition: TransitionMiddle, traveled_dist: Coord, max_dist: Coord, going_up: bool) -> Vec<TransitionMidRef> {
        let mut to_be_dissolved = Vec::new();
        if traveled_dist > max_dist {
            return to_be_dissolved;
        }
        let mut should_dissolve = true;
        for edge in self.outgoing(edge_to_start) {
            if !self.graph.edges[edge].data.is_central() {
                continue;
            }
            let ab_size = self.edge_len(edge);
            let is_aligned = self.graph.is_upward(edge);
            let Some(aligned_edge) = (if is_aligned { Some(edge) } else { self.graph.edges[edge].twin }) else { continue };
            let mut seen_transition_on_this_edge = false;
            let origin_radius = origin_transition.feature_radius;
            let radius_here = self.dtb(self.graph.edges[edge].from);
            let dissolve_result_is_odd = (origin_transition.lower_bead_count % 2 != 0) == going_up;
            // (Twice: the difference is there on both sides of the middle.)
            let width_deviation = (origin_radius - radius_here).abs() * 2;
            let line_width_deviation = if dissolve_result_is_odd { width_deviation } else { width_deviation / 2 };
            if line_width_deviation > self.allowed_filter_deviation {
                should_dissolve = false;
            }
            if should_dissolve && self.graph.edges[aligned_edge].data.has_transitions(false) {
                for transition in self.graph.edges[aligned_edge].data.transitions.iter().flatten() {
                    let pos = if is_aligned { transition.pos } else { ab_size - transition.pos };
                    if traveled_dist + pos < max_dist && transition.lower_bead_count == origin_transition.lower_bead_count {
                        to_be_dissolved.push(TransitionMidRef { edge: aligned_edge, lower_bead_count: transition.lower_bead_count });
                        seen_transition_on_this_edge = true;
                    }
                }
            }
            if should_dissolve && !seen_transition_on_this_edge {
                let to_be_dissolved_here = self.dissolve_nearby_transitions(edge, origin_transition, traveled_dist + ab_size, max_dist, going_up);
                if to_be_dissolved_here.is_empty() {
                    // (Too long this way: then not at all.)
                    return Vec::new();
                }
                to_be_dissolved.extend(to_be_dissolved_here);
                should_dissolve = should_dissolve && !to_be_dissolved.is_empty();
            }
        }
        if !should_dissolve {
            to_be_dissolved.clear();
        }
        to_be_dissolved
    }

    fn dissolve_bead_count_region(&mut self, edge_to_start: EdgeId, from_bead_count: Coord, to_bead_count: Coord) {
        let to = self.graph.edges[edge_to_start].to;
        if self.graph.nodes[to].data.bead_count != from_bead_count {
            return;
        }
        self.graph.nodes[to].data.bead_count = to_bead_count;
        for edge in self.outgoing(edge_to_start) {
            if self.graph.edges[edge].data.is_central() {
                self.dissolve_bead_count_region(edge, from_bead_count, to_bead_count);
            }
        }
    }

    fn filter_end_of_central_transition(&mut self, edge_to_start: EdgeId, traveled_dist: Coord, max_dist: Coord, replacing_bead_count: Coord) -> bool {
        if traveled_dist > max_dist {
            return false;
        }
        let mut is_end_of_central = true;
        let mut should_dissolve = false;
        for next_edge in self.outgoing(edge_to_start) {
            if self.graph.edges[next_edge].data.is_central() {
                let length = self.edge_len(next_edge);
                should_dissolve |= self.filter_end_of_central_transition(next_edge, traveled_dist + length, max_dist, replacing_bead_count);
                is_end_of_central = false;
            }
        }
        if is_end_of_central && traveled_dist < max_dist {
            should_dissolve = true;
        }
        if should_dissolve {
            let to = self.graph.edges[edge_to_start].to;
            self.graph.nodes[to].data.bead_count = replacing_bead_count;
        }
        should_dissolve
    }

    fn generate_all_transition_ends(&mut self) {
        for edge in self.graph.edges.ids() {
            if !self.graph.edges[edge].data.has_transitions(false) {
                continue;
            }
            let transition_positions = self.graph.edges[edge].data.transitions.clone().unwrap_or_default();
            for transition_middle in transition_positions {
                self.generate_transition_ends(edge, transition_middle.pos, transition_middle.lower_bead_count as Coord);
            }
        }
    }

    /// The two ends of the change-over whose middle lies at `mid_pos`.
    fn generate_transition_ends(&mut self, edge: EdgeId, mid_pos: Coord, lower_bead_count: Coord) {
        let ab_size = self.edge_len(edge);
        let transition_length = self.beading_strategy.transitioning_length(lower_bead_count);
        let transition_mid_position = self.beading_strategy.transition_anchor_pos(lower_bead_count);
        let inner_bead_width_ratio_after_transition = 1.0f32;
        let start_rest = 0.0f64;
        let mid_rest = (transition_mid_position * inner_bead_width_ratio_after_transition) as f64;
        let end_rest = inner_bead_width_ratio_after_transition as f64;
        {
            // The end with the fewer lines.
            let start_pos = ab_size - mid_pos;
            let transition_half_length = (transition_mid_position * transition_length as f32) as Coord;
            let end_pos = start_pos + transition_half_length;
            if let Some(twin) = self.graph.edges[edge].twin {
                self.generate_transition_end(twin, start_pos, end_pos, transition_half_length, mid_rest, start_rest, lower_bead_count);
            }
        }
        {
            // The end with the more lines.
            let start_pos = mid_pos;
            let transition_half_length = ((1.0 - transition_mid_position as f64) * transition_length as f64) as Coord;
            let end_pos = mid_pos + transition_half_length;
            self.generate_transition_end(edge, start_pos, end_pos, transition_half_length, mid_rest, end_rest, lower_bead_count);
        }
    }

    /// Places one end of a change-over `end_pos` along `edge`, going on
    /// over the edges after it when the edge is shorter. Tells whether
    /// all it went along goes down.
    #[allow(clippy::too_many_arguments)]
    fn generate_transition_end(&mut self, edge: EdgeId, start_pos: Coord, end_pos: Coord, transition_half_length: Coord, start_rest: f64, end_rest: f64, lower_bead_count: Coord) -> bool {
        let ab_size = self.edge_len(edge);
        let going_up = end_rest > start_rest;
        if !self.graph.edges[edge].data.is_central() {
            return false;
        }
        if end_pos > ab_size {
            // Go on over all further edges.
            let rest = (end_rest - (start_rest - end_rest) * (end_pos - ab_size) as f64 / (start_pos - end_pos) as f64) as f32;
            let outgoing = self.outgoing(edge);
            let central_edge_count = outgoing.iter().filter(|e| self.graph.edges[**e].data.is_central()).count();
            let mut is_only_going_down = true;
            let mut has_recursed = false;
            // (Stepping on is worked out before an edge is changed.)
            let twin = self.graph.edges[edge].twin;
            let mut outgoing = self.graph.edges[edge].next;
            while let Some(out) = outgoing.filter(|o| Some(*o) != twin) {
                let next = self.graph.edges[out].twin.and_then(|t| self.graph.edges[t].next);
                if !self.graph.edges[out].data.is_central() {
                    outgoing = next;
                    continue;
                }
                if central_edge_count > 1 && going_up && self.is_going_down(out, 0, end_pos - ab_size + transition_half_length, lower_bead_count) {
                    // (After a joint where three middles meet, on the way
                    // to fewer lines.)
                    outgoing = next;
                    continue;
                }
                let is_going_down = self.generate_transition_end(out, 0, end_pos - ab_size, transition_half_length, rest as f64, end_rest, lower_bead_count);
                is_only_going_down &= is_going_down;
                outgoing = next;
                has_recursed = true;
            }
            if !going_up || (has_recursed && !is_only_going_down) {
                let to = self.graph.edges[edge].to;
                self.graph.nodes[to].data.transition_ratio = rest;
                self.graph.nodes[to].data.bead_count = lower_bead_count;
            }
            is_only_going_down
        } else {
            // The end lies on this edge.
            let is_lower_end = end_rest == 0.0;
            let (upward_edge, pos) = if self.graph.is_upward(edge) {
                (edge, end_pos)
            } else {
                match self.graph.edges[edge].twin {
                    Some(twin) => (twin, ab_size - end_pos),
                    None => return false,
                }
            };
            let transitions = self.graph.edges[upward_edge].data.transition_ends.get_or_insert_with(Vec::new);
            let end = TransitionEnd { pos, lower_bead_count: lower_bead_count as i32, is_lower_end };
            if transitions.is_empty() || pos < transitions[0].pos {
                transitions.insert(0, end);
            } else {
                transitions.push(end);
            }
            false
        }
    }

    fn is_going_down(&self, outgoing: EdgeId, traveled_dist: Coord, max_dist: Coord, lower_bead_count: Coord) -> bool {
        let (from, to) = (self.graph.edges[outgoing].from, self.graph.edges[outgoing].to);
        if self.dtb(to) == 0 {
            return true;
        }
        let is_upward = self.dtb(to) >= self.dtb(from);
        let Some(upward_edge) = (if is_upward { Some(outgoing) } else { self.graph.edges[outgoing].twin }) else { return false };
        let to_data = &self.graph.nodes[to].data;
        if to_data.bead_count > lower_bead_count + 1 {
            return false;
        }
        let length = self.edge_len(outgoing);
        if self.graph.edges[upward_edge].data.has_transitions(false) {
            let transition_mids = self.graph.edges[upward_edge].data.transitions.as_ref().unwrap();
            let mid = if is_upward { transition_mids[0] } else { transition_mids[transition_mids.len() - 1] };
            if mid.lower_bead_count as Coord == lower_bead_count && ((is_upward && mid.pos + traveled_dist < max_dist) || (!is_upward && length - mid.pos + traveled_dist < max_dist)) {
                return true;
            }
        }
        if traveled_dist + length > max_dist {
            return false;
        }
        if to_data.bead_count <= lower_bead_count && !(to_data.bead_count == lower_bead_count && to_data.transition_ratio > 0.0) {
            return true;
        }
        let mut is_only_going_down = true;
        let mut has_recursed = false;
        for next in self.outgoing(outgoing) {
            if !self.graph.edges[next].data.is_central() {
                continue;
            }
            is_only_going_down &= self.is_going_down(next, traveled_dist + length, max_dist, lower_bead_count);
            has_recursed = true;
        }
        has_recursed && is_only_going_down
    }

    /// Cuts the graph at the ends of the change-overs: a new joint with
    /// ribs to the outline at each.
    fn apply_transitions(&mut self) {
        let snap = snap_dist();
        // (All on the half that runs from low to high.)
        for edge in self.graph.edges.ids() {
            let Some(twin) = self.graph.edges[edge].twin else { continue };
            if self.graph.edges[twin].data.has_transition_ends(false) {
                let length = self.edge_len(edge);
                let twin_transition_ends = std::mem::take(self.graph.edges[twin].data.transition_ends.as_mut().unwrap());
                let transition_ends = self.graph.edges[edge].data.transition_ends.get_or_insert_with(Vec::new);
                for end in twin_transition_ends {
                    transition_ends.push(TransitionEnd { pos: length - end.pos, lower_bead_count: end.lower_bead_count, is_lower_end: end.is_lower_end });
                }
            }
        }
        // (Edges added while going along come at the end of the list and
        // are gone along too.)
        let mut at = self.graph.edges.first();
        while let Some(edge) = at {
            at = self.graph.edges.after(edge);
            if !self.graph.edges[edge].data.has_transition_ends(false) {
                continue;
            }
            let transitions = self.graph.edges[edge].data.transition_ends.as_mut().unwrap();
            transitions.sort_by_key(|t| t.pos);
            let transitions = transitions.clone();
            let (from, to) = (self.graph.edges[edge].from, self.graph.edges[edge].to);
            let (a, b) = (self.graph.nodes[from].p, self.graph.nodes[to].p);
            let ab = sub(b, a);
            let ab_size = vsize(ab);
            let mut last_edge_replacing_input = edge;
            for transition_end in transitions {
                let new_node_bead_count = if transition_end.is_lower_end { transition_end.lower_bead_count } else { transition_end.lower_bead_count + 1 } as Coord;
                let end_pos = transition_end.pos;
                let close_node = if end_pos < ab_size / 2 { from } else { to };
                if (end_pos < snap || end_pos > ab_size - snap) && self.graph.nodes[close_node].data.bead_count == new_node_bead_count {
                    self.graph.nodes[close_node].data.transition_ratio = 0.0;
                    continue;
                }
                let mid = add(a, normal(ab, end_pos));
                last_edge_replacing_input = self.graph.insert_node(last_edge_replacing_input, mid, new_node_bead_count);
            }
            if at.is_none() {
                at = self.graph.edges.after(edge);
            }
        }
    }

    /// (Extra joints where the widths of the lines bend within one
    /// number of lines. The strategies as chained here give no such
    /// places, as in the original, so nothing is added.)
    fn generate_extra_ribs(&mut self) {}
}

/// Sorts with a "comes before" test that need not be a full order (as
/// the original's is not): a plain merge sort, which never fails on it.
fn sort_by_less<T: Copy>(items: &mut Vec<T>, less: &dyn Fn(&T, &T) -> bool) {
    if items.len() < 2 {
        return;
    }
    let mut right = items.split_off(items.len() / 2);
    sort_by_less(items, less);
    sort_by_less(&mut right, less);
    let left = std::mem::take(items);
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if less(&right[j], &left[i]) {
            items.push(right[j]);
            j += 1;
        } else {
            items.push(left[i]);
            i += 1;
        }
    }
    items.extend_from_slice(&left[i..]);
    items.extend_from_slice(&right[j..]);
}

/// The lines of two places mixed: `ratio_left_to_whole` of the left.
fn interpolate(left: &Beading, ratio_left_to_whole: f64, right: &Beading) -> Beading {
    let ratio_right_to_whole = (1.0 - ratio_left_to_whole) as f32 as f64;
    let mut ret = if left.total_thickness > right.total_thickness { left.clone() } else { right.clone() };
    for inset_idx in 0..left.bead_widths.len().min(right.bead_widths.len()) {
        if left.bead_widths[inset_idx] == 0 || right.bead_widths[inset_idx] == 0 {
            // (Markers of no width stay so.)
            ret.bead_widths[inset_idx] = 0;
        } else {
            ret.bead_widths[inset_idx] = (ratio_left_to_whole * left.bead_widths[inset_idx] as f64 + ratio_right_to_whole * right.bead_widths[inset_idx] as f64) as Coord;
        }
        ret.toolpath_locations[inset_idx] = (ratio_left_to_whole * left.toolpath_locations[inset_idx] as f64 + ratio_right_to_whole * right.toolpath_locations[inset_idx] as f64) as Coord;
    }
    ret
}

/// The same, taking care that no line ends up beyond `switching_radius`.
fn interpolate_switching(left: &Beading, ratio_left_to_whole: f64, right: &Beading, switching_radius: Coord) -> Beading {
    let ret = interpolate(left, ratio_left_to_whole, right);
    let mut next_inset_idx = left.toolpath_locations.len() as i64 - 1;
    while next_inset_idx >= 0 {
        if switching_radius > left.toolpath_locations[next_inset_idx as usize] {
            break;
        }
        next_inset_idx -= 1;
    }
    if next_inset_idx < 0 || next_inset_idx + 1 == left.toolpath_locations.len() as i64 || next_inset_idx >= ret.toolpath_locations.len() as i64 {
        return ret;
    }
    let idx = next_inset_idx as usize;
    if ret.toolpath_locations[idx] > switching_radius && idx < right.toolpath_locations.len() {
        // (One wall went missing between the left and the mix.)
        let new_ratio = (switching_radius - right.toolpath_locations[idx]) as f32 / (left.toolpath_locations[idx] - right.toolpath_locations[idx]) as f32;
        let new_ratio = (new_ratio as f64 + 0.1).min(1.0) as f32;
        return interpolate(left, new_ratio as f64, right);
    }
    ret
}

impl<'a> SkeletalTrapezoidation<'a> {
    /// The lines to print: per wall (counted from the outside) its
    /// pieces. With `filter_outermost_central_edges` the middle edges
    /// that touch the outline do not count as middle.
    pub fn generate_toolpaths(&mut self, filter_outermost_central_edges: bool) -> Vec<VariableWidthLines> {
        let mut generated_toolpaths: Vec<VariableWidthLines> = Vec::new();
        if !self.valid {
            return generated_toolpaths;
        }
        self.update_is_central();
        self.filter_central(central_filter_dist());
        if filter_outermost_central_edges {
            self.filter_outer_central();
        }
        self.update_bead_count();
        self.filter_noncentral_regions();
        self.generate_transitioning_ribs();
        self.generate_extra_ribs();
        self.generate_segments(&mut generated_toolpaths);
        generated_toolpaths
    }

    fn generate_segments(&mut self, generated_toolpaths: &mut Vec<VariableWidthLines>) {
        let mut upward_quad_mids: Vec<EdgeId> = self.graph.edges.ids().into_iter().filter(|e| self.graph.edges[*e].prev.is_some() && self.graph.edges[*e].next.is_some() && self.graph.is_upward(*e)).collect();
        {
            let g = &self.graph;
            let r = |n: NodeId| g.nodes[n].data.distance_to_boundary;
            let less = |a: &EdgeId, b: &EdgeId| -> bool {
                let (ea, eb) = (&g.edges[*a], &g.edges[*b]);
                if r(ea.to) == r(eb.to) {
                    // (The order of two edges as high matters when one is
                    // flat and joined to the other.)
                    let (a_flat, b_flat) = (r(ea.from) == r(ea.to), r(eb.from) == r(eb.to));
                    if a_flat && b_flat {
                        let from_up = |e: EdgeId| -> Coord {
                            let up = g.dist_to_go_up(e).unwrap_or(Coord::MAX).min(g.edges[e].twin.and_then(|t| g.dist_to_go_up(t)).unwrap_or(Coord::MAX));
                            up.saturating_sub(dist(g.nodes[g.edges[e].to].p, g.nodes[g.edges[e].from].p))
                        };
                        return from_up(*a) < from_up(*b);
                    } else if a_flat {
                        return true;
                    } else if b_flat {
                        return false;
                    }
                }
                r(ea.to) > r(eb.to)
            };
            sort_by_less(&mut upward_quad_mids, &less);
        }
        // The lines at every joint that knows its number of lines.
        for node in self.graph.nodes.ids() {
            let data = &self.graph.nodes[node].data;
            if data.bead_count <= 0 {
                continue;
            }
            let thickness = data.distance_to_boundary * 2;
            let beading = if data.transition_ratio == 0.0 {
                self.beading_strategy.compute(thickness, data.bead_count)
            } else {
                let low_count_beading = self.beading_strategy.compute(thickness, data.bead_count);
                let high_count_beading = self.beading_strategy.compute(thickness, data.bead_count + 1);
                interpolate(&low_count_beading, 1.0 - data.transition_ratio as f64, &high_count_beading)
            };
            self.graph.nodes[node].data.beading = Some(BeadingPropagation::new(beading));
        }
        self.propagate_beadings_upward(&upward_quad_mids);
        self.propagate_beadings_downward(&upward_quad_mids);
        self.generate_junctions();
        self.connect_junctions(generated_toolpaths);
        self.generate_local_maxima_single_beads(generated_toolpaths);
    }

    /// The edge of a cell that ends furthest from the outline.
    fn quad_max_r_edge_to(&self, quad_start_edge: EdgeId) -> EdgeId {
        let mut max_r = -1;
        let mut ret = quad_start_edge;
        let mut edge = Some(quad_start_edge);
        while let Some(e) = edge {
            let r = self.dtb(self.graph.edges[e].to);
            if r > max_r {
                max_r = r;
                ret = e;
            }
            edge = self.graph.edges[e].next;
        }
        let e = &self.graph.edges[ret];
        if e.next.is_none() && self.dtb(e.to) - scaled(0.005) < self.dtb(e.from) {
            if let Some(prev) = e.prev {
                ret = prev;
            }
        }
        ret
    }

    fn propagate_beadings_upward(&mut self, upward_quad_mids: &[EdgeId]) {
        for upward_edge in upward_quad_mids.iter().rev() {
            let (from, to) = (self.graph.edges[*upward_edge].from, self.graph.edges[*upward_edge].to);
            // (Not over lines a joint has of its own, and only where
            // there is something to carry up and room for it.)
            if self.graph.nodes[to].data.bead_count >= 0 || self.graph.nodes[to].data.beading.is_some() {
                continue;
            }
            let Some(lower_beading) = self.graph.nodes[from].data.beading.clone() else { continue };
            let length = self.edge_len(*upward_edge);
            let mut upper_beading = lower_beading;
            upper_beading.dist_to_bottom_source += length;
            upper_beading.is_upward_propagated_only = true;
            self.graph.nodes[to].data.beading = Some(upper_beading);
        }
    }

    fn propagate_beadings_downward(&mut self, upward_quad_mids: &[EdgeId]) {
        for upward_quad_mid in upward_quad_mids {
            let e = &self.graph.edges[*upward_quad_mid];
            if e.data.is_central() {
                continue;
            }
            if self.dtb(e.from) == self.dtb(e.to) && self.graph.nodes[e.from].data.beading.is_some() && self.graph.nodes[e.to].data.beading.is_none() {
                if let Some(twin) = e.twin {
                    self.propagate_beadings_downward_along(twin);
                }
            } else {
                self.propagate_beadings_downward_along(*upward_quad_mid);
            }
        }
    }

    fn propagate_beadings_downward_along(&mut self, edge_to_peak: EdgeId) {
        let length = self.edge_len(edge_to_peak);
        let (from, to) = (self.graph.edges[edge_to_peak].from, self.graph.edges[edge_to_peak].to);
        let top_beading = self.get_or_create_beading(to);
        match self.graph.nodes[from].data.beading.clone() {
            None => {
                let mut propagated_beading = top_beading;
                propagated_beading.dist_from_top_source += length;
                self.graph.nodes[from].data.beading = Some(propagated_beading);
            }
            Some(bottom_beading) => {
                let total_dist = top_beading.dist_from_top_source + length + bottom_beading.dist_to_bottom_source;
                let ratio_of_top = ((bottom_beading.dist_to_bottom_source as f32 / total_dist.min(self.beading_propagation_transition_dist) as f32) as f64).max(0.0);
                let new_bottom = if ratio_of_top >= 1.0 {
                    let mut b = top_beading;
                    b.dist_from_top_source += length;
                    b
                } else {
                    let merged_beading = interpolate_switching(&top_beading.beading, ratio_of_top, &bottom_beading.beading, self.dtb(from));
                    BeadingPropagation::new(merged_beading)
                };
                self.graph.nodes[from].data.beading = Some(new_bottom);
            }
        }
    }

    /// The lines at a joint; worked out now if it had none.
    fn get_or_create_beading(&mut self, node: NodeId) -> BeadingPropagation {
        if self.graph.nodes[node].data.beading.is_none() {
            if self.graph.nodes[node].data.bead_count == -1 {
                // (Happens where middle edges are very short.)
                let nearby_dist = scaled(0.1);
                if let Some(nearest_beading) = self.nearest_beading(node, nearby_dist) {
                    return nearest_beading;
                }
                let mut least = Coord::MAX;
                let start = self.graph.nodes[node].incident_edge;
                let mut edge = start;
                while let Some(e) = edge {
                    least = least.min(self.dtb(self.graph.edges[e].to) + self.edge_len(e));
                    edge = self.graph.edges[e].twin.and_then(|t| self.graph.edges[t].next);
                    if edge == start {
                        break;
                    }
                }
                self.graph.nodes[node].data.bead_count = self.beading_strategy.optimal_bead_count(least.saturating_mul(2));
            }
            let data = &self.graph.nodes[node].data;
            let beading = self.beading_strategy.compute(data.distance_to_boundary * 2, data.bead_count);
            self.graph.nodes[node].data.beading = Some(BeadingPropagation::new(beading));
        }
        self.graph.nodes[node].data.beading.clone().unwrap()
    }

    /// The lines of the nearest joint that has some, within `max_dist`
    /// along the graph.
    fn nearest_beading(&self, node: NodeId, max_dist: Coord) -> Option<BeadingPropagation> {
        use std::cmp::Reverse;
        let mut further_edges = std::collections::BinaryHeap::new();
        let start = self.graph.nodes[node].incident_edge;
        let mut outgoing = start;
        while let Some(out) = outgoing {
            further_edges.push(Reverse((self.edge_len(out), out)));
            outgoing = self.graph.edges[out].twin.and_then(|t| self.graph.edges[t].next);
            if outgoing == start {
                break;
            }
        }
        for _ in 0..1000 {
            let Reverse((here_dist, edge_to)) = further_edges.pop()?;
            if here_dist > max_dist {
                return None;
            }
            let to = self.graph.edges[edge_to].to;
            if let Some(beading) = &self.graph.nodes[to].data.beading {
                return Some(beading.clone());
            }
            for further_edge in self.outgoing(edge_to) {
                further_edges.push(Reverse((here_dist + self.edge_len(further_edge), further_edge)));
            }
        }
        None
    }

    /// On every edge that runs away from the outline: the points where
    /// the lines cross it.
    fn generate_junctions(&mut self) {
        for edge in self.graph.edges.ids() {
            let (from, to) = (self.graph.edges[edge].from, self.graph.edges[edge].to);
            if self.dtb(from) > self.dtb(to) {
                continue;
            }
            let start_r = self.dtb(to);
            let end_r = self.dtb(from);
            let (from_count, to_count) = (self.graph.nodes[from].data.bead_count, self.graph.nodes[to].data.bead_count);
            if (from_count == to_count && from_count >= 0) || end_r >= start_r {
                continue;
            }
            let beading = self.get_or_create_beading(to).beading;
            let mut ret: Vec<ExtrusionJunction> = Vec::new();
            let a = self.graph.nodes[to].p;
            let b = self.graph.nodes[from].p;
            let ab = sub(b, a);
            let num_junctions = beading.toolpath_locations.len() as i64;
            let mut junction_idx = (num_junctions.max(1) - 1) / 2;
            while junction_idx >= 0 && junction_idx < num_junctions {
                let bead_r = beading.toolpath_locations[junction_idx as usize];
                if bead_r <= start_r + 1 {
                    // (A line right on the joint at the top belongs here.)
                    break;
                }
                junction_idx -= 1;
            }
            // (Robustness against odd segments which might lie just
            // slightly outside of the range due to rounding errors.)
            if junction_idx + 1 < num_junctions && beading.toolpath_locations[(junction_idx + 1) as usize] <= start_r + scaled(0.005) && beading.total_thickness < start_r + scaled(0.005) {
                junction_idx += 1;
            }
            while junction_idx >= 0 && junction_idx < num_junctions {
                let bead_r = beading.toolpath_locations[junction_idx as usize];
                if bead_r < end_r {
                    // (A line right on a joint is done by the next piece.)
                    break;
                }
                let t = (bead_r - start_r) as i128;
                let whole = (end_r - start_r) as i128;
                let mut junction = [a[0] + (ab[0] as i128 * t / whole) as Coord, a[1] + (ab[1] as i128 * t / whole) as Coord];
                if bead_r > start_r - scaled(0.005) {
                    // (Right at the top joint: exactly on it, so that
                    // three-way crossings are seen later.)
                    junction = a;
                }
                ret.push(ExtrusionJunction { p: junction, w: beading.bead_widths[junction_idx as usize], perimeter_index: junction_idx as usize });
                junction_idx -= 1;
            }
            self.graph.edges[edge].data.extrusion_junctions = Some(ret);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_toolpath_segment(generated_toolpaths: &mut Vec<VariableWidthLines>, from: ExtrusionJunction, to: ExtrusionJunction, is_odd: bool, mut force_new_path: bool, from_is_3way: bool, to_is_3way: bool) {
        if from == to {
            return;
        }
        let inset_idx = from.perimeter_index;
        if inset_idx >= generated_toolpaths.len() {
            generated_toolpaths.resize(inset_idx + 1, Vec::new());
        }
        let lines = &mut generated_toolpaths[inset_idx];
        let last = lines.last().and_then(|l| l.junctions.last().copied().map(|j| (l.is_odd, j)));
        let Some((last_is_odd, last_junction)) = last.filter(|(odd, j)| *odd == is_odd && j.perimeter_index == inset_idx) else {
            let mut line = ExtrusionLine::new(inset_idx, is_odd);
            line.junctions = vec![from, to];
            lines.push(line);
            return;
        };
        let _ = last_is_odd;
        if lines.is_empty() {
            force_new_path = true;
        }
        if !force_new_path && shorter_than(sub(last_junction.p, from.p), scaled(0.010)) && (last_junction.w - from.w).abs() < scaled(0.010) && !from_is_3way {
            lines.last_mut().unwrap().junctions.push(to);
        } else if !force_new_path && shorter_than(sub(last_junction.p, to.p), scaled(0.010)) && (last_junction.w - to.w).abs() < scaled(0.010) && !to_is_3way {
            lines.last_mut().unwrap().junctions.push(from);
        } else {
            let mut line = ExtrusionLine::new(inset_idx, is_odd);
            line.junctions = vec![from, to];
            lines.push(line);
        }
    }

    /// Joins the crossing points across every cell into pieces of line.
    fn connect_junctions(&mut self, generated_toolpaths: &mut Vec<VariableWidthLines>) {
        let quad_starts: Vec<EdgeId> = self.graph.edges.ids().into_iter().filter(|e| self.graph.edges[*e].prev.is_none()).collect();
        let mut unprocessed: std::collections::HashSet<EdgeId> = quad_starts.iter().copied().collect();
        let mut passed_odd_edges: std::collections::HashSet<EdgeId> = std::collections::HashSet::new();
        let junctions_of = |g: &Graph, e: Option<EdgeId>| -> Vec<ExtrusionJunction> { e.and_then(|e| g.edges[e].data.extrusion_junctions.clone()).unwrap_or_default() };
        for poly_domain_start in quad_starts {
            if !unprocessed.contains(&poly_domain_start) {
                continue;
            }
            let mut quad_start = poly_domain_start;
            let mut new_domain_start = true;
            let mut guard = 0usize;
            loop {
                let mut quad_end = quad_start;
                while let Some(next) = self.graph.edges[quad_end].next {
                    quad_end = next;
                }
                let edge_to_peak = self.quad_max_r_edge_to(quad_start);
                unprocessed.remove(&quad_start);
                if let Some(edge_from_peak) = self.graph.edges[edge_to_peak].next {
                    // (The junctions are ordered from far from the
                    // outline to near it.)
                    let mut from_junctions = junctions_of(&self.graph, Some(edge_to_peak));
                    let mut to_junctions = junctions_of(&self.graph, self.graph.edges[edge_from_peak].twin);
                    if let Some(prev) = self.graph.edges[edge_to_peak].prev {
                        let from_prev_junctions = junctions_of(&self.graph, Some(prev));
                        while !from_junctions.is_empty() && !from_prev_junctions.is_empty() && from_junctions[from_junctions.len() - 1].perimeter_index <= from_prev_junctions[0].perimeter_index {
                            from_junctions.pop();
                        }
                        from_junctions.extend(from_prev_junctions);
                    }
                    if let Some(next) = self.graph.edges[edge_from_peak].next {
                        let to_next_junctions = junctions_of(&self.graph, self.graph.edges[next].twin);
                        while !to_junctions.is_empty() && !to_next_junctions.is_empty() && to_junctions[to_junctions.len() - 1].perimeter_index <= to_next_junctions[0].perimeter_index {
                            to_junctions.pop();
                        }
                        to_junctions.extend(to_next_junctions);
                    }
                    let segment_count = from_junctions.len().min(to_junctions.len());
                    let start_to = self.graph.edges[quad_start].to;
                    let end_from = self.graph.edges[quad_end].from;
                    for junction_rev_idx in 0..segment_count {
                        let from = from_junctions[from_junctions.len() - 1 - junction_rev_idx];
                        let to = to_junctions[to_junctions.len() - 1 - junction_rev_idx];
                        let single = |node: NodeId, p: Pt| -> bool {
                            let data = &self.graph.nodes[node].data;
                            data.bead_count > 0 && data.bead_count % 2 == 1 && data.transition_ratio == 0.0 && junction_rev_idx == segment_count - 1 && shorter_than(sub(p, self.graph.nodes[node].p), scaled(0.005))
                        };
                        let from_is_odd = single(start_to, from.p);
                        let to_is_odd = single(end_from, to.p);
                        let is_odd_segment = from_is_odd && to_is_odd;
                        let start_next = self.graph.edges[quad_start].next;
                        // (A single line down the middle only once.)
                        if is_odd_segment && start_next.and_then(|n| self.graph.edges[n].twin).is_some_and(|t| passed_odd_edges.contains(&t)) {
                            continue;
                        }
                        let from_is_3way = from_is_odd && self.graph.node_is_multi_intersection(start_to);
                        let to_is_3way = to_is_odd && self.graph.node_is_multi_intersection(end_from);
                        if let Some(n) = start_next {
                            passed_odd_edges.insert(n);
                        }
                        Self::add_toolpath_segment(generated_toolpaths, from, to, is_odd_segment, new_domain_start, from_is_3way, to_is_3way);
                    }
                }
                new_domain_start = false;
                guard += 1;
                match self.graph.next_unconnected(quad_start) {
                    Some(next) if next != poly_domain_start && guard < 10_000_000 => quad_start = next,
                    _ => break,
                }
            }
        }
    }

    /// A joint further from the outline than all round it, with an odd
    /// number of lines and no middle edge: its single line is a dot.
    fn generate_local_maxima_single_beads(&mut self, generated_toolpaths: &mut Vec<VariableWidthLines>) {
        for node in self.graph.nodes.ids() {
            let Some(propagation) = &self.graph.nodes[node].data.beading else { continue };
            let beading = &propagation.beading;
            if beading.bead_widths.len() % 2 == 1 && self.graph.node_is_local_maximum(node, true) && !self.graph.node_is_central(node) {
                let inset_index = beading.bead_widths.len() / 2;
                if inset_index >= generated_toolpaths.len() {
                    generated_toolpaths.resize(inset_index + 1, Vec::new());
                }
                let mut line = ExtrusionLine::new(inset_index, true);
                let width = beading.bead_widths[inset_index];
                // (A little ring, so that it is a line with a length.)
                let r = width / 8;
                let n_segments = 6;
                let p = self.graph.nodes[node].p;
                for segment in 0..n_segments {
                    let a = (2.0 * std::f64::consts::PI / n_segments as f64 * segment as f64) as f32;
                    line.junctions.push(ExtrusionJunction { p: [p[0] + (r as f32 * a.cos()) as Coord, p[1] + (r as f32 * a.sin()) as Coord], w: width, perimeter_index: inset_index });
                }
                generated_toolpaths[inset_index].push(line);
            }
        }
    }
}

#[cfg(test)]
impl<'a> SkeletalTrapezoidation<'a> {
    /// What is wrong with the graph, for looking into a fault.
    pub fn faults(&self) -> Vec<String> {
        let g = &self.graph;
        let mut out = Vec::new();
        let (mut no_twin, mut bad_twin, mut bad_next, mut bad_prev, mut bad_join, mut starts, mut ends) = (0, 0, 0, 0, 0, 0, 0);
        for e in g.edges.ids() {
            let edge = &g.edges[e];
            match edge.twin {
                None => no_twin += 1,
                Some(t) => {
                    if g.edges[t].twin != Some(e) || g.edges[t].from != edge.to || g.edges[t].to != edge.from {
                        bad_twin += 1;
                    }
                }
            }
            match edge.next {
                None => ends += 1,
                Some(n) => {
                    if g.edges[n].prev != Some(e) {
                        bad_next += 1;
                    }
                    if g.edges[n].from != edge.to {
                        bad_join += 1;
                    }
                }
            }
            match edge.prev {
                None => starts += 1,
                Some(p) => {
                    if g.edges[p].next != Some(e) {
                        bad_prev += 1;
                    }
                }
            }
        }
        out.push(format!("edges {} nodes {} no_twin {no_twin} bad_twin {bad_twin} bad_next {bad_next} bad_prev {bad_prev} bad_join {bad_join} starts {starts} ends {ends}", g.edges.ids().len(), g.nodes.ids().len()));
        // The rounds of cells.
        let quad_starts: Vec<EdgeId> = g.edges.ids().into_iter().filter(|e| g.edges[*e].prev.is_none()).collect();
        let mut seen = std::collections::HashSet::new();
        for s in &quad_starts {
            if seen.contains(s) {
                continue;
            }
            let (mut at, mut steps, mut again) = (*s, 0, 0);
            loop {
                if !seen.insert(at) {
                    again += 1;
                }
                steps += 1;
                match g.next_unconnected(at) {
                    Some(n) if n != *s && steps < 100000 => at = n,
                    Some(_) => break,
                    None => {
                        out.push(format!("round from {s:?} ends in nothing after {steps}"));
                        break;
                    }
                }
            }
            out.push(format!("round from {s:?}: {steps} cells, {again} seen before"));
        }
        out
    }
}
