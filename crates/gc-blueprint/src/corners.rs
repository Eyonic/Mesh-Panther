//! Corners the way a drawing program has them: an outline is a handful of
//! corners, and each corner can be round. A round corner is kept in the
//! drawing as a run of short lines, as before; here it is found back and
//! shown as what it is — one corner and how round it is — so it can be
//! moved, resized and made rounder without touching the short lines.

use crate::Point;

/// One corner of an outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Where the corner is, in mm. For a round one: where its two sides
    /// would meet.
    pub at: Point,
    /// How round it is, in mm; 0 is sharp.
    pub radius: f32,
    /// How many lines the round is drawn with (0: as many as it needs).
    pub segments: usize,
}

/// A round corner laid out: where it leaves the one side, where it joins
/// the other, and the circle it is part of.
#[derive(Clone, Copy, Debug)]
pub struct Round {
    pub start: Point,
    pub end: Point,
    pub centre: Point,
    /// How far the outline turns here, in radians; positive to the left.
    pub turn: f32,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn along(a: Point, d: Point, t: f32) -> Point {
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

fn length(a: Point) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

fn unit(a: Point) -> Option<Point> {
    let l = length(a);
    (l > 1e-6).then(|| [a[0] / l, a[1] / l])
}

fn cross(a: Point, b: Point) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn turned(a: Point, angle: f32) -> Point {
    let (s, c) = angle.sin_cos();
    [a[0] * c - a[1] * s, a[0] * s + a[1] * c]
}

/// The two sides of corner `k`, as directions pointing away from it, and
/// the angle between them.
fn sides(nodes: &[Node], k: usize) -> Option<(Point, Point, f32)> {
    let n = nodes.len();
    if n < 3 {
        return None;
    }
    let u = unit(sub(nodes[(k + n - 1) % n].at, nodes[k].at))?;
    let v = unit(sub(nodes[(k + 1) % n].at, nodes[k].at))?;
    let angle = dot(u, v).clamp(-1.0, 1.0).acos();
    (angle > 0.035 && angle < std::f32::consts::PI - 0.035).then_some((u, v, angle))
}

/// The direction from corner `k` into the bend (where the middle of its
/// round lies), and the sine of half the corner's angle. None when the
/// outline goes straight on there.
pub fn bisector(nodes: &[Node], k: usize) -> Option<(Point, f32)> {
    let (u, v, angle) = sides(nodes, k)?;
    Some((unit([u[0] + v[0], u[1] + v[1]])?, (angle / 2.0).sin()))
}

/// How many lines a round that turns this far is drawn with.
pub fn segments_for(turn: f32) -> usize {
    ((turn.abs().to_degrees() / 11.25).ceil() as usize).max(2)
}

/// Corner `k` laid out as a round; None when it is sharp.
pub fn round(nodes: &[Node], k: usize) -> Option<Round> {
    let r = nodes[k].radius;
    if r <= 1e-4 {
        return None;
    }
    let (u, v, angle) = sides(nodes, k)?;
    let reach = r / (angle / 2.0).tan();
    let (toward, sin_half) = bisector(nodes, k)?;
    let turn = (std::f32::consts::PI - angle) * if cross([-u[0], -u[1]], v) >= 0.0 { 1.0 } else { -1.0 };
    Some(Round {
        start: along(nodes[k].at, u, reach),
        end: along(nodes[k].at, v, reach),
        centre: along(nodes[k].at, toward, r / sin_half),
        turn,
    })
}

/// Where the outline arrives at corner `k` and where it leaves it (the
/// same place for a sharp one).
pub fn ends(nodes: &[Node], k: usize) -> (Point, Point) {
    round(nodes, k).map_or((nodes[k].at, nodes[k].at), |r| (r.start, r.end))
}

fn push(points: &mut Vec<Point>, p: Point) {
    if points.last().is_none_or(|q| length(sub(*q, p)) > 1e-4) {
        points.push(p);
    }
}

/// The corners drawn out as points, in mm.
fn drawn(nodes: &[Node]) -> Vec<Point> {
    let mut points = Vec::new();
    for (k, node) in nodes.iter().enumerate() {
        let Some(r) = round(nodes, k) else {
            push(&mut points, node.at);
            continue;
        };
        let m = if node.segments >= 2 {
            node.segments
        } else {
            segments_for(r.turn)
        };
        let from = sub(r.start, r.centre);
        for i in 0..=m {
            let p = turned(from, r.turn * i as f32 / m as f32);
            push(&mut points, [r.centre[0] + p[0], r.centre[1] + p[1]]);
        }
    }
    while points.len() > 1 && length(sub(points[0], points[points.len() - 1])) <= 1e-4 {
        points.pop();
    }
    points
}

/// Make every round small enough to fit between its neighbours.
pub fn fit(nodes: &mut [Node]) {
    let n = nodes.len();
    if n < 3 {
        return;
    }
    for _ in 0..4 {
        for k in 0..n {
            let j = (k + 1) % n;
            let side = length(sub(nodes[j].at, nodes[k].at));
            let reach = |nodes: &[Node], i: usize| {
                sides(nodes, i).map_or(0.0, |(_, _, angle)| nodes[i].radius / (angle / 2.0).tan())
            };
            let (a, b) = (reach(nodes, k), reach(nodes, j));
            if a + b > side * 1.0005 {
                // Each may take half the side, or what the other leaves.
                let (to_a, to_b) = (a.min((side / 2.0).max(side - b)), b.min((side / 2.0).max(side - a)));
                if a > 0.0 {
                    nodes[k].radius *= to_a / a;
                }
                if b > 0.0 {
                    nodes[j].radius *= to_b / b;
                }
            }
        }
    }
    for k in 0..n {
        if sides(nodes, k).is_none() || nodes[k].radius < 0.02 {
            nodes[k].radius = 0.0;
        }
    }
}

/// The corners as an outline in a view of `size` mm. Rounds that do not
/// fit are made smaller.
pub fn outline(nodes: &[Node], size: [f32; 2]) -> Vec<Point> {
    let mut nodes = nodes.to_vec();
    fit(&mut nodes);
    drawn(&nodes)
        .into_iter()
        .map(|p| [(p[0] / size[0]).clamp(0.0, 1.0), (p[1] / size[1]).clamp(0.0, 1.0)])
        .collect()
}

/// The corners of an outline in a view of `size` mm. Round corners made
/// by this program are found back as one corner each; anything else comes
/// back point for point.
pub fn nodes(outline: &[Point], size: [f32; 2]) -> Vec<Node> {
    let mut p: Vec<Point> = Vec::new();
    for q in outline {
        push(&mut p, [q[0] * size[0], q[1] * size[1]]);
    }
    while p.len() > 1 && length(sub(p[0], p[p.len() - 1])) <= 1e-4 {
        p.pop();
    }
    let plain = |p: &[Point]| -> Vec<Node> {
        p.iter()
            .map(|&at| Node {
                at,
                radius: 0.0,
                segments: 0,
            })
            .collect()
    };
    let n = p.len();
    if n < 5 {
        return plain(&p);
    }
    let line = |i: usize| sub(p[(i + 1) % n], p[i % n]);
    let long: Vec<f32> = (0..n).map(|i| length(line(i))).collect();
    // How far the outline turns at each point.
    let turn: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (line(i + n - 1), line(i));
            cross(a, b).atan2(dot(a, b))
        })
        .collect();
    let degree = std::f32::consts::PI / 180.0;
    // A point inside a round: a small turn between two lines of one length.
    let link = |i: usize| {
        let (a, b) = (long[(i + n - 1) % n], long[i % n]);
        let t = turn[i % n].abs();
        t > 0.8 * degree && t <= 31.0 * degree && (a - b).abs() <= 0.01 * a.max(b) + 0.002
    };
    let near = |a: f32, b: f32| (a - b).abs() <= 0.04 * b.abs() + 0.05 * degree;
    let same = |i: usize, j: usize| near(turn[i % n], turn[j % n]);
    // Begin where no round can be passing through.
    let Some(begin) = (0..n).find(|&i| !link(i) || !same(i, i + n - 1)) else {
        return plain(&p); // a circle
    };
    // Runs of such points: (first point, how many).
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for step in 0..n {
        let i = (begin + step) % n;
        match open {
            Some((first, count)) if link(i) && same(i, first) => open = Some((first, count + 1)),
            _ => {
                runs.extend(open.take());
                if link(i) {
                    open = Some((i, 1));
                }
            }
        }
    }
    runs.extend(open);
    let mut in_run = vec![false; n];
    for &(first, count) in &runs {
        for s in 0..=count {
            in_run[(first + n - 1 + s) % n] = true;
        }
    }
    // Rounds: (point it starts at, lines, turn per line).
    let mut rounds: Vec<(usize, usize, f32)> = Vec::new();
    for &(first, count) in &runs {
        let lines = count + 1;
        let each = (0..count).map(|s| turn[(first + s) % n]).sum::<f32>() / count as f32;
        let whole = (each * lines as f32).abs();
        let start = (first + n - 1) % n;
        let parts: Vec<(usize, usize)> = if whole <= 150.0 * degree {
            vec![(start, lines)]
        } else if lines % 2 == 0 && whole <= 185.0 * degree {
            // A half circle is two corners next to each other.
            vec![(start, lines / 2), ((start + lines / 2) % n, lines / 2)]
        } else {
            Vec::new()
        };
        for (s, m) in parts {
            // It has to run straight into at least one of its sides.
            let end = (s + m) % n;
            let before = !in_run[(s + n - 1) % n] && near(turn[s], each / 2.0);
            let after = !in_run[end] && near(turn[end], each / 2.0);
            if before || after {
                rounds.push((s, m, each));
            }
        }
    }
    if rounds.is_empty() {
        return plain(&p);
    }
    let mut used = vec![false; n];
    for &(s, m, _) in &rounds {
        for step in 0..=m {
            used[(s + step) % n] = true;
        }
    }
    let first = rounds[0].0;
    let mut found = Vec::new();
    let mut walked = 0;
    while walked < n {
        let i = (first + walked) % n;
        if let Some(&(s, m, each)) = rounds.iter().find(|r| r.0 == i) {
            let chord = (0..m).map(|k| long[(s + k) % n]).sum::<f32>() / m as f32;
            let radius = chord / (2.0 * (each.abs() / 2.0).sin());
            let whole = each * m as f32;
            let Some(heading) = unit(line(s)) else {
                return plain(&p);
            };
            let leaving = turned(heading, -each / 2.0);
            found.push(Node {
                at: along(p[s], leaving, radius * (whole.abs() / 2.0).tan()),
                radius,
                segments: m,
            });
            walked += m;
        } else {
            if !used[i] {
                found.push(Node {
                    at: p[i],
                    radius: 0.0,
                    segments: 0,
                });
            }
            walked += 1;
        }
    }
    // Only when drawing the corners out gives the same outline back.
    let again = drawn(&found);
    let matches = again.len() == n
        && again
            .iter()
            .enumerate()
            .all(|(k, q)| length(sub(*q, p[(first + k) % n])) <= 0.02);
    if matches { found } else { plain(&p) }
}

/// Whether any corner is round.
pub fn any_round(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| n.radius > 0.0)
}

/// The outline with all its corners made `radius` mm round (0: sharp).
pub fn rounded(outline: &[Point], radius: f32, size: [f32; 2]) -> Vec<Point> {
    let mut all = nodes(outline, size);
    for node in &mut all {
        node.radius = radius.max(0.0);
        node.segments = 0;
    }
    self::outline(&all, size)
}

/// How round the corners of an outline are: the roundest one, in mm.
pub fn roundest(outline: &[Point], size: [f32; 2]) -> f32 {
    nodes(outline, size).iter().fold(0.0, |r, n| r.max(n.radius))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tidy::{self, Basic};

    const SIZE: [f32; 2] = [100.0, 60.0];

    #[test]
    fn a_rounded_box_is_four_corners() {
        let o = tidy::basic(Basic::Rounded, [10.0, 10.0], [70.0, 40.0], SIZE);
        let found = nodes(&o, SIZE);
        assert_eq!(found.len(), 4, "{found:?}");
        for node in &found {
            assert!((node.radius - 6.0).abs() < 0.01, "{node:?}");
            assert!([10.0, 70.0].iter().any(|x| (node.at[0] - x).abs() < 0.01));
            assert!([10.0, 40.0].iter().any(|y| (node.at[1] - y).abs() < 0.01));
        }
        // And drawn out again it is the same outline.
        let again = outline(&found, SIZE);
        assert_eq!(again.len(), o.len());
    }

    #[test]
    fn a_slot_is_four_corners_too() {
        let o = tidy::basic(Basic::Slot, [10.0, 10.0], [70.0, 30.0], SIZE);
        let found = nodes(&o, SIZE);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found.iter().all(|n| (n.radius - 10.0).abs() < 0.01));
    }

    #[test]
    fn plain_shapes_keep_their_points() {
        for kind in [Basic::Box, Basic::Triangle, Basic::Hexagon, Basic::Star, Basic::Oval, Basic::Circle] {
            let o = tidy::basic(kind, [10.0, 10.0], [50.0, 40.0], SIZE);
            let found = nodes(&o, SIZE);
            assert_eq!(found.len(), o.len(), "{kind:?}");
            assert!(!any_round(&found), "{kind:?}");
        }
    }

    #[test]
    fn a_corner_is_rounded_moved_and_made_sharp_again() {
        let boxed = tidy::basic(Basic::Box, [10.0, 10.0], [70.0, 40.0], SIZE);
        let round = rounded(&boxed, 5.0, SIZE);
        assert!(round.len() > 20);
        let mut found = nodes(&round, SIZE);
        assert_eq!(found.len(), 4);
        assert!(found.iter().all(|n| (n.radius - 5.0).abs() < 0.01));
        // Pull one corner out: it stays one round corner.
        let k = found.iter().position(|n| n.at[0] > 60.0 && n.at[1] > 30.0).unwrap();
        found[k].at = [90.0, 55.0];
        let pulled = nodes(&outline(&found, SIZE), SIZE);
        assert_eq!(pulled.len(), 4, "{pulled:?}");
        assert!(pulled.iter().any(|n| (n.at[0] - 90.0).abs() < 0.02 && (n.at[1] - 55.0).abs() < 0.02));
        assert!(pulled.iter().all(|n| (n.radius - 5.0).abs() < 0.02));
        // Sharp again: four points.
        assert_eq!(rounded(&round, 0.0, SIZE).len(), 4);
    }

    #[test]
    fn a_round_too_big_is_made_to_fit() {
        let boxed = tidy::basic(Basic::Box, [10.0, 10.0], [70.0, 30.0], SIZE);
        let found = nodes(&rounded(&boxed, 50.0, SIZE), SIZE);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found.iter().all(|n| (n.radius - 10.0).abs() < 0.02), "{found:?}");
    }

    #[test]
    fn inside_corners_are_rounded_as_well() {
        // An L: five corners turn left, one turns right.
        let l = vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.5], [0.5, 0.5], [0.5, 0.9], [0.1, 0.9]];
        let found = nodes(&rounded(&l, 4.0, SIZE), SIZE);
        assert_eq!(found.len(), 6, "{found:?}");
        assert!(found.iter().all(|n| (n.radius - 4.0).abs() < 0.02));
    }
}

#[cfg(test)]
mod small_rounds {
    use super::*;
    use crate::tidy::{self, Basic};

    #[test]
    fn a_small_round_on_a_box_stays_a_box() {
        let size = [92.4, 62.9];
        for r in [0.5f32, 1.0, 1.7, 2.0, 3.0] {
            let b = tidy::basic(Basic::Box, [2.0, 2.0], [90.4, 60.9], size);
            let o = rounded(&b, r, size);
            let again = nodes(&o, size);
            let (lo, hi) = o.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[0] * size[0]), hi.max(p[0] * size[0])));
            assert!(lo > 1.9 && hi < 90.5, "r {r}: {lo}..{hi}");
            assert!(tidy::as_circle(&o, size).is_none(), "r {r} is taken for a circle");
            assert_eq!(again.len(), 4, "r {r}: {} points, {again:?}", o.len());
            assert!(again.iter().all(|n| (n.radius - r).abs() < 0.02), "r {r}: {again:?}");
        }
    }
}
