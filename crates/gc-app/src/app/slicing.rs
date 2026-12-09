//! Turning a solid into G-code with the installed PrusaSlicer, until
//! gcode-cad has a slicer of its own. Shared by the blueprint and the
//! design screens.

use super::icons;
use std::path::{Path, PathBuf};

use eframe::egui;
use gc_view::Bed;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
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

/// A STEP file made into an STL by PrusaSlicer, which reads the curved
/// faces of real CAD files well. The STL is kept with the program's own
/// files, so the part can be opened again later. None without PrusaSlicer
/// or when it cannot read the file.
pub fn step_as_stl(step: &std::path::Path) -> Option<PathBuf> {
    let slicer = find_slicer()?;
    let about = std::fs::metadata(step).ok()?;
    let changed = about
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let folder = eframe::storage_dir("gcode-cad").unwrap_or_else(std::env::temp_dir).join("imported");
    std::fs::create_dir_all(&folder).ok()?;
    let name = step.file_stem()?.to_string_lossy().into_owned();
    let stl = folder.join(format!("{name}-{}-{changed}.stl", about.len()));
    if !stl.is_file() {
        let done = std::process::Command::new(slicer)
            .arg("--export-stl")
            .arg("--dont-arrange")
            .arg("--output")
            .arg(&stl)
            .arg(step)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok()?;
        if !done.success() || !stl.is_file() {
            let _ = std::fs::remove_file(&stl);
            return None;
        }
    }
    Some(stl)
}

/// Where the printer profile is kept: the full PrusaSlicer settings taken
/// from a G-code file that printed well, so new parts are sliced the same
/// way (start and end G-code, speeds, retraction, bed).
pub fn profile_path() -> PathBuf {
    eframe::storage_dir("gcode-cad")
        .unwrap_or_else(std::env::temp_dir)
        .join("printer-profile.ini")
}

/// The profile to slice with, if one was taken.
pub fn profile() -> Option<PathBuf> {
    Some(profile_path()).filter(|p| p.is_file())
}

/// The settings PrusaSlicer wrote at the end of a G-code file, as the
/// text of a config file it can load again.
pub fn profile_from_gcode(text: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(text);
    let mut out = String::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line == "; prusaslicer_config = begin" {
            inside = true;
            out.clear();
        } else if line == "; prusaslicer_config = end" {
            inside = false;
        } else if inside {
            if let Some(setting) = line.strip_prefix("; ") {
                out.push_str(setting);
                out.push('\n');
            }
        }
    }
    (!inside && out.contains("layer_height")).then_some(out)
}

/// Take the printer profile from a G-code file PrusaSlicer made and keep
/// it for slicing. Returns the profile's text.
pub fn install_profile(gcode: &Path) -> Result<String, String> {
    let text =
        std::fs::read(gcode).map_err(|e| format!("Could not read {}: {e}", gcode.display()))?;
    let ini = profile_from_gcode(&text).ok_or_else(|| {
        format!(
            "{} does not carry PrusaSlicer's settings; pick a G-code file sliced by PrusaSlicer",
            gcode.display()
        )
    })?;
    let target = profile_path();
    if let Some(dir) = target.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::document::write_atomically(&target, ini.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", target.display()))?;
    Ok(ini)
}

/// One setting of a profile, as text.
pub fn profile_value<'a>(ini: &'a str, key: &str) -> Option<&'a str> {
    ini.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then_some(v.trim())
    })
}

fn first_number(text: &str) -> Option<f32> {
    text.split([',', ';'])
        .next()?
        .trim()
        .trim_end_matches('%')
        .parse()
        .ok()
}

/// The few settings shown in the window, as the profile has them.
pub fn settings_from_profile(ini: &str) -> SliceSettings {
    let d = SliceSettings::default();
    let number = |key: &str, fallback: f32| {
        profile_value(ini, key)
            .and_then(first_number)
            .unwrap_or(fallback)
    };
    SliceSettings {
        layer: number("layer_height", d.layer),
        infill: number("fill_density", d.infill),
        nozzle: number("temperature", d.nozzle),
        bed: number("bed_temperature", d.bed),
        supports: profile_value(ini, "support_material") == Some("1"),
    }
}

/// Middle of the bed a profile describes ("3x3,228x3,228x228,3x228").
fn profile_centre(ini: &str) -> Option<[f32; 2]> {
    let shape = profile_value(ini, "bed_shape")?;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for corner in shape.split(',') {
        let (x, y) = corner.split_once('x')?;
        for (k, v) in [x, y].into_iter().enumerate() {
            let v: f32 = v.trim().parse().ok()?;
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    Some([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
}

/// Slice `stl` into `out`, centred on the bed, and append `tail` (the
/// stored blueprint or model) to the G-code. With a printer profile the
/// part is sliced with that printer's own settings. Blocks until the
/// slicer is done, so call it from a worker thread.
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
    cmd.args(["--export-gcode", "--loglevel", "1"]);
    let profile = profile();
    let profile_text = profile
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok());
    match (&profile, &profile_text) {
        (Some(path), Some(text)) => {
            let centre = profile_centre(text).unwrap_or([w / 2.0, d / 2.0]);
            cmd.arg("--load")
                .arg(path)
                .arg(format!("--center={},{}", centre[0], centre[1]));
        }
        _ => {
            cmd.args(["--gcode-flavor", "klipper"])
                .arg(format!("--bed-shape=0x0,{w}x0,{w}x{d},0x{d}"))
                .arg(format!("--center={},{}", w / 2.0, d / 2.0));
        }
    }
    cmd.arg(format!("--layer-height={}", s.layer))
    .arg(format!("--first-layer-height={}", s.layer))
    .arg(format!("--fill-density={}%", s.infill))
    .arg(format!("--temperature={}", s.nozzle))
    .arg(format!("--first-layer-temperature={}", s.nozzle))
    .arg(format!("--bed-temperature={}", s.bed))
    .arg(format!("--first-layer-bed-temperature={}", s.bed))
    .arg(format!("--support-material={}", s.supports as u8));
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

/// What the user asked for under the print settings.
#[derive(Clone, Copy, PartialEq)]
pub enum ProfileAction {
    /// Pick a G-code file to take the printer's settings from.
    Pick,
    Forget,
}

/// The few print settings asked before slicing, and where the rest of
/// the settings come from.
/// `overhang`: mm² of the part that hangs in the air as it stands.
pub fn settings_ui(
    ui: &mut egui::Ui,
    s: &mut SliceSettings,
    overhang: f32,
) -> Option<ProfileAction> {
    let mut action = None;
    let source = profile()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|ini| {
            profile_value(&ini, "printer_settings_id")
                .map(|v| v.trim_matches('"').to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "an earlier print".to_string())
        });
    match &source {
        Some(name) => {
            ui.label(format!("Sliced like your earlier prints ({name})."));
            ui.horizontal(|ui| {
                if icons::button(ui, "Other file…").clicked() {
                    action = Some(ProfileAction::Pick);
                }
                if icons::button(ui, "Forget")
                    .on_hover_text("Go back to PrusaSlicer's standard settings")
                    .clicked()
                {
                    action = Some(ProfileAction::Forget);
                }
            });
        }
        None => {
            ui.weak("Sliced with PrusaSlicer's standard settings.");
            if icons::button(ui, "Use the settings of an earlier print…")
                .on_hover_text("Pick a G-code file from PrusaSlicer that printed well; new parts get the same start and end G-code, speeds and retraction")
                .clicked()
            {
                action = Some(ProfileAction::Pick);
            }
        }
    }
    ui.add_space(4.0);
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
    if overhang > 15.0 && !s.supports {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "About {:.1} cm² of this part hangs in the air. Switch supports on, or turn the part so that side rests on the bed. Short bridges, like the top of a small hole, print fine without.",
                overhang / 100.0
            ),
        );
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAIL: &str = "G1 X1\n; prusaslicer_config = begin\n; bed_shape = 3x3,228x3,228x228,3x228\n; bed_temperature = 60\n; fill_density = 15%\n; layer_height = 0.28\n; printer_settings_id = \"Creality Ender-3 (0.4 mm nozzle)\"\n; start_gcode = G90 ; use absolute\\nG28\n; support_material = 0\n; temperature = 205,205\n; prusaslicer_config = end\n";

    #[test]
    fn a_profile_is_taken_from_sliced_gcode() {
        let ini = profile_from_gcode(TAIL.as_bytes()).unwrap();
        assert!(ini.starts_with("bed_shape = "));
        assert_eq!(profile_value(&ini, "start_gcode"), Some("G90 ; use absolute\\nG28"));
        assert_eq!(profile_centre(&ini), Some([115.5, 115.5]));
        let s = settings_from_profile(&ini);
        assert_eq!((s.layer, s.infill, s.nozzle, s.bed, s.supports), (0.28, 15.0, 205.0, 60.0, false));
        assert!(profile_from_gcode(b"G28\nG1 X5\n").is_none());
        assert!(profile_from_gcode(b"; prusaslicer_config = begin\n; layer_height = 0.2\n").is_none());
    }
}
