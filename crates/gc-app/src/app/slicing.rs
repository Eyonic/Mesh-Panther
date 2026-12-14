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
    /// Sliced by gcode-cad's own slicer, not by PrusaSlicer.
    pub own: bool,
    /// The infill of its own slicer: 0 lines, 1 squares, 2 triangles,
    /// 3 gyroid waves, 4 cubes, 5 honeycomb, 6 rings.
    pub pattern: u8,
    /// Its own slicer smooths the top.
    pub iron: bool,
    /// Thinner layers where the outside slopes (own slicer only).
    pub fine: bool,
    /// Its own slicer lays a raft under the part.
    pub raft: bool,
    /// Its own slicer turns the part onto the side that prints best.
    pub best_side: bool,
    /// Its own slicer makes the supports as trees.
    pub trees: bool,
    /// Its own slicer keeps all of the infill near every surface and
    /// puts less deep inside.
    pub adaptive: bool,
    /// Its own slicer puts less infill deep inside the part.
    pub under_roofs: bool,
    /// Its own slicer puts infill only where it holds a roof up.
    pub vault: bool,
    /// Its own slicer makes the seam a slanted overlap.
    pub scarf: bool,
    /// Its own slicer gives the outside a rough skin.
    pub fuzzy: bool,
    /// What kind of roughness: 0 loose specks, 1 flowing waves, 2 bumps,
    /// 3 ridges, 4 patches.
    pub fuzzy_kind: u8,
    /// Its own slicer makes holes this many mm wider all round.
    pub hole_grow: f32,
    /// Its own slicer prints this many of the part side by side.
    pub copies: u32,
    /// Its own slicer makes the part this many percent of its size.
    pub size: f32,
    /// Its own slicer turns the part this many degrees on the bed.
    pub turn: f32,
    /// Which side its own slicer lays down: 0 as it is, 1 its front, 2
    /// its back, 3 its left, 4 its right, 5 its top; 6 to 11 its biggest
    /// flat side, the next biggest, and so on.
    pub side_down: u8,
    /// Its own slicer prints the part's mirror image.
    pub mirror: bool,
    /// Its own slicer cuts the part level at this height in mm above its
    /// lowest point, as it lies (0: not cut), and prints one piece.
    pub cut_at: f32,
    /// The piece above the cut is the one printed, not the one below.
    pub cut_upper: bool,
    /// Holes for pins in the cut face, to line the pieces up.
    pub cut_pins: bool,
    /// Walls, closed layers on top and underneath, and the width of a
    /// brim in mm, for its own slicer (-1: as the printer settings say).
    pub walls: i16,
    pub top_layers: i16,
    pub bottom_layers: i16,
    pub brim: f32,
    /// How fast its own slicer prints, in percent of the printer
    /// settings' speeds.
    pub speed: f32,
    /// The quick choice last clicked: 1 quick, 2 everyday, 3 good-looking,
    /// 4 strong (0: none).
    pub made_for: u8,
    /// Its own slicer prints the parts on the bed one after the other.
    pub one_by_one: bool,
    /// For that: how far the print head reaches round the nozzle, and how
    /// high a finished part may be under the bar the head hangs from, mm.
    pub head_round: f32,
    pub head_under: f32,
    /// Its own slicer puts supports only where they can stand on the bed.
    pub support_from_bed: bool,
    /// Its own slicer supports what lies flatter than this many degrees
    /// (0: as the printer settings say).
    pub support_flatter: f32,
    /// Its own slicer leaves bridges up to this many mm unsupported (0: as
    /// the printer settings say).
    pub bridge_free: f32,
    /// The ways the fill of its own slicer runs, layer after layer: 0 two
    /// ways across each other, 1 three ways (0, 60, 120 degrees), 2 four
    /// ways (0, 45, 90, 135 degrees).
    pub fill_ways: u8,
    /// Where its own slicer puts the seam: 0 as the printer settings say,
    /// 1 at the back, 2 the front, 3 the left, 4 the right, 5 the nearest
    /// corner, 6 somewhere else on every layer.
    pub seam: u8,
    /// Its own slicer prints only the outer wall where a layer is a top.
    pub one_top_wall: bool,
    /// Its own slicer gives the very short lines of a closed layer less
    /// plastic.
    pub small_flow: bool,
    /// Its own slicer keeps the inner walls clear of the outer one.
    pub precise_wall: bool,
    /// Its own slicer lets a wall slow down and speed up in steps.
    pub gentle_flow: bool,
    /// Its own slicer lets sloping tops follow the true shape.
    pub contour_tops: bool,
    /// Its own slicer lays the infill every other layer, twice as thick.
    pub infill_combine: bool,
    /// Its own slicer leaves two layers of air over supports instead of one.
    pub support_loose: bool,
    /// A layer of air under a support that stands on the part.
    pub support_air_below: bool,
    /// Rings where a support touches the part.
    pub support_rings: bool,
    /// Its own slicer slows the wall above an edge that hung out.
    pub curl_slow: bool,
    /// Two walls more where a layer hangs over the one below.
    pub overhang_walls: bool,
    /// The sparse infill of a layer before its walls.
    pub infill_first: bool,
    /// Walls take up a strip beside them that is too thin for a line.
    pub even_walls: bool,
    /// The underside in rings, the walls the other way round, and how
    /// much plastic the top gets (percent; 0: as the printer settings say).
    pub bottom_rings: bool,
    pub walls_reversed: bool,
    pub top_flow: f32,
    /// One wall more on every other layer; how wide support lines are
    /// (mm; 0: as the printer settings say); and lifting only between
    /// two heights (mm; 0: everywhere).
    /// Inner seams not in one line; a photo asked of the printer at
    /// every layer.
    pub seam_stagger: bool,
    pub timelapse: bool,
    /// The part comes out exactly as tall as it is drawn.
    pub exact_height: bool,
    /// Round stretches as arcs (G2/G3).
    pub arcs: bool,
    /// A thin skin over a wide hole under a narrow one.
    pub hole_skin: bool,
    /// Bridges over a wide hole under a narrow one, the hole left open.
    pub hole_bridges: bool,
    /// No closed lines behind sloping walls where the walls alone do.
    #[serde(default)]
    pub lean_slopes: bool,
    pub alternate_wall: bool,
    pub support_width: f32,
    pub lift_above: f32,
    pub lift_below: f32,
    /// A tuning print whose walls keep their speed: not slowed down
    /// for a layer to cool.
    pub tune_fast: bool,
    /// Its own slicer steps inward when the outer wall has gone round.
    pub seam_tuck: bool,
    /// Its own slicer climbs to full speed over this many layers.
    pub slow_layers: u8,
    /// Trees: how far a branch leans (degrees) and how far apart they
    /// begin (mm). 0: as the printer settings say, or the usual.
    pub tree_angle: f32,
    pub tree_apart: f32,
    /// How fast moves without printing speed up (mm/s2), and how fast
    /// the wall that shows and the other lines take a corner (mm/s).
    /// 0: as the printer settings say.
    pub travel_accel: f32,
    pub corner_outer: f32,
    pub corner_rest: f32,
    /// Its own slicer makes the part differently between two heights:
    /// from, to (mm above the bed), infill in percent, walls.
    /// Layer heights set by hand: up to six points of (height above the
    /// bed, layer height there), the first `curve_points` of them.
    pub curve: bool,
    pub curve_points: u8,
    pub curve_at: [(f32, f32); 6],
    pub band: bool,
    pub band_from: f32,
    pub band_to: f32,
    pub band_infill: f32,
    pub band_walls: u8,
    /// And layers this high there (0: as everywhere).
    pub band_layer: f32,
    /// Its own slicer stops the print at this height in mm (0: never),
    /// for another filament or just to wait.
    pub pause_at: f32,
    pub pause_change: bool,
    /// All settings of its own slicer are in view, not only the few
    /// plain choices.
    pub all_settings: bool,
    /// Its own slicer prints round holes with flat sides, true to size.
    pub polyholes: bool,
    /// Its own slicer leaves small round holes exactly as drawn (it
    /// otherwise makes them a little wider, because they print tight).
    pub exact_holes: bool,
    /// Its own slicer leaves a hole that begins in a bridged roof open
    /// (it otherwise closes it with a skin of two layers).
    pub open_roof_holes: bool,
    /// Its own slicer puts round pads under sharp corners.
    pub ears: bool,
    /// Its own slicer prints the wall that shows between the inner ones.
    pub sandwich: bool,
    /// Its own slicer makes a vase: one wall spiralling up.
    pub vase: bool,
    /// Its own slicer goes round inside the part and not across it.
    pub inside_travel: bool,
}

impl Default for SliceSettings {
    fn default() -> Self {
        SliceSettings {
            layer: 0.2,
            infill: 15.0,
            nozzle: 210.0,
            bed: 60.0,
            supports: false,
            own: true,
            pattern: 0,
            iron: false,
            fine: false,
            raft: false,
            best_side: false,
            trees: false,
            adaptive: false,
            under_roofs: false,
            vault: false,
            scarf: false,
            fuzzy: false,
            fuzzy_kind: 0,
            hole_grow: 0.0,
            copies: 1,
            size: 100.0,
            turn: 0.0,
            side_down: 0,
            mirror: false,
            cut_at: 0.0,
            cut_upper: false,
            cut_pins: false,
            walls: -1,
            top_layers: -1,
            bottom_layers: -1,
            brim: -1.0,
            speed: 100.0,
            made_for: 0,
            one_by_one: false,
            head_round: 40.0,
            head_under: 20.0,
            support_from_bed: false,
            support_flatter: 0.0,
            bridge_free: 0.0,
            fill_ways: 0,
            seam: 0,
            one_top_wall: false,
            small_flow: false,
            precise_wall: false,
            gentle_flow: false,
            contour_tops: false,
            infill_combine: false,
            support_loose: false,
            support_air_below: false,
            support_rings: false,
            curl_slow: false,
            overhang_walls: false,
            infill_first: false,
            even_walls: false,
            tune_fast: false,
            seam_stagger: false,
            exact_height: false,
            arcs: false,
            hole_skin: false,
            hole_bridges: false,
            lean_slopes: false,
            timelapse: false,
            alternate_wall: false,
            support_width: 0.0,
            lift_above: 0.0,
            lift_below: 0.0,
            bottom_rings: false,
            walls_reversed: false,
            top_flow: 0.0,
            seam_tuck: false,
            slow_layers: 0,
            tree_angle: 0.0,
            tree_apart: 0.0,
            travel_accel: 0.0,
            corner_outer: 0.0,
            corner_rest: 0.0,
            curve: false,
            curve_points: 0,
            curve_at: [(0.0, 0.2); 6],
            band: false,
            band_from: 0.0,
            band_to: 5.0,
            band_infill: 60.0,
            band_walls: 0,
            band_layer: 0.0,
            pause_at: 0.0,
            pause_change: true,
            all_settings: false,
            polyholes: false,
            exact_holes: false,
            open_roof_holes: false,
            ears: false,
            sandwich: false,
            vase: false,
            inside_travel: false,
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
        own: true,
        pattern: match profile_value(ini, "fill_pattern") {
            Some("grid") => 1,
            Some("triangles") => 2,
            Some("stars") => 7,
            Some("alignedrectilinear") => 8,
            Some("archimedeanchords") => 9,
            Some("crosshatch") => 10,
            Some("2dlattice") => 11,
            Some("hilbertcurve") => 12,
            Some("octagramspiral") => 13,
            Some("tpmsd") | Some("tpms-d") => 14,
            Some("tpmsfk") | Some("tpms-fk") => 15,
            Some("quartercubic") => 16,
            Some("3dhoneycomb") => 17,
            Some("crosszag") => 18,
            Some("lockedzag") => 19,
            Some("cubic") | Some("adaptivecubic") | Some("supportcubic") => 4,
            Some("gyroid") => 3,
            Some("honeycomb") => 5,
            Some("concentric") => 6,
            _ => 0,
        },
        iron: false,
        fine: false,
        raft: false,
        best_side: false,
        trees: matches!(profile_value(ini, "support_material_style"), Some("organic") | Some("tree")),
        adaptive: profile_value(ini, "fill_pattern") == Some("adaptivecubic"),
        under_roofs: profile_value(ini, "fill_pattern") == Some("supportcubic"),
        vault: profile_value(ini, "fill_pattern") == Some("lightning"),
        scarf: false,
        fuzzy: matches!(profile_value(ini, "fuzzy_skin"), Some("external") | Some("all") | Some("allwalls")),
        fuzzy_kind: match profile_value(ini, "fuzzy_skin_noise_type") {
            Some("perlin") => 1,
            Some("billow") => 2,
            Some("ridgedmulti") => 3,
            Some("voronoi") => 4,
            _ => 0,
        },
        hole_grow: tuned("hole_grow").clamp(0.0, 1.0) as f32,
        copies: 1,
        size: 100.0,
        turn: 0.0,
        side_down: 0,
        mirror: false,
        cut_at: 0.0,
        cut_upper: false,
        cut_pins: false,
        walls: -1,
        top_layers: -1,
        bottom_layers: -1,
        brim: -1.0,
        speed: 100.0,
        made_for: 0,
        one_by_one: false,
        head_round: number_of(ini, "extruder_clearance_radius", 40.0),
        head_under: number_of(ini, "extruder_clearance_height", 20.0),
        support_from_bed: profile_value(ini, "support_material_buildplate_only") == Some("1"),
        support_flatter: 0.0,
        bridge_free: 0.0,
        fill_ways: 0,
        seam: 0,
        one_top_wall: matches!(profile_value(ini, "top_one_perimeter_type"), Some("top") | Some("topmost")),
        small_flow: false,
        precise_wall: false,
        gentle_flow: false,
        contour_tops: false,
        infill_combine: false,
        support_loose: false,
        support_air_below: false,
        support_rings: false,
        curl_slow: false,
        overhang_walls: false,
        infill_first: false,
        even_walls: false,
        tune_fast: false,
        seam_stagger: false,
        exact_height: false,
        arcs: false,
        hole_skin: false,
        hole_bridges: false,
        lean_slopes: false,
        timelapse: false,
        alternate_wall: false,
        support_width: 0.0,
        lift_above: 0.0,
        lift_below: 0.0,
        bottom_rings: false,
        walls_reversed: false,
        top_flow: 0.0,
        seam_tuck: false,
        slow_layers: 0,
        tree_angle: 0.0,
        tree_apart: 0.0,
        travel_accel: 0.0,
        corner_outer: 0.0,
        corner_rest: 0.0,
        curve: false,
        curve_points: 0,
        curve_at: [(0.0, 0.2); 6],
        band: false,
        band_from: 0.0,
        band_to: 5.0,
        band_infill: 60.0,
        band_walls: 0,
        band_layer: 0.0,
        pause_at: 0.0,
        pause_change: true,
        all_settings: false,
        polyholes: false,
        exact_holes: false,
        open_roof_holes: false,
        ears: false,
        sandwich: false,
        vase: profile_value(ini, "spiral_vase") == Some("1"),
        inside_travel: profile_value(ini, "avoid_crossing_perimeters") == Some("1"),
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
    if s.own {
        return slice_own(stl, out, s, bed, tail);
    }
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

/// The same with gcode-cad's own slicer. Speeds, widths and retraction
/// come from the printer profile when there is one; the start and end
/// G-code are plain ones of its own (the profile's are written in
/// PrusaSlicer's own language).
pub fn slice_own(stl: &[u8], out: &Path, s: SliceSettings, bed: Bed, tail: &str) -> Result<PathBuf, String> {
    slice_triangles(gc_slice::read_stl(stl)?, out, s, bed, tail, None)
}

/// The sides a part can be laid on, as `side_down` counts them.
pub const SIDES: [&str; 12] = [
    "As it is",
    "Its front",
    "Its back",
    "Its left side",
    "Its right side",
    "Its top",
    "Its biggest flat side",
    "Its 2nd biggest flat side",
    "Its 3rd biggest flat side",
    "Its 4th biggest flat side",
    "Its 5th biggest flat side",
    "Its 6th biggest flat side",
];

/// Everything that goes on the bed as it will lie there with these
/// settings, before any of it is sliced.
pub struct Laid {
    /// All the parts, standing on the bed and in its middle.
    pub triangles: Vec<gc_slice::Triangle>,
    /// How much room they take together: wide, deep and high.
    pub size: [f32; 3],
    /// Why this cannot be printed so, when it cannot.
    pub problem: Option<String>,
    /// mm² that hang in the air flatter than 45 degrees, and mm² that
    /// rest on the bed.
    pub hangs: f64,
    pub rests: f64,
    /// Whether the part was turned onto a better side by itself.
    pub turned: bool,
}

/// The part with its copies and the other parts of the bed, laid as the
/// slicer will lay them. What does not fit is laid out all the same, so
/// it can be seen sticking out.
pub fn laid_out(triangles: Vec<gc_slice::Triangle>, s: &SliceSettings, bed: Bed) -> Laid {
    let triangles = placed_whole(triangles, s);
    let (triangles, turned) = if s.best_side { gc_slice::best_side_down(&triangles) } else { (triangles, false) };
    let triangles = cut_level(triangles, s);
    let copies = s.copies.clamp(1, 100) as usize;
    let mut problem = None;
    let mut others: Vec<Vec<gc_slice::Triangle>> = Vec::new();
    for path in if s.own { plate() } else { Vec::new() } {
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| gc_slice::read_stl(&bytes)) {
            Ok(part) => others.push(part),
            Err(e) => problem = Some(format!("Could not read {}: {e}", path.display())),
        }
    }
    let endless = Bed { min: [0.0; 2], max: [1e6; 2], height: bed.height };
    let all = if !others.is_empty() || (s.one_by_one && copies > 1) {
        let apart = if s.one_by_one { s.head_round.clamp(5.0, 200.0) + 3.0 } else { 6.0 };
        let mut parts = vec![triangles; copies];
        parts.extend(others);
        match in_rows_apart(parts.clone(), bed, apart) {
            Ok((all, ..)) => all,
            Err(e) => {
                problem = Some(e);
                in_rows_apart(parts, endless, apart).map(|(all, ..)| all).unwrap_or_default()
            }
        }
    } else if copies > 1 {
        match side_by_side(&triangles, copies, bed) {
            Ok((all, _)) => all,
            Err(e) => {
                problem = Some(e);
                side_by_side(&triangles, copies, endless).map(|(all, _)| all).unwrap_or_default()
            }
        }
    } else {
        triangles
    };
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in all.iter().flatten() {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if all.is_empty() {
        return Laid { triangles: all, size: [0.0; 3], problem, hangs: 0.0, rests: 0.0, turned };
    }
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let room = [bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]];
    if problem.is_none() {
        if bed.height > 0.0 && size[2] > bed.height {
            problem = Some(format!("It is {:.0} mm tall and the printer goes {:.0} mm high. Lay it down or cut it in pieces.", size[2], bed.height));
        } else if size[0] > room[0] || size[1] > room[1] {
            problem = Some(format!("It is {:.0} x {:.0} mm and the bed is {:.0} x {:.0} mm. Turn it, make it smaller, or cut it in pieces.", size[0], size[1], room[0], room[1]));
        }
    }
    let by = [(bed.min[0] + bed.max[0]) / 2.0 - (lo[0] + hi[0]) / 2.0, (bed.min[1] + bed.max[1]) / 2.0 - (lo[1] + hi[1]) / 2.0, -lo[2]];
    let triangles: Vec<gc_slice::Triangle> = all.into_iter().map(|t| t.map(|p| [p[0] + by[0], p[1] + by[1], p[2] + by[2]])).collect();
    let (_, rests) = gc_slice::hangs_and_rests(&triangles);
    // What hangs: faces looking down flatter than 45 degrees, but not
    // the first layer's own edge, which a mesh rounds off a little.
    let hangs: f64 = triangles
        .iter()
        .filter(|t| (t[0][2] + t[1][2] + t[2][2]) / 3.0 >= 0.3)
        .map(|t| {
            let [a, b, c] = t.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let twice = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if twice > 1e-9 && n[2] / twice < -0.72 { twice / 2.0 } else { 0.0 }
        })
        .sum();
    Laid { triangles, size, problem, hangs, rests, turned }
}

/// The part as it was asked to lie: another side down, turned on the
/// bed, mirrored, bigger or smaller.
fn placed_whole(mut triangles: Vec<gc_slice::Triangle>, s: &SliceSettings) -> Vec<gc_slice::Triangle> {
    // (On one of its own flat sides, wherever that faces.)
    if s.side_down >= 6 {
        if let Some(way) = gc_slice::flat_sides(&triangles).get(s.side_down as usize - 6) {
            triangles = gc_slice::laid_on(&triangles, *way);
        }
    }
    let size = if s.size.is_finite() && s.size > 0.0 { (s.size / 100.0).clamp(0.01, 100.0) } else { 1.0 };
    let (sin, cos) = if s.turn.is_finite() { s.turn.to_radians().sin_cos() } else { (0.0, 1.0) };
    if size == 1.0 && s.turn == 0.0 && s.side_down == 0 && !s.mirror {
        return triangles;
    }
    for triangle in &mut triangles {
        for p in triangle.iter_mut() {
            let [x, y, z] = *p;
            // (A quarter or half turn about a line along the bed.)
            let [x, y, z] = match s.side_down {
                1 => [x, z, -y],
                2 => [x, -z, y],
                3 => [z, y, -x],
                4 => [-z, y, x],
                5 => [x, -y, -z],
                _ => [x, y, z],
            };
            let x = if s.mirror { -x } else { x };
            *p = [(x * cos - y * sin) * size, (x * sin + y * cos) * size, z * size];
        }
        if s.mirror {
            // (Still the outside out.)
            triangle.swap(1, 2);
        }
    }
    triangles
}

/// The same, and cut level where that was asked.
#[cfg(test)]
fn placed(triangles: Vec<gc_slice::Triangle>, s: &SliceSettings) -> Vec<gc_slice::Triangle> {
    cut_level(placed_whole(triangles, s), s)
}

/// The piece of the part under or over a level cut. (The cut is left
/// open: the slicer closes it like any top or bottom.)
fn cut_level(triangles: Vec<gc_slice::Triangle>, s: &SliceSettings) -> Vec<gc_slice::Triangle> {
    if !(s.cut_at.is_finite() && s.cut_at > 0.0) {
        return triangles;
    }
    let low = triangles.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
    let high = triangles.iter().flatten().map(|p| p[2]).fold(f32::MIN, f32::max);
    let level = low + s.cut_at;
    if level >= high {
        return triangles;
    }
    // (How far a point is on the side that is kept.)
    let kept = |p: [f32; 3]| if s.cut_upper { p[2] - level } else { level - p[2] };
    let mut out = Vec::with_capacity(triangles.len());
    for t in triangles {
        // The corners that are kept, and where an edge crosses the level.
        let mut ring: Vec<[f32; 3]> = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (da, db) = (kept(a), kept(b));
            if da >= 0.0 {
                ring.push(a);
            }
            if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                let f = da / (da - db);
                ring.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, level]);
            }
        }
        for k in 1..ring.len().saturating_sub(1) {
            out.push([ring[0], ring[k], ring[k + 1]]);
        }
    }
    out
}

impl SliceSettings {
    /// The handful of settings that go with what matters most for a
    /// part: 1 quick, 2 everyday, 3 good-looking, 4 strong. Where the part
    /// lies, its size, supports and temperatures stay as they are.
    pub fn make_it(&mut self, what: u8) {
        let ini = profile().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let usual = settings_from_profile(&ini);
        // First everything this touches back to plain.
        (self.layer, self.infill, self.pattern) = (usual.layer, usual.infill, usual.pattern);
        (self.walls, self.top_layers, self.bottom_layers, self.speed, self.fill_ways) = (-1, -1, -1, 100.0, 0);
        self.small_flow = what == 3;
        self.gentle_flow = what == 3;
        self.infill_combine = what == 3;
        self.seam_tuck = what == 3;
        (self.scarf, self.one_top_wall, self.fine, self.iron, self.under_roofs, self.adaptive, self.vault) = (false, false, false, false, false, false, false);
        match what {
            1 => (self.layer, self.infill, self.speed, self.under_roofs) = (0.28, 10.0, 130.0, true),
            3 => (self.layer, self.fine, self.scarf, self.one_top_wall, self.speed) = (0.16, true, true, true, 85.0),
            4 => (self.walls, self.top_layers, self.bottom_layers, self.infill, self.pattern, self.fill_ways) = (4, 6, 5, 40.0, 4, 1),
            _ => {}
        }
        self.made_for = what;
    }
}

/// A number of a profile, or what is usual.
/// How many layers of air are left between a support and the part: above
/// the support (under what it carries) and below it (where it stands on
/// the part). `above` and `below` are the profile's distances in mm.
///
/// A thick bridge strand is as tall as the nozzle is wide and hangs
/// below its own layer by the difference, so that much comes on top of
/// the distance asked for. A distance of 0 below means "the same as
/// above"; only a profile that asks for no gap above either (supports
/// that wash away) gets none, unless the box for a gap below is ticked.
fn support_gaps(layer: f64, nozzle: f64, thick_bridges: bool, above: f64, below: f64, loose: bool, gap_below_wanted: bool) -> (usize, usize) {
    let hangs = if thick_bridges { (nozzle - layer).max(0.0) } else { 0.0 };
    let air = (((above + hangs) / layer) - 0.01).ceil().clamp(1.0, 3.0) as usize;
    let air = if loose { (air + 1).min(3) } else { air };
    let air_below = if below > 0.0 {
        (below / layer).round().clamp(1.0, 3.0) as usize
    } else if above > 0.0 {
        (above / layer).round().clamp(1.0, 3.0) as usize
    } else if gap_below_wanted {
        1
    } else {
        0
    };
    (air, air_below)
}

fn number_of(ini: &str, key: &str, usual: f32) -> f32 {
    profile_value(ini, key).and_then(first_number).unwrap_or(usual)
}

/// The graph of layer heights set by hand: the height in the part from
/// left (the bed) to right (the top), the layer height upward. Points
/// are dragged; a double click beside them adds one; the rows under it
/// take numbers and remove points.
fn layer_curve(ui: &mut egui::Ui, s: &mut SliceSettings, tall: f32) {
    const THICK: [f32; 2] = [0.04, 0.32];
    let count = (s.curve_points as usize).min(6);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(320.0), 96.0), egui::Sense::click_and_drag());
    let inner = rect.shrink2(egui::vec2(10.0, 10.0));
    let to_screen = |p: (f32, f32)| egui::pos2(inner.left() + (p.0 / tall).clamp(0.0, 1.0) * inner.width(), inner.bottom() - ((p.1 - THICK[0]) / (THICK[1] - THICK[0])).clamp(0.0, 1.0) * inner.height());
    let from_screen = |at: egui::Pos2| -> (f32, f32) {
        let z = ((at.x - inner.left()) / inner.width()).clamp(0.0, 1.0) * tall;
        let h = THICK[0] + ((inner.bottom() - at.y) / inner.height()).clamp(0.0, 1.0) * (THICK[1] - THICK[0]);
        ((z * 10.0).round() / 10.0, (h * 100.0).round() / 100.0)
    };
    // (Which point is in the hand: kept from the press to the release.)
    let held_id = response.id.with("held");
    if response.drag_started() {
        let near = response.interact_pointer_pos().and_then(|at| (0..count).map(|n| (n, to_screen(s.curve_at[n]).distance(at))).filter(|(_, d)| *d < 14.0).min_by(|a, b| a.1.total_cmp(&b.1)));
        ui.data_mut(|d| d.insert_temp(held_id, near.map_or(usize::MAX, |(n, _)| n)));
    }
    if response.dragged() {
        let held = ui.data(|d| d.get_temp::<usize>(held_id)).unwrap_or(usize::MAX);
        if let (true, Some(at)) = (held < count, response.interact_pointer_pos()) {
            s.curve_at[held] = from_screen(at);
        }
    }
    if response.double_clicked() && count < 6 {
        if let Some(at) = response.interact_pointer_pos() {
            s.curve_at[count] = from_screen(at);
            s.curve_points = count as u8 + 1;
        }
    }
    let count = (s.curve_points as usize).min(6);
    // (The rows from the bed up, once no point is in the hand.)
    if !response.dragged() {
        s.curve_at[..count].sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 4.0, visuals.extreme_bg_color);
    // (The usual layer height, as a thin line to measure against.)
    let usual = to_screen((0.0, s.layer)).y;
    painter.line_segment([egui::pos2(inner.left(), usual), egui::pos2(inner.right(), usual)], egui::Stroke::new(1.0, visuals.weak_text_color()));
    let mut points: Vec<(f32, f32)> = s.curve_at[..count].to_vec();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) {
        let line: Vec<egui::Pos2> = std::iter::once((0.0, first.1)).chain(points.iter().copied()).chain(std::iter::once((tall, last.1))).map(to_screen).collect();
        painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, visuals.selection.bg_fill)));
    }
    // The layers this gives, each a tick at its height along the foot of
    // the graph: close together where they are thin.
    let mut layers = 0;
    if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) {
        let thick_at = |z: f32| -> f32 {
            let after = points.partition_point(|p| p.0 <= z);
            if after == 0 {
                first.1
            } else if after == points.len() {
                last.1
            } else {
                let (a, b) = (points[after - 1], points[after]);
                a.1 + (b.1 - a.1) * (z - a.0) / (b.0 - a.0).max(1e-6)
            }
        };
        let mut z = 0.0;
        while z < tall - 0.01 && layers < 20_000 {
            z += thick_at(z).clamp(THICK[0], THICK[1]);
            layers += 1;
            let x = to_screen((z.min(tall), 0.0)).x;
            painter.line_segment([egui::pos2(x, rect.bottom() - 7.0), egui::pos2(x, rect.bottom() - 1.0)], egui::Stroke::new(1.0, visuals.weak_text_color()));
        }
    }
    for p in &points {
        painter.circle_filled(to_screen(*p), 5.0, visuals.strong_text_color());
    }
    painter.text(inner.left_bottom(), egui::Align2::LEFT_BOTTOM, "bed", egui::FontId::proportional(10.0), visuals.weak_text_color());
    painter.text(inner.right_bottom(), egui::Align2::RIGHT_BOTTOM, "top", egui::FontId::proportional(10.0), visuals.weak_text_color());
    if layers > 0 {
        painter.text(inner.right_top(), egui::Align2::RIGHT_TOP, format!("about {layers} layers"), egui::FontId::proportional(10.0), visuals.weak_text_color());
    }
    painter.text(inner.left_top(), egui::Align2::LEFT_TOP, "thick layers", egui::FontId::proportional(10.0), visuals.weak_text_color());
    response.on_hover_text("Left is the bed, right the top of the part; higher is thicker layers. Drag a point, or double-click beside them for one more (six at most). The ticks along the foot are the layers this gives. The thin line is the usual layer height.");
    let mut gone = None;
    for n in 0..count {
        ui.horizontal(|ui| {
            ui.label("at");
            ui.add(egui::DragValue::new(&mut s.curve_at[n].0).speed(0.2).range(0.0..=tall).suffix(" mm"));
            ui.label("layers of");
            ui.add(egui::DragValue::new(&mut s.curve_at[n].1).speed(0.01).range(THICK[0]..=THICK[1]).suffix(" mm"));
            if count > 1 && ui.small_button("×").on_hover_text("Take this point away").clicked() {
                gone = Some(n);
            }
        });
    }
    if let Some(n) = gone {
        s.curve_at.copy_within(n + 1..count, n);
        s.curve_points = count as u8 - 1;
    }
    if count < 6 && ui.small_button("One more point").clicked() {
        s.curve_at[count] = (tall / 2.0, s.layer);
        s.curve_points = count as u8 + 1;
    }
}

/// The same from triangles; with `tune`, as a tuning print: hollow, and
/// one setting changing step by step.
fn slice_triangles(triangles: Vec<gc_slice::Triangle>, out: &Path, s: SliceSettings, bed: Bed, tail: &str, tune: Option<gc_slice::Tune>) -> Result<PathBuf, String> {
    // The dabs of a painted patch go along through every turn the part
    // makes, as specks on it.
    let painted = if tune.is_none() && s.own { patch().lock().map(|p| p.clone()).unwrap_or_default() } else { Patch::default() };
    let mut triangles = triangles;
    let whole = triangles.len();
    triangles.extend(painted.dabs.iter().map(|(at, _)| [*at; 3]));
    // Zones from files go along too: four marks a known way apart, from
    // which is read afterwards where the part went.
    let zones = if tune.is_none() && s.own { zones() } else { Vec::new() };
    const MARKS: [[f32; 3]; 4] = [[0.0; 3], [100.0, 0.0, 0.0], [0.0, 100.0, 0.0], [0.0, 0.0, 100.0]];
    if !zones.is_empty() {
        triangles.extend(MARKS.iter().map(|at| [*at; 3]));
    }
    let triangles = placed_whole(triangles, &s);
    let (mut triangles, turned) = if s.best_side { gc_slice::best_side_down(&triangles) } else { (triangles, false) };
    let mut dabs: Vec<[f32; 3]> = triangles.split_off(whole).iter().map(|t| t[0]).collect();
    let marks: Vec<[f32; 3]> = if zones.is_empty() { Vec::new() } else { dabs.split_off(dabs.len() - 4) };
    let dabs = dabs;
    let mut zone_spots: Vec<gc_slice::Spot> = Vec::new();
    for (path, infill, walls, away) in &zones {
        let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let body: Vec<gc_slice::Triangle> = gc_slice::read_stl(&bytes)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .into_iter()
            .map(|t| {
                t.map(|p| {
                    let mut q = marks[0];
                    for a in 0..3 {
                        for k in 0..3 {
                            q[k] += (marks[a + 1][k] - marks[0][k]) * p[a] / 100.0;
                        }
                    }
                    q
                })
            })
            .collect();
        zone_spots.push(gc_slice::Spot {
            infill: (*infill >= 0.0 && !*away).then_some(infill.clamp(0.0, 100.0) as f64),
            walls: (*walls > 0 && !*away).then_some(*walls as usize),
            away: *away,
            body,
            ..gc_slice::Spot::default()
        });
    }
    let triangles = cut_level(triangles, &s);
    let grown_by = if s.size.is_finite() && s.size > 0.0 { (s.size / 100.0).clamp(0.01, 100.0) } else { 1.0 };
    let stronger_at = |at: [f32; 3], r: f32, dx: f64, dy: f64| gc_slice::Spot {
        at: [at[0] as f64 + dx, at[1] as f64 + dy, at[2] as f64],
        radius: (r * grown_by) as f64,
        infill: Some(painted.infill.clamp(0.0, 100.0) as f64),
        pattern: match painted.pattern {
            0 => None,
            n => Some([gc_slice::Pattern::Lines, gc_slice::Pattern::Grid, gc_slice::Pattern::Triangles, gc_slice::Pattern::Gyroid, gc_slice::Pattern::Cubic, gc_slice::Pattern::Honeycomb, gc_slice::Pattern::Concentric, gc_slice::Pattern::Stars, gc_slice::Pattern::Aligned, gc_slice::Pattern::Spiral, gc_slice::Pattern::CrossHatch, gc_slice::Pattern::Lattice, gc_slice::Pattern::Maze, gc_slice::Pattern::StarSpiral, gc_slice::Pattern::Diamond, gc_slice::Pattern::Twisted, gc_slice::Pattern::Pyramids, gc_slice::Pattern::Cells, gc_slice::Pattern::Leaning, gc_slice::Pattern::LeaningSkin][(n as usize - 1).min(19)]),
        },
        walls: (painted.walls > 0).then_some(painted.walls as usize),
        ..gc_slice::Spot::default()
    };
    let spot_at = |n: usize, at: [f32; 3], r: f32, dx: f64, dy: f64| match painted.kinds.get(n).copied().unwrap_or(0) {
        0 => stronger_at(at, r, dx, dy),
        kind => gc_slice::Spot {
            at: [at[0] as f64 + dx, at[1] as f64 + dy, at[2] as f64],
            radius: (r * grown_by) as f64,
            seam: kind == 1,
            rough: kind == 4,
            pad: kind == 5,
            supports: match kind {
                2 => Some(false),
                3 => Some(true),
                _ => None,
            },
            ..gc_slice::Spot::default()
        },
    };
    let mut spots: Vec<gc_slice::Spot> = Vec::new();
    if s.band && s.band_to > s.band_from {
        spots.push(gc_slice::Spot {
            flat: Some([1e5, 1e5]),
            between: Some([s.band_from as f64, s.band_to as f64]),
            infill: Some(s.band_infill.clamp(0.0, 100.0) as f64),
            walls: (s.band_walls > 0).then_some(s.band_walls as usize),
            ..gc_slice::Spot::default()
        });
    }
    let others = if tune.is_none() && s.own { plate() } else { Vec::new() };
    if !zone_spots.is_empty() && (!others.is_empty() || s.copies > 1 || (s.cut_at.is_finite() && s.cut_at > 0.0)) {
        return Err("A zone from a file works with one whole part on the bed: take the other parts, the copies or the cut off, or the zone.".to_string());
    }
    spots.extend(zone_spots);
    // The other parts that are made their own way: a box round each, in
    // which the infill and the walls are as asked for that part.
    let ways = PLATE_WAYS.lock().map(|w| w.clone()).unwrap_or_default();
    let own_way = |boxes: &[[f64; 4]], from: &[usize], mine: usize| -> Vec<gc_slice::Spot> {
        // (The boxes are measured from the middle of all parts; the
        // triangles from their lowest corner.)
        let reach = [boxes.iter().map(|b| b[2]).fold(0.0, f64::max), boxes.iter().map(|b| b[3]).fold(0.0, f64::max)];
        boxes
            .iter()
            .zip(from)
            .filter_map(|(b, which)| {
                let way = ways.get(which.checked_sub(mine)?).copied()?;
                (way.0 >= 0.0 || way.1 > 0).then(|| gc_slice::Spot {
                    at: [(b[0] + b[2]) / 2.0 + reach[0], (b[1] + b[3]) / 2.0 + reach[1], 0.0],
                    flat: Some([(b[2] - b[0]) / 2.0 + 0.5, (b[3] - b[1]) / 2.0 + 0.5]),
                    infill: (way.0 >= 0.0).then_some(way.0.clamp(0.0, 100.0) as f64),
                    walls: (way.1 > 0).then_some(way.1 as usize),
                    ..gc_slice::Spot::default()
                })
            })
            .collect()
    };
    // (Laid out among other parts, the dabs go along as specks on each
    // copy of this one, and are picked out again where they ended up.)
    let speck = |t: &gc_slice::Triangle| t[0] == t[1] && t[1] == t[2];
    let with_specks: Vec<gc_slice::Triangle> = if dabs.is_empty() { Vec::new() } else { triangles.iter().copied().chain(dabs.iter().map(|at| [*at; 3])).collect() };
    let mut one_by_one: Vec<usize> = Vec::new();
    let (triangles, objects) = if s.one_by_one && tune.is_none() && s.own && (!others.is_empty() || s.copies > 1) {
        // One after the other: far enough apart for the print head to
        // pass what already stands, the lowest first, and nothing that
        // was printed earlier higher than the bar the head hangs from.
        let (round, under) = (s.head_round.clamp(5.0, 200.0), s.head_under.clamp(1.0, 500.0));
        let mut parts = vec![if dabs.is_empty() { triangles } else { with_specks }; s.copies.clamp(1, 100) as usize];
        for path in &others {
            let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            parts.push(gc_slice::read_stl(&bytes).map_err(|e| format!("{}: {e}", path.display()))?.into_iter().filter(|t| !speck(t)).collect());
        }
        let (all, boxes, high, from) = in_rows_apart(parts, bed, round + 3.0).map_err(|_| {
            format!("Printed one after the other, the parts must lie {round:.0} mm apart for the print head to pass, and so they do not fit on the bed. Print them together layer by layer, or take one off.")
        })?;
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by(|a, b| high[*a].total_cmp(&high[*b]));
        if let Some(too_high) = order.iter().rev().skip(1).map(|n| high[*n]).find(|h| *h > under) {
            return Err(format!(
                "A part of {too_high:.0} mm high would be in the way of the print head while the next one is printed: there is {under:.0} mm under the bar it hangs from. Only the last part printed may be higher. Print them together layer by layer."
            ));
        }
        one_by_one = order;
        spots.extend(own_way(&boxes, &from, s.copies.clamp(1, 100) as usize));
        let mut all = all;
        if !dabs.is_empty() {
            let specks: Vec<[f32; 3]> = all.iter().filter(|t| speck(t)).map(|t| t[0]).collect();
            all.retain(|t| !speck(t));
            spots.extend(specks.iter().enumerate().map(|(n, at)| spot_at(n % dabs.len(), *at, painted.dabs[n % dabs.len()].1, 0.0, 0.0)));
        }
        (all, boxes)
    } else if !others.is_empty() {
        // Other parts on the same bed: the copies of this one, then each
        // of those, laid out in rows.
        let mut parts = vec![if dabs.is_empty() { triangles } else { with_specks }; s.copies.clamp(1, 100) as usize];
        for path in &others {
            let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            parts.push(gc_slice::read_stl(&bytes).map_err(|e| format!("{}: {e}", path.display()))?.into_iter().filter(|t| !speck(t)).collect());
        }
        let (mut all, boxes, _, from) = in_rows_apart(parts, bed, 6.0)?;
        spots.extend(own_way(&boxes, &from, s.copies.clamp(1, 100) as usize));
        if !dabs.is_empty() {
            let specks: Vec<[f32; 3]> = all.iter().filter(|t| speck(t)).map(|t| t[0]).collect();
            all.retain(|t| !speck(t));
            spots.extend(specks.iter().enumerate().map(|(n, at)| spot_at(n % dabs.len(), *at, painted.dabs[n % dabs.len()].1, 0.0, 0.0)));
        }
        (all, boxes)
    } else if s.copies > 1 {
        let (all, boxes) = side_by_side(&triangles, s.copies.min(100) as usize, bed)?;
        // (The patch on every copy.)
        for b in &boxes {
            spots.extend(dabs.iter().zip(&painted.dabs).enumerate().map(|(n, (at, (_, r)))| spot_at(n, *at, *r, b[0] - boxes[0][0], b[1] - boxes[0][1])));
        }
        (all, boxes)
    } else {
        spots.extend(dabs.iter().zip(&painted.dabs).enumerate().map(|(n, (at, (_, r)))| spot_at(n, *at, *r, 0.0, 0.0)));
        (triangles, Vec::new())
    };
    // A part bigger than the bed is not sliced: it would be printed off
    // the edge.
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in triangles.iter().flatten() {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let (wide, deep, tall) = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
    let (room_x, room_y) = (bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]);
    if bed.height > 0.0 && tall > bed.height {
        return Err(format!("The part is {tall:.0} mm tall and the printer goes {:.0} mm high: it does not fit. Lay it down or cut it in pieces.", bed.height));
    }
    if !triangles.is_empty() && (wide > room_x || deep > room_y) {
        return Err(format!(
            "The part is {wide:.0} x {deep:.0} mm and the bed is {room_x:.0} x {room_y:.0} mm: it does not fit. Make it smaller, turn it, or cut it in pieces."
        ));
    }
    let ini = profile().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let number = |key: &str, or: f64| profile_value(&ini, key).and_then(first_number).map_or(or, |v| v as f64);
    // (A length given in mm, or as so much of the nozzle's width; 0 when
    // the profile does not say.)
    let of_nozzle = |key: &str| -> f64 {
        let hole = number("nozzle_diameter", 0.4).clamp(0.1, 2.0);
        match profile_value(&ini, key) {
            Some(text) if text.trim().ends_with('%') => first_number(text).map_or(0.0, |v| v as f64 / 100.0 * hole),
            Some(text) => first_number(text).map_or(0.0, |v| v as f64),
            None => 0.0,
        }
        .clamp(0.0, 5.0)
    };
    let base = gc_slice::Settings::default();
    let centre = profile_centre(&ini).unwrap_or([(bed.min[0] + bed.max[0]) / 2.0, (bed.min[1] + bed.max[1]) / 2.0]);
    let settings = gc_slice::Settings {
        layer: s.layer as f64,
        first_layer: s.layer as f64,
        // (In mm, or as so much of the layer's height.)
        first_width: match profile_value(&ini, "first_layer_extrusion_width").or_else(|| profile_value(&ini, "initial_layer_line_width")) {
            Some(text) if text.trim().ends_with('%') => first_number(text).map_or(0.0, |v| v as f64 / 100.0 * s.layer as f64),
            Some(text) => first_number(text).map_or(0.0, |v| v as f64),
            None => 0.0,
        }
        .clamp(0.0, 1.2),
        supports: s.supports,
        tree_supports: s.trees,
        iron: s.iron,
        adaptive: s.fine,
        solid_below: number("solid_infill_below_area", base.solid_below).clamp(0.0, 1000.0),
        layer_seconds: number("slowdown_below_layer_time", base.layer_seconds).clamp(0.0, 60.0),
        pattern: [gc_slice::Pattern::Lines, gc_slice::Pattern::Grid, gc_slice::Pattern::Triangles, gc_slice::Pattern::Gyroid, gc_slice::Pattern::Cubic, gc_slice::Pattern::Honeycomb, gc_slice::Pattern::Concentric, gc_slice::Pattern::Stars, gc_slice::Pattern::Aligned, gc_slice::Pattern::Spiral, gc_slice::Pattern::CrossHatch, gc_slice::Pattern::Lattice, gc_slice::Pattern::Maze, gc_slice::Pattern::StarSpiral, gc_slice::Pattern::Diamond, gc_slice::Pattern::Twisted, gc_slice::Pattern::Pyramids, gc_slice::Pattern::Cells, gc_slice::Pattern::Leaning, gc_slice::Pattern::LeaningSkin]
            [(s.pattern as usize).min(19)],
        vase: s.vase,
        avoid_crossing: s.inside_travel,
        support_bed_only: s.support_from_bed,
        lift: number("retract_lift", 0.0).clamp(0.0, 5.0),
        lift_above: if s.lift_above > 0.0 { s.lift_above as f64 } else { number("retract_lift_above", 0.0).max(0.0) },
        lift_below: if s.lift_below > 0.0 { s.lift_below as f64 } else { number("retract_lift_below", 0.0).max(0.0) },
        lift_slope: if number("travel_ramping_lift", 0.0) > 0.0 { number("travel_slope", 15.0).clamp(1.0, 89.0) } else { 0.0 },
        set_accel: number("default_acceleration", 0.0) > 0.0,
        bridge_accel: number("bridge_acceleration", 0.0).clamp(0.0, 50000.0),
        infill_thins: s.under_roofs && !s.vault,
        infill_adaptive: s.adaptive && !s.vault,
        infill_vault: s.vault,
        scarf: s.scarf,
        hole_grow: s.hole_grow.clamp(0.0, 1.0) as f64,
        // (A first guess of 0.1 mm all round, until the fit print has
        // given this printer's own value: that one then widens every hole.)
        small_hole_grow: if s.exact_holes || s.polyholes || s.hole_grow > 0.0 { 0.0 } else { 0.1 },
        roof_hole_skin: !s.open_roof_holes,
        outer_first: profile_value(&ini, "external_perimeters_first") == Some("1"),
        fuzzy: if s.fuzzy { number("fuzzy_skin_thickness", 0.3).clamp(0.05, 1.0) } else { 0.0 },
        fuzzy_step: number("fuzzy_skin_point_dist", 0.8).clamp(0.2, 5.0),
        fuzzy_noise: [gc_slice::noise::Noise::Random, gc_slice::noise::Noise::Waves, gc_slice::noise::Noise::Bumps, gc_slice::noise::Noise::Ridges, gc_slice::noise::Noise::Cells][s.fuzzy_kind.min(4) as usize],
        fuzzy_scale: number("fuzzy_skin_scale", 1.0).clamp(0.1, 500.0),
        fuzzy_octaves: number("fuzzy_skin_octaves", 4.0).clamp(1.0, 8.0) as u8,
        fuzzy_keep: number("fuzzy_skin_persistence", 0.5).clamp(0.01, 1.0),
        fuzzy_walls: profile_value(&ini, "fuzzy_skin") == Some("allwalls"),
        fuzzy_first: number("fuzzy_skin_first_layer", 0.0) > 0.5,
        wipe: profile_value(&ini, "wipe") == Some("1") && profile_value(&ini, "use_firmware_retraction") != Some("1"),
        firmware_retract: profile_value(&ini, "use_firmware_retraction") == Some("1"),
        overhang_reverse: number("overhang_reverse", 0.0) > 0.5,
        fan_iron: match profile_value(&ini, "ironing_fan_speed").and_then(first_number) {
            Some(percent) if percent >= 0.0 => (percent as f64 / 100.0).min(1.0),
            _ => -1.0,
        },
        change_gcode: profile_value(&ini, "color_change_gcode").or_else(|| profile_value(&ini, "change_filament_gcode")).unwrap_or("").replace("\\n", "\n"),
        pause_gcode: profile_value(&ini, "pause_print_gcode").or_else(|| profile_value(&ini, "machine_pause_gcode")).unwrap_or("").replace("\\n", "\n"),
        first_nozzle: {
            // (As much hotter or colder for the first layer as the profile
            // has it.)
            let (first, other) = (number("first_layer_temperature", 0.0), number("temperature", 0.0));
            if first > 0.0 && other > 0.0 && first != other { (s.nozzle as f64 + first - other).clamp(150.0, 320.0) } else { 0.0 }
        },
        fan: if profile_value(&ini, "cooling") == Some("0") && profile_value(&ini, "fan_always_on") == Some("0") {
            0.0
        } else {
            (number("max_fan_speed", 100.0) / 100.0).clamp(0.0, 1.0)
        },
        fan_from: number("disable_fan_first_layers", 1.0).clamp(0.0, 100.0) as usize,
        fan_least: (number("min_fan_speed", 0.0) / 100.0).clamp(0.0, 1.0),
        fan_hang: (number("bridge_fan_speed", 100.0) / 100.0).clamp(0.0, 1.0),
        fan_seconds: number("fan_below_layer_time", 0.0).clamp(0.0, 600.0),
        bridge_flow: number("bridge_flow_ratio", 1.0).clamp(0.5, 1.5),
        slowest: number("min_print_speed", base.slowest).clamp(1.0, 100.0),
        accel: match number("default_acceleration", 0.0) {
            a if a > 0.0 => a,
            _ => number("machine_max_acceleration_extruding", 0.0),
        }
        .clamp(0.0, 50000.0),
        nozzle_hole: number("nozzle_diameter", base.nozzle_hole).clamp(0.1, 1.5),
        bridge_speed: number("bridge_speed", base.bridge_speed).clamp(5.0, 200.0),
        brim: if s.brim >= 0.0 { (s.brim as f64).min(30.0) } else if profile_value(&ini, "brim_type").map(str::trim) == Some("no_brim") { 0.0 } else { number("brim_width", 0.0).clamp(0.0, 30.0) },
        infill: s.infill as f64,
        nozzle: s.nozzle as f64,
        bed: s.bed as f64,
        width: number("extrusion_width", base.width).clamp(0.2, 1.2),
        outer_width: number("external_perimeter_extrusion_width", 0.0).clamp(0.0, 1.2),
        top_width: number("top_infill_extrusion_width", 0.0).clamp(0.0, 1.2),
        infill_width: number("infill_extrusion_width", 0.0).clamp(0.0, 1.2),
        support_width: if s.support_width > 0.0 { s.support_width as f64 } else { number("support_material_extrusion_width", 0.0) }.clamp(0.0, 1.2),
        even_walls: s.even_walls || profile_value(&ini, "wall_generator") == Some("arachne") || profile_value(&ini, "perimeter_generator") == Some("arachne"),
        wall_thinnest: of_nozzle("min_bead_width"),
        wall_least_part: of_nozzle("min_feature_size"),
        wall_change_length: of_nozzle("wall_transition_length"),
        wall_change_slack: of_nozzle("wall_transition_filter_deviation"),
        wall_change_angle: number("wall_transition_angle", 0.0).clamp(0.0, 59.0),
        wall_spread: number("wall_distribution_count", 0.0).clamp(0.0, 20.0) as usize,
        overhang_walls: s.overhang_walls || number("extra_perimeters_on_overhangs", 0.0) > 0.5,
        walls_reversed: s.walls_reversed || profile_value(&ini, "wall_direction").is_some_and(|v| matches!(v.trim(), "cw" | "clockwise")),
        tree_angle: if s.tree_angle > 0.0 { s.tree_angle as f64 } else { number("support_tree_angle", number("tree_support_branch_angle", 0.0)) }.clamp(0.0, 60.0),
        tree_apart: if s.tree_apart > 0.0 { s.tree_apart as f64 } else { number("support_tree_branch_distance", number("tree_support_branch_distance", 0.0)) }.clamp(0.0, 20.0),
        tree_tip: number("support_tree_tip_diameter", number("tree_support_tip_diameter", 0.0)).clamp(0.0, 10.0),
        tree_thick: number("support_tree_branch_diameter", number("tree_support_branch_diameter", 0.0)).clamp(0.0, 30.0),
        // (In the profile, 0 under a support means "the same as above
        // it"; only a profile that asks for no gap above either, for
        // supports that wash away, gets none.)
        support_air_below: support_gaps(
            (s.layer as f64).max(0.05),
            number("nozzle_diameter", 0.4),
            number("thick_bridges", 1.0) != 0.0,
            number("support_material_contact_distance", 0.2),
            number("support_material_bottom_contact_distance", 0.0),
            s.support_loose,
            s.support_air_below,
        )
        .1,
        support_roof_rings: s.support_rings || profile_value(&ini, "support_material_interface_pattern").is_some_and(|v| v.trim() == "concentric"),
        infill_overlap: match number("infill_overlap", 25.0) {
            // (In percent of a line, or in mm.)
            v if v > 1.0 => v / 100.0,
            v => v / number("extrusion_width", base.width).max(0.2),
        }
        .clamp(0.0, 0.5),
        infill_first: s.infill_first || number("infill_first", 0.0) > 0.5,
        travel_accel: if s.travel_accel > 0.0 { s.travel_accel as f64 } else { number("travel_acceleration", 0.0) }.clamp(0.0, 50000.0),
        corner_outer: if s.corner_outer > 0.0 && s.corner_rest > 0.0 { s.corner_outer as f64 } else { number("outer_wall_jerk", 0.0) }.clamp(0.0, 50.0),
        corner: if s.corner_outer > 0.0 && s.corner_rest > 0.0 { s.corner_rest as f64 } else { number("default_jerk", 0.0) }.clamp(0.0, 50.0),
        top_flow: if s.top_flow > 0.0 { s.top_flow as f64 / 100.0 } else { number("top_solid_infill_flow_ratio", 0.0) }.clamp(0.0, 1.5),
        first_infill_speed: number("first_layer_infill_speed", 0.0).clamp(0.0, 300.0),
        filament: number("filament_diameter", base.filament).clamp(1.0, 3.5),
        walls: if s.walls >= 1 { (s.walls as usize).min(10) } else { number("perimeters", 3.0).clamp(1.0, 10.0) as usize },
        top: if s.top_layers >= 0 { (s.top_layers as usize).min(30) } else { number("top_solid_layers", 5.0).clamp(0.0, 30.0) as usize },
        bottom: if s.bottom_layers >= 0 { (s.bottom_layers as usize).min(30) } else { number("bottom_solid_layers", 4.0).clamp(0.0, 30.0) as usize },
        skirt_distance: number("skirt_distance", base.skirt_distance).clamp(0.0, 50.0),
        skirt_layers: number("skirt_height", 1.0).clamp(1.0, 20.0) as usize,
        seam_nearest: if s.seam == 0 { profile_value(&ini, "seam_position") == Some("nearest") } else { s.seam == 5 },
        seam_random: if s.seam == 0 { profile_value(&ini, "seam_position") == Some("random") } else { s.seam == 6 },
        seam_side: match s.seam {
            2 => Some([0.0, -1.0]),
            3 => Some([-1.0, 0.0]),
            4 => Some([1.0, 0.0]),
            _ => None,
        },
        one_top_wall: s.one_top_wall,
        small_flow: s.small_flow,
        contour_tops: s.contour_tops,
        infill_combine: s.infill_combine,
        curl_slow: s.curl_slow,
        layer_curve: if s.curve {
            let mut points: Vec<(f64, f64)> = s.curve_at[..(s.curve_points as usize).min(6)].iter().filter(|p| p.1 > 0.0).map(|p| (p.0 as f64, p.1 as f64)).collect();
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            points
        } else {
            Vec::new()
        },
        layer_between: (s.band && s.band_to > s.band_from && s.band_layer > 0.0).then(|| ([s.band_from as f64, s.band_to as f64], s.band_layer as f64)),
        seam_tuck: s.seam_tuck,
        slow_layers: if s.slow_layers > 0 { s.slow_layers as usize } else { number("slow_down_layers", 0.0).clamp(0.0, 50.0) as usize },
        pauses: if s.pause_at > 0.0 { vec![(s.pause_at as f64, s.pause_change)] } else { Vec::new() },
        precise_wall: s.precise_wall,
        pin_holes: if s.cut_pins && s.cut_at > 0.0 { if s.cut_upper { 2 } else { 1 } } else { 0 },
        xy_grow: number("xy_size_compensation", 0.0).clamp(-1.0, 1.0),
        fill_angle: number("fill_angle", 45.0),
        fill_angles: match s.fill_ways {
            1 => vec![0.0, 60.0, 120.0],
            2 => vec![0.0, 45.0, 90.0, 135.0],
            _ => Vec::new(),
        },
        draft_shield: matches!(profile_value(&ini, "draft_shield"), Some("enabled") | Some("limited")),
        top_thick: number("top_solid_min_thickness", 0.0).clamp(0.0, 10.0),
        bottom_thick: number("bottom_solid_min_thickness", 0.0).clamp(0.0, 10.0),
        accels: ["external_perimeter_acceleration", "perimeter_acceleration", "infill_acceleration", "solid_infill_acceleration", "top_solid_infill_acceleration", "first_layer_acceleration"]
            .map(|key| number(key, 0.0).clamp(0.0, 50000.0)),
        ears: if s.ears { 12.0 } else { 0.0 },
        plate: Some([[bed.min[0] as f64, bed.min[1] as f64], [bed.max[0] as f64, bed.max[1] as f64]]),
        sandwich: s.sandwich,
        polyholes: s.polyholes,
        most_flow: match (number("filament_max_volumetric_speed", 0.0), number("max_volumetric_speed", 0.0)) {
            (a, b) if a > 0.0 && b > 0.0 => a.min(b),
            (a, b) => a.max(b),
        },
        skirt_min: number("min_skirt_length", 0.0).clamp(0.0, 50.0),
        bridge_span: if s.bridge_free > 0.0 {
            s.bridge_free.clamp(1.0, 1000.0) as f64
        } else if profile_value(&ini, "dont_support_bridges") == Some("1") {
            1000.0
        } else {
            base.bridge_span
        },
        support_angle: match (s.support_flatter as f64, number("support_material_threshold", 0.0)) {
            (asked, _) if asked >= 5.0 => asked.min(85.0),
            (_, angle) if angle >= 5.0 => angle.min(85.0),
            _ => base.support_angle,
        },
        support_spacing: number("support_material_spacing", base.support_spacing).clamp(0.2, 10.0),
        // The underside over a support is laid as a bridge: a round
        // strand as thick as the nozzle hole, which hangs lower than the
        // layer it belongs to. The gap is measured from under that
        // strand, or it would lie right on the support and weld to it.
        support_air: support_gaps(
            (s.layer as f64).max(0.05),
            number("nozzle_diameter", 0.4),
            number("thick_bridges", 1.0) != 0.0,
            number("support_material_contact_distance", 0.2),
            number("support_material_bottom_contact_distance", 0.0),
            s.support_loose,
            s.support_air_below,
        )
        .0,
        support_roof_spacing: number("support_material_interface_spacing", base.support_roof_spacing).clamp(0.0, 5.0),
        support_roof_layers: number("support_material_interface_layers", base.support_roof_layers as f64).clamp(0.0, 10.0) as usize,
        raft_layers: if s.raft { number("raft_layers", 0.0).clamp(0.0, 20.0).max(3.0) as usize } else { 0 },
        skirt: number("skirts", 1.0) >= 1.0,
        wall_speed: number("perimeter_speed", base.wall_speed).clamp(5.0, 500.0),
        outer_wall_speed: number("external_perimeter_speed", base.outer_wall_speed).clamp(5.0, 500.0),
        infill_speed: number("infill_speed", base.infill_speed).clamp(5.0, 500.0),
        first_speed: number("first_layer_speed", base.first_speed).clamp(5.0, 200.0),
        top_speed: number("top_solid_infill_speed", base.top_speed).clamp(5.0, 500.0),
        solid_speed: number("solid_infill_speed", 0.0).clamp(0.0, 500.0),
        support_speed: number("support_material_speed", 0.0).clamp(0.0, 500.0),
        support_face_speed: number("support_material_interface_speed", 0.0).clamp(0.0, 500.0),
        fan_face: match profile_value(&ini, "support_material_interface_fan_speed").and_then(first_number) {
            Some(percent) if percent >= 0.0 => (percent as f64 / 100.0).min(1.0),
            _ => -1.0,
        },
        bridge_density: if number("bridge_density", 0.0) > 0.0 { (number("bridge_density", 100.0) / 100.0).clamp(0.4, 1.2) } else { 1.0 },
        alternate_wall: s.alternate_wall || number("alternate_extra_wall", 0.0) > 0.5,
        seam_stagger: s.seam_stagger || number("staggered_inner_seams", 0.0) > 0.5,
        exact_height: s.exact_height || number("precise_z_height", 0.0) > 0.5,
        arcs: s.arcs || profile_value(&ini, "arc_fitting") == Some("emit_center") || number("enable_arc_fitting", 0.0) > 0.5,
        hole_skin: !s.hole_bridges && (s.hole_skin || profile_value(&ini, "counterbore_hole_bridging").is_some_and(|v| v.trim() == "sacrificiallayer")),
        hole_bridges: s.hole_bridges || (!s.hole_skin && profile_value(&ini, "counterbore_hole_bridging").is_some_and(|v| v.trim() == "partiallybridge")),
        slope_rings: !s.lean_slopes && !profile_value(&ini, "ensure_vertical_shell_thickness").is_some_and(|v| matches!(v.trim(), "0" | "disabled" | "none" | "critical_only")),
        scarf_not_sharper: if number("seam_slope_conditional", 1.0) > 0.5 { number("scarf_angle_threshold", 155.0).clamp(0.0, 179.0) } else { 0.0 },
        infill_no_retract: number("only_retract_when_crossing_perimeters", number("reduce_infill_retraction", 0.0)) > 0.5,
        // (How far along the wall loose ends of infill are joined: in mm,
        // or as so much of the line's width.)
        infill_link: match profile_value(&ini, "infill_anchor_max") {
            Some(text) if text.trim().ends_with('%') => first_number(text).map_or(base.infill_link, |v| v as f64 / 100.0 * base.width),
            Some(text) => first_number(text).map_or(base.infill_link, |v| v as f64),
            None => base.infill_link,
        }
        .clamp(0.0, 100.0),
        thin_speed: number("gap_fill_speed", 0.0).clamp(0.0, 500.0),
        small_speed: number("small_perimeter_speed", 0.0).clamp(0.0, 500.0),
        first_shrink: number("elefant_foot_compensation", 0.0).clamp(0.0, 0.5),
        travel_speed: number("travel_speed", base.travel_speed).clamp(10.0, 1000.0),
        retract: number("retract_length", base.retract).clamp(0.0, 10.0),
        retract_speed: number("retract_speed", base.retract_speed).clamp(5.0, 200.0),
        retract_least: number("retract_before_travel", 2.0).clamp(0.0, 50.0),
        seam_gap: number("seam_gap", 0.0).clamp(0.0, 1.0),
        top_rings: profile_value(&ini, "top_fill_pattern") == Some("concentric"),
        bottom_rings: s.bottom_rings || profile_value(&ini, "bottom_fill_pattern") == Some("concentric"),
        fuzzy_holes: matches!(profile_value(&ini, "fuzzy_skin"), Some("all") | Some("allwalls")),
        raft_gap: number("raft_contact_distance", 0.1).clamp(0.0, 0.5),
        brim_gap: number("brim_separation", 0.0).clamp(0.0, 2.0),
        brim_where: match profile_value(&ini, "brim_type").map(str::trim) {
            Some("inner_only") => 1,
            Some("outer_and_inner") => 2,
            _ => 0,
        },
        raft_wider: number("raft_expansion", -1.0).min(20.0),
        retract_layer_change: number("retract_layer_change", number("retract_when_changing_layer", 0.0)) > 0.5,
        iron_spacing: number("ironing_spacing", base.iron_spacing).clamp(0.05, 0.5),
        iron_flow: (number("ironing_flowrate", base.iron_flow * 100.0) / 100.0).clamp(0.02, 0.6),
        iron_speed: number("ironing_speed", 0.0).clamp(0.0, 200.0),
        retract_back_speed: number("deretract_speed", 0.0).clamp(0.0, 200.0),
        retract_extra: number("retract_restart_extra", 0.0).clamp(-1.0, 2.0),
        flow: number("extrusion_multiplier", 1.0).clamp(0.5, 1.5),
        centre: [centre[0] as f64, centre[1] as f64],
        picture: true,
        progress: true,
        pressure_advance: tuned("pressure_advance").clamp(0.0, 2.0),
        // (Written by hand in tuned.ini, as "2:0.045, 8:0.036, 14:0.030":
        // at so much plastic a second, this value.)
        pressure_by_flow: {
            let mut table: Vec<[f64; 2]> = std::fs::read_to_string(tuned_path())
                .ok()
                .and_then(|ini| profile_value(&ini, "pressure_advance_by_flow").map(str::to_string))
                .unwrap_or_default()
                .split(',')
                .filter_map(|pair| pair.trim().trim_matches('"').split_once(':').and_then(|(flow, value)| Some([flow.trim().parse::<f64>().ok()?, value.trim().parse::<f64>().ok()?])))
                .filter(|p| p[0] > 0.0 && (0.0..=2.0).contains(&p[1]))
                .collect();
            table.sort_by(|a, b| a[0].total_cmp(&b[0]));
            table
        },
        // (And "1000:0.045, 4000:0.038": at so fast a speeding up, this value.)
        pressure_by_accel: {
            let mut table: Vec<[f64; 2]> = std::fs::read_to_string(tuned_path())
                .ok()
                .and_then(|ini| profile_value(&ini, "pressure_advance_by_acceleration").map(str::to_string))
                .unwrap_or_default()
                .split(',')
                .filter_map(|pair| pair.trim().trim_matches('"').split_once(':').and_then(|(accel, value)| Some([accel.trim().parse::<f64>().ok()?, value.trim().parse::<f64>().ok()?])))
                .filter(|p| p[0] > 0.0 && (0.0..=2.0).contains(&p[1]))
                .collect();
            table.sort_by(|a, b| a[0].total_cmp(&b[0]));
            table
        },
        objects,
        one_by_one,
        spots,
        tune,
        ..base
    };
    // (A vase is one wall on a closed bottom.)
    let settings = if s.vase { gc_slice::Settings { infill: 0.0, top: 0, walls: 1, supports: false, scarf: false, iron: false, ..settings } } else { settings };
    // (A tuning print is a hollow tower: two walls and a floor.)
    let settings = match tune.map(|t| t.what) {
        // (Tiles are printed like any part; only nothing that hides the top.)
        Some(gc_slice::Tuned::Flow) => gc_slice::Settings { supports: false, raft_layers: 0, scarf: false, fuzzy: 0.0, iron: false, ..settings },
        Some(what) => gc_slice::Settings {
            infill: 0.0,
            top: 0,
            walls: 2,
            supports: false,
            raft_layers: 0,
            scarf: false,
            fuzzy: 0.0,
            // (Looking for the most the hot end melts: no limit, and no
            // slowing down to cool.)
            most_flow: if what == gc_slice::Tuned::MaxFlow { 0.0 } else { settings.most_flow },
            // (Nor where the speed is what is being tried.)
            layer_seconds: if s.tune_fast || matches!(what, gc_slice::Tuned::MaxFlow | gc_slice::Tuned::Cornering | gc_slice::Tuned::Shaper | gc_slice::Tuned::Speed) { 0.0 } else { settings.layer_seconds },
            ..settings
        },
        None => settings,
    };
    // (Faster or slower all round, as asked; not a tuning print.)
    let pace = if (tune.is_none() || s.tune_fast) && s.speed.is_finite() { (s.speed as f64 / 100.0).clamp(0.1, 3.0) } else { 1.0 };
    let settings = gc_slice::Settings {
        // (Six tenths of what the printer's acceleration would do to the
        // flow of a wall anyway: below that it does something.)
        flow_slope: if s.gentle_flow && tune.is_none() {
            0.6 * settings.width * settings.layer * if settings.accels[1] > 0.0 { settings.accels[1] } else if settings.accel > 0.0 { settings.accel } else { 1000.0 }
        } else {
            0.0
        },
        wall_speed: (settings.wall_speed * pace).clamp(5.0, 500.0),
        outer_wall_speed: (settings.outer_wall_speed * pace).clamp(5.0, 500.0),
        infill_speed: (settings.infill_speed * pace).clamp(5.0, 500.0),
        top_speed: (settings.top_speed * pace).clamp(5.0, 500.0),
        solid_speed: settings.solid_speed * pace,
        support_speed: settings.support_speed * pace,
        support_face_speed: settings.support_face_speed * pace,
        thin_speed: settings.thin_speed * pace,
        small_speed: settings.small_speed * pace,
        ..settings
    };
    // The start and end G-code of the profile, filled in for this print.
    // One that cannot be read is said so, and a plain one is used.
    let (top, count) = gc_slice::top_of(&triangles, &settings);
    // (Where the print lies on the bed, for a start code that measures
    // the bed only there.)
    let around = {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in triangles.iter().flatten() {
            for a in 0..2 {
                (lo[a], hi[a]) = (lo[a].min(p[a] as f64), hi[a].max(p[a] as f64));
            }
        }
        let (half, mid) = ([(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0], settings.centre);
        [mid[0] - half[0], mid[1] - half[1], mid[0] + half[0], mid[1] + half[1]]
    };
    let (start, end, note) = own_start_and_end(&ini, &settings, bed, top, count, around);
    // (G-code of your own at every layer, when it asks nothing but the
    // number and the height of the layer.)
    let own = |key: &str| {
        let text = profile_value(&ini, key).unwrap_or("").replace("\\n", "\n");
        let plain = ["[layer_num]", "{layer_num}", "[layer_z]", "{layer_z}"].iter().fold(text.clone(), |t, name| t.replace(name, ""));
        if plain.contains(['{', '[']) || plain.lines().all(|l| l.trim().is_empty() || l.trim_start().starts_with(';')) { String::new() } else { text }
    };
    // (A photo at every layer: the macro of Klipper's timelapse.)
    let at_layer = if s.timelapse && tune.is_none() { format!("{}\nTIMELAPSE_TAKE_FRAME", own("layer_gcode")).trim().to_string() } else { own("layer_gcode") };
    let settings = gc_slice::Settings { start, end, before_layer: own("before_layer_gcode"), at_layer, ..settings };
    let sliced = gc_slice::slice(&triangles, &settings)?;
    let mut gcode = sliced.gcode;
    if let Some(note) = note {
        gcode.insert_str(0, &format!("; {note}\n"));
    }
    if turned {
        gcode.insert_str(0, "; the part was turned onto the side that prints best\n");
    }
    if !painted.dabs.is_empty() {
        gcode.push_str(&painted.written());
    }
    gcode.push_str(tail);
    crate::document::write_atomically(out, gcode.as_bytes()).map_err(|e| format!("Could not save {}: {e}", out.display()))?;
    Ok(out.to_path_buf())
}

/// Slice an STL file with gcode-cad's own slicer and the printer profile
/// on this computer; says in a line what came of it.
pub fn slice_file(stl: &Path, out: &Path, words: &[String]) -> Result<String, String> {
    let bytes = std::fs::read(stl).map_err(|e| format!("Could not read {}: {e}", stl.display()))?;
    let ini = profile().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut s = SliceSettings { own: true, supports: false, ..settings_from_profile(&ini) };
    for word in words {
        match word.as_str() {
            "supports" => s.supports = true,
            "smooth" => s.iron = true,
            "fine" => s.fine = true,
            "raft" => s.raft = true,
            "best-side" => s.best_side = true,
            "trees" => (s.supports, s.trees) = (true, true),
            "lines" => s.pattern = 0,
            "squares" => s.pattern = 1,
            "triangles" => s.pattern = 2,
            "gyroid" => s.pattern = 3,
            "cubes" => s.pattern = 4,
            "honeycomb" => s.pattern = 5,
            "rings" => s.pattern = 6,
            "stars" => s.pattern = 7,
            "aligned" => s.pattern = 8,
            "spiral" => s.pattern = 9,
            "cross-hatch" => s.pattern = 10,
            "lattice" => s.pattern = 11,
            "maze" => s.pattern = 12,
            "star-spiral" => s.pattern = 13,
            "diamond" => s.pattern = 14,
            "twisted" => s.pattern = 15,
            "pyramids" => s.pattern = 16,
            "cells" => s.pattern = 17,
            "leaning" => s.pattern = 18,
            "leaning-skin" => s.pattern = 19,
            "vase" => s.vase = true,
            "ears" => s.ears = true,
            "polyholes" => s.polyholes = true,
            "exact-holes" => s.exact_holes = true,
            "open-roof-holes" => s.open_roof_holes = true,
            "exact-height" => s.exact_height = true,
            "arcs" => s.arcs = true,
            "hole-skin" => s.hole_skin = true,
            "hole-bridges" => s.hole_bridges = true,
            "lean-slopes" => s.lean_slopes = true,
            "one-top-wall" => s.one_top_wall = true,
            "tidy-corners" => s.small_flow = true,
            "exact-outside" => s.precise_wall = true,
            "gentle-flow" => s.gentle_flow = true,
            "follow-shape" => s.contour_tops = true,
            "thick-infill" => s.infill_combine = true,
            "loose-supports" => s.support_loose = true,
            "air-under-supports" => s.support_air_below = true,
            "support-rings" => s.support_rings = true,
            "mind-curl" => s.curl_slow = true,
            "overhang-walls" => s.overhang_walls = true,
            "infill-first" => s.infill_first = true,
            "even-walls" => s.even_walls = true,
            "tuck-seam" => s.seam_tuck = true,
            _ if word.starts_with("curve@") => {
                // curve@HEIGHT:LAYER,HEIGHT:LAYER..., like curve@0:0.2,10:0.1,20:0.28
                let bad = || format!("{word}: wanted like curve@0:0.2,10:0.1,20:0.28 (at most six points of height:layer)");
                let points: Vec<(f32, f32)> = word[6..].split(',').map(|p| p.split_once(':').and_then(|(at, h)| Some((at.parse().ok()?, h.parse().ok()?)))).collect::<Option<_>>().ok_or_else(bad)?;
                if points.is_empty() || points.len() > 6 {
                    return Err(bad());
                }
                (s.curve, s.curve_points) = (true, points.len() as u8);
                s.curve_at[..points.len()].copy_from_slice(&points);
            }
            _ if word.starts_with("band@") => {
                // band@FROM-TO:INFILL[:WALLS[:LAYER]], like band@4-8:80:4:0.1
                let bad = || format!("{word}: wanted like band@4-8:80 (from 4 to 8 mm, 80 % infill)");
                let mut parts = word[5..].split(':');
                let (from, to) = parts.next().and_then(|r| r.split_once('-')).ok_or_else(bad)?;
                (s.band, s.band_from, s.band_to) = (true, from.parse().map_err(|_| bad())?, to.parse().map_err(|_| bad())?);
                s.band_infill = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
                s.band_walls = parts.next().map_or(Ok(0), |w| w.parse()).map_err(|_| bad())?;
                s.band_layer = parts.next().map_or(Ok(0.0), |w| w.parse()).map_err(|_| bad())?;
            }
            _ if word.starts_with("change@") || word.starts_with("pause@") => {
                let (kind, at) = word.split_once('@').unwrap();
                s.pause_at = at.parse().map_err(|_| format!("{word}: a height in mm is wanted, like change@12.4"))?;
                s.pause_change = kind == "change";
            }
            "seam-back" => s.seam = 1,
            "seam-front" => s.seam = 2,
            "seam-left" => s.seam = 3,
            "seam-right" => s.seam = 4,
            "seam-nearest" => s.seam = 5,
            "seam-scattered" => s.seam = 6,
            "sandwich" => s.sandwich = true,
            "inside-travel" => s.inside_travel = true,
            "light-inside" => s.under_roofs = true,
            "roof-only" => s.vault = true,
            "adaptive" => s.adaptive = true,
            "slanted-seam" => s.scarf = true,
            "rough" => s.fuzzy = true,
            "rough-waves" => (s.fuzzy, s.fuzzy_kind) = (true, 1),
            "rough-bumps" => (s.fuzzy, s.fuzzy_kind) = (true, 2),
            "rough-ridges" => (s.fuzzy, s.fuzzy_kind) = (true, 3),
            "rough-patches" => (s.fuzzy, s.fuzzy_kind) = (true, 4),
            "mirror" => s.mirror = true,
            zone if zone.starts_with("zone=") => {
                // zone=FILE.stl:INFILL[:WALLS]
                let wrong = || format!("\"{zone}\" is not zone=FILE.stl:INFILL or zone=FILE.stl:INFILL:WALLS");
                let (file, rest) = zone[5..].split_once(".stl:").ok_or_else(wrong)?;
                let file = format!("{file}.stl");
                let mut numbers = rest.split(':').map(|t| t.trim_end_matches('%').parse::<f32>().map_err(|_| wrong()));
                let infill = numbers.next().ok_or_else(wrong)??;
                let walls = numbers.next().transpose()?.unwrap_or(0.0).clamp(0.0, 12.0) as u8;
                add_zone(Path::new(&file), infill, walls, false)?;
            }
            hole if hole.starts_with("take-away=") => {
                add_zone(Path::new(&hole[10..]), -1.0, 0, true)?;
            }
            also if also.starts_with("also=") => {
                add_to_plate(Path::new(&also[5..]))?;
            }
            "pins" => s.cut_pins = true,
            "quick" => s.make_it(1),
            "good-looking" => s.make_it(3),
            "strong" => s.make_it(4),
            "one-by-one" => s.one_by_one = true,
            n if n.strip_prefix("walls").is_some_and(|n| n.parse::<i16>().is_ok_and(|n| (1..=10).contains(&n))) => s.walls = n[5..].parse().unwrap_or(-1),
            n if n.strip_prefix("top").is_some_and(|n| n.parse::<i16>().is_ok_and(|n| (0..=30).contains(&n))) => s.top_layers = n[3..].parse().unwrap_or(-1),
            n if n.strip_prefix("bottom").is_some_and(|n| n.parse::<i16>().is_ok_and(|n| (0..=30).contains(&n))) => s.bottom_layers = n[6..].parse().unwrap_or(-1),
            n if n.strip_prefix("brim").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (0.0..=30.0).contains(&n))) => s.brim = n[4..].parse().unwrap_or(-1.0),
            n if n.strip_prefix("speed").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (10.0..=300.0).contains(&n))) => s.speed = n[5..].parse().unwrap_or(100.0),
            "supports-from-bed" => (s.supports, s.support_from_bed) = (true, true),
            flat if flat.strip_prefix("supports-under").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (5.0..=85.0).contains(&n))) => {
                (s.supports, s.support_flatter) = (true, flat[14..].parse().unwrap_or(0.0))
            }
            cut if cut.strip_prefix("below").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| n > 0.0)) => (s.cut_at, s.cut_upper) = (cut[5..].parse().unwrap_or(0.0), false),
            cut if cut.strip_prefix("above").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| n > 0.0)) => (s.cut_at, s.cut_upper) = (cut[5..].parse().unwrap_or(0.0), true),
            "three-ways" => s.fill_ways = 1,
            "four-ways" => s.fill_ways = 2,
            "on-front" => s.side_down = 1,
            "on-back" => s.side_down = 2,
            "on-left" => s.side_down = 3,
            "on-right" => s.side_down = 4,
            "upside-down" => s.side_down = 5,
            flat if flat.strip_prefix("on-flat").is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=6).contains(&n))) => s.side_down = 5 + flat[7..].parse::<u8>().unwrap_or(1),
            size if size.strip_prefix("size").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (1.0..=10000.0).contains(&n))) => s.size = size[4..].parse().unwrap_or(100.0),
            turn if turn.strip_prefix("turn").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (-360.0..=360.0).contains(&n))) => s.turn = turn[4..].parse().unwrap_or(0.0),
            copies if copies.strip_prefix('x').is_some_and(|n| n.parse::<u32>().is_ok_and(|n| (1..=100).contains(&n))) => s.copies = copies[1..].parse().unwrap_or(1),
            holes if holes.strip_prefix("holes+").is_some_and(|n| n.parse::<f32>().is_ok_and(|n| (0.0..=1.0).contains(&n))) => {
                s.hole_grow = holes[6..].parse().unwrap_or(0.0)
            }
            other => match other.strip_suffix('%').and_then(|n| n.parse::<f32>().ok()) {
                Some(infill) => s.infill = infill.clamp(0.0, 100.0),
                None => return Err(format!("\"{other}\" is not one of: supports, trees, raft, best-side, exact-holes, open-roof-holes, smooth, fine, lines, squares, triangles, gyroid, cubes, honeycomb, rings, stars, aligned, spiral, cross-hatch, lattice, vase, ears, polyholes, exact-height, arcs, hole-skin, hole-bridges, lean-slopes, one-top-wall, seam-back, seam-front, seam-left, seam-right, seam-nearest, seam-scattered, sandwich, inside-travel, light-inside, roof-only, adaptive, slanted-seam, rough, rough-waves, rough-bumps, rough-ridges, rough-patches, three-ways, four-ways, mirror, on-front, on-back, on-left, on-right, upside-down, on-flat1 (its biggest flat side; up to on-flat6), size150 (percent), turn90 (degrees), below20 or above20 (only the piece under or over that height in mm), pins (holes for pins in the cut), quick, good-looking or strong (a set of settings for what matters most; give it first), also=OTHER.stl (another part on the same bed), zone=OTHER.stl:40 (that much infill where that solid runs through the part; :40:5 for walls too), take-away=OTHER.stl (that solid is taken out of the part), one-by-one (the parts one after the other), walls3, top5, bottom4 (so many walls and closed layers), brim5 (a brim so many mm wide), speed80 (percent of the usual speeds), supports-from-bed, supports-under30 (supports under what lies flatter than so many degrees), x3 (so many copies), holes+0.1 (holes that much wider), or an infill like 20%")),
            },
        }
    }
    // A part that would lie better on another side: say so, the file is
    // made as asked all the same.
    let mut note = String::new();
    if !s.supports && !s.best_side {
        if let Ok(triangles) = gc_slice::read_stl(&bytes) {
            let laid = placed_whole(triangles, &s);
            let (hangs, rests) = gc_slice::hangs_and_rests(&laid);
            if gc_slice::best_side_down(&laid).1 {
                note = format!(
                    "\nLOOK: as it lies now {:.0} mm² of it hangs in the air and {:.0} mm² rests on the bed; with another side down less would hang. If that is not meant (a short bridge is fine), add best-side (or upside-down, on-front, ...) to turn it, or supports to hold it up.",
                    hangs, rests
                );
            } else if hangs > 15.0 {
                note = format!("\nNote: {hangs:.0} mm² of it hangs in the air flatter than 45 degrees. Short bridges are fine; otherwise add supports.");
            }
        }
    }
    slice_own(&bytes, out, s, bed_of(&ini), "")?;
    Ok(format!("Sliced {} to {} with gcode-cad's own slicer{note}", stl.display(), out.display()))
}

/// The bed of a printer profile.
fn bed_of(ini: &str) -> Bed {
    let mut bed = Bed::default();
    if let Some(shape) = profile_value(ini, "bed_shape") {
        let corners: Vec<[f32; 2]> = shape
            .split(',')
            .filter_map(|c| c.split_once('x'))
            .filter_map(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?]))
            .collect();
        if corners.len() >= 3 {
            bed.min = [0, 1].map(|a| corners.iter().map(|c| c[a]).fold(f32::MAX, f32::min));
            bed.max = [0, 1].map(|a| corners.iter().map(|c| c[a]).fold(f32::MIN, f32::max));
        }
    }
    if let Some(high) = profile_value(ini, "max_print_height").and_then(first_number) {
        bed.height = high;
    }
    bed
}

/// A patch painted on the part, inside which its own slicer makes it
/// differently; until the program closes.
#[derive(Clone, Debug)]
pub struct Patch {
    /// The dabs of the brush: where on the part (in its own measure) and
    /// how big.
    pub dabs: Vec<([f32; 3], f32)>,
    /// What each dab is for: 0 stronger, 1 the seam here, 2 no supports
    /// here, 3 supports here, 4 rough skin, 5 a pad on the bed. (A dab
    /// without one: stronger.)
    pub kinds: Vec<u8>,
    /// What the brush paints now.
    pub kind: u8,
    /// The brush is in the hand: a drag over the part paints.
    pub painting: bool,
    /// How big the brush is, in mm.
    pub brush: f32,
    /// Infill in the patch, in percent.
    pub infill: f32,
    /// The infill shape in the patch: 0 as everywhere, else one more than
    /// the shape's number.
    pub pattern: u8,
    /// Walls in the patch (0: as everywhere).
    pub walls: u8,
}

impl Default for Patch {
    fn default() -> Self {
        Patch { dabs: Vec::new(), kinds: Vec::new(), kind: 0, painting: false, brush: 6.0, infill: 60.0, pattern: 0, walls: 0 }
    }
}

impl Patch {
    /// The patch as one line of a G-code file, so it is there again when
    /// the file is opened.
    pub fn written(&self) -> String {
        let dabs: Vec<String> = self.dabs.iter().map(|(p, r)| format!("{:.2} {:.2} {:.2} {:.2}", p[0], p[1], p[2], r)).collect();
        let kinds: Vec<String> = (0..self.dabs.len()).map(|n| self.kinds.get(n).copied().unwrap_or(0).to_string()).collect();
        format!("; gcode-cad-paint: {:.1} {:.0} {} {} | {} | {}\n", self.brush, self.infill, self.pattern, self.walls, dabs.join(", "), kinds.join(" "))
    }

    /// The patch written in the end of a file, if there is one.
    pub fn read(text: &[u8]) -> Option<Patch> {
        let text = String::from_utf8_lossy(text);
        let line = text.lines().rev().find_map(|l| l.strip_prefix("; gcode-cad-paint: "))?;
        let (how, dabs) = line.split_once('|')?;
        let (dabs, kinds) = dabs.split_once('|').unwrap_or((dabs, ""));
        let kinds: Vec<u8> = kinds.split_whitespace().filter_map(|v| v.parse().ok()).map(|k: u8| k.min(5)).collect();
        let how: Vec<f32> = how.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let dabs: Vec<([f32; 3], f32)> = dabs
            .split(',')
            .filter_map(|dab| {
                let n: Vec<f32> = dab.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                (n.len() == 4 && n.iter().all(|v| v.is_finite())).then(|| ([n[0], n[1], n[2]], n[3].clamp(1.0, 50.0)))
            })
            .take(4000)
            .collect();
        (how.len() == 4 && !dabs.is_empty()).then(|| Patch {
            kinds: if kinds.len() == dabs.len() { kinds } else { Vec::new() },
            kind: 0,
            dabs,
            painting: false,
            brush: how[0].clamp(1.0, 50.0),
            infill: how[1].clamp(0.0, 100.0),
            pattern: (how[2] as u8).min(20),
            walls: (how[3] as u8).min(12),
        })
    }
}

static PATCH: std::sync::Mutex<Patch> = std::sync::Mutex::new(Patch { dabs: Vec::new(), kinds: Vec::new(), kind: 0, painting: false, brush: 6.0, infill: 60.0, pattern: 0, walls: 0 });

/// The painted patch.
pub fn patch() -> &'static std::sync::Mutex<Patch> {
    &PATCH
}

/// The other parts printed on the same bed as the one being sliced
/// (STL files), until the program closes.
static PLATE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// How each of them is made, where that is not as everything else:
/// infill in percent (under 0: as everywhere) and walls (0: as everywhere).
static PLATE_WAYS: std::sync::Mutex<Vec<(f32, u8)>> = std::sync::Mutex::new(Vec::new());

/// Zones: solids from files that mark where the part is made
/// differently. Each lies where its file says, measured like the part's
/// own file. Infill in percent (under 0: as everywhere) and walls (0: as
/// everywhere).
static ZONES: std::sync::Mutex<Vec<(PathBuf, f32, u8, bool)>> = std::sync::Mutex::new(Vec::new());

pub fn zones() -> Vec<(PathBuf, f32, u8, bool)> {
    ZONES.lock().map(|z| z.clone()).unwrap_or_default()
}

/// One more of them; it must be an STL that can be read.
pub fn add_zone(path: &Path, infill: f32, walls: u8, away: bool) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let triangles = gc_slice::read_stl(&bytes).map_err(|e| format!("{}: {e} (a zone must be an STL file)", path.display()))?;
    if triangles.is_empty() {
        return Err(format!("{} holds no solid", path.display()));
    }
    if let Ok(mut zones) = ZONES.lock() {
        zones.push((path.to_path_buf(), infill, walls, away));
    }
    Ok(format!("Where {} runs through the part, it is made differently", path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())))
}

/// Parts of the bed that are switched off: kept in the list, not printed.
static PLATE_OFF: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// The parts that are switched off.
pub fn plate_off() -> Vec<PathBuf> {
    PLATE_OFF.lock().map(|p| p.clone()).unwrap_or_default()
}

/// Switch one of the other parts off: it stays in the list and is left
/// out of the print.
pub fn plate_switch_off(n: usize) {
    let (Ok(mut plate), Ok(mut off)) = (PLATE.lock(), PLATE_OFF.lock()) else {
        return;
    };
    if n < plate.len() {
        off.push(plate.remove(n));
        if let Ok(mut ways) = PLATE_WAYS.lock() {
            if n < ways.len() {
                ways.remove(n);
            }
        }
    }
}

/// And on again.
pub fn plate_switch_on(n: usize) {
    let (Ok(mut plate), Ok(mut off)) = (PLATE.lock(), PLATE_OFF.lock()) else {
        return;
    };
    if n < off.len() {
        plate.push(off.remove(n));
    }
}

/// Take one of them away for good; `off` for one that is switched off.
pub fn plate_remove(n: usize, off: bool) {
    if off {
        if let Ok(mut list) = PLATE_OFF.lock() {
            if n < list.len() {
                list.remove(n);
            }
        }
        return;
    }
    if let Ok(mut plate) = PLATE.lock() {
        if n < plate.len() {
            plate.remove(n);
        }
    }
    if let Ok(mut ways) = PLATE_WAYS.lock() {
        if n < ways.len() {
            ways.remove(n);
        }
    }
}

/// Those parts.
pub fn plate() -> Vec<PathBuf> {
    PLATE.lock().map(|p| p.clone()).unwrap_or_default()
}

/// One more of them; it must be an STL that can be read.
pub fn add_to_plate(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let triangles = gc_slice::read_stl(&bytes).map_err(|e| format!("{}: {e} (other parts on the bed must be STL files)", path.display()))?;
    if triangles.is_empty() {
        return Err(format!("{} holds no part", path.display()));
    }
    if let Ok(mut plate) = PLATE.lock() {
        plate.push(path.to_path_buf());
    }
    Ok(format!("{} is printed on the same bed", path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())))
}

/// Different parts in rows on the bed, 6 mm apart, the deepest first;
/// and the box round each, from the middle of them all.
#[cfg(test)]
fn in_rows(parts: Vec<Vec<gc_slice::Triangle>>, bed: Bed) -> Result<(Vec<gc_slice::Triangle>, Vec<[f64; 4]>), String> {
    in_rows_apart(parts, bed, 6.0).map(|(all, boxes, _, _)| (all, boxes))
}

/// The same so many mm apart, and how high each part is.
/// (Last: which of the parts given each box is.)
fn in_rows_apart(parts: Vec<Vec<gc_slice::Triangle>>, bed: Bed, apart: f32) -> Result<(Vec<gc_slice::Triangle>, Vec<[f64; 4]>, Vec<f32>, Vec<usize>), String> {
    #[allow(non_snake_case)]
    let GAP = apart;
    let room = [bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]];
    // Each from its own lowest corner, with its size.
    let mut sized: Vec<(Vec<gc_slice::Triangle>, [f32; 3], usize)> = parts
        .into_iter()
        .enumerate()
        .filter(|(_, part)| !part.is_empty())
        .map(|(from, part)| {
            let lo = [0, 1, 2].map(|a| part.iter().flatten().map(|p| p[a]).fold(f32::MAX, f32::min));
            let hi = [0, 1, 2].map(|a| part.iter().flatten().map(|p| p[a]).fold(f32::MIN, f32::max));
            (part.into_iter().map(|t| t.map(|p| [p[0] - lo[0], p[1] - lo[1], p[2] - lo[2]])).collect(), [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]], from)
        })
        .collect();
    sized.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]));
    let (mut x, mut y, mut row_deep) = (0.0f32, 0.0f32, 0.0f32);
    let (mut all, mut boxes, mut reach) = (Vec::new(), Vec::new(), [0.0f32; 2]);
    let (mut high, mut from) = (Vec::new(), Vec::new());
    for (part, size, which) in sized {
        from.push(which);
        if x > 0.0 && x + size[0] > room[0] {
            (x, y, row_deep) = (0.0, y + row_deep + GAP, 0.0);
        }
        if size[0] > room[0] || y + size[1] > room[1] {
            return Err("These parts do not all fit on the bed together. Take one off, or print them one after the other.".to_string());
        }
        all.extend(part.into_iter().map(|t| t.map(|p| [p[0] + x, p[1] + y, p[2]])));
        boxes.push([x, y, x + size[0], y + size[1]]);
        high.push(size[2]);
        reach = [reach[0].max(x + size[0]), reach[1].max(y + size[1])];
        (x, row_deep) = (x + size[0] + GAP, row_deep.max(size[1]));
    }
    let boxes = boxes.into_iter().map(|b| [(b[0] - reach[0] / 2.0) as f64, (b[1] - reach[1] / 2.0) as f64, (b[2] - reach[0] / 2.0) as f64, (b[3] - reach[1] / 2.0) as f64]).collect();
    Ok((all, boxes, high, from))
}

/// So many of a part in rows on the bed, 6 mm apart: as square a block
/// as fits.
fn side_by_side(triangles: &[gc_slice::Triangle], copies: usize, bed: Bed) -> Result<(Vec<gc_slice::Triangle>, Vec<[f64; 4]>), String> {
    const GAP: f32 = 6.0;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in triangles.iter().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let (wide, deep) = (hi[0] - lo[0], hi[1] - lo[1]);
    let (room_x, room_y) = (bed.max[0] - bed.min[0], bed.max[1] - bed.min[1]);
    let fits = |across: usize| {
        let rows = copies.div_ceil(across);
        across as f32 * (wide + GAP) - GAP <= room_x && rows as f32 * (deep + GAP) - GAP <= room_y
    };
    // (The squarest block first: as many across as rows, then others.)
    let square = (copies as f32 * (deep + GAP) / (wide + GAP)).sqrt().round().max(1.0) as usize;
    let Some(across) = (0..copies).flat_map(|d| [square + d, square.saturating_sub(d)]).find(|&n| (1..=copies).contains(&n) && fits(n)) else {
        let most = (1..copies).rev().find(|&n| {
            (1..=n).any(|across| across as f32 * (wide + GAP) - GAP <= room_x && n.div_ceil(across) as f32 * (deep + GAP) - GAP <= room_y)
        });
        return Err(match most {
            Some(most) => format!("{copies} of this part do not fit on the bed side by side; {most} do."),
            None => "Not even two of this part fit on the bed side by side.".to_string(),
        });
    };
    // (The box round each, from the middle of the block.)
    let rows = copies.div_ceil(across);
    let middle = [(across as f32 * (wide + GAP) - GAP) / 2.0, (rows as f32 * (deep + GAP) - GAP) / 2.0];
    let boxes = (0..copies)
        .map(|n| {
            let (dx, dy) = ((n % across) as f32 * (wide + GAP) - middle[0], (n / across) as f32 * (deep + GAP) - middle[1]);
            [dx as f64, dy as f64, (dx + wide) as f64, (dy + deep) as f64]
        })
        .collect();
    let all = (0..copies)
        .flat_map(|n| {
            let (dx, dy) = ((n % across) as f32 * (wide + GAP), (n / across) as f32 * (deep + GAP));
            triangles.iter().map(move |t| t.map(|p| [p[0] + dx, p[1] + dy, p[2]]))
        })
        .collect();
    Ok((all, boxes))
}

/// A tuning print for the printer of the profile on this computer:
/// `what` is temperature, pressure or pull-back; says what to look for.
pub fn tune_file(what: &str, from: f64, to: f64, out: &Path) -> Result<String, String> {
    use gc_slice::Tuned;
    let ini = profile().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut s = SliceSettings { own: true, supports: false, copies: 1, vase: false, ..settings_from_profile(&ini) };
    if what == "fit" {
        // (Holes as drawn: that is what is being measured.)
        s.hole_grow = 0.0;
        slice_triangles(gc_slice::fit_part(), out, s, bed_of(&ini), "", None)?;
        return Ok(format!(
            "Made {}: a strip with six holes, drawn 6.0, 6.1, 6.2, 6.3, 6.4 and 6.5 mm across counted from the end with the lip, and a peg of 6.0 mm. The smallest hole the peg goes into tells how much wider holes must be: the 1st 0, the 2nd 0.05, the 3rd 0.1, the 4th 0.15, the 5th 0.2, the 6th 0.25 mm.",
            out.display()
        ));
    }
    // (Pressure advance at another speed of the walls: "pressure@150".)
    let what = match what.split_once('@').and_then(|(name, pace)| Some((name, pace.parse::<f32>().ok()?))) {
        Some(("pressure", pace)) => {
            (s.speed, s.tune_fast) = (pace.clamp(30.0, 250.0), true);
            "pressure"
        }
        _ => what,
    };
    let (what, steps, every, look) = match what {
        "temperature" => (Tuned::Temperature, (((from - to).abs() / 5.0).round() as usize + 1).clamp(2, 12), 8.0, "the step with the cleanest bridge and the fewest threads between the towers"),
        "pressure" => (Tuned::PressureAdvance, 11, 3.0, "the step with the sharpest corners: not bulging, not rounded off"),
        "pull-back" => (Tuned::Retraction, 9, 3.0, "the lowest step with no threads between the towers"),
        "flow" => (Tuned::Flow, 7, 0.0, "the tile with the smoothest top: no gaps between the lines, no ridges"),
        "max-flow" => (Tuned::MaxFlow, 11, 3.0, "the step where the middle of the long sides turns dull or gets holes, and stay a tenth or two under it"),
        "corners" => (Tuned::Cornering, 10, 3.0, "the highest step whose corners are still sharp, without ripples after them (Klipper only; the printer goes back to its own value when it is restarted)"),
        "shaper" => (Tuned::Shaper, 11, 3.0, "the step with the fewest ripples after the corners (Klipper with input shaping switched on only)"),
        "speed" => (Tuned::Speed, 11, 3.0, "fine stripes on the flat sides: the speeds without them are the ones to print walls at"),
        other => return Err(format!("\"{other}\" is not one of: temperature, pressure, pull-back, flow, max-flow, corners, shaper, speed, fit")),
    };
    let fits = match what {
        Tuned::Temperature => (170.0..=300.0).contains(&from) && (170.0..=300.0).contains(&to),
        Tuned::PressureAdvance => (0.0..=2.0).contains(&from) && (0.0..=2.0).contains(&to),
        Tuned::Retraction => (0.0..=10.0).contains(&from) && (0.0..=10.0).contains(&to),
        Tuned::Flow => (0.5..=1.5).contains(&from) && (0.5..=1.5).contains(&to),
        Tuned::MaxFlow => (1.0..=60.0).contains(&from) && (1.0..=60.0).contains(&to),
        Tuned::Cornering => (1.0..=30.0).contains(&from) && (1.0..=30.0).contains(&to),
        Tuned::Shaper => (10.0..=150.0).contains(&from) && (10.0..=150.0).contains(&to),
        Tuned::Speed => (10.0..=300.0).contains(&from) && (10.0..=300.0).contains(&to),
    };
    if !fits || from == to {
        return Err("Those values do not fit: a temperature is between 170 and 300 degrees, pressure advance between 0 and 2, pulling back between 0 and 10 mm, flow between 0.5 and 1.5, plastic a second between 1 and 60 mm3, corner speed between 1 and 30 mm/s, shaper frequency between 10 and 150 Hz, wall speed between 10 and 300 mm/s, and the first and the last must differ.".to_string());
    }
    let tune = gc_slice::Tune { what, from, to, steps, every };
    if what == Tuned::Temperature {
        // (The first layer at the hottest of the two, to stick.)
        s.nozzle = from.max(to) as f32;
    }
    if what == Tuned::MaxFlow {
        // (Thick layers: much plastic a second without racing.)
        s.layer = 0.3;
    }
    slice_triangles(tune.part(), out, s, bed_of(&ini), "", Some(tune))?;
    let values: Vec<String> = (0..steps).map(|k| format!("{:.*}", match what { Tuned::Temperature | Tuned::Speed => 0, Tuned::MaxFlow | Tuned::Cornering | Tuned::Shaper => 1, _ => 3 }, tune.value(k))).collect();
    let how = if what == Tuned::Flow { format!("{steps} tiles, counted from the one with the lip") } else { format!("{steps} steps of {every} mm, from the bed up") };
    Ok(format!("Made {}: {how}: {}. Look for {look}.", out.display(), values.join(", ")))
}

/// Where what tuning found is kept that PrusaSlicer's settings have no
/// name for: beside the printer profile.
fn tuned_path() -> PathBuf {
    profile_path().with_file_name("tuned.ini")
}

/// One of those values (0 when it was never set).
fn tuned(key: &str) -> f64 {
    std::fs::read_to_string(tuned_path()).ok().and_then(|ini| profile_value(&ini, key).and_then(first_number)).map_or(0.0, |v| v as f64)
}

/// A file of `key = value` lines with one of them set.
fn with_value(ini: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = ini
        .lines()
        .map(|line| match line.split_once('=') {
            Some((k, _)) if k.trim() == key => {
                found = true;
                format!("{key} = {value}")
            }
            _ => line.to_string(),
        })
        .collect();
    if !found {
        out.push(format!("{key} = {value}"));
    }
    out.join("\n") + "\n"
}

/// What a tuning print found, kept for every print from now on: in the
/// printer profile where it has a name for it, beside it otherwise.
pub fn use_tuned(what: &str, value: f64) -> Result<String, String> {
    let save = |path: PathBuf, text: String| crate::document::write_atomically(&path, text.as_bytes()).map_err(|e| format!("Could not save {}: {e}", path.display()));
    let own = |key: &str, value: f64| save(tuned_path(), with_value(&std::fs::read_to_string(tuned_path()).unwrap_or_default(), key, &format!("{value}")));
    let in_profile = |pairs: &dyn Fn(&str) -> Vec<(&'static str, String)>| -> Result<(), String> {
        let path = profile().ok_or_else(|| "There is no printer profile yet: pick a G-code file of an earlier print first, so there is something to keep the value in.".to_string())?;
        let mut ini = std::fs::read_to_string(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        for (key, value) in pairs(&ini) {
            ini = with_value(&ini, key, &value);
        }
        save(path, ini)
    };
    // Pressure advance found at another speed of the walls: a row in
    // the table by how much plastic a second a line asks. (At the usual
    // speed: the one value, and its row too.)
    let row = |pace: f64| -> Result<f64, String> {
        let ini = profile().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let number = |key: &str, usual: f64| profile_value(&ini, key).and_then(first_number).map_or(usual, |v| v as f64);
        let (wide, high) = (number("extrusion_width", 0.45).clamp(0.2, 1.2), number("layer_height", 0.2).clamp(0.05, 0.6));
        let flow = number("external_perimeter_speed", 30.0) * pace / 100.0 * ((wide - high).max(0.0) * high + std::f64::consts::PI * (high / 2.0).powi(2));
        let text = std::fs::read_to_string(tuned_path()).unwrap_or_default();
        let mut table: Vec<[f64; 2]> = profile_value(&text, "pressure_advance_by_flow")
            .unwrap_or_default()
            .split(',')
            .filter_map(|pair| pair.trim().trim_matches('"').split_once(':').and_then(|(f, v)| Some([f.trim().parse::<f64>().ok()?, v.trim().parse::<f64>().ok()?])))
            .filter(|r| (r[0] - flow).abs() > 0.25)
            .collect();
        table.push([flow, value]);
        table.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let written = table.iter().map(|r| format!("{:.2}:{}", r[0], r[1])).collect::<Vec<_>>().join(", ");
        save(tuned_path(), with_value(&text, "pressure_advance_by_flow", &written))?;
        Ok(flow)
    };
    if let Some(("pressure", pace)) = what.split_once('@').and_then(|(name, pace)| Some((name, pace.parse::<f64>().ok()?))) {
        if !(0.0..=2.0).contains(&value) {
            return Err("Pressure advance is between 0 and 2.".to_string());
        }
        let flow = row(pace.clamp(30.0, 250.0))?;
        return Ok(format!("Lines that ask about {flow:.1} mm3 of plastic a second get pressure advance {value}; in between the values you kept, something in between. (The table is used once it has two rows.)"));
    }
    match what {
        "temperature" if (170.0..=300.0).contains(&value) => {
            in_profile(&|ini| {
                // (The first layer stays as much hotter as it was.)
                let number = |key: &str| profile_value(ini, key).and_then(first_number).map_or(0.0, |v| v as f64);
                let more = if number("temperature") > 0.0 && number("first_layer_temperature") > 0.0 { number("first_layer_temperature") - number("temperature") } else { 0.0 };
                vec![("temperature", format!("{value:.0}")), ("first_layer_temperature", format!("{:.0}", value + more))]
            })?;
            Ok(format!("New prints are made at {value:.0} degrees."))
        }
        "pull-back" if (0.0..=10.0).contains(&value) => {
            in_profile(&|_| vec![("retract_length", format!("{value}"))])?;
            Ok(format!("New prints pull the plastic back {value} mm."))
        }
        "flow" if (0.5..=1.5).contains(&value) => {
            in_profile(&|_| vec![("extrusion_multiplier", format!("{value}"))])?;
            Ok(format!("New prints get {value} times the plastic worked out."))
        }
        "max-flow" if (1.0..=60.0).contains(&value) => {
            in_profile(&|_| vec![("filament_max_volumetric_speed", format!("{value}"))])?;
            Ok(format!("New prints never ask more than {value} mm3 of plastic a second."))
        }
        "pressure" if (0.0..=2.0).contains(&value) => {
            own("pressure_advance", value)?;
            Ok(format!("Prints from gcode-cad's own slicer set pressure advance to {value} (0: left as the printer has it)."))
        }
        "fit" if (0.0..=1.0).contains(&value) => {
            own("hole_grow", value)?;
            Ok(format!("Holes are made {value} mm wider all round by gcode-cad's own slicer, unless you set it otherwise."))
        }
        "speed" if (10.0..=300.0).contains(&value) => {
            in_profile(&|_| vec![("external_perimeter_speed", format!("{value}"))])?;
            Ok(format!("New prints make the wall that shows at {value} mm/s."))
        }
        "corners" | "shaper" => Err("This one belongs to the printer, not to the file: put the value in Klipper's printer.cfg (square_corner_velocity under [printer], or shaper_freq_x and shaper_freq_y under [input_shaper]).".to_string()),
        "temperature" | "pull-back" | "flow" | "max-flow" | "pressure" | "fit" | "speed" => Err(format!("{value} is not a value that fits {what}.")),
        other => Err(format!("\"{other}\" is not one of: temperature, pressure, pull-back, flow, max-flow, fit")),
    }
}

/// The start and end G-code of a profile filled in for a print, and a
/// note when they could not be read (both are empty then: the slicer
/// writes plain ones).
pub fn own_start_and_end(ini: &str, s: &gc_slice::Settings, bed: Bed, top: f64, layers: usize, around: [f64; 4]) -> (String, String, Option<String>) {
    let text = |key: &str| profile_value(ini, key).unwrap_or("").replace("\\n", "\n");
    let (start, end) = (text("start_gcode"), text("end_gcode"));
    if start.trim().is_empty() && end.trim().is_empty() {
        return (String::new(), String::new(), None);
    }
    let mut names = gc_slice::template::Names::default();
    names.number("z_offset", 0.0);
    names.number("max_print_height", bed.height as f64);
    names.profile(ini);
    names.number("temperature", s.nozzle);
    names.number("first_layer_temperature", if s.first_nozzle > 0.0 { s.first_nozzle } else { s.nozzle });
    for key in ["bed_temperature", "first_layer_bed_temperature"] {
        names.number(key, s.bed);
    }
    names.number("layer_height", s.layer);
    names.number("first_layer_height", s.first_layer);
    names.number("max_layer_z", top);
    names.number("layer_z", top);
    names.number("total_layer_count", layers as f64);
    for key in ["initial_extruder", "current_extruder", "initial_tool", "layer_num"] {
        names.number(key, 0.0);
    }
    names.numbers("print_bed_min", &[bed.min[0] as f64, bed.min[1] as f64]);
    names.numbers("print_bed_max", &[bed.max[0] as f64, bed.max[1] as f64]);
    names.numbers("print_bed_size", &[(bed.max[0] - bed.min[0]) as f64, (bed.max[1] - bed.min[1]) as f64]);
    // (Where the print lies: for measuring the bed only under it. With a
    // margin and kept on the bed for the names OrcaSlicer uses.)
    names.numbers("first_layer_print_min", &around[..2]);
    names.numbers("first_layer_print_max", &around[2..]);
    names.numbers("first_layer_print_size", &[around[2] - around[0], around[3] - around[1]]);
    let edge = 5.0;
    names.numbers("adaptive_bed_mesh_min", &[(around[0] - edge).max(bed.min[0] as f64), (around[1] - edge).max(bed.min[1] as f64)]);
    names.numbers("adaptive_bed_mesh_max", &[(around[2] + edge).min(bed.max[0] as f64), (around[3] + edge).min(bed.max[1] as f64)]);
    match (gc_slice::template::filled(&start, &names), gc_slice::template::filled(&end, &names)) {
        (Ok(start), Ok(end)) => (start, end, None),
        (Err(why), _) | (_, Err(why)) => (
            String::new(),
            String::new(),
            Some(format!("the start and end G-code of the printer profile could not be read ({why}); plain ones are used")),
        ),
    }
}

/// What the user asked for under the print settings.
#[derive(Clone, Copy, PartialEq)]
pub enum ProfileAction {
    /// Pick a G-code file to take the printer's settings from.
    Pick,
    /// Pick an STL file to print on the same bed.
    AddPart,
    AddZone,
    Forget,
}

/// The few print settings asked before slicing, and where the rest of
/// the settings come from.
/// `overhang`: mm² of the part that hangs in the air as it stands.
pub fn settings_ui(
    ui: &mut egui::Ui,
    s: &mut SliceSettings,
    overhang: f32,
    size: [f32; 3],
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
    ui.checkbox(&mut s.own, "Use gcode-cad's own slicer").on_hover_text(
        "Slices inside gcode-cad, with the start and end G-code of your printer profile. It has printed real parts since December 2026; supports that come off, tree supports and the raft are not proven in plastic yet. Untick it to slice with PrusaSlicer instead, when that is installed.",
    );
    // (For a picture of the window with everything in view.)
    let shown = std::env::var_os("GCODE_CAD_SHOW_OWN_SLICER").is_some();
    if shown {
        s.own = true;
    }
    if s.own {
        // What matters most for this part: one click sets the handful of
        // settings that go with it; everything can still be changed below.
        // A word typed here opens the groups it is in; the trade's own
        // words (scarf, ironing, brim) are known too.
        static SOUGHT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let sought = {
            let mut sought = SOUGHT.lock().map(|s| s.clone()).unwrap_or_default();
            if s.all_settings || shown {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut sought).hint_text("🔍 Find a setting").desired_width(170.0));
                    if !sought.is_empty() && ui.small_button("×").on_hover_text("Stop looking").clicked() {
                        sought.clear();
                    }
                });
            }
            if let Ok(mut kept) = SOUGHT.lock() {
                kept.clone_from(&sought);
            }
            sought.trim().to_lowercase()
        };
        // (What is drawn from here on is looked through for the word.)
        let marked_from = ui.ctx().graphics(|drawn| drawn.get(ui.layer_id()).map_or(0, |list| list.next_idx().0));
        // A moment after the word changed (the groups have opened by
        // then), one pass draws everything, also what lies out of view,
        // to learn where the first hit is; that pass is thrown away and
        // only the scrolling it asked for stays.
        static LOOKED: std::sync::Mutex<(String, f64, bool)> = std::sync::Mutex::new((String::new(), 0.0, true));
        let now = ui.input(|i| i.time);
        let look_now = LOOKED.lock().is_ok_and(|mut looked| {
            if looked.0 != sought {
                *looked = (sought.clone(), now, sought.len() < 2);
            }
            if !looked.2 {
                ui.ctx().request_repaint();
            }
            !looked.2 && now - looked.1 > 0.35
        });
        if look_now {
            ui.set_clip_rect(egui::Rect::EVERYTHING);
        }
        let found = |name: &str, words: &str| -> Option<bool> {
            if sought.len() < 2 {
                return None;
            }
            let hit = sought.split_whitespace().all(|word| name.to_lowercase().contains(word) || words.split(' ').any(|known| known.starts_with(word)));
            Some(hit)
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("Make it");
            for (n, (name, hover)) in [
                ("Quick", "A rough try-out as fast as it goes: thick layers, little infill, faster. For checking that a part fits before printing it properly."),
                ("Everyday", "Back to plain settings: the layer height and infill of your printer settings, nothing special switched on."),
                ("Good-looking", "Thin layers, finer still on slopes, a slanted seam, a top without rings in it, and a little slower. Takes two to three times as long."),
                ("Strong", "Four walls, more closed layers, 40 % infill in cubes running three ways. For parts that carry a load."),
            ]
            .into_iter()
            .enumerate()
            {
                if ui.selectable_label(s.made_for == n as u8 + 1, name).on_hover_text(hover).clicked() {
                    s.make_it(n as u8 + 1);
                }
            }
        });
        // What is switched on, in one place: a click switches it off
        // again, without looking for it in the groups below.
        {
            let switches: [(&mut bool, &str); 40] = [
                (&mut s.scarf, "Slanted seam"),
                (&mut s.one_top_wall, "One wall on top"),
                (&mut s.gentle_flow, "Slow down and speed up in steps"),
                (&mut s.contour_tops, "Sloping tops without steps"),
                (&mut s.infill_combine, "Infill every other layer"),
                (&mut s.small_flow, "Tidy narrow corners of a top"),
                (&mut s.sandwich, "Outer wall between the inner ones"),
                (&mut s.fuzzy, "Rough skin"),
                (&mut s.iron, "Smooth the top"),
                (&mut s.fine, "Finer layers on slopes"),
                (&mut s.inside_travel, "Travel inside the part"),
                (&mut s.vase, "Vase"),
                (&mut s.precise_wall, "Outside true to size"),
                (&mut s.polyholes, "Round holes with flat sides"),
                (&mut s.exact_height, "Exactly as tall as drawn"),
                (&mut s.arcs, "Curves as arcs"),
                (&mut s.hole_skin, "Skin over sunk holes"),
                (&mut s.hole_bridges, "Bridges over sunk holes"),
                (&mut s.lean_slopes, "Nothing extra behind slopes"),
                (&mut s.mirror, "Mirrored"),
                (&mut s.one_by_one, "One part after the other"),
                (&mut s.best_side, "Lay it on its best side"),
                (&mut s.ears, "Pads under sharp corners"),
                (&mut s.raft, "Raft under the part"),
                (&mut s.trees, "Supports as trees"),
                (&mut s.support_from_bed, "Supports only standing on the bed"),
                (&mut s.support_loose, "Supports come off easier"),
                (&mut s.support_air_below, "Air under supports on the part"),
                (&mut s.support_rings, "Supports touch in rings"),
                (&mut s.curl_slow, "Slower over edges that curl up"),
                (&mut s.overhang_walls, "More walls where it hangs over"),
                (&mut s.infill_first, "Infill before the walls"),
                (&mut s.alternate_wall, "One wall more every other layer"),
                (&mut s.seam_stagger, "Inner seams not in one line"),
                (&mut s.timelapse, "A photo at every layer"),
                (&mut s.bottom_rings, "Underside in rings"),
                (&mut s.walls_reversed, "Walls the other way round"),
                (&mut s.even_walls, "Even walls where the part is narrow"),
                (&mut s.seam_tuck, "Seam tucked in"),
                (&mut s.band, "Different between two heights"),
            ];
            if switches.iter().any(|(on, _)| **on) {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Switched on:");
                    for (on, name) in switches {
                        if *on && ui.small_button(format!("{name} ✕")).on_hover_text("Click to switch this off again.").clicked() {
                            *on = false;
                        }
                    }
                });
            }
        }
        // Only the few plain choices above, until more is asked for.
        if ui.selectable_label(s.all_settings, if s.all_settings { "Fewer settings" } else { "All settings…" }).on_hover_text("Everything its own slicer can do, in groups. Not needed for an ordinary print: the choices above set what matters.").clicked() {
            s.all_settings = !s.all_settings;
        }
        if s.all_settings || shown {
        egui::CollapsingHeader::new("Walls and speed").default_open(shown).open(found("Walls and speed", "walls perimeters shells closed layers top bottom solid speed faster slower percent thickness")).show(ui, |ui| {
            // (A number, or "as my printer": the box ticked means your own.)
            let own_number = |ui: &mut egui::Ui, label: &str, value: &mut i16, usual: i16, lowest: i16, hover: &str| {
                ui.horizontal(|ui| {
                    let mut own = *value >= lowest;
                    ui.checkbox(&mut own, label).on_hover_text(hover);
                    if own {
                        if *value < lowest {
                            *value = usual;
                        }
                        ui.add(egui::DragValue::new(value).speed(0.1).range(lowest..=if lowest == 1 { 10 } else { 30 }));
                    } else {
                        *value = -1;
                        ui.weak("as my printer settings say");
                    }
                });
            };
            own_number(ui, "Walls", &mut s.walls, 3, 1, "How many lines the wall of the part is thick. More walls make a stronger part than more infill does.");
            own_number(ui, "Closed layers on top", &mut s.top_layers, 5, 0, "How many layers close the top. 0 leaves the top open and shows the infill.");
            own_number(ui, "Closed layers underneath", &mut s.bottom_layers, 4, 0, "How many layers close the underside. 0 leaves it open.");
            ui.horizontal(|ui| {
                ui.label("Speed");
                ui.add(egui::DragValue::new(&mut s.speed).speed(1.0).range(10.0..=300.0).suffix(" %")).on_hover_text(
                    "All printing speeds, in percent of what your printer settings say. Slower gives a cleaner part; the first layer and the moves without printing stay as they are. The printer is never asked for more plastic a second than its settings allow.",
                );
            });
            ui.horizontal(|ui| {
                ui.label("Moves speed up at");
                ui.add(egui::DragValue::new(&mut s.travel_accel).speed(50.0).range(0.0..=50000.0).suffix(" mm/s²")).on_hover_text(
                    "How fast the moves without printing speed up. Higher saves time on parts with many small moves; too high and the printer shakes. Only written when your printer settings let the slicer set accelerations. 0: as my printer settings say.",
                );
            });
            ui.horizontal(|ui| {
                ui.label("Corners: outer wall");
                ui.add(egui::DragValue::new(&mut s.corner_outer).speed(0.1).range(0.0..=50.0).suffix(" mm/s")).on_hover_text(
                    "How fast the nozzle goes through a sharp corner of the wall that shows (Klipper's square corner velocity). Lower gives sharper corners with less ringing. Both this and the next must be set; 0: as the printer has it.",
                );
                ui.label("the rest");
                ui.add(egui::DragValue::new(&mut s.corner_rest).speed(0.1).range(0.0..=50.0).suffix(" mm/s")).on_hover_text("And through corners of all other lines, where speed matters more than looks. Klipper only.");
            });
        });
        egui::CollapsingHeader::new("Inside the part").default_open(shown).open(found("Inside the part", "between heights height range modifier band slice stronger infill fill density pattern shape combination combine every other thick lines grid squares triangles gyroid cubic cubes honeycomb concentric rings adaptive lightning vault roof ways angle rotation light sparse")).show(ui, |ui| {
            ui.checkbox(&mut s.band, "Different between two heights").on_hover_text(
                "A slice of the part, from one height above the bed to another, gets its own infill and walls: stronger where a screw goes in or where it bends, lighter elsewhere. (A height range modifier.)",
            );
            if s.band {
                ui.horizontal(|ui| {
                    ui.label("from");
                    ui.add(egui::DragValue::new(&mut s.band_from).speed(0.2).range(0.0..=size[2].max(0.2)).suffix(" mm"));
                    ui.label("to");
                    ui.add(egui::DragValue::new(&mut s.band_to).speed(0.2).range(0.0..=size[2].max(0.2)).suffix(" mm"));
                });
                ui.horizontal(|ui| {
                    ui.label("infill");
                    ui.add(egui::DragValue::new(&mut s.band_infill).speed(1.0).range(0.0..=100.0).suffix(" %"));
                    ui.label("walls");
                    ui.add(egui::DragValue::new(&mut s.band_walls).speed(0.1).range(0..=10)).on_hover_text("0: as everywhere");
                    ui.label("layers");
                    ui.add(egui::DragValue::new(&mut s.band_layer).speed(0.01).range(0.0..=0.32).suffix(" mm")).on_hover_text("How high the layers are there: thin for a piece that must look good, thick for one that does not show. 0: as everywhere");
                });
            }
            ui.checkbox(&mut s.infill_combine, "Infill every other layer, twice as thick").on_hover_text(
                "With thin layers (0.16 mm or less on a 0.4 mm nozzle) and squares or triangles as infill shape, the infill is laid only every other layer, with the plastic of two. As strong, and quicker. Thicker layers are left as they are. (Infill combination.)",
            );
            const NAMES: [&str; 20] = ["Lines", "Squares", "Triangles", "Gyroid waves", "Cubes", "Honeycomb", "Rings", "Stars", "Lines all one way", "Spiral", "Cross hatch", "Lattice", "Maze", "Star spiral", "Diamond waves", "Twisted waves", "Pyramids", "Cells every way", "Leaning lines", "Leaning by the walls"];
            ui.horizontal(|ui| {
                ui.label("Infill shape");
                // What each is good for, in the order of the names.
                const WHY: [&str; 20] = [
                    "Straight lines, each layer across the one below. Quick and good enough for most parts.",
                    "Both ways in every layer. Stiff, and a good all-round choice.",
                    "Three ways in every layer. Stiff every way across the part.",
                    "Waves that turn as they rise. Equally strong every way, and no line ever crosses another.",
                    "Cubes standing on a corner. Strong every way, also upward.",
                    "Six-sided cells with walls two lines thick. Stiff for its weight; slower to print.",
                    "Rings that follow the walls inward. Bends evenly every way: for soft plastic.",
                    "Three ways, but never more than two lines crossing at one place: the nozzle bumps over less than with triangles.",
                    "Straight lines the same way in every layer. Bends easily across them: for parts that must flex one way.",
                    "One long spiral from the middle of the bed. No crossings and hardly a stop: quiet and quick.",
                    "Lines one way for a few mm of height, then the other way. Stiff both ways with far fewer crossings than squares.",
                    "Two ways in every layer, both leaning as they rise. Strong upward too.",
                    "One line winding like a maze, the same in every layer. No crossings; bends every way.",
                    "Eight-pointed stars from the middle of the bed outward. For show, under a see-through top.",
                    "Waves like the gyroid with straighter runs. Strong every way.",
                    "Waves with more twists than the gyroid. Stiff every way and damps shaking.",
                    "Pairs of lines that come together and part again as they rise: pyramids on their sides. Strong every way. (Quarter cubic.)",
                    "Wavy lines one way for some layers, then across: closed cells stacked without a gap. Strong every way, also upward. (3D honeycomb.)",
                    "Lines one way that step aside as they rise, to the left in one layer and to the right in the next: walls leaning both ways. Made for large, fast printers; every line lies partly on air, so it prints rougher than the others. (Cross zag.)",
                    "Leaning lines within 15 mm of the walls, upright lines deeper inside, the two gripping into each other. Made for large parts on fast printers. (Locked zag.)",
                ];
                egui::ComboBox::from_id_salt("own-infill-shape").selected_text(NAMES[(s.pattern as usize).min(19)]).height(420.0).show_ui(ui, |ui| {
                    for (n, name) in NAMES.iter().enumerate() {
                        ui.selectable_value(&mut s.pattern, n as u8, *name).on_hover_text(WHY[n]);
                    }
                }).response.on_hover_text(WHY[(s.pattern as usize).min(19)]);
            });
            ui.horizontal(|ui| {
                ui.label("Infill density");
                let mut mode = if s.vault { 3 } else if s.adaptive { 2 } else if s.under_roofs { 1 } else { 0 };
                const MODES: [&str; 4] = ["Even everywhere", "Less deep inside", "Adaptive: dense near every surface", "Only what holds the top up"];
                egui::ComboBox::from_id_salt("own-infill-density")
                    .selected_text(MODES[mode])
                    .show_ui(ui, |ui| {
                        for (n, name) in MODES.iter().enumerate() {
                            ui.selectable_value(&mut mode, n, *name);
                        }
                    })
                    .response
                    .on_hover_text(
                        "Less deep inside: all of the infill only in the few mm under a top, where the top rests on it; under that half, deeper down a quarter. Saves the most plastic and time.\n\nAdaptive: all of the infill also along the walls and above a floor, and less only deep inside. Nearly as strong as even infill, for less plastic.\n\nBoth work with lines, squares, triangles and cubes; every line that stays lies right over one below.\n\nOnly what holds the top up: all of the infill right under a top, and going down ever less of it, leaning in to the walls like a vault; deeper down the part is hollow. The least plastic of all (lightning infill), for parts that only have to look right, not carry a load.",
                    );
                (s.under_roofs, s.adaptive, s.vault) = (mode == 1, mode == 2, mode == 3);
            });
            ui.horizontal(|ui| {
                ui.label("Fill runs");
                const WAYS: [&str; 3] = ["Two ways, across each other", "Three ways (0°, 60°, 120°)", "Four ways (0°, 45°, 90°, 135°)"];
                egui::ComboBox::from_id_salt("fill-ways")
                    .selected_text(WAYS[s.fill_ways.min(2) as usize])
                    .show_ui(ui, |ui| {
                        for (n, way) in WAYS.iter().enumerate() {
                            ui.selectable_value(&mut s.fill_ways, n as u8, *way);
                        }
                    })
                    .response
                    .on_hover_text("The way the lines of the fill and of the closed layers run, one layer after the other. More ways make the part about as strong whichever way it is pulled.");
            });
        });
        egui::CollapsingHeader::new("How it looks").default_open(shown).open(found("How it looks", "variable layer heights by hand curve thick thin pause stop wait colour color change filament m600 height insert nut magnet contouring nonplanar non-planar slope slopes steps follow seam scarf slanted back front random nearest aligned one wall top ironing iron smooth fuzzy rough skin fine adaptive layers variable layer height sandwich inner outer order travel inside avoid crossing vase spiral extrusion rate smoothing pressure small area flow compensation tidy corners steps overhang")).show(ui, |ui| {
            ui.strong("The seam");
            ui.horizontal(|ui| {
                ui.label("Seam");
                const SEAMS: [&str; 7] = ["As my printer settings say", "At the back", "At the front", "On the left", "On the right", "The nearest corner", "Scattered"];
                egui::ComboBox::from_id_salt("seam-place")
                    .selected_text(SEAMS[s.seam.min(6) as usize])
                    .show_ui(ui, |ui| {
                        for (n, seam) in SEAMS.iter().enumerate() {
                            ui.selectable_value(&mut s.seam, n as u8, *seam);
                        }
                    })
                    .response
                    .on_hover_text("Where every wall begins and ends, which shows as a thin line up the part. Put it on the side nobody looks at; turn the part on the bed to choose the spot. Scattered gives dots all over and no line.");
            });
            ui.checkbox(&mut s.scarf, "Slanted seam").on_hover_text(
                "The outer wall of every layer begins thin and low and ends thinning out over its own beginning, so the seam is a long overlap and no bump or groove. New and not yet proven on a real print.",
            );
            ui.checkbox(&mut s.seam_tuck, "Tuck the seam in").on_hover_text(
                "When the wall that shows has gone round, the nozzle takes a small step inward before it leaves, so the last drop of plastic lands inside the part and not on the outside. (Wipe on loops.)",
            );
            ui.checkbox(&mut s.seam_stagger, "Inner seams not in one line").on_hover_text(
                "Each inner wall begins a little further along than the wall before it. The seams then do not lie behind each other through the wall: stronger, and tighter against water.",
            );
            ui.add_space(6.0);
            ui.strong("The walls");
            ui.checkbox(&mut s.one_top_wall, "One wall on top").on_hover_text(
                "Where a layer is the top of the part, only the outer wall is printed and the lines of the top run right up to it. The top then shows no rings of inner walls, and lettering and logos on it come out cleaner.",
            );
            ui.checkbox(&mut s.alternate_wall, "One wall more every other layer").on_hover_text(
                "Every second layer gets one wall more than asked. The infill then grips the walls better and the part is stronger, for a little more plastic.",
            );
            ui.checkbox(&mut s.walls_reversed, "Walls the other way round").on_hover_text(
                "The walls are laid clockwise round the part instead of against the clock. Can help when a part cooling fan blows from one side, or to move where ringing shows.",
            );
            ui.checkbox(&mut s.even_walls, "Even walls where the part is narrow").on_hover_text(
                "Where the part is too narrow for all its walls, the lines that do fit share the width evenly: one line more or fewer than asked, each a little wider or thinner, instead of full walls with a hair-thin or fat line between them. Stronger thin walls and a cleaner look. (On by itself when your printer settings ask for Arachne walls.)",
            );
            ui.checkbox(&mut s.overhang_walls, "More walls where it hangs over").on_hover_text(
                "Where a layer sticks out over the one below, it gets two walls more there. Each ring leans on the one before it, so a steep overhang comes out cleaner than with lines of filling laid across the gap. (Extra walls on overhangs in other slicers.)",
            );
            ui.checkbox(&mut s.sandwich, "Outer wall between the inner ones").on_hover_text(
                "The walls are printed inner, outer, inner (sandwich): the wall that shows is truer to size and smoother, and still rests on a wall that is already there on overhangs. Needs three walls or more.",
            );
            ui.checkbox(&mut s.infill_first, "Infill before the walls").on_hover_text(
                "The sparse infill of a layer is laid first, then its walls: the walls lean on the infill, which helps steep overhangs. The lines of the infill may show a little through a thin wall.",
            );
            ui.checkbox(&mut s.lean_slopes, "Nothing extra behind sloping walls").on_hover_text(
                "Behind a sloping wall the slicer lays closed lines in every layer, because there the walls of one layer do not lie right on those of the layer below. With this on it lays them only where the part really needs them: where there is air above or below within the thickness of a top or a bottom, and under a wall that would otherwise lie on thin infill. Less plastic and fewer stops on parts with many slopes (figures, organic shapes); the skin stays as thick as a top. (Ensure vertical shell thickness: off.)",
            );
            ui.add_space(6.0);
            ui.strong("Top and underside");
            ui.horizontal(|ui| {
                ui.label("Plastic for the top");
                ui.add(egui::DragValue::new(&mut s.top_flow).speed(0.5).range(0.0..=150.0).suffix(" %")).on_hover_text(
                    "How much plastic the top that shows gets, against other lines. A little less (95 to 98 %) leaves no ridges on a top that comes out rough. 0: as my printer settings say.",
                );
            });
            ui.checkbox(&mut s.iron, "Smooth the top").on_hover_text(
                "The nozzle goes over the top of the part once more with a trickle of plastic (ironing). Takes extra time.",
            );
            ui.checkbox(&mut s.contour_tops, "Sloping tops without steps").on_hover_text(
                "Where the top of the part slopes gently or bulges, the nozzle rises and falls along each line to follow the true shape, by at most half a layer, instead of leaving steps. Printed slowly. Not together with smoothing the top. New and not yet tried on a real printer. (Z contouring, non-planar top.)",
            );
            ui.checkbox(&mut s.small_flow, "Tidy narrow corners of a top").on_hover_text(
                "The very short lines of a closed layer, in a narrow corner or a thin strip, get a little less plastic. Without this they bulge, because the nozzle is still pushing out what the line before left. (Small area flow compensation.)",
            );
            ui.checkbox(&mut s.bottom_rings, "Underside in rings").on_hover_text(
                "The layer on the bed is filled with rings that follow the outline instead of straight lines: a pattern that shows on the underside of the part.",
            );
            ui.add_space(6.0);
            ui.strong("Layers");
            ui.checkbox(&mut s.fine, "Finer layers on slopes").on_hover_text(
                "Where the outside of the part slopes or curves, the layers are made thinner so the steps show less. Straight walls keep the usual layer height.",
            );
            if ui
                .checkbox(&mut s.curve, "Layer heights by hand")
                .on_hover_text("Say yourself how thick the layers are at which height: thin where the part must look good, thick where it does not show, changing evenly in between. Drag the points in the graph, or type the numbers under it. (Variable layer height.)")
                .changed()
                && s.curve
                && s.curve_points == 0
            {
                // (To begin with: as it is, at the bed and at the top.)
                (s.curve_points, s.curve_at[0], s.curve_at[1]) = (2, (0.0, s.layer), (size[2].max(1.0), s.layer));
            }
            if s.curve {
                layer_curve(ui, s, size[2].max(1.0));
            }
            ui.add_space(6.0);
            ui.strong("Moving and speed");
            ui.horizontal(|ui| {
                ui.label("Full speed from layer");
                let mut from = s.slow_layers.max(1) as u32 + 1;
                if ui.add(egui::DragValue::new(&mut from).speed(0.1).range(2..=21)).on_hover_text(
                    "The first layer is printed slowly so it sticks. With a higher number here the layers after it speed up bit by bit instead of all at once, which helps a part that tends to come loose. 2: full speed straight after the first layer.",
                ).changed() {
                    s.slow_layers = if from <= 2 { 0 } else { (from - 1) as u8 };
                }
            });
            ui.horizontal(|ui| {
                ui.label("Lift the nozzle only from");
                ui.add(egui::DragValue::new(&mut s.lift_above).speed(0.1).range(0.0..=500.0).suffix(" mm")).on_hover_text("Lifting the nozzle on moves without printing only above this height. 0: from the bed.");
                ui.label("to");
                ui.add(egui::DragValue::new(&mut s.lift_below).speed(0.1).range(0.0..=500.0).suffix(" mm")).on_hover_text("And only below this height. 0: to the top. Useful when only one stretch of a part has fine things that a passing nozzle would knock over.");
            });
            ui.checkbox(&mut s.inside_travel, "Travel inside the part").on_hover_text(
                "Where going straight to the next line would leave the part and come back in, the nozzle goes along the inside of the wall. Fewer threads and scars across the outside; a little more moving about.",
            );
            ui.checkbox(&mut s.curl_slow, "Slower over edges that curl up").on_hover_text(
                "An edge that hangs out tends to curl upward as it cools. The wall of the next layer, right above it, is then printed slower too, so the nozzle does not knock into the curled edge. (Slow down for curled perimeters.)",
            );
            ui.checkbox(&mut s.gentle_flow, "Slow down and speed up in steps").on_hover_text(
                "Where a wall slows for an overhang and speeds up again after it, it does so over a few short steps instead of all at once. The pressure in the nozzle cannot change at once, and without this it leaves a thicker or thinner spot on the wall. (Extrusion rate smoothing.)",
            );
            ui.add_space(6.0);
            ui.strong("Special");
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.fuzzy, "Rough skin").on_hover_text(
                    "The outside wall wobbles in and out a little (fuzzy skin): it hides the layer lines and gives grip. Holes and the first layer stay smooth, so the part still fits and sticks.",
                );
                if s.fuzzy {
                    const KINDS: [(&str, &str); 5] = [
                        ("Loose specks", "Every point a little in or out by chance: a fine, sandy skin."),
                        ("Flowing waves", "Soft hills that run on from layer to layer: looks like hammered metal or stone."),
                        ("Bumps", "Round bumps with sharp creases between them."),
                        ("Ridges", "Sharp ridges with round valleys between them: like bark."),
                        ("Patches", "Flat patches, each a little in or out: like scales."),
                    ];
                    egui::ComboBox::from_id_salt("rough-kind").selected_text(KINDS[s.fuzzy_kind.min(4) as usize].0).show_ui(ui, |ui| {
                        for (n, (name, hover)) in KINDS.iter().enumerate() {
                            ui.selectable_value(&mut s.fuzzy_kind, n as u8, *name).on_hover_text(*hover);
                        }
                    });
                }
            });
            ui.checkbox(&mut s.vase, "Vase (one wall, spiralling up)").on_hover_text(
                "After the closed bottom the part is one single wall that climbs round and round without stopping: no seam, no top, nothing inside. For vases, lampshades and pots; only the outside of the part counts.",
            );
            ui.checkbox(&mut s.timelapse, "A photo at every layer").on_hover_text(
                "Asks the printer for a photo after every layer (TIMELAPSE_TAKE_FRAME), for a film of the print. Works only when the timelapse add-on is set up on the printer (Klipper with Moonraker); otherwise leave it off, or the printer stops on a command it does not know.",
            );
            ui.horizontal(|ui| {
                let mut on = s.pause_at > 0.0;
                if ui.checkbox(&mut on, "Stop at a height").on_hover_text(
                    "The print stops before the first layer above this height. For another colour from there on (the printer is asked to change the filament, M600), or just to wait so you can lay a nut or a magnet in the part (PAUSE). Your printer must know these commands: Klipper needs [pause_resume], and a macro named M600 for the change.",
                ).changed() {
                    s.pause_at = if on { (size[2] / 2.0).max(0.4) } else { 0.0 };
                }
                if on {
                    ui.add(egui::DragValue::new(&mut s.pause_at).speed(0.1).range(0.1..=size[2].max(0.2)).suffix(" mm"));
                    egui::ComboBox::from_id_salt("pause kind")
                        .selected_text(if s.pause_change { "for another filament" } else { "and wait" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.pause_change, true, "for another filament");
                            ui.selectable_value(&mut s.pause_change, false, "and wait");
                        });
                }
            });
        });
        egui::CollapsingHeader::new("How it fits").default_open(shown).open(found("How it fits", "holes hole wider compensation xy size polyholes precise wall exact outside tolerance fit true to size height tall z layers arc arcs g2 g3 fitting welder curves sunk counterbore screw head skin sacrificial bridge")).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Holes wider by");
                ui.add(egui::DragValue::new(&mut s.hole_grow).speed(0.005).range(0.0..=1.0).suffix(" mm")).on_hover_text(
                    "Printed holes come out a little smaller than drawn. This makes every hole and opening inside the part that much wider all round, so a screw or a shaft fits. 0.1 mm is a usual value; a tuning print with a hole tells you yours.",
                );
            });
            ui.checkbox(&mut s.precise_wall, "Outside true to size").on_hover_text(
                "The inner walls are laid just clear of the wall that shows, instead of pressed a little into it. Pressed in, they push the outer wall outward and the part comes out a touch too big. (Precise wall.)",
            );
            ui.horizontal(|ui| {
                ui.label("Sunk holes").on_hover_text("A hole with a wider part underneath it: a sunk hole for a screw head, printed with the head's side down. The ring round the narrow hole would be printed in the air.");
                let mut how = if s.hole_bridges { 2 } else if s.hole_skin { 1 } else { 0 };
                const HOW: [(&str, &str); 3] = [
                    ("As they are", "Nothing special: the ring round the narrow hole hangs in the air, and sags a little."),
                    ("A skin to poke through", "The first layer over the wide hole is laid straight across it as one thin skin, which prints well. Push a screw or a drill through it afterwards. (Sacrificial layer.)"),
                    ("Bridges, the hole stays open", "The first layer over the wide hole leaves a slot as wide as the narrow hole, the next one a square, and then the round hole follows: each is laid as short straight bridges. Nothing to poke through; the first two layers of the narrow hole are not quite round. (Partially bridged.)"),
                ];
                egui::ComboBox::from_id_salt("sunk-holes").selected_text(HOW[how].0).show_ui(ui, |ui| {
                    for (n, (name, hover)) in HOW.iter().enumerate() {
                        ui.selectable_value(&mut how, n, *name).on_hover_text(*hover);
                    }
                });
                (s.hole_skin, s.hole_bridges) = (how == 1, how == 2);
            });
            ui.checkbox(&mut s.arcs, "Curves as arcs (my printer knows G2 and G3)").on_hover_text(
                "Round stretches are written as one arc instead of many short lines: a smaller file, and the same print. Only switch this on when your printer knows arcs. With Klipper that means the line [gcode_arcs] in printer.cfg; without it the printer skips every arc and the print fails. (Arc fitting.)",
            );
            ui.checkbox(&mut s.exact_height, "Exactly as tall as drawn").on_hover_text(
                "A part is printed in whole layers, so its height comes out up to half a layer off (a part of 10.1 mm becomes 10.0 or 10.2). With this on, the last few layers are each made a little thinner or thicker so the top lands exactly where it was drawn. (Precise Z height.)",
            );
            ui.checkbox(&mut s.polyholes, "Round holes with flat sides, true to size").on_hover_text(
                "A round hole that stands upright is printed with a few flat sides that just clear the circle (a polyhole). The nozzle cuts the corners of a round hole, which leaves it too small; flat sides come out as drawn, so a shaft or a screw of that size goes in.",
            );
        });
        egui::CollapsingHeader::new("Paint on the part").default_open(shown).open(found("Paint on the part", "paint brush stronger modifier seam painting support blocker enforcer supports here no supports patch pad ear ears brim corner curl warp")).show(ui, |ui| {
            let Ok(mut patch) = PATCH.lock() else {
                return;
            };
            ui.label("Paint on the part what must be different there.");
            ui.horizontal_wrapped(|ui| {
                for (n, (name, hover)) in [
                    ("Stronger", "Orange. More infill, another infill shape or more walls only there: round a screw hole or a hinge, say."),
                    ("Seam here", "Green. The walls begin and end where you paint, on every layer the paint reaches: hide the seam in a corner or at the back."),
                    ("No supports", "Red. Nothing is built up under what you paint, also where supports would otherwise come: a thread or a hole that must stay clean."),
                    ("Supports here", "Blue. What you paint is held up, also with supports switched off or where the slope would print by itself."),
                    ("Rough skin", "Yellow. The outside is printed rough where you paint, for grip on a handle say; the rest stays smooth."),
                    ("Pad on the bed", "Light blue. Paint a corner or an end of the part where it stands on the bed: a thin round pad is printed on the bed there, as big as your brush, which keeps that corner from curling up. Cut it off afterwards. (Brim ears.)"),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.selectable_value(&mut patch.kind, n as u8, name).on_hover_text(hover);
                }
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(patch.painting, "🖌 Paint on the part").on_hover_text("With the brush in the hand, drag over the part in the 3D view. Hold Shift to turn the view. Click here again to put the brush down.").clicked() {
                    patch.painting = !patch.painting;
                }
                ui.label("Brush");
                ui.add(egui::DragValue::new(&mut patch.brush).speed(0.2).range(1.0..=50.0).suffix(" mm")).on_hover_text("How far round a dab of the brush reaches, into the part too.");
            });
            ui.horizontal(|ui| {
                ui.label("Infill there");
                ui.add(egui::Slider::new(&mut patch.infill, 0.0..=100.0).suffix(" %").fixed_decimals(0));
            });
            ui.horizontal(|ui| {
                ui.label("Infill shape there");
                const SHAPES: [&str; 21] = ["As everywhere", "Lines", "Squares", "Triangles", "Gyroid waves", "Cubes", "Honeycomb", "Rings", "Stars", "Lines all one way", "Spiral", "Cross hatch", "Lattice", "Maze", "Star spiral", "Diamond waves", "Twisted waves", "Pyramids", "Cells every way", "Leaning lines", "Leaning by the walls"];
                egui::ComboBox::from_id_salt("patch-shape").selected_text(SHAPES[patch.pattern.min(20) as usize]).show_ui(ui, |ui| {
                    for (n, name) in SHAPES.iter().enumerate() {
                        ui.selectable_value(&mut patch.pattern, n as u8, *name);
                    }
                });
            });
            ui.horizontal(|ui| {
                let mut more = patch.walls > 0;
                ui.checkbox(&mut more, "Walls there").on_hover_text("More walls inside the patch than everywhere else: the strongest way to strengthen a spot.");
                if more {
                    if patch.walls == 0 {
                        patch.walls = 5;
                    }
                    ui.add(egui::DragValue::new(&mut patch.walls).speed(0.1).range(1..=12));
                } else {
                    patch.walls = 0;
                    ui.weak("as everywhere");
                }
            });
            ui.horizontal(|ui| {
                ui.weak(match patch.dabs.len() {
                    0 => "Nothing painted yet.".to_string(),
                    1 => "1 dab painted.".to_string(),
                    n => format!("{n} dabs painted."),
                });
                if !patch.dabs.is_empty() {
                    if ui.small_button("Undo a dab").clicked() {
                        patch.dabs.pop();
                        let left = patch.dabs.len();
                        patch.kinds.truncate(left);
                    }
                    if ui.small_button("Wipe it off").clicked() {
                        patch.dabs.clear();
                        patch.kinds.clear();
                    }
                }
            });
        });
        egui::CollapsingHeader::new("On the bed").default_open(shown).open(found("On the bed", "size scale bigger smaller turn rotate mirror side lay flat face down copies count brim ears mouse pads raft cut pins plate parts arrange sequential one by one after the other best side orient")).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.add(egui::DragValue::new(&mut s.size).speed(0.5).range(1.0..=10000.0).suffix(" %")).on_hover_text("The whole part bigger or smaller: 200 % is twice as long, wide and high.");
                ui.label("Turned");
                ui.add(egui::DragValue::new(&mut s.turn).speed(1.0).range(-360.0..=360.0).suffix("°")).on_hover_text("The part turned this far on the bed, seen from above. A long part can fit corner to corner at 45°.");
                ui.checkbox(&mut s.mirror, "Mirrored").on_hover_text("The mirror image of the part: a left-hand piece from a right-hand one.");
            });
            ui.horizontal(|ui| {
                ui.label("Cut at height");
                ui.add(egui::DragValue::new(&mut s.cut_at).speed(0.5).range(0.0..=1000.0).suffix(" mm")).on_hover_text(
                    "The part is cut level at this height above the bed, as it lies, and only one piece is printed (0: the whole part). For a part too tall for the printer, or one that prints better in two pieces: make the G-code twice, once for each piece, and glue them.",
                );
                if s.cut_at > 0.0 {
                    egui::ComboBox::from_id_salt("cut-piece").selected_text(if s.cut_upper { "The piece above" } else { "The piece below" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.cut_upper, false, "The piece below");
                        ui.selectable_value(&mut s.cut_upper, true, "The piece above");
                    });
                    ui.checkbox(&mut s.cut_pins, "Holes for pins").on_hover_text(
                        "Holes 2 mm wide and 6 mm deep in the cut face, at the same places in both pieces. Push a bit of 1.75 mm filament in as a pin and the pieces line up when you glue them.",
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label("Lying on");
                egui::ComboBox::from_id_salt("side-down").selected_text(SIDES[s.side_down.min(11) as usize]).show_ui(ui, |ui| {
                    for (n, side) in SIDES.iter().enumerate() {
                        ui.selectable_value(&mut s.side_down, n as u8, *side);
                    }
                });
            });
            ui.horizontal(|ui| {
                let mut own = s.brim >= 0.0;
                ui.checkbox(&mut own, "Brim").on_hover_text("Rings on the bed round the foot of the part, which hold it down and are cut off afterwards. For parts that let go of the bed or curl up at the corners.");
                if own {
                    if s.brim < 0.0 {
                        s.brim = 5.0;
                    }
                    ui.add(egui::DragValue::new(&mut s.brim).speed(0.1).range(0.0..=30.0).suffix(" mm"));
                } else {
                    s.brim = -1.0;
                    ui.weak("as my printer settings say");
                }
            });
            ui.horizontal(|ui| {
                ui.label("Copies");
                ui.add(egui::DragValue::new(&mut s.copies).speed(0.1).range(1..=100)).on_hover_text("So many of the part side by side on the bed, in one print.");
            });
            // Other parts on the same bed.
            let others = plate();
            let mut off: Option<usize> = None;
            for (n, path) in others.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("+ {}", path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())));
                    if ui.small_button("×").on_hover_text("Take this part off the bed").clicked() {
                        off = Some(n);
                    }
                });
                // (Its own infill and walls, when it must differ.)
                if let Ok(mut ways) = PLATE_WAYS.lock() {
                    if ways.len() <= n {
                        ways.resize(n + 1, (-1.0, 0));
                    }
                    let way = &mut ways[n];
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        let mut own = way.0 >= 0.0;
                        ui.checkbox(&mut own, "own infill").on_hover_text("This part gets its own amount of infill instead of that of the rest.");
                        if own {
                            if way.0 < 0.0 {
                                way.0 = s.infill;
                            }
                            ui.add(egui::DragValue::new(&mut way.0).speed(0.5).range(0.0..=100.0).suffix(" %"));
                        } else {
                            way.0 = -1.0;
                        }
                        let mut more = way.1 > 0;
                        ui.checkbox(&mut more, "more walls").on_hover_text("This part gets more walls than the rest.");
                        if more {
                            if way.1 == 0 {
                                way.1 = 4;
                            }
                            ui.add(egui::DragValue::new(&mut way.1).speed(0.1).range(1..=12));
                        } else {
                            way.1 = 0;
                        }
                    });
                }
            }
            if let (Some(n), Ok(mut plate)) = (off, PLATE.lock()) {
                if n < plate.len() {
                    plate.remove(n);
                }
                if let Ok(mut ways) = PLATE_WAYS.lock() {
                    if n < ways.len() {
                        ways.remove(n);
                    }
                }
            }
            if ui.button("Another part on the bed…").on_hover_text("Pick an STL file: it is printed beside this part, in the same print and with the same settings. Klipper can leave out one that came loose while the others go on.").clicked() {
                action = Some(ProfileAction::AddPart);
            }
            // Zones: solids that mark where the part is made differently.
            let mut gone: Option<usize> = None;
            if let Ok(mut zones) = ZONES.lock() {
                for (n, zone) in zones.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("zone {}", zone.0.file_name().map_or_else(|| zone.0.display().to_string(), |name| name.to_string_lossy().into_owned())));
                        if zone.1 < 0.0 {
                            zone.1 = 100.0;
                        }
                        ui.checkbox(&mut zone.3, "take away").on_hover_text("This solid is taken out of the part: a hole in its shape, without changing the drawing.");
                        if !zone.3 {
                            ui.add(egui::DragValue::new(&mut zone.1).speed(0.5).range(0.0..=100.0).suffix(" %")).on_hover_text("Infill where this solid runs through the part");
                            let mut walls = zone.2 as i32;
                            ui.add(egui::DragValue::new(&mut walls).speed(0.1).range(0..=12).suffix(" walls")).on_hover_text("Walls in there, when that is more than everywhere (0: as everywhere)");
                            zone.2 = walls as u8;
                        }
                        if ui.small_button("×").on_hover_text("Take this zone off").clicked() {
                            gone = Some(n);
                        }
                    });
                }
                if let Some(n) = gone {
                    zones.remove(n);
                }
            }
            if ui.button("A zone made differently…").on_hover_text("Pick an STL file of a solid that lies where the part needs more: where it runs through the part, the infill and walls are as you set here. It lies where its file says, measured like the part's own file, so make it in the same drawing as the part.").clicked() {
                action = Some(ProfileAction::AddZone);
            }
            if s.copies > 1 || !others.is_empty() {
                ui.checkbox(&mut s.one_by_one, "One part after the other").on_hover_text(
                    "Each part is printed from the bed to its top before the next begins, the lowest first. No threads between the parts, and what is finished stays good if a later one fails. The parts are laid further apart so the print head can pass what already stands.",
                );
                if s.one_by_one {
                    ui.horizontal(|ui| {
                        ui.label("Print head reaches");
                        ui.add(egui::DragValue::new(&mut s.head_round).speed(0.5).range(5.0..=200.0).suffix(" mm")).on_hover_text(
                            "Measure on your printer: from the tip of the nozzle sideways to the furthest edge of the print head (fan, cover, probe). The parts are laid at least this far apart.",
                        );
                        ui.label("room under the bar");
                        ui.add(egui::DragValue::new(&mut s.head_under).speed(0.5).range(1.0..=500.0).suffix(" mm")).on_hover_text(
                            "Measure on your printer: from the tip of the nozzle up to the lowest thing that moves with the head across the bed (the bar it rides on, a cable chain). No part but the last may be higher than this.",
                        );
                    });
                    ui.weak("Measure both on your printer first: a wrong number lets the head run into a finished part.");
                }
            }
            let mut widen = !s.exact_holes;
            if ui.checkbox(&mut widen, "Small holes a little wider").on_hover_text(
                "Round holes up to 5 mm across are made wider, the smallest the most (0.1 mm all round up to 3 mm): they print tighter than drawn, and a 2 mm hole can nearly close. This is a first guess; once the fit print has given your printer's own value, that one is used for every hole instead.",
            ).changed() {
                s.exact_holes = !widen;
            }
            let mut skin = !s.open_roof_holes;
            if ui.checkbox(&mut skin, "A skin under holes in a roof").on_hover_text(
                "A hole that begins in a roof laid over nothing (a screw hole in the top of a cap printed open side down) would leave the bridge lines around it ending in the air. It is closed for its first two layers, so the roof is laid whole; push the screw or a drill through the thin skin afterwards.",
            ).changed() {
                s.open_roof_holes = !skin;
            }
            ui.checkbox(&mut s.best_side, "Lay it on its best side").on_hover_text(
                "Before slicing, the part is turned onto the side where the least of it hangs in the air and the most of it lies on the bed. Only when that is clearly better than how it lies now.",
            );
            ui.checkbox(&mut s.ears, "Pads under sharp corners").on_hover_text(
                "A round pad on the bed under every sharp corner of the part (mouse ears). Corners are where a print lifts first; the pads hold them down, with far less to cut off afterwards than a brim all round.",
            );
            ui.checkbox(&mut s.raft, "Raft under the part").on_hover_text(
                "A few throwaway layers under the part, which you break off afterwards. Helps a part with a small or uneven underside to stick to the bed.",
            );
        });
        if s.supports {
            egui::CollapsingHeader::new("Supports").default_open(shown).open(found("Supports", "come off easier loose remove z distance contact gap air supports support trees tree organic bed only buildplate angle flatter bridges free interface")).show(ui, |ui| {
                ui.checkbox(&mut s.trees, "As trees").on_hover_text(
                    "A thin plate under what hangs, on trunks that lean together as they go down and keep off the part. Takes less plastic than a block under everything and touches the part in fewer places. New and not yet proven on a real print.",
                );
                if s.trees {
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        ui.label("lean");
                        ui.add(egui::DragValue::new(&mut s.tree_angle).speed(0.5).range(0.0..=60.0).suffix("°")).on_hover_text("How far a branch may lean from upright as it goes down (usual: 40). More reaches further under the part with fewer trunks; too much and a branch sags. 0: as my printer settings say.");
                        ui.label("apart");
                        ui.add(egui::DragValue::new(&mut s.tree_apart).speed(0.1).range(0.0..=20.0).suffix(" mm")).on_hover_text("How far apart the branches begin under what they carry (usual: 6 mm). Closer carries better and takes more plastic. 0: as my printer settings say.");
                    });
                }
                ui.checkbox(&mut s.support_loose, "Come off easier").on_hover_text(
                    "Two layers of air between a support and what it carries, instead of one. The support breaks away with less force and leaves fewer marks, but the underside it carried sags a little more and looks rougher. (Top Z distance.)",
                );
                ui.checkbox(&mut s.support_air_below, "Air under supports on the part").on_hover_text(
                    "A support that stands on the part itself gets a layer of air under it too, so it also breaks away cleanly at its foot and leaves less of a mark there.",
                );
                ui.checkbox(&mut s.support_rings, "Touch in rings").on_hover_text(
                    "Where a support touches the part, its close layer is laid in rings that follow its outline instead of straight lines. Holds the edge of a round overhang better.",
                );
                ui.horizontal(|ui| {
                    ui.label("Lines");
                    ui.add(egui::DragValue::new(&mut s.support_width).speed(0.01).range(0.0..=1.2).suffix(" mm")).on_hover_text("How wide the lines of a support are. Thinner breaks away easier, wider stands firmer. 0: as my printer settings say.");
                    ui.label("wide");
                });
                ui.checkbox(&mut s.support_from_bed, "Only standing on the bed").on_hover_text(
                    "No supports that would stand on the part itself: those leave marks where they stood. What hangs over another piece of the part is then printed without.",
                );
                ui.horizontal(|ui| {
                    ui.label("Under what lies flatter than");
                    ui.add(egui::DragValue::new(&mut s.support_flatter).speed(1.0).range(0.0..=85.0).suffix("°")).on_hover_text(
                        "A slope flatter than this, counted from lying level, gets supports. Most printers print 45° without; a lower number gives fewer supports, a higher one more. 0: as your printer settings say.",
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Bridges left free up to");
                    ui.add(egui::DragValue::new(&mut s.bridge_free).speed(1.0).range(0.0..=1000.0).suffix(" mm")).on_hover_text(
                        "A stretch that rests on the part at both ends is printed as a bridge through the air, without supports, when it is no longer than this. 0: as your printer settings say.",
                    );
                });
            });
        }
        }
        // Every name on the panel that holds a word looked for gets a
        // line under it, and the first one is scrolled into view once.
        if sought.len() >= 2 {
            fn texts(shape: &egui::Shape, out: &mut Vec<(egui::Rect, String)>) {
                match shape {
                    egui::Shape::Text(text) => out.push((text.galley.rect.translate(text.pos.to_vec2()), text.galley.text().to_lowercase())),
                    egui::Shape::Vec(more) => more.iter().for_each(|shape| texts(shape, out)),
                    _ => {}
                }
            }
            let mut drawn: Vec<(egui::Rect, String)> = Vec::new();
            ui.ctx().graphics(|all| {
                if let Some(list) = all.get(ui.layer_id()) {
                    list.all_entries().skip(marked_from).for_each(|entry| texts(&entry.shape, &mut drawn));
                }
            });
            let hits: Vec<egui::Rect> = drawn.iter().filter(|(_, text)| sought.split_whitespace().any(|word| text.contains(word))).map(|(rect, _)| *rect).collect();
            let colour = ui.visuals().selection.bg_fill;
            for rect in &hits {
                ui.painter().hline(rect.x_range(), rect.bottom() + 1.0, egui::Stroke::new(2.0, colour));
            }
            if look_now {
                if let Some(first) = hits.iter().min_by(|a, b| a.top().total_cmp(&b.top())) {
                    ui.scroll_to_rect(first.expand2(egui::vec2(0.0, 60.0)), None);
                }
            }
        }
        if look_now {
            if let Ok(mut looked) = LOOKED.lock() {
                looked.2 = true;
            }
            ui.ctx().request_discard("finding a setting");
        }
    }
    // What may go wrong with this part as it is set now, each with what
    // helps one click away.
    let warn = |ui: &mut egui::Ui, text: String| {
        ui.add_space(4.0);
        ui.colored_label(ui.visuals().warn_fg_color, text);
    };
    if overhang > 15.0 && !s.supports {
        warn(
            ui,
            format!(
                "About {:.1} cm² of this part hangs in the air. Short bridges, like the top of a small hole, print fine without supports; more than that does not.",
                overhang / 100.0
            ),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Switch supports on").clicked() {
                s.supports = true;
            }
            if s.own && !s.best_side && ui.button("Lay it on its best side").on_hover_text("The part is turned so that as little as possible hangs in the air.").clicked() {
                s.best_side = true;
            }
        });
    }
    if overhang < 1.0 && s.supports && size[2] > 0.0 {
        warn(ui, "Supports are switched on, but nothing of this part hangs in the air.".to_string());
        if ui.button("Switch supports off").clicked() {
            s.supports = false;
        }
    }
    let foot = size[0].min(size[1]);
    if foot > 0.0 && size[2] > foot * 4.0 && s.own && s.brim <= 0.0 && !s.raft {
        warn(ui, format!("This part is {:.0} mm high on a foot of {:.0} mm: it may come loose from the bed before it is done.", size[2], foot));
        if ui.button("Add a brim of 5 mm").on_hover_text("A flat rim round the foot of the part that holds it down. It peels off afterwards.").clicked() {
            s.brim = 5.0;
        }
    }
    if s.own && s.vase && s.supports {
        warn(ui, "A vase is one wall going up without a stop: supports cannot be printed with it.".to_string());
        if ui.button("Switch supports off").clicked() {
            s.supports = false;
        }
    }
    if s.own && s.layer > 0.34 {
        warn(ui, format!("Layers of {:.2} mm are thick for an ordinary 0.4 mm nozzle: they may not stick to each other.", s.layer));
        if ui.button("Make them 0.28 mm").clicked() {
            s.layer = 0.28;
        }
    }
    action
}

#[cfg(test)]
mod tuned_tests {
    use super::*;

    #[test]
    fn different_parts_are_laid_in_rows_and_none_over_another() {
        let slab = |wide: f32, deep: f32| -> Vec<gc_slice::Triangle> { vec![[[5.0, 5.0, 2.0], [5.0 + wide, 5.0, 2.0], [5.0, 5.0 + deep, 3.0]]] };
        let bed = Bed { min: [0.0, 0.0], max: [100.0, 100.0], height: 100.0 };
        let (all, boxes) = in_rows(vec![slab(40.0, 10.0), slab(50.0, 30.0), slab(40.0, 20.0)], bed).unwrap();
        assert_eq!((all.len(), boxes.len()), (3, 3));
        // The deepest first; the third does not fit beside the other two
        // and begins a new row. All within the bed, none touching.
        let wide = boxes.iter().map(|b| b[2]).fold(f64::MIN, f64::max) - boxes.iter().map(|b| b[0]).fold(f64::MAX, f64::min);
        let deep = boxes.iter().map(|b| b[3]).fold(f64::MIN, f64::max) - boxes.iter().map(|b| b[1]).fold(f64::MAX, f64::min);
        assert!((wide - 96.0).abs() < 1e-4 && (deep - 46.0).abs() < 1e-4, "{wide} x {deep}");
        for (n, a) in boxes.iter().enumerate() {
            for b in &boxes[n + 1..] {
                assert!(a[2] + 5.9 < b[0] || b[2] + 5.9 < a[0] || a[3] + 5.9 < b[1] || b[3] + 5.9 < a[1], "{a:?} {b:?}");
            }
        }
        // Each on the bed's level, whatever height it came at.
        assert!(all.iter().all(|t| t.iter().map(|p| p[2]).fold(f32::MAX, f32::min) == 0.0));
        assert!(in_rows(vec![slab(60.0, 60.0), slab(60.0, 60.0)], bed).is_err());
    }

    #[test]
    fn a_part_is_laid_down_turned_mirrored_and_made_bigger() {
        // A sliver with its long side along x, 1 thick, 4 high.
        let part: Vec<gc_slice::Triangle> = vec![[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 1.0, 4.0]]];
        let size = |t: &[gc_slice::Triangle]| -> [f32; 3] {
            [0, 1, 2].map(|a| {
                let all = t.iter().flatten().map(|p| p[a]);
                all.clone().fold(f32::MIN, f32::max) - all.fold(f32::MAX, f32::min)
            })
        };
        let with = |change: &dyn Fn(&mut SliceSettings)| {
            let mut s = SliceSettings::default();
            change(&mut s);
            placed(part.clone(), &s)
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4);
        assert_eq!(with(&|_| {}), part);
        assert!(near(size(&with(&|s| s.size = 200.0)), [20.0, 2.0, 8.0]));
        assert!(near(size(&with(&|s| s.turn = 90.0)), [1.0, 10.0, 4.0]));
        assert!(near(size(&with(&|s| s.side_down = 1)), [10.0, 4.0, 1.0]));
        assert!(near(size(&with(&|s| s.side_down = 3)), [4.0, 1.0, 10.0]));
        assert!(near(size(&with(&|s| s.side_down = 5)), [10.0, 1.0, 4.0]));
        // Mirrored: the same size, the other way round, and still facing out.
        let facing = |t: &gc_slice::Triangle| {
            let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
            u[0] * v[1] - u[1] * v[0]
        };
        let mirrored = with(&|s| s.mirror = true);
        assert!(near(size(&mirrored), [10.0, 1.0, 4.0]) && mirrored[0].iter().any(|p| p[0] == -10.0));
        assert!(facing(&mirrored[0]) * facing(&part[0]) > 0.0);
        // Cut level at 1 mm: the piece below is 1 high, the one above 3.
        let below = with(&|s| s.cut_at = 1.0);
        assert!(near(size(&below), [10.0, 0.25, 1.0]), "{:?}", size(&below));
        let above = with(&|s| (s.cut_at, s.cut_upper) = (1.0, true));
        assert!((size(&above)[2] - 3.0).abs() < 1e-4 && above.len() == 1);
        assert_eq!(with(&|s| s.cut_at = 9.0), part);
    }

    #[test]
    fn the_gap_over_a_support_counts_the_thick_bridge_strand() {
        // The printer's own profile: 0.2 mm layers, 0.4 mm nozzle, thick
        // bridges, 0.15 mm asked above and 0 below. The strand hangs
        // 0.2 mm under its layer, so one layer of air would weld it on.
        assert_eq!(support_gaps(0.2, 0.4, true, 0.15, 0.0, false, false), (2, 1));
        // Thin bridges lie in their own layer: one layer is enough.
        assert_eq!(support_gaps(0.2, 0.4, false, 0.15, 0.0, false, false), (1, 1));
        // "Easier to take off" adds a layer, and three is the most.
        assert_eq!(support_gaps(0.2, 0.4, true, 0.15, 0.0, true, false), (3, 1));
        assert_eq!(support_gaps(0.1, 0.4, true, 0.3, 0.0, true, false), (3, 3));
        // A distance below of its own is kept.
        assert_eq!(support_gaps(0.2, 0.4, true, 0.2, 0.4, false, false), (2, 2));
        // Supports that wash away: no gap asked above or below. Above
        // there is still the one layer the strand needs; below none,
        // unless it is asked for.
        assert_eq!(support_gaps(0.2, 0.4, false, 0.0, 0.0, false, false), (1, 0));
        assert_eq!(support_gaps(0.2, 0.4, false, 0.0, 0.0, false, true), (1, 1));
    }

    #[test]
    fn a_value_is_set_in_a_file_of_settings_or_added_to_it() {
        let ini = "temperature = 200\nretract_length = 5\n";
        assert_eq!(with_value(ini, "retract_length", "3.5"), "temperature = 200\nretract_length = 3.5\n");
        assert_eq!(with_value(ini, "pressure_advance", "0.04"), "temperature = 200\nretract_length = 5\npressure_advance = 0.04\n");
        assert_eq!(profile_value(&with_value("", "hole_grow", "0.1"), "hole_grow"), Some("0.1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bed_shows_the_part_as_it_will_lie() {
        // A bar of 100 x 20 x 5 mm, somewhere off the middle.
        let (lo, hi) = ([30.0f32, -7.0, 2.0], [130.0f32, 13.0, 7.0]);
        let c = |n: usize| [if n & 1 == 0 { lo[0] } else { hi[0] }, if n & 2 == 0 { lo[1] } else { hi[1] }, if n & 4 == 0 { lo[2] } else { hi[2] }];
        let bar: Vec<gc_slice::Triangle> = [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]].iter().map(|t| t.map(c)).collect();
        let bed = Bed { min: [0.0; 2], max: [220.0; 2], height: 250.0 };
        // (Not its own slicer: the other parts of the bed stay out of it.)
        let s = SliceSettings { own: false, ..SliceSettings::default() };
        let one = laid_out(bar.clone(), &s, bed);
        assert!(one.problem.is_none(), "{:?}", one.problem);
        assert!(one.hangs < 0.01 && (one.rests - 2000.0).abs() < 1.0, "a bar flat on the bed: {} hangs, {} rests", one.hangs, one.rests);
        // On its end it stands on a small foot, and still nothing hangs.
        let up = laid_out(bar.clone(), &SliceSettings { side_down: 3, ..s }, bed);
        assert!((up.size[2] - 100.0).abs() < 0.01 && up.hangs < 0.01, "{:?} {}", up.size, up.hangs);
        assert!((one.size[0] - 100.0).abs() < 0.01 && (one.size[1] - 20.0).abs() < 0.01 && (one.size[2] - 5.0).abs() < 0.01, "{:?}", one.size);
        let low = one.triangles.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
        let left = one.triangles.iter().flatten().map(|p| p[0]).fold(f32::MAX, f32::min);
        assert!(low.abs() < 0.001 && (left - 60.0).abs() < 0.01, "stands on the bed, in its middle: {low} {left}");
        // Turned a quarter: as deep as it was wide.
        let turned = laid_out(bar.clone(), &SliceSettings { turn: 90.0, ..s }, bed);
        assert!((turned.size[0] - 20.0).abs() < 0.01 && (turned.size[1] - 100.0).abs() < 0.01, "{:?}", turned.size);
        // Four fit beside each other; forty do not, and are shown all the same.
        let four = laid_out(bar.clone(), &SliceSettings { copies: 4, ..s }, bed);
        assert!(four.problem.is_none() && four.triangles.len() == 48, "{:?}", four.problem);
        let forty = laid_out(bar, &SliceSettings { copies: 40, ..s }, bed);
        assert!(forty.problem.is_some() && forty.triangles.len() == 480);
    }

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

    #[test]
    fn its_own_slicer_writes_a_part_with_its_design_at_the_end() {
        // A 10 mm block as a text STL.
        let c = |i: usize| [(i & 1) as f32 * 10.0, (i >> 1 & 1) as f32 * 10.0, (i >> 2 & 1) as f32 * 10.0];
        let mut stl = String::from("solid block\n");
        for f in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
            for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
                stl.push_str("facet normal 0 0 0\nouter loop\n");
                for v in t {
                    stl.push_str(&format!("vertex {} {} {}\n", c(v)[0], c(v)[1], c(v)[2]));
                }
                stl.push_str("endloop\nendfacet\n");
            }
        }
        let out = std::env::temp_dir().join(format!("gcode-cad-own-{}.gcode", std::process::id()));
        let s = SliceSettings { own: true, ..SliceSettings::default() };
        slice_own(stl.as_bytes(), &out, s, Bed::default(), "; the design\n").unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text.matches(";LAYER_CHANGE").count(), 50);
        assert!(text.contains(";TYPE:External perimeter") && text.ends_with("; the design\n"));
    }

    #[test]
    fn a_painted_patch_is_read_back_from_a_file() {
        let patch = Patch { dabs: vec![([1.5, -2.0, 3.25], 6.0), ([4.0, 0.0, 3.0], 8.5)], kinds: vec![0, 2], kind: 1, painting: true, brush: 8.5, infill: 70.0, pattern: 4, walls: 5 };
        let text = format!("G1 X1\n{}; gcode-cad-model-begin\n", patch.written());
        let again = Patch::read(text.as_bytes()).unwrap();
        assert_eq!((again.dabs, again.brush, again.infill, again.pattern, again.walls, again.painting), (patch.dabs, 8.5, 70.0, 4, 5, false));
        assert_eq!(again.kinds, [0, 2]);
        assert!(Patch::read(b"G1 X1\n; nothing here\n").is_none());
    }

    #[test]
    fn a_painted_patch_turns_with_the_part() {
        // A bar of 40 by 20 by 10 mm, painted at its left end.
        let c = |i: usize| [(i & 1) as f32 * 40.0, (i >> 1 & 1) as f32 * 20.0, (i >> 2 & 1) as f32 * 10.0];
        let mut stl = String::from("solid bar\n");
        for f in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
            for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
                stl.push_str("facet normal 0 0 0\nouter loop\n");
                for v in t {
                    stl.push_str(&format!("vertex {} {} {}\n", c(v)[0], c(v)[1], c(v)[2]));
                }
                stl.push_str("endloop\nendfacet\n");
            }
        }
        // Where on the bed the weight of all the infill lies.
        let lean = |turn: f32, painted: bool| -> [f64; 2] {
            *patch().lock().unwrap() = Patch { dabs: if painted { vec![([6.0, 10.0, 5.0], 6.0)] } else { Vec::new() }, infill: 80.0, ..Patch::default() };
            let out = std::env::temp_dir().join(format!("gcode-cad-patch-{}-{turn}-{painted}.gcode", std::process::id()));
            slice_own(stl.as_bytes(), &out, SliceSettings { own: true, turn, ..SliceSettings::default() }, Bed::default(), "").unwrap();
            *patch().lock().unwrap() = Patch::default();
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            let (mut at, mut infill, mut all) = ([0.0f64; 2], false, Vec::new());
            for line in text.lines() {
                if let Some(kind) = line.strip_prefix(";TYPE:") {
                    infill = kind == "Internal infill";
                }
                if !line.starts_with("G1 ") {
                    continue;
                }
                let value = |letter: char| line.split_whitespace().find_map(|w| w.strip_prefix(letter)).and_then(|v| v.parse::<f64>().ok());
                let to = [value('X').unwrap_or(at[0]), value('Y').unwrap_or(at[1])];
                if infill && value('E').is_some_and(|e| e > 0.0) && to != at {
                    all.push(([(at[0] + to[0]) / 2.0, (at[1] + to[1]) / 2.0], (to[0] - at[0]).hypot(to[1] - at[1])));
                }
                at = to;
            }
            let long: f64 = all.iter().map(|(_, l)| l).sum();
            let mid = [0, 1].map(|k| all.iter().map(|(p, l)| p[k] * l).sum::<f64>() / long.max(1e-9));
            mid
        };
        let (plain, flat, turned) = (lean(0.0, false), lean(0.0, true), lean(90.0, true));
        let plain_turned = lean(90.0, false);
        // Lying as drawn, the weight of the infill shifts along the bar...
        assert!((flat[0] - plain[0]).abs() > 2.0 && (flat[1] - plain[1]).abs() < 1.0, "{plain:?} {flat:?}");
        // ...and with the bar a quarter turned, across the bed instead.
        assert!((turned[1] - plain_turned[1]).abs() > 2.0 && (turned[0] - plain_turned[0]).abs() < 1.0, "{plain_turned:?} {turned:?}");
        // With another part on the bed the paint goes along to where this
        // part is laid: more infill is printed than without paint.
        let other = std::env::temp_dir().join(format!("gcode-cad-patch-other-{}.stl", std::process::id()));
        std::fs::write(&other, stl.replace("vertex 40 ", "vertex 12 ")).unwrap();
        PLATE.lock().unwrap().push(other.clone());
        let infill = |painted: bool| -> f64 {
            *patch().lock().unwrap() = Patch { dabs: if painted { vec![([6.0, 10.0, 5.0], 6.0)] } else { Vec::new() }, infill: 80.0, ..Patch::default() };
            let out = std::env::temp_dir().join(format!("gcode-cad-patch-two-{}-{painted}.gcode", std::process::id()));
            let result = slice_own(stl.as_bytes(), &out, SliceSettings { own: true, ..SliceSettings::default() }, Bed::default(), "");
            *patch().lock().unwrap() = Patch::default();
            result.unwrap();
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            let (mut on, mut all) = (false, 0.0);
            for line in text.lines() {
                if let Some(kind) = line.strip_prefix(";TYPE:") {
                    on = kind == "Internal infill";
                } else if let (true, Some(e)) = (on && line.starts_with("G1 X"), line.split_whitespace().find_map(|w| w.strip_prefix('E'))) {
                    all += e.parse::<f64>().unwrap_or(0.0).max(0.0);
                }
            }
            all
        };
        let (plain, painted) = (infill(false), infill(true));
        // The other part with infill of its own: more infill again, with
        // nothing painted.
        *PLATE_WAYS.lock().unwrap() = vec![(70.0, 0)];
        let own = infill(false);
        PLATE_WAYS.lock().unwrap().clear();
        assert!(own > plain * 1.2, "{plain} {own}");
        PLATE.lock().unwrap().retain(|p| *p != other);
        let _ = std::fs::remove_file(&other);
        assert!(painted > plain * 1.2, "{plain} {painted}");
    }

    /// With the profile on this computer, when there is one: its start
    /// and end are read without a note. (Prints them with --nocapture.)
    #[test]
    fn the_profile_on_this_computer_is_read() {
        let Some(ini) = profile().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return;
        };
        let (start, end, note) = own_start_and_end(&ini, &gc_slice::Settings::default(), Bed::default(), 14.0, 70, [90.0, 90.0, 130.0, 130.0]);
        println!("--- start\n{start}\n--- end\n{end}\n--- note {note:?}");
        assert_eq!(note, None);
        assert!(!start.contains('{') && !end.contains('{'));
    }
}
