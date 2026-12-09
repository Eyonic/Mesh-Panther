//! Outlines made from other outlines: two joined into one, one cut out
//! of the other, what two have in common, and an outline grown or shrunk
//! all round. Worked out on a fine grid of the drawing (about 1/1800 of
//! the shapes' size), then walked around and straightened.

use crate::{trace, Point};

/// What to make of two outlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Everything inside either.
    Join,
    /// The first without what the second covers.
    Cut,
    /// Only what is inside both.
    Common,
}

struct Grid {
    low: [f32; 2],
    px: f32,
    w: usize,
    h: usize,
}

impl Grid {
    /// A grid around these outlines (in mm), with `margin` mm to spare.
    fn around(outlines: &[&[Point]], margin: f32) -> Grid {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in outlines.iter().flat_map(|o| o.iter()) {
            for k in 0..2 {
                (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
            }
        }
        let px = ((high[0] - low[0]).max(high[1] - low[1]) / 1800.0).max(0.004);
        let low = [low[0] - margin - 2.0 * px, low[1] - margin - 2.0 * px];
        Grid {
            low,
            px,
            w: ((high[0] + margin - low[0]) / px).ceil() as usize + 3,
            h: ((high[1] + margin - low[1]) / px).ceil() as usize + 3,
        }
    }

    /// Which squares have their middle inside the outline.
    fn fill(&self, outline: &[Point]) -> Vec<bool> {
        let mut mask = vec![false; self.w * self.h];
        let n = outline.len();
        let mut across: Vec<f32> = Vec::new();
        for y in 0..self.h {
            let at = self.low[1] + (y as f32 + 0.5) * self.px;
            across.clear();
            for i in 0..n {
                let (a, b) = (outline[i], outline[(i + 1) % n]);
                if (a[1] <= at) != (b[1] <= at) {
                    across.push((a[0] + (b[0] - a[0]) * (at - a[1]) / (b[1] - a[1]) - self.low[0]) / self.px);
                }
            }
            across.sort_by(f32::total_cmp);
            for pair in across.chunks_exact(2) {
                let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
                let to = ((pair[1] - 0.5).floor() as isize).min(self.w as isize - 1);
                for x in from as isize..=to {
                    mask[y * self.w + x as usize] = true;
                }
            }
        }
        mask
    }

    /// The outlines of a mask in mm, the biggest first; holes inside a
    /// piece are cut into it (a cut of no width), so each piece is one line.
    /// `fine`: how far (in mm) the line may stray from the squares' edge.
    fn pieces(&self, mask: &[bool], fine: f32) -> Vec<Vec<Point>> {
        let stray = (fine / self.px).max(0.6);
        let area = |p: &[Point]| -> f32 {
            (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f32>() / 2.0
        };
        let mut loops: Vec<Vec<Point>> = trace::outlines(mask, self.w, self.h)
            .iter()
            .map(|o| {
                trace::simplify(o, stray)
                    .into_iter()
                    .map(|q| [self.low[0] + q[0] * self.px, self.low[1] + q[1] * self.px])
                    .collect::<Vec<Point>>()
            })
            .filter(|o| o.len() >= 3)
            .collect();
        loops.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
        let Some(way) = loops.first().map(|l| area(l) > 0.0) else {
            return Vec::new();
        };
        let holes: Vec<Vec<Point>> = loops.extract_if(.., |l| (area(l) > 0.0) != way).collect();
        for hole in holes {
            if let Some(outer) = loops.iter_mut().find(|l| crate::Shape { loops: vec![l.to_vec()] }.contains(hole[0])) {
                *outer = crate::text::join(outer, &hole);
            }
        }
        loops
    }
}

/// Two outlines (in mm) made into one or more: the pieces, biggest first.
pub fn combined(a: &[Point], b: &[Point], how: How) -> Vec<Vec<Point>> {
    let grid = Grid::around(&[a, b], 0.0);
    let (ma, mb) = (grid.fill(a), grid.fill(b));
    let mask: Vec<bool> = ma
        .iter()
        .zip(&mb)
        .map(|(a, b)| match how {
            How::Join => *a || *b,
            How::Cut => *a && !*b,
            How::Common => *a && *b,
        })
        .collect();
    // The corners the answer can have are known exactly: those of the two
    // outlines, and where their sides cross. Each corner found on the grid
    // is put on the one it stands for, so sizes stay whole.
    let mut known: Vec<Point> = a.iter().chain(b.iter()).copied().collect();
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        for j in 0..b.len() {
            let (r, t) = (b[j], b[(j + 1) % b.len()]);
            let (d, e) = ([q[0] - p[0], q[1] - p[1]], [t[0] - r[0], t[1] - r[1]]);
            let cross = d[0] * e[1] - d[1] * e[0];
            if cross.abs() < 1e-9 {
                continue;
            }
            let u = ((r[0] - p[0]) * e[1] - (r[1] - p[1]) * e[0]) / cross;
            let v = ((r[0] - p[0]) * d[1] - (r[1] - p[1]) * d[0]) / cross;
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                known.push([p[0] + d[0] * u, p[1] + d[1] * u]);
            }
        }
    }
    let near = (2.5 * grid.px).powi(2);
    let mut pieces = grid.pieces(&mask, 0.0);
    for piece in &mut pieces {
        for p in piece.iter_mut() {
            let best = known.iter().map(|k| ((k[0] - p[0]).powi(2) + (k[1] - p[1]).powi(2), k)).min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((d, k)) = best {
                if d <= near {
                    *p = *k;
                }
            }
        }
        piece.dedup();
        while piece.len() > 3 && piece.first() == piece.last() {
            piece.pop();
        }
        straighten(piece, 0.5 * grid.px);
    }
    pieces.retain(|p| p.len() >= 3);
    pieces
}

/// Points that stand less than `stray` mm off the line between their
/// neighbours go: a straight side is two points, a curve a few dozen.
fn straighten(piece: &mut Vec<Point>, stray: f32) {
    let mut i = 0;
    let mut quiet = 0;
    while piece.len() > 3 && quiet < piece.len() {
        let n = piece.len();
        i %= n;
        let (p, q, r) = (piece[(i + n - 1) % n], piece[i], piece[(i + 1) % n]);
        let lean = (q[0] - p[0]) * (r[1] - q[1]) - (q[1] - p[1]) * (r[0] - q[0]);
        let ahead = (q[0] - p[0]) * (r[0] - q[0]) + (q[1] - p[1]) * (r[1] - q[1]);
        let long = ((r[0] - p[0]).powi(2) + (r[1] - p[1]).powi(2)).sqrt().max(1e-6);
        if lean.abs() / long < stray && ahead > 0.0 {
            piece.remove(i);
            quiet = 0;
        } else {
            i += 1;
            quiet += 1;
        }
    }
}

/// For every square: how far (in squares, squared) the nearest square
/// that is `what` lies. (Felzenszwalb and Huttenlocher, row then column.)
fn far_from(mask: &[bool], w: usize, h: usize, what: bool) -> Vec<f32> {
    const NEVER: f32 = 1.0e12;
    fn along(values: &[f32], out: &mut [f32], v: &mut [usize], z: &mut [f32]) {
        let n = values.len();
        let mut k = 0;
        v[0] = 0;
        (z[0], z[1]) = (-NEVER, NEVER);
        for q in 1..n {
            loop {
                let p = v[k];
                let s = ((values[q] + (q * q) as f32) - (values[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
                if s <= z[k] && k > 0 {
                    k -= 1;
                } else {
                    k += 1;
                    v[k] = q;
                    z[k] = s;
                    z[k + 1] = NEVER;
                    break;
                }
            }
        }
        k = 0;
        for (q, o) in out.iter_mut().enumerate() {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            *o = (q as f32 - p as f32).powi(2) + values[p];
        }
    }
    let most = w.max(h);
    let (mut v, mut z) = (vec![0usize; most], vec![0.0f32; most + 1]);
    let mut field: Vec<f32> = mask.iter().map(|m| if *m == what { 0.0 } else { NEVER }).collect();
    let (mut line, mut out) = (vec![0.0f32; most], vec![0.0f32; most]);
    for y in 0..h {
        line[..w].copy_from_slice(&field[y * w..(y + 1) * w]);
        along(&line[..w], &mut out[..w], &mut v, &mut z);
        field[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    for x in 0..w {
        for y in 0..h {
            line[y] = field[y * w + x];
        }
        along(&line[..h], &mut out[..h], &mut v, &mut z);
        for y in 0..h {
            field[y * w + x] = out[y];
        }
    }
    field
}

/// An outline (in mm) grown by `by` mm all round (shrunk when negative),
/// its outer corners rounded by as much. The pieces, biggest first: a
/// shape shrunk too far falls apart or is gone.
pub fn grown(outline: &[Point], by: f32) -> Vec<Vec<Point>> {
    let grid = Grid::around(&[outline], by.max(0.0));
    let mask = grid.fill(outline);
    let reach = (by.abs() / grid.px).powi(2);
    let grown: Vec<bool> = if by >= 0.0 {
        far_from(&mask, grid.w, grid.h, true).iter().map(|d| *d <= reach).collect()
    } else {
        far_from(&mask, grid.w, grid.h, false).iter().map(|d| *d > reach).collect()
    };
    // (Round corners of a few dozen points, not thousands.)
    let mut pieces = grid.pieces(&grown, 0.008);
    for piece in &mut pieces {
        straighten(piece, 0.012_f32.max(1.3 * grid.px));
    }
    // One piece is exactly `by` wider on every side than it was.
    if let [piece] = pieces.as_mut_slice() {
        let span = |o: &[Point], k: usize| o.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[k]), h.max(p[k])));
        for k in 0..2 {
            let ((was_low, was_high), (low, high)) = (span(outline, k), span(piece, k));
            let (want_low, want_high) = (was_low - by, was_high + by);
            if high - low > 1e-4 && want_high > want_low {
                let scale = (want_high - want_low) / (high - low);
                for p in piece.iter_mut() {
                    p[k] = want_low + (p[k] - low) * scale;
                }
            }
        }
    }
    pieces
}
