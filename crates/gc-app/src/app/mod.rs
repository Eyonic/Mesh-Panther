//! The window: toolbar, line-type list, 3D viewport, the info / edit /
//! G-code panels and the layer and move sliders.

mod blueprint_view;
mod code_view;
mod design_view;
mod help;
mod icons;
mod edit_panel;
mod overlays;
mod paint;
mod printer_view;
mod selftest;
mod slicing;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_file_dialog::FileDialog;
use gc_gcode::{format_duration, Kind, Print};
use gc_view::{Bed, Camera, ColorMode, FrameParams, Legend, Renderer};

use crate::document::{write_atomically, Document, Snapshot};
use crate::edits::{self, EditOp};
use crate::headless::bed_for;
use crate::loader::{Loaded, Loading, Poll, Source};
use crate::settings::{self, Settings};

pub use selftest::SelfTestOptions;
pub use slicing::{install_profile, slice_file, tune_file, use_tuned, SliceSettings};

/// While the camera moves, draw at most this many moves per frame.
const MOVING_BUDGET: u32 = 1_500_000;

pub fn run(file: Option<PathBuf>) -> Result<(), String> {
    run_with(file, None)
}

/// With `selftest`, the window opens `file`, runs the given steps, saves a
/// picture of itself and closes. Used to check the real window without
/// anyone at the screen.
pub fn run_with(file: Option<PathBuf>, selftest: Option<SelfTestOptions>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("gcode-cad")
            .with_app_id("gcode-cad")
            .with_inner_size([1500.0, 950.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "gcode-cad",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, file, selftest)?))),
    )
    .map_err(|e| e.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Info,
    Edit,
    Code,
}

/// How a finished background load changes the undo history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum History {
    Edit,
    Undo,
    Redo,
}

enum JobKind {
    Open(PathBuf),
    /// New text for the open document.
    Replace {
        label: String,
        history: History,
    },
}

struct Job {
    loading: Loading,
    kind: JobKind,
    name: String,
}

/// Something that would throw away unsaved changes, waiting for an answer.
enum Confirm {
    Open(PathBuf),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogPurpose {
    Open,
    SaveAs,
    /// A photo for one drawing, or for a new blueprint.
    Photo(Option<gc_blueprint::View>),
    SaveStl,
    BlueprintGcode,
    /// Another part's file, to show with the one being drawn.
    FitWith,
    /// From the design screen: sliced G-code, an STL, or the design alone.
    DesignGcode,
    DesignStl,
    DesignSave,
    /// Another design's file, to show beside the part being designed.
    DesignBeside,
    /// A sliced G-code file to take the printer's slicer settings from.
    SliceProfile,
    /// An STL file to print on the same bed as the part.
    PlatePart,
    PlateZone,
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
    show_seams: bool,
    show_mesh: bool,
    dark: bool,
    budget: Option<u32>,
    generation: u64,
}

pub struct App {
    settings: Settings,
    renderer: Renderer,
    texture: Option<(egui::TextureId, [u32; 2])>,
    camera: Camera,
    doc: Option<Document>,
    job: Option<Job>,
    error: Option<String>,
    /// A short note about the last action, shown in the bottom bar.
    status: Option<(String, Instant)>,
    file_dialog: FileDialog,
    photo_dialog: FileDialog,
    dialog_purpose: DialogPurpose,
    /// The blueprint screen, when it is open.
    blueprint: Option<blueprint_view::Session>,
    /// The blueprint stored in the open G-code file.
    doc_blueprint: Option<gc_blueprint::Blueprint>,
    /// The design screen, when it is open.
    design: Option<design_view::Session>,
    /// The design stored in the open G-code file.
    doc_model: Option<gc_model::Model>,
    printer: printer_view::PrinterPanel,
    /// A click under the print settings, handled after the panels.
    profile_action: Option<slicing::ProfileAction>,
    /// "Make G-code and print" was clicked: the next G-code made goes to
    /// the printer's send dialog.
    print_wanted: bool,
    /// The file being made for that; the dialog opens once it is loaded.
    print_after: Option<PathBuf>,
    confirm: Option<Confirm>,
    allow_close: bool,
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
    /// The part as it was last given to the renderer, and which paint
    /// (if any) is on it there.
    solid_shown: (Vec<[[f32; 3]; 3]>, Vec<[u8; 4]>),
    painted_shown: Option<u64>,
    generation: u64,
    last_camera_motion: Instant,
    pending_fit: bool,
    tab: Tab,
    form: edit_panel::EditForm,
    code: code_view::CodeState,
    /// Print simulation: running, speed-up factor, and time into the
    /// current move in print seconds.
    playing: bool,
    play_speed: f32,
    play_clock: f64,
    selftest: Option<selftest::SelfTest>,
    /// A self-test run must not overwrite the user's saved settings.
    ephemeral: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        file: Option<PathBuf>,
        selftest: Option<SelfTestOptions>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let render_state = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("the graphics backend (wgpu) is not available")?;
        let mut settings: Settings = cc
            .storage
            .and_then(|s| eframe::get_value(s, settings::KEY))
            .unwrap_or_default();
        // (Once: settings kept from before the own slicer was the
        // standard still say PrusaSlicer. The box can be unticked again.)
        if !settings.own_slicer_standard {
            settings.slice.own = true;
            settings.own_slicer_standard = true;
        }
        if let Some(test) = &selftest {
            settings = Settings::default();
            if let Some(mode) = test.color {
                settings.set_color_mode(mode);
            }
            // (A picture shows the guide unless asked otherwise, whatever
            // this computer has stored.)
            settings.guide = !test.no_guide;
            cc.egui_ctx.set_theme(if test.light {
                egui::Theme::Light
            } else {
                egui::Theme::Dark
            });
        }
        let renderer = Renderer::new(&render_state.device, &render_state.queue);
        let mut file_dialog = FileDialog::new()
            .add_file_filter_extensions("G-code, STL and STEP", vec!["gcode", "gco", "g", "gc", "nc", "stl", "step", "stp"])
            .default_file_filter("G-code, STL and STEP");
        if let Some(dir) = settings.last_dir.clone().filter(|d| d.is_dir()) {
            file_dialog = file_dialog.initial_directory(dir);
        }
        let mut photo_dialog = FileDialog::new()
            .id(egui::Id::unique("photo-dialog"))
            .title("Choose a photo")
            .add_file_filter_extensions(
                "Pictures",
                vec!["png", "jpg", "jpeg", "webp", "bmp", "gif"],
            )
            .default_file_filter("Pictures");
        if let Some(dir) = settings.last_dir.clone().filter(|d| d.is_dir()) {
            photo_dialog = photo_dialog.initial_directory(dir);
        }
        let bed = Bed {
            min: [0.0, 0.0],
            max: [settings.bed[0], settings.bed[1]],
            height: settings.bed[2],
        };
        let mut camera = Camera::default();
        let (min, max) = bed.bounds();
        camera.fit(min, glam::Vec3::new(max.x, max.y, 0.0), 1.5);
        // With a printer profile and untouched print settings, start from
        // what the profile says.
        if settings.slice == SliceSettings::default() {
            if let Some(ini) = slicing::profile().and_then(|p| std::fs::read_to_string(p).ok()) {
                settings.slice = slicing::settings_from_profile(&ini);
            }
        }
        let ephemeral = selftest.is_some();
        let printer = printer_view::PrinterPanel::new(&settings.printer);
        let tab = selftest.as_ref().and_then(|t| t.tab).unwrap_or(Tab::Info);
        let mut app = App {
            settings,
            renderer,
            texture: None,
            camera,
            doc: None,
            job: None,
            error: None,
            status: None,
            file_dialog,
            photo_dialog,
            dialog_purpose: DialogPurpose::Open,
            blueprint: None,
            doc_blueprint: None,
            design: None,
            doc_model: None,
            printer,
            profile_action: None,
            print_wanted: false,
            print_after: None,
            confirm: None,
            allow_close: false,
            layer: 0,
            single_layer: false,
            move_pos: 0,
            legend: None,
            bed,
            bed_dark: None,
            last_key: None,
            generation: 0,
            solid_shown: (Vec::new(), Vec::new()),
            painted_shown: None,
            last_camera_motion: Instant::now(),
            pending_fit: false,
            tab,
            form: edit_panel::EditForm::default(),
            code: code_view::CodeState::default(),
            playing: false,
            play_speed: 60.0,
            play_clock: 0.0,
            selftest: selftest.map(selftest::SelfTest::new),
            ephemeral,
        };
        match file {
            Some(path) => app.open(&path, &cc.egui_ctx),
            None if !app.ephemeral => app.recover_design(),
            None => {}
        }
        Ok(app)
    }

    fn say(&mut self, message: impl Into<String>) {
        self.status = Some((message.into(), Instant::now()));
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    // ---- opening, saving, undo ------------------------------------------

    /// Open a file, asking first when there are unsaved changes.
    fn request_open(&mut self, path: &Path, ctx: &egui::Context) {
        if self.design.as_ref().is_some_and(|s| s.dirty) {
            self.error = Some("Save or close the design before opening another file".into());
        } else if self.doc.as_ref().is_some_and(|d| d.dirty) && !blueprint_view::is_picture(path)
        {
            self.confirm = Some(Confirm::Open(path.to_path_buf()));
        } else {
            self.open(path, ctx);
        }
    }

    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if blueprint_view::is_picture(path) {
            self.blueprint_from_photo(path);
            return;
        }
        if gc_blueprint::import::is_body(path) {
            self.blueprint_from_stl(path);
            return;
        }
        // "new:example" and "new:empty" start a design instead of a file.
        // "new:drawing" starts an empty blueprint, "new:drawing:NAME" an example.
        if let Some(kind) = path.to_str().and_then(|p| p.strip_prefix("new:drawing")) {
            let name = kind.strip_prefix(':').map(|n| n.replace('-', " "));
            self.new_blueprint(name.as_deref());
            return;
        }
        if let Some(kind) = path.to_str().and_then(|p| p.strip_prefix("new:")) {
            self.new_design((kind != "empty").then_some(kind));
            return;
        }
        if self.blueprint.is_some() {
            self.leave_blueprint();
        }
        if self.design.is_some() {
            self.leave_design();
        }
        if let Some(old) = &self.job {
            old.loading.cancel();
        }
        self.error = None;
        self.playing = false;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.start_job(
            Source::File(path.to_path_buf()),
            JobKind::Open(path.to_path_buf()),
            name,
            ctx,
        );
    }

    fn start_job(&mut self, source: Source, kind: JobKind, name: String, ctx: &egui::Context) {
        let wake = ctx.clone();
        let loading = Loading::start(
            source,
            self.settings.color_mode(),
            self.settings.visible(),
            move || wake.request_repaint(),
        );
        self.job = Some(Job {
            loading,
            kind,
            name,
        });
    }

    /// Run an edit on the open document. The result is parsed in the
    /// background and swapped in when ready; the old text goes on the undo
    /// list.
    fn apply_edit(&mut self, op: &EditOp, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        match edits::apply(&doc.view(), op) {
            Ok((text, _)) if text == *doc.text => self.say("Nothing changed"),
            Ok((text, label)) => {
                self.error = None;
                self.playing = false;
                let name = doc.file_name();
                self.start_job(
                    Source::Memory(Arc::new(text)),
                    JobKind::Replace {
                        label,
                        history: History::Edit,
                    },
                    name,
                    ctx,
                );
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn undo(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        if let Some(last) = doc.undo.last() {
            let (text, label, name) = (last.text.clone(), last.label.clone(), doc.file_name());
            self.start_job(
                Source::Memory(text),
                JobKind::Replace {
                    label,
                    history: History::Undo,
                },
                name,
                ctx,
            );
        }
    }

    fn redo(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        if let Some(last) = doc.redo.last() {
            let (text, label, name) = (last.text.clone(), last.label.clone(), doc.file_name());
            self.start_job(
                Source::Memory(text),
                JobKind::Replace {
                    label,
                    history: History::Redo,
                },
                name,
                ctx,
            );
        }
    }

    fn save(&mut self, ctx: &egui::Context) {
        let Some(doc) = &self.doc else { return };
        let path = doc.path.clone();
        self.save_to(&path, ctx);
    }

    fn save_to(&mut self, path: &Path, ctx: &egui::Context) {
        let Some(doc) = &mut self.doc else { return };
        match write_atomically(path, &doc.text) {
            Ok(()) => {
                doc.path = path.to_path_buf();
                doc.dirty = false;
                let name = doc.file_name();
                self.settings.remember_file(path);
                self.say(format!("Saved {}", path.display()));
                self.update_title(ctx, &name, false);
            }
            Err(e) => self.error = Some(format!("Could not save {}: {e}", path.display())),
        }
    }

    fn update_title(&self, ctx: &egui::Context, name: &str, dirty: bool) {
        let star = if dirty { "*" } else { "" };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{star}{name} - gcode-cad"
        )));
    }

    /// Put freshly loaded data on the GPU.
    fn install(&mut self, loaded: &Loaded) {
        self.renderer
            .set_toolpath(&loaded.instances, &loaded.colors);
        self.renderer.set_markers(
            &loaded.seam_instances,
            [255, 255, 255, 255],
            loaded.seams.clone(),
        );
        self.legend = loaded.legend;
        self.generation += 1;
    }

    fn finish_job(&mut self, kind: JobKind, loaded: Loaded, ctx: &egui::Context) {
        self.install(&loaded);
        // A stored blueprint sits at the end of the file.
        let tail = &loaded.text[loaded.text.len().saturating_sub(256 * 1024)..];
        self.doc_blueprint = gc_blueprint::extract(tail);
        // (And the patch painted on the part: that of this file, or none.)
        if let Ok(mut patch) = slicing::patch().lock() {
            *patch = slicing::Patch::read(tail).unwrap_or_default();
        }
        self.doc_model = gc_model::extract(tail);
        // A file with a design but nothing to print opens in the designer.
        let design_only = loaded.print.moves.is_empty() && self.doc_model.is_some();
        // Colours were computed for the settings at the time loading began.
        let stale = loaded.color_mode != self.settings.color_mode()
            || loaded.visible != self.settings.visible();
        let view = edits::DocView {
            text: &loaded.text,
            starts: &loaded.starts,
            print: &loaded.print,
            sections: &loaded.sections,
        };
        let body_bounds = edits::body_bounds(&view);
        match kind {
            JobKind::Open(path) => {
                self.settings.remember_file(&path);
                self.doc = Some(Document {
                    path,
                    text: loaded.text,
                    starts: loaded.starts,
                    print: loaded.print,
                    sections: loaded.sections,
                    insertions: loaded.insertions,
                    seams: loaded.seams,
                    body_bounds,
                    load_seconds: loaded.seconds,
                    dirty: false,
                    undo: Vec::new(),
                    redo: Vec::new(),
                });
                let print = self.doc.as_ref().unwrap().print.clone();
                self.layer = print.layers.len().saturating_sub(1);
                self.move_pos = layer_len(&print, self.layer);
                self.single_layer = false;
                self.pending_fit = true;
                self.code = code_view::CodeState::default();
            }
            JobKind::Replace { label, history } => {
                let Some(doc) = &mut self.doc else { return };
                let old = std::mem::replace(&mut doc.text, loaded.text);
                doc.starts = loaded.starts;
                doc.print = loaded.print;
                doc.sections = loaded.sections;
                doc.insertions = loaded.insertions;
                doc.seams = loaded.seams;
                doc.body_bounds = body_bounds;
                doc.dirty = true;
                let message = match history {
                    History::Edit => {
                        Document::push_undo(
                            &mut doc.undo,
                            Snapshot {
                                text: old,
                                label: label.clone(),
                            },
                        );
                        doc.redo.clear();
                        label
                    }
                    History::Undo => {
                        doc.undo.pop();
                        Document::push_undo(
                            &mut doc.redo,
                            Snapshot {
                                text: old,
                                label: label.clone(),
                            },
                        );
                        format!("Undid: {label}")
                    }
                    History::Redo => {
                        doc.redo.pop();
                        Document::push_undo(
                            &mut doc.undo,
                            Snapshot {
                                text: old,
                                label: label.clone(),
                            },
                        );
                        format!("Redid: {label}")
                    }
                };
                // Stay on the same layer and move where that still makes sense.
                let print = doc.print.clone();
                self.layer = self.layer.min(print.layers.len().saturating_sub(1));
                self.move_pos = self.move_pos.min(layer_len(&print, self.layer));
                self.code.editing = None;
                self.say(message);
            }
        }
        let doc = self.doc.as_ref().expect("a document was just installed");
        let (name, dirty) = (doc.file_name(), doc.dirty);
        self.update_title(ctx, &name, dirty);
        self.update_bed();
        self.form.sync_with(self.doc.as_ref().unwrap(), self.layer);
        if stale {
            self.recolor();
        }
        if design_only {
            self.edit_design();
        }
    }

    /// Open the design stored in the open file.
    fn edit_design(&mut self) {
        let (Some(model), Some(doc)) = (self.doc_model.clone(), &self.doc) else {
            return;
        };
        let path = doc.path.clone();
        self.enter_design(design_view::Session::new(model, Some(path)));
    }

    /// The same, at its second step: on the bed.
    fn edit_design_on_bed(&mut self) {
        self.edit_design();
        if let Some(session) = &mut self.design {
            session.stage = design_view::Stage::Bed;
            self.settings.show_bed = true;
        }
    }

    /// Take the printer's slicer settings from a G-code file PrusaSlicer
    /// made.
    fn take_profile(&mut self, path: &Path) {
        let result = slicing::install_profile(path);
        match result {
            Ok(ini) => {
                self.settings.slice = slicing::settings_from_profile(&ini);
                self.say("New parts are now sliced with that file's printer settings");
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn handle_profile_action(&mut self) {
        match self.profile_action.take() {
            Some(slicing::ProfileAction::Pick) => {
                self.dialog_purpose = DialogPurpose::SliceProfile;
                self.file_dialog.pick_file();
            }
            Some(slicing::ProfileAction::AddPart) => {
                self.dialog_purpose = DialogPurpose::PlatePart;
                self.file_dialog.pick_file();
            }
            Some(slicing::ProfileAction::AddZone) => {
                self.dialog_purpose = DialogPurpose::PlateZone;
                self.file_dialog.pick_file();
            }
            Some(slicing::ProfileAction::Forget) => {
                let _ = std::fs::remove_file(slicing::profile_path());
                self.settings.slice = SliceSettings::default();
                self.say("Back to PrusaSlicer's standard settings");
            }
            None => {}
        }
    }

    /// True when the 3D view shows a solid instead of the toolpath.
    fn solid_mode(&self) -> bool {
        self.blueprint.is_some() || self.design.is_some()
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
            Some(doc) => bed_for(
                &doc.print,
                self.settings.bed,
                self.settings.bed_from_file,
                false,
            ),
            None => Bed {
                min: [0.0, 0.0],
                max: [self.settings.bed[0], self.settings.bed[1]],
                height: self.settings.bed[2],
            },
        };
        self.bed_dark = None;
    }

    /// True when part of the print body lies outside the bed.
    fn outside_bed(&self) -> bool {
        let Some((min, max)) = self.doc.as_ref().and_then(|d| d.body_bounds) else {
            return false;
        };
        let tol = 0.01;
        min[0] < self.bed.min[0] as f64 - tol
            || min[1] < self.bed.min[1] as f64 - tol
            || max[0] > self.bed.max[0] as f64 + tol
            || max[1] > self.bed.max[1] as f64 + tol
            || self
                .doc
                .as_ref()
                .and_then(|d| d.print.stats.bounds)
                .is_some_and(|b| b.1[2] > self.bed.height + 0.01)
    }

    fn fit(&mut self, aspect: f32) {
        if let Some((min, max)) = self.blueprint_bounds().or_else(|| self.design_bounds()) {
            self.camera.fit(min, max, aspect);
            return;
        }
        let (min, max) = match self.doc.as_ref().and_then(|d| d.print.stats.bounds) {
            Some((min, max)) => (glam::Vec3::new(min[0], min[1], 0.0), glam::Vec3::from(max)),
            None => {
                let (min, max) = self.bed.bounds();
                (min, glam::Vec3::new(max.x, max.y, 0.0))
            }
        };
        self.camera.fit(min, max, aspect);
    }

    // ---- what is shown ---------------------------------------------------

    /// Moves `start..end` currently shown, and the scrubber's move if it is
    /// not at the very end of the print.
    fn shown_range(&self) -> (u32, u32, Option<u32>) {
        if self.solid_mode() {
            return (0, 0, None);
        }
        let Some(doc) = &self.doc else {
            return (0, 0, None);
        };
        let print = &doc.print;
        if print.layers.is_empty() {
            return (0, print.moves.len() as u32, None);
        }
        let layer = self.layer.min(print.layers.len() - 1);
        let top = print.layers[layer];
        let start = if self.single_layer { top.first } else { 0 };
        let end = (top.first + self.move_pos).clamp(top.first, top.end);
        let at_end = layer + 1 == print.layers.len() && end == top.end;
        let highlight = (!at_end && end > start).then(|| end - 1);
        (start, end, highlight)
    }

    /// The move the scrubber is on.
    fn current_move(&self) -> Option<usize> {
        let doc = self.doc.as_ref()?;
        let top = doc.print.layers.get(self.layer)?;
        (self.move_pos > 0).then(|| (top.first + self.move_pos - 1) as usize)
    }

    /// Put the sliders on move `index`.
    fn select_move(&mut self, index: usize) {
        let Some(doc) = &self.doc else { return };
        let Some(m) = doc.print.moves.get(index) else {
            return;
        };
        let layer = (m.layer as usize).min(doc.print.layers.len().saturating_sub(1));
        if let Some(l) = doc.print.layers.get(layer) {
            self.layer = layer;
            self.move_pos = (index as u32 + 1)
                .saturating_sub(l.first)
                .min(l.end - l.first);
        }
        self.playing = false;
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else {
            return;
        };
        match job.loading.poll() {
            Poll::Pending => ctx.request_repaint_after(Duration::from_millis(60)),
            Poll::Done(loaded) => {
                let job = self.job.take().expect("job was just polled");
                self.finish_job(job.kind, *loaded, ctx);
            }
            Poll::Failed(e) => {
                self.job = None;
                self.error = Some(e);
            }
            Poll::Cancelled => self.job = None,
        }
    }

    /// Advance the print simulation by the time since the last frame.
    fn advance_playback(&mut self, ctx: &egui::Context) {
        if !self.playing {
            return;
        }
        let Some(doc) = &self.doc else {
            self.playing = false;
            return;
        };
        let print = doc.print.clone();
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        self.play_clock += dt * self.play_speed as f64;
        let mut steps = 0;
        loop {
            let Some(top) = print.layers.get(self.layer) else {
                self.playing = false;
                break;
            };
            let len = top.end - top.first;
            if self.move_pos >= len {
                if self.layer + 1 < print.layers.len() {
                    self.layer += 1;
                    self.move_pos = 0;
                    continue;
                }
                self.playing = false;
                self.play_clock = 0.0;
                break;
            }
            let next = (top.first + self.move_pos) as usize;
            let t = print.times[next] as f64;
            steps += 1;
            if self.play_clock < t || steps > 400_000 {
                break;
            }
            self.play_clock -= t;
            self.move_pos += 1;
        }
        ctx.request_repaint();
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let cmd = ctx.input(|i| i.modifiers.command);
        let shift = ctx.input(|i| i.modifiers.shift);
        let pressed = |key: egui::Key| ctx.input(|i| i.key_pressed(key));
        // File and history shortcuts work even while typing in a field.
        if cmd && pressed(egui::Key::O) {
            self.dialog_purpose = DialogPurpose::Open;
            self.file_dialog.pick_file();
        }
        if cmd && pressed(egui::Key::S) {
            if self.design.is_some() {
                self.design_save(ctx);
            } else if shift {
                self.dialog_purpose = DialogPurpose::SaveAs;
                self.file_dialog.save_file();
            } else {
                self.save(ctx);
            }
        }
        if self.design.is_some() {
            self.design_keys(ctx);
            return;
        }
        if self.blueprint.is_some() {
            self.blueprint_keys(ctx);
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if cmd && pressed(egui::Key::Z) {
            if shift {
                self.redo(ctx);
            } else {
                self.undo(ctx);
            }
        }
        if cmd && pressed(egui::Key::Y) {
            self.redo(ctx);
        }
        if cmd {
            return;
        }
        if pressed(egui::Key::F) {
            self.pending_fit = true;
        }
        if pressed(egui::Key::T) {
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
        if pressed(egui::Key::Space) {
            self.toggle_play(&print);
        }
        if pressed(egui::Key::ArrowUp) && self.layer + 1 < layers {
            self.layer += 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        if pressed(egui::Key::ArrowDown) && self.layer > 0 {
            self.layer -= 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        if pressed(egui::Key::Home) {
            self.layer = 0;
            self.move_pos = layer_len(&print, 0);
        }
        if pressed(egui::Key::End) {
            self.layer = layers - 1;
            self.move_pos = layer_len(&print, self.layer);
        }
        let step = if shift { 25 } else { 1 };
        if pressed(egui::Key::ArrowLeft) {
            self.move_pos = self.move_pos.saturating_sub(step);
            self.playing = false;
        }
        if pressed(egui::Key::ArrowRight) {
            self.move_pos = (self.move_pos + step).min(layer_len(&print, self.layer));
            self.playing = false;
        }
    }

    fn toggle_play(&mut self, print: &Print) {
        self.playing = !self.playing;
        self.play_clock = 0.0;
        // Starting at the very end plays the print from the beginning.
        let at_end =
            self.layer + 1 >= print.layers.len() && self.move_pos >= layer_len(print, self.layer);
        if self.playing && at_end {
            self.layer = 0;
            self.move_pos = 0;
        }
    }

    // ---- panels ----------------------------------------------------------

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            // A file made from a design: the same three steps as in the
            // designer, with this one, the layers and the printer, lit.
            if self.doc_model.is_some() {
                if ui
                    .selectable_label(false, "1  Design")
                    .on_hover_text("Back to the shape of the part: this file remembers its design")
                    .clicked()
                {
                    self.edit_design();
                    return;
                }
                ui.weak("›");
                if ui
                    .selectable_label(false, "2  On the bed")
                    .on_hover_text("Back to how the part lies on the bed and to the print settings")
                    .clicked()
                {
                    self.edit_design_on_bed();
                    return;
                }
                ui.weak("›");
                let _ = ui
                    .selectable_label(true, "3  Print")
                    .on_hover_text("The G-code as it will be printed, layer by layer. Send it with the printer button.");
                ui.separator();
            }
            if icons::button(ui, "Open…")
                .on_hover_text("Open a G-code file (Ctrl+O)")
                .clicked()
            {
                self.dialog_purpose = DialogPurpose::Open;
                self.file_dialog.pick_file();
            }
            let recent: Vec<PathBuf> = self.settings.recent.clone();
            ui.add_enabled_ui(!recent.is_empty(), |ui| {
                icons::menu(ui, "Recent", |ui| {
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
                            self.request_open(path, &ctx);
                            ui.close();
                        }
                    }
                });
            });
            if icons::button(ui, "From photo…")
                .on_hover_text("Turn a photo of a part into a blueprint and a 3D model")
                .clicked()
            {
                self.dialog_purpose = DialogPurpose::Photo(None);
                self.photo_dialog.pick_file();
            }
            icons::menu(ui, "New part", |ui| {
                if icons::with_text(ui, "Empty")
                    .on_hover_text("Start a design from a plain block")
                    .clicked()
                {
                    self.new_design(None);
                    ui.close();
                }
                if icons::with_text(ui, "Drawing")
                    .on_hover_text("Start from a plain block and draw the part from above, the front and the side. No photo needed.")
                    .clicked()
                {
                    self.new_blueprint(None);
                    ui.close();
                }
                ui.menu_button("Drawn examples", |ui| {
                    for name in blueprint_view::examples::NAMES {
                        let mut label = name.to_string();
                        if let Some(first) = label.get_mut(0..1) {
                            first.make_ascii_uppercase();
                        }
                        if ui.button(label).clicked() {
                            self.new_blueprint(Some(name));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                ui.weak("Examples to learn from");
                for model in gc_model::showcase::all() {
                    let name = model.name.clone();
                    let mut label = name.clone();
                    if let Some(first) = label.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    if ui
                        .button(label)
                        .on_hover_text(format!("{} steps; open it and change anything", model.features.len()))
                        .clicked()
                    {
                        self.new_design(Some(&name));
                        ui.close();
                    }
                }
            })
            .on_hover_text("Design a part from steps: blocks, holes, cut-outs");
            if self.doc_model.is_some()
                && icons::button(ui, "Edit design")
                    .on_hover_text("This file was made from a design; open it to change the part")
                    .clicked()
            {
                self.edit_design();
            }
            if let Some(bp) = self.doc_blueprint.clone() {
                if icons::button(ui, "Edit blueprint")
                    .on_hover_text(
                        "This file was made from a blueprint; open it to change the part",
                    )
                    .clicked()
                {
                    let name = self
                        .doc
                        .as_ref()
                        .map(|d| {
                            d.path
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default();
                    self.enter_blueprint(blueprint_view::Session::new(bp, name));
                }
            }
            let (has_doc, dirty, can_undo, can_redo) = match &self.doc {
                Some(d) => (true, d.dirty, !d.undo.is_empty(), !d.redo.is_empty()),
                None => (false, false, false, false),
            };
            let idle = !self.busy();
            if icons::enabled(ui, has_doc && dirty && idle, "Save")
                .on_hover_text("Save over the open file (Ctrl+S)")
                .clicked()
            {
                self.save(&ctx);
            }
            if icons::enabled(ui, has_doc && idle, "Save as…")
                .on_hover_text("Save under another name (Ctrl+Shift+S)")
                .clicked()
            {
                self.dialog_purpose = DialogPurpose::SaveAs;
                self.file_dialog.save_file();
            }
            ui.separator();
            let undo_tip = self
                .doc
                .as_ref()
                .and_then(|d| d.undo.last())
                .map(|s| format!("Undo: {} (Ctrl+Z)", s.label));
            if icons::enabled(ui, can_undo && idle, "Undo")
                .on_hover_text(undo_tip.unwrap_or("Nothing to undo".into()))
                .clicked()
            {
                self.undo(&ctx);
            }
            let redo_tip = self
                .doc
                .as_ref()
                .and_then(|d| d.redo.last())
                .map(|s| format!("Redo: {} (Ctrl+Shift+Z)", s.label));
            if icons::enabled(ui, can_redo && idle, "Redo")
                .on_hover_text(redo_tip.unwrap_or("Nothing to redo".into()))
                .clicked()
            {
                self.redo(&ctx);
            }
            ui.separator();
            if icons::button(ui, "Fit")
                .on_hover_text("Fit the print in the view (F, or double-click)")
                .clicked()
            {
                self.pending_fit = true;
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
            icons::toggle(ui, &mut self.settings.show_bed, "Bed");
            icons::toggle(ui, &mut self.settings.show_seams, "Seams")
                .on_hover_text("Mark where each outer wall loop starts");
            ui.separator();
            let label = if self.printer.is_printing() {
                "Printer (printing)"
            } else {
                "Printer"
            };
            if icons::selectable_named(ui, self.printer.open, "printer", label)
                .on_hover_text("See the printer and send this file to it")
                .clicked()
            {
                self.printer.open = !self.printer.open;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::widgets::global_theme_preference_buttons(ui);
                help::switch(ui, &mut self.settings.guide);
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
            if icons::button(ui, "Show all").clicked() {
                self.settings.hidden_kinds.clear();
                self.recolor();
            }
            if icons::button(ui, "Only extrusions").clicked() {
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
                ui.label(format_duration(t as f64)).on_hover_text("Written into the file when it was sliced; edits do not update it.");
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
            "{} mm filament, {} g/cm³",
            meta.filament_diameter, meta.filament_density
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
                if let Some((min, max)) = stats.part_bounds.or(stats.bounds) {
                    ui.label("Part size").on_hover_text("The part alone, without the priming line, the skirt and supports");
                    ui.label(format!(
                        "{:.1} × {:.1} × {:.1} mm",
                        max[0] - min[0],
                        max[1] - min[1],
                        max[2]
                    ));
                    ui.end_row();
                }
                if let (Some(_), Some((min, max))) = (stats.part_bounds, stats.bounds) {
                    ui.label("Bed used").on_hover_text("Everything that is printed, the priming line and skirt too: this is what has to fit on the bed");
                    ui.label(format!(
                        "X {:.0} to {:.0}, Y {:.0} to {:.0} mm",
                        min[0], max[0], min[1], max[1]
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
        if self.outside_bed() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "The print does not fit on this bed.",
            );
        }
    }

    fn sliders(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.doc else {
            ui.weak("Open a G-code file to see its layers.");
            return;
        };
        let print = doc.print.clone();
        let layers = print.layers.len();
        if layers == 0 {
            ui.weak("This file has no layers.");
            return;
        }
        self.layer = self.layer.min(layers - 1);
        let width = ui.available_width();
        ui.spacing_mut().slider_width = (width - 560.0).max(120.0);

        ui.horizontal(|ui| {
            ui.add_sized([46.0, 18.0], egui::Label::new("Layer"));
            let mut shown = self.layer + 1;
            if ui.add(egui::Slider::new(&mut shown, 1..=layers)).changed() {
                self.layer = shown - 1;
                self.move_pos = layer_len(&print, self.layer);
                self.playing = false;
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
            if ui
                .add(egui::Slider::new(&mut self.move_pos, 0..=len))
                .changed()
            {
                self.playing = false;
            }
            ui.weak(format!("of {len}"));
            let label = if self.playing { "Pause" } else { "Play" };
            if icons::button(ui, label)
                .on_hover_text("Play the print move by move (Space)")
                .clicked()
            {
                self.toggle_play(&print);
            }
            egui::ComboBox::from_id_salt("play-speed")
                .width(64.0)
                .selected_text(format!("{}×", self.play_speed))
                .show_ui(ui, |ui| {
                    for s in [1.0, 10.0, 60.0, 300.0, 1000.0] {
                        ui.selectable_value(&mut self.play_speed, s, format!("{s}×"));
                    }
                });
        });
        ui.horizontal(|ui| {
            match self.current_move() {
                Some(i) => {
                    let m = &print.moves[i];
                    let mut text =
                        format!("Line {} · {} · {:.0} mm/s", m.line, m.kind.label(), m.feed);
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
                }
                None => {
                    ui.weak("Start of the layer");
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some((message, when)) = &self.status {
                    if when.elapsed() < Duration::from_secs(8) {
                        ui.label(message);
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                }
            });
        });
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            icons::value(ui, &mut self.tab, Tab::Info, "Info");
            icons::value(ui, &mut self.tab, Tab::Edit, "Edit");
            icons::value(ui, &mut self.tab, Tab::Code, "G-code");
            if self.doc.as_ref().is_some_and(|d| d.dirty) {
                ui.weak("unsaved changes");
            }
        });
        ui.separator();
        match self.tab {
            Tab::Info => {
                egui::ScrollArea::vertical()
                    .id_salt("info-scroll")
                    .show(ui, |ui| self.estimates(ui));
            }
            Tab::Edit => {
                egui::ScrollArea::vertical()
                    .id_salt("edit-scroll")
                    .show(ui, |ui| self.edit_panel(ui));
            }
            Tab::Code => self.code_view(ui),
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

        // The view cube takes clicks before the camera does.
        let cube_used = self.view_cube_click(ui, rect, &response);

        // With a shape tool, a drag on the part draws on it.
        let camera = self.camera;
        // (A brush for a patch that is made differently goes first.)
        let painting = !cube_used && self.paint_on_part(ui, &response, rect, aspect);
        // (A drag that begins on another object slides that object.)
        let sliding = !painting
            && !cube_used
            && self.blueprint_move_other(&response, |pos| {
                let ndc = glam::Vec2::new(
                    (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
                    1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
                );
                let back = camera.view_proj(aspect).inverse();
                let from = back.project_point3(ndc.extend(0.0));
                (from, (back.project_point3(ndc.extend(1.0)) - from).normalize_or_zero())
            });
        let drawing = !painting
            && !sliding
            && !cube_used
            && self.blueprint_draw_on_part(ui, &response, |pos| {
                let ndc = glam::Vec2::new(
                    (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
                    1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
                );
                let back = camera.view_proj(aspect).inverse();
                let from = back.project_point3(ndc.extend(0.0));
                (from, (back.project_point3(ndc.extend(1.0)) - from).normalize_or_zero())
            }, |p| {
                let c = camera.view_proj(aspect) * p.extend(1.0);
                (c.w > 1e-4).then(|| {
                    egui::pos2(
                        rect.left() + (c.x / c.w * 0.5 + 0.5) * rect.width(),
                        rect.top() + (0.5 - c.y / c.w * 0.5) * rect.height(),
                    )
                })
            });

        // Camera input.
        let before = self.camera;
        let shift = ui.input(|i| i.modifiers.shift);
        let drag = response.drag_delta() * ppp;
        if drawing || painting || sliding {
        } else if response.dragged_by(egui::PointerButton::Primary) && !shift {
            self.camera.orbit(drag.x, drag.y);
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged_by(egui::PointerButton::Primary) && shift)
        {
            self.camera.pan(drag.x, drag.y, px[1] as f32);
        }
        if response.hovered() {
            let (scroll, pinch, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta().y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let factor = (-scroll * 0.0025).exp() / pinch;
            if factor != 1.0 {
                let ndc = match pointer {
                    Some(p) => [
                        ((p.x - rect.left()) / rect.width()) * 2.0 - 1.0,
                        1.0 - ((p.y - rect.top()) / rect.height()) * 2.0,
                    ],
                    None => [0.0, 0.0],
                };
                self.camera.zoom_at(factor, ndc, aspect);
            }
        }
        if (response.double_clicked() && !cube_used && !self.blueprint_penning()) || self.pending_fit {
            self.pending_fit = false;
            self.fit(aspect);
        } else if self.blueprint_penning() {
            // (The pen's clicks were taken above.)
        } else if response.clicked() && !cube_used && !painting && self.blueprint.is_some() {
            // A click on the part puts the selected shape on that face.
            if let Some(pos) = response.interact_pointer_pos() {
                let ndc = glam::Vec2::new(
                    (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
                    1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
                );
                let back = self.camera.view_proj(aspect).inverse();
                let from = back.project_point3(ndc.extend(0.0));
                let to = back.project_point3(ndc.extend(1.0));
                self.blueprint_click(from, (to - from).normalize_or_zero());
            }
        } else if response.clicked() && !cube_used {
            // A single click selects the move under the mouse.
            if let (Some(doc), Some(pos)) = (&self.doc, response.interact_pointer_pos()) {
                let (start, end, _) = self.shown_range();
                let cursor = [(pos.x - rect.left()) * ppp, (pos.y - rect.top()) * ppp];
                let hit = gc_view::pick(
                    &doc.print,
                    self.camera.view_proj(aspect),
                    [px[0] as f32, px[1] as f32],
                    cursor,
                    start..end,
                    &self.settings.visible(),
                    7.0 * ppp,
                );
                if let Some(i) = hit {
                    self.select_move(i as usize);
                }
            }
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
            show_seams: self.settings.show_seams,
            show_mesh: self.solid_mode(),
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
                    show_markers: self.settings.show_seams,
                    show_bed: self.settings.show_bed,
                    show_mesh: self.solid_mode(),
                    max_moves: budget,
                },
            );
            if let Some(state) = frame.wgpu_render_state() {
                let mut egui_renderer = state.renderer.write();
                match self.texture {
                    Some((_, size)) if size == px => {}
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
        self.draw_view_cube(ui, rect);
    }

    fn handle_dialogs(&mut self, ctx: &egui::Context) {
        self.file_dialog.update(ctx);
        if let Some(path) = self.file_dialog.take_picked() {
            match self.dialog_purpose {
                DialogPurpose::SaveAs => {
                    let path = if path.extension().is_none() {
                        path.with_extension("gcode")
                    } else {
                        path
                    };
                    self.save_to(&path, ctx);
                }
                DialogPurpose::SaveStl => self.export_stl(&path),
                DialogPurpose::FitWith => self.fit_with(&path),
                DialogPurpose::BlueprintGcode => self.make_gcode(&path, ctx),
                DialogPurpose::DesignGcode => self.design_make_gcode(&path, ctx),
                DialogPurpose::DesignStl => self.design_export_stl(&path),
                DialogPurpose::DesignSave => self.design_save_only(&path),
                DialogPurpose::DesignBeside => self.design_add_beside(&path),
                DialogPurpose::SliceProfile => self.take_profile(&path),
                DialogPurpose::PlatePart => match slicing::add_to_plate(&path) {
                    Ok(done) => self.say(&done),
                    Err(why) => self.say(&why),
                },
                DialogPurpose::PlateZone => match slicing::add_zone(&path, 100.0, 0, false) {
                    Ok(done) => self.say(&done),
                    Err(why) => self.say(&why),
                },
                DialogPurpose::Open | DialogPurpose::Photo(_) => self.request_open(&path, ctx),
            }
        }
        self.photo_dialog.update(ctx);
        if let Some(path) = self.photo_dialog.take_picked() {
            let view = match self.dialog_purpose {
                DialogPurpose::Photo(view) => view,
                _ => None,
            };
            self.photo_picked(view, &path);
        }

        // Closing the window with an unsaved design asks first.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.design.as_ref().is_some_and(|s| s.dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(session) = &mut self.design {
                session.leaving = Some(design_view::Leaving::CloseWindow);
            }
            return;
        }

        // Closing the window with unsaved changes asks first.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.doc.as_ref().is_some_and(|d| d.dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Close);
        }

        let Some(confirm) = &self.confirm else { return };
        let what = match confirm {
            Confirm::Open(_) => "opening another file",
            Confirm::Close => "closing",
        };
        let name = self.doc.as_ref().map(|d| d.file_name()).unwrap_or_default();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved-changes")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Unsaved changes");
            ui.label(format!(
                "{name} has changes that are not saved. Save them before {what}?"
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if icons::button(ui, "Save").clicked() {
                    choice = Some(0);
                }
                if icons::button(ui, "Discard changes").clicked() {
                    choice = Some(1);
                }
                if icons::button(ui, "Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
        let Some(choice) = choice else { return };
        let confirm = self.confirm.take().expect("confirm is set");
        if choice == 2 {
            return;
        }
        if choice == 0 {
            self.save(ctx);
            if self.doc.as_ref().is_some_and(|d| d.dirty) {
                return; // saving failed; the error is on screen
            }
        }
        match confirm {
            Confirm::Open(path) => self.open(&path, ctx),
            Confirm::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn layer_len(print: &Print, layer: usize) -> u32 {
    print.layers.get(layer).map_or(0, |l| l.end - l.first)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.play_mouse(raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        help::set(&ctx, self.settings.guide);
        self.poll_job(&ctx);

        let dropped: Option<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.request_open(&path, &ctx);
        }
        self.handle_dialogs(&ctx);
        self.handle_keys(&ctx);
        self.advance_playback(&ctx);
        self.run_selftest(&ctx);
        self.printer_window(&ctx);
        self.handle_profile_action();

        if self.design.is_some() {
            self.design_screen(ui, frame);
            return;
        }
        if self.blueprint.is_some() {
            egui::Panel::top("toolbar").show(ui, |ui| {
                ui.add_space(3.0);
                self.blueprint_toolbar(ui);
                ui.add_space(3.0);
            });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    if self.blueprint.is_some() {
                        self.blueprint_workspace(ui, frame);
                    }
                });
            return;
        }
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
            .default_size(240.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.line_types(ui));
            });
        egui::Panel::right("right-panel")
            .default_size(430.0)
            .show(ui, |ui| self.right_panel(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.viewport(ui, frame));
    }

    /// A self-test leaves no trace in what the program remembers.
    fn persist_egui_memory(&self) -> bool {
        !self.ephemeral
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.ephemeral {
            return;
        }
        eframe::set_value(storage, settings::KEY, &self.settings);
    }
}
