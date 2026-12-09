//! A drawing sheet of a blueprint: its front, side and top drawings on
//! one A4 page (SVG) with the main sizes, a table of the round holes and
//! bosses, and a title strip. The views are laid out the European way
//! (first angle): the view from above below the front view, the view
//! from the right to its left.

use crate::{tidy, trace, Blueprint, Build, Mesh, View};

const PAGE: [f32; 2] = [297.0, 210.0];
const EDGE: f32 = 10.0;
const STRIP: f32 = 14.0;
const TABLE: f32 = 64.0;
const TEXT: f32 = 3.2;

/// A size as it is written on a drawing: no needless zeros.
fn mm(v: f32) -> String {
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// How big the part is drawn: the largest usual scale that fits.
fn scale_for(need: impl Fn(f32) -> [f32; 2], room: [f32; 2]) -> (f32, &'static str) {
    const SCALES: [(f32, &str); 10] = [
        (20.0, "20:1"),
        (10.0, "10:1"),
        (5.0, "5:1"),
        (2.0, "2:1"),
        (1.0, "1:1"),
        (0.5, "1:2"),
        (0.2, "1:5"),
        (0.1, "1:10"),
        (0.05, "1:20"),
        (0.02, "1:50"),
    ];
    SCALES
        .into_iter()
        .find(|(s, _)| {
            let n = need(*s);
            n[0] <= room[0] && n[1] <= room[1]
        })
        .unwrap_or(SCALES[9])
}

struct Round {
    view: View,
    at: [f32; 2],
    across: f32,
    what: String,
}

/// Which of the part's directions run across and up a view.
fn axes(view: View) -> (usize, usize) {
    match view {
        View::Front => (0, 2),
        View::Side => (1, 2),
        View::Top => (0, 1),
    }
}

/// The outline of the solid as seen in a view, in mm: its shadow on a
/// fine grid, walked around.
fn shadow(mesh: &Mesh, view: View, lo: [f32; 2], hi: [f32; 2]) -> Vec<Vec<[f32; 2]>> {
    let (a, b) = axes(view);
    let px = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 1400.0).max(0.005);
    let (gw, gh) = (((hi[0] - lo[0]) / px).ceil() as usize + 2, ((hi[1] - lo[1]) / px).ceil() as usize + 2);
    let mut mask = vec![false; gw * gh];
    for t in 0..mesh.triangles.len() {
        let p = mesh.corners(t).map(|c| [(c[a] - lo[0]) / px + 1.0, (c[b] - lo[1]) / px + 1.0]);
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let low = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MAX, f32::min).floor().max(0.0) as usize);
        let high = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MIN, f32::max).ceil() as usize);
        for y in low[1]..high[1].min(gh) {
            for x in low[0]..high[0].min(gw) {
                let c = [x as f32 + 0.5, y as f32 + 0.5];
                let side = |i: usize, j: usize| {
                    ((p[j][0] - p[i][0]) * (c[1] - p[i][1]) - (p[j][1] - p[i][1]) * (c[0] - p[i][0])) * area.signum()
                };
                if side(0, 1) >= 0.0 && side(1, 2) >= 0.0 && side(2, 0) >= 0.0 {
                    mask[y * gw + x] = true;
                }
            }
        }
    }
    trace::outlines(&mask, gw, gh)
        .iter()
        .map(|outline| {
            trace::simplify(outline, 0.75)
                .into_iter()
                .map(|q| [lo[0] + (q[0] - 1.0) * px, lo[1] + (q[1] - 1.0) * px])
                .collect()
        })
        .collect()
}

/// The edges of the solid that can be seen in a view, in mm, as short
/// pieces: where two faces meet at an angle, and where a round face
/// turns out of sight. Pieces behind other parts of the solid are left out.
fn edges(mesh: &Mesh, view: View, lo: [f32; 2], hi: [f32; 2]) -> Vec<[[f32; 2]; 2]> {
    let (a, b) = axes(view);
    // Which way is towards the eye.
    let (c, sign) = match view {
        View::Front => (1, -1.0),
        View::Side => (0, 1.0),
        View::Top => (2, 1.0),
    };
    let px = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 1400.0).max(0.005);
    let (gw, gh) = (((hi[0] - lo[0]) / px).ceil() as usize + 2, ((hi[1] - lo[1]) / px).ceil() as usize + 2);
    let flat = |q: [f32; 3]| [(q[a] - lo[0]) / px + 1.0, (q[b] - lo[1]) / px + 1.0, sign * q[c] / px];
    // How near the solid is at every place of the grid.
    let mut near = vec![f32::MIN; gw * gh];
    for t in 0..mesh.triangles.len() {
        let p = mesh.corners(t).map(flat);
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let low = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MAX, f32::min).floor().max(0.0) as usize);
        let high = [0, 1].map(|k| p.iter().map(|q| q[k]).fold(f32::MIN, f32::max).ceil() as usize);
        for y in low[1]..high[1].min(gh) {
            for x in low[0]..high[0].min(gw) {
                let at = [x as f32 + 0.5, y as f32 + 0.5];
                let part = |i: usize, j: usize| {
                    ((p[i][0] - at[0]) * (p[j][1] - at[1]) - (p[j][0] - at[0]) * (p[i][1] - at[1])) / area
                };
                let w = [part(1, 2), part(2, 0), part(0, 1)];
                if w.iter().all(|v| *v >= 0.0) {
                    let cell = &mut near[y * gw + x];
                    *cell = cell.max(w[0] * p[0][2] + w[1] * p[1][2] + w[2] * p[2][2]);
                }
            }
        }
    }
    // The two faces at every edge (corners at the same place count as one).
    let mut names: std::collections::HashMap<[i32; 3], u32> = std::collections::HashMap::new();
    let name: Vec<u32> = mesh
        .vertices
        .iter()
        .map(|v| {
            let next = names.len() as u32;
            *names.entry(v.map(|c| (c * 2000.0).round() as i32)).or_insert(next)
        })
        .collect();
    let mut at_edge: std::collections::HashMap<(u32, u32), Vec<u32>> = std::collections::HashMap::new();
    for (t, corners) in mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            let (i, j) = (name[corners[k] as usize], name[corners[(k + 1) % 3] as usize]);
            if i != j {
                at_edge.entry((i.min(j), i.max(j))).or_default().push(t as u32);
            }
        }
    }
    let mut place = vec![[0.0f32; 3]; names.len()];
    for (v, n) in mesh.vertices.iter().zip(&name) {
        place[*n as usize] = *v;
    }
    let unit = |t: u32| {
        let n = mesh.normal(t as usize);
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let mut seen = Vec::new();
    for ((i, j), faces) in &at_edge {
        if faces.len() != 2 {
            continue;
        }
        let (n1, n2) = (unit(faces[0]), unit(faces[1]));
        let (f1, f2) = (sign * n1[c], sign * n2[c]);
        let bend = n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2];
        let turns_away = (f1 > 1e-4) != (f2 > 1e-4);
        let sharp = bend < 0.82 && (f1 > 1e-4 || f2 > 1e-4);
        if !turns_away && !sharp {
            continue;
        }
        let (p, q) = (flat(place[*i as usize]), flat(place[*j as usize]));
        let steps = ((q[0] - p[0]).hypot(q[1] - p[1]).ceil() as usize).max(1);
        let shows = |k: usize| {
            let t = (k as f32 + 0.5) / steps as f32;
            let at = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t];
            let (x, y) = (at[0] as isize, at[1] as isize);
            // In front of the farthest thing around it: not behind a face.
            let mut behind = f32::MAX;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y) = (x + dx, y + dy);
                    let there = if x < 0 || y < 0 || x as usize >= gw || y as usize >= gh {
                        f32::MIN
                    } else {
                        near[y as usize * gw + x as usize]
                    };
                    behind = behind.min(there);
                }
            }
            at[2] + 1.5 >= behind
        };
        let mut from = None;
        for k in 0..=steps {
            let on = k < steps && shows(k);
            match (from, on) {
                (None, true) => from = Some(k),
                (Some(start), false) => {
                    let ends = [start, k].map(|e| {
                        let t = e as f32 / steps as f32;
                        [lo[0] + (p[0] + (q[0] - p[0]) * t - 1.0) * px, lo[1] + (p[1] + (q[1] - p[1]) * t - 1.0) * px]
                    });
                    seen.push(ends);
                    from = None;
                }
                _ => {}
            }
        }
    }
    seen
}

/// The sheet as an SVG document, from the drawings alone.
pub fn svg(bp: &Blueprint, name: &str) -> String {
    sheet(bp, name, None)
}

/// The sheet with the outer shape of every view taken from the solid
/// itself, so bumps, slopes and tilted shapes show as they are.
pub fn svg_of(bp: &Blueprint, name: &str, solid: &Mesh) -> String {
    sheet(bp, name, Some(solid))
}

fn sheet(bp: &Blueprint, name: &str, solid: Option<&Mesh>) -> String {
    let turned = bp.build == Build::Turned;
    // The room the part takes: the block, and whatever sticks out of it.
    let (mut low, mut high) = ([0.0f32; 3], [bp.width, bp.depth, bp.height]);
    if let Some((lo, hi)) = solid.and_then(Mesh::bounds) {
        for k in 0..3 {
            (low[k], high[k]) = (low[k].min(lo[k]), high[k].max(hi[k]));
        }
    }
    let [w, d, h] = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
    // Round holes and bosses, for the table.
    let mut rounds: Vec<Round> = Vec::new();
    let views: &[View] = if turned { &[View::Front] } else { &[View::Front, View::Side, View::Top] };
    for &view in views {
        let size = bp.view_size(view);
        for hole in bp.shape(view).loops.iter().skip(1) {
            if let Some((at, r)) = tidy::as_circle(hole, size) {
                rounds.push(Round { view, at, across: r * 2.0, what: "through".into() });
            }
        }
        for i in bp.details_in(view) {
            let detail = &bp.details[i];
            if detail.more.off || detail.more.open || detail.more.sweep > 0.0 {
                continue;
            }
            if let Some((at, r)) = tidy::as_circle(&detail.outline, size) {
                let what = if detail.raise < 0.0 {
                    format!("{} deep", mm(-detail.raise))
                } else {
                    format!("{} high", mm(detail.raise))
                };
                rounds.push(Round { view, at, across: r * 2.0, what });
            }
        }
    }
    let table = if rounds.is_empty() { 0.0 } else { TABLE };
    let room = [PAGE[0] - 2.0 * EDGE - table, PAGE[1] - 2.0 * EDGE - STRIP];
    // Paper around the views: sizes at the left and on top, a gap between.
    let (gap, left, top, rest) = (26.0, 18.0, 18.0, 8.0);
    let need = |s: f32| {
        if turned {
            [s * w + left + rest, s * h + top + rest]
        } else {
            [s * (w + d) + gap + left + rest, s * (h + d) + gap + top + rest]
        }
    };
    let (s, scale) = scale_for(need, room);
    let n = need(s);
    let x0 = EDGE + (room[0] - n[0]) / 2.0 + left;
    let y0 = EDGE + (room[1] - n[1]) / 2.0 + top;
    // Lower left corner of each view on the paper.
    let corner = |view: View| -> [f32; 2] {
        if turned {
            return [x0, y0 + s * h];
        }
        match view {
            View::Side => [x0, y0 + s * h],
            View::Front => [x0 + s * d + gap, y0 + s * h],
            View::Top => [x0 + s * d + gap, y0 + s * h + gap + s * d],
        }
    };
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\" \
         font-family=\"sans-serif\" font-size=\"{TEXT}\" fill=\"none\" stroke=\"#000\" stroke-linejoin=\"round\">\n",
        PAGE[0], PAGE[1], PAGE[0], PAGE[1]
    ));
    out.push_str(&format!("<rect width=\"{}\" height=\"{}\" fill=\"#fff\" stroke=\"none\"/>\n", PAGE[0], PAGE[1]));
    out.push_str(&format!(
        "<rect x=\"{EDGE}\" y=\"{EDGE}\" width=\"{}\" height=\"{}\" stroke-width=\"0.5\"/>\n",
        PAGE[0] - 2.0 * EDGE,
        PAGE[1] - 2.0 * EDGE
    ));
    let text = |out: &mut String, at: [f32; 2], anchor: &str, size: f32, turn: bool, words: &str| {
        let turn = if turn { format!(" transform=\"rotate(-90 {:.2} {:.2})\"", at[0], at[1]) } else { String::new() };
        out.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"{anchor}\" font-size=\"{size}\" fill=\"#000\" stroke=\"none\"{turn}>{}</text>\n",
            at[0],
            at[1],
            safe(words)
        ));
    };
    let arrow = |out: &mut String, tip: [f32; 2], along: [f32; 2]| {
        let (l, half) = (2.4, 0.45);
        let back = [tip[0] - along[0] * l, tip[1] - along[1] * l];
        let side = [-along[1] * half, along[0] * half];
        out.push_str(&format!(
            "<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z\" fill=\"#000\" stroke=\"none\"/>\n",
            tip[0],
            tip[1],
            back[0] + side[0],
            back[1] + side[1],
            back[0] - side[0],
            back[1] - side[1]
        ));
    };
    // A size across: between x `a` and `b`, written on a line at y `line`,
    // with thin lines up from the part at y `from`.
    let across = |out: &mut String, a: f32, b: f32, from: f32, line: f32, words: &str| {
        let over = if line < from { -1.5 } else { 1.5 };
        out.push_str(&format!(
            "<path d=\"M{a:.2} {from:.2}V{:.2}M{b:.2} {from:.2}V{:.2}M{:.2} {line:.2}H{:.2}\" stroke-width=\"0.18\"/>\n",
            line + over,
            line + over,
            a - if b - a < 7.0 { 4.0 } else { 0.0 },
            b + if b - a < 7.0 { 4.0 } else { 0.0 }
        ));
        // (A small size has its arrows outside, pointing in.)
        let way = if b - a < 7.0 { -1.0 } else { 1.0 };
        arrow(out, [a, line], [-way, 0.0]);
        arrow(out, [b, line], [way, 0.0]);
        text(out, [(a + b) / 2.0, line - 1.2], "middle", TEXT, false, words);
    };
    // A size upright: between y `a` and `b`, on a line at x `line`.
    let upright = |out: &mut String, a: f32, b: f32, from: f32, line: f32, words: &str| {
        out.push_str(&format!(
            "<path d=\"M{from:.2} {a:.2}H{:.2}M{from:.2} {b:.2}H{:.2}M{line:.2} {:.2}V{:.2}\" stroke-width=\"0.18\"/>\n",
            line - 1.5,
            line - 1.5,
            a - if b - a < 7.0 { 4.0 } else { 0.0 },
            b + if b - a < 7.0 { 4.0 } else { 0.0 }
        ));
        let way = if b - a < 7.0 { -1.0 } else { 1.0 };
        arrow(out, [line, a], [0.0, -way]);
        arrow(out, [line, b], [0.0, way]);
        text(out, [line - 1.2, (a + b) / 2.0], "middle", TEXT, true, words);
    };
    for &view in views {
        let size = bp.view_size(view);
        let c = corner(view);
        let (a, b) = axes(view);
        let (from, to) = ([low[a], low[b]], [high[a], high[b]]);
        let on_paper = |p: [f32; 2]| [c[0] + (p[0] - from[0]) * s, c[1] - (p[1] - from[1]) * s];
        let place = |p: [f32; 2]| on_paper([p[0] * size[0], p[1] * size[1]]);
        // The solid's own outline in place of the drawn outside and holes.
        let shadows = solid.map(|mesh| shadow(mesh, view, from, to));
        if let Some(mesh) = solid {
            let mut path = String::new();
            for [p, q] in edges(mesh, view, from, to) {
                let (p, q) = (on_paper(p), on_paper(q));
                path.push_str(&format!("M{:.2} {:.2}L{:.2} {:.2}", p[0], p[1], q[0], q[1]));
            }
            out.push_str(&format!("<path d=\"{path}\" stroke-width=\"0.25\" stroke-linecap=\"round\"/>\n"));
        }
        for outline in shadows.iter().flatten() {
            let mut path = String::new();
            for (i, p) in outline.iter().enumerate() {
                let at = on_paper(*p);
                path.push_str(&format!("{}{:.2} {:.2}", if i == 0 { "M" } else { "L" }, at[0], at[1]));
            }
            out.push_str(&format!("<path d=\"{path}Z\" stroke-width=\"0.5\"/>\n"));
        }
        let line = |points: &[[f32; 2]], closed: bool| -> String {
            let mut path = String::new();
            for (i, p) in points.iter().enumerate() {
                let at = place(*p);
                path.push_str(&format!("{}{:.2} {:.2}", if i == 0 { "M" } else { "L" }, at[0], at[1]));
            }
            if closed {
                path.push('Z');
            }
            path
        };
        for (i, outline) in bp.shape(view).loops.iter().enumerate().filter(|_| shadows.is_none()) {
            out.push_str(&format!(
                "<path d=\"{}\" stroke-width=\"{}\"/>\n",
                line(outline, true),
                if i == 0 { 0.5 } else { 0.35 }
            ));
        }
        for i in bp.details_in(view) {
            let detail = &bp.details[i];
            // (With the solid, what can be seen is already drawn from it.)
            if detail.more.off || (shadows.is_some() && detail.faces().0) {
                continue;
            }
            // (Only on the far face: hidden from here, so dashed.)
            let hidden = if detail.faces().0 { "" } else { " stroke-dasharray=\"1.6 0.8\"" };
            out.push_str(&format!(
                "<path d=\"{}\" stroke-width=\"0.25\"{hidden}/>\n",
                line(&detail.outline, !detail.more.open)
            ));
        }
        // The middle of every round thing, and its number in the table.
        for (number, round) in rounds.iter().enumerate().filter(|r| r.1.view == view) {
            let at = on_paper(round.at);
            let reach = round.across / 2.0 * s + 1.5;
            out.push_str(&format!(
                "<path d=\"M{:.2} {:.2}H{:.2}M{:.2} {:.2}V{:.2}\" stroke-width=\"0.18\" stroke-dasharray=\"3 0.8 0.5 0.8\"/>\n",
                at[0] - reach,
                at[1],
                at[0] + reach,
                at[0],
                at[1] - reach,
                at[1] + reach
            ));
            let off = round.across / 2.0 * s * 0.71 + 0.8;
            text(&mut out, [at[0] + off, at[1] - off], "start", 2.6, false, &format!("{}", number + 1));
        }
        if turned {
            // The line it is turned around.
            let x = on_paper([bp.width / 2.0, 0.0])[0];
            out.push_str(&format!(
                "<path d=\"M{x:.2} {:.2}V{:.2}\" stroke-width=\"0.18\" stroke-dasharray=\"6 1 0.6 1\"/>\n",
                c[1] + 3.0,
                c[1] - s * h - 3.0
            ));
        }
        let (right, up) = (c[0] + s * (to[0] - from[0]), c[1] - s * (to[1] - from[1]));
        match view {
            View::Front => {
                let wide = if turned { format!("⌀{}", mm(w)) } else { mm(w) };
                across(&mut out, c[0], right, up, up - 9.0, &wide);
                if turned {
                    upright(&mut out, up, c[1], c[0], c[0] - 9.0, &mm(h));
                }
            }
            View::Side => {
                across(&mut out, c[0], right, up, up - 9.0, &mm(d));
                upright(&mut out, up, c[1], c[0], c[0] - 9.0, &mm(h));
            }
            View::Top => upright(&mut out, up, c[1], c[0], c[0] - 9.0, &mm(d)),
        }
        let label = match view {
            View::Front => "Front",
            View::Side => "From the right",
            View::Top => "From above",
        };
        text(&mut out, [c[0], c[1] + 5.0], "start", 2.6, false, label);
    }
    // The table of round holes and bosses, sizes from the lower left
    // corner of their view.
    if !rounds.is_empty() {
        let x = PAGE[0] - EDGE - TABLE + 2.0;
        let mut y = EDGE + 7.0;
        text(&mut out, [x, y], "start", TEXT, false, "Round holes and bosses");
        y += 5.0;
        let columns = [0.0, 7.0, 21.0, 32.0, 43.0];
        for (column, head) in columns.iter().zip(["no.", "view", "⌀", "→", "↑"]) {
            text(&mut out, [x + column, y], "start", 2.6, false, head);
        }
        out.push_str(&format!(
            "<path d=\"M{x:.2} {:.2}H{:.2}\" stroke-width=\"0.18\"/>\n",
            y + 1.2,
            PAGE[0] - EDGE - 2.0
        ));
        const ROWS: usize = 30;
        for (number, round) in rounds.iter().enumerate().take(ROWS) {
            y += 4.2;
            let view = match round.view {
                View::Front => "front",
                View::Side => "right",
                View::Top => "above",
            };
            let cells = [format!("{}", number + 1), view.into(), mm(round.across), mm(round.at[0]), mm(round.at[1])];
            for (column, cell) in columns.iter().zip(&cells) {
                text(&mut out, [x + column, y], "start", 2.6, false, cell);
            }
            text(&mut out, [x + 52.0, y], "start", 2.0, false, &round.what);
        }
        if rounds.len() > ROWS {
            y += 4.2;
            text(&mut out, [x, y], "start", 2.6, false, &format!("… and {} more", rounds.len() - ROWS));
        }
        y += 5.0;
        text(&mut out, [x, y], "start", 2.0, false, "→ ↑ measured from the lower left corner of the block");
    }
    // The title strip.
    let y = PAGE[1] - EDGE - STRIP;
    out.push_str(&format!("<path d=\"M{EDGE} {y}H{}\" stroke-width=\"0.5\"/>\n", PAGE[0] - EDGE));
    text(&mut out, [EDGE + 4.0, y + 9.0], "start", 5.0, false, name);
    let mut notes = vec![format!("{} × {} × {} mm", mm(w), mm(d), mm(h))];
    if turned {
        notes.push("turned around its centre line".into());
    }
    if bp.edge > 0.0 {
        notes.push(format!("edges {} {} mm", if bp.edge_flat { "cut flat" } else { "rounded" }, mm(bp.edge)));
    }
    if bp.inner > 0.0 {
        notes.push(format!("inside corners rounded {} mm", mm(bp.inner)));
    }
    if bp.shell > 0.0 {
        notes.push(format!("hollow, walls {} mm", mm(bp.shell)));
    }
    text(&mut out, [PAGE[0] / 2.0, y + 6.0], "middle", 2.8, false, &notes.join("  ·  "));
    text(
        &mut out,
        [PAGE[0] / 2.0, y + 11.0],
        "middle",
        2.4,
        false,
        if solid.is_some() {
            "Lines: the part's outline and its edges in each view, from the solid. Dashed: shapes on the far side, as drawn."
        } else {
            "The outlines as drawn; sloped, tilted and rounded shapes show as their flat outline."
        },
    );
    text(&mut out, [PAGE[0] - EDGE - 4.0, y + 6.0], "end", TEXT, false, &format!("Scale {scale}"));
    text(&mut out, [PAGE[0] - EDGE - 4.0, y + 11.0], "end", 2.6, false, "Sizes in mm · first angle · A4");
    out.push_str("</svg>\n");
    out
}
