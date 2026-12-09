//! Filling a shape with straight lines side by side.

use crate::{Shapes, P};

/// Lines `room` mm apart at an angle, cut off at the edge of the shape,
/// joined end to end where the next one begins right beside the last.
pub fn lines(shapes: &Shapes, room: f64, angle: f64) -> Vec<Vec<P>> {
    if shapes.is_empty() || room <= 0.0 {
        return Vec::new();
    }
    // Turned so the lines run level; turned back at the end.
    let (sin, cos) = angle.sin_cos();
    let turn = |p: P| [p[0] * cos + p[1] * sin, -p[0] * sin + p[1] * cos];
    let back = |p: P| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
    let mut edges: Vec<(P, P)> = Vec::new();
    for contour in shapes.iter().flatten() {
        for i in 0..contour.len() {
            let (a, b) = (turn(contour[i]), turn(contour[(i + 1) % contour.len()]));
            if a[1] != b[1] {
                edges.push(if a[1] < b[1] { (a, b) } else { (b, a) });
            }
        }
    }
    if edges.is_empty() {
        return Vec::new();
    }
    let lo = edges.iter().map(|e| e.0[1]).fold(f64::MAX, f64::min);
    let hi = edges.iter().map(|e| e.1[1]).fold(f64::MIN, f64::max);
    // (Rows at whole steps from zero, so the lines of the layers above
    // lie right over these.)
    let first = (lo / room).ceil() as i64;
    let last = (hi / room).floor() as i64;
    edges.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    let mut rows: Vec<Vec<(f64, f64, bool)>> = Vec::new();
    let mut from = 0;
    let mut live: Vec<(P, P)> = Vec::new();
    for row in first..=last {
        let y = row as f64 * room + room * 1e-4;
        while from < edges.len() && edges[from].0[1] <= y {
            live.push(edges[from]);
            from += 1;
        }
        live.retain(|e| e.1[1] > y);
        let mut xs: Vec<f64> = live.iter().map(|(a, b)| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])).collect();
        xs.sort_by(f64::total_cmp);
        rows.push(xs.chunks_exact(2).filter(|x| x[1] - x[0] > room * 0.3).map(|x| (x[0], x[1], false)).collect());
    }
    // Walk the rows back and forth: from the end of a line to the nearest
    // end in the next row, as long as that is right beside it.
    let mut out: Vec<Vec<P>> = Vec::new();
    for start in 0..rows.len() {
        for piece in 0..rows[start].len() {
            if rows[start][piece].2 {
                continue;
            }
            rows[start][piece].2 = true;
            let (a, b, _) = rows[start][piece];
            let y = |row: usize| (first + row as i64) as f64 * room;
            let mut run = vec![[a, y(start)], [b, y(start)]];
            let (mut row, mut x) = (start, b);
            while row + 1 < rows.len() {
                let near = rows[row + 1]
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| !p.2)
                    .map(|(n, p)| (n, (p.0 - x).abs().min((p.1 - x).abs())))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let Some((n, away)) = near.filter(|n| n.1 <= room * 2.0) else {
                    break;
                };
                let _ = away;
                let p = &mut rows[row + 1][n];
                p.2 = true;
                let (near_end, far_end) = if (p.0 - x).abs() <= (p.1 - x).abs() { (p.0, p.1) } else { (p.1, p.0) };
                run.push([near_end, y(row + 1)]);
                run.push([far_end, y(row + 1)]);
                (row, x) = (row + 1, far_end);
            }
            out.push(run.into_iter().map(back).collect());
        }
    }
    out
}
