//! Lettering: a line of text as one closed outline, to raise or sink
//! like any other shape. The letters, and the holes inside letters like
//! "o", are joined by cuts of no width, so the whole line is one shape
//! that moves, turns and resizes together.

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

type Point = [f32; 2];

struct Pen {
    lines: Vec<Vec<Point>>,
    shift: f32,
}

impl Pen {
    fn last(&self) -> Point {
        self.lines.last().and_then(|l| l.last()).copied().unwrap_or([0.0; 2])
    }
    fn add(&mut self, p: Point) {
        if let Some(line) = self.lines.last_mut() {
            line.push(p);
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.lines.push(vec![[x + self.shift, y]]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add([x + self.shift, y]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, c, b) = (self.last(), [cx + self.shift, cy], [x + self.shift, y]);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            let u = 1.0 - t;
            self.add([0, 1].map(|k| u * u * a[k] + 2.0 * u * t * c[k] + t * t * b[k]));
        }
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (a, c, d, b) = (self.last(), [cx0 + self.shift, cy0], [cx1 + self.shift, cy1], [x + self.shift, y]);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.add([0, 1].map(|k| u * u * u * a[k] + 3.0 * u * u * t * c[k] + 3.0 * u * t * t * d[k] + t * t * t * b[k]));
        }
    }
    fn close(&mut self) {}
}

fn area(p: &[Point]) -> f32 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f32>() / 2.0
}

fn inside(p: Point, outline: &[Point]) -> bool {
    let n = outline.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
            odd = !odd;
        }
    }
    odd
}

/// Two outlines made one, by a cut of no width between their two nearest
/// corners: out along `a` to the cut, all the way round `b`, and on.
pub(crate) fn join(a: &[Point], b: &[Point]) -> Vec<Point> {
    let (mut best, mut at) = (f32::MAX, (0, 0));
    for (i, p) in a.iter().enumerate() {
        for (j, q) in b.iter().enumerate() {
            let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
            if d < best {
                (best, at) = (d, (i, j));
            }
        }
    }
    let (i, j) = at;
    let mut out = Vec::with_capacity(a.len() + b.len() + 2);
    out.extend_from_slice(&a[..=i]);
    out.extend_from_slice(&b[j..]);
    out.extend_from_slice(&b[..=j]);
    out.extend_from_slice(&a[i..]);
    out
}

/// A line of text as one outline. Sizes are in capital-letter heights:
/// the outline (its lower left corner at 0, 0; y up) and how wide and
/// high it is. None when the font cannot be read or nothing can be drawn.
pub fn outline(text: &str, font: &[u8]) -> Option<(Vec<Point>, [f32; 2])> {
    let font = FontRef::new(font).ok()?;
    let (size, place) = (Size::unscaled(), LocationRef::default());
    let metrics = font.metrics(size, place);
    let em = metrics.units_per_em as f32;
    let capital = metrics.cap_height.filter(|h| *h > 0.0).unwrap_or(em * 0.7);
    let (charmap, glyphs, widths) = (font.charmap(), font.outline_glyphs(), font.glyph_metrics(size, place));
    let mut letters: Vec<Vec<Point>> = Vec::new();
    let mut shift = 0.0;
    for ch in text.chars() {
        let Some(id) = charmap.map(ch) else {
            shift += em * 0.3;
            continue;
        };
        let mut pen = Pen { lines: Vec::new(), shift };
        if let Some(glyph) = glyphs.get(id) {
            let _ = glyph.draw(DrawSettings::unhinted(size, place), &mut pen);
        }
        shift += widths.advance_width(id).unwrap_or(em * 0.5);
        let mut lines: Vec<Vec<Point>> = pen
            .lines
            .into_iter()
            .map(|mut l| {
                l.dedup();
                if l.len() > 1 && l.first() == l.last() {
                    l.pop();
                }
                l
            })
            .filter(|l| l.len() >= 3)
            .collect();
        // The outsides are wound like the biggest one; the others are
        // holes, each cut into the outside it lies in.
        let Some(way) = lines.iter().map(|l| area(l)).max_by(|a, b| a.abs().total_cmp(&b.abs())) else {
            continue;
        };
        let holes: Vec<Vec<Point>> = lines.extract_if(.., |l| (area(l) > 0.0) != (way > 0.0)).collect();
        for hole in holes {
            if let Some(outer) = lines.iter_mut().find(|l| inside(hole[0], l)) {
                *outer = join(outer, &hole);
            }
        }
        letters.extend(lines);
    }
    let mut all = letters.first()?.clone();
    for letter in &letters[1..] {
        all = join(&all, letter);
    }
    let low = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f32::MAX, f32::min));
    let high = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f32::MIN, f32::max));
    let all = all.iter().map(|p| [(p[0] - low[0]) / capital, (p[1] - low[1]) / capital]).collect();
    Some((all, [(high[0] - low[0]) / capital, (high[1] - low[1]) / capital]))
}
