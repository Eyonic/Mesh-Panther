//! The model travels inside the G-code as comment lines, so one file holds
//! both what is printed and the design it came from.

use crate::Model;

const BEGIN: &str = "; gcode-cad-model-begin";
const END: &str = "; gcode-cad-model-end";
const TAG: &str = "; gcode-cad-model: ";
const CHUNK: usize = 160;

/// Comment lines to append to a G-code file.
pub fn embed(model: &Model) -> String {
    let json = serde_json::to_string(model).expect("a model is plain data");
    let mut out = format!("{BEGIN}\n");
    let chars: Vec<char> = json.chars().collect();
    for chunk in chars.chunks(CHUNK) {
        out.push_str(TAG);
        out.extend(chunk);
        out.push('\n');
    }
    out.push_str(END);
    out.push('\n');
    out
}

/// The model stored in a G-code file, if it has one. The last one wins.
pub fn extract(text: &[u8]) -> Option<Model> {
    let text = String::from_utf8_lossy(text);
    let mut json = String::new();
    let mut found = None;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line == BEGIN {
            json.clear();
        } else if let Some(part) = line.strip_prefix(TAG) {
            json.push_str(part);
        } else if line == END {
            if let Ok(model) = serde_json::from_str::<Model>(&json) {
                found = Some(model);
            }
        }
    }
    found
}

/// The text without any stored model.
pub fn strip(text: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with("; gcode-cad-model"))
        .flat_map(|l| [l, "\n"])
        .collect()
}
