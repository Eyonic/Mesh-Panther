//! The app's icons: small white line drawings (SVG, in `assets/icons`),
//! drawn at the screen's own pixel size and tinted like the text around
//! them. Buttons show the icon; the words are in the hover text.

use eframe::egui;
use std::cell::RefCell;
use std::collections::HashMap;

/// Side of an icon in a normal button, in points.
pub const SIZE: f32 = 18.0;

static ICONS: &[(&str, &[u8])] = &include!("icons_table.rs");

thread_local! {
    static CACHE: RefCell<HashMap<(usize, u32), Option<egui::TextureHandle>>> =
        RefCell::new(HashMap::new());
}

fn draw(svg: &[u8], px: u32) -> Option<egui::ColorImage> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height()).max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(egui::ColorImage::from_rgba_premultiplied(
        [px as usize, px as usize],
        pixmap.data(),
    ))
}

/// Does an icon with this name exist?
#[cfg(test)]
pub fn exists(name: &str) -> bool {
    ICONS.iter().any(|(n, _)| *n == name)
}

/// The icon `name`, `side` points wide. None when there is no such icon.
pub fn image(ui: &egui::Ui, name: &str, side: f32) -> Option<egui::Image<'static>> {
    let index = ICONS.iter().position(|(n, _)| *n == name)?;
    let px = (side * ui.ctx().pixels_per_point()).round().max(8.0) as u32;
    let texture = CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry((index, px))
            .or_insert_with(|| {
                draw(ICONS[index].1, px).map(|image| {
                    ui.ctx().load_texture(
                        format!("icon-{name}-{px}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    )
                })
            })
            .clone()
    })?;
    Some(egui::Image::new(egui::load::SizedTexture::new(
        texture.id(),
        egui::vec2(side, side),
    )))
}

/// The icon that stands for a button's words.
pub fn for_label(label: &str) -> Option<&'static str> {
    Some(match label.trim_end_matches('…').trim() {
        "Apply" | "Yes" => "apply",
        "Save" | "Save the design" => "save",
        "Save as" => "save-as",
        "Cancel" | "No" => "cancel",
        "Undo" | "Undo last stroke" => "undo",
        "Redo" => "redo",
        "Fit" => "fit",
        "Delete" | "Delete these points" | "Delete line" | "Delete all" | "Remove all strokes" => {
            "delete"
        }
        "Remove" => "remove",
        "Smoother" => "smoother",
        "Fewer points" => "fewer-points",
        "Make symmetric" => "symmetric",
        "Save as STL" => "stl",
        "Reset" => "reset",
        "Pause" => "pause",
        "Resume" | "Play" => "play",
        "Discard changes" => "discard",
        "Keep working" => "keep",
        "Current" => "current",
        "Whole print" => "whole-print",
        "Box" => "box",
        "Rounded" | "Rounded box" => "rounded",
        "Round" | "Oval" => "oval",
        "Circle" | "Make circle" | "Make all circles" => "circle",
        "Slot" => "slot",
        "Triangle" => "triangle",
        "Hexagon" => "hexagon",
        "Star" => "star",
        "Gear" => "gear-shape",
        "x" | "Dismiss" | "Close the blueprint" => "close",
        "Use the settings of an earlier print" => "profile",
        "Forget" => "forget",
        "Up" => "up",
        "Down" => "down",
        "Trace a photo into this drawing" => "trace-photo",
        "Show all" | "Show" => "show",
        "Only extrusions" => "extrusions",
        "Send only" => "send-only",
        "Send and print" | "Make G-code and print" => "send-print",
        "Same as the front drawing" => "same-as-front",
        "Recent" => "recent",
        "Bump" => "bump",
        "Pocket" => "pocket",
        "Hole" => "through-hole",
        "Flat" => "flat",
        "Other photo" | "From photo" | "Choose another photo" => "photo",
        "Open" | "Other file" => "open",
        "Next" => "next",
        "< Back" | "Back" | "< Back to the G-code" => "back",
        "New part" => "new-part",
        "Example bracket" => "example",
        "Empty" => "empty",
        "Make G-code" | "Make G-code as" => "make-gcode",
        "Make a copy" | "Copy" => "copy",
        "Paste" => "paste",
        "Layers" => "layers",
        "Insert below" => "insert-below",
        "Insert" => "insert",
        "Info" => "info",
        "Go" => "go",
        "G-code" => "code",
        "Find" => "find",
        "Filament change" => "filament",
        "Erase" => "eraser",
        "Draw" => "brush",
        "Pointer" => "pointer",
        "Emergency stop" => "emergency",
        "Edit line" | "Edit" => "edit",
        "Edit design" => "edit-design",
        "Edit blueprint" => "edit-blueprint",
        "Deselect" => "deselect",
        "Custom" => "custom",
        "Centre on the bed" => "centre",
        "Cancel the print" => "stop",
        "+ Add a step" | "+ Add a size" | "Add" => "add",
        "Add a hole" => "add-hole",
        "Add a detail" => "add-detail",
        "Normal" => "normal-part",
        "Round, like a vase or a knob" => "turned-part",
        "From above: the part lies flat" => "from-above",
        "From the front: the part stands up" => "from-front",
        "Printer" => "printer",
        "Bed" => "bed",
        "Seams" => "seams",
        "Drawing" => "drawing",
        "Turn left" => "rotate-left",
        "Turn right" => "rotate-right",
        _ => return None,
    })
}

/// The words of a button as hover text: without the dots and signs that
/// only made sense on a text button.
fn words(label: &str) -> String {
    label
        .trim_start_matches(['<', '+', ' '])
        .trim_end_matches('…')
        .to_string()
}

fn widget<'a>(ui: &egui::Ui, icon: &str, side: f32) -> Option<egui::Button<'a>> {
    image(ui, icon, side).map(|image| egui::Button::image(image).image_tint_follows_text_color(true))
}

/// A button showing the icon `icon`, with `tip` as hover text. Falls back
/// to a text button when the icon does not exist.
pub fn named(ui: &mut egui::Ui, icon: &str, tip: &str) -> egui::Response {
    match widget(ui, icon, SIZE) {
        Some(button) => ui.add(button).on_hover_text(words(tip)),
        None => ui.button(tip),
    }
}

/// An icon button for a button that used to carry these words.
pub fn button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    match for_label(label) {
        Some(icon) => named(ui, icon, label),
        None => ui.button(label),
    }
}

/// Like `button`, greyed out unless `enabled`.
pub fn enabled(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    match for_label(label).and_then(|icon| widget(ui, icon, SIZE)) {
        Some(button) => ui
            .add_enabled(enabled, button)
            .on_hover_text(words(label))
            .on_disabled_hover_text(words(label)),
        None => ui.add_enabled(enabled, egui::Button::new(label)),
    }
}

/// An icon button that is shown pressed while `selected`.
pub fn selectable_named(
    ui: &mut egui::Ui,
    selected: bool,
    icon: &str,
    tip: &str,
) -> egui::Response {
    match widget(ui, icon, SIZE) {
        Some(button) => ui.add(button.selected(selected)).on_hover_text(words(tip)),
        None => ui.selectable_label(selected, tip),
    }
}

pub fn selectable(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    match for_label(label) {
        Some(icon) => selectable_named(ui, selected, icon, label),
        None => ui.selectable_label(selected, label),
    }
}

/// One of several choices, as an icon: pressed while `current == value`.
pub fn value<T: PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    value: T,
    label: &str,
) -> egui::Response {
    let mut response = selectable(ui, *current == value, label);
    if response.clicked() && *current != value {
        *current = value;
        response.mark_changed();
    }
    response
}

/// An on/off switch as an icon.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let mut response = selectable(ui, *on, label);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// A large button that fills the width, for the main action of a panel:
/// its icon with what it does in words beside it, so nobody has to guess.
pub fn big(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let size = egui::vec2(ui.available_width(), 34.0);
    match for_label(label).and_then(|icon| image(ui, icon, 20.0)) {
        Some(image) => ui.add_sized(size, egui::Button::image_and_text(image, words(label)).image_tint_follows_text_color(true)),
        None => ui.add_sized(size, egui::Button::new(label)),
    }
}

/// Icon and words together: for menus and for questions that must not be
/// misread (stopping a print).
pub fn with_text(ui: &mut egui::Ui, label: &str) -> egui::Response {
    match for_label(label).and_then(|icon| image(ui, icon, SIZE)) {
        Some(image) => ui.add(
            egui::Button::image_and_text(image, words(label)).image_tint_follows_text_color(true),
        ),
        None => ui.button(label),
    }
}

/// A drop-down menu opened by an icon.
pub fn menu<R>(
    ui: &mut egui::Ui,
    label: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::Response {
    match for_label(label).and_then(|icon| image(ui, icon, SIZE)) {
        Some(image) => ui
            .menu_image_button(image.tint(ui.visuals().text_color()), add_contents)
            .response
            .on_hover_text(words(label)),
        None => ui.menu_button(label, add_contents).response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon file is a drawing the renderer understands and is not empty.
    #[test]
    fn every_icon_draws() {
        for (name, svg) in ICONS {
            let image = draw(svg, 36).unwrap_or_else(|| panic!("{name} does not draw"));
            let inked = image.pixels().iter().filter(|p| p.a() > 40).count();
            assert!(inked > 30, "{name} is empty");
            assert!(inked < 36 * 36 * 6 / 10, "{name} is a blob");
        }
    }

    /// Every icon a button asks for exists.
    #[test]
    fn labels_point_at_real_icons() {
        for label in [
            "Apply", "Save", "Save as…", "Cancel", "Undo", "Redo", "Fit", "Delete", "Remove",
            "Smoother", "Fewer points", "Make symmetric", "Save as STL…", "Reset", "Pause",
            "Resume", "Discard changes", "Keep working", "Current", "Whole print", "Box",
            "Rounded", "Round", "Circle", "Slot", "Triangle", "Hexagon", "Star", "x",
            "Use the settings of an earlier print…", "Forget", "Up", "Down",
            "Trace a photo into this drawing…", "Show all", "Only extrusions", "Send only…",
            "Send and print…", "Same as the front drawing", "Recent", "Bump", "Pocket", "Hole",
            "Flat", "Other photo…", "Open…", "Next", "< Back", "New part", "Example bracket",
            "Empty", "Make G-code…", "Make a copy", "Paste", "Layers", "Insert below", "Insert",
            "Info", "Go", "G-code", "Find", "Filament change", "Erase", "Draw", "Pointer",
            "Emergency stop…", "Edit", "Edit design", "Edit blueprint", "Deselect", "Custom",
            "Centre on the bed", "Cancel the print…", "+ Add a step", "Add a hole",
            "Add a detail", "Normal", "Round, like a vase or a knob",
            "From above: the part lies flat", "From the front: the part stands up", "Printer",
            "Bed", "Seams", "Drawing", "Turn left", "Turn right",
        ] {
            let icon = for_label(label).unwrap_or_else(|| panic!("no icon for {label}"));
            assert!(exists(icon), "{label} wants the icon {icon}, which does not exist");
        }
    }
}
