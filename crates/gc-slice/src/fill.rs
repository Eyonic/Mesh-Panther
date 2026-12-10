//! Filling a shape with straight lines side by side.

use crate::{Shapes, P};

/// Lines `room` mm apart at an angle, cut off at the edge of the shape,
/// joined end to end where the next one begins right beside the last.
pub fn lines(shapes: &Shapes, room: f64, angle: f64) -> Vec<Vec<P>> {
    laid(shapes, room, angle, room * 2.0, false, 0.0)
}

/// The same, for a top that shows: in the order given, no line is laid
/// before the ones beside it on the side the filling came from. Every
/// line then presses against its neighbour from the same side, and the
/// top shines evenly, with no ridge where two fillings would have met.
pub fn monotonic(shapes: &Shapes, room: f64, angle: f64) -> Vec<Vec<P>> {
    laid(shapes, room, angle, room * 2.0, true, 0.0)
}

/// Lines each on their own, moved `shift` mm sideways: for patterns that
/// step aside as they rise.
pub fn shifted(shapes: &Shapes, room: f64, angle: f64, shift: f64) -> Vec<Vec<P>> {
    laid(shapes, room, angle, 0.0, false, shift.rem_euclid(room))
}

/// The same lines, each on its own: for lines far apart that cross
/// others, where the joins along the wall would be plastic for nothing.
pub fn apart(shapes: &Shapes, room: f64, angle: f64) -> Vec<Vec<P>> {
    laid(shapes, room, angle, 0.0, false, 0.0)
}

fn laid(shapes: &Shapes, room: f64, angle: f64, reach: f64, in_turn: bool, shift: f64) -> Vec<Vec<P>> {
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
    let first = ((lo - shift) / room).ceil() as i64;
    let last = ((hi - shift) / room).floor() as i64;
    edges.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    // Whether a place lies in the shape, or so close to its edge that a
    // line there still lies on the wall around it.
    let all = edges.clone();
    let held = |p: P| {
        let mut inside = false;
        let mut near = f64::MAX;
        for (a, b) in &all {
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                inside = !inside;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            near = near.min((p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy));
        }
        inside || near < 0.3
    };
    let mut rows: Vec<Vec<(f64, f64, bool)>> = Vec::new();
    let mut from = 0;
    let mut live: Vec<(P, P)> = Vec::new();
    for row in first..=last {
        let y = row as f64 * room + shift + room * 1e-4;
        while from < edges.len() && edges[from].0[1] <= y {
            live.push(edges[from]);
            from += 1;
        }
        live.retain(|e| e.1[1] > y);
        let mut xs: Vec<f64> = live.iter().map(|(a, b)| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])).collect();
        xs.sort_by(f64::total_cmp);
        rows.push(xs.chunks_exact(2).filter(|x| x[1] - x[0] > (room * 0.3).min(0.15)).map(|x| (x[0], x[1], false)).collect());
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
            let y = |row: usize| (first + row as i64) as f64 * room + shift;
            let mut run = vec![[a, y(start)], [b, y(start)]];
            let (mut row, mut x) = (start, b);
            while row + 1 < rows.len() {
                let near = rows[row + 1]
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| !p.2)
                    .map(|(n, p)| (n, (p.0 - x).abs().min((p.1 - x).abs())))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let Some((n, _)) = near.filter(|n| n.1 <= reach) else {
                    break;
                };
                // (In turn: not on to a line that still has an unlaid one
                // beside it in this row.)
                let next = rows[row + 1][n];
                if in_turn && rows[row].iter().any(|q| !q.2 && q.0 < next.1 && q.1 > next.0) {
                    break;
                }
                let p = &mut rows[row + 1][n];
                let (near_end, far_end) = if (p.0 - x).abs() <= (p.1 - x).abs() { (p.0, p.1) } else { (p.1, p.0) };
                // (Never on through the air to the next piece of the part.)
                let (from, to) = ([x, y(row)], [near_end, y(row + 1)]);
                if ![0.25, 0.5, 0.75].iter().all(|t| held([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t])) {
                    break;
                }
                p.2 = true;
                run.push([near_end, y(row + 1)]);
                run.push([far_end, y(row + 1)]);
                (row, x) = (row + 1, far_end);
            }
            out.push(run.into_iter().map(back).collect());
        }
    }
    out
}

/// Lines of their own made into runs: from the end of one on to the
/// nearest end of another, when that is within `reach` and the way there
/// lies in the shape (along its wall). Every end is joined once at most,
/// so lines that cross share the joins between them. Only ends at the
/// edge of the shape are joined (or ends that touch): a line that stops
/// inside it is left alone.
pub fn chained(shapes: &Shapes, pieces: Vec<Vec<P>>, reach: f64) -> Vec<Vec<P>> {
    use std::collections::HashMap;
    if reach <= 0.0 {
        return pieces;
    }
    let edges: Vec<(P, P)> = shapes.iter().flatten().flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()]))).collect();
    let held = |p: P| {
        let (mut inside, mut near) = (false, f64::MAX);
        for (a, b) in &edges {
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                inside = !inside;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            near = near.min((p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy));
        }
        inside || near < 0.3
    };
    let at_edge = |p: P| {
        edges.iter().any(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy) < 0.3
        })
    };
    let cell = |p: P| ((p[0] / reach).floor() as i64, (p[1] / reach).floor() as i64);
    let mut ends: HashMap<(i64, i64), Vec<(usize, bool)>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        if piece.len() >= 2 {
            ends.entry(cell(piece[0])).or_default().push((i, false));
            ends.entry(cell(piece[piece.len() - 1])).or_default().push((i, true));
        }
    }
    let mut used = vec![false; pieces.len()];
    let mut out = Vec::new();
    for first in 0..pieces.len() {
        if used[first] || pieces[first].len() < 2 {
            continue;
        }
        used[first] = true;
        let mut run = pieces[first].clone();
        // On from its end, then (turned round) on from its beginning.
        for _ in 0..2 {
            loop {
                let at = run[run.len() - 1];
                let c = cell(at);
                let mut best: Option<(usize, bool, f64)> = None;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for &(i, last) in ends.get(&(c.0 + dx, c.1 + dy)).map_or(&[][..], |v| v) {
                            if used[i] {
                                continue;
                            }
                            let to = if last { pieces[i][pieces[i].len() - 1] } else { pieces[i][0] };
                            let away = (to[0] - at[0]).hypot(to[1] - at[1]);
                            if away <= reach && best.is_none_or(|b| away < b.2) {
                                best = Some((i, last, away));
                            }
                        }
                    }
                }
                let Some((i, last, _)) = best else {
                    break;
                };
                let to = if last { pieces[i][pieces[i].len() - 1] } else { pieces[i][0] };
                if ![0.25, 0.5, 0.75].iter().all(|t| held([at[0] + (to[0] - at[0]) * t, at[1] + (to[1] - at[1]) * t])) {
                    break;
                }
                if (to[0] - at[0]).hypot(to[1] - at[1]) > 0.01 && !(at_edge(at) && at_edge(to)) {
                    break;
                }
                used[i] = true;
                if last {
                    run.extend(pieces[i].iter().rev());
                } else {
                    run.extend(pieces[i].iter());
                }
            }
            run.reverse();
        }
        out.push(run);
    }
    out
}

/// Whether a point is inside a shape.
pub fn inside(shapes: &Shapes, p: P) -> bool {
    let mut inside = false;
    for c in shapes.iter().flatten() {
        for k in 0..c.len() {
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
    }
    inside
}

/// Gyroid waves at height `z`, as much plastic as straight lines `room`
/// mm apart, cut off at the edge of the shape.
pub fn gyroid(shapes: &Shapes, room: f64, z: f64) -> Vec<Vec<P>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::float::clip::FloatClip;
    use i_overlay::string::clip::ClipRule;
    use std::f64::consts::{PI, TAU};
    if shapes.is_empty() || room <= 0.0 {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in shapes.iter().flatten().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    // One wave is this long; the surface is
    // sin x cos y + sin y cos z + sin z cos x = 0, in waves.
    let wave = room * 2.4;
    let k = TAU / wave;
    let zr = z * k;
    // Where the waves stand steep they are followed along y, else along x.
    let along_x = zr.cos().abs() >= zr.sin().abs();
    let (u, v) = if along_x { (0, 1) } else { (1, 0) };
    let step = wave / 24.0;
    let count = ((hi[u] - lo[u]) / step).ceil() as usize + 1;
    let mut waves: Vec<Vec<P>> = Vec::new();
    for branch in 0..2 {
        // One wave of this kind, then its copies a wave apart.
        let mut across = Vec::with_capacity(count);
        let mut last: Option<f64> = None;
        for n in 0..count {
            let a = (lo[u] + n as f64 * step) * k;
            let (r, phase, to) = if along_x {
                ((a.sin().powi(2) + zr.cos().powi(2)).sqrt(), a.sin().atan2(zr.cos()), -zr.sin() * a.cos())
            } else {
                ((a.cos().powi(2) + zr.sin().powi(2)).sqrt(), zr.sin().atan2(a.cos()), -a.sin() * zr.cos())
            };
            let turn = (to / r.max(1e-9)).clamp(-1.0, 1.0).asin();
            let mut b = if branch == 0 { turn - phase } else { PI - turn - phase };
            if let Some(last) = last {
                b += ((last - b) / TAU).round() * TAU;
            }
            last = Some(b);
            across.push(b / k);
        }
        let mid = across.iter().sum::<f64>() / across.len().max(1) as f64;
        let first = ((lo[v] - wave - mid) / wave).floor() as i64;
        let end = ((hi[v] + wave - mid) / wave).ceil() as i64;
        for copy in first..=end {
            waves.push(
                across
                    .iter()
                    .enumerate()
                    .map(|(n, b)| {
                        let mut p = [0.0; 2];
                        p[u] = lo[u] + n as f64 * step;
                        p[v] = b + copy as f64 * wave;
                        p
                    })
                    .collect(),
            );
        }
    }
    let cut = waves.clip_by(shapes, FillRule::EvenOdd, ClipRule { invert: false, boundary_included: false });
    joined(cut).into_iter().filter(|run| run.len() >= 2).collect()
}

/// A honeycomb: six-sided cells, as much plastic as straight lines `room`
/// mm apart. Wavy lines side by side, each two touching over half their
/// length (`sp` apart there), so the walls between the cells are two
/// lines thick where they stand in line. The same in every layer.
pub fn honeycomb(shapes: &Shapes, room: f64, sp: f64) -> Vec<Vec<P>> {
    if shapes.is_empty() || room <= 0.0 {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in shapes.iter().flatten().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    const SLANT: f64 = 0.866_025_403_784;
    // (A side of a cell; per wavy line two sides for every one and a half
    // it rises.)
    let side = ((room * 4.0 / 3.0 - sp) / SLANT).max(sp * 2.0);
    let (pitch, swing, rise) = (SLANT * side + sp, SLANT * side, 1.5 * side);
    let (i0, i1) = ((lo[0] / pitch).floor() as i64 - 1, (hi[0] / pitch).ceil() as i64 + 1);
    let (j0, j1) = ((lo[1] / rise).floor() as i64 - 1, (hi[1] / rise).ceil() as i64 + 1);
    let waves: Vec<Vec<P>> = (i0..=i1)
        .map(|i| {
            (j0..=j1)
                .flat_map(|j| {
                    let x = i as f64 * pitch + if (i + j).rem_euclid(2) == 0 { swing } else { 0.0 };
                    [[x, j as f64 * rise], [x, j as f64 * rise + side]]
                })
                .collect()
        })
        .collect();
    chained(shapes, clipped(waves, shapes), pitch * 1.5)
}

/// What of these lines lies inside a shape, in whole runs.
pub fn clipped(lines: Vec<Vec<P>>, shapes: &Shapes) -> Vec<Vec<P>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::float::clip::FloatClip;
    use i_overlay::string::clip::ClipRule;
    if lines.is_empty() || shapes.is_empty() {
        return Vec::new();
    }
    joined(lines.clip_by(shapes, FillRule::EvenOdd, ClipRule { invert: false, boundary_included: false })).into_iter().filter(|run| run.len() >= 2).collect()
}

/// Pieces of line that end where another begins, made into one.
fn joined(pieces: Vec<Vec<P>>) -> Vec<Vec<P>> {
    use std::collections::HashMap;
    let key = |p: P| [(p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64];
    let mut starts: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        if let Some(first) = piece.first() {
            starts.entry(key(*first)).or_default().push(i);
        }
    }
    let ends: std::collections::HashSet<[i64; 2]> = pieces.iter().filter_map(|p| p.last().map(|l| key(*l))).collect();
    let mut used = vec![false; pieces.len()];
    let mut out = Vec::new();
    // First the ones nothing leads up to, then what is left (rings).
    let order: Vec<usize> = (0..pieces.len())
        .filter(|&i| pieces[i].first().is_some_and(|f| !ends.contains(&key(*f))))
        .chain(0..pieces.len())
        .collect();
    for i in order {
        if used[i] || pieces[i].is_empty() {
            continue;
        }
        used[i] = true;
        let mut run = pieces[i].clone();
        while let Some(next) = run.last().and_then(|l| starts.get(&key(*l))).and_then(|c| c.iter().copied().find(|&n| !used[n])) {
            used[next] = true;
            run.extend(pieces[next].iter().skip(1));
        }
        out.push(run);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_never_join_through_the_air_between_two_pieces() {
        let square = |x: f64| vec![vec![[x, 0.0], [x + 3.0, 0.0], [x + 3.0, 3.0], [x, 3.0]]];
        let shapes: Shapes = vec![square(0.0), square(4.5)];
        for angle in [0.0f64, 45.0, 135.0] {
            for run in lines(&shapes, 2.0, angle.to_radians()) {
                for pair in run.windows(2) {
                    let mid = [(pair[0][0] + pair[1][0]) / 2.0, (pair[0][1] + pair[1][1]) / 2.0];
                    assert!(!(3.4..4.1).contains(&mid[0]), "a line crosses the gap at {mid:?}");
                }
            }
        }
    }

    #[test]
    fn crossing_lines_are_joined_along_the_wall_each_end_once() {
        let shapes: Shapes = vec![vec![vec![[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]]]];
        let pieces: Vec<Vec<P>> = [45.0f64, 135.0].iter().flat_map(|a| apart(&shapes, 6.0, a.to_radians())).collect();
        let (count, long) = (pieces.len(), |runs: &Vec<Vec<P>>| runs.iter().flat_map(|r| r.windows(2)).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum::<f64>());
        let before = long(&pieces);
        let runs = chained(&shapes, pieces, 9.0);
        // Far fewer runs, and the joins are no more than the walls are long.
        assert!(runs.len() * 3 < count, "{} runs of {count} lines", runs.len());
        assert!(long(&runs) - before < 120.0, "{} mm of joins", long(&runs) - before);
    }
}
