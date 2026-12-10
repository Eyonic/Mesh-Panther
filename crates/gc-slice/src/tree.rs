//! Tree supports: under what hangs a thin plate, and under the plate
//! trunks that lean together as they go down, grow thicker, and keep off
//! the part. Far less plastic than a block under everything, and it
//! touches the part in far fewer places.

use crate::layers::{either, grown, without};
use crate::{fill, Settings, Shapes, P};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

/// How many layers the plate under an overhang is thick.
const PLATE: usize = 6;
/// How far apart the trunks begin, in mm.
const APART: f64 = 6.0;
/// How thick a trunk begins and how thick it gets (its radius, in mm).
const THIN: f64 = 1.2;
const THICK: f64 = 4.0;

struct Trunk {
    at: P,
    thick: f64,
}

fn away(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The nearest place on the edge of a shape.
fn nearest_edge(shapes: &Shapes, p: P) -> Option<P> {
    let mut best: Option<(f64, P)> = None;
    for c in shapes.iter().flatten() {
        for k in 0..c.len() {
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            let q = [a[0] + t * dx, a[1] + t * dy];
            if best.is_none_or(|(far, _)| away(p, q) < far) {
                best = Some((away(p, q), q));
            }
        }
    }
    best.map(|b| b.1)
}

/// Where trunks begin under a plate: places all over it, about `APART`
/// from each other.
fn tips(plate: &Shapes, apart: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    let add = |p: P, out: &mut Vec<P>| {
        if out.iter().all(|q| away(p, *q) > apart * 0.8) {
            out.push(p);
        }
    };
    for angle in [0.0, std::f64::consts::FRAC_PI_2] {
        for run in fill::apart(plate, apart, angle) {
            for line in run.chunks_exact(2) {
                let long = away(line[0], line[1]);
                let steps = (long / apart).ceil().max(1.0) as usize;
                for k in 0..=steps {
                    // (A little in from the ends, so the trunk stands
                    // under the plate, not beside it.)
                    let t = if long < 1.0 { 0.5 } else { (0.5 / long) + (1.0 - 1.0 / long) * k as f64 / steps as f64 };
                    add([line[0][0] + (line[1][0] - line[0][0]) * t, line[0][1] + (line[1][1] - line[0][1]) * t], &mut out);
                }
            }
        }
    }
    // (A plate so small that no line of the grid crosses it.)
    for shape in plate {
        if let Some(outside) = shape.first().filter(|c| !c.is_empty()) {
            let middle = [outside.iter().map(|p| p[0]).sum::<f64>() / outside.len() as f64, outside.iter().map(|p| p[1]).sum::<f64>() / outside.len() as f64];
            if out.iter().all(|q| !fill::inside(&vec![shape.clone()], *q)) && fill::inside(&vec![shape.clone()], middle) {
                add(middle, &mut out);
            }
        }
    }
    out
}

/// From what hangs at each layer (`hang_at[i]`: what layer `i` must hold
/// up, with a layer of air above it) to the supports of each layer, and
/// of those the trunks, which get a wall around them.
pub fn grow(hang_at: &[Shapes], outlines: &[Shapes], heights: &[(f64, f64)], s: &Settings) -> (Vec<Shapes>, Vec<Shapes>) {
    let n = outlines.len();
    let gap = s.support_gap + s.width / 2.0;
    // (How the trees are made: as asked, or the usual.)
    let or = |asked: f64, usual: f64, least: f64, most: f64| if asked > 0.0 { asked.clamp(least, most) } else { usual };
    let apart = or(s.tree_apart, APART, 2.0, 20.0);
    let thin = or(s.tree_tip / 2.0, THIN, 0.4, 5.0);
    let thick = or(s.tree_thick / 2.0, THICK, 1.0, 15.0).max(thin);
    let slope = or(s.tree_angle, 40.0, 5.0, 60.0).to_radians().tan();
    let clear = |i: usize, shape: &Shapes| -> Shapes {
        let free = without(shape, &grown(&outlines[i], gap));
        match outlines.get(i + 1) {
            Some(above) => without(&free, &grown(above, s.support_gap * 0.5)),
            None => free,
        }
    };
    let (mut supports, mut stems) = (vec![Shapes::new(); n], vec![Shapes::new(); n]);
    // The plates of the last few layers, the newest first.
    let mut plates: Vec<Shapes> = Vec::new();
    let mut trunks: Vec<Trunk> = Vec::new();
    for i in (0..n).rev() {
        let h = heights[i].1;
        // A plate goes down a layer; the one that is thick enough now is
        // held up by trunks from here on.
        let done = if plates.len() >= PLATE { plates.pop() } else { None };
        for plate in &mut plates {
            *plate = clear(i, plate);
        }
        plates.insert(0, clear(i, &hang_at[i]));
        // Where a trunk may not stand: in the part, or within a line of it.
        let keep_out = grown(&outlines[i], gap + thin * 0.5);
        // Each trunk leans towards its nearest neighbour, as far as a
        // slope of 40 degrees lets it, and gets a little thicker.
        let lean = h * slope;
        let places: Vec<P> = trunks.iter().map(|t| t.at).collect();
        for (k, trunk) in trunks.iter_mut().enumerate() {
            let near = places.iter().enumerate().filter(|(m, _)| *m != k).map(|(_, p)| (*p, away(*p, trunk.at))).filter(|(_, far)| *far < apart * 2.5).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((to, far)) = near.filter(|(_, far)| *far > 1e-6) {
                let step = lean.min(far / 2.0);
                let moved = [trunk.at[0] + (to[0] - trunk.at[0]) * step / far, trunk.at[1] + (to[1] - trunk.at[1]) * step / far];
                if !fill::inside(&keep_out, moved) {
                    trunk.at = moved;
                }
            }
            trunk.thick = (trunk.thick + h * 0.1).min(thick);
        }
        // One that meets the part steps aside if a small step does it;
        // otherwise it ends there, standing on the part.
        trunks.retain_mut(|trunk| {
            if !fill::inside(&keep_out, trunk.at) {
                return true;
            }
            match nearest_edge(&keep_out, trunk.at) {
                Some(edge) if away(edge, trunk.at) <= lean * 4.0 => {
                    let far = away(edge, trunk.at).max(1e-9);
                    trunk.at = [edge[0] + (edge[0] - trunk.at[0]) * 0.02 / far, edge[1] + (edge[1] - trunk.at[1]) * 0.02 / far];
                    true
                }
                _ => false,
            }
        });
        // New trunks under the plate that is done.
        if let Some(done) = done {
            for tip in tips(&clear(i, &done), apart) {
                if !fill::inside(&keep_out, tip) && trunks.iter().all(|t| away(t.at, tip) > t.thick.max(apart * 0.4)) {
                    trunks.push(Trunk { at: tip, thick: thin });
                }
            }
        }
        // Two that have met go on as one, as thick as both together.
        let mut k = 0;
        while k < trunks.len() {
            let mut m = k + 1;
            while m < trunks.len() {
                if away(trunks[k].at, trunks[m].at) < 0.5 {
                    let other = trunks.remove(m);
                    trunks[k].at = [(trunks[k].at[0] + other.at[0]) / 2.0, (trunks[k].at[1] + other.at[1]) / 2.0];
                    trunks[k].thick = trunks[k].thick.hypot(other.thick).min(thick);
                } else {
                    m += 1;
                }
            }
            k += 1;
        }
        let rounds: Vec<Vec<P>> = trunks
            .iter()
            .map(|t| (0..16).map(|c| (c as f64 * std::f64::consts::TAU / 16.0).sin_cos()).map(|(sin, cos)| [t.at[0] + t.thick * cos, t.at[1] + t.thick * sin]).collect())
            .collect();
        stems[i] = clear(i, &rounds.simplify_shape(FillRule::Positive));
        let mut all = stems[i].clone();
        for plate in &plates {
            all = either(&all, plate);
        }
        supports[i] = all;
    }
    (supports, stems)
}
