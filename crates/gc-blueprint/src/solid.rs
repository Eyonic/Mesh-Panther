//! Drawings to solid. Each drawing becomes a distance field on a grid, the
//! three are combined, and the surface is taken from where the combined
//! field changes sign (surface nets: one corner per grid cell the surface
//! passes through, which gives a closed mesh without lookup tables).

use crate::{Blueprint, Build, View};

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    pub fn corners(&self, t: usize) -> [[f32; 3]; 3] {
        self.triangles[t].map(|i| self.vertices[i as usize])
    }

    /// Unit normal of triangle `t` (zero for a degenerate one).
    pub fn normal(&self, t: usize) -> [f32; 3] {
        let [a, b, c] = self.corners(t);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len < 1e-12 {
            [0.0; 3]
        } else {
            [n[0] / len, n[1] / len, n[2] / len]
        }
    }

    /// One direction per triangle to shade it by. A needle-thin triangle
    /// has no direction of its own worth showing (it would be a dark or
    /// bright speck), so it takes that of the surface around it.
    pub fn shading_normals(&self) -> Vec<[f32; 3]> {
        let cross = |t: usize| {
            let [a, b, c] = self.corners(t);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            (
                [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ],
                [a, b, c],
            )
        };
        let unit = |n: [f32; 3]| {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len < 1e-12 {
                [0.0, 0.0, 1.0]
            } else {
                [n[0] / len, n[1] / len, n[2] / len]
            }
        };
        // Around each corner point: the directions of its triangles,
        // weighted by their area, so needles hardly count.
        let mut around = vec![[0.0f32; 3]; self.vertices.len()];
        let mut needle = vec![false; self.triangles.len()];
        for (t, is_needle) in needle.iter_mut().enumerate() {
            let (n, [a, b, c]) = cross(t);
            let side = |p: [f32; 3], q: [f32; 3]| {
                (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)
            };
            let longest2 = side(a, b).max(side(b, c)).max(side(c, a));
            let twice_area = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            *is_needle = twice_area < 0.08 * longest2;
            if !*is_needle {
                for i in self.triangles[t] {
                    for k in 0..3 {
                        around[i as usize][k] += n[k];
                    }
                }
            }
        }
        (0..self.triangles.len())
            .map(|t| {
                if needle[t] {
                    let mut sum = [0.0f32; 3];
                    for i in self.triangles[t] {
                        let n = unit(around[i as usize]);
                        for k in 0..3 {
                            sum[k] += n[k];
                        }
                    }
                    unit(sum)
                } else {
                    unit(cross(t).0)
                }
            })
            .collect()
    }

    /// One direction per triangle for shading a curved surface smoothly:
    /// the average over the points around it, except across a sharp edge.
    pub fn smooth_normals(&self) -> Vec<[f32; 3]> {
        let mut around = vec![[0.0f32; 3]; self.vertices.len()];
        let mut faces = Vec::with_capacity(self.triangles.len());
        for (t, tri) in self.triangles.iter().enumerate() {
            let [a, b, c] = self.corners(t);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            // Twice the area long, so large triangles count for more.
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            for i in tri {
                for k in 0..3 {
                    around[*i as usize][k] += n[k];
                }
            }
            faces.push(n);
        }
        let unit = |n: [f32; 3]| {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len < 1e-12 {
                [0.0, 0.0, 1.0]
            } else {
                [n[0] / len, n[1] / len, n[2] / len]
            }
        };
        self.triangles
            .iter()
            .zip(&faces)
            .map(|(tri, face)| {
                let face = unit(*face);
                let mut sum = [0.0f32; 3];
                for i in tri {
                    let n = unit(around[*i as usize]);
                    let same = n[0] * face[0] + n[1] * face[1] + n[2] * face[2];
                    // Across a sharp edge the face keeps its own direction.
                    let n = if same > 0.82 { n } else { face };
                    for k in 0..3 {
                        sum[k] += n[k];
                    }
                }
                unit(sum)
            })
            .collect()
    }

    /// Area in mm² that hangs in the air when printed as it stands:
    /// surface facing down more steeply than 45 degrees, above the bottom.
    pub fn overhang_area(&self) -> f32 {
        let bottom = self
            .vertices
            .iter()
            .map(|v| v[2])
            .fold(f32::MAX, f32::min);
        let mut area = 0.0;
        for t in 0..self.triangles.len() {
            let [a, b, c] = self.corners(t);
            if (a[2] + b[2] + c[2]) / 3.0 < bottom + 0.3 {
                continue;
            }
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let twice = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if twice > 1e-9 && n[2] / twice < -0.72 {
                area += twice / 2.0;
            }
        }
        area
    }

    /// Enclosed volume in mm³.
    pub fn volume(&self) -> f64 {
        let mut six = 0.0f64;
        for t in 0..self.triangles.len() {
            let [a, b, c] = self.corners(t).map(|p| p.map(f64::from));
            six += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
        six / 6.0
    }

    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.vertices.first()?;
        Some(
            self.vertices
                .iter()
                .fold((first, first), |(mut lo, mut hi), p| {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                    (lo, hi)
                }),
        )
    }

    /// The mesh as a binary STL file, moved by `offset`.
    pub fn to_stl(&self, offset: [f32; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity(84 + self.triangles.len() * 50);
        let mut header = [0u8; 80];
        header[..9].copy_from_slice(b"gcode-cad");
        out.extend_from_slice(&header);
        out.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        for t in 0..self.triangles.len() {
            for value in self.normal(t) {
                out.extend_from_slice(&value.to_le_bytes());
            }
            for corner in self.corners(t) {
                for k in 0..3 {
                    out.extend_from_slice(&(corner[k] + offset[k]).to_le_bytes());
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
        out
    }
}

/// Signed distance (negative inside) to a drawing on a grid of nodes
/// `origin + i * cell`.
struct Field2 {
    nx: usize,
    ny: usize,
    data: Vec<f32>,
}

impl Field2 {
    /// `loops` are outlines in 0..1 of a view `size` mm large; nodes are at
    /// `origin + index * cell`.
    fn new(
        loops: &[Vec<[f32; 2]>],
        size: [f32; 2],
        cell: f32,
        origin: [f32; 2],
        nx: usize,
        ny: usize,
    ) -> Self {
        Self::of(loops, true, size, cell, origin, nx, ny)
    }

    /// With `outside` the first outline is the outside and the others are
    /// holes in it; without, all outlines together are one area.
    fn of(
        loops: &[Vec<[f32; 2]>],
        outside: bool,
        size: [f32; 2],
        cell: f32,
        origin: [f32; 2],
        nx: usize,
        ny: usize,
    ) -> Self {
        // The first outline is the outside; every other one is a hole.
        // Holes may overlap each other and may stick out over the outside:
        // material is what is inside the outside and in no hole.
        let mut edges: Vec<(usize, [f32; 2], [f32; 2])> = Vec::new();
        for (l, outline) in loops.iter().enumerate() {
            let n = outline.len();
            for i in 0..n {
                let (a, b) = (outline[i], outline[(i + 1) % n]);
                edges.push((
                    l,
                    [a[0] * size[0], a[1] * size[1]],
                    [b[0] * size[0], b[1] * size[1]],
                ));
            }
        }
        let mut data = vec![0.0f32; nx * ny];
        let mut inside = vec![false; loops.len()];
        let mut nearest = vec![f32::MAX; loops.len()];
        for j in 0..ny {
            let y = origin[1] + j as f32 * cell;
            for i in 0..nx {
                let x = origin[0] + i as f32 * cell;
                inside.fill(false);
                nearest.fill(f32::MAX);
                for &(l, a, b) in &edges {
                    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                    let (px, py) = (x - a[0], y - a[1]);
                    let len2 = ex * ex + ey * ey;
                    let t = if len2 > 0.0 {
                        ((px * ex + py * ey) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (dx, dy) = (px - ex * t, py - ey * t);
                    nearest[l] = nearest[l].min(dx * dx + dy * dy);
                    if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * ex {
                        inside[l] = !inside[l];
                    }
                }
                // Each outline as a distance (below zero inside), then the
                // outside with every hole taken out of it.
                let mut f = f32::MAX;
                for l in 0..loops.len() {
                    let d = nearest[l].sqrt();
                    let d = if inside[l] { -d } else { d };
                    f = if !outside {
                        f.min(d)
                    } else if l == 0 {
                        d
                    } else {
                        f.max(-d)
                    };
                }
                data[j * nx + i] = f;
            }
        }
        Field2 { nx, ny, data }
    }

    fn at(&self, i: usize, j: usize) -> f32 {
        self.data[j * self.nx + i]
    }

    /// Value at a position given in grid units, between the nodes.
    fn sample(&self, gx: f32, gy: f32) -> f32 {
        let gx = gx.clamp(0.0, (self.nx - 1) as f32 - 1e-3);
        let gy = gy.clamp(0.0, (self.ny - 1) as f32 - 1e-3);
        let (i, j) = (gx as usize, gy as usize);
        let (fx, fy) = (gx - i as f32, gy - j as f32);
        let low = self.at(i, j) * (1.0 - fx) + self.at(i + 1, j) * fx;
        let high = self.at(i, j + 1) * (1.0 - fx) + self.at(i + 1, j + 1) * fx;
        low * (1.0 - fy) + high * fy
    }
}

/// Grid step used when the caller passes 0: fine enough to look smooth,
/// coarse enough to rebuild while a point is being dragged.
pub fn auto_cell(bp: &Blueprint) -> f32 {
    (bp.width.max(bp.depth).max(bp.height) / 280.0).clamp(0.02, 4.0)
}

/// Build the solid. `cell` is the grid step in mm (0 picks one); smaller is
/// sharper and slower. The body sits with its corner at the origin:
/// x 0..width, y 0..depth, z 0..height. Raised details stick out above the
/// top (top view) or in front of the front face (front view, towards -y).
pub fn build(bp: &Blueprint, cell: f32) -> Mesh {
    build_cut(bp, cell, None)
}

/// The solid with a part cut away, to look inside: along the axis (0 x,
/// 1 y, 2 z) everything below so many mm is left out (above it, when the
/// last is true), and the cut is closed. The part itself is `build`;
/// this is only for showing.
pub fn build_cut(bp: &Blueprint, cell: f32, cut: Option<(usize, f32, bool)>) -> Mesh {
    let mut bp = bp.clone();
    bp.sanitize();
    bp.details.retain(|d| !d.more.off);
    // Shapes that only say where the part's own edges are rounded.
    let regions: Vec<crate::Detail> = if bp.build == Build::Views {
        bp.details.iter().filter(|d| d.more.fillet > 0.0).cloned().collect()
    } else {
        Vec::new()
    };
    bp.details.retain(|d| d.more.fillet <= 0.0);
    let details: &[crate::Detail] = &bp.details;
    // Room for what sticks out of each face.
    let mut lo = [0.0f32; 3];
    let mut hi = [bp.width, bp.depth, bp.height];
    for d in details
        .iter()
        .filter(|d| d.raise + d.more.sweep.max(d.more.sweep_tall) / 2.0 > 0.0 || !d.more.rise.is_empty())
    {
        // (A swept bar reaches half its thickness further.)
        let mut reach = d.raise.max(d.more.rise.iter().map(|p| p[1] - bp.height).fold(f32::MIN, f32::max))
            + if d.more.sweep > 0.0 { (d.more.climb * d.more.turns.max(1.0)).max(0.0) } else { 0.0 }
            + if d.more.sweep > 0.0 { d.more.sweep.max(d.more.sweep_tall) / 2.0 } else { 0.0 };
        if d.more.tilt != [0.0; 2] {
            // (Tilted, one side of its top stands higher.)
            let size = bp.view_size(bp.face_of(d));
            let span = |a: usize| {
                let c = d.outline.iter().map(|p| p[a] * size[a]);
                c.clone().fold(f32::MIN, f32::max) - c.fold(f32::MAX, f32::min)
            };
            reach += (span(0).powi(2) + span(1).powi(2)).sqrt() / 2.0
                * d.more.tilt.map(|t| t.clamp(-75.0, 75.0).to_radians().sin().abs()).into_iter().fold(0.0, f32::max);
        }
        let (near, far) = d.faces();
        match bp.face_of(d) {
            View::Front => {
                if near {
                    lo[1] = lo[1].min(-reach);
                }
                if far {
                    hi[1] = hi[1].max(bp.depth + reach);
                }
            }
            View::Top => {
                if near {
                    hi[2] = hi[2].max(bp.height + reach);
                }
                if far {
                    lo[2] = lo[2].min(-reach);
                }
            }
            View::Side => {
                if near {
                    hi[0] = hi[0].max(bp.width + reach);
                }
                if far {
                    lo[0] = lo[0].min(-reach);
                }
            }
        }
    }
    // Room above for front and side shapes that are placed higher up.
    for d in details.iter().filter(|d| d.more.up > 0.0 && bp.face_of(d) != View::Top) {
        hi[2] = hi[2].max(bp.height + d.more.up);
    }
    // Room sideways for bumps that lean or widen past the part's edge.
    for d in details.iter().filter(|d| d.raise > 0.0) {
        let more = &d.more;
        if more.lean == [0.0; 2] && more.top.is_empty() && more.tilt == [0.0; 2] {
            continue;
        }
        let view = bp.face_of(d);
        let size = bp.view_size(view);
        let shift = more.lean.map(|a| d.raise * a.clamp(-75.0, 75.0).to_radians().tan());
        // (A tilted bump swings as far as it is high, at most.)
        let swing = if more.tilt == [0.0; 2] { 0.0 } else { d.raise };
        let top = if more.top.is_empty() {
            d.outline.clone()
        } else {
            crate::tidy::placed(&more.top, &d.outline, size)
        };
        let axes = match view {
            View::Front => [0, 2],
            View::Top => [0, 1],
            View::Side => [1, 2],
        };
        for p in &top {
            for (n, &axis) in axes.iter().enumerate() {
                let at = p[n] * size[n] + shift[n];
                let half = more.sweep.max(0.0) / 2.0 + swing;
                lo[axis] = lo[axis].min(at - half);
                hi[axis] = hi[axis].max(at + half);
            }
        }
    }
    if bp.inner > 0.0 {
        // Rounding inside corners looks at the space around the part:
        // there has to be enough of it on every side.
        let room = bp.inner.min(20.0) + 1.0;
        lo = lo.map(|l| l - room);
        hi = hi.map(|h| h + room);
    }
    let mut cell = if cell > 0.0 { cell } else { auto_cell(&bp) };
    // Never more than about 8 million grid nodes.
    let count = |cell: f32| -> [usize; 3] {
        [0, 1, 2].map(|a| ((hi[a] - lo[a]) / cell).ceil() as usize + 4)
    };
    while count(cell).iter().product::<usize>() > 8_000_000 {
        cell *= 1.15;
    }
    let [nx, ny, nz] = count(cell);
    // Half a step off the part's faces, so no node lies exactly on one.
    let origin = lo.map(|l| l - 1.5 * cell);
    let (ox, oy, oz) = (origin[0], origin[1], origin[2]);

    // (See below: when the body is rounded, its holes are cut afterwards.)
    let imported = bp
        .body
        .as_ref()
        .and_then(|b| b.mesh.clone().map(|m| (b, m)))
        .filter(|_| bp.build == Build::Views);
    let rounding =
        (bp.edge > 0.0 || bp.inner > 0.0 || imported.is_some() || !regions.is_empty())
            && bp.build == Build::Views;
    let body = |shape: &crate::Shape| -> Vec<Vec<[f32; 2]>> {
        if rounding {
            shape.loops.iter().take(1).cloned().collect()
        } else {
            shape.loops.clone()
        }
    };
    let front = Field2::new(
        &body(&bp.front),
        bp.view_size(View::Front),
        cell,
        [ox, oz],
        nx,
        nz,
    );
    let field: Vec<f32> = match bp.build {
        Build::Views => {
            let side = Field2::new(
                &body(&bp.side),
                bp.view_size(View::Side),
                cell,
                [oy, oz],
                ny,
                nz,
            );
            let top = Field2::new(
                &body(&bp.top),
                bp.view_size(View::Top),
                cell,
                [ox, oy],
                nx,
                ny,
            );
            let mut field = Vec::with_capacity(nx * ny * nz);
            for k in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        field.push(front.at(i, k).max(side.at(j, k)).max(top.at(i, j)));
                    }
                }
            }
            field
        }
        Build::Turned => {
            let centre = bp.width / 2.0;
            let mut field = Vec::with_capacity(nx * ny * nz);
            for k in 0..nz {
                for j in 0..ny {
                    let dy = oy + j as f32 * cell - centre;
                    for i in 0..nx {
                        let dx = ox + i as f32 * cell - centre;
                        let r = (dx * dx + dy * dy).sqrt();
                        field.push(front.sample((centre + r - ox) / cell, k as f32));
                    }
                }
            }
            field
        }
    };
    let mut field = field;
    if let Some((body, mesh)) = &imported {
        // The imported body, inside what the three outlines leave of it.
        let size = [bp.width, bp.depth, bp.height];
        let solid = crate::import::field(body, mesh, size, origin, [nx, ny, nz], cell);
        for (f, s) in field.iter_mut().zip(solid) {
            *f = f.max(s);
        }
    }
    // The body is rounded first and the holes, bumps and pockets are made
    // in it afterwards, so those come out clean and are never mistaken for
    // something to round away.
    if bp.edge > 0.0 {
        round_edges(&mut field, [nx, ny, nz], cell, bp.edge.min(20.0), Some(oz), bp.edge_flat);
    }
    // Chosen edges: the part is rounded as a whole on the side, and that
    // is taken over only inside the shapes drawn around those edges
    // (fading out over a short way at their border).
    let mut radii: Vec<f32> = regions.iter().map(|d| d.more.fillet.min(20.0)).collect();
    radii.sort_by(f32::total_cmp);
    radii.dedup();
    for r in radii {
        let mut round = field.clone();
        round_edges(&mut round, [nx, ny, nz], cell, r, Some(oz), false);
        let fade = (r * 0.5).max(2.0 * cell);
        let masks: Vec<(View, Field2)> = regions
            .iter()
            .filter(|d| d.more.fillet.min(20.0) == r)
            .map(|d| {
                let view = bp.face_of(d);
                let (origin, na, nb) = match view {
                    View::Front => ([ox, oz], nx, nz),
                    View::Top => ([ox, oy], nx, ny),
                    View::Side => ([oy, oz], ny, nz),
                };
                // A shape drawn up to the border of the drawing covers
                // the edge of the part there, and beyond.
                let wide: Vec<[f32; 2]> = d
                    .outline
                    .iter()
                    .map(|p| p.map(|c| if c <= 0.002 { -1.0 } else if c >= 0.998 { 2.0 } else { c }))
                    .collect();
                (view, Field2::new(&[wide], bp.view_size(view), cell, origin, na, nb))
            })
            .collect();
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let at = (k * ny + j) * nx + i;
                    if round[at] == field[at] {
                        continue;
                    }
                    let inside = masks
                        .iter()
                        .map(|(view, mask)| match view {
                            View::Front => mask.at(i, k),
                            View::Top => mask.at(i, j),
                            View::Side => mask.at(j, k),
                        })
                        .fold(f32::MAX, f32::min);
                    let share = (-inside / fade).clamp(0.0, 1.0);
                    field[at] += (round[at] - field[at]) * share;
                }
            }
        }
    }
    if bp.inner > 0.0 {
        // The same, done to the space around the part.
        for f in field.iter_mut() {
            *f = -*f;
        }
        round_edges(&mut field, [nx, ny, nz], cell, bp.inner.min(20.0), None, false);
        for f in field.iter_mut() {
            *f = -*f;
        }
    }
    {
        // A flat detail (neither raised nor sunk) only matters when it
        // lies over an earlier pocket or bump.
        let overlapped = |d: &crate::Detail| {
            details
                .iter()
                .take_while(|e| !std::ptr::eq(*e, d))
                .any(|e| bp.face_of(e) == bp.face_of(d))
        };
        // A drawing's grid: where it starts and how many nodes each way.
        let grid = |view: View| match view {
            View::Front => ([ox, oz], nx, nz),
            View::Top => ([ox, oy], nx, ny),
            View::Side => ([oy, oz], ny, nz),
        };
        let used: Vec<&crate::Detail> = details
            .iter()
            .filter(|d| d.raise != 0.0 || overlapped(d) || d.more.sweep > 0.0)
            .collect();
        let bp_ref = &bp;
        let detail_fields: Vec<(Field2, View, f32, (bool, bool), bool, f32, f32, Extra)> =
            shared(&used, |d| {
                let bp = bp_ref;
                let view = bp.face_of(d);
                let (origin, na, nb) = grid(view);
                let field =
                    Field2::new(&[d.outline.clone()], bp.view_size(view), cell, origin, na, nb);
                let top = (d.more.top.len() >= 3).then(|| {
                    let size = bp.view_size(view);
                    let top = crate::tidy::placed(&d.more.top, &d.outline, size);
                    Field2::new(&[top], size, cell, origin, na, nb)
                });
                let extra = Extra {
                    round: d.more.round.clamp(0.0, d.raise.abs()),
                    top,
                    sweep: d.more.sweep.max(0.0),
                    square: d.more.sweep_square,
                    rise: (view == View::Top && d.more.rise.len() >= 2 && d.more.sweep > 0.0).then(|| {
                        let mut line = d.more.rise.clone();
                        line.sort_by(|a, b| a[0].total_cmp(&b[0]));
                        (0..na)
                            .map(|i| {
                                let x = (origin[0] + i as f32 * cell) / bp.width.max(1e-6);
                                let after = line.partition_point(|p| p[0] < x).clamp(1, line.len() - 1);
                                let (a, b) = (line[after - 1], line[after]);
                                let t = ((x - a[0]) / (b[0] - a[0]).max(1e-6)).clamp(0.0, 1.0);
                                a[1] + (b[1] - a[1]) * t - bp.height
                            })
                            .collect()
                    }),
                    drape: d.more.drape,
                    open: (d.more.open && d.more.sweep > 0.0 && d.outline.len() >= 2).then(|| {
                        let size = bp.view_size(view);
                        let points: Vec<[f32; 2]> =
                            d.outline.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
                        (0..na * nb)
                            .map(|index| {
                                let at = [origin[0] + (index % na) as f32 * cell, origin[1] + (index / na) as f32 * cell];
                                let mut best = f32::MAX;
                                for pair in points.windows(2) {
                                    let (a, b) = (pair[0], pair[1]);
                                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                                    let t = (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9))
                                        .clamp(0.0, 1.0);
                                    best = best.min((a[0] + dx * t - at[0]).powi(2) + (a[1] + dy * t - at[1]).powi(2));
                                }
                                best.sqrt()
                            })
                            .collect()
                    }),
                    coil: (d.more.climb != 0.0 && d.more.sweep > 0.0 && d.outline.len() >= 2).then(|| {
                        let size = bp.view_size(view);
                        let points: Vec<[f32; 2]> =
                            d.outline.iter().map(|p| [p[0] * size[0], p[1] * size[1]]).collect();
                        let n = points.len();
                        // (An open line is not followed back to its start,
                        // and is gone along once.)
                        let runs = if d.more.open { n - 1 } else { n };
                        let lengths: Vec<f32> = (0..runs)
                            .map(|s| {
                                let (a, b) = (points[s], points[(s + 1) % n]);
                                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
                            })
                            .collect();
                        let whole: f32 = lengths.iter().sum::<f32>().max(1e-6);
                        let mut along = vec![0.0f32; na * nb];
                        for (index, slot) in along.iter_mut().enumerate() {
                            let at = [origin[0] + (index % na) as f32 * cell, origin[1] + (index / na) as f32 * cell];
                            let (mut best, mut before) = (f32::MAX, 0.0);
                            for s in 0..runs {
                                let (a, b) = (points[s], points[(s + 1) % n]);
                                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                                let t = (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / lengths[s].powi(2).max(1e-9))
                                    .clamp(0.0, 1.0);
                                let d2 = (a[0] + dx * t - at[0]).powi(2) + (a[1] + dy * t - at[1]).powi(2);
                                if d2 < best {
                                    best = d2;
                                    *slot = (before + lengths[s] * t) / whole;
                                }
                                before += lengths[s];
                            }
                        }
                        let turns = if d.more.open { 1 } else { (d.more.turns.round() as usize).clamp(1, 60) };
                        (along, d.more.climb, turns)
                    }),
                    profile: (d.more.profile.len() >= 3 && d.more.sweep > 0.0).then(|| {
                        let tall = if d.more.sweep_tall > 0.0 { d.more.sweep_tall } else { d.more.sweep };
                        let step = d.more.sweep.min(tall) / 24.0;
                        let pad = 3.0 * step;
                        let n = |mm: f32| ((mm + 2.0 * pad) / step).ceil() as usize + 2;
                        let field = Field2::new(
                            &[d.more.profile.clone()],
                            [d.more.sweep, tall],
                            step,
                            [-pad, -pad],
                            n(d.more.sweep),
                            n(tall),
                        );
                        (field, step, pad)
                    }),
                    tall: if d.more.sweep_tall > 0.0 { d.more.sweep_tall } else { d.more.sweep.max(0.0) },
                    mid: (d.more.mid.len() >= 3 && d.more.top.len() >= 3).then(|| {
                        let size = bp.view_size(view);
                        let mid = crate::tidy::placed(&d.more.mid, &d.outline, size);
                        Field2::new(&[mid], size, cell, origin, na, nb)
                    }),
                    lift: if d.raise < 0.0 { d.more.lift.max(0.0) } else { 0.0 },
                    up: if view == View::Top { 0.0 } else { d.more.up.max(0.0) / cell },
                    lean: d.more.lean.map(|a| a.clamp(-75.0, 75.0).to_radians().tan() / cell),
                    sink: d.more.sink,
                    tilt: (d.more.tilt != [0.0; 2] && !d.outline.is_empty()).then(|| {
                        let size = bp.view_size(view);
                        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
                        for p in &d.outline {
                            for a in 0..2 {
                                lo[a] = lo[a].min(p[a] * size[a]);
                                hi[a] = hi[a].max(p[a] * size[a]);
                            }
                        }
                        let pivot = [0, 1].map(|a| ((lo[a] + hi[a]) / 2.0 - origin[a]) / cell);
                        let [a, b] = d.more.tilt.map(|t| t.clamp(-75.0, 75.0).to_radians());
                        let half = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt() / 2.0;
                        let sink = half * a.tan().abs().max(b.tan().abs()).min(4.0);
                        (pivot, [a.sin(), a.cos(), b.sin(), b.cos()], sink)
                    }),
                };
                (field, view, d.raise, d.faces(), d.pin, if d.raise < 0.0 { d.start.max(0.0) } else { 0.0 }, d.slant.clamp(0.0, 80.0).to_radians().tan(), extra)
            });
        // The holes of a drawing go through the bumps drawn in it too.
        let drilled: Vec<(View, Field2)> = View::ALL
            .into_iter()
            .filter(|&v| {
                bp.shape(v).loops.len() > 1
                    && (rounding || details.iter().any(|d| bp.face_of(d) == v))
            })
            .map(|v| {
                let (origin, na, nb) = grid(v);
                let holes = &bp.shape(v).loops[1..];
                (v, Field2::of(holes, false, bp.view_size(v), cell, origin, na, nb))
            })
            .collect();
        // In a turned part the holes of the top drawing go down through
        // it and those of the side drawing go across it.
        let drilled: Vec<(View, Field2)> = if bp.build == Build::Turned {
            [View::Top, View::Side]
                .into_iter()
                .filter(|&v| bp.shape(v).loops.len() > 1)
                .map(|v| {
                    let (origin, na, nb) = grid(v);
                    let holes = &bp.shape(v).loops[1..];
                    (v, Field2::of(holes, false, bp.view_size(v), cell, origin, na, nb))
                })
                .collect()
        } else {
            drilled
        };
        // How far below each face the part itself begins, per column: a
        // bump on a face that the other drawings cut away (a chimney on a
        // sloping roof) reaches down to the part instead of floating.
        // Slots: front, back, top, underside, right, left.
        let bumps = detail_fields.iter().any(|d| d.2 > 0.0 || d.7.drape);
        let mut below: [Vec<f32>; 6] = Default::default();
        if bumps {
            let node = |i: usize, j: usize, k: usize| field[(k * ny + j) * nx + i];
            let none = f32::MAX;
            for (slot, (na, nb, nc)) in
                [(nx, nz, ny), (nx, nz, ny), (nx, ny, nz), (nx, ny, nz), (ny, nz, nx), (ny, nz, nx)]
                    .into_iter()
                    .enumerate()
            {
                let mut map = vec![none; na * nb];
                for b in 0..nb {
                    for a in 0..na {
                        let mut before: Option<f32> = None;
                        for step in 0..nc {
                            // Walk from the face into the part.
                            let c = if slot % 2 == 0 && slot != 0 || slot == 1 { nc - 1 - step } else { step };
                            let (i, j, k) = match slot / 2 {
                                0 => (a, c, b),
                                1 => (a, b, c),
                                _ => (c, a, b),
                            };
                            let inside = match slot {
                                0 => oy + j as f32 * cell,
                                1 => bp.depth - (oy + j as f32 * cell),
                                2 => bp.height - (oz + k as f32 * cell),
                                3 => oz + k as f32 * cell,
                                4 => bp.width - (ox + i as f32 * cell),
                                _ => ox + i as f32 * cell,
                            };
                            let here = node(i, j, k);
                            if inside >= 0.0 && here < 0.0 {
                                // (Where between this node and the one
                                // before the surface lies, not just which.)
                                let back = match before {
                                    Some(out) if out > 0.0 => cell * (1.0 - out / (out - here)),
                                    _ => 0.0,
                                };
                                map[b * na + a] = (inside - back).max(0.0);
                                break;
                            }
                            before = Some(here);
                        }
                    }
                }
                below[slot] = map;
            }
        }
        if !detail_fields.is_empty() || !drilled.is_empty() {
            // Layer by layer, shared out over the processor's cores.
            let slab = nx * ny;
            let per = nz.div_ceil(cores()).max(1);
            let (detail_fields, drilled, below, bp) = (&detail_fields, &drilled, &below, &bp);
            std::thread::scope(|scope| {
            for (group, part) in field.chunks_mut(per * slab).enumerate() {
            scope.spawn(move || {
            for (dk, layer) in part.chunks_mut(slab).enumerate() {
                let k = group * per + dk;
                let z = oz + k as f32 * cell;
                for j in 0..ny {
                    let y = oy + j as f32 * cell;
                    for i in 0..nx {
                        let x = ox + i as f32 * cell;
                        let mut f = layer[j * nx + i];
                        let at = |field: &Field2, view: View| match view {
                            View::Front => field.at(i, k),
                            View::Top => field.at(i, j),
                            View::Side => field.at(j, k),
                        };
                        // Each shape takes away what is above its level
                        // inside its outline. A bump also adds material up
                        // to its level; a pocket only does when it is marked
                        // as a pin standing in a deeper pocket.
                        let mut lowest = [0.0f32; 6];
                        for (detail, view, raise, (near, far), pin, start, slant, extra) in detail_fields {
                            let upright = at(detail, *view);
                            let place = match view {
                                View::Front => (i as f32, k as f32 - extra.up),
                                View::Top => (i as f32, j as f32),
                                View::Side => (j as f32, k as f32 - extra.up),
                            };
                            let moved = extra.up != 0.0;
                            // How far the node is outside each of the two faces.
                            let (out_near, out_far, slot) = match view {
                                View::Front => (-y, y - bp.depth, 0),
                                View::Top => (z - bp.height, -z, 2),
                                View::Side => (x - bp.width, -x, 4),
                            };
                            for (beyond, slot) in
                                [near.then_some((out_near, slot)), far.then_some((out_far, slot + 1))]
                                    .into_iter()
                                    .flatten()
                            {
                                // Slanted sides: the outline shrinks the
                                // further out (a bump) or in (a pocket).
                                // (A pocket in the top of a bump is measured
                                // from up there.)
                                // Tilted: the node is looked at from the
                                // shape's own slanted plane.
                                // Following the surface: how far out of
                                // the part itself, in this column.
                                let beyond = if extra.drape {
                                    let part = below[slot][match slot / 2 {
                                        0 => k * nx + i,
                                        1 => j * nx + i,
                                        _ => k * ny + j,
                                    }];
                                    if part < f32::MAX { beyond + part } else { beyond }
                                } else {
                                    beyond
                                };
                                let beyond = beyond + extra.sink;
                                let (place, beyond) = match &extra.tilt {
                                    Some((pivot, [sa, ca, sb, cb], _)) => {
                                        let (u, v, w) = (place.0 - pivot[0], place.1 - pivot[1], beyond / cell);
                                        let (u, w) = (u * ca - w * sa, u * sa + w * ca);
                                        let (v, w) = (v * cb - w * sb, v * sb + w * cb);
                                        ((pivot[0] + u, pivot[1] + v), w * cell)
                                    }
                                    None => (place, beyond),
                                };
                                let beyond = beyond - extra.lift;
                                // Leaning: looked up where it has shifted to.
                                let tilted = extra.tilt.is_some();
                                let leaning = extra.lean != [0.0; 2] || tilted;
                                let shifted = (
                                    place.0 - beyond * extra.lean[0],
                                    place.1 - beyond * extra.lean[1],
                                );
                                let mut straight = if leaning || moved {
                                    detail.sample(shifted.0, shifted.1)
                                } else {
                                    upright
                                };
                                let along = if *raise > 0.0 { beyond } else { -beyond };
                                // A loft: it changes into its second outline.
                                if let Some(top) = &extra.top {
                                    let t = (along / raise.abs().max(1e-3)).clamp(0.0, 1.0);
                                    let other = if leaning || moved {
                                        top.sample(shifted.0, shifted.1)
                                    } else {
                                        at(top, *view)
                                    };
                                    straight = match &extra.mid {
                                        // By way of the shape halfway.
                                        Some(mid) => {
                                            let half = if leaning || moved {
                                                mid.sample(shifted.0, shifted.1)
                                            } else {
                                                at(mid, *view)
                                            };
                                            // One flowing curve through the
                                            // three, not two straight runs.
                                            straight * (2.0 * t - 1.0) * (t - 1.0)
                                                + half * 4.0 * t * (1.0 - t)
                                                + other * t * (2.0 * t - 1.0)
                                        }
                                        None => straight * (1.0 - t) + other * t,
                                    };
                                }
                                // A sweep: a round bar along the outline, or
                                // a groove when it lies in the face.
                                if extra.sweep > 0.0 {
                                    let (wide, tall) = (extra.sweep / 2.0, extra.tall / 2.0);
                                    // (An open line has no inside: only how
                                    // far the node is from it counts.)
                                    let straight = match &extra.open {
                                        Some(away) => away[match view {
                                            View::Front => k * nx + i,
                                            View::Top => j * nx + i,
                                            View::Side => k * ny + j,
                                        }],
                                        None => straight,
                                    };
                                    // Its height given by a line in the
                                    // front drawing.
                                    let raise = &match &extra.rise {
                                        Some(high) => high[i],
                                        None => *raise,
                                    };
                                    // Climbing: the turn of the bar nearest
                                    // in height to this node.
                                    let raise = &match &extra.coil {
                                        Some((along, climb, turns)) => {
                                            let t = along[match view {
                                                View::Front => k * nx + i,
                                                View::Top => j * nx + i,
                                                View::Side => k * ny + j,
                                            }];
                                            let turn = ((beyond - raise) / climb - t)
                                                .round()
                                                .clamp(0.0, (*turns - 1) as f32);
                                            raise + climb * (t + turn)
                                        }
                                        None => *raise,
                                    };
                                    let boxed = (straight.abs() - wide).max((beyond - raise).abs() - tall);
                                    let bar = if let Some((profile, step, pad)) = &extra.profile {
                                        // Its own cross-section, looked up
                                        // close by; further off its box.
                                        if boxed > pad * 0.6 {
                                            boxed
                                        } else {
                                            profile.sample(
                                                (straight + wide + pad) / step,
                                                (beyond - raise + tall + pad) / step,
                                            )
                                        }
                                    } else if extra.square {
                                        boxed
                                    } else {
                                        // (Round, or an oval when higher or
                                        // flatter than it is wide.)
                                        let (a, b) = (straight / wide, (beyond - raise) / tall);
                                        ((a * a + b * b).sqrt() - 1.0) * wide.min(tall)
                                    };
                                    f = if *raise > 0.0 { f.min(bar) } else { f.max(-bar) };
                                    continue;
                                }
                                let s = if *slant > 0.0 {
                                    straight + slant * along.max(0.0)
                                } else {
                                    straight
                                };
                                // Its own edge rounded.
                                let r = extra.round;
                                let meet = |a: f32, b: f32| {
                                    if r > 0.0 {
                                        (a + r).max(b + r).min(0.0)
                                            + ((a + r).max(0.0).powi(2) + (b + r).max(0.0).powi(2)).sqrt()
                                            - r
                                    } else {
                                        a.max(b)
                                    }
                                };
                                if *start > 0.0 {
                                    // Cut only between where it begins
                                    // and its depth; the face stays whole.
                                    f = f.max(-(s.max(raise - beyond).max(beyond + start)));
                                    continue;
                                }
                                // Nothing above its level (a leaning bump
                                // leaves what is above it alone)...
                                if *raise < 0.0 || !leaning {
                                    f = f.max(-if *raise < 0.0 { meet(s, raise - beyond) } else { s.max(raise - beyond) });
                                }
                                // ...and material up to it, from the deepest
                                // level an earlier shape left there.
                                let low = lowest[slot];
                                if *raise > low && (*raise > 0.0 || *pin) {
                                    // A bump starts where the part is, when
                                    // that is below the face.
                                    let mut from = low;
                                    if *raise > 0.0 && bumps {
                                        let column = match slot / 2 {
                                            0 => k * nx + i,
                                            1 => j * nx + i,
                                            _ => k * ny + j,
                                        };
                                        let part = below[slot][column];
                                        if part < f32::MAX {
                                            from = from.min(-part);
                                        }
                                    }
                                    // A tilted bump's base lies partly above
                                    // the face: it is carried down into it.
                                    if let Some((.., sink)) = &extra.tilt {
                                        from -= sink;
                                    }
                                    let body = if *raise > 0.0 { meet(s, beyond - raise) } else { s.max(beyond - raise) };
                                    f = f.min(body.max(from - 2.0 * cell - beyond));
                                }
                                if *raise > -500.0 {
                                    lowest[slot] = low.min(*raise);
                                }
                            }
                        }
                        for (view, holes) in drilled {
                            f = f.max(-at(holes, *view));
                        }
                        layer[j * nx + i] = f;
                    }
                }
            }
            });
            }
            });
        }
    }
    if bp.shell > 0.0 {
        hollow(&mut field, [nx, ny, nz], bp.shell, bp.shell_open);
    }
    if let Some((axis, at, above)) = cut {
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let along = origin[axis] + [i, j, k][axis] as f32 * cell;
                    let away = if above { along - at } else { at - along };
                    let value = &mut field[(k * ny + j) * nx + i];
                    *value = value.max(away);
                }
            }
        }
    }
    surface(&field, [nx, ny, nz], cell, origin)
}

/// How many threads the heavy loops are shared over.
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(32)
}

/// `make` of every item, in order, worked out on several cores at once.
fn shared<T: Sync, U: Send>(items: &[T], make: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let per = items.len().div_ceil(cores()).max(1);
    let make = &make;
    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(per)
            .map(|part| scope.spawn(move || part.iter().map(make).collect::<Vec<U>>()))
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a worker stopped"))
            .collect()
    })
}

/// For the shape `index` of the part: the tilt and the sink that put it
/// square on the surface that the steps before it leave under its middle.
/// A shape drawn from above over a sloping roof then stands on that slope.
///
/// Gives the tilt, how far below the face, and for a pocket how far above
/// its plane it starts: a pocket over an earlier bump that already stands
/// tilted goes into the top of that bump along its axis (boring a pipe).
pub fn stand_on(bp: &Blueprint, index: usize) -> Option<([f32; 2], f32, f32)> {
    let detail = bp.details.get(index)?;
    let view = bp.face_of(detail);
    let size = bp.view_size(view);
    let (near, _) = detail.faces();
    let mut earlier = bp.clone();
    earlier.details.truncate(index);
    let cell = auto_cell(&earlier);
    let mesh = build(&earlier, cell);
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &detail.outline {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a] * size[a]);
            hi[a] = hi[a].max(p[a] * size[a]);
        }
    }
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    if detail.raise < 0.0 {
        let at = [centre[0] / size[0], centre[1] / size[1]];
        let inside = |outline: &[crate::Point]| {
            let mut odd = false;
            for (i, a) in outline.iter().enumerate() {
                let b = outline[(i + 1) % outline.len()];
                if (a[1] > at[1]) != (b[1] > at[1])
                    && at[0] < a[0] + (at[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    odd = !odd;
                }
            }
            odd
        };
        let stands = bp.details[..index].iter().rev().find(|e| {
            bp.face_of(e) == view
                && e.raise > 0.0
                && !e.more.off
                && e.more.sweep <= 0.0
                && e.faces().0 == near
                && (e.more.tilt != [0.0; 2] || e.more.sink != 0.0)
                && inside(&e.outline)
        });
        if let Some(e) = stands {
            return Some((e.more.tilt, e.more.sink, e.raise));
        }
    }
    // A corner of the part as (across, up, out of the face) of the drawing.
    let local = |v: [f32; 3]| -> [f32; 3] {
        let (u, w, out) = match view {
            View::Top => (v[0], v[1], v[2] - bp.height),
            View::Front => (v[0], v[2], -v[1]),
            View::Side => (v[1], v[2], v[0] - bp.width),
        };
        let thick = match view {
            View::Top => bp.height,
            View::Front => bp.depth,
            View::Side => bp.width,
        };
        [u, w, if near { out } else { -out - thick }]
    };
    // How far out of the face the surface is at a place (the outermost).
    let level = |at: [f32; 2]| -> Option<f32> {
        let mut best: Option<f32> = None;
        for t in 0..mesh.triangles.len() {
            let [a, b, c] = mesh.corners(t).map(local);
            let side = |p: [f32; 3], q: [f32; 3]| (q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0]);
            let (d0, d1, d2) = (side(a, b), side(b, c), side(c, a));
            let area = d0 + d1 + d2;
            if area.abs() < 1e-9 || (d0 < 0.0 || d1 < 0.0 || d2 < 0.0) && (d0 > 0.0 || d1 > 0.0 || d2 > 0.0) {
                continue;
            }
            let out = (d1 * a[2] + d2 * b[2] + d0 * c[2]) / area;
            best = Some(best.map_or(out, |b| b.max(out)));
        }
        best
    };
    let h = (2.0 * cell).max(1.5);
    let middle = level(centre)?;
    let slope = |axis: usize| -> Option<f32> {
        let (mut a, mut b) = (centre, centre);
        a[axis] -= h;
        b[axis] += h;
        Some((level(b)? - level(a)?) / (2.0 * h))
    };
    // The surface's normal is (-slope across, -slope up, 1).
    let (du, dv) = (slope(0)?, slope(1)?);
    let length = (du * du + dv * dv + 1.0).sqrt();
    let tilt = [(-du).atan().to_degrees(), (-dv / length).asin().to_degrees()];
    let round = |t: f32| if t.abs() < 0.5 { 0.0 } else { (t * 2.0).round() / 2.0 };
    Some((tilt.map(round), (-middle * 10.0).round() / 10.0, 0.0))
}

/// The less common options of a detail, ready for the grid.
struct Extra {
    round: f32,
    top: Option<Field2>,
    sweep: f32,
    /// The cross-section of the swept bar on a small grid of its own:
    /// with its step and the room around it.
    profile: Option<(Field2, f32, f32)>,
    /// A climbing bar: how far along the outline (0..1) each node of the
    /// drawing's grid is, mm climbed per turn, and the number of turns.
    coil: Option<(Vec<f32>, f32, usize)>,
    /// An open line: how far each node of the drawing's grid is from it.
    open: Option<Vec<f32>>,
    /// Measured from the part's own surface, not from the flat face.
    drape: bool,
    /// For a bar drawn from above: how far out of the top face its middle
    /// lies, for every grid step across the width.
    rise: Option<Vec<f32>>,
    /// How high the swept bar is (`sweep` is its width).
    tall: f32,
    /// The swept bar is square.
    square: bool,
    /// A loft passes this outline halfway.
    mid: Option<Field2>,
    /// A pocket begins this far above the face.
    lift: f32,
    /// Grid steps it is placed higher than drawn (front and side).
    up: f32,
    /// Grid steps it shifts per mm out of the face.
    lean: [f32; 2],
    /// Its plane lies this far below the face.
    sink: f32,
    /// Tilted about this place (in grid steps): sine and cosine of the
    /// tilt to the right and of the tilt upwards, and how far its base
    /// reaches below the face because of it.
    tilt: Option<([f32; 2], [f32; 4], f32)>,
}

/// Hollow the solid, leaving walls `wall` mm thick. `open`: the hollow
/// runs on up through the top.
fn hollow(field: &mut [f32], [nx, ny, nz]: [usize; 3], wall: f32, open: bool) {
    for j in 0..ny {
        for i in 0..nx {
            // The hollow is where the part is more than a wall deep.
            let mut above = f32::MAX;
            for k in 0..nz {
                let at = (k * ny + j) * nx + i;
                let mut inner = field[at] + wall;
                if open {
                    above = above.min(inner);
                    inner = above;
                }
                field[at] = field[at].max(-inner);
            }
        }
    }
}

/// Round the outer edges by `r` mm: the part is shrunk by `r` and grown
/// back round. What is too thin to shrink keeps its shape. The face at
/// z = 0 stays flat when nothing reaches below it.
/// `flat` cuts the edges between an upright face and a level one flat
/// instead (a chamfer): there the distance is counted across plus up.
fn round_edges(
    field: &mut [f32],
    [nx, ny, nz]: [usize; 3],
    cell: f32,
    r: f32,
    oz: Option<f32>,
    flat: bool,
) {
    // The furthest a taken-away spot can be: the corner of three faces.
    let corner = if flat { 2.45 } else { 1.8 };
    // Near the floor the shrunk part is carried straight down, as if the
    // part went on below it: the edges of the face it is printed on are
    // then no edges, and stay sharp.
    let floor = oz.map_or(0.0, |oz| -oz / cell);
    let k0 = floor.ceil() as usize;
    let nothing_below = oz.is_some()
        && (0..k0.saturating_sub(1).min(nz))
            .all(|k| field[k * ny * nx..(k + 1) * ny * nx].iter().all(|f| *f > 0.0));
    let before = field.to_vec();
    let carried = (floor + r / cell + 1.5).ceil() as usize;
    let value = |i: usize, j: usize, k: usize| {
        let k = if nothing_below { k.max(carried).min(nz - 1) } else { k };
        before[(k * ny + j) * nx + i]
    };
    // How far each node near the shrunk part is from it.
    // (A corner of three faces is the furthest a rounded spot can be.)
    let reach = r * (corner + 0.1) + 1.5 * cell;
    let mut far = vec![f32::MAX; field.len()];
    // Each seed is a spot on the shrunk part's surface with the way the
    // surface faces there: right above it the distance is measured to the
    // surface, not to the spot, so flat faces come back exactly flat.
    let mut seeds: Vec<([f32; 3], [f32; 3])> = Vec::new();
    // The surface of the shrunk part, found between neighbouring nodes.
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let a = value(i, j, k) + r;
                for (axis, (ni, nj, nk)) in [(i + 1, j, k), (i, j + 1, k), (i, j, k + 1)].into_iter().enumerate() {
                    if ni >= nx || nj >= ny || nk >= nz {
                        continue;
                    }
                    let b = value(ni, nj, nk) + r;
                    if (a < 0.0) != (b < 0.0) {
                        let t = a / (a - b);
                        let mut p = [i as f32, j as f32, k as f32];
                        p[axis] += t;
                        // Which way the surface faces, from the node inside.
                        let (ci, cj, ck) = if a < 0.0 { (i, j, k) } else { (ni, nj, nk) };
                        let slope = |lo: f32, hi: f32| hi - lo;
                        let mut n = [
                            slope(value(ci.saturating_sub(1), cj, ck), value((ci + 1).min(nx - 1), cj, ck)),
                            slope(value(ci, cj.saturating_sub(1), ck), value(ci, (cj + 1).min(ny - 1), ck)),
                            slope(value(ci, cj, ck.saturating_sub(1)), value(ci, cj, (ck + 1).min(nz - 1))),
                        ];
                        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                        if long > 1e-6 {
                            n = n.map(|c| c / long);
                        }
                        seeds.push((p, n));
                    }
                }
            }
        }
    }
    // Every node near the shrunk part learns which seed is nearest. The
    // nodes right at a seed get it first; from there it is handed on from
    // neighbour to neighbour, forwards and backwards through the grid, so
    // the work grows with the number of nodes and not with the radius.
    let mut nearest = vec![u32::MAX; field.len()];
    let away = |id: u32, i: usize, j: usize, k: usize| {
        let (p, n) = &seeds[id as usize];
        let v = [i as f32 - p[0], j as f32 - p[1], k as f32 - p[2]];
        let square = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        let up = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        if up > 0.0 && square - up * up <= 0.6 {
            up * cell
        } else if flat {
            ((v[0] * v[0] + v[1] * v[1]).sqrt() + v[2].abs()) * cell
        } else {
            square.sqrt() * cell
        }
    };
    let around = |c: usize, n: usize| c.saturating_sub(1)..=(c + 1).min(n - 1);
    for (id, (p, _)) in seeds.iter().enumerate() {
        let base = [0, 1, 2].map(|a| p[a].round().max(0.0) as usize);
        for k in around(base[2].min(nz - 1), nz) {
            for j in around(base[1].min(ny - 1), ny) {
                for i in around(base[0].min(nx - 1), nx) {
                    let at = (k * ny + j) * nx + i;
                    let d = away(id as u32, i, j, k);
                    if d < far[at] {
                        far[at] = d;
                        nearest[at] = id as u32;
                    }
                }
            }
        }
    }
    for sweep in 0..4 {
        let mut changed = false;
        for step in 0..field.len() {
            let from = if sweep % 2 == 0 { step } else { field.len() - 1 - step };
            let id = nearest[from];
            if id == u32::MAX {
                continue;
            }
            let (i, j, k) = (from % nx, from / nx % ny, from / (nx * ny));
            for nk in around(k, nz) {
                for nj in around(j, ny) {
                    for ni in around(i, nx) {
                        let at = (nk * ny + nj) * nx + ni;
                        if nearest[at] == id {
                            continue;
                        }
                        let d = away(id, ni, nj, nk);
                        if d < far[at] && d <= reach {
                            far[at] = d;
                            nearest[at] = id;
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    drop(nearest);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let at = (k * ny + j) * nx + i;
                let f = field[at];
                let mirrored = value(i, j, k);
                if mirrored + r < 0.0 || far[at] > reach {
                    continue; // deep inside, or nowhere near
                }
                field[at] = f.max(far[at] - r);
            }
        }
    }
    // What was taken away comes in pieces. A piece along an edge never
    // lies further from the shrunk part than a corner of three faces does;
    // one that does is something thin - a rib, a pin, a wall (or, when
    // this is done to the space around the part, a hole or a slot) - and
    // is put back whole.
    let taken = |at: usize, field: &[f32]| before[at] < 0.0 && field[at] >= 0.0;
    let mut seen = vec![false; field.len()];
    let mut piece: Vec<usize> = Vec::new();
    for start in 0..field.len() {
        if seen[start] || !taken(start, field) {
            continue;
        }
        piece.clear();
        piece.push(start);
        seen[start] = true;
        let mut thin = false;
        let mut next = 0;
        while next < piece.len() {
            let at = piece[next];
            next += 1;
            thin |= far[at] > r * corner;
            let (i, j, k) = (at % nx, at / nx % ny, at / (nx * ny));
            let mut visit = |ok: bool, to: usize| {
                if ok && !seen[to] {
                    if taken(to, field) {
                        seen[to] = true;
                        piece.push(to);
                    } else if before[to] < 0.0 && far[to] > reach {
                        // It runs on into something left alone.
                        thin = true;
                    }
                }
            };
            visit(i > 0, at.wrapping_sub(1));
            visit(i + 1 < nx, at + 1);
            visit(j > 0, at.wrapping_sub(nx));
            visit(j + 1 < ny, at + nx);
            visit(k > 0, at.wrapping_sub(nx * ny));
            visit(k + 1 < nz, at + nx * ny);
        }
        if thin {
            // With the nodes right around it, so its surface is exactly
            // where it was.
            for &at in &piece {
                let (i, j, k) = (at % nx, at / nx % ny, at / (nx * ny));
                for dk in k.saturating_sub(1)..=(k + 1).min(nz - 1) {
                    for dj in j.saturating_sub(1)..=(j + 1).min(ny - 1) {
                        for di in i.saturating_sub(1)..=(i + 1).min(nx - 1) {
                            let to = (dk * ny + dj) * nx + di;
                            if !taken(to, field) || seen[to] {
                                field[to] = before[to];
                            }
                        }
                    }
                }
            }
        }
    }
}

const CELL_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

fn surface(field: &[f32], [nx, ny, nz]: [usize; 3], cell: f32, origin: [f32; 3]) -> Mesh {
    let node = |i: usize, j: usize, k: usize| field[(k * ny + j) * nx + i];
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let cell_index = |i: usize, j: usize, k: usize| (k * cy + j) * cx + i;
    let mut vertex_of = vec![u32::MAX; cx * cy * cz];
    let mut mesh = Mesh::default();

    for k in 0..cz {
        for j in 0..cy {
            for i in 0..cx {
                let mut corner = [0.0f32; 8];
                let mut inside = 0;
                for (c, value) in corner.iter_mut().enumerate() {
                    *value = node(i + (c & 1), j + ((c >> 1) & 1), k + (c >> 2));
                    inside += (*value < 0.0) as usize;
                }
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = [0.0f32; 3];
                let mut crossings = 0.0;
                for (a, b) in CELL_EDGES {
                    let (fa, fb) = (corner[a], corner[b]);
                    if (fa < 0.0) == (fb < 0.0) {
                        continue;
                    }
                    let t = fa / (fa - fb);
                    for (axis, total) in sum.iter_mut().enumerate() {
                        let (pa, pb) = (((a >> axis) & 1) as f32, ((b >> axis) & 1) as f32);
                        *total += pa + (pb - pa) * t;
                    }
                    crossings += 1.0;
                }
                let base = [i as f32, j as f32, k as f32];
                let mut p = [0.0f32; 3];
                for axis in 0..3 {
                    p[axis] = origin[axis] + (base[axis] + sum[axis] / crossings) * cell;
                }
                vertex_of[cell_index(i, j, k)] = mesh.vertices.len() as u32;
                mesh.vertices.push(p);
            }
        }
    }

    let mut quad = |cells: [usize; 4], inside_first: bool| {
        let v = cells.map(|c| vertex_of[c]);
        debug_assert!(v.iter().all(|&i| i != u32::MAX));
        let [a, b, c, d] = if inside_first {
            v
        } else {
            [v[3], v[2], v[1], v[0]]
        };
        mesh.triangles.push([a, b, c]);
        mesh.triangles.push([a, c, d]);
    };
    for k in 1..cz {
        for j in 1..cy {
            for i in 1..cx {
                let here = node(i, j, k) < 0.0;
                if here != (node(i + 1, j, k) < 0.0) {
                    quad(
                        [
                            cell_index(i, j - 1, k - 1),
                            cell_index(i, j, k - 1),
                            cell_index(i, j, k),
                            cell_index(i, j - 1, k),
                        ],
                        here,
                    );
                }
                if here != (node(i, j + 1, k) < 0.0) {
                    quad(
                        [
                            cell_index(i - 1, j, k - 1),
                            cell_index(i - 1, j, k),
                            cell_index(i, j, k),
                            cell_index(i, j, k - 1),
                        ],
                        here,
                    );
                }
                if here != (node(i, j, k + 1) < 0.0) {
                    quad(
                        [
                            cell_index(i - 1, j - 1, k),
                            cell_index(i, j - 1, k),
                            cell_index(i, j, k),
                            cell_index(i - 1, j, k),
                        ],
                        here,
                    );
                }
            }
        }
    }
    mesh
}
