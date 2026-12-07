//! Orbit camera for a Z-up world (the printer bed is the XY plane).

use glam::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Point the camera looks at and orbits around.
    pub target: Vec3,
    /// Rotation around Z in radians; 0 looks along +Y from the front.
    pub yaw: f32,
    /// Elevation in radians; 0 is level, π/2 looks straight down.
    pub pitch: f32,
    pub distance: f32,
    /// Vertical field of view in radians.
    pub fov: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardView {
    Iso,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
}

const PITCH_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - 0.001;

impl Default for Camera {
    fn default() -> Self {
        Camera {
            target: Vec3::new(125.0, 125.0, 0.0),
            yaw: -0.6,
            pitch: 0.6,
            distance: 500.0,
            fov: 35f32.to_radians(),
        }
    }
}

impl Camera {
    /// Unit vector from the target towards the eye.
    pub fn back(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, -cy * cp, sp)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    pub fn up(&self) -> Vec3 {
        // Looking straight down, "up" on screen is the direction the camera faces.
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(-sy * sp, cy * sp, cp)
    }

    pub fn view(&self) -> Mat4 {
        // Right-handed look-at: the camera looks down its own -Z.
        let eye = self.eye();
        let f = (self.target - eye).normalize_or_zero();
        let s = f.cross(self.up()).normalize_or_zero();
        let u = s.cross(f);
        Mat4::from_cols(
            Vec4::new(s.x, u.x, -f.x, 0.0),
            Vec4::new(s.y, u.y, -f.y, 0.0),
            Vec4::new(s.z, u.z, -f.z, 0.0),
            Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
        )
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.02).clamp(0.05, 50.0);
        let far = self.distance * 20.0 + 5000.0;
        // Right-handed perspective with depth 0..1, as wgpu expects.
        let h = 1.0 / (self.fov * 0.5).tan();
        let w = h / aspect.max(0.01);
        let r = far / (near - far);
        Mat4::from_cols(
            Vec4::new(w, 0.0, 0.0, 0.0),
            Vec4::new(0.0, h, 0.0, 0.0),
            Vec4::new(0.0, 0.0, r, -1.0),
            Vec4::new(0.0, 0.0, r * near, 0.0),
        )
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    /// World units covered by one pixel at clip-space w = 1.
    pub fn pixel_scale(&self, viewport_height_px: f32) -> f32 {
        2.0 * (self.fov * 0.5).tan() / viewport_height_px.max(1.0)
    }

    /// Rotate by a mouse drag given in pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Slide the target so the scene follows the mouse.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height_px: f32) {
        let scale = self.pixel_scale(viewport_height_px) * self.distance;
        let up = self.up();
        self.target += (-self.right() * dx + up * dy) * scale;
    }

    /// `factor` below 1 moves closer.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.5, 20_000.0);
    }

    /// Unit vector pointing right on screen.
    pub fn right(&self) -> Vec3 {
        self.up().cross(self.back()).normalize_or_zero()
    }

    /// Zoom while keeping the point under the cursor where it is. `ndc` is
    /// the cursor position in the view, -1..=1 with +y up.
    pub fn zoom_at(&mut self, factor: f32, ndc: [f32; 2], aspect: f32) {
        let before = self.distance;
        self.zoom(factor);
        let applied = self.distance / before;
        let half_h = (self.fov * 0.5).tan() * before;
        let half_w = half_h * aspect;
        let offset = self.right() * (ndc[0] * half_w) + self.up() * (ndc[1] * half_h);
        self.target += offset * (1.0 - applied);
    }

    /// Frame a bounding box as tightly as the viewing direction allows.
    pub fn fit(&mut self, min: Vec3, max: Vec3, aspect: f32) {
        self.target = (min + max) * 0.5;
        let (right, up, back) = (self.right(), self.up(), self.back());
        let tan_v = (self.fov * 0.5).tan();
        let tan_h = tan_v * aspect.max(0.01);
        // The distance at which the corner that needs the most room just fits.
        let mut distance = 1.0f32;
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            ) - self.target;
            let depth = corner.dot(back);
            distance = distance.max(corner.dot(right).abs() / tan_h + depth);
            distance = distance.max(corner.dot(up).abs() / tan_v + depth);
        }
        self.distance = (distance * 1.12).clamp(0.5, 20_000.0);
    }

    pub fn set_standard_view(&mut self, view: StandardView) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let (yaw, pitch) = match view {
            StandardView::Iso => (-0.6, 0.6),
            StandardView::Top => (0.0, PITCH_LIMIT),
            StandardView::Bottom => (0.0, -PITCH_LIMIT),
            StandardView::Front => (0.0, 0.0),
            StandardView::Back => (PI, 0.0),
            StandardView::Left => (-FRAC_PI_2, 0.0),
            StandardView::Right => (FRAC_PI_2, 0.0),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(cam: &Camera, p: Vec3, aspect: f32) -> Vec3 {
        cam.view_proj(aspect).project_point3(p)
    }

    #[test]
    fn target_is_in_the_middle_of_the_screen() {
        let cam = Camera::default();
        let ndc = project(&cam, cam.target, 1.6);
        assert!(ndc.x.abs() < 1e-4 && ndc.y.abs() < 1e-4);
        assert!(ndc.z > 0.0 && ndc.z < 1.0);
    }

    #[test]
    fn front_view_has_x_to_the_right_and_z_up() {
        let mut cam = Camera::default();
        cam.set_standard_view(StandardView::Front);
        let o = project(&cam, cam.target, 1.0);
        let x = project(&cam, cam.target + Vec3::X * 10.0, 1.0);
        let z = project(&cam, cam.target + Vec3::Z * 10.0, 1.0);
        assert!(x.x > o.x + 0.01 && (x.y - o.y).abs() < 1e-4);
        assert!(z.y > o.y + 0.01 && (z.x - o.x).abs() < 1e-4);
    }

    #[test]
    fn top_view_has_x_to_the_right_and_y_up() {
        let mut cam = Camera::default();
        cam.set_standard_view(StandardView::Top);
        let o = project(&cam, cam.target, 1.0);
        let x = project(&cam, cam.target + Vec3::X * 10.0, 1.0);
        let y = project(&cam, cam.target + Vec3::Y * 10.0, 1.0);
        assert!(x.x > o.x + 0.01 && (x.y - o.y).abs() < 1e-3);
        assert!(y.y > o.y + 0.01 && (y.x - o.x).abs() < 1e-3);
    }

    #[test]
    fn fit_keeps_the_whole_box_on_screen() {
        for aspect in [0.5, 1.0, 2.5] {
            let mut cam = Camera::default();
            let (min, max) = (Vec3::new(10.0, 20.0, 0.0), Vec3::new(210.0, 80.0, 150.0));
            cam.fit(min, max, aspect);
            for i in 0..8 {
                let corner = Vec3::new(
                    if i & 1 == 0 { min.x } else { max.x },
                    if i & 2 == 0 { min.y } else { max.y },
                    if i & 4 == 0 { min.z } else { max.z },
                );
                let ndc = project(&cam, corner, aspect);
                assert!(
                    ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0,
                    "{ndc:?} at aspect {aspect}"
                );
            }
        }
    }

    #[test]
    fn fit_is_tight() {
        // A flat square seen from above should nearly fill the shorter side.
        let mut cam = Camera::default();
        cam.set_standard_view(StandardView::Top);
        cam.fit(Vec3::new(0.0, 0.0, 0.0), Vec3::new(100.0, 100.0, 0.0), 1.0);
        let edge = project(&cam, Vec3::new(100.0, 50.0, 0.0), 1.0);
        assert!(edge.x > 0.8 && edge.x <= 1.0, "{}", edge.x);
    }

    #[test]
    fn zooming_at_the_cursor_keeps_that_point_still() {
        let mut cam = Camera::default();
        let aspect = 1.5;
        // A point on the plane through the target that faces the camera.
        let world = cam.target + cam.right() * 40.0 + cam.up() * -25.0;
        let before = project(&cam, world, aspect);
        cam.zoom_at(0.5, [before.x, before.y], aspect);
        let after = project(&cam, world, aspect);
        assert!(
            (after.x - before.x).abs() < 1e-3 && (after.y - before.y).abs() < 1e-3,
            "{before:?} {after:?}"
        );
    }

    #[test]
    fn panning_right_moves_the_scene_right() {
        let mut cam = Camera::default();
        let before = project(&cam, Vec3::new(125.0, 125.0, 0.0), 1.0);
        cam.pan(50.0, 0.0, 800.0);
        let after = project(&cam, Vec3::new(125.0, 125.0, 0.0), 1.0);
        assert!(after.x > before.x + 0.05);
        // 50 px of an 800 px high view is 0.125 in NDC.
        assert!(
            (after.x - before.x - 0.125).abs() < 0.01,
            "{}",
            after.x - before.x
        );
    }
}
