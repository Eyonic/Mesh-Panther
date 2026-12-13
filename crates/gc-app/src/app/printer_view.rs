//! The printer window: find the printer, see what it is doing, send the
//! open file to it. Nothing is printed without a look at the check list
//! and a click on the confirm button.

use super::icons;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use gc_gcode::format_duration;
use gc_printer::{Demands, Found, Limits, Printer, Status};

use super::App;

enum Msg {
    Status(String, Result<Status, String>),
    Limits(String, Result<Limits, String>),
    Found(Vec<Found>),
    /// An upload or a command finished: what to tell the user.
    Done(Result<String, String>),
}

/// A send waiting for the user's go-ahead.
struct Plan {
    start: bool,
    name: String,
    data: Arc<Vec<u8>>,
    problems: Vec<String>,
    time: f64,
    filament_m: f64,
    nozzle: f32,
    bed: f32,
}

pub struct PrinterPanel {
    pub open: bool,
    pub(super) address: String,
    status: Option<Result<Status, String>>,
    status_for: String,
    limits: Option<Limits>,
    limits_for: String,
    asked_limits: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    waiting: bool,
    last_poll: Option<Instant>,
    searching: bool,
    found: Option<Vec<Found>>,
    busy: Option<&'static str>,
    plan: Option<Plan>,
    /// Buttons that stop a print need a second click.
    armed_cancel: bool,
    armed_stop: bool,
    note: Option<Result<String, String>>,
    /// The window has been put in its starting place.
    placed: bool,
    /// The tuning print asked for: 0 temperature, 1 pressure advance,
    /// 2 pulling back; and its first and last value for each.
    tune_what: usize,
    tune_range: [[f64; 2]; 9],
    /// The value that came out best, to keep for new prints.
    tune_best: [f64; 9],
    /// Pressure advance is looked for with the walls at this many
    /// percent of their speed.
    tune_pace: f64,
    /// Which tuning prints had their value kept, since the program started.
    tune_done: [bool; 9],
}

impl PrinterPanel {
    pub fn new(address: &str) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        PrinterPanel {
            open: false,
            address: address.to_string(),
            status: None,
            status_for: String::new(),
            limits: None,
            limits_for: String::new(),
            asked_limits: false,
            tx,
            rx,
            waiting: false,
            last_poll: None,
            searching: false,
            found: None,
            busy: None,
            plan: None,
            armed_cancel: false,
            armed_stop: false,
            note: None,
            placed: false,
            tune_what: 0,
            tune_range: [[220.0, 190.0], [0.0, 0.1], [1.0, 5.0], [0.91, 1.09], [5.0, 25.0], [0.0, 0.0], [2.0, 11.0], [20.0, 70.0], [40.0, 140.0]],
            tune_best: [205.0, 0.04, 3.0, 1.0, 12.0, 0.1, 5.0, 40.0, 60.0],
            tune_pace: 0.0,
            tune_done: [false; 9],
        }
    }

    fn printer(&self) -> Result<Printer, String> {
        Printer::parse(&self.address)
    }

    fn ready(&self) -> Option<&Status> {
        match &self.status {
            Some(Ok(s)) if s.is_ready() && self.status_for == self.address => Some(s),
            _ => None,
        }
    }

    /// True once the printer has said what it is and how large (used by
    /// the self-test to wait for it).
    pub fn settled(&self) -> bool {
        match &self.status {
            Some(Ok(s)) if s.is_ready() => self.limits_for == self.address,
            Some(_) => true,
            None => self.found.as_ref().is_some_and(|f| f.is_empty()),
        }
    }

    /// True while a print is running, so the window keeps asking.
    pub fn is_printing(&self) -> bool {
        self.ready().is_some_and(|s| s.is_busy())
    }

    fn search(&mut self, ctx: &egui::Context) {
        if self.searching {
            return;
        }
        self.searching = true;
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Found(gc_printer::find()));
            wake.request_repaint();
        });
    }

    /// Run a command on the printer in the background.
    fn command(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        run: impl FnOnce(&Printer) -> Result<String, String> + Send + 'static,
    ) {
        let printer = match self.printer() {
            Ok(p) => p,
            Err(e) => {
                self.note = Some(Err(e));
                return;
            }
        };
        self.busy = Some(label);
        self.note = None;
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Done(run(&printer)));
            wake.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Ok(printer) = self.printer() else {
            return;
        };
        let address = self.address.clone();
        if !self.waiting && self.last_poll.is_none_or(|t| t.elapsed() > Duration::from_millis(1500))
        {
            self.waiting = true;
            let (tx, wake, p, a) = (self.tx.clone(), ctx.clone(), printer.clone(), address.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Status(a, p.status()));
                wake.request_repaint();
            });
        }
        if self.ready().is_some() && self.limits_for != address && !self.asked_limits {
            self.asked_limits = true;
            let (tx, wake) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Limits(address, printer.limits()));
                wake.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn temperature(ui: &mut egui::Ui, label: &str, (now, target): (f32, f32)) {
    ui.label(label);
    if target > 0.0 {
        ui.label(format!("{now:.0} °C, heating to {target:.0}"));
    } else {
        ui.label(format!("{now:.0} °C"));
    }
    ui.end_row();
}

impl App {
    /// Messages from the background threads; called every frame.
    fn printer_messages(&mut self) {
        while let Ok(msg) = self.printer.rx.try_recv() {
            let panel = &mut self.printer;
            match msg {
                Msg::Status(address, status) => {
                    panel.waiting = false;
                    panel.last_poll = Some(Instant::now());
                    if address == panel.address {
                        panel.status = Some(status);
                        panel.status_for = address;
                    }
                }
                Msg::Limits(address, limits) => {
                    panel.asked_limits = false;
                    if address != panel.address {
                        continue;
                    }
                    match limits {
                        Ok(limits) => {
                            panel.limits = Some(limits);
                            panel.limits_for = address;
                            // The printer knows its own bed best.
                            let bed = [limits.max[0], limits.max[1], limits.max[2]];
                            if self.settings.bed != bed && !self.ephemeral {
                                self.settings.bed = bed;
                                self.update_bed();
                                self.say(format!(
                                    "Bed size taken from the printer: {:.0} × {:.0} × {:.0} mm",
                                    bed[0], bed[1], bed[2]
                                ));
                            }
                        }
                        Err(e) => {
                            panel.limits_for = address;
                            panel.note = Some(Err(e));
                        }
                    }
                }
                Msg::Found(found) => {
                    panel.searching = false;
                    let ready: Vec<&Found> =
                        found.iter().filter(|f| f.klippy == "ready").collect();
                    if panel.address.trim().is_empty() {
                        if let [only] = ready[..] {
                            panel.address = only.address.clone();
                            self.settings.printer = panel.address.clone();
                        }
                    }
                    panel.found = Some(found);
                }
                Msg::Done(result) => {
                    panel.busy = None;
                    panel.last_poll = None;
                    panel.note = Some(result);
                }
            }
        }
    }

    /// Prepare sending the open file: collect what it asks of the printer
    /// and show the confirm dialog.
    pub(super) fn printer_ask_send(&mut self, start: bool) {
        let Some(doc) = &self.doc else {
            return;
        };
        let (nozzle, bed) = gc_printer::temperatures(&doc.text);
        let demands = Demands {
            bounds: doc.print.stats.bounds,
            nozzle_temp: nozzle,
            bed_temp: bed,
        };
        let mut problems = match &self.printer.limits {
            Some(limits) if self.printer.limits_for == self.printer.address => {
                gc_printer::problems(&demands, limits)
            }
            _ => vec!["The printer has not said yet how large it is; wait a moment.".to_string()],
        };
        match self.printer.ready() {
            None => problems.push("The printer is not ready.".to_string()),
            Some(s) if s.is_busy() && start => {
                problems.push(format!("The printer is busy with {}.", s.filename))
            }
            _ => {}
        }
        self.printer.plan = Some(Plan {
            start,
            name: doc.file_name(),
            data: doc.text.clone(),
            problems,
            time: doc.print.stats.time,
            filament_m: doc.print.stats.filament_mm / 1000.0,
            nozzle,
            bed,
        });
    }

    fn printer_confirm(&mut self, ctx: &egui::Context) {
        let Some(plan) = &self.printer.plan else {
            return;
        };
        let mut choice = None;
        let address = self.printer.address.clone();
        egui::Modal::new(egui::Id::unique("printer-confirm")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(if plan.start {
                "Print this now?"
            } else {
                "Send this to the printer?"
            });
            ui.add_space(4.0);
            egui::Grid::new("printer-plan")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    ui.label("File");
                    ui.strong(&plan.name);
                    ui.end_row();
                    ui.label("Printer");
                    ui.label(&address);
                    ui.end_row();
                    ui.label("Print time");
                    ui.label(format!("{} plus heating", format_duration(plan.time)));
                    ui.end_row();
                    ui.label("Filament");
                    ui.label(format!("{:.2} m", plan.filament_m));
                    ui.end_row();
                    ui.label("Heats to");
                    ui.label(format!(
                        "nozzle {:.0} °C, bed {:.0} °C",
                        plan.nozzle, plan.bed
                    ));
                    ui.end_row();
                });
            ui.add_space(6.0);
            let blocked = !plan.problems.is_empty() && plan.start;
            if plan.problems.is_empty() {
                ui.label("Checked: it fits the printer and the temperatures are within its limits.");
            } else {
                for problem in &plan.problems {
                    ui.colored_label(ui.visuals().warn_fg_color, problem);
                }
                if blocked {
                    ui.label("It will not be printed like this.");
                }
            }
            if plan.start && !blocked {
                ui.add_space(4.0);
                ui.label("The printer starts heating and moving right away. Make sure the bed is empty and filament is loaded.");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let go = if plan.start {
                    "Send and print"
                } else {
                    "Send, do not print"
                };
                if ui.add_enabled(!blocked, egui::Button::new(go)).clicked() {
                    choice = Some(true);
                }
                if icons::button(ui, "Cancel").clicked() {
                    choice = Some(false);
                }
            });
        });
        let Some(go) = choice else { return };
        let plan = self.printer.plan.take().expect("plan is set");
        if !go {
            return;
        }
        let label = if plan.start {
            "Sending and starting…"
        } else {
            "Sending…"
        };
        self.printer.command(ctx, label, move |printer| {
            let stored = printer.upload(&plan.name, &plan.data, plan.start)?;
            Ok(if plan.start {
                format!("Printing {stored}")
            } else {
                format!("{stored} is on the printer")
            })
        });
    }

    /// The printer window and everything behind it; called every frame.
    pub(super) fn printer_window(&mut self, ctx: &egui::Context) {
        self.printer_messages();
        // The G-code asked for with "Make G-code and print" has arrived.
        if let (Some(wanted), Some(doc)) = (&self.print_after, &self.doc) {
            if &doc.path == wanted && self.printer.plan.is_none() {
                self.print_after = None;
                self.printer.open = true;
                if self.printer.address.trim().is_empty() {
                    self.say("Find the printer first, then click Send and print.");
                } else {
                    self.printer_ask_send(true);
                }
            }
        }
        if !self.printer.open && !self.printer.is_printing() && self.printer.plan.is_none() {
            return;
        }
        if self.printer.address.trim().is_empty() && self.printer.found.is_none() {
            self.printer.search(ctx);
        }
        self.printer.poll(ctx);
        self.printer_confirm(ctx);
        if !self.printer.open {
            return;
        }

        let has_doc = self.doc.as_ref().is_some_and(|d| !d.print.moves.is_empty());
        let idle = !self.busy();
        let mut open = true;
        let mut ask: Option<bool> = None;
        let mut tune: Option<(String, f64, f64)> = None;
        let mut keep: Option<(String, f64)> = None;
        let panel = &mut self.printer;
        let mut window = egui::Window::new("Printer")
            .open(&mut open)
            .default_width(380.0)
            .resizable(false);
        if !panel.placed {
            // Below the toolbar, clear of the line-type list.
            panel.placed = true;
            window = window.current_pos([260.0, 60.0]);
        }
        window.show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Address");
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut panel.address)
                            .desired_width(190.0)
                            .hint_text("192.168.1.50:7125"),
                    );
                    if edit.changed() {
                        panel.status = None;
                        panel.last_poll = None;
                        self.settings.printer = panel.address.trim().to_string();
                    }
                    if panel.searching {
                        ui.spinner();
                    } else if icons::button(ui, "Find")
                        .on_hover_text("Look for Klipper printers on this network")
                        .clicked()
                    {
                        panel.found = None;
                        panel.search(ui.ctx());
                    }
                });
                if let Some(found) = &panel.found {
                    if found.is_empty() {
                        ui.weak("No printer found on this network. Is it switched on?");
                    }
                    let mut pick = None;
                    for f in found.iter().filter(|f| f.address != panel.address) {
                        if f.klippy != "ready" {
                            continue;
                        }
                        let name = if f.hostname.is_empty() {
                            f.address.clone()
                        } else {
                            format!("{} ({})", f.address, f.hostname)
                        };
                        if ui.button(format!("Use {name}")).clicked() {
                            pick = Some(f.address.clone());
                        }
                    }
                    if let Some(address) = pick {
                        panel.address = address;
                        panel.status = None;
                        panel.last_poll = None;
                        self.settings.printer = panel.address.clone();
                    }
                }
                ui.separator();

                match (&panel.status, panel.printer()) {
                    (_, Err(e)) => {
                        ui.weak(e);
                    }
                    (None, _) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Asking the printer…");
                        });
                    }
                    (Some(Err(e)), _) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                    (Some(Ok(status)), _) if !status.is_ready() => {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("Klipper is {}", status.klippy),
                        );
                        ui.label(&status.klippy_message);
                        if status.klippy == "disconnected" {
                            super::help::guide(ui, "A pad that serves several printers has one port for each; press Find to pick the one that is ready.");
                        }
                    }
                    (Some(Ok(status)), _) => {
                        let state = match status.state.as_str() {
                            "standby" => "Ready, not printing".to_string(),
                            "printing" => "Printing".to_string(),
                            "paused" => "Paused".to_string(),
                            "complete" => "Finished".to_string(),
                            "cancelled" => "Cancelled".to_string(),
                            other => other.to_string(),
                        };
                        ui.heading(state);
                        egui::Grid::new("printer-status")
                            .num_columns(2)
                            .spacing([14.0, 5.0])
                            .show(ui, |ui| {
                                if !status.filename.is_empty() {
                                    ui.label("File");
                                    ui.label(&status.filename);
                                    ui.end_row();
                                }
                                temperature(ui, "Nozzle", status.nozzle);
                                temperature(ui, "Bed", status.bed);
                                if status.is_busy() {
                                    ui.label("Printing for");
                                    ui.label(format_duration(status.print_seconds as f64));
                                    ui.end_row();
                                    if let Some((now, total)) = status.layer {
                                        ui.label("Layer");
                                        ui.label(format!("{now} of {total}"));
                                        ui.end_row();
                                    }
                                }
                            });
                        if status.is_busy() {
                            ui.add(egui::ProgressBar::new(status.progress).show_percentage());
                        }
                        if !status.message.is_empty() {
                            ui.weak(&status.message);
                        }
                        if let Some(limits) = panel.limits.filter(|_| panel.limits_for == panel.address) {
                            ui.weak(format!(
                                "Bed {:.0} × {:.0} mm, {:.0} high, {} mm nozzle",
                                limits.max[0], limits.max[1], limits.max[2], limits.nozzle_diameter
                            ));
                        }
                    }
                }
                ui.separator();

                let ready = panel.ready().cloned();
                let printing = ready.as_ref().is_some_and(|s| s.state == "printing");
                let paused = ready.as_ref().is_some_and(|s| s.state == "paused");
                if let Some(label) = panel.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(label);
                    });
                } else {
                    ui.horizontal(|ui| {
                        let can_send = has_doc && idle && ready.is_some();
                        if icons::enabled(ui, can_send && !printing && !paused, "Send and print…")
                            .on_hover_text("Put the open file on the printer and start it; asks first")
                            .clicked()
                        {
                            ask = Some(true);
                        }
                        if icons::enabled(ui, can_send, "Send only…")
                            .on_hover_text("Put the open file on the printer without starting it")
                            .clicked()
                        {
                            ask = Some(false);
                        }
                    });
                    if !has_doc {
                        ui.weak("Open a G-code file to send it.");
                    }
                    if printing || paused {
                        ui.horizontal(|ui| {
                            if printing && icons::button(ui, "Pause").clicked() {
                                panel.command(ui.ctx(), "Pausing…", |p| {
                                    p.pause().map(|()| "Paused".to_string())
                                });
                            }
                            if paused && icons::button(ui, "Resume").clicked() {
                                panel.command(ui.ctx(), "Resuming…", |p| {
                                    p.resume().map(|()| "Printing again".to_string())
                                });
                            }
                            if !panel.armed_cancel {
                                if icons::button(ui, "Cancel the print…").clicked() {
                                    panel.armed_cancel = true;
                                }
                            } else {
                                if ui.button("Yes, cancel it").clicked() {
                                    panel.armed_cancel = false;
                                    panel.command(ui.ctx(), "Cancelling…", |p| {
                                        p.cancel().map(|()| "The print was cancelled".to_string())
                                    });
                                }
                                if ui.button("No, keep printing").clicked() {
                                    panel.armed_cancel = false;
                                }
                            }
                        });
                    }
                    if ready.is_some() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let red = ui.visuals().error_fg_color;
                            if !panel.armed_stop {
                                if ui
                                    .button(egui::RichText::new("Emergency stop…").color(red))
                                    .on_hover_text("Motors and heaters off at once. Klipper needs a restart afterwards.")
                                    .clicked()
                                {
                                    panel.armed_stop = true;
                                }
                            } else {
                                if ui
                                    .button(egui::RichText::new("STOP NOW").color(red).strong())
                                    .clicked()
                                {
                                    panel.armed_stop = false;
                                    panel.command(ui.ctx(), "Stopping…", |p| {
                                        p.emergency_stop().map(|()| "Stopped".to_string())
                                    });
                                }
                                if icons::button(ui, "No").clicked() {
                                    panel.armed_stop = false;
                                }
                            }
                        });
                    }
                }
                egui::CollapsingHeader::new("Tune the printer").id_salt("tune-the-printer").default_open(std::env::var_os("GCODE_CAD_SHOW_TUNING").is_some()).show(ui, |ui| {
                    const WHAT: [(&str, &str, &str, f64, [f64; 2]); 9] = [
                        ("Temperature", "temperature", " °C", 1.0, [170.0, 300.0]),
                        ("Pressure advance", "pressure", "", 0.005, [0.0, 2.0]),
                        ("Pulling back", "pull-back", " mm", 0.1, [0.0, 10.0]),
                        ("Flow", "flow", "", 0.01, [0.5, 1.5]),
                        ("Most plastic a second", "max-flow", " mm³/s", 0.5, [1.0, 60.0]),
                        ("Fit of holes", "fit", " mm", 0.05, [0.0, 1.0]),
                        ("Speed through corners", "corners", " mm/s", 0.5, [1.0, 30.0]),
                        ("Ripples (input shaper)", "shaper", " Hz", 1.0, [10.0, 150.0]),
                        ("Speed of the walls", "speed", " mm/s", 5.0, [10.0, 300.0]),
                    ];
                    let now = panel.tune_what.min(8);
                    ui.label("A small print on which one setting changes step by step. Print it, look which step came out best, and keep that value.");
                    // The order that works: each builds on the ones before it.
                    const ORDER: [usize; 9] = [0, 3, 1, 2, 4, 5, 6, 7, 8];
                    let step_of = |what: usize| ORDER.iter().position(|n| *n == what).unwrap_or(0) + 1;
                    let name = |what: usize, done: bool| format!("{}. {}{}", step_of(what), WHAT[what].0, if done { "  ✓" } else { "" });
                    ui.horizontal(|ui| {
                        super::help::guide(ui, format!("Step {} of 9, best done in this order.", step_of(now)));
                        if let Some(next) = ORDER.iter().copied().find(|n| !panel.tune_done[*n] && *n != now).filter(|_| panel.tune_done[now]) {
                            if ui.small_button(format!("Next: {}", WHAT[next].0)).clicked() {
                                panel.tune_what = next;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("tune-what").selected_text(name(now, panel.tune_done[now])).show_ui(ui, |ui| {
                            for n in ORDER {
                                ui.selectable_value(&mut panel.tune_what, n, name(n, panel.tune_done[n]));
                            }
                        });
                        if now != 5 {
                            let (_, _, unit, speed, range) = WHAT[now];
                            let [from, to] = &mut panel.tune_range[now];
                            ui.label("from");
                            ui.add(egui::DragValue::new(from).speed(speed).range(range[0]..=range[1]).suffix(unit));
                            ui.label("to");
                            ui.add(egui::DragValue::new(to).speed(speed).range(range[0]..=range[1]).suffix(unit));
                        }
                    });
                    ui.weak(match now {
                        0 => "Two towers with a bridge in every step. Best: the cleanest bridge and the fewest threads between the towers.",
                        1 => "A square tower (Klipper only). Best: the sharpest corners, not bulging and not rounded off.",
                        2 => "Two towers the nozzle hops between. Best: the lowest step with no threads between them.",
                        3 => "Flat tiles side by side, counted from the one with the lip. Best: the smoothest top, no gaps between the lines and no ridges.",
                        4 => "A long thin tower, printed faster at every step. Find where the wall turns dull or gets holes, and keep a value a tenth or two under that.",
                        6 => "A square tower with fast walls (Klipper only). Best: the highest step whose corners are still sharp, with no ripples after them. The value goes into Klipper's printer.cfg.",
                        7 => "A square tower with fast walls (Klipper with input shaping switched on). Best: the step with the fewest ripples after the corners. The value goes into Klipper's printer.cfg.",
                        8 => "A square tower, its walls faster at every step. Look for fine stripes on the flat sides; print walls at a speed without them.",
                        _ => "A strip with six holes, drawn 6.0 to 6.5 mm across from the end with the lip, and a 6.0 mm peg. The smallest hole the peg goes into tells the value: 1st 0, 2nd 0.05, 3rd 0.1, 4th 0.15, 5th 0.2, 6th 0.25 mm.",
                    });
                    // (Pressure advance can differ with how much plastic a
                    // second a line asks: looked for at more than one speed.)
                    let named = |what: usize, pace: f64| if what == 1 && pace >= 30.0 { format!("pressure@{pace:.0}") } else { WHAT[what].1.to_string() };
                    if now == 1 {
                        ui.horizontal(|ui| {
                            ui.label("Walls at");
                            ui.add(egui::DragValue::new(&mut panel.tune_pace).speed(1.0).range(0.0..=250.0).suffix(" %"));
                            ui.label(if panel.tune_pace < 30.0 { "of their speed (0: slowed down to cool, as usual)" } else { "of their speed, not slowed down to cool" });
                        })
                        .response
                        .on_hover_text("Optional. The best value can differ between slow and fast lines. Leave it at 0 for the one usual value. For a value per speed, do the print at 50 %, 100 % and 150 % and keep the best value each time: its own slicer then uses the value that fits how much plastic each line asks a second.");
                    }
                    if icons::button(ui, "Make the tuning print")
                        .on_hover_text("Makes the G-code and opens it here. Nothing is sent to the printer until you send it yourself.")
                        .clicked()
                    {
                        let range = panel.tune_range[now];
                        tune = Some((named(now, panel.tune_pace), range[0], range[1]));
                    }
                    ui.horizontal(|ui| {
                        let (_, _, unit, speed, range) = WHAT[now];
                        ui.label("Came out best");
                        ui.add(egui::DragValue::new(&mut panel.tune_best[now]).speed(speed).range(range[0]..=range[1]).suffix(unit));
                        if icons::button(ui, "Keep it for new prints")
                            .on_hover_text("Writes the value into your printer settings on this computer, so every part sliced from now on uses it. Nothing is sent to the printer.")
                            .clicked()
                        {
                            keep = Some((named(now, panel.tune_pace), panel.tune_best[now]));
                            panel.tune_done[now] = true;
                        }
                    });
                });
                match &panel.note {
                    Some(Ok(text)) => {
                        ui.label(text);
                    }
                    Some(Err(text)) => {
                        ui.colored_label(ui.visuals().error_fg_color, text);
                    }
                    None => {}
                }
            });
        if !open {
            self.printer.open = false;
        }
        if let Some(start) = ask {
            self.printer_ask_send(start);
        }
        if let Some((what, value)) = keep {
            self.printer.note = Some(super::slicing::use_tuned(&what, value));
        }
        if let Some((what, from, to)) = tune {
            let folder = eframe::storage_dir("gcode-cad").unwrap_or_else(std::env::temp_dir).join("tuning");
            let out = folder.join(format!("tuning-{}.gcode", what.replace('@', "-at-")));
            match std::fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|()| super::slicing::tune_file(&what, from, to, &out)) {
                Ok(done) => {
                    self.printer.note = Some(Ok(done));
                    self.request_open(&out, ctx);
                }
                Err(why) => self.printer.note = Some(Err(why)),
            }
        }
    }
}
