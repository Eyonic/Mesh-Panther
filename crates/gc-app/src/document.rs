//! The open file: its text, what was parsed from it, and the undo history.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gc_edit::{Insertion, Sections};
use gc_gcode::Print;

use crate::edits::DocView;

/// Keep at most this much old text for undo.
const UNDO_BYTES: usize = 1 << 30;
const UNDO_STEPS: usize = 200;

pub struct Snapshot {
    pub text: Arc<Vec<u8>>,
    /// What the edit that replaced this text did.
    pub label: String,
}

pub struct Document {
    pub path: PathBuf,
    pub text: Arc<Vec<u8>>,
    pub starts: Vec<usize>,
    pub print: Arc<Print>,
    pub sections: Sections,
    pub insertions: Vec<Insertion>,
    pub seams: Vec<u32>,
    /// X/Y box of the print body (without purge lines).
    pub body_bounds: Option<([f64; 2], [f64; 2])>,
    pub load_seconds: f32,
    /// The text differs from what is on disk.
    pub dirty: bool,
    pub undo: Vec<Snapshot>,
    pub redo: Vec<Snapshot>,
}

impl Document {
    pub fn view(&self) -> DocView<'_> {
        DocView {
            text: &self.text,
            starts: &self.starts,
            print: &self.print,
            sections: &self.sections,
        }
    }

    pub fn line_count(&self) -> usize {
        gc_edit::line_count(&self.starts)
    }

    /// Line `i` without its line ending.
    pub fn line(&self, i: usize) -> &[u8] {
        let mut s = &self.text[self.starts[i]..self.starts[i + 1]];
        while let [rest @ .., b'\n' | b'\r'] = s {
            s = rest;
        }
        s
    }

    pub fn lines_text(&self, range: std::ops::Range<usize>) -> String {
        let n = self.line_count();
        let (a, b) = (range.start.min(n), range.end.min(n));
        String::from_utf8_lossy(&self.text[self.starts[a]..self.starts[b]]).into_owned()
    }

    /// Index of the move written by line `line` (0-based), if any.
    pub fn move_at_line(&self, line: usize) -> Option<usize> {
        let target = line as u32 + 1;
        let i = self.print.moves.partition_point(|m| m.line < target);
        (self.print.moves.get(i)?.line == target).then_some(i)
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn push_undo(stack: &mut Vec<Snapshot>, snapshot: Snapshot) {
        stack.push(snapshot);
        let mut bytes: usize = stack.iter().map(|s| s.text.len()).sum();
        while stack.len() > 1 && (bytes > UNDO_BYTES || stack.len() > UNDO_STEPS) {
            bytes -= stack.remove(0).text.len();
        }
    }
}

/// Write through a temporary file in the same folder and rename it into
/// place, so a crash or full disk never leaves half a G-code file behind.
pub fn write_atomically(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("not a file name"))?;
    let tmp = dir.join(format!(".{}.gcode-cad-tmp", name.to_string_lossy()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
