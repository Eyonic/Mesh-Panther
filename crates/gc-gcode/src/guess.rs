//! Line types for files without `;TYPE:` comments, guessed from path shape:
//! a run of extrusions that ends where it began is a wall, anything else is
//! infill. Good enough to colour a bare file; not a substitute for comments.

use crate::{Kind, Print};

pub(crate) fn guess_kinds(print: &mut Print) {
    let n = print.moves.len();
    let mut i = 0;
    let mut any = false;
    while i < n {
        if !print.moves[i].kind.is_extrusion() {
            i += 1;
            continue;
        }
        let first = i;
        let start = print.move_start(first);
        let mut length = 0.0f32;
        let mut prev = start;
        while i < n && print.moves[i].kind.is_extrusion() {
            let m = &print.moves[i];
            length += ((m.x - prev[0]).powi(2) + (m.y - prev[1]).powi(2)).sqrt();
            prev = m.pos();
            i += 1;
        }
        let gap = ((prev[0] - start[0]).powi(2) + (prev[1] - start[1]).powi(2)).sqrt();
        let closed = i - first >= 3 && length > 2.0 && gap < 0.6_f32.max(length * 0.01);
        let kind = if closed { Kind::Wall } else { Kind::Infill };
        for m in &mut print.moves[first..i] {
            if m.kind == Kind::Unknown {
                m.kind = kind;
                any = true;
            }
        }
    }
    print.meta.types_guessed = any;
}
