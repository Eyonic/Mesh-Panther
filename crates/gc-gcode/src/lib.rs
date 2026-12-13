//! G-code reading for gcode-cad: a streaming parser that turns any FDM
//! G-code file (Klipper, Marlin, RepRapFirmware flavours) into a compact list
//! of moves with layers, line types and print estimates.

mod comments;
mod guess;
mod parser;
mod planner;

pub use parser::{parse_bytes, parse_file, parse_reader, ParseError, Progress};

/// What a move is for. Extrusion kinds come from slicer `;TYPE:` comments, or
/// from a guess when the file has none.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Travel = 0,
    Retract,
    Unretract,
    OuterWall,
    InnerWall,
    /// A wall whose inner/outer role is not known (guessed files).
    Wall,
    Infill,
    SolidInfill,
    TopSurface,
    Bridge,
    GapFill,
    Skirt,
    Support,
    SupportInterface,
    Ironing,
    PrimeTower,
    Custom,
    Unknown,
}

impl Kind {
    pub const COUNT: usize = 18;
    pub const ALL: [Kind; Kind::COUNT] = [
        Kind::Travel,
        Kind::Retract,
        Kind::Unretract,
        Kind::OuterWall,
        Kind::InnerWall,
        Kind::Wall,
        Kind::Infill,
        Kind::SolidInfill,
        Kind::TopSurface,
        Kind::Bridge,
        Kind::GapFill,
        Kind::Skirt,
        Kind::Support,
        Kind::SupportInterface,
        Kind::Ironing,
        Kind::PrimeTower,
        Kind::Custom,
        Kind::Unknown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Travel => "Travel",
            Kind::Retract => "Retraction",
            Kind::Unretract => "Unretraction",
            Kind::OuterWall => "Outer wall",
            Kind::InnerWall => "Inner wall",
            Kind::Wall => "Wall",
            Kind::Infill => "Infill",
            Kind::SolidInfill => "Solid infill",
            Kind::TopSurface => "Top surface",
            Kind::Bridge => "Bridge",
            Kind::GapFill => "Gap fill",
            Kind::Skirt => "Skirt / brim",
            Kind::Support => "Support",
            Kind::SupportInterface => "Support interface",
            Kind::Ironing => "Ironing",
            Kind::PrimeTower => "Prime tower",
            Kind::Custom => "Custom",
            Kind::Unknown => "Unknown",
        }
    }

    /// True for moves that lay down plastic while moving.
    pub fn is_extrusion(self) -> bool {
        !matches!(self, Kind::Travel | Kind::Retract | Kind::Unretract)
    }
}

/// One nozzle move. It starts where the previous move ended
/// ([`Print::start`] for the first one). 32 bytes, so a 200 MB file
/// (about 7 million moves) stays near 250 MB in memory.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Move {
    /// End position in mm.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Filament fed during the move in mm; negative for a retraction.
    pub e: f32,
    /// Requested speed in mm/s.
    pub feed: f32,
    /// 1-based line number in the source file.
    pub line: u32,
    /// Index into [`Print::layers`].
    pub layer: u32,
    pub kind: Kind,
    /// Part-cooling fan, 0..=255.
    pub fan: u8,
    /// Extrusion width in 0.01 mm (0 for non-extrusion moves).
    pub width: u8,
    /// Layer height of the extrusion in 0.01 mm.
    pub height: u8,
}

impl Move {
    pub fn pos(&self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
    pub fn width_mm(&self) -> f32 {
        self.width as f32 * 0.01
    }
    pub fn height_mm(&self) -> f32 {
        self.height as f32 * 0.01
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Layer {
    /// Z of the layer's extrusions in mm.
    pub z: f32,
    /// Moves `first..end` belong to this layer.
    pub first: u32,
    pub end: u32,
    /// Estimated time spent in this layer, seconds.
    pub time: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Flavor {
    #[default]
    Marlin,
    Klipper,
    RepRapFirmware,
}

impl Flavor {
    pub fn label(self) -> &'static str {
        match self {
            Flavor::Marlin => "Marlin",
            Flavor::Klipper => "Klipper",
            Flavor::RepRapFirmware => "RepRapFirmware",
        }
    }
}

/// Facts read from comments and commands in the file.
#[derive(Clone, Debug)]
pub struct Meta {
    pub flavor: Flavor,
    /// Slicer name as written in the file, if recognised.
    pub slicer: Option<String>,
    /// Filament diameter in mm (1.75 unless the file says otherwise).
    pub filament_diameter: f32,
    /// Filament density in g/cm³ (1.24 unless the file says otherwise).
    pub filament_density: f32,
    /// Filament price per kg from the slicer settings, if present.
    pub filament_cost_per_kg: Option<f32>,
    /// Bed rectangle `[min_x, min_y, max_x, max_y]` from the slicer settings.
    pub bed: Option<[f32; 4]>,
    /// Print time the slicer wrote into the file, seconds.
    pub slicer_time: Option<f32>,
    /// The file had `;TYPE:`-style comments.
    pub has_type_comments: bool,
    /// Line types were guessed from path shape because none were given.
    pub types_guessed: bool,
    /// The file had layer-change comments (otherwise layers come from Z).
    pub has_layer_comments: bool,
    pub lines: u64,
    pub bytes: u64,
}

impl Default for Meta {
    fn default() -> Self {
        Meta {
            flavor: Flavor::Marlin,
            slicer: None,
            filament_diameter: 1.75,
            filament_density: 1.24,
            filament_cost_per_kg: None,
            bed: None,
            slicer_time: None,
            has_type_comments: false,
            types_guessed: false,
            has_layer_comments: false,
            lines: 0,
            bytes: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KindStat {
    pub time: f32,
    pub filament_mm: f32,
    pub moves: u32,
}

#[derive(Clone, Debug)]
pub struct Stats {
    /// Estimated print time in seconds (motion and dwells; heat-up waits
    /// are not included).
    pub time: f64,
    /// Filament used by extrusion moves, mm.
    pub filament_mm: f64,
    pub travel_mm: f64,
    pub retractions: u32,
    pub per_kind: [KindStat; Kind::COUNT],
    /// Bounding box of all extrusions, `None` when nothing is extruded.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Bounding box of the part alone: its walls, infill, top and
    /// bottom, without the priming line, skirt, supports and custom
    /// moves. `None` when the file does not say what its lines are.
    pub part_bounds: Option<([f32; 3], [f32; 3])>,
    pub max_feed: f32,
    /// Highest volumetric flow of any extrusion move, mm³/s.
    pub max_flow: f32,
}

impl Default for Stats {
    fn default() -> Self {
        Stats {
            time: 0.0,
            filament_mm: 0.0,
            travel_mm: 0.0,
            retractions: 0,
            per_kind: [KindStat::default(); Kind::COUNT],
            bounds: None,
            part_bounds: None,
            max_feed: 0.0,
            max_flow: 0.0,
        }
    }
}

/// A fully parsed G-code file.
#[derive(Clone, Debug, Default)]
pub struct Print {
    pub moves: Vec<Move>,
    /// Position before the first move.
    pub start: [f32; 3],
    /// Estimated duration of each move in seconds (same length as `moves`).
    pub times: Vec<f32>,
    pub layers: Vec<Layer>,
    /// Nozzle target temperature changes: `(first move it applies to, °C)`.
    pub nozzle_temps: Vec<(u32, f32)>,
    /// Bed target temperature changes.
    pub bed_temps: Vec<(u32, f32)>,
    pub meta: Meta,
    pub stats: Stats,
}

impl Print {
    /// Start position of move `i`.
    pub fn move_start(&self, i: usize) -> [f32; 3] {
        if i == 0 {
            self.start
        } else {
            self.moves[i - 1].pos()
        }
    }

    /// Cross-section area of the filament in mm².
    pub fn filament_area(&self) -> f32 {
        let r = self.meta.filament_diameter * 0.5;
        std::f32::consts::PI * r * r
    }

    /// Volumetric flow of move `i` in mm³/s (0 for non-extrusion moves).
    pub fn flow(&self, i: usize) -> f32 {
        let m = &self.moves[i];
        if !m.kind.is_extrusion() {
            return 0.0;
        }
        let s = self.move_start(i);
        let len = ((m.x - s[0]).powi(2) + (m.y - s[1]).powi(2) + (m.z - s[2]).powi(2)).sqrt();
        if len < 1e-6 {
            return 0.0;
        }
        m.e * self.filament_area() / len * m.feed
    }

    pub fn filament_volume_mm3(&self) -> f64 {
        self.stats.filament_mm * self.filament_area() as f64
    }

    pub fn filament_weight_g(&self) -> f64 {
        self.filament_volume_mm3() / 1000.0 * self.meta.filament_density as f64
    }

    /// Filament cost for a given price per kg.
    pub fn filament_cost(&self, price_per_kg: f64) -> f64 {
        self.filament_weight_g() / 1000.0 * price_per_kg
    }

    /// Nozzle target temperature for every move, expanded from the change list.
    pub fn nozzle_temp_per_move(&self) -> Vec<f32> {
        let mut out = vec![0.0f32; self.moves.len()];
        let mut cur = 0.0;
        let mut it = self.nozzle_temps.iter().peekable();
        for (i, slot) in out.iter_mut().enumerate() {
            while let Some(&&(at, t)) = it.peek() {
                if at as usize <= i {
                    cur = t;
                    it.next();
                } else {
                    break;
                }
            }
            *slot = cur;
        }
        out
    }
}

/// Format seconds as `1d 2h 03m` / `2h 03m 04s` / `3m 04s`.
pub fn format_duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    let (d, h, m, sec) = (s / 86400, (s / 3600) % 24, (s / 60) % 60, s % 60);
    if d > 0 {
        format!("{d}d {h}h {m:02}m")
    } else if h > 0 {
        format!("{h}h {m:02}m {sec:02}s")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}
