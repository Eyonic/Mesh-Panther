//! Layers of lines written out as G-code.

use crate::layers::Layer;
use crate::{Kind, Settings, Sliced, P};
use std::fmt::Write as _;

fn away(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The G-code of a sliced part: relative extrusion, millimetres.
pub fn write(layers: &[Layer], s: &Settings) -> Sliced {
    let mut g = String::new();
    let _ = writeln!(g, "; made by gcode-cad's own slicer");
    let _ = writeln!(g, "; layer {} mm, line {} mm, {} walls, {}% infill", s.layer, s.width, s.walls, s.infill);
    if s.start.trim().is_empty() {
        let _ = write!(
            g,
            "G90\nM83\nM140 S{bed}\nM104 S150\nG28\nG1 Z20 F600\nM190 S{bed}\nM109 S{nozzle}\nG92 E0\n",
            bed = s.bed,
            nozzle = s.nozzle
        );
    } else {
        // (A start that does not heat by itself is heated for.)
        if !s.start.contains("M109") && !s.start.contains("M104") {
            let _ = write!(g, "M140 S{bed}\nM104 S{nozzle}\nM190 S{bed}\nM109 S{nozzle}\n", bed = s.bed, nozzle = s.nozzle);
        }
        g.push_str(s.start.trim_end());
        g.push('\n');
    }
    g.push_str("G21\nG90\nM83\n");

    let thread = std::f64::consts::PI * (s.filament / 2.0).powi(2);
    let mut at: Option<P> = None;
    let (mut filament, mut seconds, mut travel) = (0.0f64, 0.0f64, 0.0f64);
    let mut pulled_back = false;
    // Where each layer begins in the text, and how long the print has
    // taken by then: for telling the printer how far it is.
    let mut marks: Vec<(usize, f64)> = Vec::new();
    for (n, layer) in layers.iter().enumerate() {
        let _ = writeln!(g, ";LAYER_CHANGE\n;Z:{:.3}\n;HEIGHT:{:.3}", layer.z, layer.height);
        marks.push((g.len(), seconds));
        let _ = writeln!(g, "G1 Z{:.3} F600", layer.z);
        if n == 1 {
            g.push_str("M106 S255\n");
        }
        // A line is a flat strip with round sides.
        let h = layer.height;
        let per_mm = ((s.width - h) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / thread * s.flow;
        // (Over open air the line is a round thread, as thick as the hole.)
        let bridge_per_mm = std::f64::consts::PI * (s.nozzle_hole / 2.0).powi(2) / thread * s.flow;
        let mut left: Vec<&crate::Path> = layer.paths.iter().collect();
        // How long this layer takes as it is, and how much slower it must
        // go to take long enough.
        let cool = if n == 0 || s.layer_seconds <= 0.0 {
            1.0
        } else {
            let takes: f64 = layer
                .paths
                .iter()
                .map(|p| {
                    let long: f64 = p.points.windows(2).map(|w| away(w[0], w[1])).sum::<f64>()
                        + if p.closed && p.points.len() > 1 { away(p.points[0], p.points[p.points.len() - 1]) } else { 0.0 };
                    long / match p.kind {
                        Kind::OuterWall | Kind::Thin | Kind::Iron => s.outer_wall_speed,
                        Kind::Wall | Kind::Skirt => s.wall_speed,
                        Kind::Bridge => s.bridge_speed,
                        Kind::Top => s.top_speed,
                        _ => s.infill_speed,
                    }
                })
                .sum();
            (takes / s.layer_seconds).clamp(0.05, 1.0)
        };
        let mut kind_now = None;
        // Walls and skirt in their own order; of each next kind the piece
        // that begins nearest.
        while !left.is_empty() {
            let kind = left[0].kind;
            // (All that fills the inside counts as one kind here: closed
            // patches, thin lines, infill and bridges lie mixed, and each
            // is begun where the nozzle is nearest.)
            let class = |k: Kind| match k {
                Kind::Solid | Kind::Infill | Kind::Bridge | Kind::Thin => Kind::Solid,
                other => other,
            };
            let same = left.iter().take_while(|p| class(p.kind) == class(kind)).count();
            // (Only the wall that shows has a seam to keep in line; the ones
            // inside begin wherever is nearest.)
            let walls = kind == Kind::OuterWall;
            let (pick, begin) = match at {
                // (The top that shows keeps the order and the way it was
                // laid out in.)
                _ if kind == Kind::Top => (0, 0),
                // A wall begins at its seam: the corner furthest to the
                // back, so the seams of all layers lie in one line there.
                Some(here) if walls => left[..same]
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let seam = if s.seam_nearest {
                            // The nearest corner; a place on a straight or
                            // gently curved stretch only when there is none.
                            let count = p.points.len();
                            let corner = |a: usize| {
                                let (before, at, after) = (p.points[(a + count - 1) % count], p.points[a], p.points[(a + 1) % count]);
                                let (u, v) = ([at[0] - before[0], at[1] - before[1]], [after[0] - at[0], after[1] - at[1]]);
                                (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs() > 0.5
                            };
                            (0..count)
                                .min_by(|&a, &b| {
                                    let cost = |n: usize| away(here, p.points[n]) + if corner(n) { 0.0 } else { 15.0 };
                                    cost(a).total_cmp(&cost(b))
                                })
                                .unwrap_or(0)
                        } else {
                            (0..p.points.len())
                                .max_by(|&a, &b| (p.points[a][1], p.points[a][0]).partial_cmp(&(p.points[b][1], p.points[b][0])).unwrap())
                                .unwrap_or(0)
                        };
                        (i, seam, away(here, p.points[seam]))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map_or((0, 0), |b| (b.0, b.1)),
                Some(here) => left[..same]
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let ends: Vec<usize> = if p.closed { (0..p.points.len()).collect() } else { vec![0, p.points.len() - 1] };
                        let best = ends.into_iter().min_by(|&a, &b| away(here, p.points[a]).total_cmp(&away(here, p.points[b]))).unwrap_or(0);
                        (i, best, away(here, p.points[best]))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map_or((0, 0), |b| (b.0, b.1)),
                None => (0, 0),
            };
            let path = left.remove(pick);
            let kind = path.kind;
            let mut points: Vec<P> = path.points.clone();
            let mut slow = path.slow.clone();
            if path.closed {
                points.rotate_left(begin);
                points.push(points[0]);
                if !slow.is_empty() {
                    slow.rotate_left(begin);
                }
            } else if begin != 0 {
                points.reverse();
                slow.reverse();
            }
            if points.len() < 2 {
                continue;
            }
            // To its beginning without printing; the plastic pulled back
            // when that is more than a hop.
            let gap = at.map_or(f64::MAX, |here| away(here, points[0]));
            if gap > 1e-6 {
                if gap > 2.0 && !pulled_back && s.retract > 0.0 {
                    let _ = writeln!(g, "G1 E-{:.3} F{:.0}", s.retract, s.retract_speed * 60.0);
                    pulled_back = true;
                }
                let _ = writeln!(g, "G1 X{:.3} Y{:.3} F{:.0}", points[0][0], points[0][1], s.travel_speed * 60.0);
                if gap < f64::MAX {
                    seconds += gap / s.travel_speed;
                    travel += gap;
                }
            }
            if pulled_back {
                let _ = writeln!(g, "G1 E{:.3} F{:.0}", s.retract, s.retract_speed * 60.0);
                pulled_back = false;
            }
            if kind_now != Some(kind) {
                let name = match kind {
                    Kind::Skirt => "Skirt/Brim",
                    Kind::Wall => "Perimeter",
                    Kind::OuterWall => "External perimeter",
                    Kind::Solid => "Solid infill",
                    Kind::Top => "Top solid infill",
                    Kind::Infill => "Internal infill",
                    Kind::Bridge => "Bridge infill",
                    Kind::Thin => "Gap fill",
                    Kind::Iron => "Ironing",
                    Kind::Support => "Support material",
                };
                let _ = writeln!(g, ";TYPE:{name}\n;WIDTH:{:.3}", s.width);
                kind_now = Some(kind);
            }
            let speed = if n == 0 {
                s.first_speed
            } else {
                match kind {
                    Kind::OuterWall => s.outer_wall_speed,
                    Kind::Wall | Kind::Skirt => s.wall_speed,
                    Kind::Infill => s.infill_speed,
                    Kind::Solid => if s.solid_speed > 0.0 { s.solid_speed } else { s.infill_speed },
                    Kind::Support => if s.support_speed > 0.0 { s.support_speed } else { s.infill_speed },
                    Kind::Top => s.top_speed,
                    Kind::Bridge => s.bridge_speed,
                    Kind::Thin => if s.thin_speed > 0.0 { s.thin_speed } else { s.outer_wall_speed },
                    Kind::Iron => s.outer_wall_speed,
                }
            };
            // (A small round of wall, like that of a screw hole, is
            // printed slower: it comes out rounder.)
            let speed = if n > 0 && s.small_speed > 0.0 && path.closed && matches!(kind, Kind::Wall | Kind::OuterWall) {
                let round: f64 = points.windows(2).map(|w| away(w[0], w[1])).sum();
                if round < 41.0 { speed.min(s.small_speed) } else { speed }
            } else {
                speed
            };
            // (A small layer is printed slower, to give it time to cool.)
            let speed = if kind == Kind::Bridge { s.bridge_speed } else { (speed * cool).max(speed.min(10.0)) };
            let per_mm = match kind {
                Kind::Bridge => bridge_per_mm,
                // A trickle: a tenth of a line.
                Kind::Iron => per_mm * 0.1 * (0.1 / s.width) * 10.0 * 0.15,
                _ if path.width > 0.0 => ((path.width - h).max(0.0) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / thread * s.flow,
                _ => per_mm,
            };
            // (Never more plastic a second than the hot end can melt.)
            let speed = if s.most_flow > 0.0 && per_mm > 0.0 { speed.min(s.most_flow / (per_mm * thread)) } else { speed };
            let mut speed_now = 0.0;
            for (k, pair) in points.windows(2).enumerate() {
                let long = away(pair[0], pair[1]);
                if long < 1e-6 {
                    continue;
                }
                // (A line in the air: at the speed of a bridge.)
                let speed = if slow.get(k) == Some(&true) && n > 0 { speed.min(s.bridge_speed) } else { speed };
                if speed != speed_now {
                    let _ = writeln!(g, "G1 F{:.0}", speed * 60.0);
                    speed_now = speed;
                }
                let e = long * per_mm;
                let _ = writeln!(g, "G1 X{:.3} Y{:.3} E{:.5}", pair[1][0], pair[1][1], e);
                filament += e;
                seconds += long / speed;
            }
            at = points.last().copied();
        }
    }
    if s.retract > 0.0 {
        let _ = writeln!(g, "G1 E-{:.3} F{:.0}", s.retract, s.retract_speed * 60.0);
    }
    if s.progress && seconds > 0.0 {
        // (Now the whole time is known: how far, and how many minutes to
        // go, written in at every layer.)
        let mut told = String::with_capacity(g.len() + marks.len() * 16 + 16);
        let mut from = 0;
        for (at, so_far) in &marks {
            told.push_str(&g[from..*at]);
            let _ = writeln!(told, "M73 P{:.0} R{:.0}", (so_far / seconds * 100.0).floor(), ((seconds - so_far) / 60.0).ceil());
            from = *at;
        }
        told.push_str(&g[from..]);
        told.push_str("M73 P100 R0\n");
        g = told;
    }
    if s.end.trim().is_empty() {
        let top = layers.last().map_or(0.0, |l| l.z);
        let _ = write!(g, "M107\nG1 Z{:.3} F600\nM104 S0\nM140 S0\nM84\n", top + 10.0);
    } else {
        g.push_str(s.end.trim_end());
        g.push('\n');
    }
    let _ = writeln!(g, "; filament used [mm] = {filament:.1}");
    let _ = writeln!(g, "; estimated printing time (moves only) = {:.0}s", seconds);
    Sliced { gcode: g, layers: layers.len(), filament_mm: filament, seconds, travel_mm: travel }
}
