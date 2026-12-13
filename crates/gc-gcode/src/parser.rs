//! The streaming parser: reads G-code line by line and builds a [`Print`].

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::comments::{first_number, kind_from_type, parse_bed, parse_hms};
use crate::{guess, planner, Flavor, Kind, Layer, Move, Print};

/// Shared with the caller so a UI can show progress and cancel a long parse.
#[derive(Default)]
pub struct Progress {
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.bytes_total.load(Ordering::Relaxed);
        if total == 0 {
            0.0
        } else {
            (self.bytes_done.load(Ordering::Relaxed) as f32 / total as f32).min(1.0)
        }
    }
}

#[derive(Debug)]
pub enum ParseError {
    Io(std::io::Error),
    Cancelled,
    /// More moves than a `u32` index can address.
    TooLarge,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Io(e) => write!(f, "could not read the file: {e}"),
            ParseError::Cancelled => write!(f, "loading was cancelled"),
            ParseError::TooLarge => write!(f, "the file has more moves than this version can hold"),
        }
    }
}

impl std::error::Error for ParseError {}

impl From<std::io::Error> for ParseError {
    fn from(e: std::io::Error) -> Self {
        ParseError::Io(e)
    }
}

pub fn parse_file(path: &Path, progress: &Progress) -> Result<Print, ParseError> {
    let file = File::open(path)?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    progress.bytes_total.store(len, Ordering::Relaxed);
    progress.bytes_done.store(0, Ordering::Relaxed);
    parse_reader(file, progress)
}

pub fn parse_bytes(data: &[u8]) -> Print {
    let progress = Progress::default();
    progress
        .bytes_total
        .store(data.len() as u64, Ordering::Relaxed);
    parse_reader(data, &progress).expect("parsing from memory cannot fail unless cancelled")
}

pub fn parse_reader<R: Read>(reader: R, progress: &Progress) -> Result<Print, ParseError> {
    let mut reader = BufReader::with_capacity(1 << 20, reader);
    let mut st = State::new();
    let mut line = Vec::with_capacity(256);
    let mut bytes: u64 = 0;
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        st.line_no += 1;
        st.line(&line);
        if st.line_no & 0x3fff == 0 {
            progress.bytes_done.store(bytes, Ordering::Relaxed);
            if progress.cancel.load(Ordering::Relaxed) {
                return Err(ParseError::Cancelled);
            }
            if st.print.moves.len() > (u32::MAX - 1024) as usize {
                return Err(ParseError::TooLarge);
            }
        }
    }
    progress.bytes_done.store(bytes, Ordering::Relaxed);
    st.print.meta.bytes = bytes;
    st.print.meta.lines = st.line_no as u64;
    Ok(st.finish())
}

/// Tolerance for "the same Z" when layers are detected from Z alone.
const LAYER_Z_EPS: f32 = 0.03;

struct State {
    print: Print,
    line_no: u32,
    pos: [f32; 3],
    /// Logical E as the file sees it (after G92).
    e: f32,
    abs_xyz: bool,
    abs_e: bool,
    /// mm per file unit (25.4 after G20).
    unit: f32,
    /// Current feed rate in mm/s.
    feed: f32,
    fan: u8,
    kind: Kind,
    /// Explicit layer height / width from `;HEIGHT:` / `;WIDTH:` comments.
    comment_height: Option<f32>,
    comment_width: Option<f32>,
    // Layers from Z.
    layer_z: Option<f32>,
    prev_layer_z: f32,
    z_layer: u32,
    // Layers from comments: move index where each marker was seen.
    markers: Vec<u32>,
    extruded_since_marker: bool,
    filament_retracted: bool,
    klipper_hits: u32,
    rrf_hits: u32,
    flavor_from_comment: Option<Flavor>,
    planner: planner::Settings,
    dwell_pending: f32,
    dwells: Vec<(u32, f32)>,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    filament_area: f32,
}

impl State {
    fn new() -> Self {
        State {
            print: Print::default(),
            line_no: 0,
            pos: [0.0; 3],
            e: 0.0,
            abs_xyz: true,
            abs_e: true,
            unit: 1.0,
            feed: 50.0,
            fan: 0,
            kind: Kind::Unknown,
            comment_height: None,
            comment_width: None,
            layer_z: None,
            prev_layer_z: 0.0,
            z_layer: 0,
            markers: Vec::new(),
            extruded_since_marker: true,
            filament_retracted: false,
            klipper_hits: 0,
            rrf_hits: 0,
            flavor_from_comment: None,
            planner: planner::Settings::default(),
            dwell_pending: 0.0,
            dwells: Vec::new(),
            bounds_min: [f32::MAX; 3],
            bounds_max: [f32::MIN; 3],
            filament_area: std::f32::consts::PI * 0.875 * 0.875,
        }
    }

    fn line(&mut self, raw: &[u8]) {
        let mut s = trim(raw);
        if s.is_empty() {
            return;
        }
        if s[0] == b';' {
            self.comment(trim(&s[1..]));
            return;
        }
        // Optional line number: N123 G1 ...
        if (s[0] == b'N' || s[0] == b'n') && s.len() > 1 && s[1].is_ascii_digit() {
            let mut i = 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
            s = trim(&s[i..]);
            if s.is_empty() {
                return;
            }
        }
        // Cut a trailing comment and checksum.
        let end = s.iter().position(|&b| b == b';').unwrap_or(s.len());
        let (code, tail) = s.split_at(end);
        let code = match code.iter().position(|&b| b == b'*') {
            Some(star) => &code[..star],
            None => code,
        };
        let code = trim(code);
        if code.is_empty() {
            return;
        }

        let letter = code[0].to_ascii_uppercase();
        let classic =
            matches!(letter, b'G' | b'M' | b'T') && code.get(1).is_some_and(|b| b.is_ascii_digit());
        if !classic {
            self.extended(code);
            return;
        }
        let mut i = 1;
        let mut num: u32 = 0;
        while i < code.len() && code[i].is_ascii_digit() {
            num = num.wrapping_mul(10).wrapping_add((code[i] - b'0') as u32);
            i += 1;
        }
        // Sub-codes such as G38.2 are not motion we draw.
        if i < code.len() && code[i] == b'.' {
            return;
        }
        let args = &code[i..];
        match (letter, num) {
            (b'G', 0) | (b'G', 1) => self.linear(args),
            (b'G', 2) => self.arc(args, true),
            (b'G', 3) => self.arc(args, false),
            (b'G', 4) => {
                let p = Params::parse(args);
                if let Some(ms) = p.get(b'P') {
                    self.dwell_pending += ms / 1000.0;
                } else if let Some(sec) = p.get(b'S') {
                    self.dwell_pending += sec;
                }
            }
            // G10 without parameters is a firmware retraction; with
            // parameters it is a RepRapFirmware tool offset command.
            (b'G', 10) if trim(args).is_empty() => {
                self.push_filament_only(-1.0, Kind::Retract);
            }
            (b'G', 11) => self.push_filament_only(1.0, Kind::Unretract),
            (b'G', 20) => self.unit = 25.4,
            (b'G', 21) => self.unit = 1.0,
            (b'G', 28) => {
                let p = Params::parse(args);
                let all = !p.has(b'X') && !p.has(b'Y') && !p.has(b'Z');
                for (axis, l) in [b'X', b'Y', b'Z'].into_iter().enumerate() {
                    if all || p.has(l) {
                        self.pos[axis] = 0.0;
                    }
                }
            }
            (b'G', 90) => self.abs_xyz = true,
            (b'G', 91) => self.abs_xyz = false,
            (b'G', 92) => {
                let p = Params::parse(args);
                for (axis, l) in [b'X', b'Y', b'Z'].into_iter().enumerate() {
                    if let Some(v) = p.get(l) {
                        self.pos[axis] = v * self.unit;
                    }
                }
                if let Some(v) = p.get(b'E') {
                    self.e = v * self.unit;
                }
                if p.count == 0 {
                    self.e = 0.0;
                }
            }
            (b'M', 82) => self.abs_e = true,
            (b'M', 83) => self.abs_e = false,
            (b'M', 104) | (b'M', 109) => {
                let p = Params::parse(args);
                if let Some(t) = p.get(b'S').or(p.get(b'R')) {
                    self.set_nozzle_temp(t);
                }
            }
            (b'M', 140) | (b'M', 190) => {
                let p = Params::parse(args);
                if let Some(t) = p.get(b'S').or(p.get(b'R')) {
                    self.set_bed_temp(t);
                }
            }
            (b'M', 106) => {
                let p = Params::parse(args);
                if p.get(b'P').unwrap_or(0.0) == 0.0 {
                    let s = p.get(b'S').unwrap_or(255.0);
                    // RepRapFirmware accepts 0..1 as well as 0..255.
                    let s = if s > 0.0 && s <= 1.0 && self.rrf_hits > 0 {
                        s * 255.0
                    } else {
                        s
                    };
                    self.fan = s.clamp(0.0, 255.0) as u8;
                }
            }
            (b'M', 107) => self.fan = 0,
            (b'M', 204) => {
                let p = Params::parse(args);
                if let Some(a) = p.get(b'S').or(p.get(b'P')) {
                    self.set_accel(a);
                }
            }
            (b'M', 566) | (b'M', 572) | (b'M', 98) | (b'M', 558) => self.rrf_hits += 1,
            _ => {}
        }
        // Cura writes the type on its own line, but some tools append it.
        if !tail.is_empty() && tail.len() > 6 && tail[1..].starts_with(b"TYPE:") {
            self.comment(&tail[1..]);
        }
    }

    /// Klipper extended commands and macros: `NAME KEY=VALUE ...`.
    fn extended(&mut self, code: &[u8]) {
        let Ok(text) = std::str::from_utf8(code) else {
            return;
        };
        let Some(name) = text.split_ascii_whitespace().next() else {
            return;
        };
        let name = name.to_ascii_uppercase();
        let arg = |key: &str| -> Option<f32> {
            text.split_ascii_whitespace().skip(1).find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                k.eq_ignore_ascii_case(key)
                    .then(|| v.parse().ok())
                    .flatten()
            })
        };
        match name.as_str() {
            "SET_VELOCITY_LIMIT" => {
                self.klipper_hits += 1;
                if let Some(a) = arg("ACCEL") {
                    self.set_accel(a);
                }
                if let Some(v) = arg("SQUARE_CORNER_VELOCITY") {
                    self.planner.square_corner_velocity = v.max(0.0);
                    self.push_planner_change();
                }
            }
            "SET_HEATER_TEMPERATURE" => {
                self.klipper_hits += 1;
                let heater = text
                    .split_ascii_whitespace()
                    .find_map(|kv| {
                        kv.split_once('=')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("HEATER"))
                    })
                    .map(|(_, v)| v.to_ascii_lowercase())
                    .unwrap_or_default();
                if let Some(t) = arg("TARGET") {
                    if heater.starts_with("extruder") {
                        self.set_nozzle_temp(t);
                    } else if heater == "heater_bed" {
                        self.set_bed_temp(t);
                    }
                }
            }
            "START_PRINT" | "PRINT_START" => {
                self.klipper_hits += 1;
                for key in [
                    "EXTRUDER_TEMP",
                    "EXTRUDER",
                    "HOTEND",
                    "HOTEND_TEMP",
                    "NOZZLE_TEMP",
                    "TOOL_TEMP",
                ] {
                    if let Some(t) = arg(key) {
                        self.set_nozzle_temp(t);
                        break;
                    }
                }
                for key in ["BED_TEMP", "BED"] {
                    if let Some(t) = arg(key) {
                        self.set_bed_temp(t);
                        break;
                    }
                }
            }
            "SET_FAN_SPEED"
            | "SET_PRESSURE_ADVANCE"
            | "SET_PRINT_STATS_INFO"
            | "END_PRINT"
            | "PRINT_END"
            | "EXCLUDE_OBJECT_DEFINE"
            | "EXCLUDE_OBJECT_START"
            | "EXCLUDE_OBJECT_END"
            | "BED_MESH_CALIBRATE"
            | "BED_MESH_PROFILE"
            | "SET_GCODE_OFFSET"
            | "TIMELAPSE_TAKE_FRAME"
            | "SET_RETRACTION" => {
                self.klipper_hits += 1;
            }
            _ => {}
        }
    }

    fn comment(&mut self, c: &[u8]) {
        if c.is_empty() {
            return;
        }
        // Fast exits for the bulk of comment lines (thumbnails, settings we
        // do not use): everything we care about is short or has a known start.
        let lower0 = c[0].to_ascii_lowercase();
        if let Some(rest) = strip_prefix_ci(c, b"TYPE:") {
            self.set_kind(kind_from_type(trim(rest)));
            return;
        }
        if let Some(rest) = strip_prefix_ci(c, b"FEATURE:") {
            self.set_kind(kind_from_type(trim(rest)));
            return;
        }
        if let Some(rest) = strip_prefix_ci(c, b"feature ") {
            // Simplify3D: "; feature outer perimeter"
            self.set_kind(kind_from_type(trim(rest)));
            return;
        }
        if c == b"LAYER_CHANGE" || c == b"CHANGE_LAYER" || c.starts_with(b"LAYER:") {
            self.layer_marker();
            return;
        }
        if lower0 == b'l' && c.starts_with(b"layer ") && c.windows(3).any(|w| w == b"Z =") {
            // Simplify3D: "; layer 3, Z = 0.6"
            self.layer_marker();
            return;
        }
        if let Some(rest) = strip_prefix_ci(c, b"HEIGHT:") {
            self.comment_height = parse_f32(trim(rest)).filter(|h| *h > 0.0 && *h < 2.5);
            return;
        }
        if let Some(rest) = strip_prefix_ci(c, b"WIDTH:") {
            self.comment_width = parse_f32(trim(rest)).filter(|w| *w > 0.0 && *w < 2.5);
            return;
        }
        if let Some(rest) = c.strip_prefix(b"TIME:") {
            // Cura: total seconds.
            if let Some(t) = parse_f32(trim(rest)) {
                self.print.meta.slicer_time = Some(t);
            }
            return;
        }
        if let Some(rest) = c.strip_prefix(b"FLAVOR:") {
            self.flavor_from_comment = flavor_from_name(rest);
            return;
        }
        if c.len() > 200 {
            return;
        }
        let Ok(text) = std::str::from_utf8(c) else {
            return;
        };
        let lower = text.to_ascii_lowercase();

        if self.print.meta.slicer.is_none() {
            for name in [
                "PrusaSlicer",
                "OrcaSlicer",
                "BambuStudio",
                "SuperSlicer",
                "Slic3r",
                "Cura_SteamEngine",
                "Simplify3D",
                "ideaMaker",
                "KISSlicer",
                "Kiri:Moto",
                "gcode-cad",
            ] {
                if let Some(at) = lower.find(&name.to_ascii_lowercase()) {
                    let tail = &text[at..];
                    let end = tail
                        .char_indices()
                        .skip(name.len())
                        .find(|(_, ch)| {
                            !(ch.is_ascii_alphanumeric()
                                || matches!(ch, '.' | ' ' | '-' | '+' | '_'))
                        })
                        .map(|(i, _)| i)
                        .unwrap_or(tail.len());
                    let mut found = tail[..end].trim().to_string();
                    if let Some(on) = found.find(" on ") {
                        found.truncate(on);
                    }
                    self.print.meta.slicer = Some(found.replace("Cura_SteamEngine", "Cura"));
                    return;
                }
            }
        }

        if lower.contains("estimated printing time") || lower.starts_with("total estimated time") {
            // PrusaSlicer/Orca: "estimated printing time (normal mode) = 1h 2m 3s"
            // Bambu/Orca header: "model printing time: 1h; total estimated time: 1h 2m"
            if lower.contains("silent") {
                return;
            }
            let value = text.rsplit([':', '=']).next().unwrap_or("");
            if let Some(t) = parse_hms(value) {
                self.print.meta.slicer_time = Some(t);
            }
            return;
        }
        if lower.starts_with("model printing time") {
            if let Some(at) = lower.find("total estimated time") {
                let value = text[at..].rsplit([':', '=']).next().unwrap_or("");
                if let Some(t) = parse_hms(value) {
                    self.print.meta.slicer_time = Some(t);
                }
            }
            return;
        }

        let Some((key, value)) = lower.split_once('=') else {
            return;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "filament_diameter" => {
                if let Some(d) = first_number(value).filter(|d| *d > 0.5 && *d < 5.0) {
                    self.print.meta.filament_diameter = d;
                    self.filament_area = std::f32::consts::PI * d * d * 0.25;
                }
            }
            "filament_density" => {
                if let Some(d) = first_number(value).filter(|d| *d > 0.1 && *d < 20.0) {
                    self.print.meta.filament_density = d;
                }
            }
            "filament_cost" => {
                if let Some(c) = first_number(value).filter(|c| *c > 0.0) {
                    self.print.meta.filament_cost_per_kg = Some(c);
                }
            }
            "printable_area" | "bed_shape" => {
                if let Some(b) = parse_bed(value) {
                    self.print.meta.bed = Some(b);
                }
            }
            "gcode_flavor" => self.flavor_from_comment = flavor_from_name(value.as_bytes()),
            _ => {}
        }
    }

    fn set_kind(&mut self, kind: Kind) {
        self.kind = kind;
        self.print.meta.has_type_comments = true;
        // Width comments belong to the type block they follow.
        self.comment_width = None;
    }

    fn layer_marker(&mut self) {
        self.print.meta.has_layer_comments = true;
        if self.extruded_since_marker || self.markers.is_empty() {
            self.markers.push(self.print.moves.len() as u32);
            self.extruded_since_marker = false;
        }
    }

    fn set_nozzle_temp(&mut self, t: f32) {
        let at = self.print.moves.len() as u32;
        match self.print.nozzle_temps.last_mut() {
            Some(last) if last.0 == at => last.1 = t,
            _ => self.print.nozzle_temps.push((at, t)),
        }
    }

    fn set_bed_temp(&mut self, t: f32) {
        let at = self.print.moves.len() as u32;
        match self.print.bed_temps.last_mut() {
            Some(last) if last.0 == at => last.1 = t,
            _ => self.print.bed_temps.push((at, t)),
        }
    }

    fn set_accel(&mut self, a: f32) {
        if a > 0.0 {
            self.planner.accel = a;
            self.push_planner_change();
        }
    }

    fn push_planner_change(&mut self) {
        let at = self.print.moves.len() as u32;
        self.planner
            .changes
            .push((at, self.planner.accel, self.planner.square_corner_velocity));
    }

    fn linear(&mut self, args: &[u8]) {
        let p = Params::parse(args);
        if let Some(f) = p.get(b'F') {
            if f > 0.0 {
                self.feed = f * self.unit / 60.0;
            }
        }
        let mut target = self.pos;
        for (axis, l) in [b'X', b'Y', b'Z'].into_iter().enumerate() {
            if let Some(v) = p.get(l) {
                let v = v * self.unit;
                target[axis] = if self.abs_xyz { v } else { self.pos[axis] + v };
            }
        }
        let de = match p.get(b'E') {
            Some(v) => {
                let v = v * self.unit;
                if self.abs_e {
                    let d = v - self.e;
                    self.e = v;
                    d
                } else {
                    v
                }
            }
            None => 0.0,
        };
        self.push_move(target, de);
    }

    fn arc(&mut self, args: &[u8], clockwise: bool) {
        let p = Params::parse(args);
        if let Some(f) = p.get(b'F') {
            if f > 0.0 {
                self.feed = f * self.unit / 60.0;
            }
        }
        let mut target = self.pos;
        for (axis, l) in [b'X', b'Y', b'Z'].into_iter().enumerate() {
            if let Some(v) = p.get(l) {
                let v = v * self.unit;
                target[axis] = if self.abs_xyz { v } else { self.pos[axis] + v };
            }
        }
        let de = match p.get(b'E') {
            Some(v) => {
                let v = v * self.unit;
                if self.abs_e {
                    let d = v - self.e;
                    self.e = v;
                    d
                } else {
                    v
                }
            }
            None => 0.0,
        };

        let (sx, sy) = (self.pos[0] as f64, self.pos[1] as f64);
        let (ex, ey) = (target[0] as f64, target[1] as f64);
        // Centre from I/J offsets, or from a radius.
        let centre = if p.has(b'I') || p.has(b'J') {
            let i = (p.get(b'I').unwrap_or(0.0) * self.unit) as f64;
            let j = (p.get(b'J').unwrap_or(0.0) * self.unit) as f64;
            Some((sx + i, sy + j))
        } else if let Some(r) = p.get(b'R') {
            let r = (r * self.unit) as f64;
            let (dx, dy) = (ex - sx, ey - sy);
            let d = (dx * dx + dy * dy).sqrt();
            if d < 1e-9 || r.abs() < d / 2.0 - 1e-6 {
                None
            } else {
                let h = (r * r - d * d / 4.0).max(0.0).sqrt();
                // A positive R takes the short way round, a negative R the long way.
                let sign = if clockwise == (r > 0.0) { -1.0 } else { 1.0 };
                let (mx, my) = ((sx + ex) / 2.0, (sy + ey) / 2.0);
                Some((mx - sign * h * dy / d, my + sign * h * dx / d))
            }
        } else {
            None
        };
        let Some((cx, cy)) = centre else {
            // Malformed arc: draw the chord so nothing goes missing.
            self.push_move(target, de);
            return;
        };

        let radius = ((sx - cx).powi(2) + (sy - cy).powi(2)).sqrt();
        let a0 = (sy - cy).atan2(sx - cx);
        let a1 = (ey - cy).atan2(ex - cx);
        let tau = std::f64::consts::TAU;
        let mut sweep = if clockwise { a0 - a1 } else { a1 - a0 };
        if sweep < 0.0 {
            sweep += tau;
        }
        // Same start and end point means a full circle.
        if sweep < 1e-9 && (sx - ex).abs() < 1e-6 && (sy - ey).abs() < 1e-6 {
            sweep = tau;
        }
        if radius < 1e-6 || sweep < 1e-9 {
            self.push_move(target, de);
            return;
        }
        // Segments so the chord stays within 0.02 mm of the true arc.
        let tol = 0.02f64;
        let step = if radius > tol {
            2.0 * (1.0 - tol / radius).acos()
        } else {
            tau / 8.0
        };
        let n = ((sweep / step).ceil() as usize).clamp(2, 720);
        let z0 = self.pos[2];
        let dir = if clockwise { -1.0 } else { 1.0 };
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let pt = if k == n {
                target
            } else {
                let a = a0 + dir * sweep * t;
                [
                    (cx + radius * a.cos()) as f32,
                    (cy + radius * a.sin()) as f32,
                    z0 + (target[2] - z0) * t as f32,
                ]
            };
            self.push_move(pt, de / n as f32);
        }
    }

    /// Firmware retraction (G10/G11): the length is a firmware setting, so the
    /// amount is nominal and only marks where it happens.
    fn push_filament_only(&mut self, sign: f32, kind: Kind) {
        let m = Move {
            x: self.pos[0],
            y: self.pos[1],
            z: self.pos[2],
            e: sign,
            feed: 35.0,
            line: self.line_no,
            layer: self.z_layer,
            kind,
            fan: self.fan,
            width: 0,
            height: 0,
        };
        self.filament_retracted = sign < 0.0;
        if self.print.moves.is_empty() {
            self.print.start = self.pos;
        }
        self.push(m);
    }

    fn push_move(&mut self, target: [f32; 3], de: f32) {
        let d = [
            target[0] - self.pos[0],
            target[1] - self.pos[1],
            target[2] - self.pos[2],
        ];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let moving = dist > 1e-5;
        if !moving && de.abs() < 1e-7 {
            return;
        }
        let mut m = Move {
            x: target[0],
            y: target[1],
            z: target[2],
            e: de,
            feed: self.feed,
            line: self.line_no,
            layer: self.z_layer,
            kind: Kind::Travel,
            fan: self.fan,
            width: 0,
            height: 0,
        };
        if !moving {
            m.kind = if de < 0.0 {
                Kind::Retract
            } else {
                Kind::Unretract
            };
            self.filament_retracted = de < 0.0;
        } else if de > 1e-7 && (d[0].abs() > 1e-6 || d[1].abs() > 1e-6) {
            // An extrusion. Decide the layer from its Z.
            let z = target[2];
            match self.layer_z {
                None => {
                    self.layer_z = Some(z);
                    self.prev_layer_z = 0.0;
                }
                Some(lz) if (z - lz).abs() > LAYER_Z_EPS => {
                    self.prev_layer_z = lz;
                    self.layer_z = Some(z);
                    self.z_layer += 1;
                    m.layer = self.z_layer;
                }
                _ => {}
            }
            self.extruded_since_marker = true;
            self.filament_retracted = false;
            m.kind = self.kind;

            let mut h = self
                .comment_height
                .unwrap_or(self.layer_z.unwrap_or(z) - self.prev_layer_z);
            if !(0.02..=1.5).contains(&h) {
                h = 0.2;
            }
            let w = match self.comment_width {
                Some(w) => w,
                None => {
                    // Slic3r's rounded-rectangle model of an extrusion.
                    let area = de * self.filament_area / dist;
                    area / h + h * (1.0 - std::f32::consts::FRAC_PI_4)
                }
            };
            m.height = (h * 100.0).round().clamp(1.0, 255.0) as u8;
            m.width = (w * 100.0).round().clamp(5.0, 255.0) as u8;
            #[allow(clippy::needless_range_loop)]
            for a in 0..3 {
                let lo = target[a].min(self.pos[a]);
                let hi = target[a].max(self.pos[a]);
                self.bounds_min[a] = self.bounds_min[a].min(lo);
                self.bounds_max[a] = self.bounds_max[a].max(hi);
            }
        }
        if self.print.moves.is_empty() {
            self.print.start = self.pos;
        }
        self.pos = target;
        self.push(m);
    }

    fn push(&mut self, m: Move) {
        if self.dwell_pending > 0.0 {
            self.dwells
                .push((self.print.moves.len() as u32, self.dwell_pending));
            self.dwell_pending = 0.0;
        }
        self.print.moves.push(m);
    }

    fn finish(mut self) -> Print {
        let mut print = std::mem::take(&mut self.print);
        let n = print.moves.len();

        print.meta.flavor = self
            .flavor_from_comment
            .unwrap_or(if self.klipper_hits > 0 {
                Flavor::Klipper
            } else if self.rrf_hits > 0 {
                Flavor::RepRapFirmware
            } else {
                Flavor::Marlin
            });

        // Layers: comment markers win when the file has them.
        if print.meta.has_layer_comments && !self.markers.is_empty() {
            let mut layer = 0u32;
            let mut next = 1usize;
            for (i, m) in print.moves.iter_mut().enumerate() {
                while next < self.markers.len() && self.markers[next] as usize <= i {
                    layer += 1;
                    next += 1;
                }
                m.layer = layer;
            }
        }

        if !print.meta.has_type_comments {
            guess::guess_kinds(&mut print);
        }

        print.times = planner::move_times(&print, &self.planner);
        for &(at, secs) in &self.dwells {
            if let Some(t) = print.times.get_mut(at as usize) {
                *t += secs;
            }
        }

        // Layer table and totals.
        let layer_count = print
            .moves
            .last()
            .map(|m| m.layer as usize + 1)
            .unwrap_or(0);
        let mut layers = vec![Layer::default(); layer_count];
        let mut seen = vec![false; layer_count];
        let mut stats = crate::Stats::default();
        let area = print.filament_area();
        let mut prev = print.start;
        for i in 0..n {
            let m = print.moves[i];
            let t = print.times[i];
            let l = &mut layers[m.layer as usize];
            if !seen[m.layer as usize] {
                seen[m.layer as usize] = true;
                l.first = i as u32;
                l.z = m.z;
            }
            l.end = i as u32 + 1;
            l.time += t;
            let len = ((m.x - prev[0]).powi(2) + (m.y - prev[1]).powi(2) + (m.z - prev[2]).powi(2))
                .sqrt();
            let ks = &mut stats.per_kind[m.kind as usize];
            ks.time += t;
            ks.moves += 1;
            stats.time += t as f64;
            if m.kind.is_extrusion() {
                l.z = m.z;
                ks.filament_mm += m.e;
                stats.filament_mm += m.e as f64;
                stats.max_feed = stats.max_feed.max(m.feed);
                if len > 0.05 {
                    stats.max_flow = stats.max_flow.max(m.e * area / len * m.feed);
                }
            } else if m.kind == Kind::Travel {
                stats.travel_mm += len as f64;
            } else if m.kind == Kind::Retract {
                stats.retractions += 1;
            }
            prev = m.pos();
        }
        // A layer with no moves of its own (possible with comment markers)
        // takes its neighbour's range so indices stay valid.
        let mut last_end = 0u32;
        for (l, seen) in layers.iter_mut().zip(&seen) {
            if !seen {
                l.first = last_end;
                l.end = last_end;
            }
            last_end = l.end;
        }
        if self.bounds_min[0] <= self.bounds_max[0] {
            stats.bounds = Some((self.bounds_min, self.bounds_max));
        }
        print.layers = layers;
        // The part alone: lines that are part of it, from where each
        // began (the end of the move before) to where it ended.
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let mut before: Option<[f32; 3]> = None;
        for m in &print.moves {
            let end = [m.x, m.y, m.z];
            let of_part = matches!(
                m.kind,
                Kind::OuterWall | Kind::InnerWall | Kind::Wall | Kind::Infill | Kind::SolidInfill | Kind::TopSurface | Kind::Bridge | Kind::GapFill | Kind::Ironing
            );
            if of_part && m.e > 0.0 {
                // (A line is as wide as it is laid: half of that lies
                // outside its middle, to either side.)
                let half = m.width as f32 / 200.0;
                for p in [before.unwrap_or(end), end] {
                    for a in 0..3 {
                        let out = if a < 2 { half } else { 0.0 };
                        lo[a] = lo[a].min(p[a] - out);
                        hi[a] = hi[a].max(p[a] + out);
                    }
                }
            }
            before = Some(end);
        }
        if lo[0] <= hi[0] {
            stats.part_bounds = Some((lo, hi));
        }
        print.stats = stats;
        print
    }
}

fn flavor_from_name(name: &[u8]) -> Option<Flavor> {
    let s = String::from_utf8_lossy(name).to_ascii_lowercase();
    if s.contains("klipper") {
        Some(Flavor::Klipper)
    } else if s.contains("reprap") && s.contains("firmware") || s.contains("rrf") {
        Some(Flavor::RepRapFirmware)
    } else if s.contains("marlin") {
        Some(Flavor::Marlin)
    } else {
        None
    }
}

fn trim(mut s: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = s {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let [rest @ .., last] = s {
        if last.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn strip_prefix_ci<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    (s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix))
        .then(|| &s[prefix.len()..])
}

fn parse_f32(s: &[u8]) -> Option<f32> {
    fast_float2::parse_partial::<f32, _>(s).ok().map(|(v, _)| v)
}

/// Letter parameters of one classic G-code command (`X1.2 Y3 E0.04 F1800`).
struct Params {
    values: [f32; 26],
    present: u32,
    count: u32,
}

impl Params {
    fn parse(mut s: &[u8]) -> Params {
        let mut p = Params {
            values: [0.0; 26],
            present: 0,
            count: 0,
        };
        loop {
            while let [first, rest @ ..] = s {
                if first.is_ascii_whitespace() {
                    s = rest;
                } else {
                    break;
                }
            }
            let Some((&letter, rest)) = s.split_first() else {
                break;
            };
            if !letter.is_ascii_alphabetic() {
                // Unknown character: skip it rather than give up on the line.
                s = rest;
                continue;
            }
            let idx = (letter.to_ascii_uppercase() - b'A') as usize;
            match fast_float2::parse_partial::<f32, _>(rest) {
                Ok((v, used)) if used > 0 => {
                    p.values[idx] = v;
                    p.present |= 1 << idx;
                    p.count += 1;
                    s = &rest[used..];
                }
                _ => {
                    // A bare flag such as the X in "G28 X".
                    p.present |= 1 << idx;
                    p.count += 1;
                    s = rest;
                }
            }
        }
        p
    }

    fn has(&self, letter: u8) -> bool {
        self.present & (1 << (letter - b'A')) != 0
    }

    fn get(&self, letter: u8) -> Option<f32> {
        self.has(letter)
            .then(|| self.values[(letter - b'A') as usize])
    }
}
