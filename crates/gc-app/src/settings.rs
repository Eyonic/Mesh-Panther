//! What the app remembers between runs (stored by eframe as plain text
//! under ~/.local/share/gcode-cad/).

use std::path::PathBuf;

use gc_gcode::Kind;
use gc_view::ColorMode;

pub const KEY: &str = "gcode-cad-settings";

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Bed size and build height in mm, used when the file does not say.
    pub bed: [f32; 3],
    /// Take the bed size from the file when it has one.
    pub bed_from_file: bool,
    pub show_bed: bool,
    pub show_seams: bool,
    pub price_per_kg: f32,
    pub color_mode: u8,
    /// Hidden line types, by `Kind` number.
    pub hidden_kinds: Vec<u8>,
    pub recent: Vec<PathBuf>,
    pub last_dir: Option<PathBuf>,
    /// The printer's Moonraker address, `host:port`.
    pub printer: String,
    /// The print settings last used for slicing a design.
    pub slice: crate::app::SliceSettings,
    /// The guide: a line of explanation with every part of the screen.
    pub guide: bool,
    /// Set once the program's own slicer was made the standard choice on
    /// this computer (it was not, before it had printed real parts).
    pub own_slicer_standard: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bed: [250.0, 250.0, 250.0],
            bed_from_file: true,
            show_bed: true,
            show_seams: false,
            price_per_kg: 22.0,
            color_mode: 0,
            // (The moves through the air hide the part under a web of
            // lines; they are one click away in the list.)
            hidden_kinds: vec![Kind::Travel as u8],
            recent: Vec::new(),
            last_dir: None,
            printer: String::new(),
            slice: Default::default(),
            guide: true,
            own_slicer_standard: false,
        }
    }
}

impl Settings {
    pub fn color_mode(&self) -> ColorMode {
        ColorMode::ALL
            .get(self.color_mode as usize)
            .copied()
            .unwrap_or_default()
    }

    pub fn set_color_mode(&mut self, mode: ColorMode) {
        self.color_mode = ColorMode::ALL.iter().position(|m| *m == mode).unwrap_or(0) as u8;
    }

    pub fn visible(&self) -> [bool; Kind::COUNT] {
        let mut v = [true; Kind::COUNT];
        for &k in &self.hidden_kinds {
            if let Some(slot) = v.get_mut(k as usize) {
                *slot = false;
            }
        }
        v
    }

    pub fn set_visible(&mut self, kind: Kind, visible: bool) {
        self.hidden_kinds.retain(|k| *k != kind as u8);
        if !visible {
            self.hidden_kinds.push(kind as u8);
        }
    }

    pub fn remember_file(&mut self, path: &std::path::Path) {
        let path = path.to_path_buf();
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path.clone());
        self.recent.truncate(10);
        self.last_dir = path.parent().map(PathBuf::from);
    }
}
