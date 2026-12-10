//! Layers of lines written out as G-code.

use crate::layers::Layer;
use crate::{Kind, Settings, Sliced, P};
use std::fmt::Write as _;

/// A line of the part, each stretch with its speed and its plastic a mm.
type Pieces = Vec<(P, P, f64, f64)>;

/// A line held back until the next one is known: where in the text and
/// among the moves it belongs.
type Held = Option<(usize, usize, Pieces)>;

/// Write a held line where it belongs.
fn put(g: &mut String, moves: &mut Vec<Move>, held: &mut Held) {
    if let Some((at, at_move, pieces)) = held.take() {
        let (mut text, mut mine, mut speed_now) = (String::new(), Vec::with_capacity(pieces.len()), 0.0f64);
        for (from, to, speed, per_mm) in pieces {
            if (speed - speed_now).abs() > 0.008 {
                let _ = writeln!(text, "G1 F{:.0}", speed * 60.0);
                speed_now = speed;
            }
            let _ = writeln!(text, "G1 X{:.3} Y{:.3} E{:.5}", to[0], to[1], away(from, to) * per_mm);
            mine.push(Move::line(from, to, speed));
        }
        g.insert_str(at, &text);
        moves.splice(at_move..at_move, mine);
    }
}

/// Of a few lines (each from its first end to its second): which to lay
/// first from `here`, and whether from its second end, so that the moves
/// between all of them together are the shortest.
fn shortest_round(here: P, ends: &[(P, P)]) -> (usize, bool) {
    fn go(at: P, ends: &[(P, P)], used: &mut Vec<bool>, so_far: f64, best: &mut f64) {
        if so_far >= *best {
            return;
        }
        if used.iter().all(|u| *u) {
            *best = so_far;
            return;
        }
        for i in 0..ends.len() {
            if !used[i] {
                used[i] = true;
                go(ends[i].1, ends, used, so_far + away(at, ends[i].0), best);
                go(ends[i].0, ends, used, so_far + away(at, ends[i].1), best);
                used[i] = false;
            }
        }
    }
    let mut found = (0, false, f64::MAX);
    for i in 0..ends.len() {
        for turned in [false, true] {
            let (from, to) = if turned { (ends[i].1, ends[i].0) } else { ends[i] };
            let mut used = vec![false; ends.len()];
            used[i] = true;
            let mut best = found.2;
            go(to, ends, &mut used, away(here, from), &mut best);
            if best < found.2 {
                found = (i, turned, best);
            }
        }
    }
    (found.0, found.1)
}

fn away(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The G-code of a sliced part: relative extrusion, millimetres.
pub fn write(layers: &[Layer], s: &Settings) -> Sliced {
    let mut g = String::new();
    let first_nozzle = if s.first_nozzle > 0.0 { s.first_nozzle } else { s.nozzle };
    let _ = writeln!(g, "; made by gcode-cad's own slicer");
    let _ = writeln!(g, "; layer {} mm, line {} mm, {} walls, {}% infill", s.layer, s.width, s.walls, s.infill);
    if let Some(tune) = &s.tune {
        let (what, unit) = match tune.what {
            crate::Tuned::Flow => ("how much plastic a line gets", ""),
            crate::Tuned::MaxFlow => ("plastic a second", " mm3/s"),
            crate::Tuned::Cornering => ("speed through sharp corners", " mm/s"),
            crate::Tuned::Shaper => ("input shaper frequency", " Hz"),
            crate::Tuned::Speed => ("speed of the walls", " mm/s"),
            crate::Tuned::Temperature => ("nozzle temperature", " C"),
            crate::Tuned::PressureAdvance => ("pressure advance", ""),
            crate::Tuned::Retraction => ("pulling back", " mm"),
        };
        if tune.what == crate::Tuned::Flow {
            let _ = writeln!(g, "; a tuning print: {what}, in {} tiles, counted from the one with the lip", tune.steps);
        } else {
            let _ = writeln!(g, "; a tuning print: {what}, in {} steps of {} mm, from the bed up", tune.steps, tune.every);
        }
        for step in 0..tune.steps {
            let digits = if tune.what == crate::Tuned::Temperature { 0 } else { 3 };
            let _ = writeln!(g, "; step {}: {:.*}{unit}", step + 1, digits, tune.value(step));
        }
    }
    // (How far the plastic is pulled back: a tuning print changes it.)
    let mut retract = s.retract;
    let mut step_now: Option<usize> = None;
    if s.start.trim().is_empty() {
        let _ = write!(
            g,
            "G90\nM83\nM140 S{bed}\nM104 S150\nG28\nG1 Z20 F600\nM190 S{bed}\nM109 S{nozzle}\nG92 E0\n",
            bed = s.bed,
            nozzle = first_nozzle
        );
    } else {
        // (A start that does not heat by itself is heated for.)
        if !s.start.contains("M109") && !s.start.contains("M104") {
            let _ = write!(g, "M140 S{bed}\nM104 S{nozzle}\nM190 S{bed}\nM109 S{nozzle}\n", bed = s.bed, nozzle = first_nozzle);
        }
        g.push_str(s.start.trim_end());
        g.push('\n');
    }
    g.push_str("G21\nG90\nM83\n");
    if s.set_accel && s.accel > 0.0 {
        let _ = writeln!(g, "M204 S{:.0}", s.accel);
    }
    for (n, b) in s.objects.iter().enumerate().filter(|_| s.objects.len() > 1) {
        let (lo, hi) = ([b[0] + s.centre[0], b[1] + s.centre[1]], [b[2] + s.centre[0], b[3] + s.centre[1]]);
        let _ = writeln!(
            g,
            "EXCLUDE_OBJECT_DEFINE NAME=part_{} CENTER={:.3},{:.3} POLYGON=[[{:.3},{:.3}],[{:.3},{:.3}],[{:.3},{:.3}],[{:.3},{:.3}],[{:.3},{:.3}]]",
            n + 1,
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            lo[0], lo[1], hi[0], lo[1], hi[0], hi[1], lo[0], hi[1], lo[0], lo[1],
        );
    }
    let mut object_now: Option<usize> = None;
    if s.pressure_advance > 0.0 && s.tune.is_none_or(|t| t.what != crate::Tuned::PressureAdvance) {
        let _ = writeln!(g, "SET_PRESSURE_ADVANCE ADVANCE={:.4}", s.pressure_advance);
    }
    let mut accel_now = s.accel;
    let mut kind_accel = s.accel;
    let mut corner_now = 0.0f64;
    let mut spiral_before = false;
    // (The round of a vase's layer before this one, as it was drawn.)
    let mut ring_before: Vec<P> = Vec::new();

    let thread = std::f64::consts::PI * (s.filament / 2.0).powi(2);
    let mut at: Option<P> = None;
    let (mut filament, mut travel) = (0.0f64, 0.0f64);
    let mut pulled_back = false;
    let mut lifted = false;
    // The line just printed, from where the nozzle is: wiped along.
    let mut trail: Vec<P> = Vec::new();
    // (How many inner walls in a row were laid: for seams not in one line.)
    let mut walls_run = 0usize;
    // Every move the nozzle makes, for working out how long it all takes.
    let mut moves: Vec<Move> = Vec::new();
    // Where each layer begins in the text, and at which move: for telling
    // the printer how far it is.
    let mut marks: Vec<(usize, usize)> = Vec::new();
    // Which part on the bed a line belongs to (a skirt round them all to none).
    let object_of = |path: &crate::Path| -> Option<usize> {
        if path.kind == Kind::Skirt || path.points.is_empty() {
            return None;
        }
        let middle = path.points[path.points.len() / 2];
        s.objects.iter().position(|b| (b[0] - 2.5..=b[2] + 2.5).contains(&(middle[0] - s.centre[0])) && (b[1] - 2.5..=b[3] + 2.5).contains(&(middle[1] - s.centre[1])))
    };
    // The layers in the order they are printed: all of the print layer
    // by layer, or one part after the other, each from the bed up.
    let by_object = s.objects.len() > 1 && !s.one_by_one.is_empty() && s.tune.is_none();
    let rounds: Vec<(usize, Option<usize>)> = if by_object {
        s.one_by_one.iter().filter(|o| **o < s.objects.len()).flat_map(|o| (0..layers.len()).map(move |n| (n, Some(*o)))).collect()
    } else {
        (0..layers.len()).map(|n| (n, None)).collect()
    };
    if by_object {
        let _ = writeln!(g, "; one part after the other");
    }
    let (mut part_now, mut highest) = (None, 0.0f64);
    let mut fan_now = 0.0f64;
    let mut flow_before: Option<(P, f64)> = None;
    let mut held: Held = None;
    let mut pressure_now = -1.0f64;
    for (n, only) in rounds {
        let layer = &layers[n];
        // (Of this part only; the skirt goes with the first.)
        let mine = |path: &crate::Path| match only {
            Some(o) => object_of(path).map_or(Some(o) == s.one_by_one.first().copied(), |it| it == o),
            None => true,
        };
        if !layer.paths.iter().any(|p| mine(p)) {
            continue;
        }
        if only != part_now {
            if let (Some(_), Some(o)) = (part_now, only) {
                // To the next part: up over everything that stands, across
                // to a corner beside it, and down there. Its first layer
                // as any first layer: fan off, and as hot.
                if !pulled_back && retract > 0.0 {
                    let _ = if s.firmware_retract { writeln!(g, "G10") } else { writeln!(g, "G1 E-{:.3} F{:.0}", retract, s.retract_speed * 60.0) };
                    pulled_back = true;
                }
                let b = s.objects[o];
                let corner = [b[0] - 2.0 + s.centre[0], b[1] - 2.0 + s.centre[1]];
                let _ = writeln!(g, "G1 Z{:.3} F600\nG1 X{:.3} Y{:.3} F{:.0}", highest + 5.0, corner[0], corner[1], s.travel_speed * 60.0);
                if let Some(here) = at {
                    travel += away(here, corner);
                    moves.push(Move::line(here, corner, s.travel_speed));
                }
                moves.push(Move::still((highest + 5.0) / 10.0));
                at = Some(corner);
                trail.clear();
                if s.fan_from > 0 {
                    let _ = writeln!(g, "M107");
                    fan_now = 0.0;
                }
                if first_nozzle != s.nozzle {
                    let _ = writeln!(g, "M109 S{first_nozzle}");
                }
            }
            part_now = only;
        }
        highest = highest.max(layer.z);
        let _ = writeln!(g, ";LAYER_CHANGE\n;Z:{:.3}\n;HEIGHT:{:.3}", layer.z, layer.height);
        // A stop asked for at this height: before the layer begins. (The
        // printer's own macro parks the nozzle and brings it back.)
        let under = layer.z - layer.height;
        for (_, change) in s.pauses.iter().filter(|(at, _)| *at > 0.0 && under < *at + 1e-6 && layer.z > *at + 1e-6 && n > 0) {
            let own = if *change { s.change_gcode.trim() } else { s.pause_gcode.trim() };
            let _ = writeln!(g, "{}", if !own.is_empty() { own } else if *change { "M600 ; another filament" } else { "PAUSE ; wait here" });
        }
        put(&mut g, &mut moves, &mut held);
        marks.push((g.len(), moves.len()));
        let own = |text: &str| {
            let mut text = text.to_string();
            for (name, value) in [("layer_num", format!("{n}")), ("layer_z", format!("{:.3}", layer.z))] {
                text = text.replace(&format!("[{name}]"), &value).replace(&format!("{{{name}}}"), &value);
            }
            text
        };
        if !s.before_layer.trim().is_empty() {
            let _ = writeln!(g, "{}", own(s.before_layer.trim_end()));
        }
        // (Pulled back before going up, when asked: nothing oozes onto
        // the layer just finished on the way to the next.)
        if s.retract_layer_change && n > 0 && !layer.spiral && !pulled_back && retract > 0.0 {
            let _ = if s.firmware_retract { writeln!(g, "G10") } else { writeln!(g, "G1 E-{:.5} F{:.0}", retract, s.retract_speed * 60.0) };
            moves.push(Move::still(retract / s.retract_speed.max(1.0)));
            pulled_back = true;
        }
        if !layer.spiral {
            let _ = writeln!(g, "G1 Z{:.3} F600", layer.z);
            moves.push(Move::still(layer.height / 10.0));
        }
        if !s.at_layer.trim().is_empty() {
            let _ = writeln!(g, "{}", own(s.at_layer.trim_end()));
        }
        if let Some(tune) = &s.tune {
            let step = (((layer.z - layer.height / 2.0) / tune.every.max(0.2)).floor() as usize).min(tune.steps.max(2) - 1);
            // (The first layer keeps its own temperature, to stick.)
            if step_now != Some(step) && !(tune.what == crate::Tuned::Temperature && n == 0) && tune.what != crate::Tuned::Flow {
                step_now = Some(step);
                let value = tune.value(step);
                match tune.what {
                    crate::Tuned::Temperature => {
                        let _ = writeln!(g, "M104 S{value:.0}\nM117 {value:.0} C");
                    }
                    crate::Tuned::PressureAdvance => {
                        let _ = writeln!(g, "SET_PRESSURE_ADVANCE ADVANCE={value:.4}\nM117 PA {value:.4}");
                    }
                    crate::Tuned::Flow => {}
                    crate::Tuned::MaxFlow => {
                        let _ = writeln!(g, "M117 {value:.1} mm3/s");
                    }
                    crate::Tuned::Cornering => {
                        let _ = writeln!(g, "SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY={value:.2}\nM117 corners {value:.1} mm/s");
                    }
                    crate::Tuned::Shaper => {
                        let _ = writeln!(g, "SET_INPUT_SHAPER SHAPER_FREQ_X={value:.1} SHAPER_FREQ_Y={value:.1}\nM117 shaper {value:.1} Hz");
                    }
                    crate::Tuned::Speed => {
                        let _ = writeln!(g, "M117 {value:.0} mm/s");
                    }
                    crate::Tuned::Retraction => {
                        // (Pushed back out first by as much as it was pulled.)
                        if pulled_back {
                            let _ = if s.firmware_retract { writeln!(g, "G11") } else { writeln!(g, "G1 E{:.3} F{:.0}", retract, s.retract_speed * 60.0) };
                            pulled_back = false;
                        }
                        retract = value.max(0.0);
                        let _ = writeln!(g, "M117 pull back {value:.2} mm");
                    }
                }
            }
        }
        let tuned_heat = s.tune.is_some_and(|t| t.what == crate::Tuned::Temperature);
        if n == 1 && first_nozzle != s.nozzle && !tuned_heat {
            let _ = writeln!(g, "M104 S{}", s.nozzle);
        }
        // A line is a flat strip with round sides.
        let h = layer.height;
        // (The first layer may have lines of a width of its own.)
        let wide = if n == 0 && s.first_width > 0.0 && s.raft_layers == 0 { s.first_width.clamp(0.2, 1.5) } else { s.width };
        let per_mm = ((wide - h) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / thread * s.flow;
        // (Over open air the line is a round thread, as thick as the hole.)
        let bridge_per_mm = std::f64::consts::PI * (s.nozzle_hole / 2.0).powi(2) / thread * s.flow * s.bridge_flow;
        let mut left: Vec<&crate::Path> = layer.paths.iter().filter(|p| mine(p)).collect();
        // How long this layer takes as it is, and how much slower it must
        // go to take long enough.
        // (What shows, and bridges, apart from what does not: the inside
        // is slowed first, so the wall that shows looks the same all the
        // way up.)
        let (mut shows, mut hidden, mut hidden_slowest) = (0.0f64, 0.0f64, 0.0f64);
        for p in &left {
            let long: f64 = p.points.windows(2).map(|w| away(w[0], w[1])).sum::<f64>()
                + if p.closed && p.points.len() > 1 { away(p.points[0], p.points[p.points.len() - 1]) } else { 0.0 };
            match p.kind {
                Kind::OuterWall | Kind::Thin | Kind::Iron => shows += long / s.outer_wall_speed,
                Kind::Bridge => shows += long / s.bridge_speed,
                Kind::Top => shows += long / s.top_speed,
                kind => {
                    let speed = if matches!(kind, Kind::Wall | Kind::Skirt) { s.wall_speed } else { s.infill_speed };
                    hidden += long / speed;
                    hidden_slowest += long / speed.min(s.slowest.max(1.0));
                }
            }
        }
        let takes = shows + hidden;
        let (cool, cool_shown) = if n == 0 || s.layer_seconds <= 0.0 || takes >= s.layer_seconds {
            (1.0, 1.0)
        } else if shows + hidden_slowest >= s.layer_seconds && hidden > 0.0 {
            ((hidden / (s.layer_seconds - shows)).clamp(0.05, 1.0), 1.0)
        } else {
            // (The inside as slow as it may go is not enough: then the
            // rest too.)
            (0.05, (shows / (s.layer_seconds - hidden_slowest).max(1e-6)).clamp(0.05, 1.0))
        };
        let mut layer_fan = fan_now;
        // The fan: harder the shorter the layer takes.
        if n >= s.fan_from && s.fan > 0.0 {
            let fan = if s.fan_least > 0.0 && s.fan_least < s.fan && s.fan_seconds > s.layer_seconds.max(0.0) {
                let part = ((s.fan_seconds - takes) / (s.fan_seconds - s.layer_seconds.max(0.0))).clamp(0.0, 1.0);
                s.fan_least + (s.fan - s.fan_least) * part
            } else {
                s.fan
            }
            .min(1.0);
            if (fan - fan_now).abs() > 0.03 || (fan_now == 0.0 && fan > 0.0) {
                let _ = writeln!(g, "M106 S{:.0}", fan * 255.0);
                fan_now = fan;
            }
            layer_fan = fan;
        }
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
            // From a wall on to the infill: when no piece of it begins
            // within a hop, one that ends on the wall nearby is led in
            // along the wall from right beside the nozzle, so the plastic
            // need not be pulled back.
            let mut led: Option<(usize, usize, Vec<P>)> = None;
            if let (Some(here), true) = (at, class(kind) == Kind::Solid && matches!(kind_now, Some(Kind::Wall | Kind::OuterWall)) && !layer.walls_in.is_empty() && n > 0) {
                let near_enough = left[..same].iter().any(|p| {
                    let ends: &[P] = if p.closed { &p.points } else { &[p.points[0], p.points[p.points.len() - 1]] };
                    ends.iter().any(|q| away(here, *q) <= s.retract_least)
                });
                let sparse: Vec<usize> = (0..same).filter(|&i| left[i].kind == Kind::Infill && !left[i].closed && left[i].points.len() >= 2 && left[i].slow.is_empty() && left[i].more.is_empty() && left[i].lift.is_empty()).collect();
                if !near_enough && !sparse.is_empty() {
                    let found = {
                        let runs: Vec<&[P]> = sparse.iter().map(|&i| &left[i].points[..]).collect();
                        crate::fill::way_in(&layer.walls_in, here, s.retract_least * 0.9, &runs, s.infill_link.min(20.0))
                    };
                    if let Some((k, last, way)) = found {
                        led = Some((sparse[k], if last { left[sparse[k]].points.len() - 1 } else { 0 }, way));
                    }
                }
            }
            let (pick, begin) = match at {
                // (The top that shows keeps the order and the way it was
                // laid out in.)
                _ if kind == Kind::Top => (0, 0),
                // (A vase goes on from where it is.)
                Some(here) if layer.spiral => {
                    (0, (0..left[0].points.len()).min_by(|&a, &b| away(here, left[0].points[a]).total_cmp(&away(here, left[0].points[b]))).unwrap_or(0))
                }
                // A wall begins at its seam: the corner furthest to the
                // back, so the seams of all layers lie in one line there.
                Some(here) if walls => left[..same]
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        // (A seam asked for by hand goes before all: the
                        // place of the wall nearest the middle of such a spot.)
                        let asked = (0..p.points.len())
                            .filter_map(|a| layer.seams.iter().map(|(mid, reach)| (away(p.points[a], *mid), *reach)).filter(|(d, reach)| d <= reach).map(|(d, _)| d).min_by(f64::total_cmp).map(|d| (a, d)))
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(a, _)| a);
                        let seam = if let Some(asked) = asked {
                            asked
                        } else if s.seam_random {
                            // (Anywhere, but the same every time.)
                            let mut state = (n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.points.len() as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
                            state ^= state >> 29;
                            state = state.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                            state ^= state >> 32;
                            (state % p.points.len().max(1) as u64) as usize
                        } else if s.seam_nearest {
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
                            // (Furthest that way; of equals, the one furthest to
                            // the right of it.)
                            let way = s.seam_side.unwrap_or([0.0, 1.0]);
                            let far = |q: P| (q[0] * way[0] + q[1] * way[1], q[0] * way[1] - q[1] * way[0]);
                            (0..p.points.len()).max_by(|&a, &b| far(p.points[a]).partial_cmp(&far(p.points[b])).unwrap()).unwrap_or(0)
                        };
                        (i, seam, away(here, p.points[seam]))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map_or((0, 0), |b| (b.0, b.1)),
                // (A few pieces of filling: the order and the ways round
                // with the least moving in all, not just the nearest first.)
                Some(here) if class(kind) == Kind::Solid && (2..=7).contains(&same) && left[..same].iter().all(|p| !p.closed && p.points.len() >= 2) => {
                    let ends: Vec<(P, P)> = left[..same].iter().map(|p| (p.points[0], p.points[p.points.len() - 1])).collect();
                    let (i, turned) = shortest_round(here, &ends);
                    (i, if turned { left[i].points.len() - 1 } else { 0 })
                }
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
            let (pick, begin) = led.as_ref().map_or((pick, begin), |l| (l.0, l.1));
            let path = left.remove(pick);
            let kind = path.kind;
            let mut points: Vec<P> = path.points.clone();
            let mut slow = path.slow.clone();
            let mut more = path.more.clone();
            let mut lift = path.lift.clone();
            if path.closed {
                if lift.len() == points.len() {
                    lift.rotate_left(begin);
                    lift.push(lift[0]);
                }
                points.rotate_left(begin);
                points.push(points[0]);
                if !slow.is_empty() {
                    slow.rotate_left(begin);
                }
                if !more.is_empty() {
                    more.rotate_left(begin);
                }
            } else if begin != 0 {
                points.reverse();
                slow.reverse();
                more.reverse();
                lift.reverse();
            }
            // (Led in along the wall: from beside the nozzle to its end.)
            if let Some((_, _, way)) = led {
                points.splice(0..0, way.into_iter().rev());
            }
            // (An inner wall begins a little further along its round.)
            walls_run = if path.closed && kind == Kind::Wall { walls_run + 1 } else { 0 };
            if s.seam_stagger && path.closed && kind == Kind::Wall && lift.is_empty() && points.len() > 3 {
                let step = s.width * 3.0 * (1 + (walls_run - 1) % 3) as f64;
                let round: f64 = points.windows(2).map(|l| away(l[0], l[1])).sum();
                let (mut gone, count) = (0.0, points.len() - 1);
                if round > s.width * 24.0 {
                    for k in 0..count {
                        let long = away(points[k], points[k + 1]);
                        if gone + long > step {
                            let t = ((step - gone) / long.max(1e-9)).clamp(0.0, 1.0);
                            let q = [points[k][0] + (points[k + 1][0] - points[k][0]) * t, points[k][1] + (points[k + 1][1] - points[k][1]) * t];
                            let mut turned = vec![q];
                            turned.extend_from_slice(&points[k + 1..count]);
                            turned.extend_from_slice(&points[..=k]);
                            turned.push(q);
                            points = turned;
                            slow.turn(k, count);
                            more.turn(k, count);
                            break;
                        }
                        gone += long;
                    }
                }
            }
            if points.len() < 2 {
                continue;
            }
            // Which part on the bed this line belongs to (a skirt round
            // them all to none).
            if s.objects.len() > 1 {
                let middle = points[points.len() / 2];
                let object = (kind != Kind::Skirt)
                    .then(|| s.objects.iter().position(|b| (b[0] - 2.5..=b[2] + 2.5).contains(&(middle[0] - s.centre[0])) && (b[1] - 2.5..=b[3] + 2.5).contains(&(middle[1] - s.centre[1]))))
                    .flatten();
                if object != object_now {
                    if let Some(was) = object_now {
                        let _ = writeln!(g, "EXCLUDE_OBJECT_END NAME=part_{}", was + 1);
                    }
                    if let Some(is) = object {
                        let _ = writeln!(g, "EXCLUDE_OBJECT_START NAME=part_{}", is + 1);
                    }
                    object_now = object;
                }
            }
            // To its beginning without printing; the plastic pulled back
            // when that is more than a hop.
            let gap = at.map_or(f64::MAX, |here| away(here, points[0]));
            if gap > 1e-6 {
                // (From infill to infill within one room nothing shows:
                // no need to pull back.)
                let within = kind == Kind::Infill
                    && kind_now == Some(Kind::Infill)
                    && gap < 40.0
                    && at.is_some_and(|here| stays_in(&layer.rooms, here, points[0]));
                if gap > s.retract_least && !pulled_back && retract > 0.0 && !within {
                    // (Wiping: back over the line just printed for as long
                    // as pulling back takes.)
                    let mut left = retract;
                    if s.wipe && trail.len() > 1 {
                        let speed = s.travel_speed * 0.8;
                        let reach = retract / s.retract_speed.max(1.0) * speed;
                        let mut gone = 0.0;
                        let _ = writeln!(g, "G1 F{:.0}", speed * 60.0);
                        for pair in trail.windows(2) {
                            let long = away(pair[0], pair[1]);
                            if long < 1e-6 {
                                continue;
                            }
                            let d = long.min(reach - gone);
                            let to = [pair[0][0] + (pair[1][0] - pair[0][0]) * d / long, pair[0][1] + (pair[1][1] - pair[0][1]) * d / long];
                            // (To the digits written, so all of it comes
                            // back exactly.)
                            let e = if gone + d >= reach - 1e-9 { left } else { ((retract * d / reach * 1e5).round() / 1e5).min(left) };
                            let _ = writeln!(g, "G1 X{:.3} Y{:.3} E-{:.5}", to[0], to[1], e);
                            moves.push(Move::line(pair[0], to, speed));
                            travel += d;
                            (left, gone, at) = (left - e, gone + d, Some(to));
                            if gone >= reach - 1e-9 {
                                break;
                            }
                        }
                    }
                    if left > 4e-6 {
                        let _ = if s.firmware_retract { writeln!(g, "G10") } else { writeln!(g, "G1 E-{:.5} F{:.0}", left, s.retract_speed * 60.0) };
                        moves.push(Move::still(left / s.retract_speed.max(1.0)));
                    }
                    pulled_back = true;
                    if s.lift > 0.0 && layer.z >= s.lift_above && (s.lift_below <= 0.0 || layer.z <= s.lift_below) {
                        if s.lift_slope <= 0.0 {
                            let _ = writeln!(g, "G1 Z{:.3} F600", layer.z + s.lift);
                            moves.push(Move::still(s.lift / 10.0));
                        }
                        lifted = true;
                    }
                }
                // (Round along the inside of the wall where straight on
                // would leave the part.)
                let round = match at {
                    Some(here) if !layer.inside.is_empty() && gap > 2.0 => inside_way(&layer.inside, here, points[0]).unwrap_or_default(),
                    _ => Vec::new(),
                };
                if s.set_accel && s.travel_accel > 0.0 && s.travel_accel != accel_now && gap > 2.0 {
                    let _ = writeln!(g, "M204 S{:.0}", s.travel_accel);
                    accel_now = s.travel_accel;
                }
                let mut here = at;
                // (Lifted up a slope: the first stretch of the way climbs.)
                let mut climb = if lifted && s.lift_slope > 0.0 { s.lift / s.lift_slope.clamp(1.0, 89.0).to_radians().tan() } else { 0.0 };
                for to in round.into_iter().chain([points[0]]) {
                    if let (true, Some(from)) = (climb > 0.0, here) {
                        let long = away(from, to);
                        let d = long.min(climb);
                        let top = if long > 1e-6 { [from[0] + (to[0] - from[0]) * d / long, from[1] + (to[1] - from[1]) * d / long] } else { to };
                        let _ = writeln!(g, "G1 X{:.3} Y{:.3} Z{:.3} F{:.0}", top[0], top[1], layer.z + s.lift, s.travel_speed * 60.0);
                        moves.push(Move::line(from, top, s.travel_speed));
                        travel += d;
                        (climb, here) = (0.0, Some(top));
                        if long - d < 1e-6 {
                            continue;
                        }
                    }
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} F{:.0}", to[0], to[1], s.travel_speed * 60.0);
                    if let Some(here) = here {
                        moves.push(Move::line(here, to, s.travel_speed));
                        travel += away(here, to);
                    }
                    here = Some(to);
                }
                if lifted {
                    let _ = writeln!(g, "G1 Z{:.3} F600", layer.z);
                    moves.push(Move::still(s.lift / 10.0));
                    lifted = false;
                }
            }
            if pulled_back {
                let back = if s.retract_back_speed > 0.0 { s.retract_back_speed } else { s.retract_speed };
                let _ = if s.firmware_retract { writeln!(g, "G11") } else { writeln!(g, "G1 E{:.3} F{:.0}", retract + s.retract_extra, back * 60.0) };
                moves.push(Move::still(retract / back.max(1.0)));
                pulled_back = false;
            }
            if kind_now != Some(kind) {
                let name = match kind {
                    Kind::Skirt => "Skirt/Brim",
                    Kind::Wall => "Perimeter",
                    Kind::OuterWall => "External perimeter",
                    Kind::Solid => "Solid infill",
                    // (On the bed it is the underside that shows.)
                    Kind::Top if n == 0 => "Solid infill",
                    Kind::Top => "Top solid infill",
                    Kind::Infill => "Internal infill",
                    Kind::Bridge => "Bridge infill",
                    Kind::Thin => "Gap fill",
                    Kind::Iron => "Ironing",
                    Kind::Support => "Support material",
                    Kind::SupportFace => "Support material interface",
                };
                let _ = writeln!(g, ";TYPE:{name}\n;WIDTH:{:.3}", wide);
                kind_now = Some(kind);
                // (A bridge speeds up and slows down gentler.)
                let own = match kind {
                    _ if n == 0 => s.accels[5],
                    Kind::OuterWall | Kind::Thin => s.accels[0],
                    Kind::Wall => s.accels[1],
                    Kind::Infill => s.accels[2],
                    Kind::Solid => s.accels[3],
                    Kind::Top => s.accels[4],
                    _ => 0.0,
                };
                if s.corner_outer > 0.0 && s.corner > 0.0 {
                    let corner = if kind == Kind::OuterWall { s.corner_outer } else { s.corner };
                    if corner != corner_now {
                        let _ = writeln!(g, "SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY={corner:.1}");
                        corner_now = corner;
                    }
                }
                kind_accel = if kind == Kind::Bridge && s.bridge_accel > 0.0 {
                    s.bridge_accel
                } else if own > 0.0 {
                    own
                } else {
                    s.accel
                };
            }
            // (Also after a move that had an acceleration of its own.)
            if s.set_accel && kind_accel > 0.0 && kind_accel != accel_now {
                let _ = writeln!(g, "M204 S{kind_accel:.0}");
                accel_now = kind_accel;
            }
            let speed = if n == 0 {
                if s.first_infill_speed > 0.0 && matches!(kind, Kind::Solid | Kind::Top | Kind::Infill) { s.first_infill_speed } else { s.first_speed }
            } else {
                match kind {
                    Kind::OuterWall => s.outer_wall_speed,
                    Kind::Wall | Kind::Skirt => s.wall_speed,
                    Kind::Infill => s.infill_speed,
                    Kind::Solid => if s.solid_speed > 0.0 { s.solid_speed } else { s.infill_speed },
                    Kind::SupportFace if s.support_face_speed > 0.0 => s.support_face_speed,
                    Kind::Support | Kind::SupportFace => if s.support_speed > 0.0 { s.support_speed } else { s.infill_speed },
                    Kind::Top => s.top_speed,
                    Kind::Bridge => s.bridge_speed,
                    Kind::Thin => if s.thin_speed > 0.0 { s.thin_speed } else { s.outer_wall_speed },
                    Kind::Iron => if s.iron_speed > 0.0 { s.iron_speed } else { s.outer_wall_speed },
                }
            };
            // (The first few layers: climbing to the full speed.)
            let speed = if n > 0 && n < s.slow_layers && speed > s.first_speed && kind != Kind::Bridge {
                s.first_speed + (speed - s.first_speed) * n as f64 / s.slow_layers as f64
            } else {
                speed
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
            let cool = if matches!(kind, Kind::OuterWall | Kind::Thin | Kind::Iron | Kind::Top) { cool_shown } else { cool };
            let speed = if kind == Kind::Bridge { s.bridge_speed } else { (speed * cool).max(speed.min(s.slowest.max(1.0))) };
            // (A bridge, or a wall that hangs far out: the fan harder
            // while it is laid, and back after.)
            if (kind == Kind::Iron && s.fan_iron >= 0.0 || kind == Kind::SupportFace && s.fan_face >= 0.0) && n >= s.fan_from.max(1) {
                // (Gone over once more, or where a support touches: with
                // a fan of its own.)
                let fan = if kind == Kind::Iron { s.fan_iron } else { s.fan_face }.min(1.0);
                if (fan - fan_now).abs() > 0.03 {
                    let _ = writeln!(g, "M106 S{:.0}", fan * 255.0);
                    fan_now = fan;
                }
            } else if n >= s.fan_from.max(1) && s.fan > 0.0 && s.fan_hang > layer_fan {
                let hangs = kind == Kind::Bridge || slow.iter().filter(|k| **k >= 2).count() * 4 > slow.len().max(1);
                let fan = if hangs { s.fan_hang.min(1.0) } else { layer_fan };
                if (fan - fan_now).abs() > 0.03 {
                    let _ = writeln!(g, "M106 S{:.0}", fan * 255.0);
                    fan_now = fan;
                }
            }
            let per_mm = match kind {
                Kind::Bridge => bridge_per_mm,
                // A trickle: a tenth of a line.
                Kind::Iron => per_mm * (s.iron_spacing.clamp(0.05, 0.5) / s.width) * s.iron_flow.clamp(0.0, 1.0),
                _ if path.width > 0.0 => ((path.width - h).max(0.0) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / thread * s.flow,
                Kind::Support | Kind::SupportFace if s.support_width > 0.0 => ((s.support_width.clamp(s.width * 0.6, s.width * 1.6) - h).max(0.0) * h + std::f64::consts::PI * (h / 2.0).powi(2)) / thread * s.flow,
                Kind::Top if n > 0 && s.top_flow > 0.0 => per_mm * s.top_flow.clamp(0.5, 1.5),
                _ => per_mm,
            };
            // (A tile of a flow print gets its own share of plastic.)
            let per_mm = match &s.tune {
                Some(tune) if tune.what == crate::Tuned::Flow && kind != Kind::Skirt => per_mm * tune.value(tune.tile_at(points[0][0] - s.centre[0])),
                _ => per_mm,
            };
            // (Never more plastic a second than the hot end can melt.)
            let speed = if s.most_flow > 0.0 && per_mm > 0.0 { speed.min(s.most_flow / (per_mm * thread)) } else { speed };
            // (Pressure advance to suit how much plastic this line asks a second.)
            if (s.pressure_by_flow.len() > 1 || s.pressure_by_accel.len() > 1) && s.tune.is_none() && per_mm > 0.0 && !matches!(kind, Kind::Skirt | Kind::Iron) {
                // (From a table: the value at `x`, between its rows.)
                let from = |table: &[[f64; 2]], x: f64| -> f64 {
                    if x <= table[0][0] {
                        table[0][1]
                    } else if x >= table[table.len() - 1][0] {
                        table[table.len() - 1][1]
                    } else {
                        table.windows(2).find(|w| x <= w[1][0]).map_or(table[0][1], |w| w[0][1] + (w[1][1] - w[0][1]) * (x - w[0][0]) / (w[1][0] - w[0][0]).max(1e-9))
                    }
                };
                let by_flow = if s.pressure_by_flow.len() > 1 { from(&s.pressure_by_flow, speed * per_mm * thread) } else { s.pressure_advance };
                // (By how fast it speeds up as well: what that table
                // says for this line, against what it says for the
                // usual acceleration.)
                let by_accel = if s.pressure_by_accel.len() > 1 && accel_now > 0.0 {
                    if s.pressure_by_flow.len() > 1 || s.pressure_advance > 0.0 {
                        from(&s.pressure_by_accel, accel_now) - from(&s.pressure_by_accel, if s.accel > 0.0 { s.accel } else { accel_now })
                    } else {
                        from(&s.pressure_by_accel, accel_now)
                    }
                } else {
                    0.0
                };
                let value = (by_flow + by_accel).clamp(0.0, 2.0) * if kind == Kind::Bridge { 0.5 } else { 1.0 };
                if (value - pressure_now).abs() > 0.001 {
                    let _ = writeln!(g, "SET_PRESSURE_ADVANCE ADVANCE={value:.4}");
                    pressure_now = value;
                }
            }
            // (Unless that is just what is being looked for: then the
            // walls go as fast as it takes to ask so much.)
            let speed = match (&s.tune, step_now) {
                (Some(tune), Some(step)) if tune.what == crate::Tuned::MaxFlow && n > 0 && matches!(kind, Kind::Wall | Kind::OuterWall) && per_mm > 0.0 => {
                    tune.value(step) / (per_mm * thread)
                }
                // (Walls at the speed being tried; or fast, for ripples to show.)
                (Some(tune), Some(step)) if tune.what == crate::Tuned::Speed && n > 0 && matches!(kind, Kind::Wall | Kind::OuterWall) => tune.value(step).max(5.0),
                (Some(tune), Some(_)) if matches!(tune.what, crate::Tuned::Cornering | crate::Tuned::Shaper) && n > 0 && matches!(kind, Kind::Wall | Kind::OuterWall) => speed.max(100.0),
                _ => speed,
            };
            // A vase: the one wall climbs through its layer as it goes
            // round, so it never stops and has no seam. (The first time
            // round it also swells from nothing, on the closed bottom.)
            if layer.spiral && kind == Kind::OuterWall && path.closed {
                flow_before = None;
                let round: f64 = points.windows(2).map(|w| away(w[0], w[1])).sum();
                let _ = writeln!(g, "G1 F{:.0}", speed * 60.0);
                // Where the wall leans, this round lies beside the one
                // below: it slides over from the one to the other as it
                // goes round, so there is no step sideways where a layer
                // begins either.
                let mut slid = points.clone();
                if ring_before.len() > 2 {
                    let mut gone = 0.0;
                    for a in 0..points.len() {
                        if a > 0 {
                            gone += away(points[a - 1], points[a]);
                        }
                        let near = nearest_on_ring(&ring_before, points[a]);
                        if away(near, points[a]) < s.width * 2.0 {
                            let t = (gone / round.max(1e-9)).clamp(0.0, 1.0);
                            slid[a] = [near[0] + (points[a][0] - near[0]) * t, near[1] + (points[a][1] - near[1]) * t];
                        }
                    }
                }
                let mut gone = 0.0;
                for (a, pair) in points.windows(2).enumerate() {
                    let long = away(pair[0], pair[1]);
                    if long < 1e-6 {
                        continue;
                    }
                    let part = (gone + long / 2.0) / round.max(1e-9);
                    gone += long;
                    let e = away(slid[a], slid[a + 1]) * per_mm * if spiral_before { 1.0 } else { part };
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} Z{:.3} E{:.5}", slid[a + 1][0], slid[a + 1][1], layer.z - h + h * gone / round.max(1e-9), e);
                    filament += e;
                    moves.push(Move::line(slid[a], slid[a + 1], speed));
                }
                // The last time round: once more at the height of the
                // top, with the plastic thinning out to nothing, so the
                // rim is level and not a step.
                if layers.get(n + 1).is_none_or(|next| !next.spiral) && spiral_before {
                    let mut gone = 0.0;
                    for pair in points.windows(2) {
                        let long = away(pair[0], pair[1]);
                        if long < 1e-6 {
                            continue;
                        }
                        let part = (gone + long / 2.0) / round.max(1e-9);
                        gone += long;
                        let e = long * per_mm * (1.0 - part);
                        let _ = writeln!(g, "G1 X{:.3} Y{:.3} Z{:.3} E{:.5}", pair[1][0], pair[1][1], layer.z, e);
                        filament += e;
                        moves.push(Move::line(pair[0], pair[1], speed));
                    }
                }
                ring_before = points.clone();
                at = points.last().copied();
                trail.clear();
                continue;
            }
            // A slanted seam: the wall that shows begins low and thin and
            // rises to its full height over a stretch; once round, it goes
            // over that stretch again, thinning out, so the two ends lie
            // over each other as two wedges.
            let round: f64 = points.windows(2).map(|w| away(w[0], w[1])).sum();
            // (Not in a sharp corner, when asked: there a plain seam is
            // hidden, and a slanted one would show.)
            let in_corner = s.scarf_not_sharper > 0.0 && points.len() > 3 && {
                let (here, before, after) = (points[0], points[points.len() - 2], points[1]);
                let (u, v) = ([before[0] - here[0], before[1] - here[1]], [after[0] - here[0], after[1] - here[1]]);
                let angle = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees();
                angle < s.scarf_not_sharper.min(179.0)
            };
            if s.scarf && !in_corner && n > 0 && kind == Kind::OuterWall && path.closed && round > 12.0 && slow.iter().all(|&k| k == 0) && more.iter().all(|&m| m == 0.0) {
                flow_before = None;
                const LOW: f64 = 0.2;
                let ramp = 12.0f64.min(round / 3.0);
                // The stretch in short steps, each with how far along it is.
                let (mut steps, mut gone, mut rest) = (vec![(points[0], 0.0)], 0.0, Vec::new());
                for pair in points.windows(2) {
                    let long = away(pair[0], pair[1]);
                    if !rest.is_empty() {
                        rest.push(pair[1]);
                    } else if long > 1e-6 {
                        let count = (long / 1.5).ceil() as usize;
                        for c in 1..=count {
                            let d = (long * c as f64 / count as f64).min(ramp - gone);
                            steps.push(([pair[0][0] + (pair[1][0] - pair[0][0]) * d / long, pair[0][1] + (pair[1][1] - pair[0][1]) * d / long], gone + d));
                            if gone + d >= ramp - 1e-9 {
                                rest = vec![steps[steps.len() - 1].0, pair[1]];
                                break;
                            }
                        }
                        gone += long;
                    }
                }
                let part = |d: f64| LOW + (1.0 - LOW) * d / ramp;
                let _ = writeln!(g, "G1 Z{:.3} F600\nG1 F{:.0}", layer.z - h * (1.0 - LOW), speed * 60.0);
                for pair in steps.windows(2) {
                    let e = (pair[1].1 - pair[0].1) * per_mm * (part(pair[0].1) + part(pair[1].1)) / 2.0;
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} Z{:.3} E{:.5}", pair[1].0[0], pair[1].0[1], layer.z - h * (1.0 - part(pair[1].1)), e);
                    filament += e;
                    moves.push(Move::line(pair[0].0, pair[1].0, speed));
                }
                for pair in rest.windows(2) {
                    let e = away(pair[0], pair[1]) * per_mm;
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} E{:.5}", pair[1][0], pair[1][1], e);
                    filament += e;
                    moves.push(Move::line(pair[0], pair[1], speed));
                }
                for pair in steps.windows(2) {
                    let e = (pair[1].1 - pair[0].1) * per_mm * (1.0 - (part(pair[0].1) + part(pair[1].1)) / 2.0);
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} E{:.5}", pair[1].0[0], pair[1].0[1], e);
                    filament += e;
                    moves.push(Move::line(pair[0].0, pair[1].0, speed));
                }
                at = steps.last().map(|step| step.0);
                trail.clear();
                continue;
            }
            // (The wall that shows stops a little short of its beginning.)
            let mut points = points;
            if s.seam_gap > 0.0 && n > 0 && kind == Kind::OuterWall && path.closed && !layer.spiral && round > s.seam_gap * 8.0 {
                let mut left = s.seam_gap;
                while points.len() > 2 && left > 0.0 {
                    let (a, b) = (points[points.len() - 2], points[points.len() - 1]);
                    let long = away(a, b);
                    if long <= left + 1e-9 {
                        points.pop();
                        left -= long;
                    } else {
                        let part = (long - left) / long;
                        let last = points.len() - 1;
                        points[last] = [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
                        left = 0.0;
                    }
                }
            }
            let mut speed_now = 0.0;
            // (How much plastic a second the line before this one ended
            // with, when this one begins where that one stopped.)
            let before = flow_before.take().filter(|(end, _)| away(*end, points[0]) < 1.0).map(|(_, flow)| flow);
            let lengths: Vec<f64> = if s.small_flow && n > 0 && !path.closed && matches!(kind, Kind::Solid | Kind::Top) && path.width == 0.0 {
                points.windows(2).map(|w| away(w[0], w[1])).collect()
            } else {
                Vec::new()
            };
            // Every stretch with its speed and plastic, before any is written.
            // (A top that follows a slope: the height at each end of
            // every stretch, and slowly.)
            let lifted = matches!(kind, Kind::Top | Kind::Solid) && n > 0 && lift.len() == points.len() && !layer.spiral;
            let speed = if lifted { speed.min(25.0) } else { speed };
            let mut rises: Vec<[f64; 2]> = Vec::new();
            if lifted {
                let _ = writeln!(g, "G1 Z{:.3} F600", layer.z + lift[0]);
            }
            let mut pieces: Vec<(P, P, f64, f64)> = Vec::new();
            for (k, pair) in points.windows(2).enumerate() {
                let long = away(pair[0], pair[1]);
                if long < 1e-6 {
                    continue;
                }
                // (A very short line of a closed layer: less plastic. Not
                // the hop from one long line to the next.)
                let link = k > 0 && k + 1 < lengths.len() && long < s.width * 1.6 && lengths[k - 1] > long * 2.0 && lengths[k + 1] > long * 2.0;
                let per_mm = if !lengths.is_empty() && long < 10.0 && !link { per_mm * short_line(long) } else { per_mm };
                // (Wider here: it takes up a thin strip beside it.)
                let per_mm = match more.get(k) {
                    Some(extra) if *extra != 0.0 && per_mm > 0.0 => {
                        let wide = if path.width > 0.0 { path.width } else { wide };
                        per_mm * (1.0 + extra * h / ((wide - h).max(0.0) * h + std::f64::consts::PI * (h / 2.0).powi(2))).max(0.3)
                    }
                    _ => per_mm,
                };
                // (A line that hangs out over the layer below: slower the
                // further it hangs, down to well under the speed of a bridge
                // where it lies in the air altogether.)
                let speed = match slow.get(k) {
                    Some(1) if n > 0 => speed.min(s.bridge_speed * 1.5),
                    Some(2) if n > 0 => speed.min(s.bridge_speed),
                    Some(3) if n > 0 => speed.min(s.bridge_speed * 0.6),
                    _ => speed,
                };
                if lifted {
                    // (As much plastic as the line is high there.)
                    let per_mm = per_mm * ((h + (lift[k] + lift[k + 1]) / 2.0) / h).clamp(0.3, 1.6);
                    pieces.push((pair[0], pair[1], speed, per_mm));
                    rises.push([lift[k], lift[k + 1]]);
                    continue;
                }
                pieces.push((pair[0], pair[1], speed, per_mm));
            }
            // The plastic a second changing gently: where a slow stretch
            // and a fast one meet, the fast one in short steps that climb
            // to its speed, or come down from it.
            let jump = before.zip(pieces.first()).is_some_and(|(was, first)| first.2 * first.3 * thread > was + 0.5);
            if s.flow_slope > 0.0 && !lifted && (jump || pieces.windows(2).any(|w| (w[0].2 * w[0].3 - w[1].2 * w[1].3).abs() * thread > 0.5)) {
                let mut short: Vec<(P, P, f64, f64)> = Vec::new();
                for (a, b, speed, per_mm) in &pieces {
                    let count = (away(*a, *b) / 2.0).ceil().max(1.0) as usize;
                    for c in 0..count {
                        let at = |part: f64| [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
                        short.push((at(c as f64 / count as f64), at((c + 1) as f64 / count as f64), *speed, *per_mm));
                    }
                }
                let flow = |p: &(P, P, f64, f64)| p.2 * p.3 * thread;
                let limit = |short: &mut Vec<(P, P, f64, f64)>, k: usize, beside: usize| {
                    let (here, there) = (flow(&short[k]), flow(&short[beside]));
                    let most = there + s.flow_slope * away(short[k].0, short[k].1) / short[k].2.max(1.0);
                    if here > most && short[k].3 > 0.0 {
                        short[k].2 = (most / (short[k].3 * thread)).max(short[k].2.min(5.0));
                    }
                };
                // (From the line before: the first step climbs from what
                // that one ended with.)
                if let (true, Some(was)) = (jump, before) {
                    let most = was + s.flow_slope * away(short[0].0, short[0].1) / short[0].2.max(1.0);
                    if flow(&short[0]) > most && short[0].3 > 0.0 {
                        short[0].2 = (most / (short[0].3 * thread)).max(short[0].2.min(5.0));
                    }
                }
                for k in 1..short.len() {
                    limit(&mut short, k, k - 1);
                }
                for k in (0..short.len().saturating_sub(1)).rev() {
                    limit(&mut short, k, k + 1);
                }
                pieces = short;
            }
            // The line before this one was held back: where this one begins
            // at its end and asks less plastic a second, that one comes
            // down to it in steps. Then it is written.
            if let (Some((_, _, was)), Some(first), true) = (held.as_mut(), pieces.first(), before.is_some()) {
                let next = first.2 * first.3 * thread;
                if was.last().is_some_and(|last| last.2 * last.3 * thread > next + 0.5) {
                    let mut short: Pieces = Vec::new();
                    for (a, b, speed, per_mm) in was.iter() {
                        let count = (away(*a, *b) / 2.0).ceil().max(1.0) as usize;
                        for c in 0..count {
                            let at = |part: f64| [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
                            short.push((at(c as f64 / count as f64), at((c + 1) as f64 / count as f64), *speed, *per_mm));
                        }
                    }
                    let mut there = next;
                    for piece in short.iter_mut().rev() {
                        let most = there + s.flow_slope * away(piece.0, piece.1) / piece.2.max(1.0);
                        if piece.2 * piece.3 * thread <= most || piece.3 <= 0.0 {
                            break;
                        }
                        piece.2 = (most / (piece.3 * thread)).max(piece.2.min(5.0));
                        there = piece.2 * piece.3 * thread;
                    }
                    *was = short;
                }
            }
            put(&mut g, &mut moves, &mut held);
            flow_before = pieces.last().filter(|_| s.flow_slope > 0.0 && !lifted).map(|last| (last.1, last.2 * last.3 * thread));
            if s.flow_slope > 0.0 && !lifted {
                filament += pieces.iter().map(|p| away(p.0, p.1) * p.3).sum::<f64>();
                held = Some((g.len(), moves.len(), std::mem::take(&mut pieces)));
            }
            for (k, (from, to, speed, per_mm)) in pieces.into_iter().enumerate() {
                if (speed - speed_now).abs() > 0.008 {
                    let _ = writeln!(g, "G1 F{:.0}", speed * 60.0);
                    speed_now = speed;
                }
                let e = away(from, to) * per_mm;
                if let Some(rise) = rises.get(k) {
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} Z{:.3} E{:.5}", to[0], to[1], layer.z + rise[1], e);
                } else {
                    let _ = writeln!(g, "G1 X{:.3} Y{:.3} E{:.5}", to[0], to[1], e);
                }
                filament += e;
                moves.push(Move::line(from, to, speed));
            }
            if lifted {
                let _ = writeln!(g, "G1 Z{:.3} F600", layer.z);
            }
            at = points.last().copied();
            // (Tucked in: a step towards the nearest inner wall.)
            if s.seam_tuck && n > 0 && kind == Kind::OuterWall && path.closed && points.len() > 2 {
                let (a, b) = (points[points.len() - 2], points[points.len() - 1]);
                let long = away(a, b);
                if long > 1e-6 {
                    // (Square to the wall; at a corner, between its two sides.)
                    let (c, d) = (points[0], points[1]);
                    let on = away(c, d).max(1e-9);
                    let both = [(b[1] - a[1]) / long + (d[1] - c[1]) / on, (a[0] - b[0]) / long + (c[0] - d[0]) / on];
                    let size = both[0].hypot(both[1]);
                    let side = if size > 0.2 { [both[0] / size * s.width, both[1] / size * s.width] } else { [(b[1] - a[1]) / long * s.width, (a[0] - b[0]) / long * s.width] };
                    let near = |p: P| layer.paths.iter().filter(|other| other.kind == Kind::Wall).flat_map(|other| other.points.iter()).map(|q| away(p, *q)).fold(f64::MAX, f64::min);
                    let (one, other) = ([b[0] + side[0], b[1] + side[1]], [b[0] - side[0], b[1] - side[1]]);
                    let (d1, d2) = (near(one), near(other));
                    if d1.min(d2) < s.width * 30.0 && (d1 - d2).abs() > 1e-6 {
                        let to = if d1 < d2 { one } else { other };
                        let to = [b[0] + (to[0] - b[0]) * 0.6, b[1] + (to[1] - b[1]) * 0.6];
                        let _ = writeln!(g, "G1 X{:.3} Y{:.3} F{:.0}", to[0], to[1], speed * 60.0);
                        moves.push(Move::line(b, to, speed));
                        at = Some(to);
                    }
                }
            }
            // (Wiped back along an open line; along a round one, on over
            // its beginning.)
            trail = points;
            if !path.closed {
                trail.reverse();
            }
        }
        if let Some(was) = object_now.take() {
            let _ = writeln!(g, "EXCLUDE_OBJECT_END NAME=part_{}", was + 1);
        }
        spiral_before = layer.spiral;
        if !layer.spiral {
            ring_before.clear();
        }
    }
    put(&mut g, &mut moves, &mut held);
    if retract > 0.0 {
        let _ = if s.firmware_retract { writeln!(g, "G10") } else { writeln!(g, "G1 E-{:.3} F{:.0}", retract, s.retract_speed * 60.0) };
    }
    let so_far = took(&moves, s.accel);
    let seconds = so_far.last().copied().unwrap_or(0.0);
    if s.progress && seconds > 0.0 {
        // (Now the whole time is known: how far, and how many minutes to
        // go, written in at every layer.)
        let mut told = String::with_capacity(g.len() + marks.len() * 16 + 16);
        let mut from = 0;
        for (at, move_then) in &marks {
            let so_far = so_far[*move_then];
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
    if s.accel > 0.0 {
        let _ = writeln!(g, "; (speeding up and slowing down counted, at {:.0} mm/s2)", s.accel);
    }
    let g = if s.arcs { crate::arcs::weld(&g, 0.03) } else { g };
    Sliced { gcode: g, layers: layers.len(), filament_mm: filament, seconds, travel_mm: travel }
}

/// The point of a closed round nearest to `p`.
fn nearest_on_ring(ring: &[P], p: P) -> P {
    let (mut best, mut least) = (ring[0], f64::MAX);
    for a in 0..ring.len() {
        let (from, to) = (ring[a], ring[(a + 1) % ring.len()]);
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let long2 = dx * dx + dy * dy;
        let t = if long2 > 1e-18 { (((p[0] - from[0]) * dx + (p[1] - from[1]) * dy) / long2).clamp(0.0, 1.0) } else { 0.0 };
        let q = [from[0] + dx * t, from[1] + dy * t];
        let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        if d < least {
            (best, least) = (q, d);
        }
    }
    best
}

/// What part of its plastic a line of a closed layer of this length
/// gets: measured values, straight in between.
pub(crate) fn short_line(long: f64) -> f64 {
    const TABLE: [(f64, f64); 10] =
        [(0.0, 0.0), (0.2, 0.4444), (0.4, 0.6145), (0.6, 0.7059), (0.8, 0.7619), (1.5, 0.8571), (2.0, 0.8889), (3.0, 0.9231), (5.0, 0.952), (10.0, 1.0)];
    for pair in TABLE.windows(2) {
        if long <= pair[1].0 {
            return pair[0].1 + (pair[1].1 - pair[0].1) * (long - pair[0].0) / (pair[1].0 - pair[0].0);
        }
    }
    1.0
}

/// One move of the nozzle: how far, which way, how fast; or a wait.
struct Move {
    long: f64,
    way: P,
    speed: f64,
    wait: f64,
}

impl Move {
    fn line(a: P, b: P, speed: f64) -> Move {
        let long = away(a, b);
        let way = if long > 1e-9 { [(b[0] - a[0]) / long, (b[1] - a[1]) / long] } else { [0.0, 0.0] };
        Move { long, way, speed: speed.max(0.1), wait: 0.0 }
    }

    /// Standing still for so many seconds (pulling back plastic, going up).
    fn still(wait: f64) -> Move {
        Move { long: 0.0, way: [0.0, 0.0], speed: 0.0, wait }
    }
}

/// How long the print has taken before each move, and after the last, in
/// seconds. With `accel` (mm/s²) the nozzle has to speed up and slow
/// down: it goes round a corner only as fast as the turn allows, the way
/// Klipper works it out, and a short line never reaches its speed.
fn took(moves: &[Move], accel: f64) -> Vec<f64> {
    let n = moves.len();
    let mut at = Vec::with_capacity(n + 1);
    let mut t = 0.0;
    if accel <= 0.0 {
        for m in moves {
            at.push(t);
            t += m.wait + if m.long > 0.0 { m.long / m.speed } else { 0.0 };
        }
        at.push(t);
        return at;
    }
    // The speed (squared) at which each move may begin.
    let deviation = 25.0 * (std::f64::consts::SQRT_2 - 1.0) / accel;
    let mut begin = vec![0.0f64; n + 1];
    for i in 1..n {
        let (a, b) = (&moves[i - 1], &moves[i]);
        if a.long <= 0.0 || b.long <= 0.0 {
            continue;
        }
        let cos = -(a.way[0] * b.way[0] + a.way[1] * b.way[1]);
        let most = a.speed.min(b.speed).powi(2);
        begin[i] = if cos > 0.999999 {
            0.0
        } else {
            let half = (0.5 * (1.0 - cos)).max(0.0).sqrt();
            if half > 0.999999 { most } else { most.min(deviation * half / (1.0 - half) * accel) }
        };
    }
    for i in (0..n).rev() {
        begin[i] = begin[i].min(begin[i + 1] + 2.0 * accel * moves[i].long);
    }
    for i in 0..n {
        begin[i + 1] = begin[i + 1].min(begin[i] + 2.0 * accel * moves[i].long);
    }
    for (i, m) in moves.iter().enumerate() {
        at.push(t);
        t += m.wait;
        if m.long <= 0.0 {
            continue;
        }
        let (v0, v1) = (begin[i].sqrt(), begin[i + 1].sqrt());
        let top = m.speed.powi(2).min((2.0 * accel * m.long + begin[i] + begin[i + 1]) / 2.0).max(begin[i]).max(begin[i + 1]);
        let peak = top.sqrt();
        let ramps = (2.0 * top - begin[i] - begin[i + 1]) / (2.0 * accel);
        t += (peak - v0) / accel + (peak - v1) / accel + (m.long - ramps).max(0.0) / peak.max(0.1);
    }
    at.push(t);
    at
}

/// Whether the straight line from `a` to `b` stays inside the shapes.
fn stays_in(shapes: &crate::Shapes, a: P, b: P) -> bool {
    if shapes.is_empty() || !crate::fill::inside(shapes, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]) {
        return false;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    !shapes.iter().flatten().any(|contour| {
        (0..contour.len()).any(|e| {
            let (p, q) = (contour[e], contour[(e + 1) % contour.len()]);
            let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
            let cross = dx * ey - dy * ex;
            if cross.abs() < 1e-12 {
                return false;
            }
            let t = ((p[0] - a[0]) * ey - (p[1] - a[1]) * ex) / cross;
            let u = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx) / cross;
            // (An end right on the wall does not count as crossing it.)
            t > 0.02 && t < 0.98 && (0.0..1.0).contains(&u)
        })
    })
}

/// A way from `a` to `b` that stays in the part: where the straight line
/// leaves it and comes back in through the same edge, along that edge the
/// short way round. Nothing when the straight line stays inside anyway,
/// when either end is outside, or when going round is far longer.
fn inside_way(shapes: &crate::Shapes, a: P, b: P) -> Option<Vec<P>> {
    if !crate::fill::inside(shapes, a) || !crate::fill::inside(shapes, b) {
        return None;
    }
    let contours: Vec<&Vec<P>> = shapes.iter().flatten().filter(|c| c.len() >= 3).collect();
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    // Where the line crosses an edge: how far along it, which outline,
    // which edge.
    let mut hits: Vec<(f64, usize, usize)> = Vec::new();
    for (c, contour) in contours.iter().enumerate() {
        for e in 0..contour.len() {
            let (p, q) = (contour[e], contour[(e + 1) % contour.len()]);
            let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
            let cross = dx * ey - dy * ex;
            if cross.abs() < 1e-12 {
                continue;
            }
            let t = ((p[0] - a[0]) * ey - (p[1] - a[1]) * ex) / cross;
            let u = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx) / cross;
            if t > 0.0 && t < 1.0 && (0.0..1.0).contains(&u) {
                hits.push((t, c, e));
            }
        }
    }
    if hits.is_empty() || hits.len() % 2 != 0 {
        return None;
    }
    hits.sort_by(|x, y| x.0.total_cmp(&y.0));
    let at = |t: f64| [a[0] + dx * t, a[1] + dy * t];
    let long = |way: &[P]| way.windows(2).map(|w| away(w[0], w[1])).sum::<f64>();
    let mut way = Vec::new();
    for pair in hits.chunks_exact(2) {
        let ((t1, c, e1), (t2, c2, e2)) = (pair[0], pair[1]);
        if c != c2 {
            return None;
        }
        let (contour, count) = (contours[c], contours[c].len());
        let (out, back) = (at(t1), at(t2));
        // On round the outline, or back round it: whichever is shorter.
        let mut on = vec![out];
        let mut k = (e1 + 1) % count;
        while e1 != e2 {
            on.push(contour[k]);
            if k == e2 {
                break;
            }
            k = (k + 1) % count;
        }
        on.push(back);
        let mut other = vec![out];
        let mut k = e1;
        while e1 != e2 {
            other.push(contour[k]);
            if k == (e2 + 1) % count {
                break;
            }
            k = (k + count - 1) % count;
        }
        other.push(back);
        way.extend(if long(&on) <= long(&other) { on } else { other });
    }
    let straight = away(a, b);
    let mut all = vec![a];
    all.extend(way.iter().copied());
    all.push(b);
    if long(&all) > straight * 4.0 + 20.0 {
        return None;
    }
    Some(way)
}

/// A list with a value per piece of a round, begun anew inside piece
/// `k`: that piece comes first and last.
trait Turn {
    fn turn(&mut self, k: usize, count: usize);
}

impl<T: Copy> Turn for Vec<T> {
    fn turn(&mut self, k: usize, count: usize) {
        if self.len() == count {
            self.rotate_left(k);
            self.push(self[0]);
        }
    }
}
