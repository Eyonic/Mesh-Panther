//! Photo to outline: separate the object from the background, follow its
//! edge, and keep only as many points as the shape needs.

use crate::{Point, Shape};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOptions {
    /// How different from the background a pixel must be to count as the
    /// object, 0..1. 0 picks a value from the picture.
    pub threshold: f32,
    /// The object is the part that looks like the picture's border.
    pub invert: bool,
    /// How far (in pixels of the 800-pixel working picture) the outline may
    /// stray from the true edge; larger gives fewer points.
    pub tolerance: f32,
    /// Keep holes that go through the object.
    pub holes: bool,
}

impl Default for TraceOptions {
    fn default() -> Self {
        TraceOptions {
            threshold: 0.0,
            invert: false,
            tolerance: 1.2,
            holes: true,
        }
    }
}

pub struct Traced {
    pub shape: Shape,
    /// Height of the object divided by its width.
    pub aspect: f32,
    /// The threshold that was used.
    pub threshold: f32,
    /// Where the object is in the picture: left, top, right, bottom as
    /// fractions of its width and height.
    pub bounds: [f32; 4],
    /// Outlines of parts inside the object that clearly differ in
    /// brightness from the rest of it (lenses, buttons, labels), largest
    /// first, in the same coordinates as `shape`.
    pub details: Vec<Vec<Point>>,
}

const WORK: usize = 800;
const MAX_POINTS: usize = 90;

/// Trace the main object in an RGBA picture.
pub fn trace(
    rgba: &[u8],
    width: usize,
    height: usize,
    options: &TraceOptions,
) -> Result<Traced, String> {
    trace_painted(rgba, width, height, options, &[])
}

/// Like `trace`, with corrections painted over the picture: one byte per
/// pixel, 0 nothing, 1 this is the object, 2 this is not the object,
/// 3 this is a detail, 4 this is not a detail. An empty slice means none.
pub fn trace_painted(
    rgba: &[u8],
    width: usize,
    height: usize,
    options: &TraceOptions,
    paint: &[u8],
) -> Result<Traced, String> {
    if width < 8 || height < 8 || rgba.len() < width * height * 4 {
        return Err("The picture is too small to trace.".into());
    }
    // Work on a small copy with an empty one-pixel frame around it.
    let scale = (WORK as f32 / width.max(height) as f32).min(1.0);
    let (w, h) = (
        ((width as f32 * scale) as usize).max(8),
        ((height as f32 * scale) as usize).max(8),
    );
    let mut small = vec![[0.0f32; 4]; w * h];
    for y in 0..h {
        let (y0, y1) = (
            y * height / h,
            ((y + 1) * height / h).max(y * height / h + 1),
        );
        for x in 0..w {
            let (x0, x1) = (x * width / w, ((x + 1) * width / w).max(x * width / w + 1));
            let mut sum = [0.0f32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let o = (sy * width + sx) * 4;
                    for c in 0..4 {
                        sum[c] += rgba[o + c] as f32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32 * 255.0;
            small[y * w + x] = sum.map(|s| s / n);
        }
    }

    // How much each pixel differs from the background.
    let transparent = small.iter().filter(|p| p[3] < 0.5).count();
    let mut diff = vec![0.0f32; w * h];
    if transparent * 50 > w * h {
        // A cut-out picture: the transparency is the answer.
        for (d, p) in diff.iter_mut().zip(&small) {
            *d = p[3];
        }
    } else {
        let mut border: [Vec<f32>; 3] = Default::default();
        for y in 0..h {
            for x in 0..w {
                if x < 2 || y < 2 || x >= w - 2 || y >= h - 2 {
                    for c in 0..3 {
                        border[c].push(small[y * w + x][c]);
                    }
                }
            }
        }
        let background = border.map(|mut v| {
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        });
        for (d, p) in diff.iter_mut().zip(&small) {
            *d = (0..3)
                .map(|c| (p[c] - background[c]).abs())
                .fold(0.0, f32::max);
        }
    }
    // A light blur takes out sensor noise and JPEG blocks.
    let mut blurred = diff.clone();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut sum = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    sum += diff[(y + dy - 1) * w + x + dx - 1];
                }
            }
            blurred[y * w + x] = sum / 9.0;
        }
    }
    let threshold = if options.threshold > 0.0 {
        options.threshold
    } else {
        otsu(&blurred)
    };

    // The painted corrections at working size.
    let mut painted = vec![0u8; w * h];
    if paint.len() == width * height {
        for y in 0..h {
            let (y0, y1) = (
                y * height / h,
                ((y + 1) * height / h).max(y * height / h + 1),
            );
            for x in 0..w {
                let (x0, x1) = (x * width / w, ((x + 1) * width / w).max(x * width / w + 1));
                let centre =
                    paint[((y0 + y1) / 2).min(height - 1) * width + ((x0 + x1) / 2).min(width - 1)];
                painted[y * w + x] = if centre != 0 {
                    centre
                } else {
                    // A thin stroke can miss the middle of the block.
                    (y0..y1)
                        .flat_map(|sy| (x0..x1).map(move |sx| (sx, sy)))
                        .map(|(sx, sy)| paint[sy * width + sx])
                        .find(|v| *v != 0)
                        .unwrap_or(0)
                };
            }
        }
    }

    // Mask with a one-pixel empty frame.
    let (mw, mh) = (w + 2, h + 2);
    let mut mask = vec![false; mw * mh];
    for y in 0..h {
        for x in 0..w {
            mask[(y + 1) * mw + x + 1] = (blurred[y * w + x] > threshold) != options.invert;
        }
    }
    for y in 0..h {
        for x in 0..w {
            match painted[y * w + x] {
                1 | 3 => mask[(y + 1) * mw + x + 1] = true,
                2 => mask[(y + 1) * mw + x + 1] = false,
                _ => {}
            }
        }
    }
    keep_largest(&mut mask, mw, mh);
    let object: usize = mask.iter().filter(|m| **m).count();
    if object < 40 {
        return Err("No object was found in the picture. Try another sensitivity, or a photo with a plain background.".into());
    }
    if object * 100 > w * h * 97 {
        return Err("The whole picture looks like one object. Try another sensitivity, or a photo with a plain background.".into());
    }
    // Holes: background not connected to the frame. Small ones are specks.
    fill_holes(
        &mut mask,
        mw,
        mh,
        if options.holes {
            object / 150 + 12
        } else {
            usize::MAX
        },
    );

    let mut tolerance = options.tolerance.max(0.5);
    let outlines = outlines(&mask, mw, mh);
    let loops = loop {
        let mut loops: Vec<Vec<[f32; 2]>> = outlines
            .iter()
            .map(|o| simplify(o, tolerance))
            .filter(|o| o.len() >= 3)
            .collect();
        loops.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
        if loops.iter().map(Vec::len).sum::<usize>() <= MAX_POINTS || tolerance > 12.0 {
            break loops;
        }
        tolerance *= 1.4;
    };
    let outer = loops
        .first()
        .ok_or("No outline was found in the picture.")?;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in outer {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    if size[0] < 4.0 || size[1] < 4.0 {
        return Err("The object in the picture is too small to trace.".into());
    }
    // Picture rows run downwards; drawings have y up.
    let unit =
        |p: &[f32; 2]| -> Point { [(p[0] - lo[0]) / size[0], 1.0 - (p[1] - lo[1]) / size[1]] };
    let shape = Shape {
        loops: loops.iter().map(|l| l.iter().map(unit).collect()).collect(),
    };
    // Undo the squeeze of a non-square downscale.
    let aspect = (size[1] / h as f32 * height as f32) / (size[0] / w as f32 * width as f32);
    // The mask has a one-pixel frame around the picture.
    let bounds = [
        (lo[0] - 1.0) / w as f32,
        (lo[1] - 1.0) / h as f32,
        (hi[0] - 1.0) / w as f32,
        (hi[1] - 1.0) / h as f32,
    ];
    let details = details(&small, w, h, &mask, mw, object, tolerance, &painted)
        .iter()
        .map(|outline| outline.iter().map(unit).collect())
        .collect();
    Ok(Traced {
        shape,
        aspect,
        threshold,
        bounds,
        details,
    })
}

/// The threshold that best splits the values into two groups.
fn otsu(values: &[f32]) -> f32 {
    let mut histogram = [0u32; 256];
    for v in values {
        histogram[(v.clamp(0.0, 1.0) * 255.0) as usize] += 1;
    }
    let total = values.len() as f64;
    let sum_all: f64 = histogram
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut below, mut sum_below, mut best, mut best_at) = (0.0f64, 0.0f64, -1.0f64, 127usize);
    for (i, &n) in histogram.iter().enumerate() {
        below += n as f64;
        sum_below += i as f64 * n as f64;
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let gap = sum_below / below - (sum_all - sum_below) / above;
        let score = below * above * gap * gap;
        if score > best {
            best = score;
            best_at = i;
        }
    }
    ((best_at as f32 + 0.5) / 255.0).clamp(0.03, 0.9)
}

/// Label 4-connected regions of pixels equal to `value`; returns the label
/// of every such pixel (0 elsewhere) and the size of each region.
fn regions(mask: &[bool], w: usize, h: usize, value: bool) -> (Vec<u32>, Vec<usize>) {
    let mut label = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for start in 0..w * h {
        if mask[start] != value || label[start] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        sizes.push(0);
        label[start] = id;
        stack.push(start);
        while let Some(at) = stack.pop() {
            sizes[id as usize] += 1;
            let (x, y) = (at % w, at / w);
            let mut visit = |n: usize| {
                if mask[n] == value && label[n] == 0 {
                    label[n] = id;
                    stack.push(n);
                }
            };
            if x > 0 {
                visit(at - 1);
            }
            if x + 1 < w {
                visit(at + 1);
            }
            if y > 0 {
                visit(at - w);
            }
            if y + 1 < h {
                visit(at + w);
            }
        }
    }
    (label, sizes)
}

fn keep_largest(mask: &mut [bool], w: usize, h: usize) {
    let (label, sizes) = regions(mask, w, h, true);
    let Some(best) = (1..sizes.len()).max_by_key(|&i| sizes[i]) else {
        return;
    };
    for (m, l) in mask.iter_mut().zip(&label) {
        *m = *l == best as u32;
    }
}

/// Fill enclosed background regions smaller than `min_hole` pixels.
fn fill_holes(mask: &mut [bool], w: usize, h: usize, min_hole: usize) {
    let (label, sizes) = regions(mask, w, h, false);
    let outside = label[0];
    for (m, l) in mask.iter_mut().zip(&label) {
        if *l != 0 && *l != outside && sizes[*l as usize] < min_hole {
            *m = true;
        }
    }
}

/// Closed outlines of the mask along pixel edges, in picture coordinates.
pub(crate) fn outlines(mask: &[bool], w: usize, h: usize) -> Vec<Vec<[f32; 2]>> {
    // Directions: 0 right, 1 down, 2 left, 3 up. Each edge runs clockwise
    // (on screen) around the object pixel it belongs to.
    const STEP: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let vw = w + 1;
    let mut out = vec![0u8; vw * (h + 1)];
    let inside = |x: i32, y: i32| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && mask[y as usize * w + x as usize]
    };
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if !inside(x, y) {
                continue;
            }
            let (xu, yu) = (x as usize, y as usize);
            if !inside(x, y - 1) {
                out[yu * vw + xu] |= 1;
            }
            if !inside(x + 1, y) {
                out[yu * vw + xu + 1] |= 2;
            }
            if !inside(x, y + 1) {
                out[(yu + 1) * vw + xu + 1] |= 4;
            }
            if !inside(x - 1, y) {
                out[(yu + 1) * vw + xu] |= 8;
            }
        }
    }
    let mut result = Vec::new();
    for start in 0..out.len() {
        while out[start] != 0 {
            let mut dir = out[start].trailing_zeros() as usize;
            let mut at = start;
            let mut points: Vec<[f32; 2]> = Vec::new();
            loop {
                out[at] &= !(1 << dir);
                let (x, y) = ((at % vw) as i32, (at / vw) as i32);
                points.push([x as f32, y as f32]);
                at = ((y + STEP[dir].1) as usize) * vw + (x + STEP[dir].0) as usize;
                if at == start {
                    break;
                }
                // Where two pixels touch only at a corner, turning right
                // stays with the same pixel.
                let options = out[at];
                let Some(next) = [(dir + 1) % 4, dir, (dir + 3) % 4]
                    .into_iter()
                    .find(|d| options & (1 << d) != 0)
                else {
                    break;
                };
                dir = next;
            }
            if points.len() >= 4 {
                result.push(points);
            }
        }
    }
    result
}

fn area(outline: &[[f32; 2]]) -> f32 {
    let n = outline.len();
    (0..n)
        .map(|i| outline[i][0] * outline[(i + 1) % n][1] - outline[(i + 1) % n][0] * outline[i][1])
        .sum::<f32>()
        / 2.0
}

/// Douglas-Peucker on a closed outline.
pub(crate) fn simplify(outline: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    let n = outline.len();
    if n < 4 {
        return outline.to_vec();
    }
    // Split at two far-apart points so each half is an open line.
    let far = (0..n)
        .max_by(|&a, &b| dist2(outline[0], outline[a]).total_cmp(&dist2(outline[0], outline[b])))
        .unwrap_or(n / 2)
        .max(1);
    let mut keep = vec![false; n + 1];
    keep[0] = true;
    keep[far] = true;
    let closed: Vec<[f32; 2]> = outline.iter().copied().chain([outline[0]]).collect();
    let mut stack = vec![(0, far), (far, n)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (mut worst, mut worst_at) = (0.0f32, a);
        for i in a + 1..b {
            let d = segment_dist2(closed[i], closed[a], closed[b]);
            if d > worst {
                worst = d;
                worst_at = i;
            }
        }
        if worst > tolerance * tolerance {
            keep[worst_at] = true;
            stack.push((a, worst_at));
            stack.push((worst_at, b));
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| outline[i]).collect()
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn segment_dist2(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
    let len2 = ex * ex + ey * ey;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist2(p, [a[0] + ex * t, a[1] + ey * t])
}

/// Parts inside the object whose brightness stands apart from the rest.
#[allow(clippy::too_many_arguments)]
fn details(
    small: &[[f32; 4]],
    w: usize,
    h: usize,
    mask: &[bool],
    mw: usize,
    object: usize,
    tolerance: f32,
    painted: &[u8],
) -> Vec<Vec<[f32; 2]>> {
    let mh = mask.len() / mw;
    let brightness = |x: usize, y: usize| {
        let p = small[y * w + x];
        (p[0] + p[1] + p[2]) / 3.0
    };
    let mut values = Vec::with_capacity(object);
    for y in 0..h {
        for x in 0..w {
            if mask[(y + 1) * mw + x + 1] {
                values.push(brightness(x, y));
            }
        }
    }
    let mut marked = vec![false; mw * mh];
    if values.len() >= 200 {
        let split = otsu(&values);
        let (mut dark, mut dark_sum, mut light_sum) = (0usize, 0.0f32, 0.0f32);
        for v in &values {
            if *v < split {
                dark += 1;
                dark_sum += v;
            } else {
                light_sum += v;
            }
        }
        let light = values.len() - dark;
        // Evenly coloured objects have nothing that stands out.
        if dark > 0 && light > 0 && light_sum / light as f32 - dark_sum / dark as f32 >= 0.22 {
            // The smaller group is the detail; the larger is the body.
            let want_dark = dark <= light;
            for y in 0..h {
                for x in 0..w {
                    let at = (y + 1) * mw + x + 1;
                    marked[at] = mask[at] && ((brightness(x, y) < split) == want_dark);
                }
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let at = (y + 1) * mw + x + 1;
            match painted[y * w + x] {
                3 => marked[at] = mask[at],
                4 => marked[at] = false,
                _ => {}
            }
        }
    }
    if !marked.iter().any(|m| *m) {
        return Vec::new();
    }
    let (label, sizes) = regions(&marked, mw, mh, true);
    let mut ids: Vec<usize> = (1..sizes.len())
        .filter(|&i| sizes[i] >= object / 500 + 30)
        .collect();
    ids.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
    ids.truncate(24);
    let mut result = Vec::new();
    for id in ids {
        let mut one: Vec<bool> = label.iter().map(|l| *l == id as u32).collect();
        // Reflections inside a lens are part of the lens.
        fill_holes(&mut one, mw, mh, usize::MAX);
        let Some(outline) = outlines(&one, mw, mh)
            .into_iter()
            .max_by(|a, b| area(a).abs().total_cmp(&area(b).abs()))
        else {
            continue;
        };
        let simple = simplify(&outline, tolerance.max(1.0));
        // Panel gaps and scratches are long and thin; a real detail is
        // compact (a disc scores 1, a hair-line near 0).
        let n = simple.len();
        let around: f32 = (0..n)
            .map(|i| dist2(simple[i], simple[(i + 1) % n]).sqrt())
            .sum();
        let compact =
            4.0 * std::f32::consts::PI * area(&simple).abs() / (around * around).max(1e-6);
        if n >= 3 && compact > 0.82 {
            // Round enough to be meant as a circle (a lens, a button).
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for q in &simple {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let r = (area(&simple).abs() / std::f32::consts::PI).sqrt();
            result.push(crate::tidy::ring(
                [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
                [r, r],
            ));
        } else if n >= 3 && compact > 0.3 {
            result.push(simple);
        }
    }
    result
}
