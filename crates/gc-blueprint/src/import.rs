//! A body brought in from an STL file. It takes the place of the plain
//! block the three drawings start from, so holes, bumps, pockets and the
//! finishes can be added to somebody else's part.

use crate::Mesh;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The imported body: where its file is, how large it was, and (once
/// read) its surface, moved so that its lowest corner is at the origin.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Body {
    pub path: String,
    pub size: [f32; 3],
    /// Laid flat: what was its height is now its depth.
    #[serde(default)]
    pub flat: bool,
    #[serde(skip)]
    pub mesh: Option<Arc<Mesh>>,
}

impl PartialEq for Body {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.size == other.size
            && self.flat == other.flat
            && match (&self.mesh, &other.mesh) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Body {
    /// Read an STL or a STEP file.
    pub fn open(path: &std::path::Path) -> Result<Body, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Could not read the file: {e}"))?;
        let mesh = if is_step(path) {
            read_step(&String::from_utf8_lossy(&bytes))
                .ok_or("No shape could be read from this STEP file")?
        } else {
            read_stl(&bytes).ok_or("This is not an STL file that can be read")?
        };
        Body::of(mesh, path.to_string_lossy().into_owned())
    }

    pub fn of(mut mesh: Mesh, path: String) -> Result<Body, String> {
        let (lo, hi) = mesh.bounds().ok_or("The STL file is empty")?;
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        if size.iter().any(|s| !s.is_finite() || *s < 0.01) {
            return Err("The part in the STL file has no thickness".into());
        }
        for v in &mut mesh.vertices {
            *v = [v[0] - lo[0], v[1] - lo[1], v[2] - lo[2]];
        }
        Ok(Body {
            path,
            size,
            flat: false,
            mesh: Some(Arc::new(mesh)),
        })
    }

    /// Lay it flat (or stand it up again): its height and depth change places.
    pub fn lay_flat(&mut self) {
        self.flat = !self.flat;
        self.size.swap(1, 2);
        if let Some(mesh) = &mut self.mesh {
            for v in &mut Arc::make_mut(mesh).vertices {
                v.swap(1, 2);
            }
        }
    }

    /// Read the file again when the surface is not there (after opening a
    /// saved part). False when the file is gone.
    pub fn load(&mut self) -> bool {
        if self.mesh.is_none() {
            if let Ok(mut body) = Body::open(std::path::Path::new(&self.path)) {
                if self.flat {
                    body.lay_flat();
                }
                self.mesh = body.mesh;
            }
        }
        self.mesh.is_some()
    }
}

/// The body's outline as seen in one of the drawings: short lines, in
/// 0..1 of the drawing, around everything the body covers.
pub fn silhouette(body: &Body, view: crate::View) -> Vec<[crate::Point; 2]> {
    let Some(mesh) = &body.mesh else {
        return Vec::new();
    };
    let (ax, ay) = match view {
        crate::View::Front => (0, 2),
        crate::View::Top => (0, 1),
        crate::View::Side => (1, 2),
    };
    const N: usize = 200;
    let mut covered = vec![false; N * N];
    let place = |v: [f32; 3]| {
        [
            v[ax] / body.size[ax].max(1e-6) * N as f32,
            v[ay] / body.size[ay].max(1e-6) * N as f32,
        ]
    };
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| place(mesh.vertices[i as usize]));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let cells = |lo: f32, hi: f32| (lo.floor().max(0.0) as usize)..=(hi.ceil().min(N as f32 - 1.0) as usize);
        for j in cells(a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1])) {
            for i in cells(a[0].min(b[0]).min(c[0]), a[0].max(b[0]).max(c[0])) {
                let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
                let u = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
                let v = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
                if u >= -0.02 && v >= -0.02 && u + v <= 1.02 {
                    covered[j * N + i] = true;
                }
            }
        }
    }
    let is = |i: isize, j: isize| {
        i >= 0 && j >= 0 && i < N as isize && j < N as isize && covered[j as usize * N + i as usize]
    };
    let step = 1.0 / N as f32;
    let mut lines = Vec::new();
    for j in 0..N as isize {
        for i in 0..N as isize {
            if !is(i, j) {
                continue;
            }
            let (x, y) = (i as f32 * step, j as f32 * step);
            if !is(i - 1, j) {
                lines.push([[x, y], [x, y + step]]);
            }
            if !is(i + 1, j) {
                lines.push([[x + step, y], [x + step, y + step]]);
            }
            if !is(i, j - 1) {
                lines.push([[x, y], [x + step, y]]);
            }
            if !is(i, j + 1) {
                lines.push([[x, y + step], [x + step, y + step]]);
            }
        }
    }
    lines
}

/// Whether the file is a body that can be brought in.
pub fn is_body(path: &std::path::Path) -> bool {
    is_step(path) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl"))
}

fn is_step(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("step") || e.eq_ignore_ascii_case("stp"))
}

/// Read the shapes of a STEP file as triangles. Sizes are taken as mm.
pub fn read_step(text: &str) -> Option<Mesh> {
    use truck_meshalgo::prelude::*;
    let text = text.to_owned();
    // The reader gives up loudly on files it does not understand.
    let read = std::panic::catch_unwind(move || {
        let exchange = ruststep::parser::parse(&text).ok()?;
        let mut mesh = Mesh::default();
        for data in &exchange.data {
            let table = truck_stepio::r#in::Table::from_data_section(data);
            for shell in table.shell.values() {
                let Ok(shell) = table.to_compressed_shell(shell) else {
                    continue;
                };
                let rough = shell.robust_triangulation(0.05).to_polygon();
                let fine = (rough.bounding_box().diameter() * 0.0015).clamp(0.005, 0.5);
                let poly = shell.robust_triangulation(fine).to_polygon();
                let points = poly.positions();
                for t in poly.faces().triangle_iter() {
                    let from = mesh.vertices.len() as u32;
                    for v in t {
                        let p = points[v.pos];
                        mesh.vertices.push([p.x as f32, p.y as f32, p.z as f32]);
                    }
                    mesh.triangles.push([from, from + 1, from + 2]);
                }
            }
        }
        Some(mesh)
    });
    let mesh = read.ok().flatten()?;
    (mesh.triangles.len() >= 4 && mesh.vertices.iter().flatten().all(|c| c.is_finite())).then_some(mesh)
}

/// Read a binary or text STL.
pub fn read_stl(bytes: &[u8]) -> Option<Mesh> {
    let mut corners: Vec<[f32; 3]> = Vec::new();
    let count = bytes.get(80..84).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if count.is_some_and(|n| bytes.len() == 84 + n * 50 && n > 0) {
        for t in bytes[84..].chunks_exact(50) {
            for c in 0..3 {
                let at = 12 + c * 12;
                let f = |o: usize| f32::from_le_bytes([t[at + o], t[at + o + 1], t[at + o + 2], t[at + o + 3]]);
                corners.push([f(0), f(4), f(8)]);
            }
        }
    } else {
        let text = std::str::from_utf8(bytes).ok()?;
        for line in text.lines() {
            let mut words = line.split_whitespace();
            if words.next() == Some("vertex") {
                let mut p = [0.0f32; 3];
                for c in &mut p {
                    *c = words.next()?.parse().ok()?;
                }
                corners.push(p);
            }
        }
    }
    if corners.len() < 12 || corners.len() % 3 != 0 || corners.iter().flatten().any(|c| !c.is_finite()) {
        return None;
    }
    let mut mesh = Mesh::default();
    for (i, p) in corners.iter().enumerate() {
        mesh.vertices.push(*p);
        if i % 3 == 2 {
            let i = i as u32;
            mesh.triangles.push([i - 2, i - 1, i]);
        }
    }
    Some(mesh)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The square of the distance from `p` to the triangle `a b c`.
fn to_triangle(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let far = |q: [f32; 3]| dot(sub(p, q), sub(p, q));
    let on = |from: [f32; 3], way: [f32; 3], t: f32| [from[0] + way[0] * t, from[1] + way[1] * t, from[2] + way[2] * t];
    if d1 <= 0.0 && d2 <= 0.0 {
        return far(a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return far(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return far(on(a, ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return far(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return far(on(a, ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return far(on(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let all = va + vb + vc;
    if all.abs() < 1e-20 {
        return far(a);
    }
    let q = on(on(a, ab, vb / all), ac, vc / all);
    far(q)
}

/// The body as distances on a grid (below zero inside): exact close to
/// its surface, and counted on from there further away. The body is
/// stretched to `size`.
pub(crate) fn field(
    body: &Body,
    mesh: &Mesh,
    size: [f32; 3],
    origin: [f32; 3],
    [nx, ny, nz]: [usize; 3],
    cell: f32,
) -> Vec<f32> {
    let scale = [0, 1, 2].map(|a| size[a] / body.size[a].max(1e-6));
    let point = |i: u32| {
        let v = mesh.vertices[i as usize];
        [v[0] * scale[0], v[1] * scale[1], v[2] * scale[2]]
    };
    let far = f32::MAX;
    let mut dist = vec![far; nx * ny * nz];
    // Where each upright line of the grid goes through the surface.
    let mut cuts: Vec<Vec<f32>> = vec![Vec::new(); nx * ny];
    let band = 2.0 * cell;
    let index = |v: f32, o: f32, n: usize, round_up: bool| -> usize {
        let g = (v - o) / cell;
        (if round_up { g.ceil() } else { g.floor() }).clamp(0.0, (n - 1) as f32) as usize
    };
    // A hair off the grid, so no line runs exactly along an edge.
    let nudge = [cell * 1.37e-3, cell * 2.11e-3];
    for t in &mesh.triangles {
        let (a, b, c) = (point(t[0]), point(t[1]), point(t[2]));
        let lo = [0, 1, 2].map(|k| a[k].min(b[k]).min(c[k]));
        let hi = [0, 1, 2].map(|k| a[k].max(b[k]).max(c[k]));
        let o = origin;
        for k in index(lo[2] - band, o[2], nz, false)..=index(hi[2] + band, o[2], nz, true) {
            for j in index(lo[1] - band, o[1], ny, false)..=index(hi[1] + band, o[1], ny, true) {
                for i in index(lo[0] - band, o[0], nx, false)..=index(hi[0] + band, o[0], nx, true) {
                    let p = [o[0] + i as f32 * cell, o[1] + j as f32 * cell, o[2] + k as f32 * cell];
                    let d = to_triangle(p, a, b, c);
                    let at = (k * ny + j) * nx + i;
                    if d < dist[at] {
                        dist[at] = d;
                    }
                }
            }
        }
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-12 {
            continue;
        }
        for j in index(lo[1], o[1], ny, false)..=index(hi[1], o[1], ny, true) {
            for i in index(lo[0], o[0], nx, false)..=index(hi[0], o[0], nx, true) {
                let (x, y) = (o[0] + i as f32 * cell + nudge[0], o[1] + j as f32 * cell + nudge[1]);
                let u = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
                let v = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                    cuts[j * nx + i].push(a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]));
                }
            }
        }
    }
    for d in dist.iter_mut() {
        if *d < far {
            *d = d.sqrt();
        }
    }
    // Further from the surface: counted on from neighbour to neighbour,
    // once forwards and once backwards through the grid.
    let steps: Vec<(isize, isize, isize, f32)> = (-1..=1)
        .flat_map(|dk| (-1..=1).flat_map(move |dj| (-1..=1).map(move |di| (di, dj, dk))))
        .filter(|&(di, dj, dk)| (dk, dj, di) < (0, 0, 0))
        .map(|(di, dj, dk)| (di, dj, dk, ((di * di + dj * dj + dk * dk) as f32).sqrt() * cell))
        .collect();
    for backwards in [false, true] {
        for step in 0..nx * ny * nz {
            let at = if backwards { nx * ny * nz - 1 - step } else { step };
            let (i, j, k) = ((at % nx) as isize, (at / nx % ny) as isize, (at / (nx * ny)) as isize);
            let mut best = dist[at];
            for &(di, dj, dk, long) in &steps {
                let (di, dj, dk) = if backwards { (-di, -dj, -dk) } else { (di, dj, dk) };
                let (ni, nj, nk) = (i + di, j + dj, k + dk);
                if ni < 0 || nj < 0 || nk < 0 || ni >= nx as isize || nj >= ny as isize || nk >= nz as isize {
                    continue;
                }
                let from = dist[(nk as usize * ny + nj as usize) * nx + ni as usize];
                if from < far && from + long < best {
                    best = from + long;
                }
            }
            dist[at] = best;
        }
    }
    // Inside is where an odd number of surfaces lie below.
    for (column, zs) in cuts.iter_mut().enumerate() {
        zs.sort_by(f32::total_cmp);
        let mut below = 0;
        for k in 0..nz {
            let z = origin[2] + k as f32 * cell;
            while below < zs.len() && zs[below] < z {
                below += 1;
            }
            if below % 2 == 1 {
                let at = k * nx * ny + column;
                dist[at] = -dist[at];
            }
        }
    }
    dist
}
