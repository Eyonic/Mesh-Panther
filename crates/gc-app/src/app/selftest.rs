//! `--screenshot`: drive the real window through a list of steps, save a
//! picture of it and close. This is how the window is checked without
//! anyone at the screen, and it uses the same code paths as the buttons.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use eframe::egui;
use gc_view::ColorMode;

use super::{App, Tab};

pub struct SelfTestOptions {
    pub out: PathBuf,
    pub color: Option<ColorMode>,
    pub layer: Option<usize>,
    pub light: bool,
    pub tab: Option<Tab>,
    /// Edits to apply, in the `--edit` syntax.
    pub ops: Vec<String>,
    /// How many of them to undo again afterwards, and then redo.
    pub undo: usize,
    pub redo: usize,
    pub save_as: Option<PathBuf>,
    /// Select this line (1-based) in the G-code tab.
    pub line: Option<usize>,
    pub seams: bool,
    /// Show the printer window (0), or also its send dialog: 1 send only, 2 print.
    pub printer: Option<u8>,
    /// In blueprint mode: save the solid here.
    pub stl: Option<PathBuf>,
    /// In blueprint mode: other parts shown with it, as FILE@x,y,z[,turn[,over]].
    pub with: Vec<String>,
    /// Mouse actions played in the window before the picture is taken.
    pub mouse: Vec<String>,
    pub turned: bool,
    /// In blueprint mode: the photo was taken from above.
    pub flat: bool,
    /// Take the picture with the guide switched off.
    pub no_guide: bool,
    /// The design shown at its second step, on the bed.
    pub bed: bool,
    /// In blueprint mode: width and thickness of the part in mm.
    pub width: Option<f32>,
    pub thickness: Option<f32>,
    /// In blueprint mode: make a case round it (pi, pi-lid, box, box-lid).
    pub case: Option<String>,
    /// Set to an error message when a step fails.
    pub outcome: Arc<Mutex<Result<(), String>>>,
}

pub struct SelfTest {
    opts: SelfTestOptions,
    step: usize,
    undone: usize,
    redone: usize,
    prepared: bool,
    frames: u32,
    /// Frames spent waiting for the printer to answer.
    waited: u32,
    image: Option<Receiver<Arc<egui::ColorImage>>>,
    /// What the played mouse does, frame by frame.
    script: Vec<Vec<egui::Event>>,
}

/// The events of the mouse actions, one list per frame: the same events a
/// real mouse and keyboard give.
fn script(actions: &[String]) -> Result<Vec<Vec<egui::Event>>, String> {
    let point = |text: &str| -> Result<egui::Pos2, String> {
        let (x, y) = text.split_once(',').ok_or(format!("--mouse: {text} is not X,Y"))?;
        let number = |t: &str| t.parse::<f32>().map_err(|_| format!("--mouse: {text} is not X,Y"));
        Ok(egui::pos2(number(x)?, number(y)?))
    };
    let button_of = |which, pos, pressed| egui::Event::PointerButton {
        pos,
        button: which,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut frames = Vec::new();
    for action in actions {
        if let Some(turn) = action.strip_prefix('~') {
            // The wheel turned by so many notches at a place: ~X,Y,NOTCHES.
            let (at, notches) = turn.rsplit_once(',').ok_or(format!("--mouse: {turn} is not X,Y,NOTCHES"))?;
            let notches = notches.parse::<f32>().map_err(|_| format!("--mouse: {turn} is not X,Y,NOTCHES"))?;
            frames.push(vec![egui::Event::PointerMoved(point(at)?)]);
            frames.push(Vec::new());
            frames.push(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, notches),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }]);
            // (The turn is smoothed out over some frames.)
            for _ in 0..30 {
                frames.push(Vec::new());
            }
        } else if let Some(event) = match action.as_str() {
            // (The clipboard keys reach the window as events of their own.)
            "^Copy" => Some(egui::Event::Copy),
            "^Cut" => Some(egui::Event::Cut),
            "^Paste" => Some(egui::Event::Paste("gcode-cad outline".to_string())),
            _ => None,
        } {
            frames.push(vec![event]);
        } else if let Some(name) = action.strip_prefix('^') {
            // A key by its name: ^Enter, ^Backspace, ^Escape; ^Ctrl+Num0.
            let (modifiers, name) = match (name.strip_prefix("Ctrl+Shift+"), name.strip_prefix("Ctrl+")) {
                (Some(rest), _) => (egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, rest),
                (_, Some(rest)) => (egui::Modifiers::COMMAND, rest),
                _ => (egui::Modifiers::NONE, name),
            };
            let key = egui::Key::from_name(name).ok_or(format!("--mouse: no key called {name}"))?;
            // (Ctrl is held down around the key, as on a keyboard.)
            frames.push(vec![egui::Event::ModifiersChanged(modifiers)]);
            for pressed in [true, false] {
                frames.push(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
            }
            frames.push(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        } else if let Some(zoom) = action.strip_prefix('@') {
            // The wheel turned at a place: @X,Y,FACTOR.
            let (at, factor) = zoom.rsplit_once(',').ok_or(format!("--mouse: {zoom} is not X,Y,FACTOR"))?;
            let factor = factor.parse::<f32>().map_err(|_| format!("--mouse: {zoom} is not X,Y,FACTOR"))?;
            frames.push(vec![egui::Event::PointerMoved(point(at)?)]);
            frames.push(Vec::new());
            frames.push(vec![egui::Event::Zoom(factor)]);
            frames.push(Vec::new());
        } else if let Some(text) = action.strip_prefix('=') {
            // Typed into whatever has the keyboard, then Enter.
            frames.push(vec![egui::Event::Text(text.to_string())]);
            for pressed in [true, false] {
                frames.push(vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        } else {
            // (Ending in "!": the button is kept down, to see a drag midway.)
            let (action, held) = match action.strip_suffix('!') {
                Some(rest) => (rest, true),
                None => (action.as_str(), false),
            };
            // (Beginning with "%": with the middle button.)
            // (With "$": with the right button.)
            let (action, which) = match (action.strip_prefix('%'), action.strip_prefix('$')) {
                (Some(rest), _) => (rest, egui::PointerButton::Middle),
                (_, Some(rest)) => (rest, egui::PointerButton::Secondary),
                _ => (action, egui::PointerButton::Primary),
            };
            // (Beginning with "_": with the space bar held.)
            let (action, space) = match action.strip_prefix('_') {
                Some(rest) => (rest, true),
                None => (action, false),
            };
            let space_key = |pressed| egui::Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            // (Beginning with "+": with Shift held; with "*": with Alt.)
            // (With "#": with Ctrl.)
            let (action, held_keys) = match (action.strip_prefix('+'), action.strip_prefix('*'), action.strip_prefix('#')) {
                (Some(rest), ..) => (rest, egui::Modifiers::SHIFT),
                (_, Some(rest), _) => (rest, egui::Modifiers::ALT),
                (.., Some(rest)) => (rest, egui::Modifiers::COMMAND),
                _ => (action, egui::Modifiers::NONE),
            };
            let shift = held_keys != egui::Modifiers::NONE;
            let button = |pos, pressed| match button_of(which, pos, pressed) {
                egui::Event::PointerButton { pos, button, pressed, .. } if shift => {
                    egui::Event::PointerButton { pos, button, pressed, modifiers: held_keys }
                }
                other => other,
            };
            let (from, to) = match action.split_once('>') {
                Some((a, b)) => (point(a)?, point(b)?),
                None => (point(action)?, point(action)?),
            };
            frames.push(vec![egui::Event::PointerMoved(from)]);
            if shift {
                frames.push(vec![egui::Event::ModifiersChanged(held_keys)]);
            }
            if space {
                frames.push(vec![space_key(true)]);
            }
            frames.push(Vec::new());
            frames.push(vec![button(from, true)]);
            if from != to {
                for step in 1..=8 {
                    frames.push(vec![egui::Event::PointerMoved(from + (to - from) * (step as f32 / 8.0))]);
                }
            }
            if !held {
                frames.push(vec![button(to, false)]);
            }
            if shift {
                frames.push(Vec::new());
                frames.push(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            }
            if space {
                frames.push(vec![space_key(false)]);
            }
        }
        // A few quiet frames, for the window to settle.
        frames.extend([Vec::new(), Vec::new(), Vec::new()]);
    }
    Ok(frames)
}

impl SelfTest {
    pub fn new(opts: SelfTestOptions) -> Self {
        SelfTest {
            opts,
            step: 0,
            undone: 0,
            redone: 0,
            prepared: false,
            frames: 0,
            waited: 0,
            image: None,
            script: Vec::new(),
        }
    }
}

impl App {
    fn fail_selftest(&mut self, ctx: &egui::Context, message: String) {
        if let Some(test) = self.selftest.take() {
            *test.opts.outcome.lock().unwrap() = Err(message);
        }
        self.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The next frame of the played mouse, handed to the window as if it
    /// came from the real one.
    pub(super) fn play_mouse(&mut self, raw: &mut egui::RawInput) {
        if let Some(test) = &mut self.selftest {
            if !test.script.is_empty() {
                raw.events.extend(test.script.remove(0));
            }
        }
    }

    pub(super) fn run_selftest(&mut self, ctx: &egui::Context) {
        if self.selftest.is_none() {
            return;
        }
        ctx.request_repaint();
        if let Some(error) = self.error.clone() {
            self.fail_selftest(ctx, error);
            return;
        }
        if self.busy() {
            return;
        }
        if self.design.is_some() {
            self.run_design_selftest(ctx);
            return;
        }
        // (Asked to show other parts with it: that is done in its drawing.)
        if self.blueprint.is_none() && !self.selftest.as_ref().unwrap().opts.with.is_empty() {
            if let Some(bp) = self.doc_blueprint.clone() {
                self.enter_blueprint(super::blueprint_view::Session::new(bp, "part".into()));
                return;
            }
        }
        if self.blueprint.is_some() {
            self.run_blueprint_selftest(ctx);
            return;
        }
        if self.doc.is_none() {
            self.fail_selftest(ctx, "no file was loaded".into());
            return;
        }

        // 1. Edits, one per idle frame.
        let test = self.selftest.as_mut().unwrap();
        if test.step < test.opts.ops.len() {
            let word = test.opts.ops[test.step].clone();
            // "layers=" changes the range for the edits after it, so the
            // words up to here are parsed together and the last op is taken.
            let upto: Vec<String> = test.opts.ops[..=test.step].to_vec();
            test.step += 1;
            if word.starts_with("layers=") {
                return;
            }
            let flavor = self.doc.as_ref().unwrap().print.meta.flavor;
            match crate::edits::parse_ops(&upto, flavor) {
                Ok(ops) => {
                    let op = ops.last().expect("an edit was parsed").clone();
                    self.apply_edit(&op, ctx);
                    if !self.busy() && self.error.is_none() {
                        self.fail_selftest(ctx, format!("{word}: the edit changed nothing"));
                    }
                }
                Err(e) => self.fail_selftest(ctx, e),
            }
            return;
        }
        if test.undone < test.opts.undo {
            test.undone += 1;
            self.undo(ctx);
            return;
        }
        if test.redone < test.opts.redo {
            test.redone += 1;
            self.redo(ctx);
            return;
        }

        // 2. Arrange the window as asked.
        if !test.prepared {
            test.prepared = true;
            let (layer, line, tab, seams) = (
                test.opts.layer,
                test.opts.line,
                test.opts.tab,
                test.opts.seams,
            );
            if let Some(tab) = tab {
                self.tab = tab;
            }
            self.settings.show_seams = seams;
            if test.opts.printer.is_some() {
                self.settings.printer = std::env::var("GCODE_CAD_PRINTER").unwrap_or_default();
                self.printer = super::printer_view::PrinterPanel::new(&self.settings.printer);
                self.printer.open = true;
            }
            let doc = self.doc.as_ref().unwrap();
            if let Some(layer) = layer {
                let layer = layer.clamp(1, doc.print.layers.len().max(1)) - 1;
                self.layer = layer;
                self.move_pos = super::layer_len(&doc.print, layer) * 2 / 3;
            }
            if let Some(line) = line {
                let line = line
                    .saturating_sub(1)
                    .min(doc.line_count().saturating_sub(1));
                self.code.selected = Some(line);
                self.code.scroll_to = Some(line);
                if let Some(i) = doc.move_at_line(line) {
                    self.select_move(i);
                }
            }
            return;
        }

        // 3. Save, take the picture, close.
        let test = self.selftest.as_mut().unwrap();
        if let Some(Ok(image)) = test.image.as_ref().map(|rx| rx.try_recv()) {
            let path = test.opts.out.clone();
            let doc = self.doc.as_ref().unwrap();
            println!(
                "{}: {}x{}, {} layers, {} lines, undo {} redo {}{}",
                path.display(),
                image.width(),
                image.height(),
                doc.print.layers.len(),
                doc.line_count(),
                doc.undo.len(),
                doc.redo.len(),
                if doc.dirty { ", unsaved" } else { "" }
            );
            if let Err(e) = save_png(&path, &image) {
                self.fail_selftest(ctx, format!("{}: {e}", path.display()));
                return;
            }
            self.selftest = None;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if test.image.is_none() {
            // Give the layout and the full-detail frame a moment to settle.
            if test.opts.printer.is_some() && !self.printer.settled() && test.waited < 900 {
                test.waited += 1;
                return;
            }
            test.frames += 1;
            if test.frames == 20 {
                if let Some(path) = test.opts.save_as.clone() {
                    self.save_to(&path, ctx);
                }
            }
            // The dialog only; nothing is sent without a click on it.
            let test = self.selftest.as_mut().unwrap();
            if test.frames == 22 {
                if let Some(kind @ 1..) = test.opts.printer {
                    self.printer_ask_send(kind == 2);
                    return;
                }
            }
            let test = self.selftest.as_mut().unwrap();
            if test.frames == 40 {
                let (tx, rx) = std::sync::mpsc::channel();
                test.image = Some(rx);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image| {
                        let _ = tx.send(image);
                    }),
                ));
            }
        }
    }
}

impl App {
    /// A photo was opened: optionally make it a turned part, save the STL,
    /// take the picture and close.
    fn run_blueprint_selftest(&mut self, ctx: &egui::Context) {
        let test = self.selftest.as_mut().unwrap();
        if let Some(Ok(image)) = test.image.as_ref().map(|rx| rx.try_recv()) {
            let path = test.opts.out.clone();
            let bp = &self.blueprint.as_ref().unwrap().bp;
            println!(
                "{}: {}x{}, blueprint {:.1} x {:.1} x {:.1} mm, {} points in the front drawing",
                path.display(),
                image.width(),
                image.height(),
                bp.width,
                bp.depth,
                bp.height,
                bp.front.point_count()
            );
            if let Err(e) = save_png(&path, &image) {
                self.fail_selftest(ctx, format!("{}: {e}", path.display()));
                return;
            }
            self.selftest = None;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if test.image.is_some() || self.blueprint.as_ref().is_some_and(|s| s.is_slicing()) {
            return;
        }
        let test = self.selftest.as_mut().unwrap();
        test.frames += 1;
        // The played mouse comes once the window is arranged (frame 12)
        // and everything after waits for it.
        if test.frames == 12 && !test.opts.mouse.is_empty() {
            match script(&std::mem::take(&mut test.opts.mouse)) {
                Ok(frames) => test.script = frames,
                Err(e) => {
                    self.fail_selftest(ctx, e);
                    return;
                }
            }
        }
        let test = self.selftest.as_mut().unwrap();
        if test.frames > 12 && !test.script.is_empty() {
            test.frames = 13;
            return;
        }
        let (frames, turned, stl, gcode) = (
            test.frames,
            test.opts.turned,
            test.opts.stl.clone(),
            test.opts.save_as.clone(),
        );
        if frames == 5 && self.selftest.as_ref().unwrap().opts.flat {
            self.blueprint.as_mut().unwrap().lay_flat();
            self.pending_fit = true;
        }
        if frames == 8 {
            if let Some(kind) = self.selftest.as_ref().unwrap().opts.case.clone() {
                self.case_around(kind.starts_with("pi"), kind.ends_with("lid"));
            }
        }
        if frames == 7 {
            // In blueprint mode, --line picks the step of the guide.
            if let Some(step) = self.selftest.as_ref().unwrap().opts.line {
                self.blueprint.as_mut().unwrap().set_step(step);
            }
        }
        if frames == 6 {
            let (width, thickness) = {
                let o = &self.selftest.as_ref().unwrap().opts;
                (o.width, o.thickness)
            };
            let session = self.blueprint.as_mut().unwrap();
            session.resize(width, thickness);
            self.pending_fit = true;
        }
        if frames == 5 {
            for word in self.selftest.as_ref().unwrap().opts.with.clone() {
                let (file, place) = word.rsplit_once('@').unwrap_or((&word, ""));
                self.fit_with(std::path::Path::new(file));
                let numbers: Vec<f32> = place.split(',').filter_map(|n| n.parse().ok()).collect();
                if let Some(other) = self.blueprint.as_mut().and_then(|s| s.bp.with.last_mut()) {
                    for k in 0..3 {
                        other.at[k] = numbers.get(k).copied().unwrap_or(other.at[k]);
                    }
                    other.turn = numbers.get(3).copied().unwrap_or(0.0);
                    other.over = place.ends_with(",over");
                }
                self.pending_fit = true;
            }
        }
        if frames == 5 && turned {
            let session = self.blueprint.as_mut().unwrap();
            session.bp.build = gc_blueprint::Build::Turned;
            session.bp.front = session.bp.front.mirrored();
            session.bp.sanitize();
            self.pending_fit = true;
        }
        if frames == 20 {
            if let Some(path) = stl {
                self.export_stl(&path);
            }
        }
        if frames == 30 {
            // Slice it; the window then carries on with the G-code it made.
            if let Some(path) = gcode {
                self.make_gcode(&path, ctx);
                return;
            }
        }
        if frames == 40 {
            let (tx, rx) = std::sync::mpsc::channel();
            self.selftest.as_mut().unwrap().image = Some(rx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let _ = tx.send(image);
                }),
            ));
        }
    }
}

impl App {
    /// A design is open: change named sizes (`--do "width=80"`), select a
    /// step (`--line`), save the STL or slice it, take the picture.
    fn run_design_selftest(&mut self, ctx: &egui::Context) {
        let test = self.selftest.as_mut().unwrap();
        let session = self.design.as_mut().unwrap();
        if let Some(Ok(image)) = test.image.as_ref().map(|rx| rx.try_recv()) {
            let path = test.opts.out.clone();
            println!(
                "{}: {}x{}, design {}",
                path.display(),
                image.width(),
                image.height(),
                session.summary()
            );
            if let Err(e) = save_png(&path, &image) {
                self.fail_selftest(ctx, format!("{}: {e}", path.display()));
                return;
            }
            self.selftest = None;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if test.image.is_some() || session.is_slicing() || !session.is_current() {
            return;
        }
        if test.step < test.opts.ops.len() {
            let word = test.opts.ops[test.step].clone();
            test.step += 1;
            let result = match word.split_once('=') {
                // (How it lies on the bed: bed.turn=90, bed.copies=3, bed.side=1.)
                Some((name, value)) if name.starts_with("bed.") => {
                    let slice = &mut self.settings.slice;
                    match (&name[4..], value.parse::<f32>()) {
                        ("turn", Ok(v)) => Ok(slice.turn = v),
                        ("copies", Ok(v)) => Ok(slice.copies = v as u32),
                        ("side", Ok(v)) => Ok(slice.side_down = v as u8),
                        ("size", Ok(v)) => Ok(slice.size = v),
                        ("best", Ok(v)) => Ok(slice.best_side = v > 0.0),
                        _ => Err(format!("{word}: not one of bed.turn, bed.copies, bed.side, bed.size, bed.best with a number")),
                    }
                }
                Some((name, value)) => session.set_param(name, value),
                None => Err(format!("{word}: expected NAME=VALUE")),
            };
            if let Err(e) = result {
                self.fail_selftest(ctx, e);
            }
            return;
        }
        test.frames += 1;
        let frames = test.frames;
        if frames == 3 {
            if let Some(step) = test.opts.line {
                session.select(step.saturating_sub(1));
            }
            if test.opts.flat {
                session.show_drawing = false;
            }
            if test.opts.bed {
                session.stage = super::design_view::Stage::Bed;
            }
            self.pending_fit = true;
        }
        if frames == 20 {
            if let Some(path) = test.opts.stl.clone() {
                self.design_export_stl(&path);
            }
        }
        let test = self.selftest.as_mut().unwrap();
        if frames == 30 {
            // Slice it; the window then carries on with the G-code it made.
            if let Some(path) = test.opts.save_as.clone() {
                test.opts.ops.clear();
                test.opts.line = None;
                test.step = 0;
                self.design_make_gcode(&path, ctx);
                return;
            }
        }
        if frames == 40 {
            let (tx, rx) = std::sync::mpsc::channel();
            test.image = Some(rx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let _ = tx.send(image);
                }),
            ));
        }
    }
}

fn save_png(path: &std::path::Path, image: &egui::ColorImage) -> Result<(), String> {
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
