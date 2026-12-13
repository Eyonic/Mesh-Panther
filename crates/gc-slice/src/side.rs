//! Which side of a part to lay on the bed: the one that leaves the least
//! hanging in the air, and stands on the most.

use crate::Triangle;

type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// How bad it is to print the part with `down` towards the bed, in mm²:
/// what hangs flatter than 45 degrees and does not lie on the bed, less
/// a part of what does lie on it.
fn cost(faces: &[(V, f64, [V; 3])], down: V) -> f64 {
    let low = faces.iter().flat_map(|f| f.2).map(|p| dot(p, down)).fold(f64::MIN, f64::max);
    let (mut hangs, mut rests) = (0.0, 0.0);
    for (normal, size, corners) in faces {
        let facing = dot(*normal, down);
        if facing < 0.7071 {
            continue;
        }
        if facing > 0.999 && corners.iter().all(|p| low - dot(*p, down) < 0.05) {
            rests += size;
        } else {
            hangs += size * facing;
        }
    }
    // (A part that stands on next to nothing falls over or lets go: as
    // bad as a good deal of overhang.)
    hangs - rests * 0.3 + if rests < 20.0 { 200.0 } else { 0.0 }
}

/// How the part lies now: mm² that hang in the air flatter than 45
/// degrees, and mm² that rest on the bed.
pub fn hangs_and_rests(triangles: &[Triangle]) -> (f64, f64) {
    let down = [0.0, 0.0, -1.0];
    let faces: Vec<(V, f64, [V; 3])> = triangles
        .iter()
        .filter_map(|t| {
            let c = t.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
            let n = cross([c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]], [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]]);
            let long = dot(n, n).sqrt();
            (long > 1e-12).then(|| ([n[0] / long, n[1] / long, n[2] / long], long / 2.0, c))
        })
        .collect();
    let low = faces.iter().flat_map(|f| f.2).map(|p| dot(p, down)).fold(f64::MIN, f64::max);
    let (mut hangs, mut rests) = (0.0, 0.0);
    for (normal, size, corners) in &faces {
        let facing = dot(*normal, down);
        if facing < 0.7071 {
            continue;
        }
        if facing > 0.999 && corners.iter().all(|p| low - dot(*p, down) < 0.05) {
            rests += size;
        } else {
            hangs += size * facing;
        }
    }
    (hangs, rests)
}

/// The part turned so its best side lies down, and whether that is
/// another side than it lay on. It is only turned when that is clearly
/// better.
pub fn best_side_down(triangles: &[Triangle]) -> (Vec<Triangle>, bool) {
    let faces: Vec<(V, f64, [V; 3])> = triangles
        .iter()
        .filter_map(|t| {
            let c = t.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
            let n = cross([c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]], [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]]);
            let long = dot(n, n).sqrt();
            (long > 1e-12).then(|| ([n[0] / long, n[1] / long, n[2] / long], long / 2.0, c))
        })
        .collect();
    // The sides to try: the six of a box, and the flat faces of the part
    // itself (the ways its triangles look, the biggest together first).
    let mut sizes: std::collections::HashMap<[i32; 3], (V, f64)> = std::collections::HashMap::new();
    for (normal, size, _) in &faces {
        sizes.entry(normal.map(|v| (v * 60.0).round() as i32)).or_insert((*normal, 0.0)).1 += size;
    }
    let mut ways: Vec<(V, f64)> = sizes.into_values().collect();
    ways.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)));
    ways.truncate(24);
    let mut tries: Vec<V> = vec![[0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]];
    tries.extend(ways.into_iter().map(|(way, _)| way));
    let as_it_lies = cost(&faces, tries[0]);
    let (best, least) = tries.iter().map(|way| (*way, cost(&faces, *way))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((tries[0], as_it_lies));
    if least > as_it_lies - 25.0 || dot(best, tries[0]) > 0.9995 {
        return (triangles.to_vec(), false);
    }
    (laid_on(triangles, best), true)
}

/// The flat sides a part can stand on: the ways they face, the biggest
/// first. A side counts when it is the outermost of the part that way,
/// so that all of it would touch the bed.
pub fn flat_sides(triangles: &[Triangle]) -> Vec<[f64; 3]> {
    let faces: Vec<(V, f64, [V; 3])> = triangles
        .iter()
        .filter_map(|t| {
            let c = t.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
            let n = cross([c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]], [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]]);
            let long = dot(n, n).sqrt();
            (long > 1e-12).then(|| ([n[0] / long, n[1] / long, n[2] / long], long / 2.0, c))
        })
        .collect();
    let mut ways: std::collections::HashMap<[i32; 3], V> = std::collections::HashMap::new();
    for (normal, _, _) in &faces {
        ways.entry(normal.map(|v| (v * 60.0).round() as i32)).or_insert(*normal);
    }
    let mut sides: Vec<(V, f64)> = ways
        .into_values()
        .map(|way| {
            let low = faces.iter().flat_map(|f| f.2).map(|p| dot(p, way)).fold(f64::MIN, f64::max);
            let rests: f64 = faces.iter().filter(|(normal, _, corners)| dot(*normal, way) > 0.999 && corners.iter().all(|p| low - dot(*p, way) < 0.05)).map(|f| f.1).sum();
            (way, rests)
        })
        .filter(|(_, rests)| *rests > 4.0)
        .collect();
    sides.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)));
    sides.into_iter().map(|(way, _)| way).collect()
}

/// The part turned so that what faced `best` faces the bed.
pub fn laid_on(triangles: &[Triangle], best: [f64; 3]) -> Vec<Triangle> {
    // Turned about the line that lies square to both: `best` comes to
    // point down.
    let down = [0.0, 0.0, -1.0];
    let (axis, cos) = (cross(best, down), dot(best, down));
    let sin = dot(axis, axis).sqrt();
    let axis = if sin > 1e-9 { [axis[0] / sin, axis[1] / sin, axis[2] / sin] } else { [1.0, 0.0, 0.0] };
    let turn = |p: V| -> V {
        let (k, kp) = (cross(axis, p), dot(axis, p));
        [0, 1, 2].map(|a| p[a] * cos + k[a] * sin + axis[a] * kp * (1.0 - cos))
    };
    triangles.iter().map(|t| t.map(|p| turn([p[0] as f64, p[1] as f64, p[2] as f64]).map(|v| v as f32))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<Triangle> {
        let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect()
    }

    #[test]
    fn a_table_is_laid_on_its_top_and_a_block_is_left_alone() {
        // A table on four legs: its plate hangs in the air as it stands.
        let mut table = block([0.0, 0.0, 20.0], [40.0, 40.0, 23.0]);
        for (x, y) in [(0.0, 0.0), (36.0, 0.0), (0.0, 36.0), (36.0, 36.0)] {
            table.extend(block([x, y, 0.0], [x + 4.0, y + 4.0, 20.0]));
        }
        let (turned, did) = best_side_down(&table);
        assert!(did);
        // Upside down: the plate now lies lowest, the legs point up.
        let low = turned.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
        let at_the_bottom = turned.iter().flatten().filter(|p| p[2] - low < 0.01).count();
        let high = turned.iter().flatten().map(|p| p[2]).fold(f32::MIN, f32::max);
        assert!((high - low - 23.0).abs() < 1e-3 && at_the_bottom >= 6, "{at_the_bottom} corners on the bed");
        let on_bed: f32 = turned.iter().filter(|t| t.iter().all(|p| p[2] - low < 0.01)).map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0).sum();
        assert!((on_bed - 1600.0).abs() < 1.0, "{on_bed} mm² on the bed");
        // Its flat sides, the biggest first: the plate's top and (as big)
        // nothing else; then the plate's edges.
        let sides = flat_sides(&table);
        assert!(sides[0][2] > 0.999, "{sides:?}");
        let on_edge = laid_on(&table, sides[1]);
        let tall = on_edge.iter().flatten().map(|p| p[2]).fold(f32::MIN, f32::max) - on_edge.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
        assert!((tall - 40.0).abs() < 1e-3, "{tall}");
        // A plain block lies fine as it is.
        assert!(!best_side_down(&block([0.0; 3], [30.0, 20.0, 10.0])).1);
    }
}
