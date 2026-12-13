//! The guide: a line of explanation with every part of the screen, for
//! someone finding their way. One switch hides all of it; the same words
//! stay in the hover text of what they explain.

use eframe::egui;

fn id() -> egui::Id {
    egui::Id::unique("gcode-cad guide")
}

/// Whether the guide is switched on (it is, until someone switches it off).
pub fn on(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(id())).unwrap_or(true)
}

/// Tell every screen whether the guide is on; called once a frame.
pub fn set(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(id(), on));
}

/// A line of explanation, shown only while the guide is on.
pub fn guide(ui: &mut egui::Ui, text: impl Into<String>) {
    if on(ui.ctx()) {
        ui.weak(text.into());
    }
}

/// A heading that carries its explanation: as a line under it while the
/// guide is on, and always as its hover text.
pub fn heading(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.heading(title).on_hover_text(text);
    guide(ui, text);
}

/// The switch for the guide, as an icon button.
pub fn switch(ui: &mut egui::Ui, on: &mut bool) {
    let tip = if *on {
        "The guide is on: every part of the screen comes with a line of explanation. Click to hide them; the same help stays in the hover text."
    } else {
        "The guide is off. Click to show a line of explanation with every part of the screen."
    };
    let button = match super::icons::image(ui, "info", 18.0) {
        Some(image) => egui::Button::image(image).image_tint_follows_text_color(true).selected(*on),
        None => egui::Button::new("Guide").selected(*on),
    };
    if ui.add(button).on_hover_text(tip).clicked() {
        *on = !*on;
    }
}
