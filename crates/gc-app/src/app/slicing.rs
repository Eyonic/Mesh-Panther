//! Turning a solid into G-code with the installed PrusaSlicer, until
//! gcode-cad has a slicer of its own. Shared by the blueprint and the
//! design screens.

use std::path::{Path, PathBuf};

use eframe::egui;
use gc_view::Bed;

#[derive(Clone, Copy, PartialEq)]
pub struct SliceSettings {
    pub layer: f32,
    pub infill: f32,
    pub nozzle: f32,
    pub bed: f32,
    pub supports: bool,
}

impl Default for SliceSettings {
    fn default() -> Self {
        SliceSettings {
            layer: 0.2,
            infill: 15.0,
            nozzle: 210.0,
            bed: 60.0,
            supports: false,
        }
    }
}

pub fn find_slicer() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| ["prusa-slicer", "PrusaSlicer"].map(|name| dir.join(name)))
        .find(|p| p.is_file())
}

/// Slice `stl` into `out`, centred on the bed, and append `tail` (the
/// stored blueprint or model) to the G-code. Blocks until the slicer is
/// done, so call it from a worker thread.
pub fn slice(
    slicer: &Path,
    stl: &[u8],
    out: &Path,
    s: SliceSettings,
    bed: Bed,
    tail: &str,
) -> Result<PathBuf, String> {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stl_path =
        std::env::temp_dir().join(format!("gcode-cad-{}-{n}.stl", std::process::id()));
    std::fs::write(&stl_path, stl)
        .map_err(|e| format!("Could not write {}: {e}", stl_path.display()))?;
    let (w, d) = (bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]);
    let mut cmd = std::process::Command::new(slicer);
    cmd.args([
        "--export-gcode",
        "--loglevel",
        "1",
        "--gcode-flavor",
        "klipper",
    ])
    .arg(format!("--layer-height={}", s.layer))
    .arg(format!("--first-layer-height={}", s.layer))
    .arg(format!("--fill-density={}%", s.infill))
    .arg(format!("--temperature={}", s.nozzle))
    .arg(format!("--first-layer-temperature={}", s.nozzle))
    .arg(format!("--bed-temperature={}", s.bed))
    .arg(format!("--first-layer-bed-temperature={}", s.bed))
    .arg(format!("--bed-shape=0x0,{w}x0,{w}x{d},0x{d}"))
    .arg(format!("--center={},{}", w / 2.0, d / 2.0));
    if s.supports {
        cmd.arg("--support-material");
    }
    let run = cmd.arg(&stl_path).arg("-o").arg(out).output();
    let _ = std::fs::remove_file(&stl_path);
    let run = run.map_err(|e| format!("Could not start {}: {e}", slicer.display()))?;
    if !run.status.success() {
        let text = String::from_utf8_lossy(&run.stderr);
        let last = text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no message");
        return Err(format!("PrusaSlicer could not slice the part: {last}"));
    }
    let gcode = std::fs::read_to_string(out)
        .map_err(|e| format!("Could not read {}: {e}", out.display()))?;
    // Whatever design an older version of this file carried is replaced.
    let mut gcode = gc_model::strip(&gc_blueprint::strip(&gcode));
    gcode.push_str(tail);
    crate::document::write_atomically(out, gcode.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", out.display()))?;
    Ok(out.to_path_buf())
}

/// The few print settings asked before slicing.
pub fn settings_ui(ui: &mut egui::Ui, s: &mut SliceSettings) {
    egui::Grid::new("slice-settings")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Layer height");
            ui.add(
                egui::DragValue::new(&mut s.layer)
                    .speed(0.01)
                    .range(0.05..=0.6)
                    .suffix(" mm"),
            );
            ui.end_row();
            ui.label("Infill");
            ui.add(
                egui::DragValue::new(&mut s.infill)
                    .speed(1.0)
                    .range(0.0..=100.0)
                    .suffix(" %"),
            );
            ui.end_row();
            ui.label("Nozzle");
            ui.add(
                egui::DragValue::new(&mut s.nozzle)
                    .speed(1.0)
                    .range(150.0..=320.0)
                    .suffix(" °C"),
            );
            ui.end_row();
            ui.label("Bed");
            ui.add(
                egui::DragValue::new(&mut s.bed)
                    .speed(1.0)
                    .range(0.0..=120.0)
                    .suffix(" °C"),
            );
            ui.end_row();
        });
    ui.checkbox(&mut s.supports, "Supports (for overhanging parts)");
}
