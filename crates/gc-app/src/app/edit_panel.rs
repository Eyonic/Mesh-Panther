//! The Edit tab: position, speed, flow, temperature, fan, insertions and
//! the start and end G-code.

use eframe::egui;
use gc_edit::Heater;
use gc_gcode::Kind;

use super::App;
use crate::document::Document;
use crate::edits::{EditOp, Layers};

/// Sections larger than this are edited in the G-code tab instead.
const SECTION_EDIT_LIMIT: usize = 400_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InsertKind {
    Pause,
    FilamentChange,
    Custom,
}

pub struct EditForm {
    pub dx: f64,
    pub dy: f64,
    pub rotate: f64,
    pub scale: f64,
    pub whole_print: bool,
    pub from: usize,
    pub to: usize,
    pub speed: f64,
    pub flow: f64,
    pub nozzle: f64,
    pub bed: f64,
    pub fan: f64,
    pub insert_layer: usize,
    pub insert_kind: InsertKind,
    pub custom: String,
    pub start_gcode: String,
    pub end_gcode: String,
    /// The text the two boxes were filled from, to know when they changed.
    start_original: String,
    end_original: String,
    start_too_large: bool,
    end_too_large: bool,
}

impl Default for EditForm {
    fn default() -> Self {
        EditForm {
            dx: 0.0,
            dy: 0.0,
            rotate: 0.0,
            scale: 100.0,
            whole_print: true,
            from: 1,
            to: 1,
            speed: 100.0,
            flow: 100.0,
            nozzle: 210.0,
            bed: 60.0,
            fan: 100.0,
            insert_layer: 2,
            insert_kind: InsertKind::Pause,
            custom: String::new(),
            start_gcode: String::new(),
            end_gcode: String::new(),
            start_original: String::new(),
            end_original: String::new(),
            start_too_large: false,
            end_too_large: false,
        }
    }
}

impl EditForm {
    /// Refresh what depends on the document after it was loaded or edited.
    pub fn sync_with(&mut self, doc: &Document, current_layer: usize) {
        let layers = doc.print.layers.len().max(1);
        self.from = self.from.clamp(1, layers);
        self.to = self.to.clamp(self.from, layers);
        self.insert_layer = self.insert_layer.clamp(2.min(layers), layers);
        if doc.undo.is_empty() && doc.redo.is_empty() {
            // A newly opened file: start from its own values.
            self.dx = 0.0;
            self.dy = 0.0;
            self.rotate = 0.0;
            self.scale = 100.0;
            self.from = (current_layer + 1).min(layers);
            self.to = layers;
            self.insert_layer = (current_layer + 1).clamp(2.min(layers), layers);
            if let Some(t) = doc
                .print
                .nozzle_temps
                .iter()
                .rev()
                .map(|t| t.1)
                .find(|t| *t > 0.0)
            {
                self.nozzle = t as f64;
            }
            if let Some(t) = doc
                .print
                .bed_temps
                .iter()
                .rev()
                .map(|t| t.1)
                .find(|t| *t > 0.0)
            {
                self.bed = t as f64;
            }
        }
        let start = doc.sections.start_gcode();
        let end = doc.sections.end_gcode();
        let bytes = |r: &std::ops::Range<usize>| {
            doc.starts[r.end.min(doc.line_count())] - doc.starts[r.start.min(doc.line_count())]
        };
        self.start_too_large = bytes(&start) > SECTION_EDIT_LIMIT;
        self.end_too_large = bytes(&end) > SECTION_EDIT_LIMIT;
        self.start_original = if self.start_too_large {
            String::new()
        } else {
            doc.lines_text(start)
        };
        self.end_original = if self.end_too_large {
            String::new()
        } else {
            doc.lines_text(end)
        };
        self.start_gcode = self.start_original.clone();
        self.end_gcode = self.end_original.clone();
    }

    fn layers(&self) -> Layers {
        if self.whole_print {
            Layers::All
        } else {
            Layers::Range(self.from, self.to)
        }
    }
}

impl App {
    pub(super) fn edit_panel(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.doc else {
            ui.weak("Open a G-code file to edit it.");
            return;
        };
        let ctx = ui.ctx().clone();
        let layers = doc.print.layers.len();
        let flavor = doc.print.meta.flavor;
        let body = doc.body_bounds;
        let sections = doc.sections.clone();
        let insertions = doc.insertions.clone();
        let has_fan = doc.print.moves.iter().any(|m| m.fan > 0);
        let has_extrusion = doc
            .print
            .stats
            .per_kind
            .iter()
            .enumerate()
            .any(|(k, s)| Kind::ALL[k].is_extrusion() && s.moves > 0);
        let bed = self.bed;
        let mut op: Option<EditOp> = None;

        ui.add_enabled_ui(!self.busy(), |ui| {
            if !has_extrusion {
                ui.colored_label(ui.visuals().warn_fg_color, "Nothing is printed in this file, so most edits do not apply.");
            }

            // ---- Position ---------------------------------------------
            egui::CollapsingHeader::new("Position on the bed").default_open(true).show(ui, |ui| {
                if let Some((min, max)) = body {
                    ui.weak(format!(
                        "The print is {:.1} × {:.1} mm, from X{:.1} Y{:.1} to X{:.1} Y{:.1}.",
                        max[0] - min[0],
                        max[1] - min[1],
                        min[0],
                        min[1],
                        max[0],
                        max[1]
                    ));
                }
                egui::Grid::new("place").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Move");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.form.dx).speed(0.5).prefix("X ").suffix(" mm"));
                        ui.add(egui::DragValue::new(&mut self.form.dy).speed(0.5).prefix("Y ").suffix(" mm"));
                    });
                    ui.end_row();
                    ui.label("Turn");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.form.rotate).speed(1.0).range(-360.0..=360.0).suffix("°"));
                        for quarter in [90.0, 180.0, -90.0] {
                            if ui.small_button(format!("{quarter:+}°")).clicked() {
                                self.form.rotate = quarter;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Scale");
                    ui.add(egui::DragValue::new(&mut self.form.scale).speed(0.5).range(10.0..=1000.0).suffix(" %"));
                    ui.end_row();
                });
                if self.form.scale != 100.0 {
                    ui.weak("Scaling stretches the paths in X and Y and feeds more filament to match. Line width stays the same, so the gaps between lines change: fine for a few percent, otherwise re-slice.");
                }
                ui.horizontal(|ui| {
                    let changed = self.form.dx != 0.0 || self.form.dy != 0.0 || self.form.rotate.rem_euclid(360.0) != 0.0 || self.form.scale != 100.0;
                    if ui.add_enabled(changed && body.is_some(), egui::Button::new("Apply")).clicked() {
                        op = Some(EditOp::Place {
                            dx: self.form.dx,
                            dy: self.form.dy,
                            rotate_deg: self.form.rotate,
                            scale_pct: self.form.scale,
                        });
                    }
                    if ui.add_enabled(body.is_some(), egui::Button::new("Centre on the bed")).clicked() {
                        op = Some(EditOp::CentreOn {
                            x: ((bed.min[0] + bed.max[0]) / 2.0) as f64,
                            y: ((bed.min[1] + bed.max[1]) / 2.0) as f64,
                        });
                    }
                });
            });

            // ---- Settings for a range of layers ----------------------
            egui::CollapsingHeader::new("Speed, flow, temperature, fan").default_open(true).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.form.whole_print, true, "Whole print");
                    ui.radio_value(&mut self.form.whole_print, false, "Layers");
                    ui.add_enabled_ui(!self.form.whole_print && layers > 0, |ui| {
                        ui.add(egui::DragValue::new(&mut self.form.from).range(1..=layers.max(1)));
                        ui.label("to");
                        ui.add(egui::DragValue::new(&mut self.form.to).range(1..=layers.max(1)));
                        if ui.small_button("Current").on_hover_text("Only the layer the slider is on").clicked() {
                            self.form.from = self.layer + 1;
                            self.form.to = self.layer + 1;
                        }
                    });
                });
                self.form.to = self.form.to.max(self.form.from);
                let range = self.form.layers();
                egui::Grid::new("params").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Speed");
                    ui.add(egui::DragValue::new(&mut self.form.speed).speed(1.0).range(1.0..=1000.0).suffix(" %"));
                    if ui.add_enabled(self.form.speed != 100.0, egui::Button::new("Apply")).clicked() {
                        op = Some(EditOp::Speed { percent: self.form.speed, layers: range });
                    }
                    ui.end_row();
                    ui.label("Flow");
                    ui.add(egui::DragValue::new(&mut self.form.flow).speed(0.5).range(1.0..=500.0).suffix(" %"));
                    if ui.add_enabled(self.form.flow != 100.0 && has_extrusion, egui::Button::new("Apply")).clicked() {
                        op = Some(EditOp::Flow { percent: self.form.flow, layers: range });
                    }
                    ui.end_row();
                    ui.label("Nozzle");
                    ui.add(egui::DragValue::new(&mut self.form.nozzle).speed(1.0).range(0.0..=350.0).suffix(" °C"));
                    if ui.button("Apply").clicked() {
                        op = Some(EditOp::Temperature { heater: Heater::Nozzle, celsius: self.form.nozzle, layers: range });
                    }
                    ui.end_row();
                    ui.label("Bed");
                    ui.add(egui::DragValue::new(&mut self.form.bed).speed(1.0).range(0.0..=150.0).suffix(" °C"));
                    if ui.button("Apply").clicked() {
                        op = Some(EditOp::Temperature { heater: Heater::Bed, celsius: self.form.bed, layers: range });
                    }
                    ui.end_row();
                    ui.label("Fan");
                    ui.add(egui::DragValue::new(&mut self.form.fan).speed(1.0).range(0.0..=100.0).suffix(" %"));
                    if ui.button("Apply").clicked() {
                        op = Some(EditOp::Fan { percent: self.form.fan, layers: range });
                    }
                    ui.end_row();
                });
                ui.weak("Speed and flow multiply what is in the file, so applying 90% twice gives 81%. Temperature and fan set a fixed value. For the whole print, the temperature in the start G-code changes too.");
                if !has_fan {
                    ui.weak("This file never turns the fan on.");
                }
            });

            // ---- Insertions ------------------------------------------
            egui::CollapsingHeader::new("Pause, filament change, custom G-code").default_open(true).show(ui, |ui| {
                if layers < 2 {
                    ui.weak("The print needs at least two layers to insert something between them.");
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("Before layer");
                    ui.add(egui::DragValue::new(&mut self.form.insert_layer).range(2..=layers));
                    if ui.small_button("Current").on_hover_text("The layer the slider is on").clicked() {
                        self.form.insert_layer = (self.layer + 1).clamp(2, layers);
                    }
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.form.insert_kind, InsertKind::Pause, "Pause");
                    ui.radio_value(&mut self.form.insert_kind, InsertKind::FilamentChange, "Filament change");
                    ui.radio_value(&mut self.form.insert_kind, InsertKind::Custom, "Custom");
                });
                let (label, gcode) = match self.form.insert_kind {
                    InsertKind::Pause => ("pause", gc_edit::pause_command(flavor).to_string()),
                    InsertKind::FilamentChange => ("filament change", gc_edit::filament_change_command(flavor).to_string()),
                    InsertKind::Custom => ("custom G-code", self.form.custom.clone()),
                };
                if self.form.insert_kind == InsertKind::Custom {
                    ui.add(egui::TextEdit::multiline(&mut self.form.custom).code_editor().desired_rows(3).desired_width(f32::INFINITY).hint_text("G-code, one command per line"));
                } else {
                    ui.weak(format!("Inserts `{gcode}` ({} firmware). The printer needs that command set up.", flavor.label()));
                }
                if ui.add_enabled(!gcode.trim().is_empty(), egui::Button::new("Insert")).clicked() {
                    op = Some(EditOp::Insert { layer: self.form.insert_layer, label: label.into(), gcode });
                }
                if !insertions.is_empty() {
                    ui.add_space(4.0);
                    ui.label("In this file:");
                    for ins in &insertions {
                        ui.horizontal(|ui| {
                            let layer = sections.layer_of_line(ins.lines.start).map(|l| l + 2);
                            let place = match layer {
                                Some(l) => format!("before layer {l}"),
                                None => format!("at line {}", ins.lines.start + 1),
                            };
                            let first = ins.body.lines().next().unwrap_or("");
                            let more = if ins.body.lines().count() > 1 { " …" } else { "" };
                            ui.label(format!("{} {place}: {first}{more}", ins.label));
                            if ui.small_button("Show").clicked() {
                                self.tab = super::Tab::Code;
                                self.code.selected = Some(ins.lines.start);
                                self.code.scroll_to = Some(ins.lines.start);
                            }
                            if ui.small_button("Remove").clicked() {
                                op = Some(EditOp::RemoveLines { lines: ins.lines.clone(), what: format!("{} {place}", ins.label) });
                            }
                        });
                    }
                }
            });

            // ---- Start and end G-code --------------------------------
            egui::CollapsingHeader::new("Start G-code").default_open(false).show(ui, |ui| {
                if self.form.start_too_large {
                    ui.weak("The start section of this file is too large to edit here; use the G-code tab.");
                    return;
                }
                ui.weak(format!("Lines 1 to {}: everything before the first layer.", sections.body_start));
                egui::ScrollArea::vertical().id_salt("start-gcode").max_height(260.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut self.form.start_gcode).code_editor().desired_rows(8).desired_width(f32::INFINITY));
                });
                let changed = self.form.start_gcode != self.form.start_original;
                ui.horizontal(|ui| {
                    if ui.add_enabled(changed, egui::Button::new("Apply")).clicked() {
                        op = Some(EditOp::ReplaceLines { lines: sections.start_gcode(), text: self.form.start_gcode.clone(), what: "the start G-code".into() });
                    }
                    if ui.add_enabled(changed, egui::Button::new("Reset")).clicked() {
                        self.form.start_gcode = self.form.start_original.clone();
                    }
                });
            });
            egui::CollapsingHeader::new("End G-code").default_open(false).show(ui, |ui| {
                if self.form.end_too_large {
                    ui.weak("The end section of this file is too large to edit here; use the G-code tab.");
                    return;
                }
                ui.weak(format!("Lines {} to {}: everything after the print.", sections.body_end + 1, sections.lines));
                egui::ScrollArea::vertical().id_salt("end-gcode").max_height(260.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut self.form.end_gcode).code_editor().desired_rows(8).desired_width(f32::INFINITY));
                });
                let changed = self.form.end_gcode != self.form.end_original;
                ui.horizontal(|ui| {
                    if ui.add_enabled(changed, egui::Button::new("Apply")).clicked() {
                        op = Some(EditOp::ReplaceLines { lines: sections.end_gcode(), text: self.form.end_gcode.clone(), what: "the end G-code".into() });
                    }
                    if ui.add_enabled(changed, egui::Button::new("Reset")).clicked() {
                        self.form.end_gcode = self.form.end_original.clone();
                    }
                });
            });
        });

        if let Some(op) = op {
            let placed = matches!(op, EditOp::Place { .. });
            self.apply_edit(&op, &ctx);
            if placed && self.busy() {
                // The move was taken; the fields go back to "no change".
                self.form.dx = 0.0;
                self.form.dy = 0.0;
                self.form.rotate = 0.0;
                self.form.scale = 100.0;
            }
        }
    }
}
