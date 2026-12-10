// Translated to Rust from OrcaSlicer (src/libslic3r/Arachne: utils/HalfEdge*.hpp,
// SkeletalTrapezoidationEdge.hpp, SkeletalTrapezoidationJoint.hpp,
// SkeletalTrapezoidationGraph.*), which took it from PrusaSlicer and CuraEngine.
// Copyright (c) 2022 Ultimaker B.V.; Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! The skeleton of a shape as a graph of half-edges: every edge has a
//! twin that runs the other way, and the edges round one cell of the
//! skeleton follow each other with `next`.

use super::beading::Beading;
use super::{dist, shorter_than, Coord, Pt};

/// A list whose members keep their number when others come or go (what
/// a linked list with pointers into it is in the original).
#[derive(Clone, Debug)]
pub struct List<T> {
    items: Vec<Option<T>>,
    before: Vec<Option<usize>>,
    after: Vec<Option<usize>>,
    head: Option<usize>,
    tail: Option<usize>,
    count: usize,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        List { items: Vec::new(), before: Vec::new(), after: Vec::new(), head: None, tail: None, count: 0 }
    }
}

impl<T> List<T> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn first(&self) -> Option<usize> {
        self.head
    }

    /// The one after `id` in the list's order.
    pub fn after(&self, id: usize) -> Option<usize> {
        self.after[id]
    }

    pub fn push_back(&mut self, item: T) -> usize {
        let id = self.items.len();
        self.items.push(Some(item));
        self.before.push(self.tail);
        self.after.push(None);
        match self.tail {
            Some(tail) => self.after[tail] = Some(id),
            None => self.head = Some(id),
        }
        self.tail = Some(id);
        self.count += 1;
        id
    }

    pub fn push_front(&mut self, item: T) -> usize {
        let id = self.items.len();
        self.items.push(Some(item));
        self.before.push(None);
        self.after.push(self.head);
        match self.head {
            Some(head) => self.before[head] = Some(id),
            None => self.tail = Some(id),
        }
        self.head = Some(id);
        self.count += 1;
        id
    }

    /// Takes `id` out; gives the one that came after it.
    pub fn erase(&mut self, id: usize) -> Option<usize> {
        if self.items[id].take().is_none() {
            return self.after[id];
        }
        let (before, after) = (self.before[id], self.after[id]);
        match before {
            Some(b) => self.after[b] = after,
            None => self.head = after,
        }
        match after {
            Some(a) => self.before[a] = before,
            None => self.tail = before,
        }
        self.count -= 1;
        after
    }

    pub fn has(&self, id: usize) -> bool {
        self.items.get(id).is_some_and(|i| i.is_some())
    }

    /// The numbers of all members, in the list's order.
    pub fn ids(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.count);
        let mut at = self.head;
        while let Some(id) = at {
            out.push(id);
            at = self.after[id];
        }
        out
    }
}

impl<T> std::ops::Index<usize> for List<T> {
    type Output = T;
    fn index(&self, id: usize) -> &T {
        self.items[id].as_ref().expect("a member that was taken out")
    }
}

impl<T> std::ops::IndexMut<usize> for List<T> {
    fn index_mut(&mut self, id: usize) -> &mut T {
        self.items[id].as_mut().expect("a member that was taken out")
    }
}

/// A point of a line to print: where, and how wide the line is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtrusionJunction {
    pub p: Pt,
    pub w: Coord,
    pub perimeter_index: usize,
}

/// The middle of a change in the number of lines, along an edge.
#[derive(Clone, Copy, Debug)]
pub struct TransitionMiddle {
    /// How far along the edge, from where it begins.
    pub pos: Coord,
    pub lower_bead_count: i32,
    /// How far from the outline this change lies.
    pub feature_radius: Coord,
}

/// An end of such a change.
#[derive(Clone, Copy, Debug)]
pub struct TransitionEnd {
    /// How far along the edge (the half that runs from low to high).
    pub pos: Coord,
    pub lower_bead_count: i32,
    /// Whether this is the end with the fewer lines.
    pub is_lower_end: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeType {
    /// From the Voronoi diagram.
    Normal,
    /// Added to it to make the skeleton.
    ExtraVd,
    /// Added where a change in the number of lines ends.
    TransitionEnd,
}

/// What an edge carries.
#[derive(Clone, Debug)]
pub struct EdgeData {
    pub kind: EdgeType,
    /// Whether the edge runs down the middle of the shape (not known
    /// at first).
    central: Option<bool>,
    pub transitions: Option<Vec<TransitionMiddle>>,
    pub transition_ends: Option<Vec<TransitionEnd>>,
    pub extrusion_junctions: Option<Vec<ExtrusionJunction>>,
}

impl EdgeData {
    pub fn new(kind: EdgeType) -> Self {
        EdgeData { kind, central: None, transitions: None, transition_ends: None, extrusion_junctions: None }
    }

    pub fn is_central(&self) -> bool {
        self.central == Some(true)
    }

    pub fn set_is_central(&mut self, b: bool) {
        self.central = Some(b);
    }

    pub fn central_is_set(&self) -> bool {
        self.central.is_some()
    }

    pub fn has_transitions(&self, ignore_empty: bool) -> bool {
        self.transitions.as_ref().is_some_and(|t| ignore_empty || !t.is_empty())
    }

    pub fn has_transition_ends(&self, ignore_empty: bool) -> bool {
        self.transition_ends.as_ref().is_some_and(|t| ignore_empty || !t.is_empty())
    }

    pub fn has_extrusion_junctions(&self, ignore_empty: bool) -> bool {
        self.extrusion_junctions.as_ref().is_some_and(|t| ignore_empty || !t.is_empty())
    }
}

/// The lines across the shape at a joint, and how far that was carried
/// from where it was worked out.
#[derive(Clone, Debug)]
pub struct BeadingPropagation {
    pub beading: Beading,
    pub dist_to_bottom_source: Coord,
    pub dist_from_top_source: Coord,
    pub is_upward_propagated_only: bool,
}

impl BeadingPropagation {
    pub fn new(beading: Beading) -> Self {
        BeadingPropagation { beading, dist_to_bottom_source: 0, dist_from_top_source: 0, is_upward_propagated_only: false }
    }
}

/// What a joint carries.
#[derive(Clone, Debug)]
pub struct Joint {
    pub distance_to_boundary: Coord,
    pub bead_count: Coord,
    /// The room near the skeleton to leave free because this joint lies
    /// in the middle of a change, as a part of the inner line's width.
    pub transition_ratio: f32,
    pub beading: Option<BeadingPropagation>,
}

impl Default for Joint {
    fn default() -> Self {
        Joint { distance_to_boundary: -1, bead_count: -1, transition_ratio: 0.0, beading: None }
    }
}

pub type EdgeId = usize;
pub type NodeId = usize;
/// "No joint yet."
pub const NIL: usize = usize::MAX;

#[derive(Clone, Debug)]
pub struct Edge {
    pub data: EdgeData,
    pub twin: Option<EdgeId>,
    pub next: Option<EdgeId>,
    pub prev: Option<EdgeId>,
    pub from: NodeId,
    pub to: NodeId,
}

impl Edge {
    pub fn new(kind: EdgeType) -> Self {
        Edge { data: EdgeData::new(kind), twin: None, next: None, prev: None, from: NIL, to: NIL }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub data: Joint,
    pub p: Pt,
    pub incident_edge: Option<EdgeId>,
}

impl Node {
    pub fn new(p: Pt) -> Self {
        Node { data: Joint::default(), p, incident_edge: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub edges: List<Edge>,
    pub nodes: List<Node>,
}

/// The point of the line through `a` and `b` nearest to `p`.
pub fn nearest_on_infinite(a: Pt, b: Pt, p: Pt) -> Pt {
    let v = [(b[0] - a[0]) as f64, (b[1] - a[1]) as f64];
    let va = [(p[0] - a[0]) as f64, (p[1] - a[1]) as f64];
    let l2 = v[0] * v[0] + v[1] * v[1];
    if l2 == 0.0 {
        return a;
    }
    let t = (va[0] * v[0] + va[1] * v[1]) / l2;
    [(a[0] as f64 + t * v[0]) as Coord, (a[1] as f64 + t * v[1]) as Coord]
}

/// The point of the piece from `a` to `b` nearest to `p`.
pub fn nearest_on_segment(a: Pt, b: Pt, p: Pt) -> Pt {
    let v = [(b[0] - a[0]) as f64, (b[1] - a[1]) as f64];
    let va = [(p[0] - a[0]) as f64, (p[1] - a[1]) as f64];
    let l2 = v[0] * v[0] + v[1] * v[1];
    if l2 == 0.0 {
        return a;
    }
    let t = (va[0] * v[0] + va[1] * v[1]) / l2;
    if t <= 0.0 {
        a
    } else if t >= 1.0 {
        b
    } else {
        [(a[0] as f64 + t * v[0]) as Coord, (a[1] as f64 + t * v[1]) as Coord]
    }
}

impl Graph {
    fn dtb(&self, node: NodeId) -> Coord {
        self.nodes[node].data.distance_to_boundary
    }

    /// Whether from this edge on one can get further from the outline.
    pub fn can_go_up(&self, edge: EdgeId, strict: bool) -> bool {
        let e = &self.edges[edge];
        if self.dtb(e.to) > self.dtb(e.from) {
            return true;
        }
        if self.dtb(e.to) < self.dtb(e.from) || strict {
            return false;
        }
        let mut outgoing = e.next;
        while outgoing != e.twin {
            let Some(out) = outgoing else { return false };
            if self.can_go_up(out, false) {
                return true;
            }
            let Some(twin) = self.edges[out].twin else { return false };
            if self.edges[twin].next.is_none() {
                return true;
            }
            outgoing = self.edges[twin].next;
        }
        false
    }

    /// Whether this edge runs away from the outline (of an edge and its
    /// twin exactly one does).
    pub fn is_upward(&self, edge: EdgeId) -> bool {
        let e = &self.edges[edge];
        if self.dtb(e.to) > self.dtb(e.from) {
            return true;
        }
        if self.dtb(e.to) < self.dtb(e.from) {
            return false;
        }
        let forward_up_dist = self.dist_to_go_up(edge);
        let backward_up_dist = e.twin.and_then(|twin| self.dist_to_go_up(twin));
        match (forward_up_dist, backward_up_dist) {
            (Some(f), Some(b)) => f < b,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            // (Any order will do, as long as the twin gets the other answer.)
            (None, None) => self.nodes[e.to].p < self.nodes[e.from].p,
        }
    }

    /// How far along the skeleton until it goes up, if it does.
    pub fn dist_to_go_up(&self, edge: EdgeId) -> Option<Coord> {
        let e = &self.edges[edge];
        if self.dtb(e.to) > self.dtb(e.from) {
            return Some(0);
        }
        if self.dtb(e.to) < self.dtb(e.from) {
            return None;
        }
        let mut ret: Option<Coord> = None;
        let mut outgoing = e.next;
        while outgoing != e.twin {
            let Some(out) = outgoing else { break };
            if let Some(dist_to_up) = self.dist_to_go_up(out) {
                ret = Some(ret.map_or(dist_to_up, |r| r.min(dist_to_up)));
            }
            let Some(twin) = self.edges[out].twin else { return None };
            if self.edges[twin].next.is_none() {
                return Some(0);
            }
            outgoing = self.edges[twin].next;
        }
        ret.map(|r| r + dist(self.nodes[e.to].p, self.nodes[e.from].p))
    }

    /// The twin of the last edge of this edge's cell (nothing when the
    /// cell runs round).
    pub fn next_unconnected(&self, edge: EdgeId) -> Option<EdgeId> {
        let mut result = edge;
        while let Some(next) = self.edges[result].next {
            result = next;
            if result == edge {
                return None;
            }
        }
        self.edges[result].twin
    }

    /// Whether more than two middle paths meet at this joint.
    pub fn node_is_multi_intersection(&self, node: NodeId) -> bool {
        let mut odd_path_count = 0;
        let start = self.nodes[node].incident_edge;
        let mut outgoing = start;
        loop {
            let Some(out) = outgoing else { return false };
            if self.edges[out].data.is_central() {
                odd_path_count += 1;
            }
            outgoing = self.edges[out].twin.and_then(|t| self.edges[t].next);
            if outgoing == start {
                break;
            }
        }
        odd_path_count > 2
    }

    pub fn node_is_central(&self, node: NodeId) -> bool {
        let start = self.nodes[node].incident_edge;
        let mut edge = start;
        loop {
            let Some(e) = edge else { return false };
            if self.edges[e].data.is_central() {
                return true;
            }
            let Some(twin) = self.edges[e].twin else { return false };
            edge = self.edges[twin].next;
            if edge == start {
                break;
            }
        }
        false
    }

    /// Whether this joint lies further from the outline than all round it.
    pub fn node_is_local_maximum(&self, node: NodeId, strict: bool) -> bool {
        if self.nodes[node].data.distance_to_boundary == 0 {
            return false;
        }
        let start = self.nodes[node].incident_edge;
        let mut edge = start;
        loop {
            let Some(e) = edge else { return false };
            if self.can_go_up(e, strict) {
                return false;
            }
            let Some(twin) = self.edges[e].twin else { return false };
            if self.edges[twin].next.is_none() {
                return false;
            }
            edge = self.edges[twin].next;
            if edge == start {
                break;
            }
        }
        true
    }

    /// Takes out edges so short that their ends are as good as one point.
    pub fn collapse_small_edges(&mut self, snap_dist: Coord) {
        let should_collapse = |g: &Graph, a: NodeId, b: NodeId| shorter_than([g.nodes[a].p[0] - g.nodes[b].p[0], g.nodes[a].p[1] - g.nodes[b].p[1]], snap_dist);
        let mut edge_it = self.edges.first();
        while let Some(current) = edge_it {
            if self.edges[current].prev.is_some() {
                edge_it = self.edges.after(current);
                continue;
            }
            let quad_start = current;
            let mut quad_end = quad_start;
            while let Some(next) = self.edges[quad_end].next {
                quad_end = next;
            }
            let quad_mid = if self.edges[quad_start].next == Some(quad_end) { None } else { self.edges[quad_start].next };
            let mut edge_it_is_updated = false;
            // (Taking an edge out while standing on it: step on first.)
            let safely_remove = |g: &mut Graph, to_be_removed: EdgeId, edge_it: &mut Option<EdgeId>, updated: &mut bool| {
                if *edge_it == Some(to_be_removed) {
                    *edge_it = g.edges.erase(to_be_removed);
                    *updated = true;
                } else {
                    g.edges.erase(to_be_removed);
                }
            };
            if let Some(quad_mid) = quad_mid.filter(|m| should_collapse(self, self.edges[*m].from, self.edges[*m].to)) {
                let Some(mid_twin) = self.edges[quad_mid].twin else {
                    // (An edge without a twin should not be: leave it.)
                    edge_it = self.edges.after(current);
                    continue;
                };
                let mid_from = self.edges[quad_mid].from;
                let mut count = 0;
                let mut edge_from_3 = Some(quad_end);
                while let Some(e3) = edge_from_3.filter(|e| *e != mid_twin) {
                    self.edges[e3].from = mid_from;
                    let Some(twin) = self.edges[e3].twin else { break };
                    self.edges[twin].to = mid_from;
                    count += 1;
                    if count > 1000 {
                        break;
                    }
                    edge_from_3 = self.edges[twin].next;
                }
                // (The joint the edge began at may know just this edge.)
                if self.nodes[mid_from].incident_edge == Some(quad_mid) {
                    self.nodes[mid_from].incident_edge = match self.edges[mid_twin].next {
                        Some(next) => Some(next),
                        None => self.edges[quad_mid].prev.and_then(|p| self.edges[p].twin),
                    };
                }
                let mid_to = self.edges[quad_mid].to;
                self.nodes.erase(mid_to);
                let (mid_prev, mid_next) = (self.edges[quad_mid].prev, self.edges[quad_mid].next);
                if let Some(p) = mid_prev {
                    self.edges[p].next = mid_next;
                }
                if let Some(n) = mid_next {
                    self.edges[n].prev = mid_prev;
                }
                let (twin_prev, twin_next) = (self.edges[mid_twin].prev, self.edges[mid_twin].next);
                if let Some(n) = twin_next {
                    self.edges[n].prev = twin_prev;
                }
                if let Some(p) = twin_prev {
                    self.edges[p].next = twin_next;
                }
                safely_remove(self, mid_twin, &mut edge_it, &mut edge_it_is_updated);
                safely_remove(self, quad_mid, &mut edge_it, &mut edge_it_is_updated);
            }
            // (The first and last edge of the cell as good as on top of
            // each other: the whole cell goes.)
            if should_collapse(self, self.edges[quad_start].from, self.edges[quad_end].to) && should_collapse(self, self.edges[quad_start].to, self.edges[quad_end].from) {
                let (start_twin, end_twin) = (self.edges[quad_start].twin, self.edges[quad_end].twin);
                let end_to = self.edges[quad_end].to;
                let end_from = self.edges[quad_end].from;
                if let Some(st) = start_twin {
                    self.edges[st].to = end_to;
                }
                self.nodes[end_to].incident_edge = end_twin;
                if self.nodes[end_from].incident_edge == Some(quad_end) {
                    self.nodes[end_from].incident_edge = match end_twin.and_then(|t| self.edges[t].next) {
                        Some(next) => Some(next),
                        None => self.edges[quad_end].prev.and_then(|p| self.edges[p].twin),
                    };
                }
                let start_from = self.edges[quad_start].from;
                self.nodes.erase(start_from);
                if let Some(st) = start_twin {
                    self.edges[st].twin = end_twin;
                }
                if let Some(et) = end_twin {
                    self.edges[et].twin = start_twin;
                }
                safely_remove(self, quad_start, &mut edge_it, &mut edge_it_is_updated);
                safely_remove(self, quad_end, &mut edge_it, &mut edge_it_is_updated);
            }
            if !edge_it_is_updated {
                edge_it = self.edges.after(current);
            }
        }
    }

    /// From where `prev_edge` ends: an edge straight to the outline
    /// (the piece from `start_source_point` to `end_source_point`) and
    /// one back. `prev_edge` becomes the one back.
    pub fn make_rib(&mut self, prev_edge: &mut EdgeId, start_source_point: Pt, end_source_point: Pt) {
        let prev_to = self.edges[*prev_edge].to;
        let p = nearest_on_infinite(start_source_point, end_source_point, self.nodes[prev_to].p);
        let d = dist(self.nodes[prev_to].p, p);
        self.nodes[prev_to].data.distance_to_boundary = d;
        let node = self.nodes.push_front(Node::new(p));
        self.nodes[node].data.distance_to_boundary = 0;
        let forth_edge = self.edges.push_front(Edge::new(EdgeType::ExtraVd));
        let back_edge = self.edges.push_front(Edge::new(EdgeType::ExtraVd));
        self.edges[*prev_edge].next = Some(forth_edge);
        self.edges[forth_edge].prev = Some(*prev_edge);
        self.edges[forth_edge].from = prev_to;
        self.edges[forth_edge].to = node;
        self.edges[forth_edge].twin = Some(back_edge);
        self.edges[back_edge].twin = Some(forth_edge);
        self.edges[back_edge].from = node;
        self.edges[back_edge].to = prev_to;
        self.nodes[node].incident_edge = Some(back_edge);
        *prev_edge = back_edge;
    }

    /// The piece of outline this edge's cell belongs to.
    fn source(&self, edge: EdgeId) -> (Pt, Pt) {
        let mut from_edge = edge;
        while let Some(prev) = self.edges[from_edge].prev {
            from_edge = prev;
        }
        let mut to_edge = edge;
        while let Some(next) = self.edges[to_edge].next {
            to_edge = next;
        }
        (self.nodes[self.edges[from_edge].from].p, self.nodes[self.edges[to_edge].to].p)
    }

    /// Cuts `edge` at `mid_node` and adds an edge from there straight to
    /// the outline and one back. Gives the two halves of the edge.
    pub fn insert_rib(&mut self, edge: EdgeId, mid_node: NodeId) -> (EdgeId, EdgeId) {
        let edge_before = self.edges[edge].prev;
        let edge_after = self.edges[edge].next;
        let node_before = self.edges[edge].from;
        let node_after = self.edges[edge].to;
        let p = self.nodes[mid_node].p;
        let (a, b) = self.source(edge);
        let px = nearest_on_segment(a, b, p);
        let d = dist(p, px);
        self.nodes[mid_node].data.distance_to_boundary = d;
        // (At both ends of a change a whole number of lines fits.)
        self.nodes[mid_node].data.transition_ratio = 0.0;
        let source_node = self.nodes.push_back(Node::new(px));
        self.nodes[source_node].data.distance_to_boundary = 0;
        let first = edge;
        let second = self.edges.push_back(Edge::new(EdgeType::Normal));
        let outward_edge = self.edges.push_back(Edge::new(EdgeType::TransitionEnd));
        let inward_edge = self.edges.push_back(Edge::new(EdgeType::TransitionEnd));
        if let Some(before) = edge_before {
            self.edges[before].next = Some(first);
        }
        self.edges[first].next = Some(outward_edge);
        self.edges[outward_edge].next = None;
        self.edges[inward_edge].next = Some(second);
        self.edges[second].next = edge_after;
        if let Some(after) = edge_after {
            self.edges[after].prev = Some(second);
        }
        self.edges[second].prev = Some(inward_edge);
        self.edges[inward_edge].prev = None;
        self.edges[outward_edge].prev = Some(first);
        self.edges[first].prev = edge_before;
        self.edges[first].to = mid_node;
        self.edges[outward_edge].to = source_node;
        self.edges[inward_edge].to = mid_node;
        self.edges[second].to = node_after;
        self.edges[first].from = node_before;
        self.edges[outward_edge].from = mid_node;
        self.edges[inward_edge].from = source_node;
        self.edges[second].from = mid_node;
        self.nodes[node_before].incident_edge = Some(first);
        self.nodes[mid_node].incident_edge = Some(outward_edge);
        self.nodes[source_node].incident_edge = Some(inward_edge);
        if let Some(after) = edge_after {
            self.nodes[node_after].incident_edge = Some(after);
        }
        self.edges[first].data.set_is_central(true);
        self.edges[outward_edge].data.set_is_central(false);
        self.edges[inward_edge].data.set_is_central(false);
        self.edges[second].data.set_is_central(true);
        self.edges[outward_edge].twin = Some(inward_edge);
        self.edges[inward_edge].twin = Some(outward_edge);
        // (Not known yet.)
        self.edges[first].twin = None;
        self.edges[second].twin = None;
        (first, second)
    }

    /// A new joint at `mid` on `edge` (and on its twin), with ribs to
    /// the outline on both sides. Gives the last of the edges that take
    /// the place of `edge`.
    pub fn insert_node(&mut self, edge: EdgeId, mid: Pt, mid_node_bead_count: Coord) -> EdgeId {
        let mid_node = self.nodes.push_back(Node::new(mid));
        let twin = self.edges[edge].twin.expect("an edge of the skeleton has a twin");
        self.edges[edge].twin = None;
        self.edges[twin].twin = None;
        let left_pair = self.insert_rib(edge, mid_node);
        let right_pair = self.insert_rib(twin, mid_node);
        let (first_edge_replacing_input, last_edge_replacing_input) = left_pair;
        let (first_edge_replacing_twin, last_edge_replacing_twin) = right_pair;
        self.edges[first_edge_replacing_input].twin = Some(last_edge_replacing_twin);
        self.edges[last_edge_replacing_twin].twin = Some(first_edge_replacing_input);
        self.edges[last_edge_replacing_input].twin = Some(first_edge_replacing_twin);
        self.edges[first_edge_replacing_twin].twin = Some(last_edge_replacing_input);
        self.nodes[mid_node].data.bead_count = mid_node_bead_count;
        last_edge_replacing_input
    }
}
