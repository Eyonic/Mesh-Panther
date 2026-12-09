//! Another part shown with this one, to see how they go together: where
//! it sits, and how much of it runs into this part.

use crate::{import, Mesh, Other};

type Triangle = [[f32; 3]; 3];

/// The solid of another part's file: a G-code file with a drawing inside,
/// or an STL or STEP file.
pub fn load(path: &std::path::Path) -> Result<Mesh, String> {
    if import::is_body(path) {
        let body = import::Body::open(path)?;
        return body.mesh.map(|m| (*m).clone()).ok_or_else(|| "The file holds no solid".to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read the file: {e}"))?;
    let bp = crate::extract(&bytes).ok_or("There is no drawing of a part in this file. Save that part as STL and add the STL file instead")?;
    Ok(crate::build(&bp, crate::auto_cell(&bp) * 1.5))
}

/// The other part where it is put: turned over and turned round as
/// asked, with the lowest, leftmost, nearest corner of the room it takes
/// at `at` (measured from this part's own such corner of its block).
pub fn placed(mesh: &Mesh, other: &Other) -> Vec<Triangle> {
    let (sin, cos) = other.turn.to_radians().sin_cos();
    let (sa, ca) = other.tip[0].to_radians().sin_cos();
    let (sb, cb) = other.tip[1].to_radians().sin_cos();
    let turn = |p: [f32; 3]| {
        let p = if other.over { [p[0], -p[1], -p[2]] } else { p };
        let p = [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]];
        // Tipped to the front (its top goes forward), then to the right.
        let p = [p[0], p[1] * ca - p[2] * sa, p[1] * sa + p[2] * ca];
        [p[0] * cb + p[2] * sb, p[1], -p[0] * sb + p[2] * cb]
    };
    let mut triangles: Vec<Triangle> = (0..mesh.triangles.len()).map(|t| mesh.corners(t).map(turn)).collect();
    let mut low = [f32::MAX; 3];
    for p in triangles.iter().flatten() {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
        }
    }
    for p in triangles.iter_mut().flatten() {
        for k in 0..3 {
            p[k] += other.at[k] - low[k];
        }
    }
    carry(&mut triangles, other);
    triangles
}

/// Take triangles along a part's slide and round its hinge, as far as
/// that part is shown.
fn carry(triangles: &mut [Triangle], other: &Other) {
    if other.pose == 0.0 || !other.moves() {
        return;
    }
    let (sin, cos) = (other.swing * other.pose).to_radians().sin_cos();
    // (The two directions the hinge turns into each other; opening
    // lifts the front of a lid hinged at the back.)
    let (u, v) = match other.hinge {
        1 => (2, 1),
        2 => (2, 0),
        _ => (0, 1),
    };
    for p in triangles.iter_mut().flatten() {
        if other.hinge != 0 {
            let (a, b) = (p[u] - other.pivot[u], p[v] - other.pivot[v]);
            p[u] = other.pivot[u] + a * cos - b * sin;
            p[v] = other.pivot[v] + a * sin + b * cos;
        }
        for k in 0..3 {
            p[k] += other.slide[k] * other.pose;
        }
    }
}

/// One of the parts shown where it is, carried along by the part it
/// rides on (and the one that rides on, and so on).
pub fn placed_among(mesh: &Mesh, index: usize, all: &[Other]) -> Vec<Triangle> {
    let mut triangles = placed(mesh, &all[index]);
    let mut at = index;
    for _ in 0..all.len() {
        let on = all[at].rides as usize;
        if on == 0 || on > all.len() || on - 1 == at {
            break;
        }
        at = on - 1;
        carry(&mut triangles, &all[at]);
    }
    triangles
}

fn bounds(triangles: &[Triangle]) -> ([f32; 3], [f32; 3]) {
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in triangles.iter().flatten() {
        for k in 0..3 {
            (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
        }
    }
    (low, high)
}

/// Along the whole of its slide and swing: the first place (0..1) where
/// the other part runs into `own`, and by how much there (mm³); None when
/// it goes clear all the way.
pub fn travel(own: &[Triangle], mesh: &Mesh, other: &Other) -> Option<(f32, f32)> {
    (0..=16).find_map(|step| {
        let pose = step as f32 / 16.0;
        let shared = overlap(own, &placed(mesh, &Other { pose, ..other.clone() }));
        (shared > 1.0).then_some((pose, shared))
    })
}

/// How much of two closed solids is in the same place, in mm³. Measured
/// along upright lines on a fine grid, so it is right to a few percent.
pub fn overlap(a: &[Triangle], b: &[Triangle]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let ((alo, ahi), (blo, bhi)) = (bounds(a), bounds(b));
    let low = [0, 1, 2].map(|k| alo[k].max(blo[k]));
    let high = [0, 1, 2].map(|k| ahi[k].min(bhi[k]));
    if (0..3).any(|k| high[k] <= low[k]) {
        return 0.0;
    }
    let cell = ((high[0] - low[0]).max(high[1] - low[1]) / 220.0).max(0.02);
    // (A little off the round numbers parts are made of, so no line runs
    // exactly along an edge.)
    let from = [low[0] - cell * 0.4137, low[1] - cell * 0.2713];
    let (nx, ny) = (((high[0] - from[0]) / cell).ceil() as usize + 1, ((high[1] - from[1]) / cell).ceil() as usize + 1);
    let crossings = |triangles: &[Triangle]| -> Vec<Vec<f32>> {
        let mut columns = vec![Vec::new(); nx * ny];
        for t in triangles {
            let p = t.map(|c| [(c[0] - from[0]) / cell, (c[1] - from[1]) / cell]);
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            if area.abs() < 1e-9 {
                continue;
            }
            let lo = [0, 1].map(|k| (p.iter().map(|q| q[k]).fold(f32::MAX, f32::min) - 0.5).ceil().max(0.0) as usize);
            let hi = [0, 1].map(|k| (p.iter().map(|q| q[k]).fold(f32::MIN, f32::max) - 0.5).floor());
            if hi[0] < 0.0 || hi[1] < 0.0 {
                continue;
            }
            for y in lo[1]..=(hi[1] as usize).min(ny - 1) {
                for x in lo[0]..=(hi[0] as usize).min(nx - 1) {
                    let c = [x as f32 + 0.5, y as f32 + 0.5];
                    let part = |i: usize, j: usize| {
                        ((p[i][0] - c[0]) * (p[j][1] - c[1]) - (p[j][0] - c[0]) * (p[i][1] - c[1])) / area
                    };
                    let w = [part(1, 2), part(2, 0), part(0, 1)];
                    if w.iter().all(|v| *v >= 0.0) {
                        columns[y * nx + x].push(w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2]);
                    }
                }
            }
        }
        for column in &mut columns {
            column.sort_by(f32::total_cmp);
        }
        columns
    };
    let (ca, cb) = (crossings(a), crossings(b));
    let mut shared = 0.0f64;
    for (one, two) in ca.iter().zip(&cb) {
        if one.len() % 2 != 0 || two.len() % 2 != 0 {
            continue;
        }
        for inside in one.chunks_exact(2) {
            for also in two.chunks_exact(2) {
                shared += (inside[1].min(also[1]) - inside[0].max(also[0])).max(0.0) as f64;
            }
        }
    }
    (shared * (cell * cell) as f64) as f32
}
