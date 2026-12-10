//! Painting a patch on the part in the 3D view: dabs of a round brush,
//! inside which the slicer makes the part differently.

use eframe::egui;

use super::{slicing, App};

impl App {
    /// With the brush switched on: a drag or a click on the part leaves
    /// dabs, and the patch is drawn over the view. True when the pointer
    /// was used for it, so the view does not turn.
    pub(super) fn paint_on_part(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, aspect: f32) -> bool {
        let Some(offset) = self.blueprint_solid().or_else(|| self.design_solid()).map(|(_, offset)| offset) else {
            return false;
        };
        let camera = self.camera;
        // (For a picture of it: dabs given beforehand, as "x,y,z,size;...".)
        static GIVEN: std::sync::Once = std::sync::Once::new();
        GIVEN.call_once(|| {
            if let (Ok(text), Ok(mut patch)) = (std::env::var("GCODE_CAD_PAINTED"), slicing::patch().lock()) {
                for dab in text.split(';') {
                    let n: Vec<f32> = dab.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                    if n.len() >= 4 {
                        patch.dabs.push(([n[0], n[1], n[2]], n[3]));
                        patch.kinds.push(n.get(4).map_or(0, |k| (*k as u8).min(5)));
                    }
                }
                patch.painting = !patch.dabs.is_empty();
            }
            // (To try the brush with the mouse: it is on from the start.)
            if let (Some(_), Ok(mut patch)) = (std::env::var_os("GCODE_CAD_PAINTING"), slicing::patch().lock()) {
                patch.painting = true;
            }
        });
        let Ok(mut patch) = slicing::patch().lock() else {
            return false;
        };
        // The paint itself: the part's own skin coloured where a dab
        // reaches, whenever the dabs or the part changed.
        let now = (!patch.dabs.is_empty()).then(|| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for (n, (p, r)) in patch.dabs.iter().enumerate() {
                (p.map(f32::to_bits), r.to_bits(), patch.kinds.get(n).copied().unwrap_or(0)).hash(&mut h);
            }
            h.finish()
        });
        if now != self.painted_shown && !self.solid_shown.0.is_empty() {
            let dabs: Vec<(glam::Vec3, f32)> = patch.dabs.iter().map(|(p, r)| (glam::Vec3::from(*p) + offset, *r)).collect();
            let kinds: Vec<u8> = (0..dabs.len()).map(|n| patch.kinds.get(n).copied().unwrap_or(0)).collect();
            let lo = dabs.iter().fold(glam::Vec3::splat(f32::MAX), |lo, (p, r)| lo.min(*p - glam::Vec3::splat(*r)));
            let hi = dabs.iter().fold(glam::Vec3::splat(f32::MIN), |hi, (p, r)| hi.max(*p + glam::Vec3::splat(*r)));
            // (Big flat faces near the paint are cut into small ones
            // first, so its edge is round and not the edge of a face.)
            let (mut triangles, mut colours): (Vec<[[f32; 3]; 3]>, Vec<[u8; 4]>) = (Vec::with_capacity(self.solid_shown.0.len()), Vec::with_capacity(self.solid_shown.0.len()));
            let mut todo: Vec<([glam::Vec3; 3], u8)> = Vec::new();
            for (t, colour) in self.solid_shown.0.iter().zip(&self.solid_shown.1) {
                todo.push((t.map(glam::Vec3::from), 0));
                while let Some((t, depth)) = todo.pop() {
                    let near = !dabs.is_empty() && t[0].min(t[1]).min(t[2]).cmple(hi).all() && t[0].max(t[1]).max(t[2]).cmpge(lo).all();
                    let longest = (t[0] - t[1]).length().max((t[1] - t[2]).length()).max((t[2] - t[0]).length());
                    if near && depth < 7 && longest > 0.8 && triangles.len() < 1_500_000 {
                        let (ab, bc, ca) = ((t[0] + t[1]) / 2.0, (t[1] + t[2]) / 2.0, (t[2] + t[0]) / 2.0);
                        todo.extend([([t[0], ab, ca], depth + 1), ([ab, t[1], bc], depth + 1), ([ca, bc, t[2]], depth + 1), ([ab, bc, ca], depth + 1)]);
                        continue;
                    }
                    let mut colour = *colour;
                    let mid = (t[0] + t[1] + t[2]) / 3.0;
                    // (The last dab that reaches it: as light or dark as
                    // the skin was there.)
                    if let Some(n) = (0..dabs.len()).rev().filter(|_| near).find(|n| (mid - dabs[*n].0).length_squared() <= dabs[*n].1 * dabs[*n].1) {
                        let shade = colour[2] as f32 / 235.0;
                        let paint = [[255.0, 135.0, 30.0], [60.0, 210.0, 90.0], [235.0, 60.0, 60.0], [150.0, 110.0, 255.0], [240.0, 215.0, 50.0], [70.0, 205.0, 235.0]][kinds[n].min(5) as usize];
                        colour = [(paint[0] * shade).min(255.0) as u8, (paint[1] * shade).min(255.0) as u8, (paint[2] * shade).min(255.0) as u8, 255];
                    }
                    triangles.push(t.map(|p| p.to_array()));
                    colours.push(colour);
                }
            }
            let triangles = &triangles;
            self.renderer.set_mesh(triangles, &colours);
            self.generation += 1;
            self.painted_shown = now;
        }
        if !patch.painting {
            return false;
        }
        let Some((mesh, _)) = self.blueprint_solid().or_else(|| self.design_solid()) else {
            return false;
        };
        let ray = |pos: egui::Pos2| {
            let ndc = glam::Vec2::new((pos.x - rect.left()) / rect.width() * 2.0 - 1.0, 1.0 - (pos.y - rect.top()) / rect.height() * 2.0);
            let back = camera.view_proj(aspect).inverse();
            let from = back.project_point3(ndc.extend(0.0));
            (from, (back.project_point3(ndc.extend(1.0)) - from).normalize_or_zero())
        };
        let on_screen = |p: glam::Vec3| {
            let c = camera.view_proj(aspect) * p.extend(1.0);
            (c.w > 1e-4).then(|| egui::pos2(rect.left() + (c.x / c.w * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - c.y / c.w * 0.5) * rect.height()))
        };
        // Where the pointer's ray first meets the part, in the part's own
        // measure.
        let hit = |pos: egui::Pos2| -> Option<glam::Vec3> {
            let (eye, toward) = ray(pos);
            let eye = eye - offset;
            let mut nearest: Option<f32> = None;
            for t in 0..mesh.triangles.len() {
                let [a, b, c] = mesh.corners(t).map(glam::Vec3::from);
                let (ab, ac) = (b - a, c - a);
                let p = toward.cross(ac);
                let det = ab.dot(p);
                if det.abs() < 1e-9 {
                    continue;
                }
                let s = eye - a;
                let u = s.dot(p) / det;
                let q = s.cross(ab);
                let v = toward.dot(q) / det;
                let far = ac.dot(q) / det;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0 && nearest.is_none_or(|d| far < d) {
                    nearest = Some(far);
                }
            }
            nearest.map(|far| eye + toward * far)
        };
        let shift = ui.input(|i| i.modifiers.shift);
        let mut used = false;
        if patch.painting && !shift {
            let pressed = response.dragged_by(egui::PointerButton::Primary) || response.clicked() || response.drag_started_by(egui::PointerButton::Primary);
            if pressed {
                used = true;
                if let Some(at) = response.interact_pointer_pos().and_then(&hit) {
                    let brush = patch.brush.clamp(1.0, 50.0);
                    // (Not one on top of the other: a third of a brush apart.)
                    let kind = patch.kind.min(4);
                    let kinds: Vec<u8> = (0..patch.dabs.len()).map(|n| patch.kinds.get(n).copied().unwrap_or(0)).collect();
                    if patch.dabs.len() < 4000 && patch.dabs.iter().zip(&kinds).all(|((p, r), k)| *k != kind || (glam::Vec3::from(*p) - at).length() > brush.min(*r) / 3.0) {
                        patch.dabs.push((at.to_array(), brush));
                        patch.kinds = kinds;
                        patch.kinds.push(kind);
                    }
                }
            }
        }
        // The patch, and the brush under the pointer.
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("painted patch"))).with_clip_rect(rect);
        let size_at = |p: glam::Vec3, r: f32| -> Option<(egui::Pos2, f32)> {
            let (mid, edge) = (on_screen(p + offset)?, on_screen(p + offset + camera.right() * r)?);
            Some((mid, mid.distance(edge)))
        };
        if patch.painting {
            if let Some((mid, wide)) = ui.input(|i| i.pointer.hover_pos()).filter(|at| rect.contains(*at)).and_then(&hit).and_then(|at| size_at(at, patch.brush.clamp(1.0, 50.0))) {
                painter.circle_stroke(mid, wide, egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 170, 60)));
            }
            painter.text(
                rect.center_top() + egui::vec2(0.0, 10.0),
                egui::Align2::CENTER_TOP,
                "Painting: drag over the part · hold Shift to turn the view",
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(255, 190, 110),
            );
        }
        used
    }
}
