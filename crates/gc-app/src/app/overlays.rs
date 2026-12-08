//! Things drawn over the 3D image: the legend, the view cube, loading and
//! error boxes, and hints.

use super::icons;
use eframe::egui;
use gc_view::StandardView;
use glam::Vec3;

use super::App;

const CUBE_HALF: f32 = 26.0;

struct Face {
    label: &'static str,
    view: StandardView,
    normal: Vec3,
    /// Corners in order around the face.
    corners: [Vec3; 4],
}

fn faces() -> [Face; 6] {
    let c = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    [
        Face {
            label: "Top",
            view: StandardView::Top,
            normal: Vec3::Z,
            corners: [
                c(-1., -1., 1.),
                c(1., -1., 1.),
                c(1., 1., 1.),
                c(-1., 1., 1.),
            ],
        },
        Face {
            label: "Bottom",
            view: StandardView::Bottom,
            normal: -Vec3::Z,
            corners: [
                c(-1., -1., -1.),
                c(-1., 1., -1.),
                c(1., 1., -1.),
                c(1., -1., -1.),
            ],
        },
        Face {
            label: "Front",
            view: StandardView::Front,
            normal: -Vec3::Y,
            corners: [
                c(-1., -1., -1.),
                c(1., -1., -1.),
                c(1., -1., 1.),
                c(-1., -1., 1.),
            ],
        },
        Face {
            label: "Back",
            view: StandardView::Back,
            normal: Vec3::Y,
            corners: [
                c(1., 1., -1.),
                c(-1., 1., -1.),
                c(-1., 1., 1.),
                c(1., 1., 1.),
            ],
        },
        Face {
            label: "Left",
            view: StandardView::Left,
            normal: -Vec3::X,
            corners: [
                c(-1., 1., -1.),
                c(-1., -1., -1.),
                c(-1., -1., 1.),
                c(-1., 1., 1.),
            ],
        },
        Face {
            label: "Right",
            view: StandardView::Right,
            normal: Vec3::X,
            corners: [
                c(1., -1., -1.),
                c(1., 1., -1.),
                c(1., 1., 1.),
                c(1., -1., 1.),
            ],
        },
    ]
}

fn inside(poly: &[egui::Pos2; 4], p: egui::Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (poly[i], poly[(i + 1) % 4]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if sign != cross.signum() {
            return false;
        }
    }
    true
}

impl App {
    fn cube_centre(rect: egui::Rect) -> egui::Pos2 {
        rect.right_top() + egui::vec2(-58.0, 58.0)
    }

    /// Faces of the view cube that face the camera, as screen polygons.
    fn cube_faces(&self, rect: egui::Rect) -> Vec<(Face, [egui::Pos2; 4], f32)> {
        let centre = Self::cube_centre(rect);
        let (right, up, back) = (self.camera.right(), self.camera.up(), self.camera.back());
        faces()
            .into_iter()
            .filter_map(|face| {
                let facing = face.normal.dot(back);
                if facing <= 0.02 {
                    return None;
                }
                let poly = face
                    .corners
                    .map(|p| centre + egui::vec2(p.dot(right), -p.dot(up)) * CUBE_HALF);
                Some((face, poly, facing))
            })
            .collect()
    }

    /// Handle a click on the view cube. Returns true when the mouse is over
    /// it, so the click is not also used to pick a move.
    pub(super) fn view_cube_click(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
    ) -> bool {
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return false;
        };
        if (pos - Self::cube_centre(rect)).length() > CUBE_HALF * 1.8 {
            return false;
        }
        let hit = self
            .cube_faces(rect)
            .into_iter()
            .find(|(_, poly, _)| inside(poly, pos));
        if let (true, Some((face, _, _))) = (response.clicked(), &hit) {
            self.camera.set_standard_view(face.view);
            self.pending_fit = true;
        }
        hit.is_some()
    }

    pub(super) fn draw_view_cube(&self, ui: &egui::Ui, rect: egui::Rect) {
        let painter = ui.painter_at(rect);
        let hover = ui.input(|i| i.pointer.hover_pos());
        let visuals = ui.visuals();
        let base = if visuals.dark_mode {
            egui::Color32::from_rgb(58, 64, 76)
        } else {
            egui::Color32::from_rgb(214, 219, 226)
        };
        let lit = visuals.selection.bg_fill;
        let stroke = egui::Stroke::new(1.0, visuals.weak_text_color());
        for (face, poly, facing) in self.cube_faces(rect) {
            let hovered = hover.is_some_and(|p| inside(&poly, p));
            let fill = if hovered {
                lit
            } else {
                base.gamma_multiply(0.55 + 0.45 * facing)
            };
            painter.add(egui::Shape::convex_polygon(poly.to_vec(), fill, stroke));
            if facing > 0.35 {
                let mid = egui::pos2(
                    poly.iter().map(|p| p.x).sum::<f32>() / 4.0,
                    poly.iter().map(|p| p.y).sum::<f32>() / 4.0,
                );
                painter.text(
                    mid,
                    egui::Align2::CENTER_CENTER,
                    face.label,
                    egui::FontId::proportional(10.5),
                    visuals.text_color(),
                );
            }
        }
        // Axis arrows from the cube's lower front-left corner.
        let centre = Self::cube_centre(rect);
        let (right, up) = (self.camera.right(), self.camera.up());
        let to_screen = |p: Vec3| centre + egui::vec2(p.dot(right), -p.dot(up)) * CUBE_HALF;
        let origin = Vec3::new(-1.0, -1.0, -1.0);
        for (axis, color, name) in [
            (Vec3::X, egui::Color32::from_rgb(230, 70, 70), "X"),
            (Vec3::Y, egui::Color32::from_rgb(70, 200, 90), "Y"),
            (Vec3::Z, egui::Color32::from_rgb(80, 130, 240), "Z"),
        ] {
            let tip = to_screen(origin + axis * 2.7);
            painter.line_segment([to_screen(origin), tip], egui::Stroke::new(2.0, color));
            painter.text(
                tip,
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(10.0),
                color,
            );
        }
    }

    pub(super) fn overlays(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let painter = ui.painter_at(rect);
        let text_color = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let font = egui::FontId::proportional(13.0);

        // Gradient legend.
        if let (Some(legend), Some(_), false) = (self.legend, &self.doc, self.solid_mode()) {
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

        if self.outside_bed() && !self.solid_mode() {
            painter.text(
                rect.center_top() + egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_TOP,
                "The print does not fit on the bed",
                egui::FontId::proportional(15.0),
                ui.visuals().warn_fg_color,
            );
        }

        if let Some(job) = &self.job {
            let frac = job.loading.progress.fraction();
            let opening = matches!(job.kind, super::JobKind::Open(_));
            let panel = egui::Rect::from_center_size(rect.center(), egui::vec2(360.0, 84.0));
            let mut cancel = false;
            let title = if opening {
                format!("Loading {}…", job.name)
            } else {
                "Applying the change…".to_string()
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(panel.width() - 24.0);
                    ui.label(title);
                    ui.add(egui::ProgressBar::new(frac).show_percentage());
                    cancel = icons::button(ui, "Cancel").clicked();
                });
            });
            if cancel {
                job.loading.cancel();
            }
        } else if self.doc.is_none() && !self.solid_mode() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop a G-code file or a photo here, or press Ctrl+O",
                egui::FontId::proportional(20.0),
                weak,
            );
        }

        if let Some(error) = self.error.clone() {
            let panel = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(16.0, 16.0),
                egui::vec2((rect.width() - 150.0).clamp(200.0, 640.0), 60.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, &error);
                        if icons::button(ui, "Dismiss").clicked() {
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
            if self.solid_mode() {
                "drag: rotate · right-drag or shift-drag: move · wheel: zoom · double-click: fit"
            } else {
                "click: select move · drag: rotate · right-drag or shift-drag: move · wheel: zoom · double-click: fit"
            },
            egui::FontId::proportional(11.0),
            weak,
        );
    }
}
