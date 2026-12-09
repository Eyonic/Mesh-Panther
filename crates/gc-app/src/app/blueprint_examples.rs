//! Example parts made with the blueprint tools, from easy to hard. Each
//! one is made the way a person would: choose the outside shape, draw
//! shapes with the shape tool, set distances with the measure tool, copy
//! in rows and rings, extrude or give a hole a depth.

use super::*;
use gc_blueprint::tidy::Basic;

/// A blueprint being made with the tools.
struct Maker(Session);

impl Maker {
    /// A plain block `w` wide, `d` deep and `h` high, seen from above.
    fn new(name: &str, w: f32, d: f32, h: f32) -> Self {
        let bp = Blueprint {
            width: w,
            depth: d,
            height: h,
            ..Blueprint::default()
        };
        let mut session = Session::new(bp, name.into());
        session.shown = View::Top;
        Maker(session)
    }

    fn view(&mut self, view: View) -> &mut Self {
        self.0.shown = view;
        self
    }

    fn outside(&mut self, kind: Basic) -> &mut Self {
        self.0.set_outside(self.0.shown, kind);
        self
    }

    /// The outside drawn point by point (mm).
    fn outline(&mut self, mm: &[[f32; 2]]) -> &mut Self {
        let view = self.0.shown;
        let size = self.0.bp.view_size(view);
        self.0.bp.shape_mut(view).loops[0] =
            mm.iter().map(|p| [p[0] / size[0], p[1] / size[1]]).collect();
        self
    }

    /// The shape tool: drag from `lo` to `hi` (mm). It stays selected.
    fn draw(&mut self, kind: Basic, lo: [f32; 2], hi: [f32; 2]) -> &mut Self {
        let view = self.0.shown;
        let size = self.0.bp.view_size(view);
        let (lo, hi) = Session::drawn_box(
            size,
            [lo[0] / size[0], lo[1] / size[1]],
            [hi[0] / size[0], hi[1] / size[1]],
            false,
            false,
        );
        self.0.add_outline(view, gc_blueprint::tidy::basic(kind, lo, hi, size));
        self
    }

    /// A circle of diameter `d` with its middle at `c`.
    fn circle(&mut self, c: [f32; 2], d: f32) -> &mut Self {
        self.draw(Basic::Circle, [c[0] - d / 2.0, c[1] - d / 2.0], [c[0] + d / 2.0, c[1] + d / 2.0])
    }

    /// The extrude button (above zero) or the hole-depth button (below).
    fn depth(&mut self, height: f32, both: bool) -> &mut Self {
        self.0.extrude_selected(height).expect("can be extruded");
        if let Some(b) = self.0.extrusion_both() {
            *b = both;
        }
        self
    }

    /// The measure tool between the selected shape and the one before it.
    fn apart(&mut self, way: u8, distance: f32) -> &mut Self {
        let (view, l) = self.0.outline.expect("a shape is selected");
        self.0.tool = Tool::Measure;
        self.0.measure = vec![Thing::Outline(view, l - 1), Thing::Outline(view, l)];
        self.0.measure_way = way;
        assert!(self.0.set_measured(distance));
        self.0.measure.clear();
        self.0.tool = Tool::Pointer;
        self
    }

    fn grid(&mut self, across: usize, up: usize, step: [f32; 2]) -> &mut Self {
        self.0.copies_grid(across, up, step);
        self
    }

    fn ring(&mut self, count: usize, centre: [f32; 2]) -> &mut Self {
        self.0.copies_ring(count, centre);
        self
    }

    fn mirror(&mut self, across: bool) -> &mut Self {
        self.0.mirror_copy(across);
        self
    }

    fn done(&mut self) -> Session {
        let mut session = std::mem::replace(&mut self.0, Session::new(Blueprint::default(), String::new()));
        session.bp.sanitize();
        session.outline = None;
        session.undo.clear();
        session.tool = Tool::Pointer;
        session
    }
}

/// The names of the examples, easiest first.
pub const NAMES: [&str; 20] = [
    "key tag",
    "washer",
    "coaster",
    "switch plate",
    "corner brace",
    "spanner",
    "dice",
    "domino",
    "star knob",
    "vent grille",
    "flange",
    "pegboard",
    "spool",
    "door wedge",
    "wall hook",
    "tray",
    "organizer",
    "dial",
    "building brick",
    "medal",
];

/// The example with that name.
pub fn make(name: &str) -> Option<Session> {
    let s = match name {
        "key tag" => Maker::new(name, 50.0, 24.0, 3.0)
            .outside(Basic::Rounded)
            .circle([9.0, 12.0], 6.0)
            .done(),
        "washer" => Maker::new(name, 30.0, 30.0, 2.5)
            .outside(Basic::Circle)
            .circle([15.0, 15.0], 12.0)
            .done(),
        "coaster" => Maker::new(name, 90.0, 90.0, 5.0)
            .outside(Basic::Hexagon)
            .circle([45.0, 45.0], 66.0)
            .depth(-2.0, false)
            .done(),
        "switch plate" => Maker::new(name, 80.0, 120.0, 4.0)
            .outside(Basic::Rounded)
            .draw(Basic::Box, [29.0, 38.0], [51.0, 82.0])
            .circle([40.0, 20.0], 4.0)
            .circle([40.0, 30.0], 4.0)
            // The two screws are 83.5 mm apart, as on a real switch.
            .apart(2, 83.5)
            .done(),
        "corner brace" => Maker::new(name, 70.0, 70.0, 4.0)
            .outline(&[[0.0, 0.0], [70.0, 0.0], [70.0, 14.0], [14.0, 70.0], [0.0, 70.0]])
            .circle([9.0, 9.0], 5.0)
            .circle([58.0, 8.0], 5.0)
            .circle([8.0, 58.0], 5.0)
            .done(),
        "spanner" => Maker::new(name, 130.0, 30.0, 5.0)
            .outside(Basic::Slot)
            .draw(Basic::Hexagon, [7.0, 7.0], [23.0, 23.0])
            .mirror(true)
            .draw(Basic::Slot, [40.0, 11.0], [90.0, 19.0])
            .depth(-1.5, true)
            .done(),
        "dice" => Maker::new(name, 20.0, 20.0, 20.0)
            .outside(Basic::Rounded)
            .circle([5.0, 5.0], 3.6)
            .depth(-1.2, true)
            .grid(2, 2, [10.0, 10.0])
            .circle([10.0, 10.0], 3.6)
            .depth(-1.2, true)
            .done(),
        "domino" => Maker::new(name, 24.0, 48.0, 7.0)
            .outside(Basic::Rounded)
            .draw(Basic::Slot, [3.0, 23.2], [21.0, 24.8])
            .depth(-1.0, false)
            .circle([6.5, 30.5], 3.4)
            .depth(-1.2, false)
            .grid(2, 3, [11.0, 5.5])
            .circle([12.0, 12.0], 3.4)
            .depth(-1.2, false)
            .done(),
        "star knob" => Maker::new(name, 56.0, 56.0, 16.0)
            .outside(Basic::Star)
            .draw(Basic::Hexagon, [21.5, 21.5], [34.5, 34.5])
            .circle([28.0, 28.0], 30.0)
            .depth(3.0, false)
            .done(),
        "vent grille" => Maker::new(name, 110.0, 70.0, 3.0)
            .outside(Basic::Rounded)
            .draw(Basic::Slot, [13.0, 12.0], [18.0, 58.0])
            .grid(9, 1, [10.0, 0.0])
            .done(),
        "flange" => Maker::new(name, 90.0, 90.0, 6.0)
            .outside(Basic::Circle)
            .circle([45.0, 45.0], 52.0)
            .depth(8.0, false)
            .circle([45.0, 45.0], 34.0)
            .circle([45.0, 81.0], 7.0)
            .ring(6, [45.0, 45.0])
            .done(),
        "pegboard" => Maker::new(name, 130.0, 90.0, 4.0)
            .outside(Basic::Rounded)
            .circle([15.0, 15.0], 5.0)
            .grid(11, 7, [10.0, 10.0])
            .done(),
        "spool" => {
            let mut m = Maker::new(name, 50.0, 50.0, 60.0);
            m.view(View::Front).outline(&[
                [0.0, 0.0],
                [50.0, 0.0],
                [50.0, 5.0],
                [36.0, 8.0],
                [36.0, 52.0],
                [50.0, 55.0],
                [50.0, 60.0],
                [0.0, 60.0],
                [0.0, 55.0],
                [14.0, 52.0],
                [14.0, 8.0],
                [0.0, 5.0],
            ]);
            m.0.bp.build = Build::Turned;
            m.done()
        }
        "door wedge" => Maker::new(name, 110.0, 40.0, 26.0)
            .outside(Basic::Rounded)
            .circle([96.0, 20.0], 9.0)
            .view(View::Front)
            .outline(&[[0.0, 0.0], [110.0, 0.0], [110.0, 26.0], [84.0, 26.0], [0.0, 2.0]])
            .done(),
        "wall hook" => Maker::new(name, 46.0, 22.0, 80.0)
            .view(View::Front)
            .outline(&[
                [38.0, 0.0],
                [46.0, 0.0],
                [46.0, 80.0],
                [38.0, 80.0],
                [38.0, 26.0],
                [30.0, 14.0],
                [14.0, 14.0],
                [8.0, 22.0],
                [8.0, 36.0],
                [0.0, 36.0],
                [0.0, 18.0],
                [9.0, 6.0],
                [30.0, 6.0],
            ])
            .view(View::Side)
            .outside(Basic::Rounded)
            .circle([11.0, 68.0], 4.5)
            .circle([11.0, 48.0], 4.5)
            .done(),
        "tray" => Maker::new(name, 130.0, 90.0, 22.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [3.0, 3.0], [127.0, 87.0])
            .depth(-19.5, false)
            .done(),
        "organizer" => Maker::new(name, 160.0, 90.0, 28.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [4.0, 4.0], [52.0, 86.0])
            .depth(-25.0, false)
            .grid(3, 1, [52.0, 0.0])
            .done(),
        "dial" => Maker::new(name, 44.0, 44.0, 18.0)
            .outside(Basic::Circle)
            .draw(Basic::Slot, [20.5, 24.0], [23.5, 42.0])
            .depth(-1.5, false)
            .circle([22.0, 40.0], 3.0)
            .depth(1.0, false)
            .ring(12, [22.0, 22.0])
            .view(View::Front)
            .outline(&[[4.0, 0.0], [40.0, 0.0], [44.0, 4.0], [44.0, 18.0], [0.0, 18.0], [0.0, 4.0]])
            .done(),
        "building brick" => Maker::new(name, 32.0, 16.0, 9.6)
            .circle([4.0, 4.0], 4.8)
            .depth(1.7, false)
            .grid(4, 2, [8.0, 8.0])
            .done(),
        "medal" => Maker::new(name, 64.0, 64.0, 4.0)
            .outside(Basic::Circle)
            .draw(Basic::Star, [14.0, 12.0], [50.0, 46.0])
            .depth(1.4, true)
            .circle([32.0, 57.0], 5.0)
            .circle([32.0, 6.0], 3.0)
            .depth(1.0, true)
            .ring(16, [32.0, 32.0])
            .done(),
        _ => return None,
    };
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_example_builds_a_solid() {
        for name in NAMES {
            let session = make(name).unwrap_or_else(|| panic!("no example {name}"));
            let mesh = gc_blueprint::build(&session.bp, 0.0);
            let block = (session.bp.width * session.bp.depth * session.bp.height) as f64;
            assert!(
                mesh.volume() > 0.05 * block && mesh.volume() < 1.6 * block,
                "{name}: {} mm3 of a {block} mm3 block",
                mesh.volume()
            );
        }
    }
}
