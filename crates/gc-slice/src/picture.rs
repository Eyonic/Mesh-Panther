//! A small picture of the part, for in the G-code: the screens of the
//! printer (Mainsail, Fluidd, KlipperScreen) show it beside the file.

use crate::Triangle;
use std::fmt::Write;

/// The part seen from the front, a little from the right and from above,
/// as a square picture `size` pixels wide: red, green, blue and how
/// solid, row by row from the top.
pub fn drawn(triangles: &[Triangle], size: usize) -> Vec<u8> {
    // Drawn twice as big and shrunk, so the edges are smooth.
    let big = size * 2;
    let (turn, tilt) = (35.0f32.to_radians(), 30.0f32.to_radians());
    let seen = |p: [f32; 3]| -> [f32; 3] {
        // Turned about upright, then tipped towards the eye.
        let (x, y) = (p[0] * turn.cos() + p[1] * turn.sin(), -p[0] * turn.sin() + p[1] * turn.cos());
        [x, p[2] * tilt.cos() + y * tilt.sin(), y * tilt.cos() - p[2] * tilt.sin()]
    };
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in triangles.iter().flatten() {
        let q = seen(*p);
        for a in 0..2 {
            lo[a] = lo[a].min(q[a]);
            hi[a] = hi[a].max(q[a]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
    let scale = big as f32 * 0.9 / span;
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let place = |q: [f32; 3]| [big as f32 / 2.0 + (q[0] - mid[0]) * scale, big as f32 / 2.0 - (q[1] - mid[1]) * scale, q[2]];
    let mut depth = vec![f32::MAX; big * big];
    let mut shade = vec![-1.0f32; big * big];
    // (The light comes from over the left shoulder.)
    let light = {
        let l = [-0.4f32, 0.7, -0.6];
        let long = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / long, l[1] / long, l[2] / long]
    };
    for t in triangles {
        let [a, b, c] = t.map(|p| place(seen(p)));
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        // (On the screen y runs down: its sign is turned for the light.)
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let twice = u[0] * v[1] - u[1] * v[0];
        if long < 1e-12 || twice.abs() < 1e-9 {
            continue;
        }
        let lit = ((n[0] * light[0] - n[1] * light[1] + n[2] * light[2]) / long).abs();
        let (x0, x1) = (a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize, (a[0].max(b[0]).max(c[0]).ceil() as usize).min(big - 1));
        let (y0, y1) = (a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize, (a[1].max(b[1]).max(c[1]).ceil() as usize).min(big - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let (s, r) = ((px * v[1] - py * v[0]) / twice, (u[0] * py - u[1] * px) / twice);
                if s < 0.0 || r < 0.0 || s + r > 1.0 {
                    continue;
                }
                let z = a[2] + s * u[2] + r * v[2];
                if z < depth[y * big + x] {
                    depth[y * big + x] = z;
                    shade[y * big + x] = 0.3 + 0.7 * lit;
                }
            }
        }
    }
    let mut out = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let four = [shade[2 * y * big + 2 * x], shade[2 * y * big + 2 * x + 1], shade[(2 * y + 1) * big + 2 * x], shade[(2 * y + 1) * big + 2 * x + 1]];
            let hit: Vec<f32> = four.into_iter().filter(|s| *s >= 0.0).collect();
            if hit.is_empty() {
                continue;
            }
            let lit = hit.iter().sum::<f32>() / hit.len() as f32;
            let at = (y * size + x) * 4;
            // (The orange of a printed part.)
            out[at] = (240.0 * lit) as u8;
            out[at + 1] = (140.0 * lit) as u8;
            out[at + 2] = (45.0 * lit) as u8;
            out[at + 3] = (255 * hit.len() / 4) as u8;
        }
    }
    out
}

/// The picture as lines of G-code comment, the way PrusaSlicer writes
/// its thumbnails (which is what the screens of printers read).
pub fn as_comment(triangles: &[Triangle], size: usize) -> String {
    use base64::Engine;
    let pixels = drawn(triangles, size);
    let mut file = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut file, size as u32, size as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let Ok(mut writer) = encoder.write_header() else {
            return String::new();
        };
        if writer.write_image_data(&pixels).is_err() {
            return String::new();
        }
    }
    let text = base64::engine::general_purpose::STANDARD.encode(&file);
    let mut out = String::new();
    let _ = writeln!(out, ";\n; thumbnail begin {size}x{size} {}", text.len());
    for line in text.as_bytes().chunks(78) {
        let _ = writeln!(out, "; {}", std::str::from_utf8(line).unwrap_or(""));
    }
    out.push_str("; thumbnail end\n;\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_drawn_in_the_middle_with_three_sides_of_different_light() {
        let c = |i: usize| [if i & 1 == 0 { 0.0 } else { 10.0 }, if i & 2 == 0 { 0.0 } else { 10.0 }, if i & 4 == 0 { 0.0 } else { 10.0 }];
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let block: Vec<Triangle> = faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect();
        let pixels = drawn(&block, 64);
        let at = |x: usize, y: usize| &pixels[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        // Solid in the middle, nothing in the corners.
        assert_eq!(at(32, 32)[3], 255);
        assert_eq!(at(1, 1)[3], 0);
        assert_eq!(at(62, 62)[3], 0);
        // Three sides show, each lit differently.
        let mut lights: Vec<u8> = (0..64 * 64).filter(|n| pixels[n * 4 + 3] == 255).map(|n| pixels[n * 4]).collect();
        lights.sort();
        lights.dedup();
        assert!(lights.len() >= 3, "{lights:?}");
        // And it reads back as the comment a printer's screen looks for.
        let text = as_comment(&block, 32);
        assert!(text.contains("; thumbnail begin 32x32 ") && text.trim_end().ends_with("; thumbnail end\n;"), "{}", &text[..60]);
        assert!(text.lines().all(|l| l.starts_with(';') && l.len() <= 80));
    }
}
