//! Drawings to solid. Each drawing becomes a distance field on a grid, the
//! three are combined, and the surface is taken from where the combined
//! field changes sign (surface nets: one corner per grid cell the surface
//! passes through, which gives a closed mesh without lookup tables).

use crate::{Blueprint, Build, Shape, View};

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
    fn new(shape: &Shape, size: [f32; 2], cell: f32, origin: f32, nx: usize, ny: usize) -> Self {
        // Edges in mm.
        let mut edges: Vec<([f32; 2], [f32; 2])> = Vec::new();
        for outline in &shape.loops {
            let n = outline.len();
            for i in 0..n {
                let (a, b) = (outline[i], outline[(i + 1) % n]);
                edges.push((
                    [a[0] * size[0], a[1] * size[1]],
                    [b[0] * size[0], b[1] * size[1]],
                ));
            }
        }
        let mut data = vec![0.0f32; nx * ny];
        for j in 0..ny {
            let y = origin + j as f32 * cell;
            for i in 0..nx {
                let x = origin + i as f32 * cell;
                let mut best = f32::MAX;
                let mut inside = false;
                for &(a, b) in &edges {
                    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                    let (px, py) = (x - a[0], y - a[1]);
                    let len2 = ex * ex + ey * ey;
                    let t = if len2 > 0.0 {
                        ((px * ex + py * ey) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (dx, dy) = (px - ex * t, py - ey * t);
                    best = best.min(dx * dx + dy * dy);
                    if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * ex {
                        inside = !inside;
                    }
                }
                let d = best.sqrt();
                data[j * nx + i] = if inside { -d } else { d };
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
    (bp.width.max(bp.depth).max(bp.height) / 150.0).clamp(0.15, 4.0)
}

/// Build the solid. `cell` is the grid step in mm (0 picks one); smaller is
/// sharper and slower. The result sits with its corner at the origin:
/// x 0..width, y 0..depth, z 0..height.
pub fn build(bp: &Blueprint, cell: f32) -> Mesh {
    let mut bp = bp.clone();
    bp.sanitize();
    let mut cell = if cell > 0.0 { cell } else { auto_cell(&bp) };
    // Never more than about 8 million grid nodes.
    let count = |cell: f32| -> [usize; 3] {
        [bp.width, bp.depth, bp.height].map(|s| (s / cell).ceil() as usize + 4)
    };
    while count(cell).iter().product::<usize>() > 8_000_000 {
        cell *= 1.15;
    }
    let [nx, ny, nz] = count(cell);
    // Half a step off the part's faces, so no node lies exactly on one.
    let origin = -1.5 * cell;

    let front = Field2::new(&bp.front, bp.view_size(View::Front), cell, origin, nx, nz);
    let field: Vec<f32> = match bp.build {
        Build::Views => {
            let side = Field2::new(&bp.side, bp.view_size(View::Side), cell, origin, ny, nz);
            let top = Field2::new(&bp.top, bp.view_size(View::Top), cell, origin, nx, ny);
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
                    let dy = origin + j as f32 * cell - centre;
                    for i in 0..nx {
                        let dx = origin + i as f32 * cell - centre;
                        let r = (dx * dx + dy * dy).sqrt();
                        field.push(front.sample((centre + r - origin) / cell, k as f32));
                    }
                }
            }
            field
        }
    };
    surface(&field, [nx, ny, nz], cell, origin)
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

fn surface(field: &[f32], [nx, ny, nz]: [usize; 3], cell: f32, origin: f32) -> Mesh {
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
                    p[axis] = origin + (base[axis] + sum[axis] / crossings) * cell;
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
