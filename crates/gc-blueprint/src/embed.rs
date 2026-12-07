//! The blueprint travels inside the G-code as comment lines, so one file
//! holds both what is printed and the drawing it came from.

use crate::Blueprint;

const TAG: &str = "; gcode-cad-blueprint: ";
const CHUNK: usize = 160;

/// Comment lines to append to a G-code file.
pub fn embed(blueprint: &Blueprint) -> String {
    let json = serde_json::to_string(blueprint).expect("a blueprint is plain data");
    let mut out = String::from("; gcode-cad-blueprint-begin\n");
    let bytes = json.as_bytes();
    for chunk in bytes.chunks(CHUNK) {
        out.push_str(TAG);
        // JSON of numbers and names is ASCII, so any split is a valid one.
        out.push_str(std::str::from_utf8(chunk).expect("ascii json"));
        out.push('\n');
    }
    out.push_str("; gcode-cad-blueprint-end\n");
    out
}

/// The blueprint stored in a G-code file, if it has one. The last one wins.
pub fn extract(text: &[u8]) -> Option<Blueprint> {
    let text = String::from_utf8_lossy(text);
    let mut json = String::new();
    let mut found = None;
    for line in text.lines() {
        let line = line.trim_end();
        if line == "; gcode-cad-blueprint-begin" {
            json.clear();
        } else if let Some(part) = line.strip_prefix(TAG) {
            json.push_str(part);
        } else if line == "; gcode-cad-blueprint-end" {
            if let Ok(mut bp) = serde_json::from_str::<Blueprint>(&json) {
                bp.sanitize();
                found = Some(bp);
            }
        }
    }
    found
}

/// The text without any stored blueprint.
pub fn strip(text: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with("; gcode-cad-blueprint"))
        .flat_map(|l| [l, "\n"])
        .collect()
}
