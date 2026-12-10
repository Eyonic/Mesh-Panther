// Translated to Rust from OrcaSlicer (src/libslic3r/Arachne/WallToolPaths.*,
// utils/PolylineStitcher.*, utils/ExtrusionLine.*), which took it from
// PrusaSlicer, which took it from CuraEngine.
// Copyright (c) 2022 Ultimaker B.V.; Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! From an outline to its walls: prepares the outline, has the skeleton
//! made, and joins the pieces of line that come out into whole walls.

use std::collections::HashMap;

use super::beading::make_strategy;
use super::trapezoid::{SkeletalTrapezoidation, VariableWidthLines};
use super::*;

/// The settings of the walls (lengths in mm).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// The thinnest line laid.
    pub min_bead_width: f64,
    /// What is thinner than this gets no line at all.
    pub min_feature_size: f64,
    /// A loose middle line shorter than this many times its width is
    /// left out.
    pub min_length_factor: f64,
    /// Over what length the number of lines changes.
    pub wall_transition_length: f64,
    /// Corners of the outline sharper than this (degrees) get no
    /// change-over.
    pub wall_transition_angle: f64,
    /// How much a line's width may be off to save a change-over.
    pub wall_transition_filter_deviation: f64,
    /// Over how many lines round the middle a difference is spread.
    pub wall_distribution_count: i32,
    pub is_top_or_bottom_layer: bool,
    /// Pieces shorter than this may be taken out of a line...
    pub wall_maximum_resolution: Coord,
    /// ...when the line then moves no more than this.
    pub wall_maximum_deviation: Coord,
}

impl Params {
    /// The usual values for a nozzle of this size (mm).
    pub fn for_nozzle(nozzle: f64) -> Self {
        Params {
            min_bead_width: 0.85 * nozzle,
            min_feature_size: 0.25 * nozzle,
            min_length_factor: 0.5,
            wall_transition_length: nozzle,
            wall_transition_angle: 10.0,
            wall_transition_filter_deviation: 0.25 * nozzle,
            wall_distribution_count: 1,
            is_top_or_bottom_layer: false,
            wall_maximum_resolution: scaled(0.5),
            wall_maximum_deviation: scaled(0.025),
        }
    }
}

fn colinear_vertex_tolerance() -> i128 {
    100
}

fn maximum_extrusion_area_deviation() -> i128 {
    scaled(2.0) as i128
}

fn cross(a: Pt, b: Pt) -> i128 {
    a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128
}

/// How far `p` lies from the line through `a` and `b`, squared.
fn distance_to_infinite_squared(p: Pt, a: Pt, b: Pt) -> f64 {
    let v = [(b[0] - a[0]) as f64, (b[1] - a[1]) as f64];
    let va = [(p[0] - a[0]) as f64, (p[1] - a[1]) as f64];
    let l2 = v[0] * v[0] + v[1] * v[1];
    if l2 == 0.0 {
        return va[0] * va[0] + va[1] * va[1];
    }
    let t = (va[0] * v[0] + va[1] * v[1]) / l2;
    (t * v[0] - va[0]).powi(2) + (t * v[1] - va[1]).powi(2)
}

/// Where the lines through `a1`,`b1` and through `a2`,`b2` cross.
fn intersection_infinite(a1: Pt, b1: Pt, a2: Pt, b2: Pt) -> Option<Pt> {
    let v12 = [(a2[0] - a1[0]) as f64, (a2[1] - a1[1]) as f64];
    let v1 = [(b1[0] - a1[0]) as f64, (b1[1] - a1[1]) as f64];
    let v2 = [(b2[0] - a2[0]) as f64, (b2[1] - a2[1]) as f64];
    let denom = v1[0] * v2[1] - v1[1] * v2[0];
    if denom.abs() < 1e-4 {
        return None;
    }
    let t1 = (v12[0] * v2[1] - v12[1] * v2[0]) / denom;
    let result = [a1[0] as f64 + t1 * v1[0], a1[1] as f64 + t1 * v1[1]];
    if result.iter().any(|c| !c.is_finite() || c.abs() > 4e18) {
        return None;
    }
    Some([result[0] as Coord, result[1] as Coord])
}

/// Takes points out of a ring that is drawn finer than needed: those on
/// pieces shorter than the smallest piece, unless the ring would then
/// move more than the allowed error.
pub fn simplify_polygon(points: &mut Vec<Pt>, smallest_line_segment_squared: i128, allowed_error_distance_squared: i128) {
    if points.len() < 3 {
        points.clear();
        return;
    }
    if points.len() == 3 {
        return;
    }
    let count = points.len();
    let mut new_path: Vec<Pt> = Vec::new();
    let mut previous = points[count - 1];
    let mut previous_previous = points[count - 2];
    let mut current = points[0];
    // (The area cut off is kept track of as a fan from the origin.)
    let mut accumulated_area_removed = cross(previous, current);
    for point_idx in 0..count {
        current = points[point_idx % count];
        let next = if point_idx + 1 < count {
            points[point_idx + 1]
        } else if point_idx + 1 == count && new_path.len() > 1 {
            new_path[0]
        } else {
            points[(point_idx + 1) % count]
        };
        let removed_area_next = cross(current, next);
        let negative_area_closing = cross(next, previous);
        accumulated_area_removed += removed_area_next;
        let length2 = vsize2(sub(current, previous));
        if length2 < (scaled(0.005) as i128).pow(2) {
            continue;
        }
        let area_removed_so_far = accumulated_area_removed + negative_area_closing;
        let base_length_2 = vsize2(sub(next, previous));
        if base_length_2 == 0 {
            // (Back and forth over the same line.)
            continue;
        }
        let height_2 = (area_removed_so_far as f64 * area_removed_so_far as f64 / base_length_2 as f64) as i128;
        if height_2 <= colinear_vertex_tolerance().pow(2) && distance_to_infinite_squared(current, previous, next).sqrt() <= colinear_vertex_tolerance() as f64 {
            continue;
        }
        if length2 < smallest_line_segment_squared && height_2 <= allowed_error_distance_squared {
            let next_length2 = vsize2(sub(current, next));
            if next_length2 > 4 * smallest_line_segment_squared {
                // (A short piece before a long one: move the point to
                // where the pieces round it cross, so that the long one
                // keeps its direction.)
                let intersection = intersection_infinite(previous_previous, previous, current, next);
                let far = |p: Pt, q: Pt| ((p[0] - q[0]) as f64).powi(2) + ((p[1] - q[1]) as f64).powi(2) > smallest_line_segment_squared as f64;
                if let Some(intersection_point) = intersection.filter(|i| distance_to_infinite_squared(*i, previous, current) <= allowed_error_distance_squared as f64 && !far(*i, previous) && !far(*i, next)) {
                    current = intersection_point;
                    if !new_path.is_empty() {
                        new_path.pop();
                        previous = previous_previous;
                    }
                }
            } else {
                continue;
            }
        }
        accumulated_area_removed = removed_area_next;
        previous_previous = previous;
        previous = current;
        new_path.push(current);
    }
    *points = new_path;
}

/// Takes out pieces that go back over the piece before them.
pub fn remove_degenerate_verts(polys: &mut Vec<Vec<Pt>>) {
    let is_degenerate = |last: Pt, now: Pt, next: Pt| -> bool {
        let (last_line, next_line) = (sub(now, last), sub(next, now));
        dot(last_line, next_line) == -(vsize(last_line) as i128) * vsize(next_line) as i128
    };
    let mut poly_idx = 0;
    while poly_idx < polys.len() {
        let poly = &polys[poly_idx];
        let mut result: Vec<Pt> = Vec::new();
        let mut is_changed = false;
        for idx in 0..poly.len() {
            let last = if result.is_empty() { poly[poly.len() - 1] } else { result[result.len() - 1] };
            if idx + 1 == poly.len() && result.is_empty() {
                break;
            }
            let next = if idx + 1 == poly.len() { result[0] } else { poly[idx + 1] };
            if is_degenerate(last, poly[idx], next) {
                is_changed = true;
                while result.len() > 1 && is_degenerate(result[result.len() - 2], result[result.len() - 1], next) {
                    result.pop();
                }
            } else {
                result.push(poly[idx]);
            }
        }
        if is_changed {
            if result.len() > 2 {
                polys[poly_idx] = result;
            } else {
                polys.remove(poly_idx);
                continue;
            }
        }
        poly_idx += 1;
    }
}

impl ExtrusionLine {
    /// How long the line is.
    pub fn length(&self) -> i64 {
        let mut len = 0;
        for pair in self.junctions.windows(2) {
            len += dist(pair[1].p, pair[0].p);
        }
        if self.is_closed && self.junctions.len() > 1 {
            len += dist(self.junctions[0].p, self.junctions[self.junctions.len() - 1].p);
        }
        len
    }

    /// How much the plastic laid changes when point B is left out
    /// between A and C and the line gets one width there.
    fn extrusion_area_deviation_error(a: ExtrusionJunction, b: ExtrusionJunction, c: ExtrusionJunction) -> i128 {
        let ab_length = dist(b.p, a.p) as i128;
        let bc_length = dist(c.p, b.p) as i128;
        let width_diff = (b.w - a.w).abs().max((c.w - b.w).abs()) as i128;
        if width_diff > 1 {
            let ab_weight = ((a.w + b.w) / 2) as i128;
            let bc_weight = ((b.w + c.w) / 2) as i128;
            if ab_length + bc_length == 0 {
                return 0;
            }
            let weighted_average_width = (ab_length * ab_weight + bc_length * bc_weight) / (ab_length + bc_length);
            let ac_length = dist(c.p, a.p) as i128;
            ((ab_weight * ab_length + bc_weight * bc_length) - (weighted_average_width * ac_length)).abs()
        } else if ab_length > bc_length {
            width_diff * bc_length
        } else {
            width_diff * ab_length
        }
    }

    /// Takes points out of a line that is drawn finer than needed,
    /// without moving it more than allowed or changing the plastic it
    /// lays by more than allowed.
    pub fn simplify(&mut self, smallest_line_segment_squared: i128, allowed_error_distance_squared: i128, maximum_extrusion_area_deviation: i128) {
        let min_path_size = if self.is_closed { 3 } else { 2 };
        if self.junctions.len() <= min_path_size {
            return;
        }
        let junctions = &self.junctions;
        let count = junctions.len();
        // (The first and last point stay: of a line that runs round they
        // are the same point.)
        let mut new_junctions: Vec<ExtrusionJunction> = vec![junctions[0]];
        let mut previous = junctions[0];
        let mut previous_previous = if self.is_closed { junctions[count - 2] } else { junctions[0] };
        let initial = junctions[1];
        let mut accumulated_area_removed = cross(previous.p, initial.p);
        let end = count - if self.is_closed { 0 } else { 1 };
        for point_idx in 1..end {
            let is_last = point_idx + 1 == count;
            let current = if is_last { new_junctions[0] } else { junctions[point_idx] };
            if self.is_closed && new_junctions.len() + (count - point_idx) <= 3 {
                new_junctions.push(current);
                continue;
            }
            let spill_over = self.is_closed && point_idx + 2 >= count && point_idx + 2 - count < new_junctions.len();
            let next = if spill_over { new_junctions[point_idx + 2 - count] } else { junctions[(point_idx + 1).min(count - 1)] };
            let removed_area_next = cross(current.p, next.p);
            let negative_area_closing = cross(next.p, previous.p);
            accumulated_area_removed += removed_area_next;
            let length2 = vsize2(sub(current.p, previous.p));
            if length2 < (scaled(0.005) as i128).pow(2) {
                continue;
            }
            let area_removed_so_far = accumulated_area_removed + negative_area_closing;
            let base_length_2 = vsize2(sub(next.p, previous.p));
            if base_length_2 == 0 {
                continue;
            }
            let height_2 = (area_removed_so_far as f64 * area_removed_so_far as f64 / base_length_2 as f64) as i128;
            let extrusion_area_error = Self::extrusion_area_deviation_error(previous, current, next);
            if height_2 <= colinear_vertex_tolerance().pow(2) && distance_to_infinite_squared(current.p, previous.p, next.p).sqrt() <= colinear_vertex_tolerance() as f64 && extrusion_area_error <= maximum_extrusion_area_deviation {
                continue;
            }
            if length2 < smallest_line_segment_squared && height_2 <= allowed_error_distance_squared {
                let next_length2 = vsize2(sub(current.p, next.p));
                if next_length2 > 4 * smallest_line_segment_squared {
                    let intersection = intersection_infinite(previous_previous.p, previous.p, current.p, next.p);
                    let dist_greater = |p1: Pt, p2: Pt, threshold: i128| -> bool {
                        let v = [(p1[0] - p2[0]).abs() as i128, (p1[1] - p2[1]).abs() as i128];
                        v[0] > threshold || v[1] > threshold || v[0] * v[0] + v[1] * v[1] > threshold
                    };
                    let usable = intersection.filter(|i| distance_to_infinite_squared(*i, previous.p, current.p) <= allowed_error_distance_squared as f64 && !dist_greater(*i, previous.p, smallest_line_segment_squared) && !dist_greater(*i, current.p, smallest_line_segment_squared));
                    if let Some(intersection_point) = usable {
                        let new_to_add = ExtrusionJunction { p: intersection_point, w: current.w, perimeter_index: current.perimeter_index };
                        if !new_junctions.is_empty() {
                            new_junctions.pop();
                            previous = previous_previous;
                        }
                        accumulated_area_removed = removed_area_next;
                        previous_previous = previous;
                        previous = new_to_add;
                        new_junctions.push(new_to_add);
                        continue;
                    }
                } else {
                    continue;
                }
            }
            accumulated_area_removed = removed_area_next;
            previous_previous = previous;
            previous = current;
            new_junctions.push(current);
        }
        if self.is_closed {
            let last = new_junctions[new_junctions.len() - 1].p;
            new_junctions[0].p = last;
        } else {
            new_junctions.push(junctions[count - 1]);
        }
        self.junctions = new_junctions;
    }
}

/// Joins pieces of line whose ends lie close together into longer lines
/// and into rings.
fn stitch(lines: &[ExtrusionLine], result_lines: &mut Vec<ExtrusionLine>, result_polygons: &mut Vec<ExtrusionLine>, max_stitch_distance: Coord, snap_distance: Coord) {
    if lines.is_empty() {
        return;
    }
    let cell = max_stitch_distance.max(1);
    let key = |p: Pt| -> (i64, i64) { (p[0].div_euclid(cell), p[1].div_euclid(cell)) };
    // Both ends of every piece, findable by where they lie.
    let mut grid: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (line_idx, line) in lines.iter().enumerate() {
        if line.junctions.is_empty() {
            continue;
        }
        grid.entry(key(line.junctions[0].p)).or_default().push((line_idx, 0));
        grid.entry(key(line.junctions[line.junctions.len() - 1].p)).or_default().push((line_idx, line.junctions.len() - 1));
    }
    let point_of = |end: (usize, usize)| lines[end.0].junctions[end.1].p;
    let mut processed = vec![false; lines.len()];
    for line_idx in 0..lines.len() {
        if processed[line_idx] || lines[line_idx].junctions.is_empty() {
            continue;
        }
        processed[line_idx] = true;
        let line = &lines[line_idx];
        let mut should_close = line.is_odd;
        let mut chain = line.clone();
        let mut closest_is_closing_polygon = false;
        // (First the way it runs, then the other way round.)
        for go_in_reverse_direction in [false, true] {
            if go_in_reverse_direction {
                chain.junctions.reverse();
            }
            let mut chain_length: i64 = chain.junctions.windows(2).map(|w| dist(w[1].p, w[0].p)).sum();
            loop {
                let from = chain.junctions[chain.junctions.len() - 1].p;
                let mut closest: Option<(usize, usize)> = None;
                let mut closest_distance = Coord::MAX;
                let (kx, ky) = key(from);
                'near: for x in kx - 1..=kx + 1 {
                    for y in ky - 1..=ky + 1 {
                        for nearby in grid.get(&(x, y)).into_iter().flatten().copied() {
                            let mut is_closing_segment = false;
                            let mut d = dist(point_of(nearby), from);
                            if d > max_stitch_distance {
                                continue;
                            }
                            if vsize2(sub(point_of(nearby), chain.junctions[0].p)) < snap_distance as i128 * snap_distance as i128 {
                                // (Not a ring of a few short pieces: it
                                // may yet grow into a longer line.)
                                if chain_length + d < 3 * max_stitch_distance || chain.junctions.len() <= 2 {
                                    continue;
                                }
                                is_closing_segment = true;
                                if !should_close {
                                    d += scaled(0.01);
                                } else {
                                    d -= scaled(0.01);
                                }
                            } else if processed[nearby.0] {
                                continue;
                            }
                            let nearby_would_be_reversed = (nearby.1 != 0) != go_in_reverse_direction;
                            // (Only a middle line may be turned round.)
                            if !lines[nearby.0].is_odd && nearby_would_be_reversed {
                                continue;
                            }
                            if chain.is_odd != lines[nearby.0].is_odd {
                                continue;
                            }
                            if d < closest_distance {
                                closest_distance = d;
                                closest = Some(nearby);
                                closest_is_closing_polygon = is_closing_segment;
                            }
                            if d < snap_distance {
                                break 'near;
                            }
                        }
                    }
                }
                let Some(closest) = closest.filter(|_| !closest_is_closing_polygon) else { break };
                let segment_dist = dist(chain.junctions[chain.junctions.len() - 1].p, point_of(closest));
                let old_size = chain.junctions.len();
                let skip = usize::from(segment_dist < snap_distance);
                let other = &lines[closest.0].junctions;
                if closest.1 == 0 {
                    chain.junctions.extend(other.iter().skip(skip).copied());
                } else {
                    chain.junctions.extend(other.iter().rev().skip(skip).copied());
                }
                for i in old_size.max(1)..chain.junctions.len() {
                    chain_length += dist(chain.junctions[i].p, chain.junctions[i - 1].p);
                }
                // (An even line joined to a middle line is not closed.)
                should_close &= !lines[closest.0].is_odd;
                processed[closest.0] = true;
            }
            if closest_is_closing_polygon {
                if go_in_reverse_direction {
                    chain.junctions.reverse();
                }
                break;
            }
        }
        if closest_is_closing_polygon {
            result_polygons.push(chain);
        } else {
            if !line.is_odd {
                // (It was gone over the other way round last: back.)
                chain.junctions.reverse();
            }
            result_lines.push(chain);
        }
    }
}

/// The walls of one shape, and what is left inside them.
pub struct WallToolPaths {
    /// Per wall, counted from the outside, its lines.
    pub toolpaths: Vec<VariableWidthLines>,
    /// The rings round what the walls leave free (to be laid over each
    /// other by the even-odd rule).
    pub inner_contour: Vec<Vec<Pt>>,
}

impl WallToolPaths {
    /// The walls of `outline` (rings that do not cross; outer ones
    /// against the clock, holes with it): the outermost `bead_width_0`
    /// wide and the others `bead_width_x`, at most `inset_count` from
    /// each side, the outermost `wall_0_inset` further in.
    pub fn generate(outline: &[Vec<Pt>], bead_width_0: Coord, bead_width_x: Coord, inset_count: usize, wall_0_inset: Coord, layer_height: f64, params: &Params) -> Option<WallToolPaths> {
        let mut out = WallToolPaths { toolpaths: Vec::new(), inner_contour: Vec::new() };
        if inset_count < 1 {
            out.inner_contour = outline.to_vec();
            return Some(out);
        }
        let smallest_segment = params.wall_maximum_resolution as i128;
        let allowed_distance = params.wall_maximum_deviation as i128;
        let transitioning_angle = params.wall_transition_angle.to_radians();
        let discretization_step_size = scaled(0.8);
        let mut prepared_outline: Vec<Vec<Pt>> = outline.to_vec();
        let mut p = 0;
        while p < prepared_outline.len() {
            simplify_polygon(&mut prepared_outline[p], smallest_segment * smallest_segment, allowed_distance * allowed_distance);
            if prepared_outline[p].len() < 3 {
                prepared_outline.remove(p);
            } else {
                p += 1;
            }
        }
        remove_degenerate_verts(&mut prepared_outline);
        // (Rings smaller than half a line squared are no use.)
        let small_area_length = bead_width_0 as f64 / 2.0;
        let area = |poly: &Vec<Pt>| -> f64 { (0..poly.len()).map(|i| cross(poly[i], poly[(i + 1) % poly.len()]) as f64).sum::<f64>() / 2.0 };
        prepared_outline.retain(|poly| !(area(poly) >= 0.0 && area(poly) < small_area_length * small_area_length));
        if prepared_outline.iter().map(area).sum::<f64>() <= 0.0 {
            return Some(out);
        }
        // (The width of a line with round sides that takes this room.)
        let width_from_spacing = |spacing: Coord| unscaled(spacing) + layer_height * (1.0 - 0.25 * std::f64::consts::PI);
        let external_perimeter_extrusion_width = width_from_spacing(bead_width_0);
        let perimeter_extrusion_width = width_from_spacing(bead_width_x);
        let wall_transition_length = scaled(params.wall_transition_length);
        let min_bead_width = scaled(params.min_bead_width);
        // When a middle line is split in two, and when one is added
        // between two.
        let wall_split_middle_threshold = (2.0 * unscaled(min_bead_width) / external_perimeter_extrusion_width - 1.0).clamp(0.01, 0.99);
        let wall_add_middle_threshold = (unscaled(min_bead_width) / perimeter_extrusion_width).clamp(0.01, 0.99);
        let max_bead_count = 2 * inset_count as Coord;
        let beading_strat = make_strategy(
            bead_width_0,
            bead_width_x,
            wall_transition_length,
            transitioning_angle,
            true,
            min_bead_width,
            scaled(params.min_feature_size),
            wall_split_middle_threshold,
            wall_add_middle_threshold,
            max_bead_count,
            wall_0_inset,
            params.wall_distribution_count,
            0.5,
        );
        let transition_filter_dist = scaled(100.0);
        let allowed_filter_deviation = scaled(params.wall_transition_filter_deviation);
        let mut wall_maker = SkeletalTrapezoidation::new(&prepared_outline, &beading_strat, beading_strat.transitioning_angle(), discretization_step_size, transition_filter_dist, allowed_filter_deviation, wall_transition_length);
        if !wall_maker.valid {
            // (The skeleton could not be made of this outline.)
            return None;
        }
        out.toolpaths = wall_maker.generate_toolpaths(false);
        stitch_tool_paths(&mut out.toolpaths, bead_width_x);
        remove_small_lines(&mut out.toolpaths, params);
        out.separate_out_inner_contour();
        // Simplify the lines.
        let (res2, dev2) = (smallest_segment * smallest_segment, allowed_distance * allowed_distance);
        for lines in &mut out.toolpaths {
            for line in lines.iter_mut() {
                line.simplify(res2, dev2, maximum_extrusion_area_deviation());
            }
        }
        out.toolpaths.retain(|lines| !lines.is_empty());
        Some(out)
    }

    /// The lines of no width mark where the walls end: they are taken
    /// out as the outline of what is left inside.
    fn separate_out_inner_contour(&mut self) {
        let mut actual_toolpaths: Vec<VariableWidthLines> = Vec::new();
        self.inner_contour.clear();
        for inset in std::mem::take(&mut self.toolpaths) {
            if inset.is_empty() {
                continue;
            }
            // (As the original has it: the first point of the last line
            // decides.)
            let mut is_contour = false;
            for line in &inset {
                if let Some(j) = line.junctions.first() {
                    is_contour = j.w == 0;
                }
            }
            if is_contour {
                for line in &inset {
                    if !line.is_odd && line.is_closed {
                        self.inner_contour.push(line.junctions.iter().map(|j| j.p).collect());
                    }
                }
            } else {
                actual_toolpaths.push(inset);
            }
        }
        self.toolpaths = actual_toolpaths;
    }
}

fn stitch_tool_paths(toolpaths: &mut [VariableWidthLines], bead_width_x: Coord) {
    // (Where a line of no width has a joint, gaps of up to a line's
    // width can be: no further than that.)
    let stitch_distance = bead_width_x - 1;
    for wall_lines in toolpaths.iter_mut() {
        let mut stitched_polylines = Vec::new();
        let mut closed_polygons = Vec::new();
        stitch(wall_lines, &mut stitched_polylines, &mut closed_polygons, stitch_distance, scaled(0.01));
        *wall_lines = stitched_polylines;
        for mut wall_polygon in closed_polygons {
            if wall_polygon.junctions.is_empty() {
                continue;
            }
            let (first, last) = (wall_polygon.junctions[0], wall_polygon.junctions[wall_polygon.junctions.len() - 1]);
            if first.p != last.p && (((last.p[0] - first.p[0]) as f64).hypot((last.p[1] - first.p[1]) as f64)) < stitch_distance as f64 {
                wall_polygon.junctions.push(first);
            }
            wall_polygon.is_closed = true;
            wall_lines.push(wall_polygon);
        }
    }
}

/// Whether the ring through these points is shorter than `check_length`.
fn shorter_than_length(line: &ExtrusionLine, check_length: Coord) -> bool {
    let Some(mut p0) = line.junctions.last().map(|j| j.p) else { return true };
    let mut length = 0;
    for j in &line.junctions {
        length += dist(p0, j.p);
        if length >= check_length {
            return false;
        }
        p0 = j.p;
    }
    true
}

/// Loose middle lines too short to be worth laying are left out.
fn remove_small_lines(toolpaths: &mut [VariableWidthLines], params: &Params) {
    for inset in toolpaths.iter_mut() {
        let mut line_idx = 0;
        while line_idx < inset.len() {
            let line = &inset[line_idx];
            let min_width = line.junctions.iter().map(|j| j.w).min().unwrap_or(Coord::MAX);
            let least = if params.is_top_or_bottom_layer { min_width / 2 } else { (min_width as f64 * params.min_length_factor) as Coord };
            if line.is_odd && !line.is_closed && shorter_than_length(line, least) {
                inset.swap_remove(line_idx);
            } else {
                line_idx += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f64, h: f64) -> Vec<Vec<Pt>> {
        vec![vec![[0, 0], [scaled(w), 0], [scaled(w), scaled(h)], [0, scaled(h)]]]
    }

    /// Of a wall that stands upright: where its long lines lie across it
    /// (mm from the left side) and how wide they are (mm).
    fn across(walls: &WallToolPaths) -> Vec<(f64, f64)> {
        let mut found: Vec<(f64, f64)> = Vec::new();
        for line in walls.toolpaths.iter().flatten() {
            for pair in line.junctions.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if (a.p[0] - b.p[0]).abs() < 2000 && (a.p[1] - b.p[1]).abs() > scaled(2.0) && (a.p[1] + b.p[1]) / 2 > scaled(8.0) && (a.p[1] + b.p[1]) / 2 < scaled(22.0) {
                    let x = (unscaled(a.p[0]) * 100.0).round() / 100.0;
                    if !found.iter().any(|f| (f.0 - x).abs() < 0.02) {
                        found.push((x, (unscaled(a.w) * 100.0).round() / 100.0));
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }

    #[test]
    fn thin_walls_get_the_lines_the_original_gives() {
        // Outer walls 0.42 wide, the others 0.44 (as room: less by what
        // the round sides take at 0.2 mm high), three walls asked, a
        // 0.4 mm nozzle. What PrusaSlicer's Arachne gives for the same.
        let room = |w: f64| scaled(w - 0.2 * (1.0 - 0.25 * std::f64::consts::PI));
        let params = Params::for_nozzle(0.4);
        let walls = |wide: f64| WallToolPaths::generate(&rect(wide, 30.0), room(0.42), room(0.44), 3, 0, 0.2, &params).unwrap();
        // 1.0 mm: two lines.
        let lines = across(&walls(1.0));
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!((lines[0].0 - 0.25).abs() < 0.03 && (lines[1].0 - 0.75).abs() < 0.03, "{lines:?}");
        // 1.5 mm: four.
        assert_eq!(across(&walls(1.5)).len(), 4, "{:?}", across(&walls(1.5)));
        // 1.9 mm: five, the middle one thinnest.
        let lines = across(&walls(1.9));
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!((lines[2].0 - 0.95).abs() < 0.02 && lines[2].1 < lines[1].1, "{lines:?}");
        // 2.4 mm: six.
        assert_eq!(across(&walls(2.4)).len(), 6, "{:?}", across(&walls(2.4)));
        // Wide enough for all walls: three a side at their own widths,
        // and the room inside them left over.
        let wide = walls(10.0);
        let lines = across(&wide);
        assert_eq!(lines.len(), 6, "{lines:?}");
        assert!(!wide.inner_contour.is_empty());
    }

    #[test]
    fn an_outline_whose_diagram_comes_out_wrong_is_repaired() {
        // A real outline (a U of 4.4 mm thick with round corners) for
        // which the Voronoi diagram as it comes has an edge through the
        // outline. Unrepaired, cells of the skeleton have no neighbour
        // and the same pieces of wall come out many times over.
        let text = include_str!("../../tests/data/arachne-ring.txt");
        let rings: Vec<Vec<Pt>> = text
            .lines()
            .map(|l| {
                l.split(',')
                    .map(|p| {
                        let mut v = p.split(' ').map(|c| c.parse::<i64>().unwrap());
                        [v.next().unwrap(), v.next().unwrap()]
                    })
                    .collect()
            })
            .collect();
        let room = |w: f64| scaled(w - 0.2 * (1.0 - 0.25 * std::f64::consts::PI));
        let strat = make_strategy(room(0.42), room(0.44), scaled(0.4), 10f64.to_radians(), true, scaled(0.34), scaled(0.1), 0.5, 0.5, 6, 0, 1, 0.5);
        let maker = SkeletalTrapezoidation::new(&rings, &strat, strat.transitioning_angle(), scaled(0.8), scaled(100.0), scaled(0.1), scaled(0.4));
        assert!(maker.valid);
        let faults = maker.faults();
        assert!(faults[0].contains("no_twin 0 bad_twin 0 bad_next 0 bad_prev 0 bad_join 0") && !faults.iter().any(|f| f.contains("ends in nothing")), "{faults:?}");
        let walls = WallToolPaths::generate(&rings, room(0.42), room(0.44), 3, 0, 0.2, &Params::for_nozzle(0.4)).unwrap();
        let round: i64 = rings[0].iter().zip(rings[0].iter().cycle().skip(1)).map(|(a, b)| dist(*a, *b)).sum();
        assert_eq!(walls.toolpaths.len(), 3);
        for lines in &walls.toolpaths {
            // One line all the way round, a little shorter than the
            // outline it lies inside.
            assert!(lines.len() == 1 && lines[0].is_closed, "{}", lines.len());
            assert!(lines[0].length() < round && lines[0].length() > round * 97 / 100, "{} {round}", lines[0].length());
        }
    }
}
