//! Curves written as arcs: runs of short straight lines that lie on one
//! circle become a single `G2` or `G3`, and back again.

type P = [f64; 2];

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The number after a letter in a line of G-code.
fn word(code: &str, tag: char) -> Option<f64> {
    code.split_whitespace().skip(1).find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse().ok())
}

/// The circle through three points: its middle and how big it is.
fn circle(a: P, b: P, c: P) -> Option<(P, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let (a2, b2, c2) = (a[0] * a[0] + a[1] * a[1], b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
    let mid = [(a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d, (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d];
    Some((mid, dist(mid, a)))
}

/// Whether these points, each with the plastic of the line that leads to
/// it, lie on one arc to within `off` mm: its middle and whether it
/// turns clockwise.
fn fits(points: &[P], plastic: &[f64], off: f64) -> Option<(P, bool)> {
    let (mid, r) = circle(points[0], points[points.len() / 2], points[points.len() - 1])?;
    if !(0.3..=2000.0).contains(&r) {
        return None;
    }
    let (mut turned, mut way) = (0.0f64, 0.0f64);
    let per_mm = plastic.iter().sum::<f64>() / points.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>().max(1e-9);
    for (pair, e) in points.windows(2).zip(plastic) {
        let half = [(pair[0][0] + pair[1][0]) / 2.0, (pair[0][1] + pair[1][1]) / 2.0];
        let long = dist(pair[0], pair[1]);
        if (dist(mid, pair[1]) - r).abs() > off || (dist(mid, half) - r).abs() > off || long < 1e-6 {
            return None;
        }
        // (The same way round all along, never a big step at once, and
        // as much plastic to the mm everywhere.)
        let (u, v) = ([pair[0][0] - mid[0], pair[0][1] - mid[1]], [pair[1][0] - mid[0], pair[1][1] - mid[1]]);
        let step = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        if step.abs() > 1.0 || (way != 0.0 && step.signum() != way) || (e / long / per_mm - 1.0).abs() > 0.03 {
            return None;
        }
        way = step.signum();
        turned += step.abs();
    }
    (turned <= 4.5).then_some((mid, way < 0.0))
}

/// The same G-code with round stretches as arcs. Only plain printing
/// moves in one plane are taken together (`G1 X Y E`, with relative
/// extrusion), three or more at a time, and only where every point and
/// the middle of every line lies within `off` mm of the arc.
pub fn weld(text: &str, off: f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at: Option<P> = None;
    let mut relative = false;
    // (The lines waiting to be taken together: where each ends, its
    // plastic and its own text.)
    let mut run: Vec<(P, f64, &str)> = Vec::new();
    let mut from: Option<P> = None;
    let flush = |out: &mut String, from: Option<P>, run: &mut Vec<(P, f64, &str)>| {
        let Some(start) = from else {
            for (_, _, line) in run.drain(..) {
                out.push_str(line);
                out.push('\n');
            }
            return;
        };
        let points: Vec<P> = std::iter::once(start).chain(run.iter().map(|r| r.0)).collect();
        let plastic: Vec<f64> = run.iter().map(|r| r.1).collect();
        let mut i = 0;
        while i < run.len() {
            // (The longest stretch from here that is one arc.)
            let mut best: Option<(usize, P, bool)> = None;
            let mut j = i + 3;
            while j <= run.len() && j - i <= 120 {
                match fits(&points[i..=j], &plastic[i..j], off) {
                    Some((mid, clockwise)) => best = Some((j, mid, clockwise)),
                    None => break,
                }
                j += 1;
            }
            match best {
                Some((j, mid, clockwise)) => {
                    let (a, b) = (points[i], points[j]);
                    // (Never "-0.000".)
                    let tidy = |v: f64| if v.abs() < 0.0005 { 0.0 } else { v };
                    out.push_str(&format!("G{} X{:.3} Y{:.3} I{:.3} J{:.3} E{:.5}\n", if clockwise { 2 } else { 3 }, b[0], b[1], tidy(mid[0] - a[0]), tidy(mid[1] - a[1]), plastic[i..j].iter().sum::<f64>()));
                    i = j;
                }
                None => {
                    out.push_str(run[i].2);
                    out.push('\n');
                    i += 1;
                }
            }
        }
        run.clear();
    };
    for line in text.lines() {
        let code = line.split(';').next().unwrap_or("").trim_end();
        let mut words = code.split_whitespace();
        let command = words.next().unwrap_or("");
        // (A plain printing move: nothing but X, Y and plastic.)
        let plain = command == "G1" && relative && code.split_whitespace().count() == 4 && code.len() == line.len();
        if let (true, Some(x), Some(y), Some(e)) = (plain, word(code, 'X'), word(code, 'Y'), word(code, 'E')) {
            if e > 0.0 && at.is_some() {
                if run.is_empty() {
                    from = at;
                }
                run.push(([x, y], e, line));
                at = Some([x, y]);
                continue;
            }
        }
        flush(&mut out, from, &mut run);
        match command {
            "M83" => relative = true,
            "M82" => relative = false,
            "G0" | "G1" | "G2" | "G3" => {
                if let Some(before) = at {
                    at = Some([word(code, 'X').unwrap_or(before[0]), word(code, 'Y').unwrap_or(before[1])]);
                } else if let (Some(x), Some(y)) = (word(code, 'X'), word(code, 'Y')) {
                    at = Some([x, y]);
                }
            }
            // (After homing and the like, where the nozzle is is not known.)
            "G28" | "G92" if word(code, 'X').is_some() || word(code, 'Y').is_some() || command == "G28" => at = None,
            _ => {}
        }
        out.push_str(line);
        out.push('\n');
    }
    flush(&mut out, from, &mut run);
    out
}

/// The same G-code with every arc as short straight lines again, none
/// further than `off` mm from the arc: for tools that only know lines.
pub fn straighten(text: &str, off: f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at: Option<P> = None;
    for line in text.lines() {
        let code = line.split(';').next().unwrap_or("").trim_end();
        let command = code.split_whitespace().next().unwrap_or("");
        if let ("G2" | "G3", Some(start)) = (command, at) {
            let to = [word(code, 'X').unwrap_or(start[0]), word(code, 'Y').unwrap_or(start[1])];
            let mid = [start[0] + word(code, 'I').unwrap_or(0.0), start[1] + word(code, 'J').unwrap_or(0.0)];
            let r = dist(mid, start);
            let (u, v) = ([start[0] - mid[0], start[1] - mid[1]], [to[0] - mid[0], to[1] - mid[1]]);
            let mut turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            if command == "G2" && turn >= 0.0 {
                turn -= std::f64::consts::TAU;
            } else if command == "G3" && turn <= 0.0 {
                turn += std::f64::consts::TAU;
            }
            let per = 2.0 * (1.0 - (off / r.max(1e-9)).min(1.0)).acos().max(0.02);
            let count = ((turn.abs() / per).ceil() as usize).max(1);
            let (e, begin) = (word(code, 'E'), u[1].atan2(u[0]));
            if let Some(f) = word(code, 'F') {
                out.push_str(&format!("G1 F{f}\n"));
            }
            for k in 1..=count {
                let p = if k == count { to } else { let a = begin + turn * k as f64 / count as f64; [mid[0] + r * a.cos(), mid[1] + r * a.sin()] };
                match e {
                    Some(e) => out.push_str(&format!("G1 X{:.3} Y{:.3} E{:.5}\n", p[0], p[1], e / count as f64)),
                    None => out.push_str(&format!("G1 X{:.3} Y{:.3}\n", p[0], p[1])),
                }
            }
            at = Some(to);
            continue;
        }
        if matches!(command, "G0" | "G1") {
            if let Some(before) = at {
                at = Some([word(code, 'X').unwrap_or(before[0]), word(code, 'Y').unwrap_or(before[1])]);
            } else if let (Some(x), Some(y)) = (word(code, 'X'), word(code, 'Y')) {
                at = Some([x, y]);
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_stretch_becomes_one_arc_and_straight_lines_stay() {
        // A straight line, then a quarter circle of 10 mm in 18 steps,
        // then straight on.
        let mut text = String::from("M83\nG1 X0.000 Y0.000 F3000\nG1 X10.000 Y0.000 E0.50000\n");
        for k in 1..=18 {
            let a = (k as f64 * 5.0).to_radians();
            text.push_str(&format!("G1 X{:.3} Y{:.3} E{:.5}\n", 10.0 + 10.0 * a.sin(), 10.0 - 10.0 * a.cos(), 0.0436));
        }
        text.push_str("G1 X20.000 Y30.000 E1.00000\n");
        let welded = weld(&text, 0.03);
        let arcs: Vec<&str> = welded.lines().filter(|l| l.starts_with("G3") || l.starts_with("G2")).collect();
        assert_eq!(arcs.len(), 1, "{welded}");
        // Counter-clockwise, to the end of the quarter, round (10, 10),
        // with all the plastic of its lines.
        assert!(arcs[0].starts_with("G3 X20.000 Y10.000 I0.000 J10.000 E0.7848"), "{}", arcs[0]);
        assert!(welded.contains("G1 X10.000 Y0.000 E0.50000") && welded.contains("G1 X20.000 Y30.000 E1.00000"));
        assert!(welded.lines().count() < text.lines().count() - 15);
        // And back: lines again, on the same curve, with the same plastic.
        let back = straighten(&welded, 0.01);
        assert!(!back.contains("G3"));
        let plastic = |t: &str| t.lines().filter_map(|l| word(l, 'E')).sum::<f64>();
        assert!((plastic(&back) - plastic(&text)).abs() < 1e-3);
        for line in back.lines().filter(|l| l.starts_with("G1 X")).skip(2) {
            let p = [word(line, 'X').unwrap(), word(line, 'Y').unwrap()];
            if p[0] > 10.0 && p[1] <= 10.0 {
                assert!((dist(p, [10.0, 10.0]) - 10.0).abs() < 0.01, "{line}");
            }
        }
        // Without relative extrusion, or with a height in the line,
        // nothing is touched.
        assert_eq!(weld(&text.replace("M83\n", ""), 0.03), text.replace("M83\n", ""));
        let rising = text.replace(" E0.04360", " Z1.0 E0.04360");
        assert_eq!(weld(&rising, 0.03), rising);
    }
}
