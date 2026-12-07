//! Where the start G-code, the print itself and the end G-code are, and on
//! which line each layer begins.

use gc_gcode::Print;

use crate::line::{line_count, Line};
use crate::LineRange;

#[derive(Clone, Debug, PartialEq)]
pub struct Sections {
    /// First line of the print body; everything before it is start G-code.
    pub body_start: usize,
    /// First line of the end G-code.
    pub body_end: usize,
    /// First line of each layer (same length as `Print::layers`).
    pub layer_starts: Vec<usize>,
    pub lines: usize,
}

impl Sections {
    pub fn start_gcode(&self) -> LineRange {
        0..self.body_start
    }

    pub fn end_gcode(&self) -> LineRange {
        self.body_end..self.lines
    }

    pub fn body(&self) -> LineRange {
        self.body_start..self.body_end
    }

    /// Lines of layers `first..=last` (0-based layer numbers).
    pub fn layers(&self, first: usize, last: usize) -> LineRange {
        if self.layer_starts.is_empty() {
            return self.body();
        }
        let first = first.min(self.layer_starts.len() - 1);
        let last = last.clamp(first, self.layer_starts.len() - 1);
        let start = self.layer_starts[first];
        let end = match self.layer_starts.get(last + 1) {
            Some(&next) => next,
            None => self.body_end,
        };
        start..end.max(start)
    }

    /// The layer a line belongs to, if it is in the print body.
    pub fn layer_of_line(&self, line: usize) -> Option<usize> {
        if line < self.body_start || line >= self.body_end || self.layer_starts.is_empty() {
            return None;
        }
        Some(
            self.layer_starts
                .partition_point(|&s| s <= line)
                .saturating_sub(1),
        )
    }
}

pub(crate) fn is_layer_marker(comment: &[u8]) -> bool {
    comment == b"LAYER_CHANGE"
        || comment == b"CHANGE_LAYER"
        || comment.starts_with(b"LAYER:")
        || (comment.starts_with(b"layer ") && comment.windows(3).any(|w| w == b"Z ="))
}

pub fn sections(text: &[u8], starts: &[usize], print: &Print) -> Sections {
    let lines = line_count(starts);
    let raw = |i: usize| &text[starts[i]..starts[i + 1]];
    let first_extrusion = print
        .moves
        .iter()
        .find(|m| m.kind.is_extrusion())
        .map(|m| m.line as usize - 1);
    let last_extrusion = print
        .moves
        .iter()
        .rev()
        .find(|m| m.kind.is_extrusion())
        .map(|m| m.line as usize - 1);
    let (Some(first_extrusion), Some(last_extrusion)) = (first_extrusion, last_extrusion) else {
        return Sections {
            body_start: lines,
            body_end: lines,
            layer_starts: Vec::new(),
            lines,
        };
    };

    // Start: the first layer comment, or failing that the first extrusion.
    let mut body_start = first_extrusion.min(lines);
    if print.meta.has_layer_comments {
        if let Some(i) =
            (0..lines).find(|&i| Line::parse(raw(i)).comment().is_some_and(is_layer_marker))
        {
            body_start = i;
        }
    }

    // End: after the last extrusion, skip the retract / wipe / travel that
    // still belongs to the print; the end G-code begins at the first other
    // command, or at a ";TYPE:Custom" comment.
    let mut body_end = (last_extrusion + 1).min(lines);
    while body_end < lines {
        let line = Line::parse(raw(body_end));
        if line.code.is_empty() {
            let custom = line
                .comment()
                .is_some_and(|c| c.len() >= 11 && c[..11].eq_ignore_ascii_case(b"TYPE:Custom"));
            if custom {
                break;
            }
            body_end += 1;
            continue;
        }
        match line.command() {
            Some((b'G', 0..=3 | 10 | 11 | 92)) => body_end += 1,
            _ => break,
        }
    }
    let body_start = body_start.min(body_end);

    // Layers: the line of each layer's first move, pulled back to its
    // layer-change comment when that is just above.
    let mut layer_starts = Vec::with_capacity(print.layers.len());
    for (l, layer) in print.layers.iter().enumerate() {
        let mut at = print
            .moves
            .get(layer.first as usize)
            .map(|m| (m.line as usize).saturating_sub(1))
            .unwrap_or(body_start);
        if l == 0 {
            at = body_start;
        } else {
            let floor = at.saturating_sub(16);
            if let Some(marker) = (floor..at).rev().find(|&i| {
                Line::parse(raw(i)).comment().is_some_and(is_layer_marker)
                    && Line::parse(raw(i)).code.is_empty()
            }) {
                at = marker;
            }
        }
        let prev = layer_starts.last().copied().unwrap_or(body_start);
        layer_starts.push(at.clamp(prev, body_end));
    }
    Sections {
        body_start,
        body_end,
        layer_starts,
        lines,
    }
}
