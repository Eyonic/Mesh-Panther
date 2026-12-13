//! From triangles to layers: the outline of the solid at each height, and
//! what is printed inside it.

use crate::{fill, Kind, Path, Pattern, Settings, Shapes, Triangle, P};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use std::collections::HashMap;

/// One layer: its height above the bed, how thick it is, and its lines in
/// the order they are printed.
pub struct Layer {
    pub z: f64,
    pub height: f64,
    pub paths: Vec<Path>,
    /// One wall that climbs through the layer as it goes round (a vase).
    pub spiral: bool,
    /// Where the nozzle may go without leaving the part: for going round
    /// instead of across. Empty: not looked at.
    pub inside: Shapes,
    /// Places a seam was asked for in this layer: middle and reach.
    pub seams: Vec<(P, f64)>,
    /// The rooms inside the walls: from one line of infill to the next
    /// within a room, the plastic is not pulled back.
    pub rooms: Shapes,
    /// The inside of the walls, where the infill begins: along it the
    /// infill may be led in from where a wall ended.
    pub walls_in: Shapes,
}

/// The outline of the solid where a level plane at `z` cuts it.
pub fn cut(triangles: &[Triangle], z: f32) -> Shapes {
    // Each triangle the plane goes through gives one piece of line, with
    // the solid on its left. A corner exactly on the plane counts as above.
    let mut next: HashMap<[u32; 2], Vec<(P, [u32; 2])>> = HashMap::new();
    let key = |p: [f32; 2]| [p[0].to_bits(), p[1].to_bits()];
    for t in triangles {
        let above = [t[0][2] >= z, t[1][2] >= z, t[2][2] >= z];
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [[0.0f32; 2]; 2];
        let mut n = 0;
        for e in 0..3 {
            let (a, b) = (e, (e + 1) % 3);
            if above[a] == above[b] {
                continue;
            }
            // (Always worked out from the lower corner, so the same edge
            // gives the very same point in both triangles it is part of.)
            let (lo, hi) = if above[a] { (t[b], t[a]) } else { (t[a], t[b]) };
            let k = (z - lo[2]) / (hi[2] - lo[2]);
            ends[n] = [lo[0] + (hi[0] - lo[0]) * k, lo[1] + (hi[1] - lo[1]) * k];
            n += 1;
        }
        if n != 2 || ends[0] == ends[1] {
            continue;
        }
        let (u, v) = (
            [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]],
            [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]],
        );
        let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2]];
        let along = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
        if along[0] * -normal[1] + along[1] * normal[0] < 0.0 {
            ends.swap(0, 1);
        }
        next.entry(key(ends[0])).or_default().push(([ends[1][0] as f64, ends[1][1] as f64], key(ends[1])));
    }
    // Follow the pieces from end to end until each is back where it began.
    let mut loops: Vec<Vec<P>> = Vec::new();
    // (Always from the same place: the same part gives the same lines
    // every time.)
    let mut starts: Vec<[u32; 2]> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        while let Some((mut at, mut at_key)) = next.get_mut(&start).and_then(|v| v.pop()) {
            let mut points = vec![at];
            while at_key != start {
                let Some(step) = next.get_mut(&at_key).and_then(|v| v.pop()) else {
                    break;
                };
                (at, at_key) = step;
                points.push(at);
            }
            if at_key == start && points.len() >= 3 {
                loops.push(points);
            }
        }
    }
    let loops: Vec<Vec<P>> = loops.into_iter().map(|l| fewer(&l, 0.01)).filter(|l| l.len() >= 3).collect();
    // (Bodies that run through each other are one solid: whatever is
    // inside at least one of them. A file with its faces looking inward
    // has nothing that way and is taken as any outline at all.)
    let whole = loops.simplify_shape(FillRule::Positive);
    if whole.is_empty() {
        return loops.simplify_shape(FillRule::NonZero);
    }
    whole
}

/// A closed outline with the points left out that lie within `slack` mm
/// of the line between their neighbours that stay.
pub fn fewer(points: &[P], slack: f64) -> Vec<P> {
    if points.len() < 5 {
        return points.to_vec();
    }
    // From the point furthest from the first, so both halves are open runs.
    let far = (0..points.len())
        .max_by(|&a, &b| {
            let d = |i: usize| (points[i][0] - points[0][0]).powi(2) + (points[i][1] - points[0][1]).powi(2);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(0);
    let mut keep = vec![false; points.len() + 1];
    let ring: Vec<P> = points.iter().copied().chain([points[0]]).collect();
    (keep[0], keep[far], keep[points.len()]) = (true, true, true);
    let mut todo = vec![(0, far), (far, points.len())];
    while let Some((a, b)) = todo.pop() {
        let (pa, pb) = (ring[a], ring[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let long = (dx * dx + dy * dy).sqrt().max(1e-12);
        let worst = (a + 1..b)
            .map(|i| {
                let off = if long < 1e-9 {
                    ((ring[i][0] - pa[0]).powi(2) + (ring[i][1] - pa[1]).powi(2)).sqrt()
                } else {
                    ((ring[i][0] - pa[0]) * dy - (ring[i][1] - pa[1]) * dx).abs() / long
                };
                (i, off)
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, off)) = worst.filter(|w| w.1 > slack) {
            let _ = off;
            keep[i] = true;
            todo.push((a, i));
            todo.push((i, b));
        }
    }
    let mut out: Vec<P> = (0..points.len()).filter(|&i| keep[i]).map(|i| points[i]).collect();
    // (The two points it began from were kept whatever they are: one in
    // the middle of a straight side goes too. Such a point, a hair off
    // the line, makes a bump when the outline is grown.)
    let mut a = 0;
    while out.len() > 3 && a < out.len() {
        let (before, at, after) = (out[(a + out.len() - 1) % out.len()], out[a], out[(a + 1) % out.len()]);
        let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
        let long = (dx * dx + dy * dy).sqrt();
        let between = (at[0] - before[0]) * dx + (at[1] - before[1]) * dy;
        if long > 1e-9 && between > 0.0 && between < long * long && ((at[0] - before[0]) * dy - (at[1] - before[1]) * dx).abs() / long <= slack {
            out.remove(a);
        } else {
            a += 1;
        }
    }
    out
}

/// Shapes without the points that lie right on the line between their
/// neighbours. Such a point is no corner, but growing an outline makes a
/// bump of up to a line's width at it now and then.
fn tidy(shapes: &Shapes) -> Shapes {
    shapes
        .iter()
        .map(|shape| {
            shape
                .iter()
                .map(|contour| {
                    let mut out = contour.clone();
                    let mut a = 0;
                    while out.len() > 3 && a < out.len() {
                        let (before, at, after) = (out[(a + out.len() - 1) % out.len()], out[a], out[(a + 1) % out.len()]);
                        let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
                        let long = (dx * dx + dy * dy).sqrt();
                        let off = if long > 1e-9 { ((at[0] - before[0]) * dy - (at[1] - before[1]) * dx).abs() / long } else { 0.0 };
                        let between = (at[0] - before[0]) * dx + (at[1] - before[1]) * dy;
                        if dist(before, at) < 1e-6 || (off < 1e-4 && between > 0.0 && between < long * long) {
                            out.remove(a);
                            // (The one before it is looked at again.)
                            a = a.saturating_sub(1);
                        } else {
                            a += 1;
                        }
                    }
                    out
                })
                .collect()
        })
        .collect()
}

/// A shape made `by` mm bigger all round (smaller when negative), with
/// round corners.
pub fn grown(shapes: &Shapes, by: f64) -> Shapes {
    if shapes.is_empty() {
        return Shapes::new();
    }
    let style = OutlineStyle::new(by).line_join(LineJoin::Round(0.2));
    tidy(shapes).outline(&style).into_iter().map(|shape| shape.into_iter().map(|c| fewer(&c, 0.005)).filter(|c| c.len() >= 3).collect()).collect()
}

/// The same, with corners that stay sharp: for putting back on what was
/// shaved off.
fn grown_sharp(shapes: &Shapes, by: f64) -> Shapes {
    if shapes.is_empty() {
        return Shapes::new();
    }
    let style = OutlineStyle::new(by).line_join(LineJoin::Miter(0.5));
    tidy(shapes).outline(&style).into_iter().map(|shape| shape.into_iter().map(|c| fewer(&c, 0.005)).filter(|c| c.len() >= 3).collect()).collect()
}

fn both(a: &Shapes, b: &Shapes) -> Shapes {
    if a.is_empty() || b.is_empty() {
        return Shapes::new();
    }
    a.overlay(b, OverlayRule::Intersect, FillRule::EvenOdd)
}

pub(crate) fn either(a: &Shapes, b: &Shapes) -> Shapes {
    if a.is_empty() {
        return b.clone();
    }
    if b.is_empty() {
        return a.clone();
    }
    a.overlay(b, OverlayRule::Union, FillRule::EvenOdd)
}

/// A shape without its slivers: what is left after shaving `by` mm off
/// all round and putting it back on.
fn opened(shapes: &Shapes, by: f64) -> Shapes {
    grown(&grown(shapes, -by), by)
}

pub(crate) fn without(a: &Shapes, b: &Shapes) -> Shapes {
    if a.is_empty() || b.is_empty() {
        return a.clone();
    }
    a.overlay(b, OverlayRule::Difference, FillRule::EvenOdd)
}

fn area(shapes: &Shapes) -> f64 {
    shapes
        .iter()
        .flatten()
        .map(|c| (0..c.len()).map(|i| c[i][0] * c[(i + 1) % c.len()][1] - c[(i + 1) % c.len()][0] * c[i][1]).sum::<f64>() / 2.0)
        .sum::<f64>()
        .abs()
}

/// Where each layer of a solid ends and how thick it is; the solid
/// stands with its underside at zero.
///
/// With `adaptive` on, a layer is thin where the outside of the part
/// slopes (so the steps do not show) and thick where it stands upright.
/// The middle and the radius of a hole when it is round: every point
/// as far from the middle as the others.
fn round_hole(hole: &[P]) -> Option<(P, f64)> {
    if hole.len() < 8 {
        return None;
    }
    let count = hole.len() as f64;
    let mid = [hole.iter().map(|p| p[0]).sum::<f64>() / count, hole.iter().map(|p| p[1]).sum::<f64>() / count];
    let far: Vec<f64> = hole.iter().map(|p| dist(*p, mid)).collect();
    let r = far.iter().fold(0.0f64, |a, b| a.max(*b));
    (r > 0.0 && far.iter().all(|d| r - d <= (r * 0.04).max(0.03))).then_some((mid, r))
}

/// Small round holes are made a little wider: a hole of a few mm prints
/// tighter than drawn, because the wall is pulled to the inside of so
/// tight a turn, and on a small hole that is a large part of it. Holes
/// up to 3 mm across get `by` mm all round, fading to nothing at 5 mm.
pub(crate) fn widen_small_holes(outlines: &mut [Shapes], by: f64) {
    for outline in outlines {
        let mut wider = Shapes::new();
        for hole in outline.iter().flat_map(|shape| shape.iter().skip(1)) {
            let Some((_, r)) = round_hole(hole) else { continue };
            let more = by.min(0.3) * (2.5 - r).clamp(0.0, 1.0);
            if r < 0.3 || more < 0.005 {
                continue;
            }
            let island: Shapes = vec![vec![hole.iter().rev().copied().collect::<Vec<P>>()]];
            wider.extend(grown(&island.simplify_shape(FillRule::NonZero), more));
        }
        if !wider.is_empty() {
            *outline = without(outline, &wider.simplify_shape(FillRule::NonZero));
        }
    }
}

/// A hole that begins in a roof laid over nothing (a screw hole in the
/// top of a cap printed open side down) leaves the bridge lines around
/// it ending in the air. Such a hole is closed in its first two layers:
/// the roof is bridged whole, and the thin skin is pushed through
/// afterwards. Returns how many holes were closed.
pub(crate) fn skin_roof_holes(outlines: &mut [Shapes]) -> usize {
    let before = outlines.to_vec();
    let mut closed = 0;
    for i in 1..before.len() {
        for hole in before[i].iter().flat_map(|shape| shape.iter().skip(1)) {
            let island: Shapes = vec![vec![hole.iter().rev().copied().collect::<Vec<P>>()]].simplify_shape(FillRule::NonZero);
            let size = area(&island);
            // (Not a speck, and not an opening too wide to push through.)
            if !(0.5..=120.0).contains(&size) {
                continue;
            }
            // Open below, and the part around it lies on nothing: one
            // layer down there is neither a floor in the hole nor a wall
            // under its rim.
            let rim = both(&without(&grown(&island, 1.0), &island), &before[i]);
            let rim_size = area(&rim);
            if rim_size < 0.2 || area(&both(&rim, &before[i - 1])) > rim_size * 0.1 || area(&both(&island, &before[i - 1])) > size * 0.1 {
                continue;
            }
            outlines[i] = either(&outlines[i], &island);
            if i + 1 < before.len() && area(&both(&island, &before[i + 1])) < size * 0.1 {
                outlines[i + 1] = either(&outlines[i + 1], &island);
            }
            closed += 1;
        }
    }
    closed
}

pub fn heights_of(placed: &[Triangle], s: &Settings) -> Vec<(f64, f64)> {
    let tall = placed.iter().flatten().map(|p| p[2]).fold(0.0f32, f32::max) as f64;
    // Per tenth of a mm of height: how flat the flattest face is there
    // (0 upright, 1 level). Level faces themselves have no height.
    let bins = (tall / 0.1).ceil() as usize + 1;
    let mut flat = vec![0.0f64; bins];
    if s.adaptive {
        for t in placed {
            let (lo, hi) = (t[0][2].min(t[1][2]).min(t[2][2]) as f64, t[0][2].max(t[1][2]).max(t[2][2]) as f64);
            if hi - lo < 1e-4 {
                continue;
            }
            let (u, v) = ([0, 1, 2].map(|a| (t[1][a] - t[0][a]) as f64), [0, 1, 2].map(|a| (t[2][a] - t[0][a]) as f64));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let level = n[2].abs() / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            for bin in &mut flat[(lo / 0.1) as usize..=((hi / 0.1) as usize).min(bins - 1)] {
                *bin = bin.max(level);
            }
        }
    }
    let mut heights = Vec::new();
    let (mut from, mut h) = (0.0, s.first_layer);
    while from + h <= tall + h * 0.5 {
        heights.push((from + h, h));
        from += h;
        h = s.layer;
        if s.adaptive {
            // The step that shows on a slope is the layer height times how
            // level the slope is: kept under half a normal layer.
            let (thin, thick) = (s.layer * 0.5, (s.layer * 1.4).min(s.nozzle_hole * 0.75).max(s.layer));
            let ahead = &flat[((from / 0.1) as usize).min(bins - 1)..=(((from + thick) / 0.1) as usize).min(bins - 1)];
            let level = ahead.iter().copied().fold(0.0, f64::max);
            h = if level < 1e-6 { thick } else { (s.layer * 0.5 / level).clamp(thin, thick) };
            h = (h * 100.0).round() / 100.0;
        }
        // (A curve of heights set by hand.)
        if let (Some(first), Some(last)) = (s.layer_curve.first(), s.layer_curve.last()) {
            let asked = if from <= first.0 {
                first.1
            } else if from >= last.0 {
                last.1
            } else {
                s.layer_curve.windows(2).find(|pair| from >= pair[0].0 && from < pair[1].0).map_or(last.1, |pair| pair[0].1 + (pair[1].1 - pair[0].1) * (from - pair[0].0) / (pair[1].0 - pair[0].0).max(1e-9))
            };
            if asked > 0.0 {
                h = ((asked * 100.0).round() / 100.0).clamp(0.04, (s.nozzle_hole * 0.8).max(0.04));
            }
        }
        // (A height asked for by hand, between two levels.)
        if let Some(([low, high], asked)) = s.layer_between {
            if from >= low - 1e-6 && from < high - 1e-6 {
                h = asked.clamp(0.04, (s.nozzle_hole * 0.8).max(0.04));
            }
        }
    }
    // Exactly as tall as drawn: what the top is off is spread over the
    // last layers, each changing by no more than a seventh.
    if s.exact_height && heights.len() > 2 {
        let off = tall - heights[heights.len() - 1].0;
        if off.abs() > 0.004 {
            let count = ((off.abs() / (s.layer * 0.15)).ceil() as usize).clamp(1, heights.len() - 1);
            let first = heights.len() - count;
            let mut top = heights[first - 1].0;
            for layer in &mut heights[first..] {
                layer.1 = (layer.1 + off / count as f64).clamp(0.04, (s.nozzle_hole * 0.8).max(layer.1));
                top += layer.1;
                layer.0 = top;
            }
        }
    }
    heights
}

/// Every layer of a solid with its lines.
pub fn plan(triangles: &[Triangle], s: &Settings) -> Vec<Layer> {
    // Underside on the bed, middle at the asked place.
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in triangles.iter().flatten() {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let shift = [
        s.centre[0] as f32 - (lo[0] + hi[0]) / 2.0,
        s.centre[1] as f32 - (lo[1] + hi[1]) / 2.0,
        -lo[2],
    ];
    let placed: Vec<Triangle> = triangles.iter().map(|t| t.map(|p| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]])).collect();
    let tall = (hi[2] - lo[2]) as f64;

    let heights = heights_of(&placed, s);
    // What of a layer lies inside the spots that are made differently
    // (those that `pick` says yes to): a round of each ball.
    let in_spots = |z: f64, pick: &dyn Fn(&crate::Spot) -> bool| -> Shapes {
        let mut all = Shapes::new();
        for spot in s.spots.iter().filter(|spot| !spot.away && pick(spot)) {
            if !spot.body.is_empty() {
                let there: Vec<Triangle> = spot.body.iter().map(|t| t.map(|p| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]])).collect();
                all = either(&all, &cut(&there, z as f32));
                continue;
            }
            if let Some(half) = spot.flat {
                if spot.between.is_some_and(|b| z < b[0] || z > b[1]) {
                    continue;
                }
                let c = [spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64];
                all = either(&all, &vec![vec![vec![[c[0] - half[0], c[1] - half[1]], [c[0] + half[0], c[1] - half[1]], [c[0] + half[0], c[1] + half[1]], [c[0] - half[0], c[1] + half[1]]]]]);
                continue;
            }
            let dz = z - (spot.at[2] + shift[2] as f64);
            if spot.radius > 0.2 && dz.abs() < spot.radius {
                let r = (spot.radius * spot.radius - dz * dz).sqrt();
                let c = [spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64];
                let round: Vec<P> = (0..32).map(|k| (k as f64 * std::f64::consts::TAU / 32.0).sin_cos()).map(|(sin, cos)| [c[0] + r * cos, c[1] + r * sin]).collect();
                all = either(&all, &vec![vec![round]]);
            }
        }
        all
    };
    let _ = tall;
    // (Triangles sorted by where they begin, so a layer only looks at
    // those near it.)
    let mut outlines: Vec<Shapes> = heights.iter().map(|(z, h)| cut(&placed, (z - h / 2.0) as f32)).collect();
    // (Solids that are taken out of the part.)
    for spot in s.spots.iter().filter(|spot| spot.away && !spot.body.is_empty()) {
        let there: Vec<Triangle> = spot.body.iter().map(|t| t.map(|p| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]])).collect();
        for (outline, (z, h)) in outlines.iter_mut().zip(&heights) {
            let hole = cut(&there, (z - h / 2.0) as f32);
            if !hole.is_empty() {
                *outline = without(outline, &hole);
            }
        }
    }
    if s.xy_grow != 0.0 {
        for outline in &mut outlines {
            let other = grown(outline, s.xy_grow.clamp(-1.0, 1.0));
            if !other.is_empty() {
                *outline = other;
            }
        }
    }
    if s.polyholes {
        for outline in &mut outlines {
            let mut flats = Shapes::new();
            for hole in outline.iter().flat_map(|shape| shape.iter().skip(1)).filter(|hole| hole.len() >= 10) {
                // Round: every point as far from the middle as the others.
                let count = hole.len() as f64;
                let mid = [hole.iter().map(|p| p[0]).sum::<f64>() / count, hole.iter().map(|p| p[1]).sum::<f64>() / count];
                let far: Vec<f64> = hole.iter().map(|p| dist(*p, mid)).collect();
                let r = far.iter().fold(0.0f64, |a, b| a.max(*b));
                if !(0.5..=12.0).contains(&r) || far.iter().any(|d| r - d > (r * 0.02).max(0.03)) {
                    continue;
                }
                // (Two sides for every mm across, and never fewer than
                // the hole had: flat sides that touch the circle.)
                let sides = ((r * 4.0).round() as usize).max(5).min(hole.len());
                let out = r / (std::f64::consts::PI / sides as f64).cos();
                flats.push(vec![(0..sides).map(|k| (k as f64 * std::f64::consts::TAU / sides as f64).sin_cos()).map(|(sin, cos)| [mid[0] + out * cos, mid[1] + out * sin]).collect()]);
            }
            if !flats.is_empty() {
                *outline = without(outline, &flats.simplify_shape(FillRule::NonZero));
            }
        }
    }
    if s.hole_grow > 0.0 {
        for outline in &mut outlines {
            // (Each hole as a shape of its own, grown, and taken out again.)
            let holes: Shapes = outline
                .iter()
                .flat_map(|shape| shape.iter().skip(1))
                .map(|hole| vec![hole.iter().rev().copied().collect::<Vec<P>>()])
                .collect();
            if !holes.is_empty() {
                let wider = grown(&holes.simplify_shape(FillRule::NonZero), s.hole_grow.min(1.0));
                *outline = without(outline, &wider);
            }
        }
    }
    if s.small_hole_grow > 0.0 {
        widen_small_holes(&mut outlines, s.small_hole_grow);
    }
    if s.roof_hole_skin {
        skin_roof_holes(&mut outlines);
    }
    if s.first_shrink > 0.0 {
        if let Some(first) = outlines.first_mut() {
            let smaller = grown(first, -s.first_shrink.min(0.5));
            if !smaller.is_empty() {
                *first = smaller;
            }
        }
    }

    let w = s.width;
    // Lines lie a little closer than they are wide, so their round sides
    // press into each other and leave no gaps.
    let room_of = |h: f64| w - h * (1.0 - std::f64::consts::FRAC_PI_4);
    // Holes for pins, straight into the top or the underside.
    if s.pin_holes > 0 && outlines.len() > 4 {
        let face = if s.pin_holes == 1 { outlines.len() - 1 } else { 0 };
        let (wide, deep) = (s.pin_hole[0].clamp(0.5, 20.0), s.pin_hole[1].clamp(0.5, 100.0));
        let mut holes = Shapes::new();
        for shape in &outlines[face] {
            let island = vec![shape.clone()];
            // (The middle: what is left when it is shaved away from all sides.)
            let (mut lo, mut hi) = (0.0f64, 200.0f64);
            for _ in 0..14 {
                let mid = (lo + hi) / 2.0;
                if grown(&island, -mid).is_empty() {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            if lo < wide / 2.0 + 2.0 {
                continue;
            }
            for spot in grown(&island, -(lo - 0.3)).iter().filter_map(|s| s.first()).take(3) {
                // (A long middle gets a pin near each end, so the pieces
                // cannot turn; a small one a single pin.)
                let (mut a, mut b, mut far) = (spot[0], spot[0], 0.0);
                for p in spot {
                    for q in spot {
                        if dist(*p, *q) > far {
                            (a, b, far) = (*p, *q, dist(*p, *q));
                        }
                    }
                }
                let at: Vec<P> = if far > wide * 3.0 {
                    vec![[a[0] + (b[0] - a[0]) * 0.15, a[1] + (b[1] - a[1]) * 0.15], [a[0] + (b[0] - a[0]) * 0.85, a[1] + (b[1] - a[1]) * 0.85]]
                } else {
                    vec![[(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]]
                };
                for c in at {
                    holes.push(vec![(0..24).map(|k| (k as f64 * std::f64::consts::TAU / 24.0).sin_cos()).map(|(sin, cos)| [c[0] + wide / 2.0 * cos, c[1] + wide / 2.0 * sin]).collect()]);
                }
            }
        }
        if !holes.is_empty() {
            let level = heights[face].0;
            for i in 0..outlines.len() {
                if (heights[i].0 - level).abs() <= deep {
                    outlines[i] = without(&outlines[i], &holes);
                }
            }
        }
    }
    // A narrow hole on a wide one. Either the first layer of the narrow
    // hole is closed, so it lies as a bridge across the wide hole (a
    // skin to poke through); or that layer leaves a slot as wide as the
    // narrow hole right across the wide one, and the next a square, so
    // each is laid as straight bridges and the hole stays open.
    if s.hole_skin || s.hole_bridges {
        let holes_of = |shapes: &Shapes| -> Shapes {
            let rings: Vec<Vec<P>> = shapes.iter().flat_map(|shape| shape.iter().skip(1).cloned()).collect();
            if rings.is_empty() { Shapes::new() } else { rings.simplify_shape(FillRule::EvenOdd) }
        };
        let mut found: Vec<(usize, Shapes, Shapes)> = Vec::new();
        let mut below = outlines.first().map(holes_of).unwrap_or_default();
        for i in 1..outlines.len() {
            let here = holes_of(&outlines[i]);
            for hole in &here {
                let hole: Shapes = vec![hole.clone()];
                let size = area(&hole);
                // (All of it over a hole below, and that one a good deal
                // wider: a ring of more than a line all round.)
                let under: Shapes = below.iter().filter(|wide| !both(&vec![(*wide).clone()], &hole).is_empty()).cloned().collect();
                if size > 0.5 && area(&both(&under, &hole)) > size * 0.98 && !grown(&without(&under, &grown(&hole, w)), -w * 0.4).is_empty() && area(&under) > size * 1.2 {
                    found.push((i, hole, under));
                }
            }
            below = here;
        }
        for (i, hole, under) in found {
            if s.hole_bridges {
                let (lo, hi) = hole.iter().flatten().flatten().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
                let slot: Shapes = vec![vec![vec![[-1e4, lo[1]], [1e4, lo[1]], [1e4, hi[1]], [-1e4, hi[1]]]]];
                outlines[i] = without(&outlines[i], &both(&under, &slot));
                if i + 1 < outlines.len() {
                    let square: Shapes = vec![vec![vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]]];
                    outlines[i + 1] = without(&outlines[i + 1], &square);
                }
            } else {
                outlines[i] = either(&outlines[i], &hole);
            }
        }
    }
    // The room inside the walls, with the infill a quarter line into them.
    let overlap = s.infill_overlap.clamp(0.0, 0.5);
    // (The first layer may have lines of a width of its own.)
    let first_wide = if s.first_width > 0.0 && s.raft_layers == 0 { Some(s.first_width.clamp(0.2, 1.5)) } else { None };
    let round_of = |h: f64| h * (1.0 - std::f64::consts::FRAC_PI_4);
    let mut inner: Vec<Shapes> = outlines
        .iter()
        .zip(&heights)
        .enumerate()
        .map(|(i, (o, (_, h)))| match first_wide.filter(|_| i == 0) {
            Some(w) => grown(o, -(w / 2.0 + (s.walls as f64 - overlap) * (w - round_of(*h)))),
            None => grown(o, -(w / 2.0 + (s.walls as f64 - overlap) * room_of(*h))),
        })
        .collect();
    // The walls of every island of every layer, where the lines across a
    // narrow part share its width: worked out beforehand, as what is left
    // inside them is where the infill goes.
    let outer_wide = if s.outer_width > 0.0 { s.outer_width.clamp(w * 0.6, w * 1.5) } else { w };
    let real: Vec<Vec<Option<(Vec<RealWall>, Shapes)>>> = if s.even_walls && !s.vase && s.walls > 0 {
        let layer_walls = |i: usize| -> Vec<Option<(Vec<RealWall>, Shapes)>> {
            let ends = i == 0 || i + 1 == outlines.len();
            let (outer_wide, w) = match first_wide.filter(|_| i == 0) {
                Some(w) => (w, w),
                None => (outer_wide, w),
            };
            outlines[i].iter().map(|shape| real_walls(&vec![shape.clone()], heights[i].1, outer_wide, w, s, ends)).collect()
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(outlines.len().max(1));
        let mut all: Vec<Vec<Option<(Vec<RealWall>, Shapes)>>> = (0..outlines.len()).map(|_| Vec::new()).collect();
        std::thread::scope(|scope| {
            let (layer_walls, count) = (&layer_walls, outlines.len());
            let jobs: Vec<_> = (0..threads).map(|t| scope.spawn(move || (t..count).step_by(threads).map(|i| (i, layer_walls(i))).collect::<Vec<_>>())).collect();
            for job in jobs {
                for (i, made) in job.join().unwrap_or_default() {
                    all[i] = made;
                }
            }
        });
        all
    } else {
        Vec::new()
    };
    for (i, layer) in real.iter().enumerate() {
        if layer.iter().all(|made| made.is_none()) || layer.len() != outlines[i].len() {
            continue;
        }
        let h = heights[i].1;
        let round = h * (1.0 - std::f64::consts::FRAC_PI_4);
        let (outer_wide, w) = match first_wide.filter(|_| i == 0) {
            Some(w) => (w, w),
            None => (outer_wide, w),
        };
        let sp = w - round;
        // (How far in the walls end, and how far in the infill begins.)
        let walls_end = if s.precise_wall && !s.outer_first { round * 1.5 } else { round / 2.0 } + (outer_wide - round) + (s.walls as f64 - 1.0) * sp;
        let deeper = w / 2.0 + (s.walls as f64 - overlap) * sp - walls_end;
        let mut room = Shapes::new();
        for (shape, made) in outlines[i].iter().zip(layer) {
            match made {
                // (Too narrow for a line of infill: left out.)
                Some((_, left)) => room.extend(grown(&grown(left, -sp * 0.425), sp * 0.425 - deeper)),
                None => room.extend(grown(&vec![shape.clone()], -(w / 2.0 + (s.walls as f64 - overlap) * sp))),
            }
        }
        inner[i] = room;
    }
    // More walls in a spot: there the room begins further in.
    let most_walls = s.spots.iter().filter_map(|spot| spot.walls).max().unwrap_or(0).min(12);
    // (And where a layer hangs over the one below, when asked: what
    // sticks out, and a few lines round it.)
    let hung: Vec<Shapes> = if s.overhang_walls && !s.vase {
        (0..outlines.len())
            .map(|i| match i {
                0 => Shapes::new(),
                _ => {
                    let out = opened(&without(&outlines[i], &grown(&outlines[i - 1], w * 0.5)), w * 0.5);
                    if area(&out) > w * w * 4.0 { both(&grown(&out, w * 3.0), &outlines[i]) } else { Shapes::new() }
                }
            })
            .collect()
    } else {
        vec![Shapes::new(); outlines.len()]
    };
    let most_walls = if hung.iter().any(|h| !h.is_empty()) { most_walls.max(s.walls + 2) } else { most_walls };
    let most_walls = if s.alternate_wall { most_walls.max(s.walls + 1) } else { most_walls };
    let in_spots_or_hung = |i: usize, walls: usize| -> Shapes {
        let there = in_spots(heights[i].0, &|spot| spot.walls.is_some_and(|n| n.min(12) >= walls));
        if s.alternate_wall && i % 2 == 1 && walls == s.walls + 1 {
            return outlines[i].clone();
        }
        if walls <= s.walls + 2 && !hung[i].is_empty() { either(&there, &hung[i]) } else { there }
    };
    if most_walls > s.walls && !s.vase {
        for i in 0..outlines.len() {
            for walls in s.walls + 1..=most_walls {
                let there = in_spots_or_hung(i, walls);
                if !there.is_empty() {
                    inner[i] = without(&inner[i], &without(&there, &grown(&outlines[i], -(w / 2.0 + (walls as f64 - overlap) * room_of(heights[i].1)))));
                }
            }
        }
    }
    // One wall on top: where nothing lies over a layer (a real patch of
    // it, not the rim of a slope), the room reaches to the outer wall.
    let mut bare: Vec<Shapes> = vec![Shapes::new(); outlines.len()];
    if s.one_top_wall && s.walls > 1 && s.top > 0 && !s.vase {
        for i in 0..outlines.len() {
            let top = match outlines.get(i + 1) {
                Some(above) => opened(&without(&outlines[i], above), w * 2.5),
                None => outlines[i].clone(),
            };
            let top = both(&top, &grown(&outlines[i], -(w / 2.0 + 0.75 * room_of(heights[i].1))));
            if area(&top) > w * w * 20.0 {
                inner[i] = either(&inner[i], &top);
                bare[i] = top;
            }
        }
    }
    // What of a layer counts as lying over or under another: all but its
    // outermost lines. On a slope those step aside layer by layer, and the
    // skin of the part would be thin there without a closed ring inside.
    //
    // Without `slope_rings` the walls of the other layers count as closed
    // too: all of a layer but the outer half of its outermost line. A
    // place then gets a closed layer only when there is air over or
    // under it within the thickness of a roof or a floor.
    let covers: Vec<Shapes> = outlines
        .iter()
        .zip(&heights)
        .map(|(o, (_, h))| grown(o, -(w / 2.0 + if s.slope_rings { (s.walls as f64 - 0.55) * room_of(*h) } else { 0.0 })))
        .collect();
    // (And then, where the innermost wall of the layer right above would
    // lie for more than half over this layer's infill, a closed line
    // under it for a bed.)
    let beds: Vec<Shapes> = if s.slope_rings { Vec::new() } else { inner.iter().map(|room| grown(room, 0.05)).collect() };
    let n = outlines.len();
    // Less infill deep down: all of it only in the few mm under a roof,
    // where the roof rests on it; under that every other line, and deeper
    // still one in four. The lines that stay lie right under the ones
    // above, so nothing is printed on air.
    let mut under_roof: Vec<(Shapes, Shapes)> = Vec::new();
    if (s.infill_thins || s.infill_adaptive) && s.infill > 0.5 {
        let pitch = room_of(s.layer) / (s.infill / 100.0).min(1.0);
        let near = (((2.0f64.max(pitch)) / s.layer).ceil() as usize).next_power_of_two();
        let far = ((((2.0f64.max(pitch)) + 3.0 * pitch) / s.layer).ceil() as usize).next_power_of_two().max(near * 2);
        // What has a roof right on it, a little wider; then what has one
        // within so many layers above: twice as many at every step.
        let mut within: Vec<Shapes> = (0..n)
            .map(|i| match covers.get(i + 1) {
                Some(above) => grown(&opened(&without(&inner[i], above), 0.05), w * 2.0),
                None => grown(&inner[i], w * 2.0),
            })
            .collect();
        // (Close to every surface: a floor right under it counts too.)
        let mut over_floor: Vec<Shapes> = if s.infill_adaptive {
            (0..n).map(|i| if i == 0 { grown(&inner[i], w * 2.0) } else { grown(&opened(&without(&inner[i], &covers[i - 1]), 0.05), w * 2.0) }).collect()
        } else {
            Vec::new()
        };
        let (mut span, mut dense) = (1, Vec::new());
        while span < far {
            if span == near {
                dense = within.iter().enumerate().map(|(i, roof)| over_floor.get(i).map_or_else(|| roof.clone(), |floor| either(roof, floor))).collect();
            }
            within = (0..n).map(|i| if i + span < n { either(&within[i], &within[i + span]) } else { within[i].clone() }).collect();
            if !over_floor.is_empty() {
                over_floor = (0..n).map(|i| if i >= span { either(&over_floor[i], &over_floor[i - span]) } else { over_floor[i].clone() }).collect();
            }
            span *= 2;
        }
        if !over_floor.is_empty() {
            within = within.iter().zip(&over_floor).map(|(roof, floor)| either(roof, floor)).collect();
        }
        if dense.is_empty() {
            dense = within.clone();
        }
        under_roof = dense.into_iter().zip(within).collect();
    }
    // Supports, from the top down: under what hangs out further than the
    // layer below can carry, all the way to the bed or to the part, with a
    // layer of air above them and some room beside the part.
    let mut supports: Vec<Shapes> = vec![Shapes::new(); n];
    // (Of tree supports: the trunks, which get a wall around them.)
    let mut stems: Vec<Shapes> = vec![Shapes::new(); n];
    let (held_up, kept_free) = (s.spots.iter().any(|spot| spot.supports == Some(true)), s.spots.iter().any(|spot| spot.supports == Some(false)));
    if s.supports || held_up {
        let mut carried = Shapes::new();
        let mut hang_at: Vec<Shapes> = vec![Shapes::new(); n];
        let air = s.support_air.clamp(1, 3);
        for i in (0..n.saturating_sub(1 + air)).rev() {
            // (The layer that is carried, with the air between.)
            let top = i + 1 + air;
            // What sticks out further over the layer below than the slope
            // that still prints by itself.
            let reach = heights[top].1 / s.support_angle.clamp(5.0, 85.0).to_radians().tan();
            let hangs = if s.supports { opened(&without(&outlines[top], &grown(&outlines[top - 1], reach)), 0.04) } else { Shapes::new() };
            // (What can be laid as a bridge from one side to the other
            // needs nothing under it, up to a span.)
            let hangs: Shapes = hangs
                .into_iter()
                .filter(|piece| {
                    let piece = both(&grown(&vec![piece.clone()], w * 3.0), &outlines[top]);
                    let (held, longest) = bridged(&piece, &outlines[top - 1]);
                    !(held >= 0.85 && longest <= s.bridge_span)
                })
                .collect();
            // Wider than what hangs, so a support stands firm, and pieces
            // close to each other become one.
            // (Where supports were asked for by hand: under all that does
            // not rest on the layer below; where they were forbidden: none.)
            let hangs = if held_up {
                let there = in_spots(heights[top].0, &|spot| spot.supports == Some(true));
                either(&hangs, &opened(&both(&without(&outlines[top], &grown(&outlines[top - 1], w * 0.25)), &there), 0.04))
            } else {
                hangs
            };
            let hangs = if area(&hangs) > 1.0 { grown(&grown(&grown(&hangs, 1.5), 2.0), -2.0) } else { Shapes::new() };
            let hangs = if kept_free && !hangs.is_empty() { without(&hangs, &in_spots(heights[top].0, &|spot| spot.supports == Some(false))) } else { hangs };
            if s.tree_supports {
                hang_at[i] = hangs;
                continue;
            }
            carried = without(&either(&carried, &hangs), &grown(&outlines[i], s.support_gap + w / 2.0));
            // (And a layer of air under the part right above.)
            for above in i + 1..top {
                carried = without(&carried, &grown(&outlines[above], s.support_gap * 0.5));
            }
            carried = opened(&carried, w);
            supports[i] = carried.clone();
        }
        // (Air under a support that stands on the part.)
        if !s.tree_supports && s.support_air_below > 0 {
            for i in (1..n).rev() {
                for below in i.saturating_sub(s.support_air_below.min(3))..i {
                    if !supports[i].is_empty() {
                        supports[i] = opened(&without(&supports[i], &grown(&outlines[below], s.support_gap * 0.5)), w);
                    }
                }
            }
        }
        if s.tree_supports {
            (supports, stems) = crate::tree::grow(&hang_at, &outlines, &heights, s);
        } else if s.support_bed_only {
            // (From the bed up: only what stands on a support below.)
            let mut standing = supports[0].clone();
            for support in supports.iter_mut().skip(1) {
                standing = opened(&both(support, &standing), w * 0.5);
                *support = standing.clone();
            }
        }
    }
    // A raft lies under the part and its supports, a little wider.
    let foot = if s.raft_layers > 0 { grown(&either(&outlines[0], &supports[0]), if s.raft_wider >= 0.0 { s.raft_wider.min(20.0) } else { 1.5 }) } else { Shapes::new() };
    let shield = if s.draft_shield { outlines.iter().chain(&supports).fold(Shapes::new(), |all, o| either(&all, o)) } else { Shapes::new() };
    let mut layers = Vec::with_capacity(n);
    let mut last_at: Option<P> = None;
    // A vault: what of each layer is left hollow. It begins as a slit
    // under the middle of a roof and widens by a layer's height with
    // every layer down, so the infill that is left leans out from the
    // walls no steeper than 45 degrees and always rests on the layer
    // below.
    let mut hollow: Vec<Shapes> = vec![Shapes::new(); outlines.len()];
    if s.infill_vault && s.infill > 0.5 && !s.vase && outlines.len() > 2 {
        let count = outlines.len();
        let (roof, floor) = (
            if s.top > 0 { (s.top as f64 * s.layer).max(s.top_thick) } else { 0.0 },
            if s.bottom > 0 { (s.bottom as f64 * s.layer).max(s.bottom_thick) } else { 0.0 },
        );
        // (What of a layer is open inside, as worked out again below.)
        let open_of = |i: usize| -> Shapes {
            let z = heights[i].0;
            if z - heights[0].0 < floor - 1e-6 || heights[count - 1].0 - z < roof - 1e-6 {
                return Shapes::new();
            }
            let mut open = inner[i].clone();
            for j in 0..count {
                let near = if j < i { z - heights[j].0 <= floor + 1e-6 } else { heights[j].0 - z <= roof + 1e-6 };
                if j != i && near {
                    open = both(&open, &covers[j]);
                }
            }
            if let (Some(bed), true) = (beds.get(i + 1), roof > 0.0) {
                open = both(&open, bed);
            }
            open
        };
        let mut above = open_of(count - 1);
        for i in (0..count - 1).rev() {
            let open = open_of(i);
            let mut now = both(&grown(&hollow[i + 1], heights[i + 1].1), &open);
            // Under a roof that begins here: a slit down its middle.
            for shape in opened(&without(&open, &above), w * 2.0) {
                let patch = vec![shape];
                let (mut lo, mut hi) = (0.0f64, 200.0f64);
                for _ in 0..14 {
                    let mid = (lo + hi) / 2.0;
                    if grown(&patch, -mid).is_empty() {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                if lo > 3.0 {
                    now = either(&now, &both(&grown(&patch, -(lo - 0.4)), &open));
                }
            }
            hollow[i] = now;
            above = open;
        }
    }
    let mut open_below = Shapes::new();
    // (For infill every other layer: the open inside of the layer before,
    // when its infill may still be taken away.)
    let mut open_before: Option<(usize, Shapes)> = None;
    for i in 0..n {
        let mut paths = Vec::new();
        let (outer_wide, w) = match first_wide.filter(|_| i == 0) {
            Some(w) => (w, w),
            None => (outer_wide, w),
        };
        let sp = w - round_of(heights[i].1);
        if s.vase && i >= s.bottom.max(1) {
            // Only the outside of the biggest piece, as one wall.
            let biggest = outlines[i].iter().max_by(|a, b| area(&vec![(*a).clone()]).total_cmp(&area(&vec![(*b).clone()])));
            let wall = biggest.and_then(|shape| grown_sharp(&grown(&vec![vec![shape[0].clone()]], -w * 0.95), w * 0.45).into_iter().next()).and_then(|shape| shape.into_iter().next());
            if let Some(points) = wall.filter(|c| c.len() >= 3) {
                paths.push(Path { kind: Kind::OuterWall, points, closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
            }
            layers.push(Layer { z: heights[i].0, height: heights[i].1, paths, spiral: true, inside: Shapes::new(), rooms: Shapes::new(), walls_in: Shapes::new(), seams: Vec::new() });
            continue;
        }
        if i < s.skirt_layers.max(1) && s.skirt && s.raft_layers == 0 && !s.draft_shield {
            paths.extend(skirt(&either(&outlines[0], &supports[0]), s.skirt_distance + s.width / 2.0 + s.brim, s, i == 0));
        }
        if s.draft_shield && s.raft_layers == 0 {
            // (Round all of the part, however it leans: the same loop on
            // every layer.)
            paths.extend(skirt(&shield, s.skirt_distance + s.width / 2.0 + s.brim, s, i == 0));
        }
        if i == 0 && (s.ears > 0.0 || s.spots.iter().any(|spot| spot.pad)) && s.raft_layers == 0 {
            // A pad under every sharp corner that sticks out: rings from
            // the outside in, against the part.
            let mut pads = Shapes::new();
            let round = |at: P, r: f64| -> Shapes { vec![vec![(0..32).map(|k| (k as f64 * std::f64::consts::TAU / 32.0).sin_cos()).map(|(sin, cos)| [at[0] + r * cos, at[1] + r * sin]).collect()]] };
            // And one where a pad was painted down to the bed, as big as
            // the paint is there, when it lies against the part.
            for spot in s.spots.iter().filter(|spot| spot.pad) {
                let dz = heights[0].0 - (spot.at[2] + shift[2] as f64);
                if dz.abs() < spot.radius {
                    let pad = round([spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64], (spot.radius * spot.radius - dz * dz).sqrt().max(w * 2.0));
                    if !both(&pad, &grown(&outlines[0], w)).is_empty() {
                        pads = either(&pads, &pad);
                    }
                }
            }
            for contour in outlines[0].iter().filter_map(|shape| shape.first()).filter(|_| s.ears > 0.0) {
                let count = contour.len();
                let way = (0..count).map(|a| contour[a][0] * contour[(a + 1) % count][1] - contour[(a + 1) % count][0] * contour[a][1]).sum::<f64>().signum();
                for a in 0..count {
                    let (before, at, after) = (contour[(a + count - 1) % count], contour[a], contour[(a + 1) % count]);
                    let (u, v) = ([at[0] - before[0], at[1] - before[1]], [after[0] - at[0], after[1] - at[1]]);
                    let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]) * way;
                    if turn > 1.0 && dist(before, at) > 1.0 && dist(at, after) > 1.0 {
                        let pad: Vec<P> = (0..24).map(|k| (k as f64 * std::f64::consts::TAU / 24.0).sin_cos()).map(|(sin, cos)| [at[0] + s.ears / 2.0 * cos, at[1] + s.ears / 2.0 * sin]).collect();
                        pads = either(&pads, &vec![vec![pad]]);
                    }
                }
            }
            // (Not over the edge of the bed.)
            if let Some([lo, hi]) = s.plate {
                let (lo, hi) = ([lo[0] + w, lo[1] + w], [hi[0] - w, hi[1] - w]);
                pads = both(&pads, &vec![vec![vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]]]);
            }
            let mut left = grown(&without(&pads, &grown(&outlines[0], w * 0.45)), -w / 2.0);
            for _ in 0..60 {
                if left.is_empty() {
                    break;
                }
                for ring in left.iter().flatten().filter(|c| c.len() > 2) {
                    paths.push(Path { kind: Kind::Skirt, points: ring.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
                left = grown(&left, -sp);
            }
        }
        if i == 0 && s.brim > 0.0 && s.raft_layers == 0 {
            // Rings against the outside of the part, the outermost first.
            for k in (1..=(s.brim / sp).round() as usize).rev().filter(|_| s.brim_where != 1) {
                for shape in grown(&outlines[0], w / 2.0 + k as f64 * sp + s.brim_gap.clamp(0.0, 2.0)) {
                    if let Some(outside) = shape.first() {
                        paths.push(Path { kind: Kind::Skirt, points: outside.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                    }
                }
            }
            // And inside its holes, when asked: rings against the wall of
            // the hole, the one furthest from it first.
            if s.brim_where >= 1 {
                let holes: Vec<Vec<P>> = outlines[0].iter().flat_map(|shape| shape.iter().skip(1).cloned()).collect();
                let holes = holes.simplify_shape(FillRule::EvenOdd);
                for k in (1..=(s.brim / sp).round() as usize).rev() {
                    for shape in grown(&holes, -(w / 2.0 + k as f64 * sp + s.brim_gap.clamp(0.0, 2.0))) {
                        if let Some(outside) = shape.first() {
                            paths.push(Path { kind: Kind::Skirt, points: outside.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                        }
                    }
                }
            }
        }
        // Where a support meets the part, above or below, it is laid
        // close for the part to lie on; in between, lines far apart. On
        // the bed it is close too, to stick.
        for ring in grown(&stems[i], -w / 2.0).into_iter().flatten().filter(|c| c.len() > 2) {
            paths.push(Path { kind: Kind::Support, points: ring, closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
        }
        if !supports[i].is_empty() {
            let k = s.support_roof_layers;
            let mut close = match supports.get(i + k) {
                Some(above) if k > 0 => without(&supports[i], above),
                _ if k > 0 => supports[i].clone(),
                _ => Shapes::new(),
            };
            if k > 0 && i >= k {
                close = either(&close, &without(&supports[i], &supports[i - k]));
            }
            let close = if i == 0 && s.raft_layers == 0 { Shapes::new() } else { opened(&close, w * 0.5) };
            let far = if i == 0 && s.raft_layers == 0 { sp / 0.9 } else { w + s.support_spacing.max(0.2) };
            for points in fill::lines(&without(&supports[i], &close), far, 0.0) {
                paths.push(Path { kind: Kind::Support, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
            }
            if s.support_roof_rings {
                let room = sp + s.support_roof_spacing.max(0.0);
                let mut left = grown(&close, -room / 2.0);
                for _ in 0..2000 {
                    if left.is_empty() {
                        break;
                    }
                    for ring in left.iter().flatten().filter(|c| c.len() > 2) {
                        paths.push(Path { kind: Kind::SupportFace, points: ring.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                    }
                    left = grown(&left, -room);
                }
            } else {
                for points in fill::lines(&close, sp + s.support_roof_spacing.max(0.0), std::f64::consts::FRAC_PI_2) {
                    paths.push(Path { kind: Kind::SupportFace, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
            }
        }
        let mut by_island: Vec<(Shapes, Vec<Path>)> = Vec::new();
        let mut fills: Vec<Path> = Vec::new();
        let mut tops: Vec<Path> = Vec::new();
        // One island of the layer after the other, each time the nearest:
        // all the walls of one before the nozzle goes to the next.
        let mut islands: Vec<(usize, &Vec<Vec<P>>)> = outlines[i].iter().enumerate().filter(|(_, shape)| shape.first().is_some_and(|c| !c.is_empty())).collect();
        while !islands.is_empty() {
            let near = (0..islands.len())
                .min_by(|&a, &b| {
                    let away = |n: usize| last_at.map_or(0.0, |at: P| islands[n].1[0].iter().map(|p| (p[0] - at[0]).hypot(p[1] - at[1])).fold(f64::MAX, f64::min));
                    away(a).total_cmp(&away(b))
                })
                .unwrap_or(0);
            let (island_at, island) = islands.swap_remove(near);
            let island: Shapes = vec![island.clone()];
            let mut mine: Vec<Path> = Vec::new();
            // (On from the back corner of this one: where its walls begin.)
            last_at = island[0][0].iter().copied().max_by(|a, b| (a[1], a[0]).partial_cmp(&(b[1], b[0])).unwrap());
            // Walls, the inner ones first and the one that shows last.
            let order: Vec<usize> = if s.sandwich && s.walls >= 3 {
                // (The second wall, the one that shows against it, then the rest.)
                [1, 0].into_iter().chain(2..s.walls).collect()
            } else if s.outer_first {
                (0..s.walls).collect()
            } else {
                (0..s.walls).rev().collect()
            };
            // (The extra walls of a spot, innermost first: each only as
            // far as its spot reaches.)
            if most_walls > s.walls && !s.vase {
                for k in (s.walls..most_walls).rev() {
                    let there = in_spots_or_hung(i, k + 1);
                    if there.is_empty() {
                        continue;
                    }
                    let rings: Vec<Vec<P>> = grown_sharp(&grown(&island, -(w * 0.95 + k as f64 * sp)), w * 0.45)
                        .into_iter()
                        .flatten()
                        .filter(|c| c.len() > 2)
                        .map(|c| c.iter().copied().chain([c[0]]).collect())
                        .collect();
                    for points in fill::clipped(rings, &there) {
                        if points.windows(2).map(|l| dist(l[0], l[1])).sum::<f64>() > w * 2.0 {
                            mine.push(Path { kind: Kind::Wall, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                        }
                    }
                }
            }
            // Where a line hangs out over the layer below, it is printed
            // slower: by how much of its width has nothing under it (its
            // middle and a quarter to each side).
            let hanging = |contour: &[P], closed: bool, k: usize| -> Vec<u8> {
                if i == 0 {
                    return Vec::new();
                }
                let below = &outlines[i - 1];
                let slow: Vec<u8> = (0..if closed { contour.len() } else { contour.len().saturating_sub(1) })
                    .map(|a| {
                        let (p, q) = (contour[a], contour[(a + 1) % contour.len()]);
                        let long = dist(p, q).max(1e-9);
                        let (m, side) = ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], [(q[1] - p[1]) / long * w * 0.2, (p[0] - q[0]) / long * w * 0.2]);
                        let out = |at: P| u8::from(!fill::inside(below, at));
                        let hangs = out(m) + out([m[0] + side[0], m[1] + side[1]]) + out([m[0] - side[0], m[1] - side[1]]);
                        // (Over an edge that itself hung out: gently.)
                        if hangs == 0 && s.curl_slow && k == 0 && i > 1 && !fill::inside(&outlines[i - 2], [m[0] - side[0] * 2.0, m[1] - side[1] * 2.0]) && !fill::inside(&outlines[i - 2], [m[0] + side[0] * 2.0, m[1] + side[1] * 2.0]) {
                            return 2;
                        }
                        hangs
                    })
                    .collect();
                if slow.iter().all(|&k| k == 0) { Vec::new() } else { slow }
            };
            // The walls worked out beforehand, when they were: every line
            // as wide, from point to point, as its share of the part there.
            let real_here = real.get(i).and_then(|layer| layer.get(island_at)).and_then(|made| made.as_ref());
            if let Some((lines, _)) = real_here {
                for k in order.iter().copied().chain(s.walls..lines.iter().map(|l| l.k + 1).max().unwrap_or(0)) {
                    for line in lines.iter().filter(|l| l.k == k) {
                        let kind = if k == 0 { Kind::OuterWall } else { Kind::Wall };
                        let usual = if k == 0 { outer_wide } else { w };
                        let long: f64 = line.points.windows(2).map(|l| dist(l[0], l[1])).sum::<f64>().max(1e-9);
                        let mean = line.points.windows(2).zip(&line.wide).map(|(l, wide)| dist(l[0], l[1]) * wide).sum::<f64>() / long;
                        // (A rough skin on the outside that shows, not in
                        // holes and not on the bed.)
                        let hole = line.closed && (0..line.points.len()).map(|a| line.points[a][0] * line.points[(a + 1) % line.points.len()][1] - line.points[(a + 1) % line.points.len()][0] * line.points[a][1]).sum::<f64>() < 0.0;
                        let rough_here: Vec<(P, f64)> = if s.fuzzy > 0.0 || k > 0 || i == 0 || hole || !line.closed {
                            Vec::new()
                        } else {
                            s.spots
                                .iter()
                                .filter(|spot| spot.rough && (heights[i].0 - (spot.at[2] + shift[2] as f64)).abs() < spot.radius)
                                .map(|spot| {
                                    let dz = heights[i].0 - (spot.at[2] + shift[2] as f64);
                                    ([spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64], (spot.radius * spot.radius - dz * dz).sqrt())
                                })
                                .collect()
                        };
                        let all_rough = s.fuzzy > 0.0 && (k == 0 || s.fuzzy_walls) && (i > 0 || s.fuzzy_first) && line.closed && (!hole || s.fuzzy_holes);
                        if all_rough || !rough_here.is_empty() {
                            let points = if all_rough { rough(&line.points, s.fuzzy, i as u64, &[], heights[i].0, s) } else { rough(&line.points, 0.3, i as u64, &rough_here, heights[i].0, s) };
                            if points.len() >= 3 {
                                let slow = hanging(&points, true, k);
                                mine.push(Path { kind, points, closed: true, slow, width: if (mean - w).abs() > 0.004 { mean } else { 0.0 }, lift: Vec::new(), more: Vec::new() });
                            }
                            continue;
                        }
                        // (An inner wall stops where the top is bare.)
                        if k > 0 && !bare[i].is_empty() {
                            let mut round = line.points.clone();
                            if line.closed {
                                round.push(line.points[0]);
                            }
                            let whole: f64 = round.windows(2).map(|l| dist(l[0], l[1])).sum();
                            let kept = fill::clipped(vec![round], &without(&grown(&outlines[i], 1.0), &bare[i]));
                            let left: f64 = kept.iter().flat_map(|run| run.windows(2)).map(|l| dist(l[0], l[1])).sum();
                            if left < whole - 0.05 {
                                for points in kept.into_iter().filter(|run| run.windows(2).map(|l| dist(l[0], l[1])).sum::<f64>() > w) {
                                    mine.push(Path { kind, points, closed: false, slow: Vec::new(), width: if (mean - w).abs() > 0.004 { mean } else { 0.0 }, lift: Vec::new(), more: Vec::new() });
                                }
                                continue;
                            }
                        }
                        if line.points.len() < 2 || (line.closed && line.points.len() < 3) {
                            continue;
                        }
                        let slow = hanging(&line.points, line.closed, k);
                        // (As wide as usual all along: nothing to say.)
                        let even = line.wide.iter().all(|wide| (wide - usual).abs() < 0.004);
                        let base = if even { usual } else { mean };
                        let more: Vec<f64> = if line.wide.iter().all(|wide| (wide - base).abs() < 0.004) { Vec::new() } else { line.wide.iter().map(|wide| wide - base).collect() };
                        mine.push(Path { kind, points: line.points.clone(), closed: line.closed, slow, width: if (base - w).abs() > 1e-9 { base } else { 0.0 }, lift: Vec::new(), more });
                    }
                }
            }
            for k in order.into_iter().filter(|_| real_here.is_none()) {
                let kind = if k == 0 { Kind::OuterWall } else { Kind::Wall };
                // (Only where there is room for the line on both sides of a strip:
                // two lines on top of each other are worse than none.)
                // (The wall that shows may be narrower: its middle then lies
                // half of its own width inside the outline.)
                let own = if k == 0 { outer_wide } else { w };
                // (Kept clear of the wall that shows: by as much as lines
                // side by side otherwise press into each other.)
                let clear = if s.precise_wall && k > 0 {
                    (if s.outer_width > 0.0 { s.outer_width.clamp(w * 0.6, w * 1.5) } else { w } - sp).max(0.0)
                } else {
                    0.0
                };
                let rings = grown_sharp(&grown(&island, -(w * 0.95 + (own - w) / 2.0 + k as f64 * sp + clear)), w * 0.45);
                for (hole, contour) in rings.into_iter().flat_map(|shape| shape.into_iter().enumerate().map(|(c, contour)| (c > 0, contour))) {
                    // (A rough skin on the outside that shows, not in holes
                    // and not on the bed.)
                    // (Rough all over, or only where that was painted.)
                    let rough_here: Vec<(P, f64)> = if s.fuzzy > 0.0 || k > 0 || i == 0 || hole {
                        Vec::new()
                    } else {
                        s.spots
                            .iter()
                            .filter(|spot| spot.rough && (heights[i].0 - (spot.at[2] + shift[2] as f64)).abs() < spot.radius)
                            .map(|spot| {
                                let dz = heights[i].0 - (spot.at[2] + shift[2] as f64);
                                ([spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64], (spot.radius * spot.radius - dz * dz).sqrt())
                            })
                            .collect()
                    };
                    let contour = if s.fuzzy > 0.0 && (k == 0 || s.fuzzy_walls) && (i > 0 || s.fuzzy_first) && (!hole || s.fuzzy_holes) {
                        rough(&contour, s.fuzzy, i as u64, &[], heights[i].0, s)
                    } else if !rough_here.is_empty() {
                        rough(&contour, 0.3, i as u64, &rough_here, heights[i].0, s)
                    } else {
                        contour
                    };
                    if contour.len() >= 3 {
                        // Where the line hangs out over the layer below, it is
                        // printed slower: by how much of its width has nothing
                        // under it (its middle and a quarter to each side).
                        let slow = hanging(&contour, true, k);
                        // (An inner wall stops where the top is bare.)
                        if k > 0 && !bare[i].is_empty() {
                            let mut round = contour.clone();
                            round.push(contour[0]);
                            let long: f64 = round.windows(2).map(|l| dist(l[0], l[1])).sum();
                            let kept = fill::clipped(vec![round], &without(&grown(&outlines[i], 1.0), &bare[i]));
                            let left: f64 = kept.iter().flat_map(|run| run.windows(2)).map(|l| dist(l[0], l[1])).sum();
                            if left < long - 0.05 {
                                for points in kept.into_iter().filter(|run| run.windows(2).map(|l| dist(l[0], l[1])).sum::<f64>() > w) {
                                    mine.push(Path { kind, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                                }
                                continue;
                            }
                        }
                        mine.push(Path { kind, points: contour, closed: true, slow, width: if own != w { own } else { 0.0 }, lift: Vec::new(), more: Vec::new() });
                    }
                }
            }
            // Where the part is too thin for a wall on each side: one line
            // down the middle, as wide as the part is there.
            // The same between walls: where the next wall inward does not fit,
            // the strip that is left gets its one line.
            for k in (0..s.walls).filter(|_| real_here.is_none()) {
                let room = if k == 0 { island.clone() } else { grown(&island, -(w / 2.0 + (k as f64 - 0.5) * sp)) };
                let walled = grown(&grown(&island, -(w * 0.95 + k as f64 * sp)), w * 0.95 + 0.02);
                let thin = opened(&without(&room, &walled), 0.08);
                for (points, closed, width) in crate::thin::spines(&thin).unwrap_or_else(|| middles(&thin)) {
                    // (Too thin for a good line, with a wall on both
                    // sides: those take it up, half each.)
                    // (All the lines across the part there share its
                    // width evenly: the walls on both sides move and
                    // change in width, and the strip gets no line, one,
                    // or two side by side, whichever comes nearest to
                    // the usual width.)
                    if s.even_walls && width >= 0.03 && points.len() >= 2 {
                        if let Some((lines, each)) = shared(&mut mine, &points, closed, width, w, sp, k) {
                            match lines {
                                0 => {}
                                1 => mine.push(Path { kind: Kind::Thin, points, closed, slow: Vec::new(), width: each, lift: Vec::new(), more: Vec::new() }),
                                _ => {
                                    for (points, closed) in side_by_side(&points, closed, each * sp / w / 2.0) {
                                        mine.push(Path { kind: Kind::Thin, points, closed, slow: Vec::new(), width: each, lift: Vec::new(), more: Vec::new() });
                                    }
                                }
                            }
                            continue;
                        }
                    }
                    if width < 0.15 {
                        continue;
                    }
                    mine.push(Path { kind: Kind::Thin, points, closed, slow: Vec::new(), width: width.clamp(0.2, w * 1.7), lift: Vec::new(), more: Vec::new() });
                }
            }
            // A part with holes: the walls round each hole are printed
            // together (its inner ones, then the one that shows) before
            // the nozzle goes on to the next hole, and the outside comes
            // last. Otherwise the nozzle goes past every hole twice.
            if island[0].len() > 1 && !(s.sandwich && s.walls >= 3) && !s.vase {
                mine = by_contour(mine, &island[0], last_at);
            }
            by_island.push((island, mine));
        }
        // What has part above and below for enough layers stays open
        // inside; the rest is closed.
        let listed = s.fill_angles.len() >= 2 && s.fill_angles.windows(2).all(|w| ((w[0] - w[1]).rem_euclid(180.0) - 90.0).abs() < 85.0);
        let angle = if listed { s.fill_angles[i % s.fill_angles.len()] } else if i % 2 == 0 { s.fill_angle } else { s.fill_angle + 90.0 }.to_radians();
        let mut open = inner[i].clone();
        // (Counted in mm, as so many layers of the usual height: thin
        // layers need more of them for a roof as thick.)
        let (z, slack) = (heights[i].0, 1e-6);
        let (roof, floor) = (
            if s.top > 0 { (s.top as f64 * s.layer).max(s.top_thick) } else { 0.0 },
            if s.bottom > 0 { (s.bottom as f64 * s.layer).max(s.bottom_thick) } else { 0.0 },
        );
        for j in 0..n {
            let near = if j < i { z - heights[j].0 <= floor + slack } else { heights[j].0 - z <= roof + slack };
            if j != i && near {
                open = both(&open, &covers[j]);
            }
        }
        if let (Some(bed), true) = (beds.get(i + 1), roof > 0.0) {
            open = both(&open, bed);
        }
        if z - heights[0].0 < floor - slack || heights[n - 1].0 - z < roof - slack {
            open.clear();
        }
        // (A hair of a ring on a wall that barely leans is left out.)
        let mut solid = opened(&without(&inner[i], &open), 0.12);
        // A small closed patch with part right over and right under it is
        // seen by nobody and holds nothing up: left out, unless it closes a
        // whole room of the inside. Such bits lie behind every short piece
        // of sloping wall, and the nozzle went round for each of them in
        // every layer. (As OrcaSlicer's discover_vertical_shells filters
        // them: under 1.5 mm of line, or under 8 mm and wrapped in the part.)
        if i > 0 && i + 1 < n && !solid.is_empty() && !open.is_empty() {
            let line = sp * 1.05;
            let wrapped = both(&outlines[i - 1], &outlines[i + 1]);
            let before = solid.len();
            solid.retain(|patch| {
                let patch = vec![patch.clone()];
                let size = area(&patch);
                if size >= line * 8.0 || (size >= line * 1.5 && area(&without(&patch, &wrapped)) > 1e-4) {
                    return true;
                }
                let around = grown(&patch, line);
                inner[i].iter().any(|room| area(&without(&vec![room.clone()], &around)) < 1e-6)
            });
            if solid.len() != before {
                open = without(&inner[i], &solid);
            }
        }
        // (A sliver of closed layer is not worth its lines; a closed patch
        // reaches a little under the open part beside it, to rest on.)
        if area(&solid) < w * w * 2.0 {
            solid.clear();
        } else if !open.is_empty() {
            // (A ring on a slope stays the ring it is.)
            let broad = opened(&solid, w);
            let rings = opened(&without(&solid, &grown(&broad, 0.05)), 0.1);
            solid = both(&either(&grown(&broad, w * 1.5), &grown(&rings, 0.1)), &inner[i]);
            open = without(&inner[i], &solid);
        }
        // A closed patch with nothing under it is a bridge: lines the
        // short way across, resting on both sides.
        if i > 0 && !solid.is_empty() {
            // (Thin infill below carries no closed layer either: the first
            // one over it is laid as a bridge from wall to wall.)
            let in_air = opened(&without(&solid, &outlines[i - 1]), w * 0.5);
            // (Only where it is a real stretch of it, not a rim.)
            let over_infill = if s.infill < 50.0 && heights[i].1 >= 0.15 { opened(&both(&solid, &open_below), w * 2.0) } else { Shapes::new() };
            let real_air = in_air.clone();
            let in_air = either(&in_air, &over_infill);
            if area(&in_air) > 3.0 {
                let bridge = both(&grown(&in_air, w * 3.0), &inner[i]);
                solid = without(&solid, &bridge);
                // The way across is the one where most lines rest on the
                // layer below at both ends.
                let below = &outlines[i - 1];
                let rests = |p: P| fill::inside(below, p);
                let resting = |a: f64| {
                    let (mut held, mut all) = (0.0, 0.0);
                    for run in fill::lines(&bridge, 1.5, a) {
                        for l in run.chunks_exact(2) {
                            let long = (l[0][0] - l[1][0]).hypot(l[0][1] - l[1][1]);
                            all += long;
                            if rests(l[0]) && rests(l[1]) {
                                held += long;
                            }
                        }
                    }
                    if all > 0.0 { held / all } else { 0.0 }
                };
                // (Over infill there is something under it everywhere: the
                // usual way of this layer, across the infill.)
                let across = if area(&real_air) < 3.0 {
                    angle
                } else {
                    (0..12).map(|k| (k as f64 * 15.0).to_radians()).max_by(|a, b| resting(*a).total_cmp(&resting(*b))).unwrap_or(0.0)
                };
                for points in fill::lines(&bridge, (s.nozzle_hole + 0.05) / s.bridge_density.clamp(0.4, 1.2), across) {
                    fills.push(Path { kind: Kind::Bridge, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
            }
        }
        // A small room of infill is not worth its few lines: closed too.
        if !open.is_empty() {
            let (small, big): (Shapes, Shapes) = open.iter().cloned().partition(|room| area(&vec![room.clone()]) < s.solid_below);
            if !small.is_empty() {
                solid = either(&solid, &small);
                open = big;
            }
        }
        open_below = open.clone();
        // Narrow strips and small patches are closed with lines that run
        // along them, not with a zigzag of stubs.
        let (narrow, broad): (Shapes, Shapes) = solid.iter().cloned().partition(|patch| {
            let patch = vec![patch.clone()];
            area(&patch) < 20.0 || area(&grown(&patch, -sp * 1.6)) < area(&patch) * 0.25
        });
        for patch in &narrow {
            // A strip along the walls (the ring on a slope) is so many
            // lines beside the innermost wall, as few as cover nearly all
            // of it: neat rings, however lumpy the strip is.
            let strip = vec![patch.clone()];
            let all = area(&strip);
            // (As wide as it is on average: its area over half the way
            // round it.)
            let round: f64 = strip.iter().flatten().map(|c| (0..c.len()).map(|a| dist(c[a], c[(a + 1) % c.len()])).sum::<f64>()).sum();
            let lines = ((all / (round / 2.0).max(1e-6) / sp - 0.2).round() as usize).clamp(1, 6);
            let beside = area(&both(&strip, &without(&inner[i], &grown(&inner[i], -(lines as f64 + 1.0) * sp)))) >= all * 0.85;
            if let Some(k) = beside.then_some(lines) {
                let near = grown(&strip, sp * 1.5);
                for j in 0..k {
                    let rings: Vec<Vec<P>> = grown(&inner[i], -(0.25 + j as f64) * sp)
                        .into_iter()
                        .flatten()
                        .filter(|c| c.len() > 2)
                        .map(|mut c| {
                            c.push(c[0]);
                            c
                        })
                        .collect();
                    for points in fill::clipped(rings, &near) {
                        let long: f64 = points.windows(2).map(|p| dist(p[0], p[1])).sum();
                        if long > sp * 2.0 {
                            fills.push(Path { kind: Kind::Solid, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                        }
                    }
                }
                continue;
            }
            // (Out to where the wall beside it ends.) Rings from the
            // outside in where two fit side by side, and one line as wide
            // as what is left where they do not.
            let mut left = grown(&vec![patch.clone()], sp * 0.25);
            for _ in 0..40 {
                if left.is_empty() {
                    break;
                }
                let wide = opened(&left, sp);
                // (A last blob too small for two lines side by side, yet
                // no strip: one small ring in it.)
                let blob = if wide.is_empty() && area(&left) < sp * sp * 9.0 { grown(&left, -sp * 0.45) } else { Shapes::new() };
                for contour in blob.iter().flatten().filter(|c| c.len() > 2) {
                    fills.push(Path { kind: Kind::Solid, points: contour.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
                let strips = if blob.is_empty() { opened(&without(&left, &wide), 0.08) } else { Shapes::new() };
                for (points, closed, width) in middles(&strips) {
                    if width >= 0.15 {
                        fills.push(Path { kind: Kind::Thin, points, closed, slow: Vec::new(), width: width.clamp(0.2, w * 1.7), lift: Vec::new(), more: Vec::new() });
                    }
                }
                for contour in grown(&wide, -sp / 2.0).into_iter().flatten().filter(|c| c.len() > 2) {
                    fills.push(Path { kind: Kind::Solid, points: contour, closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
                left = grown(&wide, -sp);
            }
        }
        // A patch that shows from above is filled in turn, from one side
        // to the other; the rest any way that is quickest.
        // (The underside on the bed shows too.)
        let (shows, hidden): (Shapes, Shapes) = broad.into_iter().partition(|patch| {
            let patch = vec![patch.clone()];
            i == 0 || outlines.get(i + 1).is_none_or(|above| area(&without(&patch, above)) > area(&patch) * 0.3)
        });
        for points in fill::lines(&hidden, sp, angle) {
            fills.push(Path { kind: Kind::Solid, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
        }
        // (A top may be laid in narrower lines, closer together.)
        let top_wide = if i > 0 && s.top_width > 0.0 { s.top_width.clamp(w * 0.6, w * 1.5) } else { w };
        // (A top that slopes follows the true shape: every point of its
        // lines at the height the part has there, at most half a layer
        // up or down, instead of in steps.)
        let near: std::collections::HashMap<(i32, i32), Vec<usize>> = if s.contour_tops && i > 0 && !s.iron {
            let (z, h) = (heights[i].0 as f32, heights[i].1 as f32);
            let mut near: std::collections::HashMap<(i32, i32), Vec<usize>> = std::collections::HashMap::new();
            for (t, tri) in placed.iter().enumerate() {
                let (lo, hi) = (tri[0][2].min(tri[1][2]).min(tri[2][2]), tri[0][2].max(tri[1][2]).max(tri[2][2]));
                let up = (tri[1][0] - tri[0][0]) * (tri[2][1] - tri[0][1]) - (tri[1][1] - tri[0][1]) * (tri[2][0] - tri[0][0]);
                if hi < z - h || lo > z + h || up <= 1e-9 {
                    continue;
                }
                let cell = |v: f32| (v / 2.0).floor() as i32;
                let (x0, x1) = (cell(tri[0][0].min(tri[1][0]).min(tri[2][0])), cell(tri[0][0].max(tri[1][0]).max(tri[2][0])));
                let (y0, y1) = (cell(tri[0][1].min(tri[1][1]).min(tri[2][1])), cell(tri[0][1].max(tri[1][1]).max(tri[2][1])));
                if (x1 - x0) as i64 * (y1 - y0) as i64 > 40_000 {
                    continue;
                }
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        near.entry((x, y)).or_default().push(t);
                    }
                }
            }
            near
        } else {
            std::collections::HashMap::new()
        };
        let lift_at = |p: P| -> f64 {
            let (z, h) = (heights[i].0, heights[i].1);
            let mut best: Option<f64> = None;
            for t in near.get(&((p[0] / 2.0).floor() as i32, (p[1] / 2.0).floor() as i32)).into_iter().flatten() {
                let [a, b, c] = placed[*t].map(|q| [q[0] as f64, q[1] as f64, q[2] as f64]);
                let det = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                let u = ((p[0] - a[0]) * (c[1] - a[1]) - (p[1] - a[1]) * (c[0] - a[0])) / det;
                let v = ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / det;
                if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                    continue;
                }
                let here = a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]) - z;
                if here.abs() <= h / 2.0 + 0.02 && best.is_none_or(|was: f64| here.abs() < was.abs()) {
                    best = Some(here);
                }
            }
            best.map_or(0.0, |d| d.clamp(-h / 2.0, h / 2.0))
        };
        let top_lines = if (i > 0 && s.top_rings) || (i == 0 && s.bottom_rings) {
            // Rings from the edge inward; the last one closes the middle.
            let room = sp + top_wide - w;
            let (mut rings, mut left) = (Vec::new(), grown(&shows, -room / 2.0));
            for _ in 0..2000 {
                if left.is_empty() {
                    break;
                }
                rings.extend(left.iter().flatten().filter(|c| c.len() > 2).map(|c| c.iter().copied().chain([c[0]]).collect::<Vec<P>>()));
                left = grown(&left, -room);
            }
            rings
        } else {
            fill::monotonic(&shows, sp + top_wide - w, angle)
        };
        for points in top_lines {
            tops.push(Path { kind: Kind::Top, points, closed: false, slow: Vec::new(), width: if top_wide != w { top_wide } else { 0.0 }, lift: Vec::new(), more: Vec::new() });
        }
        // Spots with infill of their own: each its patch of the open
        // inside, the later ones over the earlier.
        let mut painted: Vec<(Shapes, f64, Pattern)> = Vec::new();
        for (n, spot) in s.spots.iter().enumerate().filter(|(_, spot)| spot.infill.is_some() || spot.pattern.is_some()) {
            let key = (spot.infill.unwrap_or(s.infill).clamp(0.0, 100.0), spot.pattern.unwrap_or(s.pattern));
            // (All spots made the same way as one patch.)
            if s.spots[..n].iter().any(|other| (other.infill.is_some() || other.pattern.is_some()) && (other.infill.unwrap_or(s.infill).clamp(0.0, 100.0), other.pattern.unwrap_or(s.pattern)) == key) {
                continue;
            }
            let there = both(&open, &in_spots(heights[i].0, &|other| (other.infill.is_some() || other.pattern.is_some()) && (other.infill.unwrap_or(s.infill).clamp(0.0, 100.0), other.pattern.unwrap_or(s.pattern)) == key));
            if !there.is_empty() {
                for earlier in painted.iter_mut() {
                    earlier.0 = without(&earlier.0, &there);
                }
                painted.push((there, key.0, key.1));
            }
        }
        if s.infill > 0.5 || !painted.is_empty() {
            let open = if s.infill > 0.5 { painted.iter().fold(open.clone(), |left, (there, _, _)| without(&left, there)) } else { Shapes::new() };
            // (Wider lines of infill lie as much further apart.)
            let infill_wide = if s.infill_width > 0.0 { s.infill_width.clamp(w * 0.8, w * 1.6) } else { w };
            let sp = sp + infill_wide - w;
            let room = sp / (s.infill.max(0.5) / 100.0).min(1.0);
            let pattern = |open: &Shapes, room: f64, shape: Pattern| -> Vec<Vec<P>> {
                match shape {
                    Pattern::Lines => fill::lines(open, room, angle),
                    Pattern::Grid => crossed(open, room * 2.0, &[45.0, 135.0]),
                    Pattern::Triangles => crossed(open, room * 3.0, &[0.0, 60.0, 120.0]),
                    Pattern::Stars => {
                        let pieces: Vec<Vec<P>> = [(0.0f64, 0.0), (60.0, 0.0), (120.0, room * 1.5)].iter().flat_map(|(a, aside)| fill::shifted(open, room * 3.0, a.to_radians(), *aside)).collect();
                        fill::chained(open, fill::linked(open, pieces, room * 3.0 * 1.5), room * 3.0 * 1.5)
                    }
                    Pattern::Gyroid => fill::gyroid(open, room, heights[i].0),
                    // (Each a little closer than worked out, for what is lost at the
                    // walls: as much plastic as straight lines take.)
                    Pattern::Maze => fill::maze(open, room * 0.9, s.centre),
                    Pattern::StarSpiral => fill::star_spiral(open, room * 0.94, s.centre),
                    Pattern::Diamond => {
                        // sin x sin y sin z - cos x cos y cos z = 0
                        let k = std::f64::consts::TAU / (room * 2.8);
                        let (sz, cz) = (heights[i].0 * k).sin_cos();
                        fill::level(open, room * 2.8 / 20.0, |x, y| (x * k).sin() * (y * k).sin() * sz - (x * k).cos() * (y * k).cos() * cz)
                    }
                    Pattern::Twisted => {
                        // cos 2x sin y cos z + cos 2y sin z cos x + cos 2z sin x cos y = 0
                        let k = std::f64::consts::TAU / (room * 4.02);
                        let (sz, cz, c2z) = ((heights[i].0 * k).sin(), (heights[i].0 * k).cos(), (2.0 * heights[i].0 * k).cos());
                        fill::level(open, room * 4.02 / 28.0, |x, y| {
                            let (x, y) = (x * k, y * k);
                            (2.0 * x).cos() * y.sin() * cz + (2.0 * y).cos() * sz * x.cos() + c2z * x.sin() * y.cos()
                        })
                    }
                    Pattern::Honeycomb => fill::honeycomb(open, room, sp),
                    // (After FillQuarterCubic of OrcaSlicer, which has it from Cura.)
                    Pattern::Pyramids => {
                        let period = room * 4.0;
                        let aside = |phase: f64| {
                            let shift = ((heights[i].0 + phase * period * 2.0) * std::f64::consts::FRAC_1_SQRT_2).rem_euclid(period);
                            // (The same to either side; and never two lines on top of each other.)
                            shift.min(period - shift).min(period / 2.0 - infill_wide / 2.0).max(infill_wide / 2.0)
                        };
                        let (a, b) = (aside(0.0), aside(0.5));
                        let pieces: Vec<Vec<P>> = [(45.0f64, a), (45.0, -a), (135.0, b), (135.0, -b)].iter().flat_map(|(way, aside)| fill::shifted(open, period, way.to_radians(), *aside)).collect();
                        fill::chained(open, fill::linked(open, pieces, room * 3.0), room * 3.0)
                    }
                    Pattern::Cells => fill::cells(open, room, heights[i].0),
                    // (As OrcaSlicer's cross zag with its step of 0.4 mm on layers of 0.2:
                    // one layer aside to the left, the next to the right, as far as it is high.)
                    Pattern::Leaning => fill::slid(open, room, std::f64::consts::FRAC_PI_4, if i % 2 == 0 { -heights[i].0 } else { heights[i].0 }),
                    // (As its locked zag: leaning within 15 mm of the walls, upright
                    // deeper in, and the upright ones a mm into the leaning.)
                    Pattern::LeaningSkin => {
                        let deep = grown(open, -15.0);
                        let mut runs = fill::slid(&without(open, &deep), room, std::f64::consts::FRAC_PI_4, if i % 2 == 0 { -heights[i].0 } else { heights[i].0 });
                        runs.extend(fill::lines(&both(&grown(&deep, 1.0), open), room, std::f64::consts::FRAC_PI_4));
                        runs
                    }
                    Pattern::Aligned => fill::lines(open, room, std::f64::consts::FRAC_PI_4),
                    Pattern::CrossHatch => {
                        let turn = if ((heights[i].0 / 2.0).floor() as i64) % 2 == 0 { 1.0 } else { 3.0 };
                        fill::lines(open, room, turn * std::f64::consts::FRAC_PI_4)
                    }
                    Pattern::Lattice => {
                        let step = heights[i].0 * 0.7;
                        let pieces: Vec<Vec<P>> = [(45.0f64, step), (135.0, -step)].iter().flat_map(|(a, aside)| fill::shifted(open, room * 2.0, a.to_radians(), *aside)).collect();
                        fill::chained(open, fill::linked(open, pieces, room * 2.0 * 1.5), room * 2.0 * 1.5)
                    }
                    Pattern::Spiral => {
                        // (Round the middle of the bed, so every layer
                        // lies on the one below; as far as the room goes.)
                        let c = s.centre;
                        let far = open.iter().flatten().flatten().map(|p| dist(*p, c)).fold(0.0, f64::max);
                        let near = if fill::inside(open, c) { 0.0 } else { open.iter().flatten().flatten().map(|p| dist(*p, c)).fold(f64::MAX, f64::min).max(room) - room };
                        let per_turn = room / std::f64::consts::TAU;
                        let (mut turn, mut line) = (near / per_turn, Vec::new());
                        while turn * per_turn <= far + room && line.len() < 400_000 {
                            let r = turn * per_turn;
                            line.push([c[0] + r * turn.cos(), c[1] + r * turn.sin()]);
                            turn += (1.0 / r.max(1.0)).min(0.3);
                        }
                        fill::clipped(vec![line], open)
                    }
                    Pattern::Concentric => {
                        let (mut rings, mut left) = (Vec::new(), grown(open, -room / 2.0));
                        for _ in 0..400 {
                            if left.is_empty() {
                                break;
                            }
                            rings.extend(left.iter().flatten().filter(|c| c.len() > 2).map(|c| c.iter().copied().chain([c[0]]).collect::<Vec<P>>()));
                            left = grown(&left, -room);
                        }
                        rings
                    }
                    Pattern::Cubic => {
                        // (The faces of the cubes lean 35 degrees off upright:
                        // each of the three ways steps aside as it rises.)
                        let step = heights[i].0 * std::f64::consts::FRAC_1_SQRT_2;
                        let pieces: Vec<Vec<P>> =
                            [0.0f64, 60.0, 120.0].iter().flat_map(|a| fill::shifted(open, room * 3.0, a.to_radians(), step)).collect();
                        fill::chained(open, fill::linked(open, pieces, room * 3.0 * 1.5), room * 3.0 * 1.5)
                    }
                }
            };
            // (Waves and honeycomb do not lie over themselves at half as
            // many: those stay as they are.)
            let zones: Vec<(Shapes, f64)> = match under_roof.get(i) {
                Some((dense, half)) if !matches!(s.pattern, Pattern::Gyroid | Pattern::Honeycomb | Pattern::Concentric | Pattern::Spiral | Pattern::Maze | Pattern::StarSpiral | Pattern::Diamond | Pattern::Twisted | Pattern::Pyramids | Pattern::Cells | Pattern::Leaning | Pattern::LeaningSkin) => {
                    let (mut dense, mut half) = (both(&open, dense), both(&open, half));
                    if s.infill_adaptive {
                        // (And a band along the walls: all of it close to
                        // them, half of it a little further in.)
                        let close = 2.0f64.max(room);
                        dense = either(&dense, &without(&open, &grown(&open, -close)));
                        half = either(&half, &without(&open, &grown(&open, -(close + 3.0 * room))));
                    }
                    vec![(dense.clone(), room), (without(&half, &dense), room * 2.0), (without(&open, &either(&half, &dense)), room * 4.0)]
                }
                _ if !hollow[i].is_empty() => vec![(without(&open, &grown(&hollow[i], w * 0.75)), room)],
                _ => vec![(open.clone(), room)],
            };
            let runs: Vec<Vec<P>> = if zones.len() == 1 {
                pattern(&zones[0].0, zones[0].1, s.pattern)
            } else {
                // The lines of every zone each on their own, then joined
                // along the real walls only: never along the edge of a zone.
                let step = heights[i].0 * std::f64::consts::FRAC_1_SQRT_2;
                let (ways, apart): (&[f64], f64) = match s.pattern {
                    Pattern::Grid => (&[45.0, 135.0], 2.0),
                    Pattern::Triangles | Pattern::Cubic | Pattern::Stars => (&[0.0, 60.0, 120.0], 3.0),
                    Pattern::Lattice => (&[45.0, 135.0], 2.0),
                    _ => (&[], 1.0),
                };
                let pieces: Vec<Vec<P>> = zones
                    .iter()
                    .flat_map(|(zone, room)| -> Vec<Vec<P>> {
                        match s.pattern {
                            Pattern::Cubic => ways.iter().flat_map(|a| fill::shifted(zone, room * apart, a.to_radians(), step)).collect(),
                            Pattern::Stars => ways.iter().flat_map(|a| fill::shifted(zone, room * apart, a.to_radians(), if *a > 100.0 { room * apart / 2.0 } else { 0.0 })).collect(),
                            Pattern::Lines => fill::apart(zone, *room, angle),
                            Pattern::Aligned => fill::apart(zone, *room, std::f64::consts::FRAC_PI_4),
                            Pattern::CrossHatch => fill::apart(zone, *room, if ((heights[i].0 / 2.0).floor() as i64) % 2 == 0 { 1.0 } else { 3.0 } * std::f64::consts::FRAC_PI_4),
                            Pattern::Lattice => ways.iter().flat_map(|a| fill::shifted(zone, room * apart, a.to_radians(), heights[i].0 * if *a < 90.0 { 0.7 } else { -0.7 })).collect(),
                            _ => ways.iter().flat_map(|a| fill::apart(zone, room * apart, a.to_radians())).collect(),
                        }
                    })
                    .collect();
                fill::chained(&open, fill::linked(&open, pieces, room * apart * 1.5), room * apart * 1.5)
            };
            // (Fewer, longer runs: loose ends joined along the wall.)
            let runs = fill::linked(&open, runs, s.infill_link);
            // Infill every other layer, twice as thick: when this layer's
            // inside is that of the one below, that one's infill is taken
            // away and this one's carries the plastic of both.
            let plain = s.infill_combine && zones.len() == 1 && hollow[i].is_empty() && painted.is_empty() && under_roof.is_empty() && matches!(s.pattern, Pattern::Grid | Pattern::Triangles);
            let fits = i > 0 && (heights[i].1 - heights[i - 1].1).abs() < 1e-6 && heights[i].1 * 2.0 <= s.nozzle_hole * 0.8 + 1e-9;
            let doubled = match (&open_before, layers.last_mut()) {
                (Some((at, before)), Some(below)) if *at + 1 == i && plain && fits && !open.is_empty() && area(&without(&open, before)) < 0.5 && area(&without(before, &open)) < 0.5 => {
                    below.paths.retain(|p| p.kind != Kind::Infill);
                    true
                }
                _ => false,
            };
            open_before = (plain && !doubled && !open.is_empty()).then(|| (i, open.clone()));
            let thick = if doubled { 2.0 * w - heights[i].1 * (1.0 - std::f64::consts::FRAC_PI_4) } else { 0.0 };
            let thick = if thick == 0.0 && infill_wide != w { infill_wide } else { thick };
            for points in runs {
                fills.push(Path { kind: Kind::Infill, points, closed: false, slow: Vec::new(), width: thick, lift: Vec::new(), more: Vec::new() });
            }
            for (there, percent, shape) in &painted {
                if *percent > 0.5 {
                    for points in pattern(there, sp / (percent / 100.0).min(1.0), *shape) {
                        fills.push(Path { kind: Kind::Infill, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                    }
                }
            }
            // The rim of a vault: a line round the hollow, on which the
            // rim of the next layer rests and the lines end.
            if !hollow[i].is_empty() {
                let rims: Vec<Vec<P>> = grown(&hollow[i], w * 0.5).into_iter().flatten().filter(|c| c.len() > 2).map(|c| c.iter().copied().chain([c[0]]).collect()).collect();
                for points in fill::clipped(rims, &grown(&open, -w * 0.25)) {
                    if points.windows(2).map(|l| dist(l[0], l[1])).sum::<f64>() > w * 2.0 {
                        fills.push(Path { kind: Kind::Infill, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                    }
                }
            }
        }
        // Of each island its walls, then what fills it, before the next.
        for (island, mine) in by_island {
            let (here, rest): (Vec<Path>, Vec<Path>) = fills.into_iter().partition(|f| fill::inside(&island, f.points[0]));
            if s.infill_first && i > 0 && !s.vase {
                let (sparse, solid): (Vec<Path>, Vec<Path>) = here.into_iter().partition(|f| f.kind == Kind::Infill);
                paths.extend(sparse);
                paths.extend(mine);
                paths.extend(solid);
            } else {
                paths.extend(mine);
                paths.extend(here);
            }
            fills = rest;
            // (The top that shows last, in the order it was laid out.)
            let (here, rest): (Vec<Path>, Vec<Path>) = tops.into_iter().partition(|f| fill::inside(&island, f.points[0]));
            paths.extend(here);
            tops = rest;
        }
        paths.extend(fills);
        paths.extend(tops);
        last_at = paths.last().and_then(|p| p.points.last().copied()).or(last_at);
        // The top of the part, gone over once more.
        if s.iron {
            let top = match outlines.get(i + 1) {
                Some(above) => opened(&without(&inner[i], above), w),
                None => inner[i].clone(),
            };
            for points in fill::lines(&top, s.iron_spacing.clamp(0.05, 0.5), angle + std::f64::consts::FRAC_PI_2) {
                paths.push(Path { kind: Kind::Iron, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
            }
        }
        if s.overhang_reverse && i % 2 == 1 && !s.vase {
            for path in paths.iter_mut().filter(|p| p.closed && matches!(p.kind, Kind::Wall | Kind::OuterWall) && p.points.len() > 2 && p.slow.iter().any(|k| *k >= 2)) {
                path.points[1..].reverse();
                path.slow.reverse();
                path.more.reverse();
            }
        }
        if s.walls_reversed && !s.vase {
            // (From the same place, the other way round.)
            for path in paths.iter_mut().filter(|p| p.closed && matches!(p.kind, Kind::Wall | Kind::OuterWall) && p.points.len() > 2) {
                path.points[1..].reverse();
                path.slow.reverse();
                path.more.reverse();
                if !path.lift.is_empty() {
                    path.lift[1..].reverse();
                }
            }
        }
        let inside = if s.avoid_crossing { grown(&outlines[i], -w * 0.3) } else { Shapes::new() };
        // (Every closed line that lies in a top that slopes: in steps
        // of a mm, each point at the height the part has there.)
        let mut paths = paths;
        if !near.is_empty() {
            for path in paths.iter_mut().filter(|p| matches!(p.kind, Kind::Top | Kind::Solid) && p.points.len() > 1) {
                let mut fine: Vec<P> = vec![path.points[0]];
                let count_of = |a: P, b: P| (dist(a, b) / 1.0).ceil().max(1.0) as usize;
                let ends = path.points.len() - if path.closed { 0 } else { 1 };
                for k in 0..ends {
                    let (a, b) = (path.points[k], path.points[(k + 1) % path.points.len()]);
                    let count = count_of(a, b);
                    fine.extend((1..=count).map(|c| [a[0] + (b[0] - a[0]) * c as f64 / count as f64, a[1] + (b[1] - a[1]) * c as f64 / count as f64]));
                }
                if path.closed {
                    fine.pop();
                }
                let found: Vec<f64> = fine.iter().map(|p| lift_at(*p)).collect();
                if found.iter().any(|d| d.abs() > 0.01) && path.slow.iter().all(|k| *k == 0) {
                    (path.points, path.lift, path.slow) = (fine, found, Vec::new());
                }
            }
        }
        layers.push(Layer { z: heights[i].0, height: heights[i].1, paths, spiral: false, inside, walls_in: if s.infill_link > 0.0 && s.retract_least > 0.0 { inner[i].clone() } else { Shapes::new() }, rooms: if under_roof.is_empty() && hollow[i].is_empty() && !s.infill_no_retract { Shapes::new() } else { inner[i].clone() },
            // (Where a seam was asked for: the round of each such spot at this height.)
            seams: s
                .spots
                .iter()
                .filter(|spot| spot.seam && (heights[i].0 - (spot.at[2] + shift[2] as f64)).abs() < spot.radius)
                .map(|spot| {
                    let dz = heights[i].0 - (spot.at[2] + shift[2] as f64);
                    ([spot.at[0] + shift[0] as f64, spot.at[1] + shift[1] as f64], (spot.radius * spot.radius - dz * dz).sqrt())
                })
                .collect(),
        });
    }
    if s.raft_layers > 0 && !foot.is_empty() {
        // The raft: a close first layer that sticks, open layers on it,
        // and a close one on top for the part to lie on, with a little
        // air between so the part comes off.
        let mut raft = Vec::new();
        let mut z = 0.0;
        for k in 0..s.raft_layers {
            let h = if k == 0 { s.first_layer } else { s.layer };
            z += h;
            let sp = room_of(h);
            let mut paths = Vec::new();
            let here = if k == 0 { grown(&foot, 1.5) } else { foot.clone() };
            if k < s.skirt_layers.max(1) && s.skirt {
                paths.extend(skirt(&grown(&foot, 1.5), s.skirt_distance + w / 2.0, s, k == 0));
            }
            for shape in grown(&here, -w / 2.0) {
                for ring in shape {
                    paths.push(Path { kind: Kind::Support, points: ring, closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
                }
            }
            let top = k + 1 == s.raft_layers;
            let pitch = if k == 0 { sp / 0.9 } else if top { sp + 0.2 } else { w + 1.5 };
            let angle = if k % 2 == 0 { 0.0 } else { std::f64::consts::FRAC_PI_2 };
            for points in fill::lines(&grown(&here, -(w / 2.0 + sp * 0.75)), pitch, angle) {
                paths.push(Path { kind: Kind::Support, points, closed: false, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
            }
            raft.push(Layer { z, height: h, paths, spiral: false, inside: Shapes::new(), rooms: Shapes::new(), walls_in: Shapes::new(), seams: Vec::new() });
        }
        let up = z + s.raft_gap.clamp(0.0, 0.5);
        for layer in &mut layers {
            layer.z += up;
        }
        raft.append(&mut layers);
        return raft;
    }
    layers
}

/// A closed line made rough: a point every `step` mm or so, each moved
/// in or out by up to half of `by` mm. The same every time for the same
/// layer.
fn rough(contour: &[P], by: f64, seed: u64, only: &[(P, f64)], z: f64, s: &Settings) -> Vec<P> {
    let step = s.fuzzy_step;
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 ^ contour.len() as u64;
    let mut chance = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let step = step.max(0.2);
    let mut out = Vec::new();
    let mut next = step * (0.75 + 0.5 * chance());
    for a in 0..contour.len() {
        let (p, q) = (contour[a], contour[(a + 1) % contour.len()]);
        let long = dist(p, q);
        if long < 1e-9 {
            continue;
        }
        let side = [(q[1] - p[1]) / long, (p[0] - q[0]) / long];
        while next < long {
            let off = (chance() - 0.5) * by;
            let on = [p[0] + (q[0] - p[0]) * next / long, p[1] + (q[1] - p[1]) * next / long];
            // (Bumps that hang together: read from where the point is.)
            let off = match s.fuzzy_noise {
                crate::noise::Noise::Random => off,
                kind => crate::noise::at(kind, [on[0], on[1], z], s.fuzzy_scale, s.fuzzy_octaves, s.fuzzy_keep) * by / 2.0,
            };
            // (Only in the painted places, when there are such; the
            // corners of the smooth rest are kept.)
            let off = if only.is_empty() || only.iter().any(|(mid, reach)| dist(on, *mid) <= *reach) { off } else { 0.0 };
            out.push([on[0] + side[0] * off, on[1] + side[1] * off]);
            next += step * (0.75 + 0.5 * chance());
        }
        next -= long;
        if !only.is_empty() {
            out.push(q);
        }
    }
    if out.len() < 3 { contour.to_vec() } else { out }
}

/// The walls of one island in the order of its contours: those round
/// each hole together, the holes one after the other by the shortest
/// way that ends near `last`, and those along the outside last. Other
/// lines stay behind them, as they were.
fn by_contour(mine: Vec<Path>, contours: &[Vec<P>], last: Option<P>) -> Vec<Path> {
    let boxes: Vec<[P; 2]> = contours
        .iter()
        .map(|ring| ring.iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |b, p| [[b[0][0].min(p[0]), b[0][1].min(p[1])], [b[1][0].max(p[0]), b[1][1].max(p[1])]]))
        .collect();
    let to_ring = |p: P, ring: &[P]| -> f64 {
        (0..ring.len())
            .map(|a| {
                let (from, to) = (ring[a], ring[(a + 1) % ring.len()]);
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let t = (((p[0] - from[0]) * dx + (p[1] - from[1]) * dy) / (dx * dx + dy * dy).max(1e-18)).clamp(0.0, 1.0);
                (p[0] - from[0] - dx * t).hypot(p[1] - from[1] - dy * t)
            })
            .fold(f64::MAX, f64::min)
    };
    // Which contour each wall lies along: the one it is nearest to, all
    // along its length.
    let mut groups: Vec<Vec<Path>> = (0..contours.len()).map(|_| Vec::new()).collect();
    let mut rest: Vec<Path> = Vec::new();
    for path in mine {
        if !matches!(path.kind, Kind::Wall | Kind::OuterWall) || path.points.is_empty() {
            rest.push(path);
            continue;
        }
        let step = (path.points.len() / 12).max(1);
        let samples: Vec<P> = path.points.iter().step_by(step).copied().collect();
        let (mut best, mut least) = (0, f64::MAX);
        for (c, ring) in contours.iter().enumerate() {
            // (Not worth measuring when even its box is further off.)
            let b = boxes[c];
            let off = samples.iter().map(|p| (b[0][0] - p[0]).max(p[0] - b[1][0]).max(0.0).hypot((b[0][1] - p[1]).max(p[1] - b[1][1]).max(0.0))).sum::<f64>() / samples.len() as f64;
            if off >= least && c > 0 {
                continue;
            }
            let mean = samples.iter().map(|p| to_ring(*p, ring)).sum::<f64>() / samples.len() as f64;
            if mean < least {
                (best, least) = (c, mean);
            }
        }
        groups[best].push(path);
    }
    // The holes from the far end towards where the outside begins.
    let middle = |c: usize| [(boxes[c][0][0] + boxes[c][1][0]) / 2.0, (boxes[c][0][1] + boxes[c][1][1]) / 2.0];
    let mut holes: Vec<usize> = (1..contours.len()).filter(|c| !groups[*c].is_empty()).collect();
    let mut at = last.unwrap_or_else(|| middle(0));
    let mut back: Vec<usize> = Vec::with_capacity(holes.len());
    while !holes.is_empty() {
        let near = (0..holes.len()).min_by(|&a, &b| dist(middle(holes[a]), at).total_cmp(&dist(middle(holes[b]), at))).unwrap_or(0);
        let c = holes.swap_remove(near);
        at = middle(c);
        back.push(c);
    }
    let mut out: Vec<Path> = Vec::new();
    for c in back.into_iter().rev().chain([0]) {
        out.append(&mut groups[c]);
    }
    out.append(&mut rest);
    out
}

/// The skirt: a line around the part at a distance, and more of them
/// outside it on the first layer for as long as it takes to get the
/// plastic flowing.
fn skirt(around: &Shapes, away: f64, s: &Settings, first_layer: bool) -> Vec<Path> {
    let h = s.first_layer;
    let sp = s.width - h * (1.0 - std::f64::consts::FRAC_PI_4);
    let per_mm = ((s.width - h) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / (std::f64::consts::PI * (s.filament / 2.0).powi(2));
    let round = |shapes: &Shapes| -> f64 {
        shapes.iter().filter_map(|shape| shape.first()).map(|c| (0..c.len()).map(|i| dist(c[i], c[(i + 1) % c.len()])).sum::<f64>()).sum()
    };
    let first = round(&grown(around, away));
    let loops = if first > 0.0 && first_layer { ((s.skirt_min / (first * per_mm)).ceil() as usize).clamp(1, 12) } else { 1 };
    let mut paths = Vec::new();
    for k in (0..loops).rev() {
        for shape in grown(around, away + k as f64 * sp) {
            if let Some(outside) = shape.first() {
                paths.push(Path { kind: Kind::Skirt, points: outside.clone(), closed: true, slow: Vec::new(), width: 0.0, lift: Vec::new(), more: Vec::new() });
            }
        }
    }
    paths
}

/// The lines down the middle of thin strips, each with whether it runs
/// round and how wide the strip is there.
///
/// The strips are shaved thinner step by step; what is gone after a step
/// was that thin, and what was left of it just before lies around its
/// middle.
fn middles(strips: &Shapes) -> Vec<(Vec<P>, bool, f64)> {
    let mut out = Vec::new();
    if area(strips) < 0.05 {
        return out;
    }
    const STEP: f64 = 0.04;
    let (mut sliver, mut shaved) = (strips.clone(), 0.0);
    for _ in 0..40 {
        let next = grown(&sliver, -STEP);
        // What does not come back when the rest is put back on.
        let gone = if next.is_empty() { sliver.clone() } else { without(&sliver, &grown(&next, STEP * 1.5)) };
        let width = shaved * 2.0 + STEP * 2.0;
        for piece in gone {
            let Some(ring) = piece.first() else {
                continue;
            };
            if piece.len() > 1 {
                // A ring: round along its outside (its inside is a hair away).
                let long: f64 = (0..ring.len()).map(|k| dist(ring[k], ring[(k + 1) % ring.len()])).sum();
                if long > 2.0 {
                    out.push((fewer(ring, 0.01), true, width));
                }
            } else if let Some(line) = middle_of(ring) {
                out.push((line, false, width));
            }
        }
        if next.is_empty() {
            break;
        }
        (sliver, shaved) = (next, shaved + STEP);
    }
    out
}

/// The line down the middle of one sliver: from the one end to the other
/// (the two points furthest apart), midway between its two sides.
fn middle_of(ring: &[P]) -> Option<Vec<P>> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    let far = |from: usize| (0..n).max_by(|&a, &b| dist(ring[from], ring[a]).total_cmp(&dist(ring[from], ring[b]))).unwrap_or(0);
    let a = far(far(0));
    let b = far(a);
    if dist(ring[a], ring[b]) < 0.8 {
        return None;
    }
    let side = |from: usize, to: usize| -> Vec<P> {
        let mut out = vec![ring[from]];
        let mut k = from;
        while k != to {
            k = (k + 1) % n;
            out.push(ring[k]);
        }
        out
    };
    let (one, mut other) = (side(a, b), side(b, a));
    other.reverse();
    // Along both sides in step, by distance travelled.
    let along = |side: &[P], part: f64| -> P {
        let total: f64 = side.windows(2).map(|s| dist(s[0], s[1])).sum();
        let mut left = total * part;
        for s in side.windows(2) {
            let d = dist(s[0], s[1]);
            if left <= d && d > 0.0 {
                return [s[0][0] + (s[1][0] - s[0][0]) * left / d, s[0][1] + (s[1][1] - s[0][1]) * left / d];
            }
            left -= d;
        }
        *side.last().unwrap()
    };
    let steps = ((dist(ring[a], ring[b]) / 0.5).ceil() as usize).max(2);
    let line: Vec<P> = (0..=steps)
        .map(|k| {
            let part = k as f64 / steps as f64;
            let (p, q) = (along(&one, part), along(&other, part));
            [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
        })
        .collect();
    Some(fewer_open(&line, 0.01))
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// An open line with the points left out that lie on the line between
/// their neighbours.
fn fewer_open(points: &[P], slack: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        if i == 0 || i + 1 == points.len() {
            out.push(*p);
            continue;
        }
        let (a, b) = (*out.last().unwrap(), points[i + 1]);
        let off = ((p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])).abs() / dist(a, b).max(1e-9);
        if off > slack {
            out.push(*p);
        }
    }
    out
}

/// Lines that cross each other at these angles, joined along the walls
/// from one to the next (of whichever angle).
fn crossed(shapes: &Shapes, room: f64, angles: &[f64]) -> Vec<Vec<P>> {
    let pieces = angles.iter().flat_map(|a| fill::apart(shapes, room, a.to_radians())).collect();
    fill::chained(shapes, fill::linked(shapes, pieces, room * 1.5), room * 1.5)
}

/// Laid as lines the best way across: how much of their length rests on
/// the layer below at both ends, and how long the longest of them is.
fn bridged(piece: &Shapes, below: &Shapes) -> (f64, f64) {
    let mut best = (0.0, 0.0);
    for k in 0..12 {
        let (mut held, mut all, mut longest) = (0.0, 0.0, 0.0f64);
        for run in fill::apart(piece, 1.5, (k as f64 * 15.0).to_radians()) {
            for l in run.chunks_exact(2) {
                let long = dist(l[0], l[1]);
                all += long;
                if fill::inside(below, l[0]) && fill::inside(below, l[1]) {
                    held += long;
                    longest = longest.max(long);
                }
            }
        }
        let part = if all > 0.0 { held / all } else { 0.0 };
        if part > best.0 {
            best = (part, longest);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_in_the_middle_of_a_straight_side_makes_no_bump_when_the_shape_is_grown() {
        // A round of 32 sides with one more point on a side, right on it
        // or a hair off: shrunk and grown, it stays round.
        for off in [-1e-5, -1e-6, -1e-7, 0.0, 1e-7, 1e-6, 1e-5] {
            for part in [0.1, 0.3, 0.5, 0.55, 0.9] {
                let mut ring: Vec<P> = (0..32).map(|k| (k as f64 * std::f64::consts::TAU / 32.0).sin_cos()).map(|(s, c)| [110.0 + 30.0 * c, 110.0 + 30.0 * s]).collect();
                let (a, b) = (ring[5], ring[6]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let long = dx.hypot(dy);
                ring.insert(6, [a[0] + dx * part + dy / long * off, a[1] + dy * part - dx / long * off]);
                let shapes: Shapes = vec![vec![ring]];
                let far = |s: &Shapes| s.iter().flatten().flatten().map(|p| (p[0] - 110.0).hypot(p[1] - 110.0)).fold(0.0, f64::max);
                let smaller = grown(&shapes, -0.418);
                assert!(far(&smaller) < 29.59, "a bump out to {} with the point {off} off at {part}", far(&smaller));
                let wall = grown_sharp(&smaller, 0.198);
                assert!(far(&wall) < 29.79, "a bump out to {} with the point {off} off at {part}", far(&wall));
            }
        }
    }
}

/// All the lines across a thin part of the print share its width
/// evenly. Given the strip that is left over between the walls (its
/// spine and how wide it is) with `walls` walls on each side of it: how
/// many lines the strip itself gets (none, one, or two side by side) and
/// how wide every line across is there. The walls beside it are moved
/// and given that width where they run along it. `None`, and nothing
/// changed, when walls do not run along both sides for most of its
/// length, or no even width comes near the usual one.
fn shared(paths: &mut [Path], spine: &[P], closed: bool, strip: f64, w: f64, sp: f64, walls: usize) -> Option<(usize, f64)> {
    let (m, r) = (walls as f64, (sp / w).clamp(0.5, 1.0));
    // From edge to edge, and how wide each of `n` lines is then.
    let across = if walls == 0 { strip } else { strip + w + (2.0 * m - 1.0) * sp };
    let each = |n: usize| across / (1.0 + (n as f64 - 1.0) * r);
    let lines = (0..3usize).filter(|c| 2 * walls + c >= 1).min_by(|a, b| (each(2 * walls + a) / w).ln().abs().total_cmp(&(each(2 * walls + b) / w).ln().abs()))?;
    let wide = each(2 * walls + lines);
    if !(w * 0.6..=w * 1.7).contains(&wide) {
        return None;
    }
    if walls == 0 {
        return Some((lines, wide));
    }
    let reach = strip / 2.0 + sp / 2.0 + (m - 1.0) * sp + 0.2;
    let found = beside(paths, spine, closed, reach, 1.5 * m)?;
    // Each wall's new place: so far from the spine, by which wall it is
    // counted from the strip outward.
    let mut line: Vec<P> = spine.to_vec();
    if closed {
        line.push(line[0]);
    }
    // (The nearest point of the spine, how far, and on which side.)
    let nearest = |p: P| -> (P, f64, bool) {
        line.windows(2)
            .map(|l| {
                let (dx, dy) = (l[1][0] - l[0][0], l[1][1] - l[0][1]);
                let t = (((p[0] - l[0][0]) * dx + (p[1] - l[0][1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                let q = [l[0][0] + t * dx, l[0][1] + t * dy];
                (q, dist(p, q), dx * (p[1] - q[1]) - dy * (p[0] - q[0]) > 0.0)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((p, 0.0, false))
    };
    // (Per point with how wide the part is right there, read from where
    // the walls lie now on both sides: a part that narrows evenly keeps
    // smooth walls, and a spine a little off the middle does not matter.)
    let n = (2 * walls + lines) as f64;
    let mut seen = std::collections::HashSet::new();
    let mut spots: Vec<(usize, usize, P, P, f64, bool, f64)> = Vec::new();
    for (index, k, _) in &found {
        let count = paths[*index].points.len();
        for at in [*k, (*k + 1) % count] {
            if seen.insert((*index, at)) {
                let p = paths[*index].points[at];
                let (q, far, side) = nearest(p);
                let which = (((far - strip / 2.0 - sp / 2.0) / sp).round() + 1.0).clamp(1.0, m);
                spots.push((*index, at, p, q, far, side, which));
            }
        }
    }
    let mut moved: std::collections::HashMap<(usize, usize), f64> = std::collections::HashMap::new();
    for &(index, at, p, q, far, side, which) in &spots {
        // The same wall across the strip, nearest to straight across.
        let across_at = [2.0 * q[0] - p[0], 2.0 * q[1] - p[1]];
        let other = spots
            .iter()
            .filter(|o| o.5 != side && o.6 == which)
            .map(|o| (dist(o.2, across_at), o.4))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|o| o.0 < 1.5)
            .map_or(far, |o| o.1);
        let (half, off) = ((far + other) / 2.0, (far - other) / 2.0);
        let here = (2.0 * (half - sp / 2.0 - (which - 1.0) * sp)).clamp(strip * 0.5, strip * 1.6 + 0.05) + w + (2.0 * m - 1.0) * sp;
        let wide = here / (1.0 + (n - 1.0) * r);
        let to = here / 2.0 - wide / 2.0 - (m - which) * wide * r + off;
        if far > 0.05 && (to - far).abs() < w * 0.6 && to > 0.05 {
            paths[index].points[at] = [q[0] + (p[0] - q[0]) * to / far, q[1] + (p[1] - q[1]) * to / far];
        }
        moved.insert((index, at), wide);
    }
    for (index, k, _) in found {
        let count = paths[index].points.len();
        let wide = (moved[&(index, k)] + moved[&(index, (k + 1) % count)]) / 2.0;
        paths[index].more[k] = wide - w;
    }
    Some((lines, wide))
}

/// The pieces of walls that run along a spine, within `reach` of it:
/// which path, which piece of it, how long. The walls that pass by are
/// cut into short pieces for it first. `None` when together they are
/// not `times` as long as the spine.
fn beside(paths: &mut [Path], spine: &[P], closed: bool, reach: f64, times: f64) -> Option<Vec<(usize, usize, f64)>> {
    let mut spine: Vec<P> = spine.to_vec();
    if closed {
        spine.push(spine[0]);
    }
    let long: f64 = spine.windows(2).map(|l| dist(l[0], l[1])).sum();
    if long < 0.2 {
        return None;
    }
    let to_spine = |p: P| -> f64 {
        spine
            .windows(2)
            .map(|l| {
                let (dx, dy) = (l[1][0] - l[0][0], l[1][1] - l[0][1]);
                let t = (((p[0] - l[0][0]) * dx + (p[1] - l[0][1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                (p[0] - l[0][0] - t * dx).hypot(p[1] - l[0][1] - t * dy)
            })
            .fold(f64::MAX, f64::min)
    };
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &spine {
        for a in 0..2 {
            (lo[a], hi[a]) = (lo[a].min(p[a] - reach - 1.0), hi[a].max(p[a] + reach + 1.0));
        }
    }
    let near_box = |p: P| p[0] >= lo[0] && p[0] <= hi[0] && p[1] >= lo[1] && p[1] <= hi[1];
    // First cut the walls that pass by into short pieces, then mark
    // those of the pieces that run along the strip.
    let mut found: Vec<(usize, usize, f64)> = Vec::new();
    for (index, path) in paths.iter_mut().enumerate() {
        if !matches!(path.kind, Kind::Wall | Kind::OuterWall) || path.points.len() < 2 || !path.lift.is_empty() || !path.points.iter().any(|p| near_box(*p)) {
            continue;
        }
        let count = path.points.len();
        let ends = if path.closed { count } else { count - 1 };
        let (mut points, mut slow, mut more) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..ends {
            let (a, b) = (path.points[k], path.points[(k + 1) % count]);
            let steps = if near_box(a) || near_box(b) { (dist(a, b) / 1.0).ceil().max(1.0) as usize } else { 1 };
            for c in 0..steps {
                points.push([a[0] + (b[0] - a[0]) * c as f64 / steps as f64, a[1] + (b[1] - a[1]) * c as f64 / steps as f64]);
                slow.push(path.slow.get(k).copied().unwrap_or(0));
                more.push(path.more.get(k).copied().unwrap_or(0.0));
            }
        }
        if !path.closed {
            points.push(path.points[count - 1]);
        }
        let pieces = if path.closed { points.len() } else { points.len() - 1 };
        for k in 0..pieces {
            let (a, b) = (points[k], points[(k + 1) % points.len()]);
            if to_spine([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]) < reach {
                found.push((index, k, dist(a, b)));
            }
        }
        path.points = points;
        path.slow = if slow.iter().all(|k| *k == 0) { Vec::new() } else { slow };
        path.more = more;
    }
    if found.iter().map(|f| f.2).sum::<f64>() < long * times {
        return None;
    }
    Some(found)
}

/// Two lines beside the spine of a strip, `aside` mm to each side of it:
/// for an open spine one line that goes up the one side and comes back
/// down the other, for one that runs round two rings.
fn side_by_side(spine: &[P], closed: bool, aside: f64) -> Vec<(Vec<P>, bool)> {
    let count = spine.len();
    let (mut left, mut right) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for k in 0..count {
        let (before, after) = if closed {
            (spine[(k + count - 1) % count], spine[(k + 1) % count])
        } else {
            (spine[k.saturating_sub(1)], spine[(k + 1).min(count - 1)])
        };
        let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
        let long = dx.hypot(dy).max(1e-9);
        let side = [-dy / long * aside, dx / long * aside];
        left.push([spine[k][0] + side[0], spine[k][1] + side[1]]);
        right.push([spine[k][0] - side[0], spine[k][1] - side[1]]);
    }
    if closed {
        vec![(left, true), (right, true)]
    } else {
        right.reverse();
        left.extend(right);
        vec![(left, false)]
    }
}

/// One wall line of an island: which wall it is counted from the outside,
/// its points, and of each line from point to point (after the last: back
/// to the first, when closed) how wide it is in mm.
pub(crate) struct RealWall {
    k: usize,
    points: Vec<P>,
    closed: bool,
    wide: Vec<f64>,
}

/// The walls of an island where all lines across a narrow part share its
/// width (the wall generator of `crate::arachne`), and what they leave
/// free inside. `own` is the width of the wall that shows and `w` that of
/// the others; `ends` says the layer is the first or the last. Nothing
/// when they cannot be made for this outline.
fn real_walls(island: &Shapes, h: f64, own: f64, w: f64, s: &Settings, ends: bool) -> Option<(Vec<RealWall>, Shapes)> {
    let (walls, precise) = (s.walls, s.precise_wall && !s.outer_first);
    use crate::arachne::walls::{Params, WallToolPaths};
    use crate::arachne::{scaled, unscaled, Pt};
    let round = h * (1.0 - std::f64::consts::FRAC_PI_4);
    // (Lines take up less room than they are wide: the outline goes in
    // by what the wall that shows is wider than its room.)
    let (room_own, room) = (own - round, w - round);
    let inset = if precise { round } else { round / 2.0 };
    let slack = 0.0115;
    let outline = grown(&grown(&grown(island, -(inset + slack)), 2.0 * slack), -slack);
    let turn = |ring: &[P]| -> f64 { (0..ring.len()).map(|a| ring[a][0] * ring[(a + 1) % ring.len()][1] - ring[(a + 1) % ring.len()][0] * ring[a][1]).sum() };
    // (Outsides against the clock and holes with it.)
    let mut rings: Vec<Vec<Pt>> = Vec::new();
    for shape in &outline {
        for (c, contour) in shape.iter().enumerate().filter(|(_, contour)| contour.len() >= 3) {
            let mut ring: Vec<Pt> = contour.iter().map(|p| [scaled(p[0]), scaled(p[1])]).collect();
            ring.dedup();
            if (turn(contour) > 0.0) != (c == 0) {
                ring.reverse();
            }
            rings.push(ring);
        }
    }
    let usual = Params::for_nozzle(s.nozzle_hole);
    let or = |asked: f64, usual: f64| if asked > 0.0 { asked } else { usual };
    let params = Params {
        min_bead_width: or(s.wall_thinnest, usual.min_bead_width).min(w),
        min_feature_size: or(s.wall_least_part, usual.min_feature_size).min(w),
        wall_transition_length: or(s.wall_change_length, usual.wall_transition_length).clamp(0.02, 5.0),
        wall_transition_filter_deviation: or(s.wall_change_slack, usual.wall_transition_filter_deviation).min(w),
        wall_transition_angle: or(s.wall_change_angle, usual.wall_transition_angle).clamp(1.0, 59.0),
        wall_distribution_count: if s.wall_spread > 0 { s.wall_spread.min(20) as i32 } else { usual.wall_distribution_count },
        is_top_or_bottom_layer: ends,
        ..usual
    };
    let wall_0_inset = if precise { -scaled(round / 2.0) } else { 0 };
    let made = std::panic::catch_unwind(|| WallToolPaths::generate(&rings, scaled(room_own), scaled(room), walls, wall_0_inset, h, &params));
    if std::env::var("GCODE_CAD_WALLS_DEBUG").is_ok() {
        eprintln!("WALLS {}", match &made { Ok(Some(_)) => "ok", Ok(None) => "none", Err(_) => "panic" });
    }
    let made = made.ok()??;
    // (Far more line than the outline can hold: the skeleton went wrong
    // for this outline, and the plain walls are used.)
    let long: i64 = made.toolpaths.iter().flatten().map(|l| l.length()).sum();
    let round_about: i64 = rings.iter().map(|r| (0..r.len()).map(|a| crate::arachne::dist(r[a], r[(a + 1) % r.len()])).sum::<i64>()).sum();
    if long > round_about * (walls as i64 + 1) {
        if let Ok(dump) = std::env::var("GCODE_CAD_WALLS_DUMP") {
            let text: String = rings.iter().map(|r| r.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(",") + "\n").collect();
            let _ = std::fs::write(format!("{dump}/rings-{}-{}.txt", rings.len(), long), text);
        }
        return None;
    }
    // (The way round that the outlines here go.)
    let flip = island.first().and_then(|shape| shape.first()).is_some_and(|outside| turn(outside) < 0.0);
    let mut lines = Vec::new();
    for line in made.toolpaths.iter().flatten() {
        let mut at: Vec<(P, f64)> = line.junctions.iter().map(|j| ([unscaled(j.p[0]), unscaled(j.p[1])], unscaled(j.w) + round)).collect();
        let closed = line.is_closed && at.len() > 3;
        if closed && dist(at[0].0, at[at.len() - 1].0) < 0.02 {
            at.pop();
        }
        if at.len() < 2 {
            continue;
        }
        let (mut points, mut wide): (Vec<P>, Vec<f64>) = (Vec::new(), Vec::new());
        for a in 0..if closed { at.len() } else { at.len() - 1 } {
            let ((p, from), (q, to)) = (at[a], at[(a + 1) % at.len()]);
            // (A line that changes in width along it: in pieces, each as
            // wide as it is in its middle.)
            let pieces = ((from - to).abs() / 0.05).ceil().clamp(1.0, 50.0) as usize;
            for piece in 0..pieces {
                let t = piece as f64 / pieces as f64;
                points.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
                wide.push(from + (to - from) * (piece as f64 + 0.5) / pieces as f64);
            }
        }
        if !closed {
            points.push(at[at.len() - 1].0);
        } else if flip {
            points[1..].reverse();
            wide.reverse();
        }
        lines.push(RealWall { k: line.inset_idx, points, closed, wide });
    }
    let left: Vec<Vec<P>> = made.inner_contour.iter().filter(|ring| ring.len() >= 3).map(|ring| ring.iter().map(|p| [unscaled(p[0]), unscaled(p[1])]).collect()).collect();
    Some((lines, if left.is_empty() { Shapes::new() } else { left.simplify_shape(FillRule::EvenOdd) }))
}

#[cfg(test)]
mod hole_tests {
    use super::*;

    fn square(half: f64) -> Shapes {
        vec![vec![vec![[-half, -half], [half, -half], [half, half], [-half, half]]]]
    }

    fn disc(at: P, r: f64) -> Shapes {
        vec![vec![(0..48).map(|k| (k as f64 * std::f64::consts::TAU / 48.0).sin_cos()).map(|(sin, cos)| [at[0] + r * cos, at[1] + r * sin]).collect()]]
    }

    fn hole_area(layer: &Shapes) -> f64 {
        area(&square(20.0)) - area(layer)
    }

    #[test]
    fn a_small_round_hole_is_widened_and_a_big_one_or_a_square_one_is_not() {
        // A plate with a 2 mm hole, an 8 mm hole and a square opening.
        let plate = without(&without(&without(&square(20.0), &disc([-10.0, 0.0], 1.0)), &disc([8.0, 0.0], 4.0)), &vec![vec![vec![[-2.0, 10.0], [2.0, 10.0], [2.0, 14.0], [-2.0, 14.0]]]]);
        let mut layers = vec![plate.clone()];
        widen_small_holes(&mut layers, 0.1);
        let more = hole_area(&layers[0]) - hole_area(&plate);
        // Only the 2 mm hole grew, from radius 1.0 to 1.1.
        let wanted = std::f64::consts::PI * (1.1 * 1.1 - 1.0);
        assert!((more - wanted).abs() < 0.03, "{more} for {wanted}");
        // A 4 mm hole gets half of it, a 5 mm hole nothing.
        for (r, by) in [(2.0, 0.05), (2.5, 0.0)] {
            let plate = without(&square(20.0), &disc([0.0, 0.0], r));
            let mut layers = vec![plate.clone()];
            widen_small_holes(&mut layers, 0.1);
            let wanted = std::f64::consts::PI * ((r + by) * (r + by) - r * r);
            assert!((hole_area(&layers[0]) - hole_area(&plate) - wanted).abs() < 0.03, "{r}");
        }
    }

    #[test]
    fn a_hole_in_a_roof_over_nothing_is_closed_for_two_layers() {
        // A cap printed open side down: a ring of wall, then a roof with
        // a screw hole in the middle of it.
        let wall = without(&square(20.0), &square(18.0));
        let roof = without(&square(20.0), &disc([0.0, 0.0], 1.7));
        let mut layers = vec![wall.clone(), wall.clone(), roof.clone(), roof.clone(), roof.clone(), roof.clone()];
        assert_eq!(skin_roof_holes(&mut layers), 1);
        assert!(hole_area(&layers[2]) < 0.01 && hole_area(&layers[3]) < 0.01, "the first two layers of the roof are whole");
        assert!((hole_area(&layers[4]) - hole_area(&roof)).abs() < 0.01 && (hole_area(&layers[5]) - hole_area(&roof)).abs() < 0.01, "above the skin the hole is open");
        assert!((area(&layers[0]) - area(&wall)).abs() < 0.01 && (area(&layers[1]) - area(&wall)).abs() < 0.01, "the wall is as it was");
    }

    #[test]
    fn a_hole_through_solid_plastic_or_next_to_a_wall_stays_open() {
        // A plate lying on the bed with a hole all the way through.
        let plate = without(&square(20.0), &disc([0.0, 0.0], 1.7));
        let mut layers = vec![plate.clone(); 5];
        assert_eq!(skin_roof_holes(&mut layers), 0);
        assert!(layers.iter().all(|layer| (hole_area(layer) - hole_area(&plate)).abs() < 0.01));
        // A blind hole that begins on a solid floor.
        let mut layers = vec![square(20.0), square(20.0), plate.clone(), plate.clone()];
        assert_eq!(skin_roof_holes(&mut layers), 0);
        // A wide opening in a roof is meant to be an opening.
        let wall = without(&square(20.0), &square(18.0));
        let window = without(&square(20.0), &disc([0.0, 0.0], 9.0));
        let mut layers = vec![wall.clone(), wall, window.clone(), window];
        assert_eq!(skin_roof_holes(&mut layers), 0);
    }
}
