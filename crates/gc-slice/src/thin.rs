//! The lines down the middle of thin shapes: a wall too thin for a line
//! on each side gets one line, as wide as the wall is there.
//!
//! The shape is drawn on a fine grid and thinned from all sides at once
//! until a line one cell wide is left: its spine. That works for any
//! shape, also one that forks, runs round or changes in width.

use crate::{Shapes, P};

/// The size of a cell of the grid, in mm.
const CELL: f64 = 0.05;
/// A shape that would take more cells than this is left alone.
const MOST: usize = 30_000_000;

/// The spines of thin shapes: of each line its points, whether it runs
/// round, and how wide the shape is along it. A line is cut where the
/// width changes, so each piece has one width. `None` if a shape is too
/// big for the grid.
pub fn spines(strips: &Shapes) -> Option<Vec<(Vec<P>, bool, f64)>> {
    let mut out = Vec::new();
    for shape in strips {
        out.extend(spines_of(shape)?);
    }
    Some(out)
}

fn spines_of(shape: &[Vec<P>]) -> Option<Vec<(Vec<P>, bool, f64)>> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in shape.iter().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if lo[0] > hi[0] {
        return Some(Vec::new());
    }
    // (Two empty cells all round, so every cell looked at has neighbours.)
    let wide = ((hi[0] - lo[0]) / CELL).ceil() as usize + 5;
    let high = ((hi[1] - lo[1]) / CELL).ceil() as usize + 5;
    if wide.checked_mul(high).is_none_or(|cells| cells > MOST) {
        return None;
    }
    let place = |x: usize, y: usize| -> P { [lo[0] + (x as f64 - 1.5) * CELL, lo[1] + (y as f64 - 1.5) * CELL] };
    let mut grid = vec![0u8; wide * high];
    let mut cells: Vec<usize> = Vec::new();
    let edges: Vec<(P, P)> = shape.iter().flat_map(|c| (0..c.len()).map(move |k| (c[k], c[(k + 1) % c.len()]))).collect();
    // Row by row: the cells whose middle lies in the shape.
    let mut by_row: Vec<Vec<f64>> = vec![Vec::new(); high];
    for (a, b) in &edges {
        let (a, b) = if a[1] <= b[1] { (a, b) } else { (b, a) };
        if a[1] == b[1] {
            continue;
        }
        let first = (((a[1] - lo[1]) / CELL + 1.5).ceil() as usize).max(2);
        let last = (((b[1] - lo[1]) / CELL + 1.5).ceil() as usize).min(high - 2);
        for y in first..last {
            let at = place(0, y)[1];
            if at >= a[1] && at < b[1] {
                by_row[y].push(a[0] + (b[0] - a[0]) * (at - a[1]) / (b[1] - a[1]));
            }
        }
    }
    for (y, row) in by_row.iter_mut().enumerate() {
        row.sort_by(|a, b| a.total_cmp(b));
        for pair in row.chunks_exact(2) {
            let first = (((pair[0] - lo[0]) / CELL + 1.5).ceil() as usize).max(2);
            let last = (((pair[1] - lo[0]) / CELL + 1.5).ceil() as usize).min(wide - 2);
            for x in first..last {
                grid[y * wide + x] = 1;
                cells.push(y * wide + x);
            }
        }
    }
    if cells.is_empty() {
        return Some(Vec::new());
    }
    // Thinned (the way of Zhang and Suen): a cell on the edge goes when
    // taking it away neither breaks the shape in two nor shortens a line.
    let around = [-(wide as isize), 1 - wide as isize, 1, wide as isize + 1, wide as isize, wide as isize - 1, -1, -(wide as isize) - 1];
    loop {
        let mut any = false;
        for pass in 0..2 {
            let mut goes = Vec::new();
            for &c in &cells {
                let p: [u8; 8] = std::array::from_fn(|k| grid[(c as isize + around[k]) as usize]);
                let count: u8 = p.iter().sum();
                if !(2..=6).contains(&count) {
                    continue;
                }
                let turns = (0..8).filter(|&k| p[k] == 0 && p[(k + 1) % 8] == 1).count();
                let free = if pass == 0 { p[0] * p[2] * p[4] == 0 && p[2] * p[4] * p[6] == 0 } else { p[0] * p[2] * p[6] == 0 && p[0] * p[4] * p[6] == 0 };
                if turns == 1 && free {
                    goes.push(c);
                }
            }
            any |= !goes.is_empty();
            for c in goes {
                grid[c] = 0;
            }
            cells.retain(|&c| grid[c] == 1);
        }
        if !any {
            break;
        }
    }
    // Walked along, cell by cell: first from the loose ends, then what is
    // left (side branches, and lines that run round).
    let point = |c: usize| place(c % wide, c / wide);
    let next_of = |grid: &[u8], c: usize| -> Option<usize> {
        // (Straight neighbours before slanting ones, so no cell of a
        // corner is skipped.)
        [0, 2, 4, 6, 1, 3, 5, 7].iter().map(|&k| (c as isize + around[k]) as usize).find(|&n| grid[n] == 1)
    };
    let seen_near = |grid: &[u8], c: usize, not: &[usize]| -> Option<usize> {
        [0, 2, 4, 6, 1, 3, 5, 7].iter().map(|&k| (c as isize + around[k]) as usize).find(|&n| grid[n] == 2 && !not.contains(&n))
    };
    let ends: Vec<usize> = cells.iter().copied().filter(|&c| around.iter().filter(|&&d| grid[(c as isize + d) as usize] == 1).count() == 1).collect();
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for start in ends.into_iter().chain(cells.iter().copied()) {
        if grid[start] != 1 {
            continue;
        }
        let mut run = Vec::new();
        // (A branch begins at the line it comes off.)
        if let Some(from) = seen_near(&grid, start, &[]) {
            run.push(from);
        }
        let mut at = start;
        loop {
            grid[at] = 2;
            run.push(at);
            match next_of(&grid, at) {
                Some(next) => at = next,
                None => break,
            }
        }
        // (And ends at the line it runs into, or at its own beginning.)
        let tail = &run[run.len().saturating_sub(4)..];
        if let Some(into) = seen_near(&grid, at, tail) {
            run.push(into);
        }
        runs.push(run);
    }
    // How wide the shape is at a place: twice as far as its nearest edge.
    let width_at = |p: P| -> f64 {
        let mut near = f64::MAX;
        for (a, b) in &edges {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let long = dx * dx + dy * dy;
            let t = if long > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
            near = near.min((p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy));
        }
        near * 2.0
    };
    let mut out = Vec::new();
    for run in runs {
        let round = run.len() > 8 && run[0] == run[run.len() - 1];
        let points: Vec<P> = run.iter().map(|&c| point(c)).collect();
        // Measured every few cells; a new piece where the width has
        // changed by a fifth.
        const EVERY: usize = 6;
        let widths: Vec<f64> = points.iter().step_by(EVERY).map(|&p| width_at(p)).collect();
        let mut pieces: Vec<(usize, usize, f64)> = Vec::new();
        let (mut from, mut sum, mut count) = (0usize, 0.0, 0usize);
        for (k, &width) in widths.iter().enumerate() {
            let mean = if count > 0 { sum / count as f64 } else { width };
            if count >= 2 && (width - mean).abs() > mean * 0.2 {
                pieces.push((from, k * EVERY, mean));
                (from, sum, count) = (k * EVERY, 0.0, 0);
            }
            sum += width;
            count += 1;
        }
        if count > 0 {
            pieces.push((from, points.len() - 1, sum / count as f64));
        }
        // (A piece too short to be a line by itself goes with the one
        // beside it.)
        let mut k = 0;
        while pieces.len() > 1 && k < pieces.len() {
            let (from, to, width) = pieces[k];
            if ((to - from) as f64) * CELL < width.max(0.6) {
                if k > 0 {
                    pieces[k - 1].1 = to;
                } else {
                    pieces[1].0 = from;
                }
                pieces.remove(k);
            } else {
                k += 1;
            }
        }
        let whole = pieces.len() == 1;
        for (from, to, width) in pieces {
            if to <= from {
                continue;
            }
            let mut line = smooth(&points[from..=to]);
            let long: f64 = line.windows(2).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum();
            // (A stub shorter than it is wide is no line.)
            if long < width.max(0.5) {
                continue;
            }
            let closed = round && whole && line.len() > 3;
            if closed {
                line.pop();
            }
            out.push((line, closed, width));
        }
    }
    Some(out)
}

/// The steps of the grid taken out of a line: only the points that lie
/// more than a cell off the straight line between the others are kept.
fn smooth(points: &[P]) -> Vec<P> {
    fn keep(points: &[P], from: usize, to: usize, out: &mut Vec<P>) {
        let (a, b) = (points[from], points[to]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        let (mut far, mut most) = (from, CELL * 0.9);
        for k in from + 1..to {
            let off = if long > 1e-9 { ((points[k][0] - a[0]) * dy - (points[k][1] - a[1]) * dx).abs() / long } else { (points[k][0] - a[0]).hypot(points[k][1] - a[1]) };
            if off > most {
                (far, most) = (k, off);
            }
        }
        if far != from {
            keep(points, from, far, out);
            out.push(points[far]);
            keep(points, far, to, out);
        }
    }
    if points.len() < 3 {
        return points.to_vec();
    }
    // (A line that runs round is cut in two halves, or its two ends at
    // the same place would leave nothing to measure against.)
    let half = points.len() / 2;
    let mut out = vec![points[0]];
    keep(points, 0, half, &mut out);
    out.push(points[half]);
    keep(points, half, points.len() - 1, &mut out);
    out.push(points[points.len() - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(line: &[P], closed: bool) -> f64 {
        let mut all: f64 = line.windows(2).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum();
        if closed {
            all += (line[0][0] - line[line.len() - 1][0]).hypot(line[0][1] - line[line.len() - 1][1]);
        }
        all
    }

    #[test]
    fn a_strip_gets_one_line_down_its_middle_as_wide_as_it_is() {
        let strip: Shapes = vec![vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 0.4], [0.0, 0.4]]]];
        let lines = spines(&strip).unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let (line, closed, width) = &lines[0];
        assert!(!closed && (width - 0.4).abs() < 0.08, "{width}");
        assert!(line.iter().all(|p| (p[1] - 0.2).abs() < 0.06), "{line:?}");
        // (Its ends stay about half its width from the ends of the strip.)
        assert!(long(line, false) > 9.3 && long(line, false) < 10.0, "{}", long(line, false));
    }

    #[test]
    fn a_thin_ring_with_a_rod_on_it_gets_a_line_round_and_one_along() {
        // A ring 4 mm across with a wall of 0.3 mm, and a rod of 0.3 mm
        // sticking 5 mm out of it.
        let circle = |r: f64| -> Vec<P> { (0..48).map(|k| (k as f64 * std::f64::consts::TAU / 48.0).sin_cos()).map(|(s, c)| [r * c, r * s]).collect() };
        let mut outside = circle(2.0);
        // (The rod leaves between the two points nearest to the right.)
        outside.splice(0..1, [[1.99, -0.15], [7.0, -0.15], [7.0, 0.15], [1.99, 0.15]]);
        let ring: Shapes = vec![vec![outside, circle(1.7)]];
        let lines = spines(&ring).unwrap();
        let all: f64 = lines.iter().map(|(line, closed, _)| long(line, *closed)).sum();
        // Round the ring is about 11.6 mm, the rod 5.
        assert!(all > 15.5 && all < 17.5, "{all:.1} mm in {} lines", lines.len());
        assert!(lines.iter().all(|(_, _, width)| (width - 0.3).abs() < 0.1), "{lines:?}");
        // No point off the middle of the ring or the rod.
        for p in lines.iter().flat_map(|(line, _, _)| line) {
            let on_ring = (p[0].hypot(p[1]) - 1.85).abs() < 0.08;
            let on_rod = p[1].abs() < 0.08 && p[0] > 1.8 && p[0] < 7.0;
            assert!(on_ring || on_rod, "{p:?}");
        }
    }

    #[test]
    fn a_wedge_is_cut_in_pieces_each_with_its_own_width() {
        // From 0.2 mm wide at one end to 0.8 at the other.
        let wedge: Shapes = vec![vec![vec![[0.0, -0.1], [12.0, -0.4], [12.0, 0.4], [0.0, 0.1]]]];
        let lines = spines(&wedge).unwrap();
        assert!(lines.len() >= 3, "{} pieces", lines.len());
        let mut widths: Vec<(f64, f64)> = lines.iter().map(|(line, _, width)| (line[0][0].min(line[line.len() - 1][0]), *width)).collect();
        widths.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(widths.windows(2).all(|w| w[1].1 > w[0].1), "{widths:?}");
        assert!(widths[0].1 < 0.35 && widths[widths.len() - 1].1 > 0.6, "{widths:?}");
    }
}
