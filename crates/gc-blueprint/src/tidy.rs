//! Making an outline simpler: fewer points, smoother corners, or replaced
//! by a plain circle, oval or box of the same size.

use crate::Point;

fn area2(o: &[Point]) -> f32 {
    let n = o.len();
    (0..n)
        .map(|i| o[i][0] * o[(i + 1) % n][1] - o[(i + 1) % n][0] * o[i][1])
        .sum()
}

fn bounds(o: &[Point]) -> (Point, Point) {
    o.iter()
        .fold(([f32::MAX; 2], [f32::MIN; 2]), |(mut lo, mut hi), p| {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            (lo, hi)
        })
}

/// Remove the points that matter least until about two thirds are left
/// (never fewer than three). Each point's weight is the area of the
/// triangle it makes with its neighbours.
pub fn fewer_points(outline: &[Point]) -> Vec<Point> {
    let mut o = outline.to_vec();
    let target = ((o.len() * 2).div_ceil(3)).max(3);
    while o.len() > target {
        let n = o.len();
        let weight = |i: usize| {
            let (a, b, c) = (o[(i + n - 1) % n], o[i], o[(i + 1) % n]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
        };
        let least = (0..n)
            .min_by(|&a, &b| weight(a).total_cmp(&weight(b)))
            .unwrap_or(0);
        o.remove(least);
    }
    o
}

/// Round every corner by cutting it (each pass doubles the points, up to
/// about 200).
pub fn smooth(outline: &[Point]) -> Vec<Point> {
    let n = outline.len();
    if !(3..=100).contains(&n) {
        // Already fine-grained: average each point with its neighbours.
        return (0..n)
            .map(|i| {
                let (a, b, c) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
                [
                    0.25 * a[0] + 0.5 * b[0] + 0.25 * c[0],
                    0.25 * a[1] + 0.5 * b[1] + 0.25 * c[1],
                ]
            })
            .collect();
    }
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        out.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
        out.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
    }
    out
}

/// A true circle (in millimetres) with the same middle and area. `size` is
/// the view's width and height in mm.
pub fn circle(outline: &[Point], size: [f32; 2]) -> Vec<Point> {
    let mm: Vec<Point> = outline
        .iter()
        .map(|p| [p[0] * size[0], p[1] * size[1]])
        .collect();
    let (lo, hi) = bounds(&mm);
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let radius = (area2(&mm).abs() / 2.0 / std::f32::consts::PI)
        .sqrt()
        .max(0.2);
    // Made to fit the view, so it stays a true circle.
    circle_at(centre, radius, size)
}

/// An oval that fills the outline's box.
pub fn oval(outline: &[Point]) -> Vec<Point> {
    let (lo, hi) = bounds(outline);
    ring(
        [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
        [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0],
    )
}

/// The outline's box.
pub fn rectangle(outline: &[Point]) -> Vec<Point> {
    let (lo, hi) = bounds(outline);
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

pub(crate) fn ring(centre: Point, radius: Point) -> Vec<Point> {
    let n = 32;
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [
                centre[0] + radius[0] * a.cos(),
                centre[1] + radius[1] * a.sin(),
            ]
        })
        .collect()
}

/// How round an outline is, in mm: 1 for a circle, less for anything else.
pub fn roundness(outline: &[Point], size: [f32; 2]) -> f32 {
    let mm: Vec<Point> = outline
        .iter()
        .map(|p| [p[0] * size[0], p[1] * size[1]])
        .collect();
    let n = mm.len();
    let around: f32 = (0..n)
        .map(|i| {
            ((mm[i][0] - mm[(i + 1) % n][0]).powi(2) + (mm[i][1] - mm[(i + 1) % n][1]).powi(2))
                .sqrt()
        })
        .sum();
    2.0 * std::f32::consts::PI * area2(&mm).abs() / (around * around).max(1e-9)
}

/// If the outline is a circle (in millimetres), its centre and radius in mm.
pub fn as_circle(outline: &[Point], size: [f32; 2]) -> Option<(Point, f32)> {
    let n = outline.len();
    if n < 12 {
        return None;
    }
    let mm: Vec<Point> = outline
        .iter()
        .map(|p| [p[0] * size[0], p[1] * size[1]])
        .collect();
    let centre = [
        mm.iter().map(|p| p[0]).sum::<f32>() / n as f32,
        mm.iter().map(|p| p[1]).sum::<f32>() / n as f32,
    ];
    let radii: Vec<f32> = mm
        .iter()
        .map(|p| ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt())
        .collect();
    let radius = radii.iter().sum::<f32>() / n as f32;
    let off = radii.iter().map(|r| (r - radius).abs()).fold(0.0, f32::max);
    // (A box with small round corners has all its points about as far
    // from its middle too: a circle also fills its round.)
    let filled = area2(&mm).abs() / 2.0 > 0.9 * std::f32::consts::PI * radius * radius;
    (radius > 0.0 && off < radius * 0.01 + 0.005 && filled).then_some((centre, radius))
}

/// A circle with its centre and radius in mm, kept inside the view.
pub fn circle_at(centre: Point, radius: f32, size: [f32; 2]) -> Vec<Point> {
    let radius = radius.clamp(0.25, size[0].min(size[1]) / 2.0);
    let c = [
        centre[0].clamp(radius, size[0] - radius),
        centre[1].clamp(radius, size[1] - radius),
    ];
    ring(c, [radius, radius])
        .into_iter()
        .map(|p| [p[0] / size[0], p[1] / size[1]])
        .collect()
}

/// The plain shapes that can be put into a drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basic {
    Box,
    Rounded,
    Circle,
    Oval,
    Slot,
    Triangle,
    Hexagon,
    Star,
    Gear,
}

impl Basic {
    pub const ALL: [Basic; 9] = [
        Basic::Box,
        Basic::Rounded,
        Basic::Circle,
        Basic::Oval,
        Basic::Slot,
        Basic::Triangle,
        Basic::Hexagon,
        Basic::Star,
        Basic::Gear,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Basic::Box => "Box",
            Basic::Rounded => "Rounded box",
            Basic::Circle => "Circle",
            Basic::Oval => "Oval",
            Basic::Slot => "Slot",
            Basic::Triangle => "Triangle",
            Basic::Hexagon => "Hexagon",
            Basic::Star => "Star",
            Basic::Gear => "Gear",
        }
    }

    /// Width and height of a new one, in a view of `size` mm.
    pub fn first_size(self, size: [f32; 2]) -> [f32; 2] {
        let s = (size[0].min(size[1]) * 0.4).max(0.5);
        match self {
            Basic::Oval | Basic::Slot => [(s * 2.0).min(size[0] * 0.6), s * 0.8],
            Basic::Box | Basic::Rounded => [(s * 1.5).min(size[0] * 0.6), s],
            _ => [s, s],
        }
    }
}

/// A plain shape that fills the box `lo`..`hi` (mm), as an outline in a
/// view of `size` mm. The box is moved and shrunk to lie inside the view.
pub fn basic(kind: Basic, lo: Point, hi: Point, size: [f32; 2]) -> Vec<Point> {
    let mut half = [0.0; 2];
    let mut c = [0.0; 2];
    for k in 0..2 {
        half[k] = ((hi[k] - lo[k]) / 2.0).clamp(0.1, size[k] / 2.0);
        c[k] = ((lo[k] + hi[k]) / 2.0).clamp(half[k], size[k] - half[k]);
    }
    let around = |n: usize, start: f32, radius: &dyn Fn(usize) -> f32| -> Vec<Point> {
        (0..n)
            .map(|i| {
                let a = start + i as f32 / n as f32 * std::f32::consts::TAU;
                [a.cos() * radius(i), a.sin() * radius(i)]
            })
            .collect()
    };
    // A box with its corners rounded by `r` mm.
    let rounded = |r: f32| -> Vec<Point> {
        let r = r.min(half[0]).min(half[1]);
        let per_corner = 8;
        let mut o = Vec::new();
        for (corner, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .into_iter()
            .enumerate()
        {
            for i in 0..=per_corner {
                let a = (corner as f32 + i as f32 / per_corner as f32)
                    * std::f32::consts::FRAC_PI_2;
                o.push([
                    c[0] + sx * (half[0] - r) + r * a.cos(),
                    c[1] + sy * (half[1] - r) + r * a.sin(),
                ]);
            }
        }
        o
    };
    // Points on a unit circle, stretched to fill the box.
    let fill = |unit: Vec<Point>| -> Vec<Point> {
        let (ulo, uhi) = bounds(&unit);
        unit.iter()
            .map(|p| {
                [
                    c[0] - half[0] + (p[0] - ulo[0]) / (uhi[0] - ulo[0]) * 2.0 * half[0],
                    c[1] - half[1] + (p[1] - ulo[1]) / (uhi[1] - ulo[1]) * 2.0 * half[1],
                ]
            })
            .collect()
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    let mm = match kind {
        Basic::Box => vec![
            [c[0] - half[0], c[1] - half[1]],
            [c[0] + half[0], c[1] - half[1]],
            [c[0] + half[0], c[1] + half[1]],
            [c[0] - half[0], c[1] + half[1]],
        ],
        Basic::Rounded => rounded(half[0].min(half[1]) * 0.4),
        Basic::Slot => rounded(half[0].min(half[1])),
        Basic::Circle => return circle_at(c, half[0].min(half[1]), size),
        Basic::Oval => ring(c, half),
        Basic::Triangle => fill(around(3, quarter, &|_| 1.0)),
        Basic::Hexagon => fill(around(6, 0.0, &|_| 1.0)),
        Basic::Gear => {
            // Teeth about 2.5 mm apart on the rim, at least eight of them;
            // each is narrower at its tip than at its root.
            fill(gear(half[0].min(half[1])))
        }
        Basic::Star => fill(around(10, quarter, &|i| if i % 2 == 0 { 1.0 } else { 0.45 })),
    };
    mm.into_iter()
        .map(|p| {
            [
                (p[0] / size[0]).clamp(0.0, 1.0),
                (p[1] / size[1]).clamp(0.0, 1.0),
            ]
        })
        .collect()
}

/// A gear wheel `outer` mm in radius, around the origin. The teeth are
/// real gear teeth (involute, 20 degrees) of about module 2, so two of
/// these roll on each other; a small wheel gets finer teeth, never fewer
/// than ten.
pub fn gear(outer: f32) -> Vec<Point> {
    let teeth = ((outer - 2.0).round() as usize).clamp(10, 90) as f32;
    // The tips stand one module outside the pitch circle.
    let pitch = outer / (1.0 + 2.0 / teeth);
    let module = 2.0 * pitch / teeth;
    let base = pitch * 20.0f32.to_radians().cos();
    let root = (pitch - 1.25 * module).max(outer * 0.3);
    let involute = |radius: f32| {
        let a = (base / radius).clamp(-1.0, 1.0).acos();
        a.tan() - a
    };
    // Half the tooth's angle at a radius: it gets thinner outwards.
    let half_at = |radius: f32| {
        std::f32::consts::PI / (2.0 * teeth) + involute(pitch) - involute(radius.max(base))
    };
    let from = base.max(root);
    let flank: Vec<(f32, f32)> = (0..=5)
        .map(|i| from + (outer - from) * i as f32 / 5.0)
        .map(|radius| (radius, half_at(radius).max(0.0)))
        .collect();
    let mut points = Vec::new();
    for t in 0..teeth as usize {
        let middle = t as f32 / teeth * std::f32::consts::TAU;
        let mut add = |radius: f32, angle: f32| {
            points.push([(middle + angle).cos() * radius, (middle + angle).sin() * radius]);
        };
        if root < from {
            add(root, -flank[0].1);
        }
        for &(radius, half) in &flank {
            add(radius, -half);
        }
        for &(radius, half) in flank.iter().rev() {
            add(radius, half);
        }
        if root < from {
            add(root, flank[0].1);
        }
    }
    points
}

/// Whether the outline is an oval: every point lies on the ellipse that
/// fills its box.
pub fn is_oval(outline: &[Point], size: [f32; 2]) -> bool {
    if outline.len() < 12 {
        return false;
    }
    let (lo, hi) = box_mm(outline, size);
    let (a, b) = ((hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0);
    if a < 0.05 || b < 0.05 {
        return false;
    }
    outline.iter().all(|p| {
        let x = (p[0] * size[0] - lo[0] - a) / a;
        let y = (p[1] * size[1] - lo[1] - b) / b;
        ((x * x + y * y).sqrt() - 1.0).abs() < 0.02
    })
}

/// The outline's box in mm, in a view of `size` mm.
pub fn box_mm(outline: &[Point], size: [f32; 2]) -> (Point, Point) {
    let (lo, hi) = bounds(outline);
    (
        [lo[0] * size[0], lo[1] * size[1]],
        [hi[0] * size[0], hi[1] * size[1]],
    )
}

/// The outline stretched to `width` x `height` mm around its middle
/// (true circles stay circles of the smaller size), kept inside the view.
pub fn resized(outline: &[Point], width: f32, height: f32, size: [f32; 2]) -> Vec<Point> {
    let (lo, hi) = box_mm(outline, size);
    let (w0, h0) = ((hi[0] - lo[0]).max(1e-3), (hi[1] - lo[1]).max(1e-3));
    let (w, h) = (width.clamp(0.2, size[0]), height.clamp(0.2, size[1]));
    let mut c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    c[0] = c[0].clamp(w / 2.0, size[0] - w / 2.0);
    c[1] = c[1].clamp(h / 2.0, size[1] - h / 2.0);
    let c0 = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    // The corners move; how round they are stays.
    let mut nodes = crate::corners::nodes(outline, size);
    for node in &mut nodes {
        node.at = [
            c[0] + (node.at[0] - c0[0]) * w / w0,
            c[1] + (node.at[1] - c0[1]) * h / h0,
        ];
    }
    crate::corners::outline(&nodes, size)
}

/// `points` of a drawing, given instead in the box around `outline`
/// (0..1 across and up that box), so that they follow it around.
pub fn within(points: &[Point], outline: &[Point], size: [f32; 2]) -> Vec<Point> {
    let (lo, hi) = box_mm(outline, size);
    let span = [(hi[0] - lo[0]).max(1e-3), (hi[1] - lo[1]).max(1e-3)];
    points
        .iter()
        .map(|p| [(p[0] * size[0] - lo[0]) / span[0], (p[1] * size[1] - lo[1]) / span[1]])
        .collect()
}

/// The other way: points given in the box around `outline`, in the drawing.
pub fn placed(points: &[Point], outline: &[Point], size: [f32; 2]) -> Vec<Point> {
    let (lo, hi) = box_mm(outline, size);
    points
        .iter()
        .map(|p| {
            // (Not kept inside the drawing: a top wider than its shape
            // may reach past the edge of the part.)
            [
                (lo[0] + p[0] * (hi[0] - lo[0])) / size[0],
                (lo[1] + p[1] * (hi[1] - lo[1])) / size[1],
            ]
        })
        .collect()
}

/// The outline turned `degrees` anticlockwise around its middle (in mm,
/// so it keeps its shape), kept inside the view.
pub fn turned(outline: &[Point], degrees: f32, size: [f32; 2]) -> Vec<Point> {
    let (lo, hi) = box_mm(outline, size);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let (sin, cos) = degrees.to_radians().sin_cos();
    outline
        .iter()
        .map(|p| {
            let (x, y) = (p[0] * size[0] - c[0], p[1] * size[1] - c[1]);
            [
                ((c[0] + x * cos - y * sin) / size[0]).clamp(0.0, 1.0),
                ((c[1] + x * sin + y * cos) / size[1]).clamp(0.0, 1.0),
            ]
        })
        .collect()
}

/// The outline turned a quarter (anticlockwise for +1) around its middle,
/// in mm. None when it would not fit the view.
pub fn quarter_turn(outline: &[Point], quarters: i32, size: [f32; 2]) -> Option<Vec<Point>> {
    let (lo, hi) = box_mm(outline, size);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let (hw, hh) = ((hi[1] - lo[1]) / 2.0, (hi[0] - lo[0]) / 2.0);
    if hw * 2.0 > size[0] || hh * 2.0 > size[1] {
        return None;
    }
    let shift = [
        c[0].clamp(hw, size[0] - hw) - c[0],
        c[1].clamp(hh, size[1] - hh) - c[1],
    ];
    let sign = if quarters >= 0 { 1.0 } else { -1.0 };
    Some(
        outline
            .iter()
            .map(|p| {
                let (dx, dy) = (p[0] * size[0] - c[0], p[1] * size[1] - c[1]);
                let (x, y) = (c[0] - sign * dy + shift[0], c[1] + sign * dx + shift[1]);
                [(x / size[0]).clamp(0.0, 1.0), (y / size[1]).clamp(0.0, 1.0)]
            })
            .collect(),
    )
}

#[cfg(test)]
mod circle_fit {
    use super::*;

    /// In a thin drawing a circle is made smaller, not squashed.
    #[test]
    fn a_circle_in_a_thin_view_stays_round() {
        let size = [60.0, 3.0];
        let made = circle(&[[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]], size);
        let (_, r) = as_circle(&made, size).expect("still a circle");
        assert!(r <= 1.5 + 1e-3);
    }

    /// Every plain shape fills the box it was asked for and stays inside
    /// the view.
    #[test]
    fn plain_shapes_fill_their_box() {
        let size = [60.0, 40.0];
        for kind in Basic::ALL {
            let made = basic(kind, [10.0, 10.0], [30.0, 20.0], size);
            assert!(made.len() >= 3, "{kind:?}");
            let (lo, hi) = box_mm(&made, size);
            if kind == Basic::Circle {
                assert!(as_circle(&made, size).is_some());
                continue;
            }
            for (got, want) in [(lo[0], 10.0), (lo[1], 10.0), (hi[0], 30.0), (hi[1], 20.0)] {
                assert!((got - want).abs() < 0.3, "{kind:?}: {got} is not {want}");
            }
        }
        // Too large for the view: shrunk, never outside it.
        let made = basic(Basic::Star, [-50.0, -50.0], [500.0, 500.0], size);
        assert!(made.iter().all(|p| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1])));
    }

    #[test]
    fn an_outline_is_resized_and_turned() {
        let size = [60.0, 40.0];
        let slot = basic(Basic::Slot, [10.0, 10.0], [30.0, 20.0], size);
        let wide = resized(&slot, 40.0, 10.0, size);
        let (lo, hi) = box_mm(&wide, size);
        assert!((hi[0] - lo[0] - 40.0).abs() < 0.01 && (hi[1] - lo[1] - 10.0).abs() < 0.01);
        let up = quarter_turn(&slot, 1, size).unwrap();
        let (lo, hi) = box_mm(&up, size);
        assert!((hi[0] - lo[0] - 10.0).abs() < 0.01 && (hi[1] - lo[1] - 20.0).abs() < 0.01);
        assert!(quarter_turn(&basic(Basic::Box, [0.0, 10.0], [60.0, 20.0], size), 1, size).is_none());
    }
}
