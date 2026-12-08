//! Flat drawings as distance functions of two coordinates.

use fidget_core::context::Tree;
use gc_model::{Kind2, Shape2};

/// Distance function of a whole drawing over the coordinates `u` and `v`,
/// and its box as `[u_min, v_min, u_max, v_max]`.
pub fn field(sketch: &[Shape2<f32>], u: &Tree, v: &Tree) -> Result<(Tree, [f32; 4]), String> {
    field_of(sketch, u, v, false)
}

/// The same for a drawing that is turned around the line u = 0. A side of
/// a figure that lies on that line is not a side of the turned part (the
/// material goes on on the other side of the axis), so it does not count.
pub fn field_turned(
    sketch: &[Shape2<f32>],
    u: &Tree,
    v: &Tree,
) -> Result<(Tree, [f32; 4]), String> {
    field_of(sketch, u, v, true)
}

fn field_of(
    sketch: &[Shape2<f32>],
    u: &Tree,
    v: &Tree,
    turned: bool,
) -> Result<(Tree, [f32; 4]), String> {
    let mut solid: Option<Tree> = None;
    let mut holes: Option<Tree> = None;
    let mut bounds: Option<[f32; 4]> = None;
    for shape in sketch {
        let (tree, b) = one(shape, u, v, turned)?;
        if shape.hole {
            holes = Some(match holes {
                Some(h) => h.min(tree),
                None => tree,
            });
        } else {
            solid = Some(match solid {
                Some(s) => s.min(tree),
                None => tree,
            });
            bounds = Some(match bounds {
                Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
                None => b,
            });
        }
    }
    let (Some(solid), Some(bounds)) = (solid, bounds) else {
        return Err("The drawing is empty: add a rectangle, circle or other figure".into());
    };
    Ok(match holes {
        Some(h) => (solid.max(-h), bounds),
        None => (solid, bounds),
    })
}

fn one(
    shape: &Shape2<f32>,
    u: &Tree,
    v: &Tree,
    turned: bool,
) -> Result<(Tree, [f32; 4]), String> {
    match &shape.kind {
        Kind2::Rect { x, y, w, h, r } => {
            if *w <= 0.0 || *h <= 0.0 {
                return Err("A rectangle needs a width and a height above zero".into());
            }
            if *r < 0.0 {
                return Err("The corner radius is negative".into());
            }
            let r = r.min(w.min(*h) / 2.0);
            let b = [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0];
            // Turned and reaching the axis: as wide again on the other side.
            let (x, w) = if turned && b[0] <= 1e-3 && b[2] > 0.0 {
                (&0.0, &(2.0 * b[2]))
            } else {
                (x, w)
            };
            let qx = (u.clone() - *x).abs() - (w / 2.0 - r);
            let qy = (v.clone() - *y).abs() - (h / 2.0 - r);
            let tree = if r < 1e-3 {
                qx.max(qy)
            } else {
                (qx.max(0.0).square() + qy.max(0.0).square()).sqrt() + qx.max(qy).min(0.0) - r
            };
            Ok((tree, b))
        }
        Kind2::Circle { x, y, d } => {
            if *d <= 0.0 {
                return Err("A circle needs a diameter above zero".into());
            }
            let r = d / 2.0;
            let tree = ((u.clone() - *x).square() + (v.clone() - *y).square()).sqrt() - r;
            Ok((tree, [x - r, y - r, x + r, y + r]))
        }
        Kind2::Slot { x1, y1, x2, y2, w } => {
            if *w <= 0.0 {
                return Err("A slot needs a width above zero".into());
            }
            let r = w / 2.0;
            let (bx, by) = (x2 - x1, y2 - y1);
            let len2 = bx * bx + by * by;
            let (px, py) = (u.clone() - *x1, v.clone() - *y1);
            let tree = if len2 < 1e-6 {
                (px.square() + py.square()).sqrt() - r
            } else {
                let along = ((px.clone() * bx + py.clone() * by) / len2).max(0.0).min(1.0);
                ((px - along.clone() * bx).square() + (py - along * by).square()).sqrt() - r
            };
            Ok((
                tree,
                [
                    x1.min(*x2) - r,
                    y1.min(*y2) - r,
                    x1.max(*x2) + r,
                    y1.max(*y2) + r,
                ],
            ))
        }
        Kind2::Ngon { x, y, d, sides } => {
            if *d <= 0.0 {
                return Err("A polygon needs a size above zero".into());
            }
            if !(3..=64).contains(sides) {
                return Err("A polygon has 3 to 64 sides".into());
            }
            let apothem = d / 2.0;
            let (du, dv) = (u.clone() - *x, v.clone() - *y);
            let mut tree: Option<Tree> = None;
            for i in 0..*sides {
                let a = ngon_angle(i, *sides);
                let side = du.clone() * a.cos() + dv.clone() * a.sin() - apothem;
                tree = Some(match tree {
                    Some(t) => t.max(side),
                    None => side,
                });
            }
            let points = outline(shape);
            Ok((tree.expect("at least three sides"), box_of(&points)))
        }
        Kind2::Poly { points } => {
            let triangles = triangulate(points);
            if triangles.is_empty() {
                return Err("An outline needs at least three points that are not in a line".into());
            }
            let mut tree: Option<Tree> = None;
            for [a, b, c] in triangles {
                let mut inside: Option<Tree> = None;
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
                    let len = (ex * ex + ey * ey).sqrt();
                    if len < 1e-6 {
                        continue;
                    }
                    // Outward normal of a counter-clockwise edge.
                    let (nx, ny) = (ey / len, -ex / len);
                    let side = (u.clone() - p[0]) * nx + (v.clone() - p[1]) * ny;
                    inside = Some(match inside {
                        Some(t) => t.max(side),
                        None => side,
                    });
                }
                if let Some(t) = inside {
                    tree = Some(match tree {
                        Some(all) => all.min(t),
                        None => t,
                    });
                }
            }
            // The triangles tell inside from outside, but how deep a point
            // lies they get wrong (zero along every cut between two
            // triangles). The true distance is the one to the nearest
            // side of the outline; hollowing and rounding need it.
            let rough = tree.expect("some triangle");
            let mut nearest: Option<Tree> = None;
            let ring = cleaned(points);
            for i in 0..ring.len() {
                let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
                let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
                let len2 = ex * ex + ey * ey;
                if len2 < 1e-10 || (turned && p[0].abs() < 1e-3 && q[0].abs() < 1e-3) {
                    continue;
                }
                let (wx, wy) = (u.clone() - p[0], v.clone() - p[1]);
                let along = ((wx.clone() * ex + wy.clone() * ey) * (1.0 / len2))
                    .max(0.0)
                    .min(1.0);
                let d2 = (wx - along.clone() * ex).square() + (wy - along * ey).square();
                nearest = Some(match nearest {
                    Some(t) => t.min(d2),
                    None => d2,
                });
            }
            // Right at the outline the root has no slope to mesh with, so
            // there the triangles' own (straight) value is used; it is
            // exact close to a side. The root is kept a hair below it.
            let distance = (nearest.expect("some side") + 1e-4).sqrt() - 0.01;
            // How far: the larger of the two. Which side: the triangles
            // know, as a steep step from -1 inside to +1 outside (the cuts
            // between triangles, where their value is zero, count as inside).
            let side = ((rough.clone() - 1e-5) * 1e7).max(-1.0).min(1.0);
            Ok((rough.abs().max(distance) * side, box_of(points)))
        }
    }
}

/// Direction of the outward normal of side `i`; the first side is the
/// bottom one, so the figure stands on a flat.
fn ngon_angle(i: u32, sides: u32) -> f32 {
    -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / sides as f32
}

fn box_of(points: &[[f32; 2]]) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in points {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    b
}

/// The figure as a closed run of points, for drawing it on screen.
pub fn outline(shape: &Shape2<f32>) -> Vec<[f32; 2]> {
    use std::f32::consts::{FRAC_PI_2, TAU};
    match &shape.kind {
        Kind2::Rect { x, y, w, h, r } => {
            let (hw, hh) = (w.abs() / 2.0, h.abs() / 2.0);
            let r = r.max(0.0).min(hw.min(hh));
            if r < 1e-3 {
                return vec![
                    [x - hw, y - hh],
                    [x + hw, y - hh],
                    [x + hw, y + hh],
                    [x - hw, y + hh],
                ];
            }
            let mut out = Vec::new();
            let corners = [
                (x + hw - r, y + hh - r),
                (x - hw + r, y + hh - r),
                (x - hw + r, y - hh + r),
                (x + hw - r, y - hh + r),
            ];
            for (corner, (cx, cy)) in corners.into_iter().enumerate() {
                for i in 0..=8 {
                    let a = (corner as f32 + i as f32 / 8.0) * FRAC_PI_2;
                    out.push([cx + r * a.cos(), cy + r * a.sin()]);
                }
            }
            out
        }
        Kind2::Circle { x, y, d } => (0..64)
            .map(|i| {
                let a = i as f32 / 64.0 * TAU;
                [x + d.abs() / 2.0 * a.cos(), y + d.abs() / 2.0 * a.sin()]
            })
            .collect(),
        Kind2::Slot { x1, y1, x2, y2, w } => {
            let r = w.abs() / 2.0;
            let along = (y2 - y1).atan2(x2 - x1);
            let mut out = Vec::new();
            for (cx, cy, start) in [(x2, y2, along - FRAC_PI_2), (x1, y1, along + FRAC_PI_2)] {
                for i in 0..=16 {
                    let a = start + i as f32 / 16.0 * std::f32::consts::PI;
                    out.push([cx + r * a.cos(), cy + r * a.sin()]);
                }
            }
            out
        }
        Kind2::Ngon { x, y, d, sides } => {
            let sides = (*sides).clamp(3, 64);
            let half = std::f32::consts::PI / sides as f32;
            let reach = d.abs() / 2.0 / half.cos();
            (0..sides)
                .map(|i| {
                    let a = ngon_angle(i, sides) + half;
                    [x + reach * a.cos(), y + reach * a.sin()]
                })
                .collect()
        }
        Kind2::Poly { points } => points.clone(),
    }
}

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    cross(a, b, p) > 1e-7 && cross(b, c, p) > 1e-7 && cross(c, a, p) > 1e-7
}

/// The outline without points that repeat.
fn cleaned(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut ring: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for &p in points {
        if ring
            .last()
            .is_none_or(|q: &[f32; 2]| (q[0] - p[0]).abs() > 1e-5 || (q[1] - p[1]).abs() > 1e-5)
        {
            ring.push(p);
        }
    }
    while ring.len() > 1 && {
        let (a, b) = (ring[0], ring[ring.len() - 1]);
        (a[0] - b[0]).abs() <= 1e-5 && (a[1] - b[1]).abs() <= 1e-5
    } {
        ring.pop();
    }
    ring
}

/// Cut a closed outline (either direction, not crossing itself) into
/// counter-clockwise triangles.
pub fn triangulate(points: &[[f32; 2]]) -> Vec<[[f32; 2]; 3]> {
    let mut ring = cleaned(points);
    if ring.len() < 3 {
        return Vec::new();
    }
    let area: f32 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area.abs() < 1e-6 {
        return Vec::new();
    }
    if area < 0.0 {
        ring.reverse();
    }
    let mut out = Vec::with_capacity(ring.len() - 2);
    while ring.len() > 3 {
        let n = ring.len();
        let mut ear = None;
        for i in 0..n {
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            if cross(a, b, c) <= 1e-7 {
                continue;
            }
            let blocked = (0..n).any(|j| {
                j != i && j != (i + n - 1) % n && j != (i + 1) % n && in_triangle(ring[j], a, b, c)
            });
            if !blocked {
                ear = Some(i);
                break;
            }
        }
        // A corner that is no ear at all (points in a line, or an outline
        // that crosses itself): drop a point so the loop always ends.
        let i = ear.unwrap_or(0);
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        if ear.is_some() {
            out.push([a, b, c]);
        }
        ring.remove(i);
    }
    if cross(ring[0], ring[1], ring[2]) > 1e-7 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(triangles: &[[[f32; 2]; 3]]) -> f32 {
        triangles
            .iter()
            .map(|[a, b, c]| cross(*a, *b, *c) / 2.0)
            .sum()
    }

    #[test]
    fn an_l_shape_is_cut_into_triangles_of_the_same_area() {
        let l = [
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 10.0],
            [10.0, 10.0],
            [10.0, 40.0],
            [0.0, 40.0],
        ];
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        assert!((area(&t) - 600.0).abs() < 1e-3);
        // Clockwise gives the same.
        let mut back = l;
        back.reverse();
        assert!((area(&triangulate(&back)) - 600.0).abs() < 1e-3);
    }

    #[test]
    fn too_few_points_give_nothing() {
        assert!(triangulate(&[[0.0, 0.0], [1.0, 1.0]]).is_empty());
        assert!(triangulate(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_empty());
    }

    #[test]
    fn a_hexagon_outline_measures_across_the_flats() {
        let hex = Shape2 {
            hole: false,
            kind: Kind2::Ngon {
                x: 0.0,
                y: 0.0,
                d: 10.0,
                sides: 6,
            },
        };
        let b = box_of(&outline(&hex));
        // Stands on a flat: 10 high, wider across the corners.
        assert!((b[3] - b[1] - 10.0).abs() < 1e-3);
        assert!((b[2] - b[0] - 11.547).abs() < 1e-2);
    }
}
