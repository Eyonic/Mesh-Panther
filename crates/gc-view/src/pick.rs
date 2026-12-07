//! Finding the move under the mouse, and the seams of a print.

use gc_gcode::{Kind, Print};
use glam::{Mat4, Vec3, Vec4};

use crate::renderer::Instance;

/// The move closest to `cursor` (pixels from the top-left of a view of
/// `size` pixels), among moves `range` whose kind is visible. Moves further
/// than `radius` pixels away do not count; nearer to the camera wins ties.
pub fn pick(
    print: &Print,
    view_proj: Mat4,
    size: [f32; 2],
    cursor: [f32; 2],
    range: std::ops::Range<u32>,
    visible: &[bool; Kind::COUNT],
    radius: f32,
) -> Option<u32> {
    let project = |p: [f32; 3]| -> Option<(f32, f32, f32)> {
        let c = view_proj * Vec4::new(p[0], p[1], p[2], 1.0);
        if c.w <= 1e-4 {
            return None;
        }
        Some((
            (c.x / c.w * 0.5 + 0.5) * size[0],
            (0.5 - c.y / c.w * 0.5) * size[1],
            c.z / c.w,
        ))
    };
    let end = (range.end as usize).min(print.moves.len());
    let start = (range.start as usize).min(end);
    // (distance in pixels, depth, index): prefer close to the cursor, and
    // among those within a pixel or two of each other, the one in front.
    let mut best: Option<(f32, f32, u32)> = None;
    let mut prev = project(print.move_start(start));
    for i in start..end {
        let m = &print.moves[i];
        let here = project(m.pos());
        let from = prev;
        prev = here;
        if !visible[m.kind as usize] {
            continue;
        }
        let (Some(a), Some(b)) = (from, here) else {
            continue;
        };
        // Cheap reject on the bounding box of the segment.
        if cursor[0] < a.0.min(b.0) - radius
            || cursor[0] > a.0.max(b.0) + radius
            || cursor[1] < a.1.min(b.1) - radius
            || cursor[1] > a.1.max(b.1) + radius
        {
            continue;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 1e-6 {
            (((cursor[0] - a.0) * dx + (cursor[1] - a.1) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, py) = (a.0 + dx * t, a.1 + dy * t);
        let dist = ((cursor[0] - px).powi(2) + (cursor[1] - py).powi(2)).sqrt();
        if dist > radius {
            continue;
        }
        let depth = a.2 + (b.2 - a.2) * t;
        let better = match best {
            None => true,
            // Within two pixels of the best so far: the nearer one wins.
            Some((bd, bz, _)) => {
                if (dist - bd).abs() <= 2.0 {
                    depth < bz
                } else {
                    dist < bd
                }
            }
        };
        if better {
            best = Some((dist.min(best.map_or(f32::MAX, |b| b.0)), depth, i as u32));
        }
    }
    best.map(|b| b.2)
}

/// Seams: where each outer-wall loop starts. Returns the move index of the
/// first move of every loop.
pub fn seams(print: &Print) -> Vec<u32> {
    let mut out = Vec::new();
    let mut in_wall = false;
    for (i, m) in print.moves.iter().enumerate() {
        let wall = m.kind == Kind::OuterWall;
        if wall && !in_wall {
            out.push(i as u32);
        }
        // A retraction or travel ends the loop; so does another line type.
        in_wall = wall;
    }
    out
}

/// A small marker at the start point of each seam move.
pub fn seam_instances(print: &Print, seams: &[u32]) -> Vec<Instance> {
    seams
        .iter()
        .map(|&i| {
            let p = Vec3::from(print.move_start(i as usize));
            let h = print.moves[i as usize].height_mm().max(0.1);
            Instance {
                p0: [p.x, p.y, p.z - h],
                p1: [p.x, p.y, p.z + 0.05],
                size: [60, 60, 2, 0],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Camera, StandardView};

    const SAMPLE: &[u8] = b"M83\nG1 Z0.2 F600\nG0 X10 Y10 F6000\n;TYPE:External perimeter\nG1 X30 Y10 E1 F1200\nG1 X30 Y30 E1\nG1 X10 Y30 E1\nG1 X10 Y10 E1\n;TYPE:Perimeter\nG0 X12 Y12\nG1 X28 Y12 E1\nG1 Z0.4\n;TYPE:External perimeter\nG0 X10 Y10\nG1 X30 Y10 E1\n";

    fn top_camera() -> (Camera, Mat4) {
        let mut cam = Camera::default();
        cam.set_standard_view(StandardView::Top);
        cam.fit(Vec3::new(0.0, 0.0, 0.0), Vec3::new(40.0, 40.0, 0.0), 1.0);
        let vp = cam.view_proj(1.0);
        (cam, vp)
    }

    fn screen(vp: Mat4, p: [f32; 3]) -> [f32; 2] {
        let c = vp.project_point3(Vec3::from(p));
        [(c.x * 0.5 + 0.5) * 800.0, (0.5 - c.y * 0.5) * 800.0]
    }

    #[test]
    fn picks_the_move_under_the_cursor() {
        let print = gc_gcode::parse_bytes(SAMPLE);
        let (_, vp) = top_camera();
        let visible = [true; Kind::COUNT];
        let all = 0..print.moves.len() as u32;
        // Middle of the right-hand wall, X30 from Y10 to Y30, on layer 1.
        let i = print
            .moves
            .iter()
            .position(|m| m.x == 30.0 && m.y == 30.0)
            .unwrap() as u32;
        let cursor = screen(vp, [30.0, 20.0, 0.2]);
        let range = 0..print.layers[0].end;
        assert_eq!(
            pick(
                &print,
                vp,
                [800.0, 800.0],
                cursor,
                range.clone(),
                &visible,
                6.0
            ),
            Some(i)
        );
        // Empty space picks nothing.
        let nowhere = screen(vp, [20.0, 20.0, 0.2]);
        assert_eq!(
            pick(
                &print,
                vp,
                [800.0, 800.0],
                nowhere,
                all.clone(),
                &visible,
                6.0
            ),
            None
        );
        // A hidden kind cannot be picked.
        let mut hidden = visible;
        hidden[Kind::OuterWall as usize] = false;
        assert_eq!(
            pick(&print, vp, [800.0, 800.0], cursor, range, &hidden, 6.0),
            None
        );
        // Where two layers overlap, the upper one (nearer the camera) wins.
        let bottom = screen(vp, [20.0, 10.0, 0.4]);
        let upper = print.moves.len() as u32 - 1;
        assert_eq!(
            pick(&print, vp, [800.0, 800.0], bottom, all, &visible, 6.0),
            Some(upper)
        );
    }

    #[test]
    fn seams_are_the_starts_of_outer_wall_loops() {
        let print = gc_gcode::parse_bytes(SAMPLE);
        let found = seams(&print);
        assert_eq!(found.len(), 2);
        for &s in &found {
            assert_eq!(print.moves[s as usize].kind, Kind::OuterWall);
            assert_eq!(print.move_start(s as usize)[..2], [10.0, 10.0]);
        }
        let inst = seam_instances(&print, &found);
        assert_eq!(inst.len(), 2);
        assert_eq!(inst[1].p0[..2], [10.0, 10.0]);
    }
}
