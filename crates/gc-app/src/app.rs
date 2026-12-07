//! The window: toolbar, line-type list, 3D viewport, estimates and the
//! layer / move sliders.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_file_dialog::FileDialog;
use gc_gcode::{format_duration, Kind, Print};
use gc_view::{Bed, Camera, ColorMode, FrameParams, Legend, Renderer, StandardView};

use crate::headless::{bed_for, fit_box};
use crate::loader::{Loaded, Loading, Poll};
use crate::settings::{self, Settings};

/// While the camera moves, draw at most this many moves per frame.
const MOVING_BUDGET: u32 = 1_500_000;

pub fn run(file: Option<PathBuf>) -> Result<(), String> {
    run_with(file, None)
}

/// With `screenshot`, the window opens `file`, saves a picture of itself to
/// that path once the file is shown, and closes. Used to check the real
/// window without anyone at the screen.
pub fn run_with(file: Option<PathBuf>, screenshot: Option<SelfTestOptions>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("gcode-cad")
            .with_app_id("gcode-cad")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([720.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "gcode-cad",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, file, screenshot)?))),
    )
    .map_err(|e| e.to_string())
}

struct Document {
    path: PathBuf,
    print: Arc<Print>,
    bed: Bed,
    load_seconds: f32,
}

/// Everything that decides what the 3D image looks like. A frame is only
/// redrawn when this changes.
#[derive(PartialEq, Clone)]
struct RenderKey {
    camera: Camera,
    size: [u32; 2],
    range: (u32, u32),
    highlight: Option<u32>,
    show_bed: bool,
    dark: bool,
    budget: Option<u32>,
    generation: u64,
}

struct App {
    settings: Settings,
    renderer: Renderer,
    texture: Option<(egui::TextureId, [u32; 2])>,
    camera: Camera,
    doc: Option<Document>,
    loading: Option<Loading>,
    error: Option<String>,
    file_dialog: FileDialog,
    /// Top layer shown (0-based) and, with `single_layer`, the only one.
    layer: usize,
    single_layer: bool,
    /// How many moves of the top layer are shown.
    move_pos: u32,
    legend: Option<Legend>,
    bed: Bed,
    bed_dark: Option<bool>,
    last_key: Option<RenderKey>,
    /// Bumped whenever GPU data changes, to force a redraw.
    generation: u64,
    last_camera_motion: Instant,
    pending_fit: bool,
    /// Self-test: where to save a picture of the window, and frames shown so far.
    screenshot: Option<SelfTest>,
    /// A self-test run must not overwrite the user's saved settings.
    ephemeral: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        file: Option<PathBuf>,
        screenshot: Option<SelfTestOptions>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let render_state = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("the graphics backend (wgpu) is not available")?;
        let settings: Settings = cc
            .storage
            .and_then(|s| eframe::get_value(s, settings::KEY))
            .unwrap_or_default();
        let renderer = Renderer::new(&render_state.device, &render_state.queue);
        let mut file_dialog = FileDialog::new()
            .add_file_filter_extensions("G-code", vec!["gcode", "gco", "g", "gc", "nc", "bgcode"])
            .default_file_filter("G-code");
        if let Some(dir) = settings.last_dir.clone().filter(|d| d.is_dir()) {
            file_dialog = file_dialog.initial_directory(dir);
        }
        let bed = Bed {
            min: [0.0, 0.0],
            max: [settings.bed[0], settings.bed[1]],
            height: settings.bed[2],
        };
        let mut camera = Camera::default();
        let (min, max) = bed.bounds();
        camera.fit(min, glam::Vec3::new(max.x, max.y, 0.0), 1.5);
        let mut settings = settings;
        if let Some(test) = &screenshot {
            if let Some(mode) = test.color {
                settings.set_color_mode(mode);
            }
            cc.egui_ctx.set_theme(if test.light {
                egui::Theme::Light
            } else {
                egui::Theme::Dark
            });
        }
        let mut app = App {
            settings,
            renderer,
            texture: None,
            camera,
            doc: None,
            loading: None,
            error: None,
            file_dialog,
            layer: 0,
            single_layer: false,
            move_pos: 0,
            legend: None,
            bed,
            bed_dark: None,
            last_key: None,
            generation: 0,
            last_camera_motion: Instant::now(),
            pending_fit: false,
            screenshot: screenshot.map(|t| SelfTest {
                path: t.out,
                layer: t.layer,
                frames: 0,
                image: None,
            }),
            ephemeral: false,
        };
        app.ephemeral = app.screenshot.is_some();
        if let Some(path) = file {
            app.open(&path, &cc.egui_ctx);
        }
        Ok(app)
    }

    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if let Some(old) = &self.loading {
            old.cancel();
        }
        self.error = None;
        let wake = ctx.clone();
        self.loading = Some(Loading::start(
            path,
            self.settings.color_mode(),
            self.settings.visible(),
            move || wake.request_repaint(),
        ));
    }

    fn finish_loading(&mut self, loaded: Loaded, ctx: &egui::Context) {
        self.renderer
            .set_toolpath(&loaded.instances, &loaded.colors);
        self.legend = loaded.legend;
        self.generation += 1;
        let print = loaded.print;
        self.bed = bed_for(&print, self.settings.bed, self.settings.bed_from_file);
        self.bed_dark = None;
        self.layer = print.layers.len().saturating_sub(1);
        self.move_pos = layer_len(&print, self.layer);
        self.single_layer = false;
        self.pending_fit = true;
        self.settings.remember_file(&loaded.path);
        let name = loaded
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} - gcode-cad")));
        // Colours were computed for the settings at the time loading began.
        let stale = loaded.color_mode != self.settings.color_mode()
            || loaded.visible != self.settings.visible();
        self.doc = Some(Document {
            path: loaded.path,
            print,
            bed: self.bed,
            load_seconds: loaded.seconds,
        });
        if stale {
            self.recolor();
        }
    }

    fn recolor(&mut self) {
        if let Some(doc) = &self.doc {
            let (colors, legend) = gc_view::compute_colors(
                &doc.print,
                self.settings.color_mode(),
                &self.settings.visible(),
            );
            self.renderer.set_colors(&colors);
            self.legend = legend;
            self.generation += 1;
        }
    }

    fn update_bed(&mut self) {
        self.bed = match &self.doc {
            Some(doc) => bed_for(&doc.print, self.settings.bed, self.settings.bed_from_file),
            None => Bed {
                min: [0.0, 0.0],
                max: [self.settings.bed[0], self.settings.bed[1]],
                height: self.settings.bed[2],
            },
        };
        if let Some(doc) = &mut self.doc {
            doc.bed = self.bed;
        }
        self.bed_dark = None;
    }

    fn fit(&mut self, aspect: f32) {
        let (min, max) = match &self.doc {
            Some(doc) => fit_box(&doc.print, &doc.bed),
            None => {
                let (min, max) = self.bed.bounds();
                (min, glam::Vec3::new(max.x, max.y, 0.0))
            }
        };
        self.camera.fit(min, max, aspect);
    }

    /// Moves `start..end` currently shown, and the scrubber's move if it is
    /// not at the very end of the print.
    fn shown_range(&self) -> (u32, u32, Option<u32>) {
        let Some(doc) = &self.doc else {
            return (0, 0, None);
        };
        let print = &doc.print;
        if print.layers.is_empty() {
            return (0, 0, None);
        }
        let layer = self.layer.min(print.layers.len() - 1);
        let top = print.layers[layer];
        let start = if self.single_layer { top.first } else { 0 };
        let end = (top.first + self.move_pos).clamp(top.first, top.end);
        let at_end = layer + 1 == print.layers.len() && end == top.end;
        let highlight = (!at_end && end > start).then(|| end - 1);
        (start, end, highlight)
    }

    fn poll_loading(&mut self, ctx: &egui::Context) {
        let Some(loading) = &self.loading else {
            return;
        };
        match loading.poll() {
            Poll::Pending => ctx.request_repaint_after(Duration::from_millis(60)),
            Poll::Done(loaded) => {
                self.loading = None;
                self.finish_loading(*loaded, ctx);
            }
            Poll::Failed(e) => {
                self.loading = None;
                self.error = Some(e);
            }
            Poll::Cancelled => self.loading = None,
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (open, fit, up, down, left, right, home, end, travel) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::O),
                i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
                i.key_pressed(egui::Key::T),
            )
        });
        if open {
            self.file_dialog.pick_file();
        }
        if fit {
            self.pending_fit = true;
        }
        if travel {
            let now = self.settings.visible()[Kind::Travel as usize];
            self.settings.set_visible(Kind::Travel, !now);
            self.recolor();
        }
        let Some(doc) = &self.doc else { return };
        let print = doc.print.clone();
        let layers = print.layers.len();
        if layers == 0 {
            return;
        }
        if up && self.layer + 1 < layers {
            self.layer += 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        if down && self.layer > 0 {
            self.layer -= 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        if home {
            self.layer = 0;
            self.move_pos = layer_len(&print, 0);
        }
        if end {
            self.layer = layers - 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        let step = ctx.input(|i| if i.modifiers.shift { 25 } else { 1 });
        if left {
            self.move_pos = self.move_pos.saturating_sub(step);
        }
        if right {
            self.move_pos = (self.move_pos + step).min(layer_len(&print, self.layer));
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .button("Open…")
                .on_hover_text("Open a G-code file (Ctrl+O)")
                .clicked()
            {
                self.file_dialog.pick_file();
            }
            let recent: Vec<PathBuf> = self.settings.recent.clone();
            ui.add_enabled_ui(!recent.is_empty(), |ui| {
                ui.menu_button("Recent", |ui| {
                    for path in &recent {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if ui
                            .button(name)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            let ctx = ui.ctx().clone();
                            self.open(path, &ctx);
                            ui.close();
                        }
                    }
                });
            });
            ui.separator();
            if ui
                .button("Fit")
                .on_hover_text("Fit the print in the view (F, or double-click)")
                .clicked()
            {
                self.pending_fit = true;
            }
            for (label, view) in [
                ("Iso", StandardView::Iso),
                ("Top", StandardView::Top),
                ("Front", StandardView::Front),
                ("Back", StandardView::Back),
                ("Left", StandardView::Left),
                ("Right", StandardView::Right),
            ] {
                if ui.button(label).clicked() {
                    self.camera.set_standard_view(view);
                    self.pending_fit = true;
                }
            }
            ui.separator();
            ui.label("Colour by");
            let mut mode = self.settings.color_mode();
            egui::ComboBox::from_id_salt("color-mode")
                .selected_text(mode.label())
                .show_ui(ui, |ui| {
                    for m in ColorMode::ALL {
                        ui.selectable_value(&mut mode, m, m.label());
                    }
                });
            if mode != self.settings.color_mode() {
                self.settings.set_color_mode(mode);
                self.recolor();
            }
            ui.separator();
            ui.checkbox(&mut self.settings.show_bed, "Bed");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::widgets::global_theme_preference_buttons(ui);
            });
        });
    }

    fn line_types(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.doc else {
            ui.weak("No file open.");
            return;
        };
        let print = doc.print.clone();
        ui.heading("Line types");
        if print.meta.types_guessed {
            ui.weak("Guessed from path shape: this file has no type comments.");
        }
        let total_time = print.stats.time.max(1e-6);
        let mut visible = self.settings.visible();
        let mut changed = false;
        egui::Grid::new("line-types")
            .num_columns(3)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for kind in Kind::ALL {
                    let stat = print.stats.per_kind[kind as usize];
                    // Unretractions follow the retraction switch.
                    if stat.moves == 0 || kind == Kind::Unretract {
                        continue;
                    }
                    let mut on = visible[kind as usize];
                    ui.horizontal(|ui| {
                        let [r, g, b] = gc_view::kind_color(kind);
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
                        let label = if kind == Kind::Retract {
                            "Retractions"
                        } else {
                            kind.label()
                        };
                        if ui.checkbox(&mut on, label).changed() {
                            visible[kind as usize] = on;
                            if kind == Kind::Retract {
                                visible[Kind::Unretract as usize] = on;
                            }
                            changed = true;
                        }
                    });
                    let time = if kind == Kind::Retract {
                        stat.time + print.stats.per_kind[Kind::Unretract as usize].time
                    } else {
                        stat.time
                    };
                    ui.label(format_duration(time as f64));
                    ui.weak(format!("{:.0}%", time as f64 / total_time * 100.0));
                    ui.end_row();
                }
            });
        if changed {
            for kind in Kind::ALL {
                self.settings.set_visible(kind, visible[kind as usize]);
            }
            self.recolor();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.small_button("Show all").clicked() {
                self.settings.hidden_kinds.clear();
                self.recolor();
            }
            if ui.small_button("Only extrusions").clicked() {
                self.settings.hidden_kinds = vec![
                    Kind::Travel as u8,
                    Kind::Retract as u8,
                    Kind::Unretract as u8,
                ];
                self.recolor();
            }
        });
    }

    fn estimates(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.doc else {
            ui.heading("Printer bed");
            self.bed_settings(ui);
            return;
        };
        let print = doc.print.clone();
        let path = doc.path.clone();
        let load_seconds = doc.load_seconds;
        let meta = &print.meta;
        let stats = &print.stats;

        ui.heading("Estimates");
        egui::Grid::new("estimates").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label("Print time");
            ui.strong(format_duration(stats.time)).on_hover_text(
                "Calculated from the moves with acceleration and cornering, like Klipper plans them.\nHeating and bed-levelling time is not included.",
            );
            ui.end_row();
            if let Some(t) = meta.slicer_time {
                ui.label("Slicer's time");
                ui.label(format_duration(t as f64));
                ui.end_row();
            }
            ui.label("Filament");
            ui.strong(format!("{:.2} m", stats.filament_mm / 1000.0));
            ui.end_row();
            ui.label("Weight");
            ui.strong(format!("{:.1} g", print.filament_weight_g()));
            ui.end_row();
            ui.label("Cost");
            ui.strong(format!("{:.2}", print.filament_cost(self.settings.price_per_kg as f64)));
            ui.end_row();
            ui.label("Price per kg");
            ui.add(egui::DragValue::new(&mut self.settings.price_per_kg).range(0.0..=1000.0).speed(0.25));
            ui.end_row();
        });
        ui.weak(format!(
            "{} mm filament, {} g/cm³{}",
            meta.filament_diameter,
            meta.filament_density,
            if meta.filament_cost_per_kg.is_some() {
                ""
            } else {
                " (defaults unless the file says otherwise)"
            }
        ));

        ui.add_space(10.0);
        ui.heading("File");
        egui::Grid::new("file-info")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.label(
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
                .on_hover_text(path.display().to_string());
                ui.end_row();
                ui.label("Size");
                ui.label(format!(
                    "{:.1} MB, {} lines",
                    meta.bytes as f64 / 1048576.0,
                    meta.lines
                ));
                ui.end_row();
                ui.label("Slicer");
                ui.label(meta.slicer.as_deref().unwrap_or("unknown"));
                ui.end_row();
                ui.label("Firmware");
                ui.label(meta.flavor.label());
                ui.end_row();
                ui.label("Layers");
                ui.label(format!("{}", print.layers.len()));
                ui.end_row();
                ui.label("Moves");
                ui.label(format!("{}", print.moves.len()));
                ui.end_row();
                if let Some((min, max)) = stats.bounds {
                    ui.label("Part size");
                    ui.label(format!(
                        "{:.1} × {:.1} × {:.1} mm",
                        max[0] - min[0],
                        max[1] - min[1],
                        max[2]
                    ));
                    ui.end_row();
                }
                ui.label("Travel");
                ui.label(format!(
                    "{:.2} m, {} retractions",
                    stats.travel_mm / 1000.0,
                    stats.retractions
                ));
                ui.end_row();
                ui.label("Top speed");
                ui.label(format!("{:.0} mm/s", stats.max_feed));
                ui.end_row();
                ui.label("Top flow");
                ui.label(format!("{:.1} mm³/s", stats.max_flow));
                ui.end_row();
                ui.label("Loaded in");
                ui.label(format!("{load_seconds:.2} s"));
                ui.end_row();
            });

        ui.add_space(10.0);
        ui.heading("Printer bed");
        self.bed_settings(ui);
    }

    fn bed_settings(&mut self, ui: &mut egui::Ui) {
        let before = (self.settings.bed, self.settings.bed_from_file);
        ui.horizontal(|ui| {
            for (value, suffix) in self.settings.bed.iter_mut().zip([" x", " y", " z"]) {
                ui.add(
                    egui::DragValue::new(value)
                        .range(50.0..=2000.0)
                        .speed(1.0)
                        .suffix(suffix),
                );
            }
            ui.weak("mm");
        });
        ui.checkbox(
            &mut self.settings.bed_from_file,
            "Use the bed size in the file when it has one",
        );
        if before != (self.settings.bed, self.settings.bed_from_file) {
            self.update_bed();
        }
        let from_file = self.settings.bed_from_file
            && self
                .doc
                .as_ref()
                .is_some_and(|d| d.print.meta.bed.is_some());
        ui.weak(format!(
            "Showing {:.0} × {:.0} × {:.0} mm{}",
            self.bed.max[0] - self.bed.min[0],
            self.bed.max[1] - self.bed.min[1],
            self.bed.height,
            if from_file { " (from the file)" } else { "" }
        ));
    }

    fn sliders(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.doc else {
            ui.weak("Open a G-code file to see its layers.");
            return;
        };
        let print = doc.print.clone();
        let layers = print.layers.len();
        if layers == 0 {
            return;
        }
        self.layer = self.layer.min(layers - 1);
        let width = ui.available_width();
        ui.spacing_mut().slider_width = (width - 520.0).max(120.0);

        ui.horizontal(|ui| {
            ui.add_sized([46.0, 18.0], egui::Label::new("Layer"));
            let mut shown = self.layer + 1;
            if ui.add(egui::Slider::new(&mut shown, 1..=layers)).changed() {
                self.layer = shown - 1;
                self.move_pos = layer_len(&print, self.layer);
            }
            ui.weak(format!("of {layers}"));
            let l = print.layers[self.layer];
            ui.label(format!("Z {:.2} mm", l.z));
            ui.weak(format!("layer time {}", format_duration(l.time as f64)));
            ui.checkbox(&mut self.single_layer, "Only this layer");
        });
        ui.horizontal(|ui| {
            ui.add_sized([46.0, 18.0], egui::Label::new("Move"));
            let len = layer_len(&print, self.layer);
            self.move_pos = self.move_pos.min(len);
            ui.add(egui::Slider::new(&mut self.move_pos, 0..=len));
            ui.weak(format!("of {len}"));
        });
        let top = print.layers[self.layer];
        if self.move_pos > 0 {
            let i = (top.first + self.move_pos - 1) as usize;
            let m = &print.moves[i];
            let mut text = format!("Line {} · {} · {:.0} mm/s", m.line, m.kind.label(), m.feed);
            if m.kind.is_extrusion() {
                text += &format!(
                    " · {:.1} mm³/s · {:.2} × {:.2} mm",
                    print.flow(i),
                    m.width_mm(),
                    m.height_mm()
                );
            }
            text += &format!(
                " · fan {:.0}% · X{:.2} Y{:.2} Z{:.2}",
                m.fan as f32 / 2.55,
                m.x,
                m.y,
                m.z
            );
            ui.weak(text);
        } else {
            ui.weak("Start of the layer");
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let px = [
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];
        let aspect = px[0] as f32 / px[1] as f32;

        // Camera input.
        let before = self.camera;
        let shift = ui.input(|i| i.modifiers.shift);
        let drag = response.drag_delta() * ppp;
        if response.dragged_by(egui::PointerButton::Primary) && !shift {
            self.camera.orbit(drag.x, drag.y);
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged_by(egui::PointerButton::Primary) && shift)
        {
            self.camera.pan(drag.x, drag.y, px[1] as f32);
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            if scroll != 0.0 {
                self.camera.zoom((-scroll * 0.0025).exp());
            }
            if pinch != 1.0 {
                self.camera.zoom(1.0 / pinch);
            }
        }
        if response.double_clicked() || self.pending_fit {
            self.pending_fit = false;
            self.fit(aspect);
        }
        let moving = self.camera != before;
        if moving {
            self.last_camera_motion = Instant::now();
        }

        // Large files are thinned out while the camera moves and drawn in
        // full as soon as it rests.
        let settle = Duration::from_millis(140);
        let resting = self.last_camera_motion.elapsed() >= settle && !response.dragged();
        let budget = (!resting).then_some(MOVING_BUDGET);
        if !resting {
            ui.ctx().request_repaint_after(settle);
        }

        let dark = ui.visuals().dark_mode;
        if self.bed_dark != Some(dark) {
            self.renderer.set_bed(&self.bed, dark);
            self.bed_dark = Some(dark);
            self.generation += 1;
        }
        let (start, end, highlight) = self.shown_range();
        let key = RenderKey {
            camera: self.camera,
            size: px,
            range: (start, end),
            highlight,
            show_bed: self.settings.show_bed,
            dark,
            budget,
            generation: self.generation,
        };
        if self.last_key.as_ref() != Some(&key) || self.texture.is_none() {
            let clear = if dark {
                [0.105, 0.118, 0.141]
            } else {
                [0.91, 0.925, 0.94]
            };
            let highlight_instance = match (&self.doc, highlight) {
                (Some(doc), Some(i)) => Some(gc_view::instance_for(&doc.print, i as usize)),
                _ => None,
            };
            let view = self.renderer.render(
                px,
                &FrameParams {
                    camera: &self.camera,
                    range: start..end,
                    clear,
                    highlight: highlight_instance,
                    show_bed: self.settings.show_bed,
                    max_moves: budget,
                },
            );
            if let Some(state) = frame.wgpu_render_state() {
                let mut egui_renderer = state.renderer.write();
                match self.texture {
                    Some((id, size)) if size == px => {
                        let _ = id;
                    }
                    Some((id, _)) => {
                        egui_renderer.update_egui_texture_from_wgpu_texture(
                            &state.device,
                            view,
                            wgpu::FilterMode::Linear,
                            id,
                        );
                        self.texture = Some((id, px));
                    }
                    None => {
                        let id = egui_renderer.register_native_texture(
                            &state.device,
                            view,
                            wgpu::FilterMode::Linear,
                        );
                        self.texture = Some((id, px));
                    }
                }
            }
            self.last_key = Some(key);
        }

        if let Some((id, _)) = self.texture {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(id, rect, uv, egui::Color32::WHITE);
        }
        self.overlays(ui, rect);
    }

    fn overlays(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let painter = ui.painter_at(rect);
        let text_color = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let font = egui::FontId::proportional(13.0);

        // Gradient legend.
        if let (Some(legend), Some(_)) = (self.legend, &self.doc) {
            let mode = self.settings.color_mode();
            let bar = egui::Rect::from_min_size(
                rect.left_bottom() + egui::vec2(16.0, -196.0),
                egui::vec2(14.0, 160.0),
            );
            let steps = 40;
            for s in 0..steps {
                let t = s as f32 / (steps - 1) as f32;
                let [r, g, b] = gc_view::gradient(t);
                let y1 = bar.bottom() - bar.height() * s as f32 / steps as f32;
                let y0 = bar.bottom() - bar.height() * (s + 1) as f32 / steps as f32;
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(bar.left(), y0),
                        egui::pos2(bar.right(), y1 + 0.5),
                    ),
                    0.0,
                    egui::Color32::from_rgb(r, g, b),
                );
            }
            for (t, align) in [
                (0.0f32, egui::Align2::LEFT_BOTTOM),
                (0.5, egui::Align2::LEFT_CENTER),
                (1.0, egui::Align2::LEFT_TOP),
            ] {
                let value = legend.min + (legend.max - legend.min) * t;
                let y = bar.bottom() - bar.height() * t;
                painter.text(
                    egui::pos2(bar.right() + 6.0, y),
                    align,
                    format!("{value:.1} {}", mode.unit()),
                    font.clone(),
                    text_color,
                );
            }
            painter.text(
                bar.left_top() + egui::vec2(0.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                mode.label(),
                font.clone(),
                text_color,
            );
        }

        if let Some(loading) = &self.loading {
            let frac = loading.progress.fraction();
            let name = loading
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let panel = egui::Rect::from_center_size(rect.center(), egui::vec2(360.0, 84.0));
            let mut cancel = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(panel.width() - 24.0);
                    ui.label(format!("Loading {name}…"));
                    ui.add(egui::ProgressBar::new(frac).show_percentage());
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if cancel {
                loading.cancel();
            }
        } else if self.doc.is_none() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop a G-code file here, or press Ctrl+O",
                egui::FontId::proportional(20.0),
                weak,
            );
        }

        if let Some(error) = self.error.clone() {
            let panel = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(16.0, 16.0),
                egui::vec2(rect.width().min(640.0) - 32.0, 60.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, &error);
                        if ui.button("Dismiss").clicked() {
                            self.error = None;
                        }
                    });
                });
            });
        }

        // Dropping a file onto the window.
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(120));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to open",
                egui::FontId::proportional(26.0),
                egui::Color32::WHITE,
            );
        }

        painter.text(
            rect.right_bottom() + egui::vec2(-10.0, -8.0),
            egui::Align2::RIGHT_BOTTOM,
            "drag: rotate · right-drag or shift-drag: move · wheel: zoom · double-click: fit",
            egui::FontId::proportional(11.0),
            weak,
        );
    }
}

/// What `--screenshot` should show before it takes the picture.
pub struct SelfTestOptions {
    pub out: PathBuf,
    pub color: Option<ColorMode>,
    pub layer: Option<usize>,
    pub light: bool,
}

struct SelfTest {
    path: PathBuf,
    layer: Option<usize>,
    frames: u32,
    image: Option<std::sync::mpsc::Receiver<Arc<egui::ColorImage>>>,
}

impl App {
    fn self_test(&mut self, ctx: &egui::Context) {
        let Some(test) = &mut self.screenshot else {
            return;
        };
        if let Some(error) = &self.error {
            eprintln!("gcode-cad: {error}");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if let Some(Ok(image)) = test.image.as_ref().map(|rx| rx.try_recv()) {
            match save_png(&test.path, &image) {
                Ok(()) => println!(
                    "{}: {}x{}",
                    test.path.display(),
                    image.width(),
                    image.height()
                ),
                Err(e) => eprintln!("gcode-cad: {}: {e}", test.path.display()),
            }
            self.screenshot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.loading.is_none() && test.image.is_none() {
            // Give the layout and the full-detail frame a moment to settle.
            test.frames += 1;
            if test.frames == 1 {
                // Put the sliders somewhere in the middle of the chosen layer.
                if let (Some(layer), Some(doc)) = (test.layer, &self.doc) {
                    let layer = layer.clamp(1, doc.print.layers.len().max(1)) - 1;
                    self.layer = layer;
                    self.move_pos = layer_len(&doc.print, layer) * 2 / 3;
                }
            }
            if test.frames == 30 {
                let (tx, rx) = std::sync::mpsc::channel();
                test.image = Some(rx);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image| {
                        let _ = tx.send(image);
                    }),
                ));
            }
        }
        ctx.request_repaint();
    }
}

fn save_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    writer.write_image_data(&bytes).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

fn layer_len(print: &Print, layer: usize) -> u32 {
    print.layers.get(layer).map_or(0, |l| l.end - l.first)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loading(&ctx);

        let dropped: Option<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.open(&path, &ctx);
        }
        self.file_dialog.update(&ctx);
        if let Some(path) = self.file_dialog.take_picked() {
            self.open(&path, &ctx);
        }
        self.handle_keys(&ctx);
        self.self_test(&ctx);

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(3.0);
            self.toolbar(ui);
            ui.add_space(3.0);
        });
        egui::Panel::bottom("sliders").show(ui, |ui| {
            ui.add_space(5.0);
            self.sliders(ui);
            ui.add_space(5.0);
        });
        egui::Panel::left("line-types-panel")
            .default_size(250.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.line_types(ui));
            });
        egui::Panel::right("estimates-panel")
            .default_size(290.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.estimates(ui));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.viewport(ui, frame));
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.ephemeral {
            return;
        }
        eframe::set_value(storage, settings::KEY, &self.settings);
    }
}
