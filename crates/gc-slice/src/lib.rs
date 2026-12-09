//! A slicer of gcode-cad's own, in Rust: a solid of triangles in, G-code
//! for a Klipper or Marlin printer out.
//!
//! What it does, layer by layer: cut the solid at the middle of the
//! layer, walls along the outline, closed floors and roofs where the part
//! begins or ends above or below, lines of infill in between, and a skirt
//! around the first layer. What it does not do yet is listed in `NOT_YET`.

mod fill;
mod gcode;
mod layers;
pub mod template;

pub use gcode::write;
pub use layers::{cut, Layer};

/// A point of a layer, in mm.
pub type P = [f64; 2];
/// Closed outlines: of each island its outside first, then its holes.
pub type Shapes = Vec<Vec<Vec<P>>>;

/// What this slicer leaves out for now, in plain words.
pub const NOT_YET: &[&str] = &[
    "walls of changing thickness (a thin wall gets one line of one width)",
    "tree supports",
    "a raft",
    "more than one material",
];

/// How to print.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Layer height in mm, and that of the first layer.
    pub layer: f64,
    pub first_layer: f64,
    /// Width of a printed line in mm.
    pub width: f64,
    pub filament: f64,
    /// How many walls, closed layers on top and below.
    pub walls: usize,
    pub top: usize,
    pub bottom: usize,
    /// Infill in percent.
    pub infill: f64,
    /// A room of infill smaller than this many mm² is closed instead.
    pub solid_below: f64,
    pub pattern: Pattern,
    pub skirt: bool,
    /// How far the skirt lies from the part, in mm.
    pub skirt_distance: f64,
    /// On how many layers the skirt is drawn.
    pub skirt_layers: usize,
    /// Where the wall that shows begins: at the back (one neat line up
    /// the part), or at the corner nearest to where the nozzle is (less
    /// moving about).
    pub seam_nearest: bool,
    /// A brim this many mm wide around the first layer (0: none).
    pub brim: f64,
    /// Supports under what hangs in the air.
    pub supports: bool,
    /// How far a bridge may reach from side to side without supports
    /// under it, in mm.
    pub bridge_span: f64,
    /// The hole of the nozzle in mm.
    pub nozzle_hole: f64,
    /// Speed over open air in mm/s.
    pub bridge_speed: f64,
    /// The top is gone over once more with a hot nozzle and a trickle of
    /// plastic, to make it smooth.
    pub iron: bool,
    /// Thin layers where the outside slopes, thick ones where it stands
    /// upright (between half and 1.4 times the layer height).
    pub adaptive: bool,
    /// A layer takes at least this many seconds, so it can cool before
    /// the next one comes: small layers are printed slower.
    pub layer_seconds: f64,
    /// Speeds in mm/s.
    pub wall_speed: f64,
    pub outer_wall_speed: f64,
    pub infill_speed: f64,
    pub first_speed: f64,
    pub travel_speed: f64,
    /// Retraction in mm and mm/s.
    pub retract: f64,
    pub retract_speed: f64,
    /// Temperatures in degrees.
    pub nozzle: f64,
    pub bed: f64,
    /// More or less plastic than worked out (1 = as worked out).
    pub flow: f64,
    /// Where the middle of the part goes on the bed, in mm.
    pub centre: P,
    /// G-code before and after the print; empty: a plain, safe one.
    pub start: String,
    pub end: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layer: 0.2,
            first_layer: 0.2,
            width: 0.44,
            filament: 1.75,
            walls: 3,
            top: 5,
            bottom: 4,
            infill: 15.0,
            solid_below: 70.0,
            pattern: Pattern::Lines,
            skirt: true,
            skirt_distance: 6.0,
            skirt_layers: 1,
            seam_nearest: false,
            brim: 0.0,
            supports: false,
            bridge_span: 60.0,
            nozzle_hole: 0.4,
            bridge_speed: 25.0,
            iron: false,
            adaptive: false,
            layer_seconds: 6.0,
            wall_speed: 60.0,
            outer_wall_speed: 30.0,
            infill_speed: 60.0,
            first_speed: 20.0,
            travel_speed: 150.0,
            retract: 5.0,
            retract_speed: 60.0,
            nozzle: 210.0,
            bed: 60.0,
            flow: 1.0,
            centre: [110.0, 110.0],
            start: String::new(),
            end: String::new(),
        }
    }
}

/// The shape of the infill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Straight lines, each layer across the one below.
    Lines,
    /// Both ways in every layer: squares.
    Grid,
    /// Three ways in every layer: triangles.
    Triangles,
    /// Waves that turn as they rise: equally strong every way.
    Gyroid,
}

/// What a line is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Skirt,
    Wall,
    OuterWall,
    Solid,
    Infill,
    /// Over open air, from one side to the other.
    Bridge,
    Support,
    /// A wall too thin for a line on each side: one line down its middle.
    Thin,
    /// Smoothing the top.
    Iron,
}

/// A run of printed lines: the nozzle goes from point to point.
#[derive(Clone, Debug)]
pub struct Path {
    pub kind: Kind,
    pub points: Vec<P>,
    /// It ends where it began.
    pub closed: bool,
    /// Of each line from point to point (after the last: back to the
    /// first, when closed), whether it hangs in the air and is printed
    /// slowly. Empty: none does.
    pub slow: Vec<bool>,
    /// As wide as this in mm (0: as wide as every line).
    pub width: f64,
}

/// What came of slicing.
pub struct Sliced {
    pub gcode: String,
    pub layers: usize,
    /// Filament used in mm, and the time the moves take in seconds (no
    /// speeding up or slowing down counted).
    pub filament_mm: f64,
    pub seconds: f64,
    /// How far the nozzle goes without printing, in mm.
    pub travel_mm: f64,
}

/// The triangles of a solid, each three corners in mm.
pub type Triangle = [[f32; 3]; 3];

/// Slice a solid. It is put with its underside on the bed and its middle
/// at `settings.centre`.
pub fn slice(triangles: &[Triangle], settings: &Settings) -> Result<Sliced, String> {
    if triangles.is_empty() {
        return Err("There is no part to slice.".to_string());
    }
    if settings.layer <= 0.01 || settings.width <= 0.05 {
        return Err("The layer height and line width must be more than nothing.".to_string());
    }
    let layers = layers::plan(triangles, settings);
    if layers.is_empty() {
        return Err("The part is thinner than one layer.".to_string());
    }
    Ok(gcode::write(&layers, settings))
}

/// How high the last layer of a solid ends, and how many layers it has:
/// known before slicing, for the start G-code.
pub fn top_of(triangles: &[Triangle], settings: &Settings) -> (f64, usize) {
    let lo = triangles.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
    let placed: Vec<Triangle> = triangles.iter().map(|t| t.map(|p| [p[0], p[1], p[2] - lo])).collect();
    let heights = layers::heights_of(&placed, settings);
    (heights.last().map_or(0.0, |h| h.0), heights.len())
}

/// The triangles of a binary or text STL file.
pub fn read_stl(bytes: &[u8]) -> Result<Vec<Triangle>, String> {
    let binary = bytes.len() >= 84 && {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        bytes.len() == 84 + n * 50
    };
    if binary {
        return Ok(bytes[84..]
            .chunks_exact(50)
            .map(|t| {
                let f = |at: usize| f32::from_le_bytes([t[at], t[at + 1], t[at + 2], t[at + 3]]);
                [0, 1, 2].map(|c| [0, 1, 2].map(|a| f(12 + c * 12 + a * 4)))
            })
            .collect());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "This is not an STL file.".to_string())?;
    let mut corners = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("vertex") {
            let v: Vec<f32> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            if v.len() != 3 {
                return Err("This STL file has a broken corner.".to_string());
            }
            corners.push([v[0], v[1], v[2]]);
        }
    }
    if corners.is_empty() || corners.len() % 3 != 0 {
        return Err("This is not an STL file.".to_string());
    }
    Ok(corners.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}
