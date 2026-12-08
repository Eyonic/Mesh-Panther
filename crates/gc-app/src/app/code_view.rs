//! The G-code tab: the file as text, linked to the 3D view. Only the rows
//! on screen are laid out, so a 200 MB file scrolls like a small one.

use super::icons;
use eframe::egui;
use egui::text::{LayoutJob, TextFormat};

use super::App;
use crate::edits::EditOp;

/// Longer lines are cut off on screen (the file itself is untouched).
const MAX_SHOWN: usize = 300;

pub struct LineEdit {
    pub line: usize,
    pub text: String,
    /// Add a new line after `line` instead of changing it.
    pub insert: bool,
    focus: bool,
}

#[derive(Default)]
pub struct CodeState {
    /// The line the cursor is on (0-based).
    pub selected: Option<usize>,
    pub scroll_to: Option<usize>,
    pub editing: Option<LineEdit>,
    find: String,
    goto: usize,
    /// The line last taken from the 3D view, to notice when it moves.
    synced: Option<usize>,
    note: Option<String>,
}

struct Palette {
    comment: egui::Color32,
    motion: egui::Color32,
    command: egui::Color32,
    macro_: egui::Color32,
    axis: egui::Color32,
    extrude: egui::Color32,
    feed: egui::Color32,
    number: egui::Color32,
    gutter: egui::Color32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let c = egui::Color32::from_rgb;
        if dark {
            Palette {
                comment: c(110, 150, 110),
                motion: c(110, 170, 255),
                command: c(240, 160, 80),
                macro_: c(220, 130, 220),
                axis: c(225, 228, 235),
                extrude: c(120, 210, 140),
                feed: c(190, 150, 240),
                number: c(190, 195, 205),
                gutter: c(110, 116, 128),
            }
        } else {
            Palette {
                comment: c(70, 120, 70),
                motion: c(20, 90, 200),
                command: c(180, 90, 10),
                macro_: c(150, 40, 150),
                axis: c(20, 22, 28),
                extrude: c(20, 130, 50),
                feed: c(110, 60, 180),
                number: c(60, 64, 72),
                gutter: c(140, 146, 158),
            }
        }
    }
}

/// Colour one line of G-code.
fn highlight(line: &str, font: &egui::FontId, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut push = |text: &str, color: egui::Color32| {
        if !text.is_empty() {
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    ..Default::default()
                },
            );
        }
    };
    let (code, comment) = match line.find(';') {
        Some(at) => line.split_at(at),
        None => (line, ""),
    };
    let trimmed = code.trim_start();
    push(&code[..code.len() - trimmed.len()], p.number);
    let first_end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let (word, rest) = trimmed.split_at(first_end);
    let bytes = word.as_bytes();
    let classic = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1].is_ascii_digit();
    if classic {
        let motion = matches!(
            word.to_ascii_uppercase().as_str(),
            "G0" | "G1" | "G2" | "G3" | "G00" | "G01" | "G02" | "G03"
        );
        push(word, if motion { p.motion } else { p.command });
        // Parameters: a coloured letter followed by its number.
        let mut start = 0;
        let rb = rest.as_bytes();
        let mut i = 0;
        while i < rb.len() {
            if rb[i].is_ascii_alphabetic() {
                push(&rest[start..i], p.number);
                let color = match rb[i].to_ascii_uppercase() {
                    b'X' | b'Y' | b'Z' | b'I' | b'J' | b'R' => p.axis,
                    b'E' => p.extrude,
                    b'F' => p.feed,
                    _ => p.command,
                };
                let mut j = i + 1;
                while j < rb.len() && !rb[j].is_ascii_whitespace() && !rb[j].is_ascii_alphabetic() {
                    j += 1;
                }
                push(&rest[i..i + 1], color);
                push(
                    &rest[i + 1..j],
                    if color == p.axis { p.number } else { color },
                );
                i = j;
                start = j;
            } else {
                i += 1;
            }
        }
        push(&rest[start..], p.number);
    } else {
        push(word, p.macro_);
        push(rest, p.number);
    }
    push(comment, p.comment);
    job
}

impl App {
    /// Follow the scrubber: when the current move changes, select and show
    /// its line.
    fn sync_code_with_view(&mut self) {
        let line = match (&self.doc, self.current_move()) {
            (Some(doc), Some(i)) => Some(doc.print.moves[i].line as usize - 1),
            _ => None,
        };
        if line != self.code.synced {
            self.code.synced = line;
            if let Some(line) = line {
                self.code.selected = Some(line);
                self.code.scroll_to = Some(line);
            }
        }
    }

    /// Select a line from the text side and move the 3D view to it.
    fn select_line(&mut self, line: usize) {
        self.code.selected = Some(line);
        let Some(doc) = &self.doc else { return };
        if let Some(i) = doc.move_at_line(line) {
            self.select_move(i);
            // The view now agrees with the text; do not scroll again.
            self.code.synced = Some(line);
        }
    }

    fn find_next(&mut self) {
        let Some(doc) = &self.doc else { return };
        let needle = self.code.find.trim().as_bytes().to_ascii_lowercase();
        if needle.is_empty() {
            return;
        }
        let lines = doc.line_count();
        let from_line = self.code.selected.map_or(0, |l| l + 1).min(lines);
        let text = &doc.text[..];
        let search = |range: std::ops::Range<usize>| -> Option<usize> {
            let hay = &text[range.clone()];
            let first = needle[0];
            let mut i = 0;
            while i + needle.len() <= hay.len() {
                if hay[i].to_ascii_lowercase() == first
                    && hay[i..i + needle.len()].eq_ignore_ascii_case(&needle)
                {
                    return Some(range.start + i);
                }
                i += 1;
            }
            None
        };
        let start = doc.starts[from_line];
        let hit = search(start..text.len()).or_else(|| search(0..start.min(text.len())));
        match hit {
            Some(offset) => {
                let line = doc.starts.partition_point(|&s| s <= offset) - 1;
                self.code.note = None;
                self.code.scroll_to = Some(line);
                self.select_line(line);
            }
            None => {
                self.code.note = Some(format!("\"{}\" is not in this file", self.code.find.trim()))
            }
        }
    }

    pub(super) fn code_view(&mut self, ui: &mut egui::Ui) {
        self.sync_code_with_view();
        let Some(doc) = &self.doc else {
            ui.weak("Open a G-code file to see its text.");
            return;
        };
        let ctx = ui.ctx().clone();
        let lines = doc.line_count();
        let idle = !self.busy();
        let mut op: Option<EditOp> = None;

        // ---- Tools ----------------------------------------------------
        ui.horizontal(|ui| {
            let find = ui.add(
                egui::TextEdit::singleline(&mut self.code.find)
                    .hint_text("Find")
                    .desired_width(130.0),
            );
            let enter = find.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if icons::button(ui, "Next").clicked() || enter {
                self.find_next();
            }
            ui.separator();
            ui.label("Line");
            if self.code.goto == 0 {
                self.code.goto = 1;
            }
            let go = ui.add(egui::DragValue::new(&mut self.code.goto).range(1..=lines.max(1)));
            if icons::button(ui, "Go").clicked()
                || (go.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                let line = self.code.goto.clamp(1, lines.max(1)) - 1;
                self.code.scroll_to = Some(line);
                self.select_line(line);
            }
        });
        let Some(doc) = &self.doc else { return };
        ui.horizontal(|ui| {
            let selected = self.code.selected.filter(|l| *l < lines);
            ui.add_enabled_ui(
                idle && selected.is_some() && self.code.editing.is_none(),
                |ui| {
                    if icons::button(ui, "Edit line")
                        .on_hover_text("Or double-click the line")
                        .clicked()
                    {
                        let line = selected.unwrap();
                        let text = String::from_utf8_lossy(doc.line(line)).into_owned();
                        self.code.editing = Some(LineEdit {
                            line,
                            text,
                            insert: false,
                            focus: true,
                        });
                    }
                    if icons::button(ui, "Insert below").clicked() {
                        self.code.editing = Some(LineEdit {
                            line: selected.unwrap(),
                            text: String::new(),
                            insert: true,
                            focus: true,
                        });
                    }
                    if icons::button(ui, "Delete line").clicked() {
                        let line = selected.unwrap();
                        op = Some(EditOp::RemoveLines {
                            lines: line..line + 1,
                            what: format!("line {}", line + 1),
                        });
                    }
                },
            );
            match selected {
                Some(l) => ui.weak(format!("line {} of {lines}", l + 1)),
                None => ui.weak(format!("{lines} lines")),
            };
        });
        if let Some(note) = &self.code.note {
            ui.weak(note);
        }

        // ---- The line being edited -------------------------------------
        let mut close_edit = false;
        if let Some(edit) = &mut self.code.editing {
            ui.horizontal(|ui| {
                ui.label(if edit.insert {
                    format!("New line after {}:", edit.line + 1)
                } else {
                    format!("Line {}:", edit.line + 1)
                });
                let width = (ui.available_width() - 130.0).max(120.0);
                let field = ui.add(
                    egui::TextEdit::singleline(&mut edit.text)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(width),
                );
                if edit.focus {
                    field.request_focus();
                    edit.focus = false;
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if icons::button(ui, "Apply").clicked() || enter {
                    let text = edit.text.replace(['\n', '\r'], " ");
                    op = Some(if edit.insert {
                        EditOp::ReplaceLines {
                            lines: edit.line + 1..edit.line + 1,
                            text: format!("{text}\n"),
                            what: format!("a new line after {}", edit.line + 1),
                        }
                    } else {
                        EditOp::ReplaceLines {
                            lines: edit.line..edit.line + 1,
                            text: format!("{text}\n"),
                            what: format!("line {}", edit.line + 1),
                        }
                    });
                    close_edit = true;
                } else if icons::button(ui, "Cancel").clicked() || escape {
                    close_edit = true;
                }
            });
        }
        if close_edit {
            self.code.editing = None;
        }
        ui.separator();

        // ---- The text ---------------------------------------------------
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        // A whole number of points, so the rows egui lays out are exactly this
        // tall and line N really is at N times the row height.
        let row_height = (ui.text_style_height(&egui::TextStyle::Monospace) + 2.0).round();
        let char_width = font.size * 0.6;
        let digits = lines.max(1).to_string().len().max(4);
        let gutter = (digits as f32 + 1.5) * char_width;
        let palette = Palette::new(ui.visuals().dark_mode);
        let selection = ui.visuals().selection.bg_fill.gamma_multiply(0.55);
        let hover_fill = ui
            .visuals()
            .widgets
            .hovered
            .weak_bg_fill
            .gamma_multiply(0.5);
        let layer_mark = ui.visuals().weak_text_color().gamma_multiply(0.5);
        let view_height = ui.available_height();

        let mut area = egui::ScrollArea::both()
            .id_salt("gcode-text")
            .auto_shrink([false, false]);
        if let Some(line) = self.code.scroll_to.take() {
            // Centre the line unless it is already comfortably on screen.
            let y = line as f32 * row_height;
            area = area.vertical_scroll_offset((y - view_height * 0.4).max(0.0));
        }
        let mut clicked: Option<(usize, bool)> = None;
        let selected = self.code.selected;
        let doc = self.doc.as_ref().expect("document checked above");
        ui.spacing_mut().item_spacing.y = 0.0;
        area.show_rows(ui, row_height, lines, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let raw = doc.line(i);
                let shown = String::from_utf8_lossy(&raw[..raw.len().min(MAX_SHOWN)]);
                let width = (gutter + shown.chars().count() as f32 * char_width + 24.0)
                    .max(ui.available_width());
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, row_height), egui::Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let painter = ui.painter();
                if selected == Some(i) {
                    painter.rect_filled(rect, 0.0, selection);
                } else if response.hovered() {
                    painter.rect_filled(rect, 0.0, hover_fill);
                }
                // A thin rule above the first line of every layer.
                if doc.sections.layer_starts.binary_search(&i).is_ok() {
                    painter.hline(
                        rect.x_range(),
                        rect.top(),
                        egui::Stroke::new(1.0, layer_mark),
                    );
                }
                painter.text(
                    egui::pos2(rect.left() + gutter - char_width, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    i + 1,
                    font.clone(),
                    palette.gutter,
                );
                let mut job = highlight(&shown, &font, &palette);
                if raw.len() > MAX_SHOWN {
                    job.append(
                        " …",
                        0.0,
                        TextFormat {
                            font_id: font.clone(),
                            color: palette.gutter,
                            ..Default::default()
                        },
                    );
                }
                let galley = painter.layout_job(job);
                painter.galley(
                    egui::pos2(rect.left() + gutter, rect.top() + 1.0),
                    galley,
                    palette.number,
                );
                if response.double_clicked() {
                    clicked = Some((i, true));
                } else if response.clicked() {
                    clicked = Some((i, false));
                }
            }
        });

        if let Some((line, edit)) = clicked {
            self.select_line(line);
            if edit && idle {
                let doc = self.doc.as_ref().expect("document checked above");
                let text = String::from_utf8_lossy(doc.line(line)).into_owned();
                self.code.editing = Some(LineEdit {
                    line,
                    text,
                    insert: false,
                    focus: true,
                });
            }
        }
        if let Some(op) = op {
            self.apply_edit(&op, &ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(line: &str) -> Vec<(String, egui::Color32)> {
        let p = Palette::new(true);
        let job = highlight(line, &egui::FontId::monospace(12.0), &p);
        job.sections
            .iter()
            .map(|s| {
                (
                    job.text[s.byte_range.start.0..s.byte_range.end.0].to_string(),
                    s.format.color,
                )
            })
            .collect()
    }

    #[test]
    fn highlighting_keeps_the_text_and_colours_the_parts() {
        let p = Palette::new(true);
        for line in [
            "G1 X10.5 Y-2 E.04 F1800 ; wall",
            ";TYPE:Perimeter",
            "START_PRINT BED_TEMP=60",
            "  M104 S215",
            "",
            "G1",
            "é G1 X1",
        ] {
            let joined: String = pieces(line).into_iter().map(|(t, _)| t).collect();
            assert_eq!(joined, line);
        }
        let parts = pieces("G1 X10.5 E.04 F1800 ; wall");
        assert_eq!(parts[0], ("G1".to_string(), p.motion));
        // Neighbouring pieces of one colour are joined by egui.
        let colour_of = |needle: &str| {
            parts
                .iter()
                .find(|(t, _)| t.contains(needle))
                .map(|(_, c)| *c)
        };
        assert_eq!(colour_of("E.04"), Some(p.extrude));
        assert_eq!(colour_of("F1800"), Some(p.feed));
        assert_eq!(parts.last().unwrap(), &("; wall".to_string(), p.comment));
        assert_eq!(pieces("M104 S215")[0].1, p.command);
        assert_eq!(pieces("START_PRINT BED_TEMP=60")[0].1, p.macro_);
    }
}
