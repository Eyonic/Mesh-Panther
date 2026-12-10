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

/// Lines joined at their ends as `lines` lays them, moved aside by `shift`.
pub fn slid(shapes: &Shapes, room: f64, angle: f64, shift: f64) -> Vec<Vec<P>> {
    laid(shapes, room, angle, room * 2.0, false, shift.rem_euclid(room))
}

/// A layer of cells that fill the room without a gap, each with eight
/// six-sided and six square faces (truncated octahedra): lines one way
/// for half a cell of height, then across, each swaying from side to side
/// by as much as the height asks. `room` apart on average.
///
/// After Fill3DHoneycomb.cpp of OrcaSlicer and PrusaSlicer (AGPL-3.0),
/// by David Eccles (gringer); one line per wall, without the closed tops.
pub fn cells(shapes: &Shapes, room: f64, z: f64) -> Vec<Vec<P>> {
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
    // A sawtooth from -grid/2 to grid/2, two grids long, nought at nought.
    let saw = |at: f64, grid: f64| {
        let t = (at / (grid * 2.0) + 0.25).rem_euclid(1.0);
        (1.0 - (t * 8.0 - 4.0).abs()) * (grid / 4.0) + grid / 4.0
    };
    // (The lines are longer than straight ones by their swaying.)
    let grid = room * (std::f64::consts::SQRT_2 + 1.0) / 2.0 * 0.895;
    // (Height stretched so the cells come out as tall as wide.)
    let high = z * std::f64::consts::SQRT_2 + grid / 2.0;
    let upright = ((high + grid / 2.0).rem_euclid(grid * 2.0)) / (grid * 2.0) < 0.5;
    let sway = saw(high, grid) / 2.0;
    let wave = |at: f64| {
        let y = saw(at, grid);
        if y.abs() > sway.abs() { y.signum() * sway } else { y * sway.signum() }
    };
    let part = sway.abs() / grid;
    let bends = [grid * part, grid * (1.0 - part), grid * (1.0 + part), grid * (2.0 - part)];
    // (u: the way the lines run; v: across them.)
    let (u, v) = if upright { (1, 0) } else { (0, 1) };
    let first = |from: f64| (from / (grid * 2.0)).floor() * grid * 2.0 - grid * 2.0;
    let (u0, v0) = (first(lo[u]), first(lo[v]));
    let mut lines = Vec::new();
    let mut k = 0;
    while v0 + k as f64 * grid <= hi[v] + grid {
        let (across, side) = (v0 + k as f64 * grid, if k % 2 == 0 { -1.0 } else { 1.0 });
        let mut line: Vec<P> = Vec::new();
        let mut put = |along: f64, aside: f64| {
            let mut p = [0.0; 2];
            (p[u], p[v]) = (along, across + aside);
            line.push(p);
        };
        put(u0, 0.0);
        let mut n = 0;
        while u0 + n as f64 * grid <= hi[u] + grid * 2.0 {
            let from = if n % 2 == 0 { 0 } else { 2 };
            for bend in &bends[from..from + 2] {
                put(u0 + n as f64 * grid - from as f64 * grid / 2.0 + bend, wave(*bend) * side);
            }
            n += 1;
        }
        lines.push(line);
        k += 1;
    }
    clipped(lines, shapes)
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

/// Runs that end at the wall made into fewer, longer ones: from the end
/// of one along the wall to the next loose end on it, when that is no
/// further than `most` mm along the wall and no line lies along that
/// stretch yet. Fewer stops, and every end held by the wall.
pub fn linked(shapes: &Shapes, runs: Vec<Vec<P>>, most: f64) -> Vec<Vec<P>> {
    use std::collections::HashMap;
    if most <= 0.0 || runs.len() < 2 {
        return runs;
    }
    // The walls as rounds, with how far along each of their corners is.
    let rings: Vec<(&Vec<P>, Vec<f64>)> = shapes
        .iter()
        .flatten()
        .filter(|c| c.len() >= 3)
        .map(|c| {
            let mut along = vec![0.0];
            for a in 0..c.len() {
                along.push(along[a] + (c[(a + 1) % c.len()][0] - c[a][0]).hypot(c[(a + 1) % c.len()][1] - c[a][1]));
            }
            (c, along)
        })
        .collect();
    // Where on the walls a point lies, when it lies on them: which round
    // and how far along it.
    let place = |p: P| -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64, f64)> = None;
        for (r, (ring, along)) in rings.iter().enumerate() {
            for a in 0..ring.len() {
                let (from, to) = (ring[a], ring[(a + 1) % ring.len()]);
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let t = (((p[0] - from[0]) * dx + (p[1] - from[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                let off = (p[0] - from[0] - t * dx).hypot(p[1] - from[1] - t * dy);
                if off < 0.3 && best.is_none_or(|b| off < b.2) {
                    best = Some((r, along[a] + t * (along[a + 1] - along[a]), off));
                }
            }
        }
        best.map(|b| (b.0, b.1))
    };
    // The point of a round at a distance along it, and its corners
    // between two such distances, going forward.
    let stretch = |r: usize, from: f64, to: f64| -> Vec<P> {
        let (ring, along) = &rings[r];
        let round = along[ring.len()];
        let long = (to - from).rem_euclid(round);
        let mut out = Vec::new();
        let first = along.partition_point(|a| *a <= from + 1e-9);
        for step in 0..ring.len() {
            let a = (first + step) % ring.len();
            let at = (along[a] - from).rem_euclid(round);
            if at >= long - 1e-9 {
                break;
            }
            if at > 1e-9 {
                out.push(ring[a]);
            }
        }
        out
    };
    // Where lines already lie (every mm of every run, by square of 1 mm).
    let mut laid: HashMap<(i64, i64), Vec<(P, P)>> = HashMap::new();
    for run in &runs {
        for pair in run.windows(2) {
            let long = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            let steps = long.ceil().max(1.0) as usize;
            let mut before = (i64::MAX, i64::MAX);
            for k in 0..=steps {
                let p = [pair[0][0] + (pair[1][0] - pair[0][0]) * k as f64 / steps as f64, pair[0][1] + (pair[1][1] - pair[0][1]) * k as f64 / steps as f64];
                let cell = (p[0].floor() as i64, p[1].floor() as i64);
                if cell != before {
                    laid.entry(cell).or_default().push((pair[0], pair[1]));
                    before = cell;
                }
            }
        }
    }
    // Whether a line already runs along the wall at a place (one that
    // only touches or crosses there does not count).
    let taken = |laid: &HashMap<(i64, i64), Vec<(P, P)>>, p: P, way: P| -> bool {
        let cell = (p[0].floor() as i64, p[1].floor() as i64);
        (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))).any(|(dx, dy)| {
            laid.get(&(cell.0 + dx, cell.1 + dy)).is_some_and(|lines| {
                lines.iter().any(|(a, b)| {
                    let (lx, ly) = (b[0] - a[0], b[1] - a[1]);
                    let long = lx.hypot(ly).max(1e-12);
                    let t = (((p[0] - a[0]) * lx + (p[1] - a[1]) * ly) / (long * long)).clamp(0.0, 1.0);
                    (p[0] - a[0] - t * lx).hypot(p[1] - a[1] - t * ly) < 0.25 && ((lx * way[1] - ly * way[0]) / long).abs() < 0.5
                })
            })
        })
    };
    // The loose ends on each round, in the order they lie along it.
    let mut ends: Vec<Vec<(f64, usize, bool)>> = vec![Vec::new(); rings.len()];
    for (i, run) in runs.iter().enumerate().filter(|(_, run)| run.len() >= 2) {
        for (p, last) in [(run[0], false), (run[run.len() - 1], true)] {
            if let Some((r, at)) = place(p) {
                ends[r].push((at, i, last));
            }
        }
    }
    // Every two neighbours along a round that are near enough, the
    // nearest first.
    let mut pairs: Vec<(f64, usize, usize, usize)> = Vec::new();
    for (r, list) in ends.iter_mut().enumerate() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let round = rings[r].1[rings[r].0.len()];
        for a in 0..list.len() {
            let b = (a + 1) % list.len();
            let long = (list[b].0 - list[a].0).rem_euclid(round);
            if list.len() >= 2 && a != b && long <= most && long > 1e-6 && list[a].1 != list[b].1 {
                pairs.push((long, r, a, b));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The runs as they grow: each with the two ends it still has, by the
    // run and end they began as.
    let mut grown: Vec<Option<Vec<P>>> = runs.into_iter().map(Some).collect();
    let mut root: Vec<usize> = (0..grown.len()).collect();
    let mut tips: Vec<[(usize, bool); 2]> = (0..grown.len()).map(|i| [(i, false), (i, true)]).collect();
    let mut used: std::collections::HashSet<(usize, bool)> = std::collections::HashSet::new();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for (long, r, a, b) in pairs {
        let (from, to) = (ends[r][a], ends[r][b]);
        let (x, y) = (find(&mut root, from.1), find(&mut root, to.1));
        if x == y || used.contains(&(from.1, from.2)) || used.contains(&(to.1, to.2)) {
            continue;
        }
        // (Both must still be ends of what their runs have grown into.)
        if !tips[x].contains(&(from.1, from.2)) || !tips[y].contains(&(to.1, to.2)) {
            continue;
        }
        let way = stretch(r, from.0, to.0);
        let (first, second) = (grown[x].as_ref().unwrap(), grown[y].as_ref().unwrap());
        let begin = if tips[x][1] == (from.1, from.2) { first[first.len() - 1] } else { first[0] };
        let end = if tips[y][0] == (to.1, to.2) { second[0] } else { second[second.len() - 1] };
        let path: Vec<P> = std::iter::once(begin).chain(way.iter().copied()).chain(std::iter::once(end)).collect();
        // (Nothing along this stretch of wall yet: looked at every half
        // mm of it, but for its two ends.)
        let mut free = true;
        for pair in path.windows(2) {
            let piece = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            let steps = (piece / 0.5).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let p = [pair[0][0] + (pair[1][0] - pair[0][0]) * k as f64 / steps as f64, pair[0][1] + (pair[1][1] - pair[0][1]) * k as f64 / steps as f64];
                if (p[0] - begin[0]).hypot(p[1] - begin[1]) > 0.6 && (p[0] - end[0]).hypot(p[1] - end[1]) > 0.6 && taken(&laid, p, [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]].map(|v| v / piece.max(1e-12))) {
                    free = false;
                }
            }
        }
        if !free || long <= 0.0 {
            continue;
        }
        let mut one = grown[x].take().unwrap();
        let mut other = grown[y].take().unwrap();
        if tips[x][1] != (from.1, from.2) {
            one.reverse();
            tips[x].swap(0, 1);
        }
        if tips[y][0] != (to.1, to.2) {
            other.reverse();
            tips[y].swap(0, 1);
        }
        // (The new stretch is laid now too.)
        for pair in path.windows(2) {
            let mid = [(pair[0][0] + pair[1][0]) / 2.0, (pair[0][1] + pair[1][1]) / 2.0];
            for p in [pair[0], mid, pair[1]] {
                laid.entry((p[0].floor() as i64, p[1].floor() as i64)).or_default().push((pair[0], pair[1]));
            }
        }
        one.extend(way);
        one.extend(other);
        used.insert((from.1, from.2));
        used.insert((to.1, to.2));
        tips[x] = [tips[x][0], tips[y][1]];
        root[y] = x;
        grown[x] = Some(one);
    }
    grown.into_iter().flatten().collect()
}

/// A way in for the infill: from the place on the walls nearest to
/// `from` (no further off than `near`), along the wall to a loose end of
/// one of the runs, when that is no more than `most` mm and no line lies
/// along that stretch yet. Gives which run, whether it is its last
/// point, and the points to lay on from that end.
pub fn way_in(shapes: &Shapes, from: P, near: f64, runs: &[&[P]], most: f64) -> Option<(usize, bool, Vec<P>)> {
    let on_ring = |ring: &[P], p: P| -> (f64, f64, P) {
        // (How far off, how far along, and the place itself.)
        let (mut best, mut gone) = ((f64::MAX, 0.0, p), 0.0);
        for a in 0..ring.len() {
            let (a0, a1) = (ring[a], ring[(a + 1) % ring.len()]);
            let (dx, dy) = (a1[0] - a0[0], a1[1] - a0[1]);
            let long = dx.hypot(dy);
            let t = (((p[0] - a0[0]) * dx + (p[1] - a0[1]) * dy) / (long * long).max(1e-12)).clamp(0.0, 1.0);
            let q = [a0[0] + dx * t, a0[1] + dy * t];
            let off = (p[0] - q[0]).hypot(p[1] - q[1]);
            if off < best.0 {
                best = (off, gone + t * long, q);
            }
            gone += long;
        }
        best
    };
    // The round of wall that is nearest, and the place on it.
    let (ring, (off, target, q)) = shapes.iter().flatten().filter(|c| c.len() >= 3).map(|c| (c, on_ring(c, from))).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
    if off > near {
        return None;
    }
    let mut along = vec![0.0];
    for a in 0..ring.len() {
        along.push(along[a] + (ring[(a + 1) % ring.len()][0] - ring[a][0]).hypot(ring[(a + 1) % ring.len()][1] - ring[a][1]));
    }
    let round = along[ring.len()];
    // (The corners of the round passed going forward from one distance
    // along it to another.)
    let corners = |start: f64, end: f64| -> Vec<P> {
        let long = (end - start).rem_euclid(round);
        let first = along.partition_point(|a| *a <= start + 1e-9);
        let mut out = Vec::new();
        for step in 0..ring.len() {
            let a = (first + step) % ring.len();
            let at = (along[a] - start).rem_euclid(round);
            if at >= long - 1e-9 {
                break;
            }
            if at > 1e-9 {
                out.push(ring[a]);
            }
        }
        out
    };
    // Every loose end on this round, with the shorter way from it to the
    // place: the nearest first.
    let mut found: Vec<(f64, usize, bool, bool)> = Vec::new();
    for (i, run) in runs.iter().enumerate().filter(|(_, run)| run.len() >= 2) {
        for (end, last) in [(run[0], false), (run[run.len() - 1], true)] {
            let (off, at, _) = on_ring(ring, end);
            if off < 0.3 {
                let forward = (target - at).rem_euclid(round);
                let (long, ahead) = if forward <= round - forward { (forward, true) } else { (round - forward, false) };
                if long <= most && long > 0.3 {
                    found.push((long, i, last, ahead));
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, last, ahead) in found {
        let end = if last { runs[i][runs[i].len() - 1] } else { runs[i][0] };
        let at = on_ring(ring, end).1;
        let mut way: Vec<P> = if ahead { corners(at, target) } else { corners(target, at).into_iter().rev().collect() };
        way.push(q);
        // (Nothing along it yet: looked at every half mm, but for where
        // it begins.)
        let mut free = true;
        let mut before = end;
        'look: for p in &way {
            let piece = (p[0] - before[0]).hypot(p[1] - before[1]);
            let steps = (piece / 0.5).ceil().max(1.0) as usize;
            let dir = [(p[0] - before[0]) / piece.max(1e-12), (p[1] - before[1]) / piece.max(1e-12)];
            for k in 0..=steps {
                let s = [before[0] + (p[0] - before[0]) * k as f64 / steps as f64, before[1] + (p[1] - before[1]) * k as f64 / steps as f64];
                if (s[0] - end[0]).hypot(s[1] - end[1]) <= 0.6 {
                    continue;
                }
                for run in runs {
                    for pair in run.windows(2) {
                        let (lx, ly) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
                        let long = lx.hypot(ly).max(1e-12);
                        let t = (((s[0] - pair[0][0]) * lx + (s[1] - pair[0][1]) * ly) / (long * long)).clamp(0.0, 1.0);
                        if (s[0] - pair[0][0] - t * lx).hypot(s[1] - pair[0][1] - t * ly) < 0.25 && ((lx * dir[1] - ly * dir[0]) / long).abs() < 0.5 {
                            free = false;
                            break 'look;
                        }
                    }
                }
            }
            before = *p;
        }
        if free {
            return Some((i, last, way));
        }
    }
    None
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

/// The lines where a function of the place is 0, inside the shapes
/// (found on a grid of `cell` mm: marching squares).
pub fn level(shapes: &Shapes, cell: f64, f: impl Fn(f64, f64) -> f64) -> Vec<Vec<P>> {
    if shapes.is_empty() || cell <= 0.0 {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in shapes.iter().flatten().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    // (Never more than a few million places to look at.)
    let cell = cell.max(0.1).max(((hi[0] - lo[0]) * (hi[1] - lo[1]) / 4.0e6).sqrt());
    let first = [(lo[0] / cell).floor() as i64 - 1, (lo[1] / cell).floor() as i64 - 1];
    let (nx, ny) = (((hi[0] / cell).ceil() as i64 + 1 - first[0]) as usize, ((hi[1] / cell).ceil() as i64 + 1 - first[1]) as usize);
    let place = |ix: usize, iy: usize| -> P { [(first[0] + ix as i64) as f64 * cell, (first[1] + iy as i64) as f64 * cell] };
    let value: Vec<f64> = (0..=ny).flat_map(|iy| (0..=nx).map(move |ix| (ix, iy))).map(|(ix, iy)| { let p = place(ix, iy); f(p[0], p[1]) }).collect();
    let at = |ix: usize, iy: usize| value[iy * (nx + 1) + ix];
    // Where the function is 0 between two neighbours on the grid (always
    // worked out from the same end, so two squares agree to the last bit).
    let between = |a: (usize, usize), b: (usize, usize)| -> P {
        let (va, vb) = (at(a.0, a.1), at(b.0, b.1));
        let t = if (va - vb).abs() < 1e-300 { 0.5 } else { (va / (va - vb)).clamp(0.0, 1.0) };
        let (p, q) = (place(a.0, a.1), place(b.0, b.1));
        [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
    };
    let mut pieces: Vec<Vec<P>> = Vec::new();
    for iy in 0..ny {
        for ix in 0..nx {
            let on = [at(ix, iy) > 0.0, at(ix + 1, iy) > 0.0, at(ix + 1, iy + 1) > 0.0, at(ix, iy + 1) > 0.0];
            let case = on.iter().enumerate().map(|(k, on)| (*on as usize) << k).sum::<usize>();
            if case == 0 || case == 15 {
                continue;
            }
            // (The sides of the square: bottom, right, top, left.)
            let (b, r, t, l) = (between((ix, iy), (ix + 1, iy)), between((ix + 1, iy), (ix + 1, iy + 1)), between((ix, iy + 1), (ix + 1, iy + 1)), between((ix, iy), (ix, iy + 1)));
            let middle = at(ix, iy) + at(ix + 1, iy) + at(ix + 1, iy + 1) + at(ix, iy + 1) > 0.0;
            // (Each piece with the side above 0 on its left, so pieces
            // end where the next begins.)
            let found: &[(P, P)] = &match case {
                1 => vec![(b, l)],
                2 => vec![(r, b)],
                3 => vec![(r, l)],
                4 => vec![(t, r)],
                6 => vec![(t, b)],
                7 => vec![(t, l)],
                8 => vec![(l, t)],
                9 => vec![(b, t)],
                11 => vec![(r, t)],
                12 => vec![(l, r)],
                13 => vec![(b, r)],
                14 => vec![(l, b)],
                5 if middle => vec![(b, r), (t, l)],
                5 => vec![(b, l), (t, r)],
                _ if middle => vec![(l, b), (r, t)],
                _ => vec![(r, b), (l, t)],
            };
            for (from, to) in found {
                if (from[0] - to[0]).abs() + (from[1] - to[1]).abs() > 1e-9 {
                    pieces.push(vec![*from, *to]);
                }
            }
        }
    }
    // (Straight on over points in line: fewer, longer moves.)
    let runs: Vec<Vec<P>> = joined(pieces)
        .into_iter()
        .map(|run| {
            let mut out: Vec<P> = Vec::with_capacity(run.len());
            for (n, p) in run.iter().enumerate() {
                if let (true, Some(next)) = (out.len() >= 2, run.get(n + 1)) {
                    let before = out[out.len() - 1];
                    let (u, v) = ([p[0] - before[0], p[1] - before[1]], [next[0] - p[0], next[1] - p[1]]);
                    if (u[0] * v[1] - u[1] * v[0]).abs() < 1e-3 * (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-12) && u[0] * v[0] + u[1] * v[1] > 0.0 && out.len() % 12 != 0 {
                        continue;
                    }
                }
                out.push(*p);
            }
            out
        })
        .collect();
    clipped(runs, shapes)
}

/// One line that winds through the room like a maze, with `room` mm
/// between its runs (a Hilbert curve). It is laid out from the middle of
/// the bed, so it is the same in every layer.
pub fn maze(shapes: &Shapes, room: f64, centre: P) -> Vec<Vec<P>> {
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
    struct Walk {
        lo: P,
        hi: P,
        runs: Vec<Vec<P>>,
        run: Vec<P>,
    }
    impl Walk {
        fn go(&mut self, at: P, x: P, y: P, depth: u32) {
            // (A quarter that lies wholly outside is skipped: the line
            // stops there and begins again where it comes back in.)
            let corners = [at, [at[0] + x[0], at[1] + x[1]], [at[0] + y[0], at[1] + y[1]], [at[0] + x[0] + y[0], at[1] + x[1] + y[1]]];
            let outside = (0..2).any(|a| corners.iter().all(|c| c[a] < self.lo[a]) || corners.iter().all(|c| c[a] > self.hi[a]));
            if outside {
                if self.run.len() >= 2 {
                    self.runs.push(std::mem::take(&mut self.run));
                }
                self.run.clear();
                return;
            }
            if depth == 0 {
                self.run.push([at[0] + (x[0] + y[0]) / 2.0, at[1] + (x[1] + y[1]) / 2.0]);
                return;
            }
            let (hx, hy) = ([x[0] / 2.0, x[1] / 2.0], [y[0] / 2.0, y[1] / 2.0]);
            self.go(at, hy, hx, depth - 1);
            self.go([at[0] + hx[0], at[1] + hx[1]], hx, hy, depth - 1);
            self.go([at[0] + hx[0] + hy[0], at[1] + hx[1] + hy[1]], hx, hy, depth - 1);
            self.go([at[0] + hx[0] + y[0], at[1] + hx[1] + y[1]], [-hy[0], -hy[1]], [-hx[0], -hx[1]], depth - 1);
        }
    }
    // (A square big enough for any bed, of squares `room` mm wide.)
    let depth = ((700.0 / room).log2().ceil() as u32).clamp(1, 16);
    let size = room * (1u64 << depth) as f64;
    let mut walk = Walk { lo: [lo[0] - room, lo[1] - room], hi: [hi[0] + room, hi[1] + room], runs: Vec::new(), run: Vec::new() };
    walk.go([centre[0] - size / 2.0, centre[1] - size / 2.0], [size, 0.0], [0.0, size], depth);
    if walk.run.len() >= 2 {
        let last = std::mem::take(&mut walk.run);
        walk.runs.push(last);
    }
    clipped(walk.runs, shapes)
}

/// One line from the middle of the bed outward in eight-pointed stars,
/// `room` mm between its turns. (After the octagram spiral of
/// PrusaSlicer and OrcaSlicer, AGPL-3.0.)
pub fn star_spiral(shapes: &Shapes, room: f64, centre: P) -> Vec<Vec<P>> {
    if shapes.is_empty() || room <= 0.0 {
        return Vec::new();
    }
    let far = shapes.iter().flatten().flatten().map(|p| (p[0] - centre[0]).hypot(p[1] - centre[1])).fold(0.0, f64::max);
    let most = far / room * std::f64::consts::SQRT_2 + 1.5;
    let step = std::f64::consts::SQRT_2;
    let (mut r, mut line) = (0.0, vec![[0.0, 0.0]]);
    while r < most && line.len() < 400_000 {
        r += step;
        let rx = r / std::f64::consts::SQRT_2;
        let r2 = r + rx;
        line.extend([[r, 0.0], [r2, rx], [rx, rx], [rx, r2], [0.0, r], [-rx, r2], [-rx, rx], [-r2, rx], [-r, 0.0], [-r2, -rx], [-rx, -rx], [-rx, -r2], [0.0, -r], [rx, -r2], [rx, -rx], [r2 + step, -rx]]);
    }
    clipped(vec![line.into_iter().map(|p| [centre[0] + p[0] * room, centre[1] + p[1] * room]).collect()], shapes)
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
