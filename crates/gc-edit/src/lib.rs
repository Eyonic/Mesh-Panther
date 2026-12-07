//! Edits on G-code text. Every edit takes the file's bytes and returns new
//! bytes; nothing is kept in a side model, so what is saved is exactly what
//! was edited. Lines that an edit does not concern are copied untouched.

mod line;
mod ops;
mod sections;

pub use line::{line_count, line_starts, num, Line};
pub use ops::{
    filament_change_command, insert_block, list_insertions, pause_command, remove_lines,
    replace_lines, scale_flow, scale_speed, set_fan, set_temperature, transform_xy, Heater,
    Insertion, Transform,
};
pub use sections::{sections, Sections};

/// Lines `start..end` (0-based, end exclusive).
pub type LineRange = std::ops::Range<usize>;
