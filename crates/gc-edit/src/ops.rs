//! The edits themselves.

use gc_gcode::Flavor;

use crate::line::{key_value, line_count, num, Line};
use crate::LineRange;

const TAG: &str = "; gcode-cad:";

/// Modal machine state, followed line by line through the original text.
struct Modal {
    abs_xyz: bool,
    abs_e: bool,
    pos: [f64; 3],
    pos_known: [bool; 3],
    /// Logical E in the original file.
    e: f64,
    /// Last feed rate (mm/min) set on a move.
    feed: Option<f64>,
}

/// What one line does, in original coordinates.
struct Motion {
    from: [f64; 3],
    to: [f64; 3],
    /// Filament fed by this line.
    de: f64,
    has_e: bool,
    /// The line moves in X, Y or Z.
    moves: bool,
    /// The line names X or Y.
    names_xy: bool,
}

impl Modal {
    fn new() -> Self {
        Modal {
            abs_xyz: true,
            abs_e: true,
            pos: [0.0; 3],
            pos_known: [false; 3],
            e: 0.0,
            feed: None,
        }
    }

    /// Update the state for a line; returns its motion if it is G0..G3.
    fn step(&mut self, line: &Line) -> Option<Motion> {
        let (letter, number) = line.command()?;
        match (letter, number) {
            (b'G', 0..=3) => {
                let from = self.pos;
                let mut to = self.pos;
                let mut moves = false;
                let mut names_xy = false;
                let mut de = 0.0;
                let mut has_e = false;
                for p in line.params() {
                    let Some(v) = p.value else { continue };
                    match p.letter {
                        b'X' | b'Y' | b'Z' => {
                            let axis = (p.letter - b'X') as usize;
                            to[axis] = if self.abs_xyz { v } else { self.pos[axis] + v };
                            self.pos_known[axis] = self.pos_known[axis] || self.abs_xyz;
                            moves = true;
                            names_xy |= axis < 2;
                        }
                        b'E' => {
                            has_e = true;
                            de = if self.abs_e { v - self.e } else { v };
                            if self.abs_e {
                                self.e = v;
                            }
                        }
                        b'F' => self.feed = Some(v),
                        _ => {}
                    }
                }
                self.pos = to;
                Some(Motion {
                    from,
                    to,
                    de,
                    has_e,
                    moves,
                    names_xy,
                })
            }
            (b'G', 90) => {
                self.abs_xyz = true;
                None
            }
            (b'G', 91) => {
                self.abs_xyz = false;
                None
            }
            (b'M', 82) => {
                self.abs_e = true;
                None
            }
            (b'M', 83) => {
                self.abs_e = false;
                None
            }
            (b'G', 92) => {
                let params = line.params();
                if params.is_empty() {
                    self.e = 0.0;
                }
                for p in params {
                    let Some(v) = p.value else { continue };
                    match p.letter {
                        b'X' | b'Y' | b'Z' => {
                            self.pos[(p.letter - b'X') as usize] = v;
                        }
                        b'E' => self.e = v,
                        _ => {}
                    }
                }
                None
            }
            (b'G', 28) => {
                let params = line.params();
                let all = !params
                    .iter()
                    .any(|p| matches!(p.letter, b'X' | b'Y' | b'Z'));
                for (axis, l) in [b'X', b'Y', b'Z'].into_iter().enumerate() {
                    if all || params.iter().any(|p| p.letter == l) {
                        self.pos[axis] = 0.0;
                        self.pos_known[axis] = true;
                    }
                }
                None
            }
            _ => None,
        }
    }
}

/// Keeps a rewritten absolute E in step with the original one.
struct EScale {
    /// Rewritten logical E.
    new_e: f64,
    changed: bool,
}

impl EScale {
    fn new() -> Self {
        EScale {
            new_e: 0.0,
            changed: false,
        }
    }

    /// Call for every line after `Modal::step`. Returns the E text to write
    /// when the line's E value has to change.
    fn apply(
        &mut self,
        line: &Line,
        modal: &Modal,
        motion: Option<&Motion>,
        factor: Option<f64>,
    ) -> Option<String> {
        match (line.command(), motion) {
            (Some((b'G', 92)), _) => {
                // A reset brings both counters back together.
                self.new_e = modal.e;
                None
            }
            (_, Some(m)) if m.has_e => {
                let scaled = match factor {
                    Some(k) if m.de > 0.0 && m.moves => m.de * k,
                    _ => m.de,
                };
                let was_scaled = scaled != m.de;
                self.changed |= was_scaled;
                if modal.abs_e {
                    self.new_e += scaled;
                    ((self.new_e - modal.e).abs() > 1e-7 || was_scaled).then(|| num(self.new_e, 5))
                } else {
                    was_scaled.then(|| num(scaled, 5))
                }
            }
            _ => None,
        }
    }

    /// A `G92` line to append when an edited stretch ends while the
    /// rewritten absolute E differs from what the rest of the file expects.
    fn resync(&mut self, modal: &Modal) -> Option<Vec<u8>> {
        if modal.abs_e && (self.new_e - modal.e).abs() > 1e-7 {
            self.new_e = modal.e;
            Some(format!("G92 E{} {TAG} keep E in step\n", num(modal.e, 5)).into_bytes())
        } else {
            None
        }
    }
}

fn raw<'a>(text: &'a [u8], starts: &[usize], i: usize) -> &'a [u8] {
    &text[starts[i]..starts[i + 1]]
}

/// Make sure the text so far ends with a newline before more is appended.
fn end_line(out: &mut Vec<u8>) {
    if out.last().is_some_and(|b| *b != b'\n') {
        out.push(b'\n');
    }
}

// ---------------------------------------------------------------------------
// Move / rotate / scale on the bed
// ---------------------------------------------------------------------------

/// A change of position on the bed: scale and rotate around `pivot`, then
/// shift by `(dx, dy)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub dx: f64,
    pub dy: f64,
    /// Counter-clockwise, in degrees.
    pub rotate_deg: f64,
    pub scale: f64,
    pub pivot: [f64; 2],
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            dx: 0.0,
            dy: 0.0,
            rotate_deg: 0.0,
            scale: 1.0,
            pivot: [0.0, 0.0],
        }
    }
}

impl Transform {
    pub fn is_identity(&self) -> bool {
        self.dx == 0.0
            && self.dy == 0.0
            && self.rotate_deg.rem_euclid(360.0) == 0.0
            && self.scale == 1.0
    }

    fn rotates(&self) -> bool {
        self.rotate_deg.rem_euclid(360.0) != 0.0
    }

    fn vector(&self, x: f64, y: f64) -> (f64, f64) {
        let (s, c) = self.rotate_deg.to_radians().sin_cos();
        // Exact results for quarter turns.
        let (s, c) = match self.rotate_deg.rem_euclid(360.0) {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            _ => (s, c),
        };
        ((x * c - y * s) * self.scale, (x * s + y * c) * self.scale)
    }

    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        let (vx, vy) = self.vector(x - self.pivot[0], y - self.pivot[1]);
        (vx + self.pivot[0] + self.dx, vy + self.pivot[1] + self.dy)
    }
}

/// Move, rotate and scale every move in `body` (the print without its start
/// and end G-code). `start_pos` is where the nozzle is when the body begins.
///
/// Scaling stretches the paths in X and Y and feeds proportionally more
/// filament, so line width stays the same while the spacing between lines
/// changes: fine for a few percent, not a substitute for re-slicing.
pub fn transform_xy(
    text: &[u8],
    starts: &[usize],
    body: LineRange,
    start_pos: [f64; 2],
    t: &Transform,
) -> Vec<u8> {
    let lines = line_count(starts);
    let mut out = Vec::with_capacity(text.len() + text.len() / 16);
    let mut modal = Modal::new();
    let mut escale = EScale::new();
    let e_factor = (t.scale != 1.0).then_some(t.scale);
    for i in 0..lines {
        let bytes = raw(text, starts, i);
        let line = Line::parse(bytes);
        if i == body.start {
            // Until the body names a coordinate, the nozzle is where the
            // start G-code left it.
            #[allow(clippy::needless_range_loop)]
            for axis in 0..2 {
                if !modal.pos_known[axis] {
                    modal.pos[axis] = start_pos[axis];
                }
            }
        }
        if i == body.end {
            end_line(&mut out);
            if let Some(g92) = escale.resync(&modal) {
                out.extend_from_slice(&g92);
            }
        }
        let in_body = body.contains(&i);
        let was_abs = modal.abs_xyz;
        let motion = modal.step(&line);
        let e_text = escale.apply(
            &line,
            &modal,
            motion.as_ref(),
            if in_body { e_factor } else { None },
        );

        if !in_body {
            // Klipper object outlines live outside the body but must follow it.
            if line.word() == "EXCLUDE_OBJECT_DEFINE" {
                out.extend_from_slice(&transform_object_define(&line, t));
            } else if let Some(e) = e_text {
                out.extend_from_slice(&line.rewrite(&[(b'E', e)], &[]));
            } else {
                out.extend_from_slice(bytes);
            }
            continue;
        }
        if line.word() == "EXCLUDE_OBJECT_DEFINE" {
            out.extend_from_slice(&transform_object_define(&line, t));
            continue;
        }
        let Some(m) = motion else {
            out.extend_from_slice(bytes);
            continue;
        };

        let mut replace: Vec<(u8, String)> = Vec::new();
        let mut append: Vec<(u8, String)> = Vec::new();
        if let Some(e) = e_text {
            replace.push((b'E', e));
        }
        if m.names_xy {
            let (nx, ny) = if was_abs {
                t.point(m.to[0], m.to[1])
            } else {
                t.vector(m.to[0] - m.from[0], m.to[1] - m.from[1])
            };
            let params = line.params();
            let has = |l: u8| params.iter().any(|p| p.letter == l);
            for (letter, value) in [(b'X', nx), (b'Y', ny)] {
                if has(letter) {
                    replace.push((letter, num(value, 3)));
                } else if t.rotates() {
                    // A move along one axis becomes a diagonal when rotated.
                    append.push((letter, num(value, 3)));
                }
            }
            // Arc centre offsets turn and scale with the print.
            if matches!(line.command(), Some((b'G', 2 | 3))) {
                let i_off = line.get(b'I');
                let j_off = line.get(b'J');
                if i_off.is_some() || j_off.is_some() {
                    let (ni, nj) = t.vector(i_off.unwrap_or(0.0), j_off.unwrap_or(0.0));
                    for (letter, present, value) in
                        [(b'I', i_off.is_some(), ni), (b'J', j_off.is_some(), nj)]
                    {
                        if present {
                            replace.push((letter, num(value, 3)));
                        } else if t.rotates() {
                            append.push((letter, num(value, 3)));
                        }
                    }
                }
                if let Some(r) = line.get(b'R') {
                    replace.push((b'R', num(r * t.scale, 3)));
                }
            }
        }
        if replace.is_empty() && append.is_empty() {
            out.extend_from_slice(bytes);
        } else {
            out.extend_from_slice(&line.rewrite(&replace, &append));
        }
    }
    if body.end >= lines {
        end_line(&mut out);
        if let Some(g92) = escale.resync(&modal) {
            out.extend_from_slice(&g92);
        }
    }
    out
}

/// `EXCLUDE_OBJECT_DEFINE NAME=a CENTER=x,y POLYGON=[[x,y],[x,y],...]`
fn transform_object_define(line: &Line, t: &Transform) -> Vec<u8> {
    let mut code = line.code.to_vec();
    for key in ["POLYGON", "CENTER"] {
        let Some((span, value)) = key_value(&code, key) else {
            continue;
        };
        // Rewrite every x,y number pair, keeping the punctuation.
        let bytes = value.as_bytes();
        let mut numbers: Vec<(std::ops::Range<usize>, f64)> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() || bytes[i] == b'-' || bytes[i] == b'.' {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if let Ok(v) = value[start..i].parse::<f64>() {
                    numbers.push((start..i, v));
                }
            } else {
                i += 1;
            }
        }
        if !numbers.len().is_multiple_of(2) {
            continue;
        }
        let mut rebuilt = String::new();
        let mut at = 0;
        for pair in numbers.chunks(2) {
            let (x, y) = t.point(pair[0].1, pair[1].1);
            rebuilt.push_str(&value[at..pair[0].0.start]);
            rebuilt.push_str(&num(x, 3));
            rebuilt.push_str(&value[pair[0].0.end..pair[1].0.start]);
            rebuilt.push_str(&num(y, 3));
            at = pair[1].0.end;
        }
        rebuilt.push_str(&value[at..]);
        code.splice(span, rebuilt.into_bytes());
    }
    let mut out = line.indent.to_vec();
    out.extend_from_slice(&code);
    out.extend_from_slice(line.tail);
    out
}

// ---------------------------------------------------------------------------
// Speed and flow
// ---------------------------------------------------------------------------

/// Multiply the feed rate of every move in `range` by `factor`.
pub fn scale_speed(text: &[u8], starts: &[usize], range: LineRange, factor: f64) -> Vec<u8> {
    let lines = line_count(starts);
    let mut out = Vec::with_capacity(text.len() + 128);
    let mut modal = Modal::new();
    for i in 0..lines {
        let bytes = raw(text, starts, i);
        let line = Line::parse(bytes);
        if i == range.start && i > 0 {
            // Moves without their own F keep using the feed set earlier.
            if let Some(f) = modal.feed {
                end_line(&mut out);
                out.extend_from_slice(
                    format!(
                        "G1 F{} {TAG} speed {}%\n",
                        num(f * factor, 1),
                        num(factor * 100.0, 1)
                    )
                    .as_bytes(),
                );
            }
        }
        if i == range.end && range.end > range.start {
            if let Some(f) = modal.feed {
                end_line(&mut out);
                out.extend_from_slice(
                    format!("G1 F{} {TAG} speed back to normal\n", num(f, 1)).as_bytes(),
                );
            }
        }
        let motion = modal.step(&line);
        match (motion, line.get(b'F')) {
            // Retraction lines (E only) keep their own speed; moves and
            // bare "G1 F..." lines are scaled.
            (Some(m), Some(f)) if range.contains(&i) && (m.moves || !m.has_e) => {
                out.extend_from_slice(&line.rewrite(&[(b'F', num(f * factor, 1))], &[]));
            }
            _ => out.extend_from_slice(bytes),
        }
    }
    out
}

/// Multiply the filament fed by every extruding move in `range` by `factor`.
/// Retractions are left alone.
pub fn scale_flow(text: &[u8], starts: &[usize], range: LineRange, factor: f64) -> Vec<u8> {
    let lines = line_count(starts);
    let mut out = Vec::with_capacity(text.len() + text.len() / 32);
    let mut modal = Modal::new();
    let mut escale = EScale::new();
    for i in 0..lines {
        let bytes = raw(text, starts, i);
        let line = Line::parse(bytes);
        if i == range.end && range.end > range.start {
            end_line(&mut out);
            if let Some(g92) = escale.resync(&modal) {
                out.extend_from_slice(&g92);
            }
        }
        let motion = modal.step(&line);
        let factor = range.contains(&i).then_some(factor);
        match escale.apply(&line, &modal, motion.as_ref(), factor) {
            Some(e) => out.extend_from_slice(&line.rewrite(&[(b'E', e)], &[])),
            None => out.extend_from_slice(bytes),
        }
    }
    if range.end >= lines {
        end_line(&mut out);
        if let Some(g92) = escale.resync(&modal) {
            out.extend_from_slice(&g92);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Temperature and fan
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heater {
    Nozzle,
    Bed,
}

impl Heater {
    fn set_code(self) -> u32 {
        match self {
            Heater::Nozzle => 104,
            Heater::Bed => 140,
        }
    }

    fn is_command(self, number: u32) -> bool {
        match self {
            Heater::Nozzle => matches!(number, 104 | 109),
            Heater::Bed => matches!(number, 140 | 190),
        }
    }

    fn macro_keys(self) -> &'static [&'static str] {
        match self {
            Heater::Nozzle => &[
                "EXTRUDER_TEMP",
                "EXTRUDER",
                "HOTEND_TEMP",
                "HOTEND",
                "NOZZLE_TEMP",
                "TOOL_TEMP",
            ],
            Heater::Bed => &["BED_TEMP", "BED"],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Heater::Nozzle => "nozzle",
            Heater::Bed => "bed",
        }
    }
}

/// Set a heater's target to `celsius` for the lines in `range`: every
/// command there that sets a temperature above zero gets the new value.
/// When the range starts or ends inside the file, a command is inserted to
/// switch to the new temperature and back to the old one.
///
/// Returns an error when there is nothing to change.
pub fn set_temperature(
    text: &[u8],
    starts: &[usize],
    range: LineRange,
    heater: Heater,
    celsius: f64,
) -> Result<Vec<u8>, String> {
    let lines = line_count(starts);
    let whole_file = range.start == 0 && range.end >= lines;
    let mut out = Vec::with_capacity(text.len() + 128);
    let mut current: Option<f64> = None; // target in the original file
    let mut changed = 0usize;
    let value = num(celsius, 1);
    for i in 0..lines {
        let bytes = raw(text, starts, i);
        let line = Line::parse(bytes);
        if i == range.start && !whole_file && current.is_some() {
            end_line(&mut out);
            out.extend_from_slice(
                format!(
                    "M{} S{value} {TAG} {} temperature\n",
                    heater.set_code(),
                    heater.label()
                )
                .as_bytes(),
            );
            changed += 1;
        }
        if i == range.end && range.end > range.start {
            if let Some(old) = current.filter(|old| *old > 0.0 && (*old - celsius).abs() > 1e-6) {
                end_line(&mut out);
                out.extend_from_slice(
                    format!(
                        "M{} S{} {TAG} {} temperature back\n",
                        heater.set_code(),
                        num(old, 1),
                        heater.label()
                    )
                    .as_bytes(),
                );
            }
        }
        let inside = range.contains(&i);

        // Classic M104 / M109 / M140 / M190.
        if let Some((b'M', number)) = line.command() {
            if heater.is_command(number) {
                let letter = if line.get(b'S').is_some() { b'S' } else { b'R' };
                if let Some(old) = line.get(letter) {
                    current = Some(old);
                    if inside && old > 0.0 {
                        out.extend_from_slice(&line.rewrite(&[(letter, value.clone())], &[]));
                        changed += 1;
                        continue;
                    }
                }
            }
            out.extend_from_slice(bytes);
            continue;
        }

        // Klipper macros and SET_HEATER_TEMPERATURE.
        let word = line.word();
        let mut span = None;
        if word == "START_PRINT" || word == "PRINT_START" {
            span = heater
                .macro_keys()
                .iter()
                .find_map(|k| key_value(line.code, k));
        } else if word == "SET_HEATER_TEMPERATURE" {
            let name = key_value(line.code, "HEATER")
                .map(|(_, v)| v.to_ascii_lowercase())
                .unwrap_or_default();
            let ours = match heater {
                Heater::Nozzle => name.starts_with("extruder"),
                Heater::Bed => name == "heater_bed",
            };
            if ours {
                span = key_value(line.code, "TARGET");
            }
        }
        match span {
            Some((span, old)) => {
                let old: Option<f64> = old.parse().ok();
                current = old.or(current);
                if inside && old.is_some_and(|o| o > 0.0) {
                    let mut code = line.code.to_vec();
                    code.splice(span, value.bytes());
                    out.extend_from_slice(line.indent);
                    out.extend_from_slice(&code);
                    out.extend_from_slice(line.tail);
                    changed += 1;
                } else {
                    out.extend_from_slice(bytes);
                }
            }
            None => out.extend_from_slice(bytes),
        }
    }
    if changed == 0 {
        return Err(format!(
            "this file never sets the {} temperature, so there is nothing to change",
            heater.label()
        ));
    }
    Ok(out)
}

/// Run the part-cooling fan at `percent` for the lines in `range`. Fan
/// commands inside the range are changed to the new value; the fan goes
/// back to what the file wanted when the range ends.
pub fn set_fan(text: &[u8], starts: &[usize], range: LineRange, percent: f64) -> Vec<u8> {
    let lines = line_count(starts);
    let s_value = (percent.clamp(0.0, 100.0) * 2.55).round();
    let command = |s: f64, note: &str| {
        if s <= 0.0 {
            format!("M107 {TAG} {note}\n").into_bytes()
        } else {
            format!("M106 S{} {TAG} {note}\n", num(s, 2)).into_bytes()
        }
    };
    let mut out = Vec::with_capacity(text.len() + 128);
    let mut current = 0.0f64; // fan in the original file, 0..=255
    for i in 0..lines {
        let bytes = raw(text, starts, i);
        let line = Line::parse(bytes);
        if i == range.start {
            end_line(&mut out);
            out.extend_from_slice(&command(s_value, &format!("fan {}%", num(percent, 0))));
        }
        if i == range.end && range.end > range.start {
            end_line(&mut out);
            out.extend_from_slice(&command(current, "fan back"));
        }
        let fan_line = match line.command() {
            Some((b'M', 106)) if line.get(b'P').unwrap_or(0.0) == 0.0 => {
                current = line.get(b'S').unwrap_or(255.0);
                true
            }
            Some((b'M', 107)) => {
                current = 0.0;
                true
            }
            _ => false,
        };
        if fan_line && range.contains(&i) {
            // The original command is kept as a comment so it can be read back.
            let original = String::from_utf8_lossy(line.code).into_owned();
            out.extend_from_slice(line.indent);
            out.extend_from_slice(&command(s_value, &format!("was {original}")));
        } else {
            out.extend_from_slice(bytes);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Insertions and plain line edits
// ---------------------------------------------------------------------------

pub fn pause_command(flavor: Flavor) -> &'static str {
    match flavor {
        Flavor::Klipper => "PAUSE",
        Flavor::Marlin => "M0",
        Flavor::RepRapFirmware => "M226",
    }
}

pub fn filament_change_command(_flavor: Flavor) -> &'static str {
    "M600"
}

/// Insert `body` before line `at`, wrapped in marker comments so the app
/// can list it and take it out again.
pub fn insert_block(text: &[u8], starts: &[usize], at: usize, label: &str, body: &str) -> Vec<u8> {
    let at = at.min(line_count(starts));
    let split = starts.get(at).copied().unwrap_or(text.len());
    let mut out = Vec::with_capacity(text.len() + body.len() + 64);
    out.extend_from_slice(&text[..split]);
    end_line(&mut out);
    out.extend_from_slice(format!("{TAG} begin {label}\n").as_bytes());
    for line in body.lines() {
        out.extend_from_slice(line.trim_end().as_bytes());
        out.push(b'\n');
    }
    out.extend_from_slice(format!("{TAG} end\n").as_bytes());
    out.extend_from_slice(&text[split..]);
    out
}

/// A block added by [`insert_block`].
#[derive(Clone, Debug, PartialEq)]
pub struct Insertion {
    /// All lines of the block, markers included.
    pub lines: LineRange,
    pub label: String,
    pub body: String,
}

pub fn list_insertions(text: &[u8], starts: &[usize]) -> Vec<Insertion> {
    let begin = format!("{TAG} begin ");
    let end = format!("{TAG} end");
    let mut found = Vec::new();
    let mut open: Option<(usize, String, String)> = None;
    for i in 0..line_count(starts) {
        let bytes = raw(text, starts, i);
        // Cheap test first: almost no line is a marker.
        if !bytes.starts_with(b"; gcode-cad:") {
            if let Some((_, _, body)) = &mut open {
                body.push_str(String::from_utf8_lossy(bytes).trim_end_matches(['\r', '\n']));
                body.push('\n');
            }
            continue;
        }
        let s = String::from_utf8_lossy(bytes);
        let s = s.trim_end();
        if let Some(label) = s.strip_prefix(&begin) {
            open = Some((i, label.to_string(), String::new()));
        } else if s == end {
            if let Some((start, label, body)) = open.take() {
                found.push(Insertion {
                    lines: start..i + 1,
                    label,
                    body,
                });
            }
        }
    }
    found
}

/// Replace lines `range` with `replacement` (any number of lines).
pub fn replace_lines(
    text: &[u8],
    starts: &[usize],
    range: LineRange,
    replacement: &str,
) -> Vec<u8> {
    let lines = line_count(starts);
    let start = starts[range.start.min(lines)];
    let end = starts[range.end.clamp(range.start.min(lines), lines)];
    let mut out = Vec::with_capacity(text.len() + replacement.len());
    out.extend_from_slice(&text[..start]);
    if !replacement.is_empty() {
        end_line(&mut out);
        out.extend_from_slice(replacement.as_bytes());
        if end < text.len() {
            end_line(&mut out);
        }
    }
    out.extend_from_slice(&text[end..]);
    out
}

pub fn remove_lines(text: &[u8], starts: &[usize], range: LineRange) -> Vec<u8> {
    replace_lines(text, starts, range, "")
}
