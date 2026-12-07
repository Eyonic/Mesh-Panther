//! Rendering for gcode-cad: toolpaths as instanced boxes on the GPU, the
//! printer bed, an orbit camera and colour modes.

mod camera;
mod colors;
mod pick;
mod renderer;

pub use camera::{Camera, StandardView};
pub use colors::{compute_colors, gradient, kind_color, ColorMode, Legend};
pub use pick::{pick, seam_instances, seams};
pub use renderer::{
    build_instances, headless_device, instance_for, Bed, FrameParams, Instance, Renderer,
    TARGET_FORMAT,
};
