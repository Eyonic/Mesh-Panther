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
        self.0.set_faces(if both { 2 } else { 0 });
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

    /// Which face the selected bump or pocket is on: 1 the opposite one.
    fn face(&mut self, face: u8) -> &mut Self {
        self.0.set_faces(face);
        self
    }

    /// Round, like on a lathe: the front drawing turned about its middle.
    fn turned(&mut self) -> &mut Self {
        self.0.bp.build = Build::Turned;
        self.0.bp.depth = self.0.bp.width;
        self.0.set_outside(View::Top, Basic::Circle);
        self
    }

    /// The finish: outer edges rounded `edge` mm; hollow with `wall` mm
    /// walls when that is not 0, open at the top or closed.
    fn finish(&mut self, edge: f32, wall: f32, open: bool) -> &mut Self {
        self.0.bp.edge = edge;
        self.0.bp.shell = wall;
        self.0.bp.shell_open = open;
        self
    }

    /// The finish: inside corners filled `radius` mm round.
    fn inner(&mut self, radius: f32) -> &mut Self {
        self.0.bp.inner = radius;
        self.0.bp.edge = 1.0;
        self
    }

    /// The "slant" number: sides this many degrees from straight.
    fn slant(&mut self, degrees: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").slant = degrees;
        self
    }

    /// "Round its edge" under More.
    fn edge(&mut self, radius: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.round = radius;
        self
    }

    /// "Changes into" under More: that shape, this many % as wide.
    fn into(&mut self, kind: Basic, share: f32) -> &mut Self {
        let view = self.0.shown;
        let size = self.0.bp.view_size(view);
        let d = self.0.selected_detail_mut().expect("a bump or pocket is selected");
        let (lo, hi) = gc_blueprint::tidy::box_mm(&d.outline, size);
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let half = [(hi[0] - lo[0]) * share / 200.0, (hi[1] - lo[1]) * share / 200.0];
        let top = gc_blueprint::tidy::basic(kind, [c[0] - half[0], c[1] - half[1]], [c[0] + half[0], c[1] + half[1]], size);
        d.more.top = gc_blueprint::tidy::within(&top, &d.outline, size);
        self
    }

    /// "By way of, halfway" under More: that shape, this many % as wide.
    fn by(&mut self, kind: Basic, share: f32) -> &mut Self {
        let view = self.0.shown;
        let size = self.0.bp.view_size(view);
        let d = self.0.selected_detail_mut().expect("a bump or pocket is selected");
        let (lo, hi) = gc_blueprint::tidy::box_mm(&d.outline, size);
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let half = [(hi[0] - lo[0]) * share / 200.0, (hi[1] - lo[1]) * share / 200.0];
        let mid = gc_blueprint::tidy::basic(kind, [c[0] - half[0], c[1] - half[1]], [c[0] + half[0], c[1] + half[1]], size);
        d.more.mid = gc_blueprint::tidy::within(&mid, &d.outline, size);
        self
    }

    /// The "square bar" tick under More.
    fn square(&mut self) -> &mut Self {
        self.0.selected_detail_mut().expect("a bar is selected").more.sweep_square = true;
        self
    }

    /// The cross-section of a bar: thickness across, height up, in 0..1.
    fn section(&mut self, points: &[[f32; 2]]) -> &mut Self {
        self.0.selected_detail_mut().expect("a bar is selected").more.profile = points.to_vec();
        self
    }

    /// "follows the surface" under More.
    fn drape(&mut self) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.drape = true;
        self
    }

    /// A bar that climbs `rise` mm a turn, for `turns` turns.
    fn climb(&mut self, rise: f32, turns: f32) -> &mut Self {
        let more = &mut self.0.selected_detail_mut().expect("a bar is selected").more;
        (more.climb, more.turns) = (rise, turns);
        self
    }

    /// A bar that is higher (or flatter) than it is thick.
    fn tall(&mut self, high: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bar is selected").more.sweep_tall = high;
        self
    }

    /// "A bar along the line" under More.
    fn bar(&mut self, thick: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.sweep = thick;
        self
    }

    /// "Starts above the face" under More: a pocket in the top of a bump.
    fn above(&mut self, lift: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a pocket is selected").more.lift = lift;
        self
    }

    /// "Round the part's edges here" under More: the selected shape only
    /// marks where the edges of the part are rounded.
    fn fillet(&mut self, radius: f32) -> &mut Self {
        self.depth(0.0, false);
        self.0.selected_detail_mut().expect("a shape is selected").more.fillet = radius;
        self
    }

    /// "Placed higher" under More, for a shape in the front or side drawing.
    fn up(&mut self, mm: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.up = mm;
        self
    }

    /// "Leaning" under More: degrees to the right and upwards.
    /// Stand the last shape square on the surface under its middle.
    fn stand(&mut self) -> &mut Self {
        let last = self.0.bp.details.len() - 1;
        if let Some((tilt, sink, lift)) = gc_blueprint::stand_on(&self.0.bp, last) {
            let more = &mut self.0.bp.details[last].more;
            (more.tilt, more.sink, more.lift) = (tilt, sink, lift);
        }
        self
    }

    /// Tilt the last shape's drawing plane, in degrees.
    fn tilt(&mut self, right: f32, up: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.tilt = [right, up];
        self
    }

    fn lean(&mut self, right: f32, up: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a bump or pocket is selected").more.lean = [right, up];
        self
    }

    /// "Turn it" under More.
    fn turn(&mut self, degrees: f32) -> &mut Self {
        let view = self.0.shown;
        let size = self.0.bp.view_size(view);
        let d = self.0.selected_detail_mut().expect("a bump or pocket is selected");
        let top = gc_blueprint::tidy::placed(&d.more.top, &d.outline, size);
        d.outline = gc_blueprint::tidy::turned(&d.outline, degrees, size);
        d.more.top = gc_blueprint::tidy::within(&gc_blueprint::tidy::turned(&top, degrees, size), &d.outline, size);
        self
    }

    /// The "from" number: the pocket begins this far in from the face.
    fn from(&mut self, start: f32) -> &mut Self {
        self.0.selected_detail_mut().expect("a pocket is selected").start = start;
        self
    }

    /// The "stands" tick: material is left standing in a deeper pocket.
    fn pin(&mut self) -> &mut Self {
        self.0.selected_detail_mut().expect("a pocket is selected").pin = true;
        self
    }

    /// The "round corners" number: every corner of the shape `radius` mm round.
    fn round(&mut self, radius: f32) -> &mut Self {
        assert!(self.0.round_selected(radius));
        self
    }

    /// The frame button: keep only an edge `wall` mm wide.
    fn frame(&mut self, wall: f32) -> &mut Self {
        assert!(self.0.frame_selected(wall));
        self
    }

    fn corners(&mut self) -> &mut Self {
        self.0.mirror_four();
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
pub const NAMES: [&str; 120] = [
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
    "magnet disc",
    "name plate",
    "cable comb",
    "drawer handle",
    "hinge plate",
    "shelf pin",
    "cup",
    "real dice",
    "toy car",
    "birdhouse front",
    "lid with a lip",
    "control panel",
    "camera plate",
    "electrical box",
    "robot badge",
    "castle tower",
    "wing nut",
    "pulley",
    "battery tray",
    "gearbox cover",
    "computer case",
    "hose flange",
    "instrument knob",
    "motor mount",
    "spoked wheel",
    "soap dish",
    "stepped enclosure",
    "candlestick",
    "keypad plate",
    "tool block",
    "hollow brick",
    "wheel hub",
    "phone dock",
    "bit organizer",
    "heat sink",
    "cage plate",
    "plant pot",
    "little house",
    "pipe clamp",
    "junction box",
    "spur gear",
    "piston",
    "camera body",
    "pillow block",
    "handwheel",
    "game controller",
    "bottle crate",
    "speaker front",
    "castle keep",
    "wall clock",
    "router case",
    "robot head",
    "card rack",
    "v block",
    "desk tower",
    "set screw pulley",
    "lantern",
    "tool tray",
    "chess rook",
    "drone arm",
    "engine block",
    "soft box",
    "bar of soap",
    "money box",
    "strong bracket",
    "countersunk plate",
    "pyramid award",
    "lamp foot",
    "stool",
    "pen holder",
    "paint palette",
    "hopper",
    "gamepad face",
    "hip roof house",
    "valve wheel",
    "chocolate mould",
    "horn bezel",
    "brush stand",
    "pip dice",
    "toy boat",
    "turbine wheel",
    "citrus juicer",
    "draining dish",
    "lighthouse",
    "watering rose",
    "bearing housing",
    "crown",
    "goblet",
    "drawer front",
    "pi case base",
    "pi case top",
    "vase",
    "pen rest",
    "roof vent",
    "cookie cutter",
    "bolt",
    "spring",
    "marble run",
    "domed badge",
    "wave rail",
];

/// Something a case is made around: a circuit board, or any flat thing
/// with plugs at its edges.
pub struct Board {
    /// How long and how wide it is, in mm, and how thick the board itself.
    pub size: [f32; 2],
    pub thick: f32,
    /// How far its highest part stands above the board, and how far its
    /// lowest hangs under it.
    pub tall: f32,
    pub under: f32,
    /// The middles of its mounting holes, from its front left corner.
    pub holes: Vec<[f32; 2]>,
    pub ports: Vec<Port>,
    /// Openings wanted in the lid: lowest corner and highest, in mm.
    pub lid_openings: Vec<[[f32; 2]; 2]>,
    /// How round its corners are.
    pub corner: f32,
    /// How far its plugs stick out past it: left, front, right, back.
    pub beyond: [f32; 4],
}

impl Board {
    /// The space kept free round the board plus the wall: how far the
    /// outside of its case is from the board.
    pub const AROUND: f32 = 2.7;

    /// A plain thing of that size, with nothing known about it.
    pub fn plain(size: [f32; 2], tall: f32) -> Board {
        Board {
            size,
            thick: 0.0,
            tall,
            under: 0.0,
            holes: Vec::new(),
            ports: Vec::new(),
            lid_openings: Vec::new(),
            corner: 1.0,
            beyond: [0.0; 4],
        }
    }
}

/// A box with round corners, as corner points in mm.
fn round_box(lo: [f32; 2], hi: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    let r = r.min((hi[0] - lo[0]) / 2.0).min((hi[1] - lo[1]) / 2.0).max(0.01);
    let middles = [[hi[0] - r, hi[1] - r], [lo[0] + r, hi[1] - r], [lo[0] + r, lo[1] + r], [hi[0] - r, lo[1] + r]];
    let mut points = Vec::new();
    for (k, c) in middles.iter().enumerate() {
        for i in 0..=8 {
            let a = (k as f32 + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
            points.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    }
    points
}

/// A plug or slot at an edge of the board that the wall must leave open.
pub struct Port {
    /// The edge: 0 front, 1 right, 2 back, 3 left.
    pub edge: u8,
    /// Its middle along that edge, and how wide the opening is (with
    /// room for the plug).
    pub at: f32,
    pub wide: f32,
    /// From where to where the opening runs, measured up from the top of
    /// the board. `None`: open up to the rim, for a plug that sticks out
    /// past the board, so the board can be lowered in.
    pub low: f32,
    pub high: Option<f32>,
}

/// The Raspberry Pi 3 Model B+, from its maker's mechanical drawing
/// (board, holes and the middles of the plugs; the width of each opening
/// leaves room for a plug).
pub fn pi_3b_plus() -> Board {
    let port = |edge, at, wide, low, high| Port { edge, at, wide, low, high };
    Board {
        size: [85.0, 56.0],
        thick: 1.6,
        tall: 16.0,
        under: 2.5,
        holes: vec![[3.5, 3.5], [61.5, 3.5], [3.5, 52.5], [61.5, 52.5]],
        ports: vec![
            port(0, 10.6, 12.0, -1.5, None),  // power (micro-USB)
            port(0, 32.0, 21.0, -2.0, None),  // HDMI
            port(0, 53.5, 9.0, -1.0, None),   // sound
            port(1, 10.25, 16.5, -0.5, None), // network
            port(1, 38.0, 33.0, -0.5, None),  // the four USB plugs
            port(3, 28.0, 15.0, -4.5, Some(0.5)), // memory card, under the board
        ],
        // The row of pins along the back.
        lid_openings: vec![[[6.5, 49.5], [58.5, 55.5]]],
        corner: 3.0,
        beyond: [0.0, 2.5, 2.0, 0.0],
    }
}

/// A case round a board: the bottom with posts the board sits on and
/// openings for its plugs, or the lid that closes it.
pub fn case(name: &str, board: &Board, lid: bool) -> Session {
    // Room round the board, wall, floor, and how high the posts are.
    let (room, wall, floor) = (0.7f32, 2.0f32, 2.0f32);
    let post = if board.holes.is_empty() { 0.0 } else { board.under.max(2.0) + 1.0 };
    let off = wall + room;
    debug_assert!((off - Board::AROUND).abs() < 1e-4);
    let (outer, inner) = (board.corner + off, board.corner + room);
    let (w, d) = (board.size[0] + 2.0 * off, board.size[1] + 2.0 * off);
    // The top of the board, and the rim of the bottom half.
    let top = floor + post + board.thick;
    // (Above the highest part: a little air, and the lip of the lid.)
    let high = top + board.tall + 4.0;
    if lid {
        // (As it is printed: flat on its outside, the lip upward.)
        let mut m = Maker::new(name, w, d, wall);
        m.outline(&round_box([0.0, 0.0], [w, d], outer));
        m.draw(Basic::Box, [wall + 0.25, wall + 0.25], [w - wall - 0.25, d - wall - 0.25])
            .round(inner - 0.25)
            .depth(3.0, false)
            .frame(1.6);
        if board.ports.is_empty() {
            return m.done();
        }
        // Slots to let the heat out, and the openings asked for. (Seen
        // from its inside, the lid is the board mirrored front to back.)
        for k in 0..6 {
            let x = w * 0.22 + k as f32 * 6.0;
            m.draw(Basic::Slot, [x, d * 0.34], [x + 2.6, d * 0.72]);
        }
        for [lo, hi] in &board.lid_openings {
            m.draw(Basic::Rounded, [off + lo[0], d - off - hi[1]], [off + hi[0], d - off - lo[1]]);
        }
        return m.done();
    }
    let mut m = Maker::new(name, w, d, high);
    m.outline(&round_box([0.0, 0.0], [w, d], outer));
    m.draw(Basic::Box, [wall, wall], [w - wall, d - wall]).round(inner).depth(-(high - floor), false);
    // Posts under the mounting holes, each with a pin that goes through.
    for hole in &board.holes {
        let c = [off + hole[0], off + hole[1]];
        m.circle(c, 6.0).depth(-(high - floor - post), false).pin();
        m.circle(c, 2.3).depth(-(high - floor - post - board.thick - 1.2), false).pin();
    }
    // The openings, each cut through its own wall only.
    for p in &board.ports {
        let (lo, hi) = (top + p.low, p.high.map_or(high + 1.0, |h| top + h));
        let along = off + p.at;
        m.view(if p.edge % 2 == 0 { View::Front } else { View::Side });
        m.draw(Basic::Box, [along - p.wide / 2.0, lo], [along + p.wide / 2.0, hi]).depth(-(wall + 1.0), false);
        if p.edge >= 2 {
            m.face(1);
        }
    }
    m.view(View::Top);
    m.done()
}

/// The example with that name.
pub fn make(name: &str) -> Option<Session> {
    let s = match name {
        "pi case" => return Some(case(name, &pi_3b_plus(), false)),
        "pi case lid" => return Some(case(name, &pi_3b_plus(), true)),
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
        "magnet disc" => Maker::new(name, 30.0, 30.0, 6.0)
            .outside(Basic::Circle)
            // The magnet goes in from underneath.
            .circle([15.0, 15.0], 20.2)
            .depth(-3.2, false)
            .face(1)
            .done(),
        "name plate" => Maker::new(name, 100.0, 30.0, 3.0)
            .outside(Basic::Rounded)
            .circle([8.0, 15.0], 4.0)
            .mirror(true)
            .draw(Basic::Rounded, [20.0, 7.0], [80.0, 23.0])
            .depth(1.0, false)
            .done(),
        "cable comb" => Maker::new(name, 80.0, 22.0, 8.0)
            // Slots that are open at the edge.
            .draw(Basic::Box, [7.0, 8.0], [13.0, 22.0])
            .grid(7, 1, [10.0, 0.0])
            .done(),
        "drawer handle" => Maker::new(name, 96.0, 12.0, 28.0)
            .outside(Basic::Rounded)
            // The screws come in from underneath.
            .circle([7.0, 6.0], 3.4)
            .depth(-10.0, false)
            .face(1)
            .mirror(true)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [14.0, 0.0],
                [14.0, 14.0],
                [18.0, 18.0],
                [78.0, 18.0],
                [82.0, 14.0],
                [82.0, 0.0],
                [96.0, 0.0],
                [96.0, 22.0],
                [90.0, 28.0],
                [6.0, 28.0],
                [0.0, 22.0],
            ])
            .done(),
        "hinge plate" => Maker::new(name, 60.0, 40.0, 6.0)
            .outside(Basic::Rounded)
            .circle([12.0, 9.0], 4.5)
            .grid(3, 2, [18.0, 14.0])
            // Seen from the side: a flat plate with a round knuckle on
            // its edge, and the hole for the pin through it.
            .view(View::Side)
            .outline(&[
                [0.0, 0.0],
                [35.0, 0.0],
                [37.6, 0.5],
                [39.5, 1.9],
                [40.0, 3.0],
                [39.5, 4.1],
                [37.6, 5.5],
                [35.0, 6.0],
                [32.4, 5.5],
                [30.6, 4.1],
                [30.0, 3.0],
                [0.0, 3.0],
            ])
            .circle([35.0, 3.0], 2.6)
            .done(),
        "shelf pin" => {
            let mut m = Maker::new(name, 12.0, 12.0, 20.0);
            m.view(View::Front).outline(&[
                [3.5, 0.0],
                [8.5, 0.0],
                [8.5, 8.0],
                [12.0, 8.0],
                [12.0, 10.0],
                [9.0, 10.0],
                [9.0, 20.0],
                [3.0, 20.0],
                [3.0, 10.0],
                [0.0, 10.0],
                [0.0, 8.0],
                [3.5, 8.0],
            ]);
            m.0.bp.build = Build::Turned;
            m.done()
        }
        "cup" => {
            let mut m = Maker::new(name, 70.0, 70.0, 80.0);
            m.view(View::Front).outline(&[
                [8.0, 0.0],
                [62.0, 0.0],
                [70.0, 80.0],
                [66.5, 80.0],
                [59.0, 4.0],
                [11.0, 4.0],
                [3.5, 80.0],
                [0.0, 80.0],
            ]);
            m.0.bp.build = Build::Turned;
            m.done()
        }
        "real dice" => Maker::new(name, 20.0, 20.0, 20.0)
            .outside(Basic::Rounded)
            // One on top, six underneath.
            .circle([10.0, 10.0], 3.6)
            .depth(-1.2, false)
            .circle([5.0, 4.5], 3.2)
            .depth(-1.2, false)
            .face(1)
            .grid(2, 3, [10.0, 5.5])
            // Two on the front, five on the back.
            .view(View::Front)
            .circle([5.5, 14.5], 3.4)
            .depth(-1.2, false)
            .circle([14.5, 5.5], 3.4)
            .depth(-1.2, false)
            .circle([5.0, 5.0], 3.2)
            .depth(-1.2, false)
            .face(1)
            .corners()
            .circle([10.0, 10.0], 3.2)
            .depth(-1.2, false)
            .face(1)
            // Three on the right, four on the left.
            .view(View::Side)
            .circle([5.0, 15.0], 3.2)
            .depth(-1.2, false)
            .grid(3, 1, [5.0, -5.0])
            .circle([5.5, 5.5], 3.2)
            .depth(-1.2, false)
            .face(1)
            .corners()
            .done(),
        "toy car" => Maker::new(name, 90.0, 36.0, 30.0)
            .outside(Basic::Rounded)
            .view(View::Front)
            .outline(&[
                [2.0, 5.0],
                [88.0, 5.0],
                [90.0, 9.0],
                [88.0, 16.0],
                [70.0, 18.0],
                [60.0, 29.0],
                [30.0, 30.0],
                [20.0, 18.0],
                [4.0, 16.0],
                [0.0, 9.0],
            ])
            // Wheels and windows on both sides.
            .circle([20.0, 7.0], 14.0)
            .depth(3.0, true)
            .circle([70.0, 7.0], 14.0)
            .depth(3.0, true)
            .draw(Basic::Rounded, [31.0, 19.5], [44.0, 27.5])
            .depth(-1.5, true)
            .draw(Basic::Rounded, [47.0, 19.5], [60.0, 27.0])
            .depth(-1.5, true)
            .done(),
        "birdhouse front" => Maker::new(name, 90.0, 8.0, 120.0)
            .view(View::Front)
            .outline(&[[0.0, 0.0], [90.0, 0.0], [90.0, 80.0], [45.0, 120.0], [0.0, 80.0]])
            .circle([45.0, 66.0], 30.0)
            // The perch is a long pin.
            .circle([45.0, 36.0], 8.0)
            .depth(34.0, false)
            .done(),
        "lid with a lip" => Maker::new(name, 80.0, 60.0, 3.0)
            .outside(Basic::Rounded)
            // A rim underneath that drops into the box.
            .draw(Basic::Rounded, [3.0, 3.0], [77.0, 57.0])
            .depth(4.0, false)
            .face(1)
            .draw(Basic::Rounded, [5.0, 5.0], [75.0, 55.0])
            .depth(-0.2, false)
            .face(1)
            .draw(Basic::Slot, [30.0, 27.0], [50.0, 33.0])
            .depth(2.5, false)
            .done(),
        "control panel" => Maker::new(name, 120.0, 70.0, 3.0)
            .outside(Basic::Rounded)
            .draw(Basic::Box, [12.0, 36.0], [62.0, 60.0])
            .circle([92.0, 48.0], 16.0)
            .circle([78.0, 18.0], 7.0)
            .grid(3, 1, [14.0, 0.0])
            .draw(Basic::Slot, [14.0, 14.0], [26.0, 22.0])
            .grid(3, 1, [18.0, 0.0])
            .circle([6.0, 6.0], 3.5)
            .corners()
            .done(),
        "camera plate" => Maker::new(name, 70.0, 50.0, 6.0)
            .outside(Basic::Rounded)
            .draw(Basic::Slot, [14.0, 10.0], [56.0, 16.5])
            // A screw hole with room for the head.
            .circle([35.0, 34.0], 6.5)
            .circle([35.0, 34.0], 13.0)
            .depth(-2.5, false)
            .circle([10.0, 40.0], 4.0)
            .mirror(true)
            .done(),
        "electrical box" => Maker::new(name, 80.0, 60.0, 40.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [3.0, 3.0], [77.0, 57.0])
            .depth(-37.0, false)
            // Cable holes through the side walls and the front.
            .view(View::Side)
            .circle([30.0, 22.0], 16.0)
            .view(View::Front)
            .circle([40.0, 22.0], 12.0)
            .done(),
        "robot badge" => Maker::new(name, 50.0, 60.0, 5.0)
            .outside(Basic::Rounded)
            .circle([16.0, 40.0], 10.0)
            .depth(2.0, false)
            .mirror(true)
            .circle([16.0, 40.0], 4.0)
            .mirror(true)
            .draw(Basic::Slot, [14.0, 14.0], [36.0, 20.0])
            .depth(-2.0, false)
            .circle([25.0, 55.0], 4.0)
            .depth(12.0, false)
            // Ears on both sides.
            .view(View::Side)
            .draw(Basic::Rounded, [22.0, 0.5], [44.0, 4.5])
            .depth(4.0, true)
            .done(),
        "castle tower" => Maker::new(name, 50.0, 50.0, 70.0)
            .outside(Basic::Circle)
            .circle([25.0, 25.0], 36.0)
            .depth(-12.0, false)
            .draw(Basic::Box, [21.0, 41.0], [29.0, 50.0])
            .depth(-7.0, false)
            .ring(8, [25.0, 25.0])
            .view(View::Front)
            .draw(Basic::Box, [20.0, 0.0], [30.0, 14.0])
            .depth(-4.0, false)
            .circle([25.0, 14.0], 10.0)
            .depth(-4.0, false)
            .view(View::Side)
            .draw(Basic::Slot, [22.5, 36.0], [27.5, 50.0])
            .depth(-4.0, true)
            .done(),
        "wing nut" => Maker::new(name, 64.0, 22.0, 12.0)
            .outside(Basic::Oval)
            .circle([32.0, 11.0], 6.5)
            // The nut is pressed in from underneath.
            .draw(Basic::Hexagon, [26.3, 5.3], [37.7, 16.7])
            .depth(-5.5, false)
            .face(1)
            .circle([32.0, 11.0], 18.0)
            .depth(4.0, false)
            .done(),
        "pulley" => {
            let mut m = Maker::new(name, 60.0, 60.0, 20.0);
            m.view(View::Front).outline(&[
                [0.0, 0.0],
                [60.0, 0.0],
                [60.0, 5.0],
                [53.0, 10.0],
                [60.0, 15.0],
                [60.0, 20.0],
                [0.0, 20.0],
                [0.0, 15.0],
                [7.0, 10.0],
                [0.0, 5.0],
            ]);
            m.0.bp.build = Build::Turned;
            m.done()
        }
        "battery tray" => Maker::new(name, 64.0, 58.0, 18.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [3.0, 3.0], [17.5, 55.0])
            .depth(-15.0, false)
            .grid(4, 1, [14.5, 0.0])
            // A finger notch across all four.
            .view(View::Front)
            .draw(Basic::Circle, [22.0, 8.0], [42.0, 28.0])
            .done(),
        "gearbox cover" => Maker::new(name, 100.0, 80.0, 6.0)
            .outside(Basic::Rounded)
            .circle([12.0, 12.0], 16.0)
            .depth(10.0, false)
            .corners()
            .circle([12.0, 12.0], 5.0)
            .corners()
            .circle([50.0, 40.0], 44.0)
            .depth(14.0, false)
            .circle([50.0, 40.0], 22.0)
            .draw(Basic::Box, [24.0, 38.0], [76.0, 42.0])
            .depth(8.0, false)
            .draw(Basic::Box, [48.0, 14.0], [52.0, 66.0])
            .depth(8.0, false)
            // A rim underneath, and an oil window in the side.
            .draw(Basic::Rounded, [3.0, 3.0], [97.0, 77.0])
            .depth(3.0, false)
            .face(1)
            .draw(Basic::Rounded, [6.0, 6.0], [94.0, 74.0])
            .depth(-0.2, false)
            .face(1)
            .done(),
        "computer case" => Maker::new(name, 96.0, 66.0, 28.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [2.5, 2.5], [93.5, 63.5])
            .depth(-25.5, false)
            // Four posts standing in the tray, each with a screw hole.
            .circle([8.0, 8.0], 7.0)
            .depth(-20.5, false)
            .pin()
            .corners()
            .circle([8.0, 8.0], 2.8)
            .depth(-25.0, false)
            .corners()
            // Openings for the plugs, in the front wall only.
            .view(View::Front)
            .draw(Basic::Rounded, [12.0, 9.0], [28.0, 17.0])
            .depth(-3.0, false)
            .draw(Basic::Box, [36.0, 9.0], [52.0, 23.0])
            .depth(-3.0, false)
            .circle([70.0, 14.0], 8.0)
            .depth(-3.0, false)
            // Air slots in both side walls.
            .view(View::Side)
            .draw(Basic::Slot, [14.0, 10.0], [17.0, 22.0])
            .depth(-3.0, true)
            .grid(7, 1, [6.0, 0.0])
            .done(),
        "hose flange" => Maker::new(name, 80.0, 80.0, 40.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [80.0, 0.0],
                [80.0, 8.0],
                [58.0, 8.0],
                [53.0, 13.0],
                [53.0, 34.0],
                [55.0, 36.0],
                [53.0, 40.0],
                [27.0, 40.0],
                [25.0, 36.0],
                [27.0, 34.0],
                [27.0, 13.0],
                [22.0, 8.0],
                [0.0, 8.0],
            ])
            .turned()
            .view(View::Top)
            .circle([40.0, 40.0], 18.0)
            .circle([40.0, 72.0], 6.5)
            .ring(6, [40.0, 40.0])
            .done(),
        "instrument knob" => Maker::new(name, 40.0, 40.0, 22.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 4.0],
                [35.0, 6.0],
                [33.0, 20.0],
                [30.0, 22.0],
                [10.0, 22.0],
                [7.0, 20.0],
                [5.0, 6.0],
                [0.0, 4.0],
            ])
            .turned()
            .view(View::Top)
            // A pointer line on top, tick marks on the skirt.
            .draw(Basic::Slot, [18.8, 22.0], [21.2, 33.0])
            .depth(-1.2, false)
            .circle([20.0, 37.5], 2.0)
            .depth(-19.5, false)
            .ring(12, [20.0, 20.0])
            // The shaft goes in from underneath, with a flat to grip it.
            .circle([20.0, 20.0], 6.2)
            .depth(-14.0, false)
            .face(1)
            .draw(Basic::Box, [16.0, 22.0], [24.0, 24.0])
            .depth(0.0, false)
            .face(1)
            .pin()
            .done(),
        "motor mount" => Maker::new(name, 60.0, 50.0, 56.0)
            // From the side it is an L: a base and an upright plate.
            .view(View::Side)
            .outline(&[[0.0, 0.0], [50.0, 0.0], [50.0, 5.0], [9.0, 5.0], [5.0, 9.0], [5.0, 56.0], [0.0, 56.0]])
            .view(View::Front)
            .outline(&[[0.0, 0.0], [60.0, 0.0], [60.0, 44.0], [48.0, 56.0], [12.0, 56.0], [0.0, 44.0]])
            .circle([30.0, 32.0], 22.0)
            .circle([45.5, 32.0], 3.3)
            .ring(4, [30.0, 32.0])
            .view(View::Top)
            .draw(Basic::Slot, [9.0, 18.0], [15.0, 42.0])
            .mirror(true)
            .done(),
        "spoked wheel" => Maker::new(name, 90.0, 90.0, 16.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [90.0, 0.0],
                [90.0, 16.0],
                [78.0, 16.0],
                [76.0, 11.0],
                [58.0, 11.0],
                [56.0, 16.0],
                [34.0, 16.0],
                [32.0, 11.0],
                [14.0, 11.0],
                [12.0, 16.0],
                [0.0, 16.0],
            ])
            .turned()
            .view(View::Top)
            // The bore with a keyway, and five windows between the spokes.
            .circle([45.0, 45.0], 12.0)
            .draw(Basic::Box, [43.0, 49.0], [47.0, 53.5])
            .draw(Basic::Oval, [38.0, 60.0], [52.0, 76.0])
            .ring(5, [45.0, 45.0])
            .done(),
        "soap dish" => Maker::new(name, 120.0, 80.0, 18.0)
            .outside(Basic::Oval)
            .draw(Basic::Oval, [4.0, 4.0], [116.0, 76.0])
            .depth(-13.0, false)
            // Ribs to keep the soap dry, drain slots between them.
            .draw(Basic::Slot, [28.0, 24.0], [33.0, 56.0])
            .depth(-10.0, false)
            .pin()
            .grid(6, 1, [12.0, 0.0])
            .draw(Basic::Slot, [35.0, 28.0], [38.0, 52.0])
            .grid(5, 1, [12.0, 0.0])
            // Four feet underneath.
            .circle([34.0, 22.0], 9.0)
            .depth(2.5, false)
            .face(1)
            .corners()
            .done(),
        "stepped enclosure" => Maker::new(name, 110.0, 70.0, 34.0)
            .outside(Basic::Rounded)
            // A ledge for the lid, then the room below it.
            .draw(Basic::Rounded, [2.0, 2.0], [108.0, 68.0])
            .depth(-3.0, false)
            .draw(Basic::Rounded, [4.5, 4.5], [105.5, 65.5])
            .depth(-31.0, false)
            // Screw bosses up to the ledge, with holes.
            .circle([9.0, 9.0], 9.0)
            .depth(-3.0, false)
            .pin()
            .corners()
            .circle([9.0, 9.0], 3.0)
            .depth(-16.0, false)
            .corners()
            // A rail on the floor for a circuit board.
            .draw(Basic::Box, [30.0, 12.0], [33.0, 58.0])
            .depth(-26.0, false)
            .pin()
            .mirror(true)
            .view(View::Front)
            .circle([55.0, 16.0], 12.0)
            .depth(-5.0, false)
            .view(View::Side)
            .draw(Basic::Slot, [20.0, 12.0], [50.0, 18.0])
            .depth(-5.0, false)
            .face(1)
            .done(),
        "candlestick" => Maker::new(name, 70.0, 70.0, 90.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [70.0, 0.0],
                [70.0, 5.0],
                [52.0, 10.0],
                [42.0, 22.0],
                [40.0, 50.0],
                [46.0, 56.0],
                [42.0, 62.0],
                [50.0, 72.0],
                [54.0, 90.0],
                [16.0, 90.0],
                [20.0, 72.0],
                [28.0, 62.0],
                [24.0, 56.0],
                [30.0, 50.0],
                [28.0, 22.0],
                [18.0, 10.0],
                [0.0, 5.0],
            ])
            .turned()
            .view(View::Top)
            // The cup for the candle, and a recess for felt underneath.
            .circle([35.0, 35.0], 23.0)
            .depth(-16.0, false)
            .circle([35.0, 35.0], 56.0)
            .depth(-1.2, false)
            .face(1)
            .done(),
        "keypad plate" => Maker::new(name, 80.0, 110.0, 5.0)
            .outside(Basic::Rounded)
            // A raised frame: a bump with the middle taken back down.
            .draw(Basic::Rounded, [6.0, 8.0], [74.0, 82.0])
            .depth(2.0, false)
            .draw(Basic::Rounded, [9.0, 11.0], [71.0, 79.0])
            .depth(0.0, false)
            .draw(Basic::Rounded, [13.0, 15.0], [27.0, 27.0])
            .grid(3, 4, [20.0, 16.0])
            .draw(Basic::Box, [14.0, 88.0], [66.0, 104.0])
            .circle([5.0, 5.0], 3.2)
            .corners()
            .done(),
        "tool block" => Maker::new(name, 120.0, 44.0, 36.0)
            .outside(Basic::Rounded)
            // Holes for tools, deeper for the bigger ones.
            .circle([12.0, 30.0], 6.5)
            .depth(-22.0, false)
            .grid(8, 1, [13.5, 0.0])
            .circle([14.0, 13.0], 10.0)
            .depth(-28.0, false)
            .grid(5, 1, [23.0, 0.0])
            // A sloping front with a recess for a label, and a hanging hole.
            .view(View::Side)
            .outline(&[[0.0, 0.0], [44.0, 0.0], [44.0, 36.0], [16.0, 36.0], [0.0, 22.0]])
            .view(View::Front)
            .draw(Basic::Rounded, [25.0, 5.0], [95.0, 16.0])
            .depth(-1.0, false)
            .done(),
        "hollow brick" => Maker::new(name, 32.0, 16.0, 9.6)
            .circle([4.0, 4.0], 4.8)
            .depth(1.7, false)
            .grid(4, 2, [8.0, 8.0])
            // Hollow underneath, with three tubes that grip the studs below.
            .draw(Basic::Box, [1.2, 1.2], [30.8, 14.8])
            .depth(-8.4, false)
            .face(1)
            .circle([8.0, 8.0], 6.4)
            .depth(0.0, false)
            .face(1)
            .pin()
            .grid(3, 1, [8.0, 0.0])
            .circle([8.0, 8.0], 4.8)
            .depth(-8.4, false)
            .face(1)
            .grid(3, 1, [8.0, 0.0])
            .done(),
        "wheel hub" => Maker::new(name, 100.0, 100.0, 30.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [100.0, 0.0],
                [100.0, 10.0],
                [72.0, 10.0],
                [66.0, 30.0],
                [34.0, 30.0],
                [28.0, 10.0],
                [0.0, 10.0],
            ])
            .turned()
            .view(View::Top)
            .circle([50.0, 50.0], 20.0)
            .circle([50.0, 88.0], 9.0)
            .ring(5, [50.0, 50.0])
            // Room for the nut heads around each hole, and a seat underneath.
            .circle([50.0, 88.0], 16.0)
            .depth(-24.0, false)
            .ring(5, [50.0, 50.0])
            .circle([50.0, 50.0], 60.0)
            .depth(-3.0, false)
            .face(1)
            .done(),
        "phone dock" => Maker::new(name, 80.0, 90.0, 60.0)
            .outside(Basic::Rounded)
            // The groove the phone stands in, and the cable channel below it.
            .draw(Basic::Slot, [10.0, 34.0], [70.0, 48.0])
            .depth(-40.0, false)
            .draw(Basic::Slot, [34.0, 36.0], [46.0, 90.0])
            .depth(-8.0, false)
            .face(1)
            .circle([40.0, 41.0], 10.0)
            .view(View::Side)
            .outline(&[[0.0, 0.0], [90.0, 0.0], [90.0, 12.0], [58.0, 60.0], [30.0, 60.0], [0.0, 18.0]])
            .done(),
        "bit organizer" => Maker::new(name, 150.0, 100.0, 30.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [4.0, 52.0], [74.0, 96.0])
            .depth(-26.0, false)
            .mirror(true)
            .draw(Basic::Rounded, [4.0, 4.0], [48.0, 48.0])
            .depth(-18.0, false)
            .grid(3, 1, [49.0, 0.0])
            // Hex pockets for bits in the middle tray.
            .draw(Basic::Hexagon, [57.0, 8.0], [64.5, 15.5])
            .depth(-27.0, false)
            .grid(4, 4, [9.5, 9.5])
            .view(View::Front)
            .draw(Basic::Slot, [55.0, 22.0], [95.0, 30.0])
            .depth(-4.0, false)
            .done(),
        "heat sink" => Maker::new(name, 80.0, 60.0, 30.0)
            .draw(Basic::Box, [5.0, 0.0], [9.0, 60.0])
            .depth(-25.0, false)
            .grid(11, 1, [6.6, 0.0])
            // Cross cuts turn the fins into pins at both ends.
            .draw(Basic::Box, [0.0, 8.0], [80.0, 11.0])
            .depth(-25.0, false)
            .mirror(false)
            .circle([40.0, 30.0], 4.2)
            .circle([40.0, 30.0], 9.0)
            .depth(-27.0, false)
            .done(),
        "cage plate" => Maker::new(name, 140.0, 90.0, 6.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [35.0, 22.0], [105.0, 68.0])
            .circle([10.0, 10.0], 5.0)
            .grid(13, 1, [10.0, 0.0])
            .circle([10.0, 80.0], 5.0)
            .grid(13, 1, [10.0, 0.0])
            .draw(Basic::Slot, [8.0, 24.0], [14.0, 66.0])
            .mirror(true)
            .draw(Basic::Slot, [20.0, 24.0], [26.0, 66.0])
            .mirror(true)
            // A raised rail along the top with a groove in it.
            .draw(Basic::Box, [30.0, 72.0], [110.0, 76.0])
            .depth(4.0, false)
            .draw(Basic::Box, [32.0, 73.2], [108.0, 74.8])
            .depth(1.5, false)
            .done(),
        "plant pot" => Maker::new(name, 110.0, 110.0, 95.0)
            .view(View::Front)
            .outline(&[
                [18.0, 0.0],
                [92.0, 0.0],
                [104.0, 80.0],
                [110.0, 84.0],
                [110.0, 95.0],
                [0.0, 95.0],
                [0.0, 84.0],
                [6.0, 80.0],
            ])
            .turned()
            .view(View::Top)
            .circle([55.0, 55.0], 98.0)
            .depth(-12.0, false)
            .circle([55.0, 55.0], 86.0)
            .depth(-50.0, false)
            .circle([55.0, 55.0], 72.0)
            .depth(-91.0, false)
            // Drain holes, and feet underneath.
            .circle([55.0, 55.0], 8.0)
            .circle([55.0, 78.0], 6.0)
            .ring(6, [55.0, 55.0])
            .circle([55.0, 22.0], 10.0)
            .depth(3.0, false)
            .face(1)
            .ring(3, [55.0, 55.0])
            .done(),
        "little house" => Maker::new(name, 70.0, 50.0, 70.0)
            .view(View::Front)
            .outline(&[[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [35.0, 70.0], [0.0, 40.0]])
            // A door and windows in the front, a round one in the back.
            .draw(Basic::Box, [28.0, 0.0], [42.0, 24.0])
            .depth(-3.0, false)
            .draw(Basic::Box, [8.0, 16.0], [20.0, 28.0])
            .depth(-2.0, false)
            .mirror(true)
            .circle([35.0, 48.0], 10.0)
            .depth(-2.0, false)
            .face(1)
            .view(View::Side)
            .draw(Basic::Box, [10.0, 16.0], [22.0, 28.0])
            .depth(-2.0, true)
            .grid(2, 1, [18.0, 0.0])
            // The chimney stands on the roof, hollow at the top.
            .view(View::Top)
            .draw(Basic::Box, [48.0, 28.0], [58.0, 40.0])
            .depth(2.0, false)
            .draw(Basic::Box, [50.0, 30.0], [56.0, 38.0])
            .depth(-6.0, false)
            .done(),
        "pipe clamp" => Maker::new(name, 90.0, 24.0, 44.0)
            .outside(Basic::Rounded)
            .circle([10.0, 12.0], 6.0)
            .mirror(true)
            .circle([10.0, 12.0], 12.0)
            .depth(-38.0, false)
            .mirror(true)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0],
                [90.0, 0.0],
                [90.0, 8.0],
                [72.0, 8.0],
                [68.0, 30.0],
                [58.0, 41.0],
                [45.0, 44.0],
                [32.0, 41.0],
                [22.0, 30.0],
                [18.0, 8.0],
                [0.0, 8.0],
            ])
            .circle([45.0, 18.0], 36.0)
            .draw(Basic::Box, [27.0, 0.0], [63.0, 18.0])
            .done(),
        "junction box" => Maker::new(name, 100.0, 100.0, 50.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [3.0, 3.0], [97.0, 97.0])
            .depth(-47.0, false)
            // Posts in the corners for the lid screws.
            .circle([10.0, 10.0], 11.0)
            .depth(-2.0, false)
            .pin()
            .corners()
            .circle([10.0, 10.0], 3.4)
            .depth(-20.0, false)
            .corners()
            // A raised ring on the floor to mount a terminal block.
            .circle([50.0, 50.0], 30.0)
            .depth(-43.0, false)
            .pin()
            .circle([50.0, 50.0], 22.0)
            .depth(-47.0, false)
            // Knock-outs: thin spots in all four walls.
            .view(View::Front)
            .circle([50.0, 24.0], 22.0)
            .depth(-2.2, true)
            .view(View::Side)
            .circle([50.0, 24.0], 22.0)
            .depth(-2.2, true)
            // Mounting ears underneath stay flat; holes through the floor.
            .view(View::Top)
            .circle([30.0, 50.0], 5.0)
            .mirror(true)
            .done(),
        "spur gear" => Maker::new(name, 80.0, 80.0, 10.0)
            .outside(Basic::Gear)
            .circle([40.0, 40.0], 26.0)
            .depth(6.0, true)
            .circle([40.0, 40.0], 10.0)
            .draw(Basic::Box, [38.5, 43.0], [41.5, 47.0])
            .circle([40.0, 60.0], 9.0)
            .ring(6, [40.0, 40.0])
            // A groove in the web, on both faces.
            .circle([40.0, 40.0], 60.0)
            .depth(-2.0, true)
            .frame(13.0)
            .done(),
        "piston" => Maker::new(name, 60.0, 60.0, 62.0)
            .view(View::Front)
            // Ring grooves in the profile.
            .outline(&[
                [0.0, 0.0], [60.0, 0.0], [60.0, 44.0], [57.0, 44.0], [57.0, 46.5], [60.0, 46.5],
                [60.0, 50.0], [57.0, 50.0], [57.0, 52.5], [60.0, 52.5], [60.0, 62.0], [0.0, 62.0],
                [0.0, 52.5], [3.0, 52.5], [3.0, 50.0], [0.0, 50.0], [0.0, 46.5], [3.0, 46.5],
                [3.0, 44.0], [0.0, 44.0],
            ])
            .turned()
            // Hollow from underneath, with the two bosses for the pin.
            .view(View::Top)
            .circle([30.0, 30.0], 50.0)
            .depth(-52.0, false)
            .face(1)
            .draw(Basic::Box, [5.0, 20.0], [17.0, 40.0])
            .depth(-8.0, false)
            .face(1)
            .mirror(true)
            // Valve reliefs in the crown.
            .circle([20.0, 30.0], 14.0)
            .depth(-1.5, false)
            .mirror(true)
            // The pin hole goes across; the skirt is cut away at the sides.
            .view(View::Side)
            .circle([30.0, 26.0], 14.0)
            .view(View::Front)
            .draw(Basic::Rounded, [14.0, 0.0], [46.0, 14.0])
            .depth(-6.0, true)
            .done(),
        "camera body" => Maker::new(name, 120.0, 40.0, 75.0)
            .outside(Basic::Rounded)
            // Shutter button and a dial on top.
            .circle([98.0, 22.0], 11.0)
            .depth(3.0, false)
            .circle([22.0, 20.0], 20.0)
            .depth(4.0, false)
            .circle([22.0, 20.0], 12.0)
            .depth(5.5, false)
            // The lens: stepped rings on the front, glass sunk into it.
            .view(View::Front)
            .circle([54.0, 36.0], 56.0)
            .depth(8.0, false)
            .circle([54.0, 36.0], 46.0)
            .depth(20.0, false)
            .circle([54.0, 36.0], 36.0)
            .depth(14.0, false)
            .draw(Basic::Rounded, [92.0, 4.0], [116.0, 70.0])
            .depth(9.0, false)
            .draw(Basic::Rounded, [8.0, 58.0], [26.0, 68.0])
            .depth(-1.5, false)
            // The screen is on the back.
            .draw(Basic::Rounded, [30.0, 12.0], [100.0, 62.0])
            .depth(-1.5, false)
            .face(1)
            // Strap lugs on both sides, tripod thread underneath.
            .view(View::Side)
            .draw(Basic::Slot, [14.0, 56.0], [26.0, 62.0])
            .depth(3.0, true)
            .view(View::Top)
            .circle([60.0, 20.0], 6.4)
            .depth(-8.0, false)
            .face(1)
            .done(),
        "pillow block" => Maker::new(name, 120.0, 40.0, 70.0)
            .outside(Basic::Rounded)
            // Slots for the bolts, exactly 90 mm apart.
            .draw(Basic::Slot, [8.0, 14.0], [22.0, 26.0])
            .draw(Basic::Slot, [60.0, 14.0], [74.0, 26.0])
            .apart(1, 90.0)
            // A grease nipple on top: it stands on the curve below it.
            .circle([60.0, 20.0], 9.0)
            .depth(4.0, false)
            .circle([60.0, 20.0], 3.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0], [120.0, 0.0], [120.0, 14.0], [92.0, 14.0], [88.0, 44.0], [78.0, 60.0],
                [60.0, 66.0], [42.0, 60.0], [32.0, 44.0], [28.0, 14.0], [0.0, 14.0],
            ])
            .circle([60.0, 36.0], 34.0)
            // A seat for the bearing, from both faces.
            .circle([60.0, 36.0], 42.0)
            .depth(-8.0, true)
            .done(),
        "handwheel" => Maker::new(name, 120.0, 120.0, 24.0)
            .view(View::Front)
            .outline(&[
                [0.0, 6.0], [4.0, 0.0], [14.0, 0.0], [18.0, 6.0], [44.0, 6.0], [46.0, 0.0],
                [74.0, 0.0], [76.0, 6.0], [102.0, 6.0], [106.0, 0.0], [116.0, 0.0], [120.0, 6.0],
                [120.0, 16.0], [116.0, 20.0], [104.0, 20.0], [100.0, 14.0], [76.0, 14.0],
                [72.0, 24.0], [48.0, 24.0], [44.0, 14.0], [20.0, 14.0], [16.0, 20.0], [4.0, 20.0],
                [0.0, 16.0],
            ])
            .turned()
            .view(View::Top)
            // A square hole for the spindle, windows between four spokes.
            .draw(Basic::Box, [53.0, 53.0], [67.0, 67.0])
            .draw(Basic::Oval, [46.0, 80.0], [74.0, 100.0])
            .ring(4, [60.0, 60.0])
            // Finger grips round the rim.
            .circle([60.0, 115.5], 9.0)
            .ring(16, [60.0, 60.0])
            .done(),
        "game controller" => Maker::new(name, 150.0, 90.0, 22.0)
            .outside(Basic::Oval)
            // A cross for the thumb, made of two bars that overlap.
            .draw(Basic::Rounded, [26.0, 44.0], [56.0, 54.0])
            .depth(2.0, false)
            .draw(Basic::Rounded, [36.0, 34.0], [46.0, 64.0])
            .depth(2.0, false)
            // Four buttons, a ring round them.
            .circle([109.0, 49.0], 40.0)
            .depth(-1.0, false)
            .frame(1.2)
            .circle([109.0, 61.0], 9.0)
            .depth(2.5, false)
            .ring(4, [109.0, 49.0])
            // Two sticks in dished sockets.
            .circle([58.0, 24.0], 20.0)
            .depth(-4.0, false)
            .circle([58.0, 24.0], 12.0)
            .depth(5.0, false)
            .circle([92.0, 24.0], 20.0)
            .depth(-4.0, false)
            .circle([92.0, 24.0], 12.0)
            .depth(5.0, false)
            .draw(Basic::Slot, [66.0, 58.0], [84.0, 64.0])
            .depth(-1.5, false)
            // Triggers at the back, grips underneath.
            .view(View::Front)
            .draw(Basic::Rounded, [22.0, 6.0], [48.0, 18.0])
            .depth(5.0, false)
            .face(1)
            .mirror(true)
            .view(View::Top)
            .draw(Basic::Oval, [16.0, 10.0], [50.0, 50.0])
            .depth(10.0, false)
            .face(1)
            .mirror(true)
            .done(),
        "bottle crate" => Maker::new(name, 150.0, 104.0, 70.0)
            .outside(Basic::Rounded)
            .circle([29.0, 29.0], 44.0)
            .depth(-66.0, false)
            .grid(3, 2, [46.0, 46.0])
            // A rim for stacking, and feet that fit inside it.
            .draw(Basic::Rounded, [0.0, 0.0], [150.0, 104.0])
            .depth(3.0, false)
            .frame(3.0)
            .draw(Basic::Rounded, [3.6, 3.6], [146.4, 100.4])
            .depth(2.5, false)
            .face(1)
            .frame(4.0)
            // Hand holes in the two ends, windows in the long sides.
            .view(View::Side)
            .draw(Basic::Slot, [32.0, 48.0], [72.0, 60.0])
            .depth(-4.0, true)
            .view(View::Front)
            .draw(Basic::Rounded, [14.0, 14.0], [44.0, 40.0])
            .depth(-3.0, true)
            .grid(3, 1, [46.0, 0.0])
            .done(),
        "speaker front" => Maker::new(name, 110.0, 180.0, 8.0)
            .outside(Basic::Rounded)
            // The woofer: a raised ring with a grille of holes inside it.
            .circle([55.0, 62.0], 92.0)
            .depth(3.0, false)
            .frame(5.0)
            .circle([31.0, 38.0], 7.0)
            .grid(5, 5, [12.0, 12.0])
            // The tweeter: a ring, a dish in it, a dome in the dish.
            .circle([55.0, 138.0], 56.0)
            .depth(2.0, false)
            .frame(5.0)
            .circle([55.0, 138.0], 46.0)
            .depth(-5.0, false)
            .circle([55.0, 138.0], 22.0)
            .depth(1.0, false)
            // Screws in the corners with room for their heads.
            .circle([8.0, 8.0], 4.0)
            .corners()
            .circle([8.0, 8.0], 9.0)
            .depth(-3.0, false)
            .corners()
            // A rim on the back that sits in the cabinet.
            .draw(Basic::Rounded, [4.0, 4.0], [106.0, 176.0])
            .depth(6.0, false)
            .face(1)
            .frame(3.0)
            .done(),
        "castle keep" => Maker::new(name, 90.0, 90.0, 70.0)
            // Hollow inside, with battlements cut into the wall top.
            .draw(Basic::Box, [12.0, 12.0], [78.0, 78.0])
            .round(5.0)
            .depth(-14.0, false)
            .draw(Basic::Box, [22.0, 0.0], [28.0, 90.0])
            .depth(-7.0, false)
            .grid(5, 1, [10.0, 0.0])
            .draw(Basic::Box, [0.0, 22.0], [90.0, 28.0])
            .depth(-7.0, false)
            .grid(1, 5, [0.0, 10.0])
            // Four round towers, taller than the walls and hollow on top.
            .circle([10.0, 10.0], 20.0)
            .depth(16.0, false)
            .corners()
            .circle([10.0, 10.0], 13.0)
            .depth(10.0, false)
            .corners()
            // The gate, with the bars of a portcullis standing in it.
            .view(View::Front)
            .draw(Basic::Box, [35.0, 0.0], [55.0, 26.0])
            .depth(-8.0, false)
            .circle([45.0, 26.0], 20.0)
            .depth(-8.0, false)
            .draw(Basic::Box, [37.5, 0.0], [39.5, 34.0])
            .depth(-4.0, false)
            .pin()
            .grid(5, 1, [3.75, 0.0])
            // Arrow slits all round.
            .draw(Basic::Slot, [24.0, 40.0], [27.0, 54.0])
            .depth(-4.0, true)
            .mirror(true)
            .view(View::Side)
            .draw(Basic::Slot, [30.0, 40.0], [33.0, 54.0])
            .depth(-4.0, true)
            .grid(3, 1, [13.5, 0.0])
            .done(),
        "wall clock" => Maker::new(name, 160.0, 160.0, 14.0)
            .outside(Basic::Circle)
            // A raised rim, twelve marks, a boss for the hands.
            .circle([80.0, 80.0], 160.0)
            .depth(4.0, false)
            .frame(8.0)
            .draw(Basic::Slot, [78.0, 132.0], [82.0, 146.0])
            .depth(2.0, false)
            .ring(12, [80.0, 80.0])
            .circle([80.0, 80.0], 18.0)
            .depth(3.0, false)
            .circle([80.0, 80.0], 8.0)
            // On the back: room for the movement and a battery, and a
            // keyhole to hang it by (a circle and a slot that overlap).
            .draw(Basic::Rounded, [52.0, 52.0], [108.0, 108.0])
            .depth(-11.0, false)
            .face(1)
            .draw(Basic::Rounded, [112.0, 54.0], [128.0, 106.0])
            .depth(-11.0, false)
            .face(1)
            .circle([80.0, 132.0], 11.0)
            .depth(-7.0, false)
            .face(1)
            .draw(Basic::Slot, [77.5, 132.0], [82.5, 146.0])
            .depth(-7.0, false)
            .face(1)
            .done(),
        "router case" => Maker::new(name, 180.0, 120.0, 34.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [2.5, 2.5], [177.5, 117.5])
            .depth(-31.5, false)
            .circle([12.0, 12.0], 9.0)
            .depth(-6.0, false)
            .pin()
            .corners()
            .circle([12.0, 12.0], 3.0)
            .depth(-18.0, false)
            .corners()
            // Board posts, the pair on each side 58 mm apart.
            .circle([50.0, 30.0], 7.0)
            .depth(-26.0, false)
            .pin()
            .circle([50.0, 60.0], 7.0)
            .depth(-26.0, false)
            .pin()
            .apart(2, 58.0)
            .circle([130.0, 30.0], 7.0)
            .depth(-26.0, false)
            .pin()
            .circle([130.0, 60.0], 7.0)
            .depth(-26.0, false)
            .pin()
            .apart(2, 58.0)
            // Feet underneath.
            .circle([16.0, 16.0], 12.0)
            .depth(2.0, false)
            .face(1)
            .corners()
            // Sockets in the back wall, an antenna stub sticking out of it.
            .view(View::Front)
            .draw(Basic::Box, [30.0, 10.0], [46.0, 24.0])
            .depth(-3.5, false)
            .face(1)
            .grid(5, 1, [20.0, 0.0])
            .circle([14.0, 17.0], 9.0)
            .depth(-3.5, false)
            .face(1)
            .circle([166.0, 20.0], 12.0)
            .depth(10.0, false)
            .face(1)
            .circle([166.0, 20.0], 6.5)
            .depth(-4.0, false)
            .face(1)
            // Lights in the front, air slots in both sides.
            .circle([30.0, 22.0], 3.0)
            .depth(-3.5, false)
            .grid(6, 1, [8.0, 0.0])
            .view(View::Side)
            .draw(Basic::Slot, [20.0, 10.0], [23.0, 26.0])
            .depth(-3.5, true)
            .grid(12, 1, [7.0, 0.0])
            .done(),
        "robot head" => Maker::new(name, 80.0, 70.0, 70.0)
            .outside(Basic::Rounded)
            // An antenna on top, a neck underneath with a hole in it.
            .circle([40.0, 35.0], 10.0)
            .depth(6.0, false)
            .circle([40.0, 35.0], 4.0)
            .depth(22.0, false)
            .circle([40.0, 35.0], 36.0)
            .depth(10.0, false)
            .face(1)
            .circle([40.0, 35.0], 22.0)
            .depth(-6.0, false)
            .face(1)
            // The face: framed eyes with pupils, a mouth grille.
            .view(View::Front)
            .circle([24.0, 46.0], 22.0)
            .depth(3.0, false)
            .frame(3.0)
            .circle([24.0, 46.0], 8.0)
            .depth(2.0, false)
            .circle([56.0, 46.0], 22.0)
            .depth(3.0, false)
            .frame(3.0)
            .circle([56.0, 46.0], 8.0)
            .depth(2.0, false)
            .draw(Basic::Rounded, [18.0, 10.0], [62.0, 26.0])
            .depth(-3.0, false)
            .draw(Basic::Box, [23.0, 10.0], [25.0, 26.0])
            .depth(0.0, false)
            .pin()
            .grid(7, 1, [5.6, 0.0])
            // Ears on both sides with a bolt head on each.
            .view(View::Side)
            .circle([35.0, 40.0], 24.0)
            .depth(5.0, true)
            .draw(Basic::Hexagon, [29.0, 34.0], [41.0, 46.0])
            .depth(8.0, true)
            .done(),
        "card rack" => Maker::new(name, 120.0, 60.0, 40.0)
            .outside(Basic::Rounded)
            // Slots, deeper towards the back.
            .draw(Basic::Box, [8.0, 6.0], [112.0, 9.0])
            .depth(-36.0, false)
            .draw(Basic::Box, [8.0, 20.0], [112.0, 23.0])
            .depth(-30.0, false)
            .draw(Basic::Box, [8.0, 32.0], [112.0, 35.0])
            .depth(-24.0, false)
            .draw(Basic::Box, [8.0, 46.0], [112.0, 49.0])
            .depth(-20.0, false)
            // A stepped top, so every row can be seen.
            .view(View::Side)
            .outline(&[
                [0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [40.0, 40.0], [40.0, 32.0], [28.0, 32.0],
                [28.0, 24.0], [16.0, 24.0], [16.0, 16.0], [0.0, 16.0],
            ])
            .view(View::Front)
            .draw(Basic::Rounded, [30.0, 3.0], [90.0, 13.0])
            .depth(-1.0, false)
            .draw(Basic::Slot, [40.0, 12.0], [80.0, 24.0])
            .depth(-6.0, false)
            .face(1)
            .done(),
        "v block" => Maker::new(name, 80.0, 50.0, 60.0)
            // Clamp slots open at both ends, a hole in the middle.
            .draw(Basic::Slot, [0.0, 20.0], [12.0, 30.0])
            .depth(-10.0, false)
            .face(1)
            .mirror(true)
            .circle([40.0, 25.0], 8.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0], [80.0, 0.0], [80.0, 60.0], [64.0, 60.0], [42.0, 38.0], [42.0, 30.0],
                [38.0, 30.0], [38.0, 38.0], [16.0, 60.0], [0.0, 60.0],
            ])
            // Grooves in the sides for a clamp, the same on both.
            .view(View::Side)
            .draw(Basic::Box, [0.0, 26.0], [50.0, 36.0])
            .depth(-7.0, true)
            .view(View::Front)
            .draw(Basic::Rounded, [8.0, 6.0], [30.0, 20.0])
            .depth(-1.0, true)
            .mirror(true)
            .done(),
        "desk tower" => Maker::new(name, 90.0, 90.0, 120.0)
            .outside(Basic::Rounded)
            // Pen holes at the back, a tray with a divider at the front.
            .circle([20.0, 68.0], 22.0)
            .depth(-60.0, false)
            .grid(3, 1, [25.0, 0.0])
            .draw(Basic::Rounded, [8.0, 8.0], [82.0, 46.0])
            .depth(-30.0, false)
            .draw(Basic::Box, [43.5, 8.0], [46.5, 46.0])
            .depth(0.0, false)
            .pin()
            // A drawer opening low in the front, with a rail on each side.
            .view(View::Front)
            .draw(Basic::Rounded, [8.0, 8.0], [82.0, 44.0])
            .depth(-50.0, false)
            .draw(Basic::Box, [8.0, 24.0], [11.0, 27.0])
            .depth(0.0, false)
            .pin()
            .mirror(true)
            // A cable notch in the back, grips in both sides.
            .draw(Basic::Slot, [38.0, 60.0], [52.0, 110.0])
            .depth(-4.0, false)
            .face(1)
            .view(View::Side)
            .draw(Basic::Slot, [52.0, 96.0], [82.0, 108.0])
            .depth(-4.0, true)
            .done(),
        "set screw pulley" => Maker::new(name, 70.0, 70.0, 26.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0], [70.0, 0.0], [70.0, 4.0], [62.0, 9.0], [70.0, 14.0], [70.0, 16.0],
                [48.0, 16.0], [46.0, 26.0], [24.0, 26.0], [22.0, 16.0], [0.0, 16.0], [0.0, 14.0],
                [8.0, 9.0], [0.0, 4.0],
            ])
            .turned()
            .view(View::Top)
            .circle([35.0, 35.0], 8.0)
            .draw(Basic::Oval, [29.0, 46.0], [41.0, 58.0])
            .ring(5, [35.0, 35.0])
            // The set screw goes in from one side, onto a flat seat.
            .view(View::Side)
            .circle([35.0, 21.0], 8.0)
            .depth(-25.5, false)
            .circle([35.0, 21.0], 4.0)
            .depth(-35.0, false)
            .done(),
        "lantern" => Maker::new(name, 90.0, 90.0, 130.0)
            .view(View::Front)
            .outline(&[
                [10.0, 0.0], [80.0, 0.0], [84.0, 8.0], [78.0, 14.0], [78.0, 96.0], [84.0, 102.0],
                [62.0, 118.0], [56.0, 130.0], [34.0, 130.0], [28.0, 118.0], [6.0, 102.0],
                [12.0, 96.0], [12.0, 14.0], [6.0, 8.0],
            ])
            .turned()
            // Hollow from below, a vent on top with a ring round it.
            .view(View::Top)
            .circle([45.0, 45.0], 58.0)
            .depth(-104.0, false)
            .face(1)
            .circle([45.0, 45.0], 12.0)
            .circle([45.0, 45.0], 22.0)
            .depth(6.0, false)
            .frame(3.0)
            // Windows all round: the same opening from four sides.
            .view(View::Front)
            .draw(Basic::Rounded, [30.0, 22.0], [60.0, 88.0])
            .depth(-22.0, true)
            .view(View::Side)
            .draw(Basic::Rounded, [30.0, 22.0], [60.0, 88.0])
            .depth(-22.0, true)
            .done(),
        "tool tray" => Maker::new(name, 200.0, 110.0, 50.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [4.0, 4.0], [94.0, 106.0])
            .depth(-44.0, false)
            .mirror(true)
            // Small compartments in one half: dividers back up near the rim.
            .draw(Basic::Box, [106.0, 53.5], [196.0, 56.5])
            .depth(-8.0, false)
            .pin()
            .draw(Basic::Box, [149.5, 4.0], [152.5, 106.0])
            .depth(-8.0, false)
            .pin()
            // A handle across the middle, with a grip hole through it.
            .draw(Basic::Rounded, [94.0, 10.0], [106.0, 100.0])
            .depth(36.0, false)
            .view(View::Side)
            .draw(Basic::Slot, [30.0, 62.0], [80.0, 78.0])
            .depth(-108.0, false)
            .from(92.0)
            .done(),
        "chess rook" => Maker::new(name, 44.0, 44.0, 64.0)
            .view(View::Front)
            .outline(&[
                [0.0, 0.0], [44.0, 0.0], [44.0, 5.0], [40.0, 8.0], [38.0, 12.0], [33.0, 18.0],
                [31.0, 44.0], [34.0, 48.0], [38.0, 50.0], [38.0, 64.0], [6.0, 64.0], [6.0, 50.0],
                [10.0, 48.0], [13.0, 44.0], [11.0, 18.0], [6.0, 12.0], [4.0, 8.0], [0.0, 5.0],
            ])
            .turned()
            .view(View::Top)
            .circle([22.0, 22.0], 22.0)
            .depth(-8.0, false)
            .draw(Basic::Box, [19.0, 30.0], [25.0, 44.0])
            .depth(-6.0, false)
            .ring(6, [22.0, 22.0])
            // Felt recess underneath, slits in the wall from four sides.
            .circle([22.0, 22.0], 34.0)
            .depth(-1.2, false)
            .face(1)
            .view(View::Front)
            .draw(Basic::Slot, [19.5, 24.0], [24.5, 38.0])
            .depth(-8.0, true)
            .view(View::Side)
            .draw(Basic::Slot, [19.5, 24.0], [24.5, 38.0])
            .depth(-8.0, true)
            .done(),
        "drone arm" => Maker::new(name, 180.0, 44.0, 12.0)
            .outside(Basic::Slot)
            // The motor seat: a raised ring, four screw holes, a shaft hole.
            .circle([22.0, 22.0], 40.0)
            .depth(3.0, false)
            .frame(4.0)
            .circle([22.0, 30.0], 3.2)
            .ring(4, [22.0, 22.0])
            .circle([22.0, 22.0], 9.0)
            // Lightening pockets along the arm, on both faces, with a web left.
            .draw(Basic::Rounded, [50.0, 10.0], [80.0, 34.0])
            .depth(-4.0, true)
            .grid(3, 1, [34.0, 0.0])
            // The mounting end: two holes 20 mm apart, room for nuts underneath.
            .draw(Basic::Hexagon, [155.5, 7.5], [164.5, 16.5])
            .depth(-4.0, false)
            .face(1)
            .draw(Basic::Hexagon, [155.5, 27.5], [164.5, 36.5])
            .depth(-4.0, false)
            .face(1)
            .circle([160.0, 12.0], 4.3)
            .circle([160.0, 22.0], 4.3)
            .apart(2, 20.0)
            // A wire channel along the underside.
            .draw(Basic::Slot, [44.0, 19.0], [150.0, 25.0])
            .depth(-3.0, false)
            .face(1)
            .done(),
        // Everything at once: all three drawings, all six faces, holes
        // across and inside, posts in pockets, frames, gears, round corners.
        "engine block" => Maker::new(name, 200.0, 120.0, 140.0)
            // Four cylinders, 43 mm apart (set with the measure tool).
            .circle([35.5, 60.0], 40.0)
            .depth(-110.0, false)
            .circle([70.0, 60.0], 40.0)
            .depth(-110.0, false)
            .apart(1, 43.0)
            .circle([110.0, 60.0], 40.0)
            .depth(-110.0, false)
            .apart(1, 43.0)
            .circle([150.0, 60.0], 40.0)
            .depth(-110.0, false)
            .apart(1, 43.0)
            // Head bolts, water passages, and holes in the sump flange.
            .circle([14.0, 22.0], 6.0)
            .depth(-25.0, false)
            .grid(5, 2, [43.0, 76.0])
            .draw(Basic::Oval, [31.5, 29.0], [39.5, 37.0])
            .depth(-60.0, false)
            .grid(4, 2, [43.0, 54.0])
            .circle([5.0, 20.0], 5.0)
            .grid(1, 3, [0.0, 40.0])
            .circle([195.0, 20.0], 5.0)
            .grid(1, 3, [0.0, 40.0])
            // The crankcase, hollow from underneath, with the bearing webs
            // left standing in it.
            .draw(Basic::Box, [14.0, 18.0], [186.0, 102.0])
            .round(8.0)
            .depth(-62.0, false)
            .face(1)
            .draw(Basic::Box, [54.0, 18.0], [60.0, 102.0])
            .depth(-10.0, false)
            .face(1)
            .pin()
            .grid(3, 1, [43.0, 0.0])
            // The long sides: a flange at the bottom, ribs, core plugs,
            // engine mounts, all the same on the front and the back.
            .view(View::Front)
            .outline(&[
                [0.0, 0.0], [200.0, 0.0], [200.0, 10.0], [190.0, 10.0], [190.0, 140.0],
                [10.0, 140.0], [10.0, 10.0], [0.0, 10.0],
            ])
            .draw(Basic::Box, [55.0, 14.0], [59.0, 134.0])
            .depth(3.0, true)
            .grid(3, 1, [43.0, 0.0])
            .circle([35.5, 100.0], 24.0)
            .depth(-3.0, true)
            .grid(4, 1, [43.0, 0.0])
            .circle([35.5, 100.0], 18.0)
            .depth(-1.5, true)
            .pin()
            .grid(4, 1, [43.0, 0.0])
            .draw(Basic::Box, [22.0, 36.0], [50.0, 64.0])
            .round(6.0)
            .depth(8.0, true)
            .circle([36.0, 50.0], 9.0)
            .depth(-14.0, true)
            // The oil filter seat on the front: a boss, a dish in it, a
            // stud in the dish.
            .circle([150.0, 44.0], 40.0)
            .depth(10.0, false)
            .circle([150.0, 44.0], 28.0)
            .depth(4.0, false)
            .circle([150.0, 44.0], 10.0)
            .depth(10.0, false)
            // The ends. The crank bore goes right through, along the block.
            .view(View::Side)
            .circle([60.0, 34.0], 46.0)
            // On the right: the timing gears, and an oil gallery that begins
            // inside the wall and runs the length of the block.
            .draw(Basic::Gear, [26.0, 0.0], [94.0, 68.0])
            .depth(6.0, false)
            .draw(Basic::Gear, [39.0, 66.0], [81.0, 108.0])
            .depth(6.0, false)
            .circle([60.0, 87.0], 12.0)
            .depth(-12.0, false)
            .circle([16.0, 70.0], 6.0)
            .depth(-188.0, false)
            .from(12.0)
            // On the left: the flywheel housing ring with its bolt holes.
            .circle([60.0, 50.0], 100.0)
            .depth(9.0, false)
            .face(1)
            .frame(9.0)
            .circle([60.0, 95.5], 5.0)
            .depth(-8.0, false)
            .face(1)
            .ring(10, [60.0, 50.0])
            .done(),
        // The finish: edges rounded and the part hollowed in one step each.
        "soft box" => Maker::new(name, 90.0, 60.0, 40.0)
            .outside(Basic::Rounded)
            .finish(3.0, 2.4, true)
            .view(View::Front)
            .draw(Basic::Slot, [30.0, 14.0], [60.0, 24.0])
            .depth(-2.4, true)
            .done(),
        "bar of soap" => Maker::new(name, 80.0, 50.0, 22.0)
            .outside(Basic::Rounded)
            .finish(6.0, 0.0, false)
            .draw(Basic::Oval, [20.0, 14.0], [60.0, 36.0])
            .depth(-1.5, false)
            .done(),
        "money box" => Maker::new(name, 70.0, 70.0, 60.0)
            .outside(Basic::Rounded)
            .finish(5.0, 2.0, false)
            // A coin slot through the lid, a plug hole underneath.
            .draw(Basic::Slot, [20.0, 33.0], [50.0, 37.0])
            .depth(-2.0, false)
            .circle([35.0, 35.0], 24.0)
            .depth(-2.0, false)
            .face(1)
            .done(),
        // An angle bracket whose inside corner is filled round, which is
        // where a sharp one would crack.
        "strong bracket" => Maker::new(name, 60.0, 40.0, 60.0)
            .circle([40.0, 20.0], 6.0)
            .view(View::Front)
            .outline(&[[0.0, 0.0], [60.0, 0.0], [60.0, 8.0], [8.0, 8.0], [8.0, 60.0], [0.0, 60.0]])
            .view(View::Side)
            .circle([20.0, 40.0], 6.0)
            .inner(8.0)
            .done(),
        // Slanted sides: screws that sit flush, and a pyramid.
        "countersunk plate" => Maker::new(name, 80.0, 40.0, 6.0)
            .outside(Basic::Rounded)
            .circle([12.0, 12.0], 4.2)
            .corners()
            .circle([12.0, 12.0], 9.0)
            .depth(-2.4, false)
            .slant(45.0)
            .corners()
            .draw(Basic::Rounded, [26.0, 10.0], [54.0, 30.0])
            .depth(-4.0, false)
            .slant(20.0)
            .done(),
        "pyramid award" => Maker::new(name, 60.0, 60.0, 8.0)
            .finish(1.5, 0.0, false)
            .draw(Basic::Box, [8.0, 8.0], [52.0, 52.0])
            .depth(40.0, false)
            .slant(27.0)
            .circle([30.0, 30.0], 30.0)
            .depth(-1.5, false)
            .face(1)
            .done(),
        // A square foot that changes into a round neck, a rolled rim on
        // top, the neck bored out, and a leaning peg with a rounded top.
        "lamp foot" => Maker::new(name, 80.0, 80.0, 6.0)
            .finish(1.5, 0.0, false)
            .draw(Basic::Rounded, [17.0, 17.0], [63.0, 63.0])
            .depth(46.0, false)
            .into(Basic::Circle, 60.0)
            .circle([40.0, 40.0], 30.0)
            .depth(46.0, false)
            .bar(5.0)
            .circle([40.0, 40.0], 14.0)
            .depth(-4.0, false)
            .draw(Basic::Circle, [4.0, 4.0], [14.0, 14.0])
            .depth(16.0, false)
            .lean(20.0, 20.0)
            .edge(2.0)
            .done(),

        // Printed seat down: four legs that lean outwards, each copy
        // leaning its own way, tied together by a ring.
        "stool" => Maker::new(name, 120.0, 120.0, 8.0)
            .outside(Basic::Circle)
            .finish(2.0, 0.0, false)
            .circle([60.0, 28.0], 14.0)
            .depth(70.0, false)
            .lean(0.0, -12.0)
            .edge(4.0)
            .ring(4, [60.0, 60.0])
            .circle([60.0, 60.0], 82.0)
            .depth(42.0, false)
            .bar(6.0)
            .done(),
        // Seven holes drilled at a slant, so the pens fan backwards.
        "pen holder" => Maker::new(name, 90.0, 60.0, 70.0)
            .outside(Basic::Rounded)
            .finish(3.0, 0.0, false)
            .circle([18.0, 22.0], 13.0)
            .depth(-60.0, false)
            .lean(0.0, 10.0)
            .grid(4, 1, [18.0, 0.0])
            .circle([27.0, 43.0], 13.0)
            .depth(-60.0, false)
            .lean(0.0, 10.0)
            .grid(3, 1, [18.0, 0.0])
            .view(View::Front)
            .draw(Basic::Rounded, [20.0, 22.0], [70.0, 48.0])
            .depth(-1.5, false)
            .done(),
        // Wells with a round floor (their edge rounded as deep as they
        // are), a mixing tray and a thumb hole.
        "paint palette" => {
            let mut m = Maker::new(name, 160.0, 110.0, 10.0);
            m.outside(Basic::Oval).finish(2.0, 0.0, false);
            for c in [[40.0, 78.0], [72.0, 90.0], [104.0, 86.0], [130.0, 68.0], [128.0, 38.0]] {
                m.circle(c, 28.0).depth(-7.0, false).edge(7.0);
            }
            m.draw(Basic::Rounded, [50.0, 22.0], [105.0, 62.0])
                .depth(-4.0, false)
                .edge(4.0)
                .draw(Basic::Oval, [18.0, 30.0], [40.0, 52.0])
                .done()
        }
        // A square mouth that changes into a round outlet on the way down.
        "hopper" => Maker::new(name, 90.0, 90.0, 50.0)
            .finish(2.0, 0.0, false)
            .draw(Basic::Box, [8.0, 8.0], [82.0, 82.0])
            .depth(-42.0, false)
            .into(Basic::Circle, 22.0)
            .circle([45.0, 45.0], 14.0)
            .done(),
        // Domed buttons, a cross, two sticks that lean apart, a groove
        // around it all.
        "gamepad face" => Maker::new(name, 150.0, 80.0, 10.0)
            .outside(Basic::Rounded)
            .finish(3.0, 0.0, false)
            .draw(Basic::Box, [22.0, 34.0], [52.0, 46.0])
            .depth(3.0, false)
            .edge(1.5)
            .draw(Basic::Box, [31.0, 25.0], [43.0, 55.0])
            .depth(3.0, false)
            .edge(1.5)
            .circle([118.0, 53.0], 12.0)
            .depth(5.0, false)
            .edge(5.0)
            .ring(4, [118.0, 40.0])
            .circle([60.0, 20.0], 16.0)
            .depth(12.0, false)
            .edge(6.0)
            .lean(-10.0, 6.0)
            .mirror(true)
            .draw(Basic::Slot, [64.0, 52.0], [72.0, 56.0])
            .depth(1.5, false)
            .edge(1.0)
            .mirror(true)
            .draw(Basic::Rounded, [6.0, 6.0], [144.0, 74.0])
            .depth(-0.3, false)
            .bar(2.0)
            .done(),
        // The roof is the whole top changing into a small square; the
        // chimney stands through it.
        "hip roof house" => Maker::new(name, 80.0, 60.0, 32.0)
            .draw(Basic::Box, [0.0, 0.0], [80.0, 60.0])
            .depth(26.0, false)
            .into(Basic::Box, 12.0)
            .draw(Basic::Box, [56.0, 36.0], [66.0, 46.0])
            .depth(30.0, false)
            .view(View::Front)
            .draw(Basic::Box, [34.0, 0.0], [46.0, 22.0])
            .depth(-2.0, false)
            .draw(Basic::Box, [10.0, 12.0], [24.0, 24.0])
            .depth(-2.0, true)
            .mirror(true)
            .view(View::Side)
            .draw(Basic::Box, [22.0, 12.0], [38.0, 24.0])
            .depth(-2.0, true)
            .done(),
        // A rim that is a round bar, a tapered hub with a square hole
        // turned on its point, and a grip.
        "valve wheel" => Maker::new(name, 120.0, 120.0, 6.0)
            .outside(Basic::Circle)
            .circle([60.0, 91.0], 27.0)
            .ring(5, [60.0, 60.0])
            .circle([60.0, 60.0], 108.0)
            .depth(0.5, false)
            .bar(11.0)
            .circle([60.0, 60.0], 30.0)
            .depth(14.0, false)
            .into(Basic::Circle, 70.0)
            .edge(2.0)
            .draw(Basic::Box, [54.0, 54.0], [66.0, 66.0])
            .depth(-30.0, false)
            .turn(45.0)
            .circle([60.0, 7.0], 11.0)
            .depth(24.0, false)
            .edge(5.0)
            .done(),
        // Six cavities that narrow towards a rounded floor, so the
        // chocolates let go; a groove catches what spills.
        "chocolate mould" => Maker::new(name, 110.0, 80.0, 16.0)
            .outside(Basic::Rounded)
            .finish(1.5, 0.0, false)
            .draw(Basic::Rounded, [10.0, 12.0], [36.0, 36.0])
            .depth(-11.0, false)
            .into(Basic::Rounded, 70.0)
            .edge(3.0)
            .grid(3, 2, [32.0, 32.0])
            .draw(Basic::Rounded, [4.0, 4.0], [106.0, 76.0])
            .depth(-0.2, false)
            .bar(2.5)
            .done(),
        // A horn: a wide round mouth narrowing to the hole, countersunk
        // screws in the corners, a bead around the mouth.
        "horn bezel" => Maker::new(name, 100.0, 100.0, 22.0)
            .outside(Basic::Rounded)
            .finish(2.0, 0.0, false)
            .circle([50.0, 50.0], 84.0)
            .depth(-20.0, false)
            .into(Basic::Circle, 36.0)
            .circle([50.0, 50.0], 28.0)
            .circle([9.0, 9.0], 9.0)
            .depth(-3.0, false)
            .slant(45.0)
            .corners()
            .circle([9.0, 9.0], 4.0)
            .corners()
            .circle([50.0, 50.0], 91.0)
            .depth(0.3, false)
            .bar(3.0)
            .done(),
        // Three tubes, the outer two leaning apart, each bored along
        // its own lean.
        "brush stand" => {
            let mut m = Maker::new(name, 110.0, 50.0, 6.0);
            m.outside(Basic::Rounded).finish(1.5, 0.0, false);
            for (x, lean) in [(30.0, -10.0), (55.0, 0.0), (80.0, 10.0)] {
                m.circle([x, 25.0], 26.0).depth(60.0, false).lean(lean, 0.0);
            }
            for (x, lean) in [(30.0, -10.0), (55.0, 0.0), (80.0, 10.0)] {
                m.circle([x, 25.0], 20.0).depth(-3.0, false).lean(lean, 0.0);
            }
            m.done()
        }
        // Twenty-one round-bottomed pips on six faces.
        "pip dice" => {
            let mut m = Maker::new(name, 30.0, 30.0, 30.0);
            m.finish(3.0, 0.0, false);
            let (a, b, c) = (8.0, 15.0, 22.0);
            let faces: [(View, u8, &[[f32; 2]]); 6] = [
                (View::Top, 0, &[[b, b]]),
                (View::Top, 1, &[[a, a], [a, b], [a, c], [c, a], [c, b], [c, c]]),
                (View::Front, 0, &[[a, c], [c, a]]),
                (View::Front, 1, &[[a, a], [a, c], [b, b], [c, a], [c, c]]),
                (View::Side, 0, &[[a, a], [b, b], [c, c]]),
                (View::Side, 1, &[[a, a], [a, c], [c, a], [c, c]]),
            ];
            for (view, face, pips) in faces {
                m.view(view);
                for &pip in pips {
                    m.circle(pip, 6.0).depth(-2.0, false).edge(2.0).face(face);
                }
            }
            m.view(View::Top).done()
        }
        // The hull hangs below the deck and narrows to a rounded
        // bottom; a cabin, a raked funnel and a rail on top.
        "toy boat" => Maker::new(name, 130.0, 46.0, 4.0)
            .outside(Basic::Oval)
            .draw(Basic::Oval, [0.0, 0.0], [130.0, 46.0])
            .depth(22.0, false)
            .face(1)
            .into(Basic::Oval, 45.0)
            .edge(4.0)
            .draw(Basic::Rounded, [40.0, 11.0], [84.0, 35.0])
            .depth(13.0, false)
            .edge(3.0)
            .circle([62.0, 23.0], 10.0)
            .depth(26.0, false)
            .lean(-10.0, 0.0)
            .draw(Basic::Oval, [5.0, 4.0], [125.0, 42.0])
            .depth(1.5, false)
            .bar(2.5)
            .done(),
        // Twelve vanes that all lean the same way round.
        "turbine wheel" => Maker::new(name, 100.0, 100.0, 5.0)
            .outside(Basic::Circle)
            .draw(Basic::Box, [48.5, 8.0], [51.5, 34.0])
            .depth(16.0, false)
            .lean(25.0, 0.0)
            .ring(12, [50.0, 50.0])
            .circle([50.0, 50.0], 30.0)
            .depth(16.0, false)
            .into(Basic::Circle, 60.0)
            .edge(2.0)
            .circle([50.0, 50.0], 10.0)
            .circle([50.0, 50.0], 93.0)
            .depth(0.5, false)
            .bar(5.0)
            .done(),
        // A star that changes into a small round tip, in a dish with a
        // moat, a rim and a pouring notch.
        "citrus juicer" => Maker::new(name, 130.0, 130.0, 14.0)
            .outside(Basic::Circle)
            .finish(2.0, 0.0, false)
            .circle([65.0, 65.0], 88.0)
            .depth(-0.5, false)
            .bar(16.0)
            .draw(Basic::Star, [35.0, 35.0], [95.0, 95.0])
            .depth(46.0, false)
            .into(Basic::Circle, 15.0)
            .edge(5.0)
            .circle([65.0, 65.0], 122.0)
            .depth(1.0, false)
            .bar(6.0)
            .draw(Basic::Box, [55.0, 0.0], [75.0, 12.0])
            .depth(-5.0, false)
            .done(),
        // A basin that narrows to a rounded floor, ribs left standing
        // in it, drain slots between the ribs.
        "draining dish" => Maker::new(name, 120.0, 85.0, 20.0)
            .outside(Basic::Rounded)
            .finish(3.0, 0.0, false)
            .draw(Basic::Rounded, [8.0, 8.0], [112.0, 77.0])
            .depth(-12.0, false)
            .into(Basic::Rounded, 85.0)
            .edge(4.0)
            .draw(Basic::Slot, [22.0, 20.0], [28.0, 65.0])
            .depth(-7.0, false)
            .pin()
            .grid(6, 1, [14.0, 0.0])
            .draw(Basic::Slot, [30.0, 28.0], [34.0, 57.0])
            .grid(5, 1, [14.0, 0.0])
            .done(),
        // A tapering tower with two bands and a gallery ring around it,
        // and a domed lantern on top.
        "lighthouse" => Maker::new(name, 90.0, 90.0, 10.0)
            .outside(Basic::Hexagon)
            .circle([45.0, 45.0], 44.0)
            .depth(80.0, false)
            .into(Basic::Circle, 60.0)
            .circle([45.0, 45.0], 50.0)
            .depth(1.0, false)
            .bar(6.0)
            .circle([45.0, 45.0], 35.5)
            .depth(40.0, false)
            .bar(3.0)
            .circle([45.0, 45.0], 30.0)
            .depth(78.0, false)
            .bar(6.0)
            .circle([45.0, 45.0], 18.0)
            .depth(98.0, false)
            .edge(9.0)
            // A door and a window in the tower: drawn in the front
            // drawing and placed higher, cut in as far as the wall.
            .view(View::Front)
            .draw(Basic::Slot, [40.0, 0.5], [50.0, 9.5])
            .depth(-26.0, false)
            .up(11.0)
            .circle([45.0, 5.0], 7.0)
            .depth(-31.0, false)
            .up(50.0)
            .done(),
        // A dome with twenty-three holes that fan outwards.
        "watering rose" => Maker::new(name, 80.0, 80.0, 8.0)
            .outside(Basic::Circle)
            .circle([40.0, 40.0], 76.0)
            .depth(12.0, false)
            .edge(12.0)
            .circle([40.0, 40.0], 3.0)
            .depth(-8.0, false)
            .circle([40.0, 28.0], 3.0)
            .depth(-8.0, false)
            .lean(0.0, -20.0)
            .ring(8, [40.0, 40.0])
            .circle([40.0, 17.0], 3.0)
            .depth(-8.0, false)
            .lean(0.0, -32.0)
            .ring(14, [40.0, 40.0])
            .done(),
        // A bearing housing drawn from the front, filleted where it
        // meets its foot, with oil grooves and a slanted grease port.
        "bearing housing" => {
            let mut profile = vec![[0.0, 0.0], [120.0, 0.0], [120.0, 14.0], [88.0, 14.0]];
            for step in 0..=24 {
                let a = std::f32::consts::PI * step as f32 / 24.0;
                profile.push([60.0 + 28.0 * a.cos(), 40.0 + 28.0 * a.sin()]);
            }
            profile.extend([[32.0, 14.0], [0.0, 14.0]]);
            Maker::new(name, 120.0, 40.0, 70.0)
                .inner(3.0)
                .view(View::Front)
                .outline(&profile)
                .circle([60.0, 40.0], 30.0)
                .circle([60.0, 40.0], 40.0)
                .depth(-0.3, true)
                .bar(3.0)
                .view(View::Top)
                .draw(Basic::Slot, [8.0, 14.0], [24.0, 26.0])
                .depth(-70.0, false)
                .mirror(true)
                .circle([66.0, 20.0], 5.0)
                .depth(-18.0, false)
                .lean(20.0, 0.0)
                .done()
        }
        // A band with eight points that narrow and lean inwards, and a
        // pearl between each two.
        "crown" => Maker::new(name, 100.0, 100.0, 16.0)
            .outside(Basic::Circle)
            .circle([50.0, 50.0], 84.0)
            .circle([50.0, 4.5], 8.0)
            .depth(26.0, false)
            .into(Basic::Circle, 15.0)
            .lean(0.0, 6.0)
            .ring(8, [50.0, 50.0])
            .circle([67.6, 7.5], 6.0)
            .depth(4.0, false)
            .edge(3.0)
            .ring(8, [50.0, 50.0])
            .circle([50.0, 50.0], 92.0)
            .depth(0.2, false)
            .bar(4.0)
            .done(),
        // A stem that widens into the bowl (a shape changing into one
        // more than three times as wide), a rolled lip, and the inside
        // cut into the top: a pocket that starts up there and narrows
        // to a rounded floor.
        "goblet" => Maker::new(name, 90.0, 90.0, 6.0)
            .outside(Basic::Circle)
            .finish(1.5, 0.0, false)
            .circle([45.0, 45.0], 60.0)
            .depth(5.0, false)
            .into(Basic::Circle, 55.0)
            .circle([45.0, 45.0], 22.0)
            .depth(95.0, false)
            .into(Basic::Circle, 340.0)
            .circle([45.0, 45.0], 73.0)
            .depth(95.0, false)
            .bar(5.0)
            .circle([45.0, 45.0], 69.0)
            .depth(-50.0, false)
            .above(95.0)
            .into(Basic::Circle, 45.0)
            .edge(10.0)
            .done(),
        // Only chosen edges rounded: a shape drawn over the front edge
        // in the top drawing (the grip), and one over the two top
        // corners in the front drawing.
        "drawer front" => Maker::new(name, 120.0, 30.0, 60.0)
            .draw(Basic::Box, [0.0, 0.0], [120.0, 12.0])
            .fillet(8.0)
            .view(View::Front)
            .draw(Basic::Box, [0.0, 44.0], [120.0, 60.0])
            .fillet(4.0)
            .draw(Basic::Slot, [35.0, 26.0], [85.0, 38.0])
            .depth(-6.0, false)
            .edge(4.0)
            .done(),
        // A case for a Raspberry Pi 3 B+ in two halves, after the official
        // drawing: board 85 x 56 mm, holes 58 x 49 mm apart and 3.5 mm in,
        // power 10.6, HDMI 32 and audio 53.5 mm along the front, network
        // 10.25 and USB 29 and 47 mm along the right, card slot at 28 mm.
        // The board lies 3.5 mm in from the outside, its top 6.5 mm up.
        // This is the lower half: posts with screw holes, a lip the upper
        // half fits over, and the lower part of every opening.
        "pi case base" => Maker::new(name, 92.0, 63.0, 14.0)
            .outside(Basic::Rounded)
            // The outer half of the rim, taken down to leave the lip.
            .draw(Basic::Rounded, [0.0, 0.0], [92.0, 63.0])
            .depth(-2.0, false)
            .frame(1.5)
            .draw(Basic::Rounded, [3.0, 3.0], [89.0, 60.0])
            .depth(-12.0, false)
            .circle([7.0, 7.0], 6.0)
            .depth(-9.0, false)
            .pin()
            .grid(2, 2, [58.0, 49.0])
            .circle([7.0, 7.0], 2.2)
            .depth(-12.5, false)
            .grid(2, 2, [58.0, 49.0])
            .draw(Basic::Slot, [23.0, 21.0], [26.0, 42.0])
            .grid(6, 1, [7.0, 0.0])
            // A small slope around the foot.
            .view(View::Front)
            .outline(&[[1.0, 0.0], [91.0, 0.0], [92.0, 1.0], [92.0, 14.0], [0.0, 14.0], [0.0, 1.0]])
            .draw(Basic::Box, [8.1, 5.5], [20.1, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [26.5, 5.5], [44.5, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [53.0, 6.0], [61.0, 14.0])
            .depth(-4.0, false)
            .view(View::Side)
            .outline(&[[1.0, 0.0], [62.0, 0.0], [63.0, 1.0], [63.0, 14.0], [0.0, 14.0], [0.0, 1.0]])
            .draw(Basic::Box, [5.5, 6.0], [22.0, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [25.0, 6.5], [40.0, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [43.0, 6.5], [58.0, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [24.5, 2.0], [38.5, 6.5])
            .depth(-4.0, false)
            .face(1)
            .view(View::Top)
            .done(),
        // The upper half, drawn and printed roof down. The roof edges are
        // sloped (in the front and side drawings); a 30 mm fan with its
        // four screws, long vents, slanted vents in the front, and the
        // upper part of the HDMI, audio, network and USB openings.
        // (Turned over onto the base, its back becomes the front.)
        "pi case top" => Maker::new(name, 92.0, 63.0, 14.0)
            .outside(Basic::Rounded)
            .draw(Basic::Rounded, [1.3, 1.3], [90.7, 61.7])
            .depth(-2.2, false)
            .draw(Basic::Rounded, [3.0, 3.0], [89.0, 60.0])
            .depth(-12.0, false)
            .edge(3.0)
            .circle([31.0, 27.5], 28.0)
            .circle([19.0, 15.5], 3.2)
            .grid(2, 2, [24.0, 24.0])
            .draw(Basic::Slot, [53.0, 13.0], [56.0, 50.0])
            .grid(5, 1, [6.5, 0.0])
            .view(View::Front)
            .outline(&[[3.0, 0.0], [89.0, 0.0], [92.0, 3.0], [92.0, 14.0], [0.0, 14.0], [0.0, 3.0]])
            .draw(Basic::Box, [26.5, 11.5], [44.5, 14.0])
            .depth(-4.0, false)
            .face(1)
            .draw(Basic::Box, [53.0, 11.5], [61.0, 14.0])
            .depth(-4.0, false)
            .face(1)
            .draw(Basic::Slot, [66.0, 3.5], [68.5, 10.0])
            .depth(-4.0, false)
            .face(1)
            .turn(-25.0)
            .grid(4, 1, [5.0, 0.0])
            .view(View::Side)
            .outline(&[[3.0, 0.0], [60.0, 0.0], [63.0, 3.0], [63.0, 14.0], [0.0, 14.0], [0.0, 3.0]])
            .draw(Basic::Box, [41.0, 5.5], [57.5, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [23.0, 3.0], [38.0, 14.0])
            .depth(-4.0, false)
            .draw(Basic::Box, [5.0, 3.0], [20.0, 14.0])
            .depth(-4.0, false)
            .view(View::Top)
            .done(),
        // A vase: round at the foot, a wide belly halfway, a narrow
        // neck, with a square band around the foot and the inside cut
        // from the top.
        "vase" => Maker::new(name, 80.0, 80.0, 4.0)
            .outside(Basic::Circle)
            .circle([40.0, 40.0], 40.0)
            .depth(90.0, false)
            .into(Basic::Circle, 70.0)
            .by(Basic::Circle, 190.0)
            .circle([40.0, 40.0], 44.0)
            .depth(2.0, false)
            .bar(4.0)
            .square()
            .circle([40.0, 40.0], 22.0)
            .depth(-86.0, false)
            .above(90.0)
            .done(),
        // A desk block with five pen holes drilled at a slant, each a
        // true round hole with a flat floor square to the pen, and a
        // tilted round peg at the end.
        "pen rest" => {
            let mut m = Maker::new(name, 120.0, 40.0, 30.0);
            m.outside(Basic::Rounded).finish(2.0, 0.0, false);
            for n in 0..5 {
                m.circle([18.0 + n as f32 * 18.0, 20.0], 12.0).depth(-22.0, false).tilt(0.0, 25.0);
            }
            m.circle([106.0, 20.0], 14.0).depth(18.0, false).tilt(20.0, 0.0).edge(3.0);
            m.done()
        }
        // A sloping roof panel with a round vent pipe standing square
        // on the slope, bored along its own axis, and two square pegs
        // that stand on the slope the same way.
        "roof vent" => {
            let mut m = Maker::new(name, 90.0, 60.0, 30.0);
            m.outside(Basic::Box);
            m.0.bp.front.loops[0] = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.25], [0.0, 1.0]];
            m.circle([45.0, 30.0], 24.0).depth(16.0, false).stand();
            m.circle([45.0, 30.0], 18.0).depth(-60.0, false).stand();
            m.draw(Basic::Box, [12.0, 10.0], [22.0, 20.0]).depth(6.0, false).stand();
            m.draw(Basic::Box, [68.0, 40.0], [78.0, 50.0]).depth(6.0, false).stand();
            m.done()
        }
        // Nothing but a wall along a line: a star-shaped cutter 18 mm
        // high whose wall narrows from 2.4 mm at the grip plate to a
        // thin cutting edge (its own cross-section).
        "cookie cutter" => Maker::new(name, 80.0, 80.0, 0.6)
            .outside(Basic::Circle)
            .draw(Basic::Star, [6.0, 6.0], [74.0, 74.0])
            .depth(-5.0, false)
            .draw(Basic::Star, [4.0, 4.0], [76.0, 76.0])
            .depth(9.0, false)
            .bar(2.4)
            .tall(18.0)
            .section(&[[0.0, 0.0], [1.0, 0.0], [0.6, 1.0], [0.4, 1.0]])
            .done(),
        // A hexagon head with a 16 mm shank and a thread around it: a
        // pointed bar that climbs 4 mm a turn, seven times round.
        "bolt" => Maker::new(name, 30.0, 30.0, 8.0)
            .outside(Basic::Hexagon)
            .circle([15.0, 15.0], 16.0)
            .depth(34.0, false)
            .circle([15.0, 15.0], 16.0)
            .depth(3.0, false)
            .bar(3.0)
            .tall(3.0)
            .section(&[[0.0, 0.0], [1.0, 0.5], [0.0, 1.0]])
            .climb(4.0, 7.0)
            .done(),
        // Nothing but a round bar that climbs: six turns of 3 mm wire on
        // a thin foot.
        "spring" => Maker::new(name, 34.0, 34.0, 1.0)
            .outside(Basic::Circle)
            .circle([17.0, 17.0], 26.0)
            .depth(1.5, false)
            .bar(3.0)
            .climb(7.0, 6.0)
            .done(),
        // An open S-shaped line as a square rail that climbs 30 mm from
        // one end to the other, with a groove along its top for a marble,
        // on a base plate with a post under the high end.
        "marble run" => {
            let mut m = Maker::new(name, 120.0, 80.0, 3.0);
            m.outside(Basic::Rounded);
            let size = [120.0, 80.0];
            let line: Vec<[f32; 2]> = (0..=40)
                .map(|i| {
                    let t = i as f32 / 40.0;
                    [(15.0 + 90.0 * t) / size[0], (40.0 + 25.0 * (t * std::f32::consts::TAU).sin()) / size[1]]
                })
                .collect();
            m.draw(Basic::Box, [10.0, 30.0], [20.0, 50.0]).depth(1.0, false);
            {
                let rail = m.0.selected_detail_mut().expect("the rail");
                rail.outline = line.clone();
                rail.raise = 4.0;
                rail.more.sweep = 12.0;
                rail.more.sweep_tall = 8.0;
                rail.more.sweep_square = true;
                rail.more.open = true;
                rail.more.climb = 30.0;
            }
            m.circle([105.0, 40.0], 10.0).depth(30.0, false);
            m.done()
        }
        // A round dome with a star raised evenly on its curve, a bead
        // around it that runs over the dome, and a ring engraved evenly
        // deep between the two.
        "domed badge" => {
            let mut m = Maker::new(name, 80.0, 80.0, 18.0);
            m.outside(Basic::Circle);
            let arc: Vec<[f32; 2]> = std::iter::once([0.0, 0.0])
                .chain((0..=32).map(|i| {
                    let a = std::f32::consts::PI * (1.0 - i as f32 / 32.0);
                    [0.5 + 0.5 * a.cos(), 0.25 + 0.75 * a.sin()]
                }))
                .chain(std::iter::once([1.0, 0.0]))
                .collect();
            m.0.bp.front.loops[0] = arc;
            m.0.bp.build = gc_blueprint::Build::Turned;
            m.draw(Basic::Star, [22.0, 22.0], [58.0, 58.0]).depth(1.6, false).drape();
            m.circle([40.0, 40.0], 46.0).depth(0.0, false).bar(1.6).drape();
            m.circle([40.0, 40.0], 62.0).depth(0.6, false).bar(3.0).drape();
            m.done()
        }
        // A rail whose path is given by two drawings: from above it
        // snakes along the block, and in the front drawing a wavy line
        // says how high it runs.
        "wave rail" => {
            let mut m = Maker::new(name, 120.0, 50.0, 30.0);
            m.outside(Basic::Rounded);
            // The height line: the top edge of a shape in the front drawing.
            m.view(View::Front).draw(Basic::Box, [6.0, 0.0], [114.0, 20.0]).depth(1.0, false);
            {
                let wave = m.0.selected_detail_mut().expect("the height line");
                wave.outline = (0..=48)
                    .map(|i| {
                        let t = i as f32 / 48.0;
                        [(6.0 + 108.0 * t) / 120.0, (20.0 + 8.0 * (t * 2.5 * std::f32::consts::TAU).sin()) / 30.0]
                    })
                    .chain([[114.0 / 120.0, 0.0], [6.0 / 120.0, 0.0]])
                    .collect();
                wave.more.up = 24.0;
            }
            let front_shape = m.0.bp.details.len() - 1;
            m.view(View::Top).draw(Basic::Box, [10.0, 20.0], [20.0, 30.0]).depth(1.0, false);
            let rise = rise_from(&m.0.bp, front_shape);
            {
                let rail = m.0.selected_detail_mut().expect("the rail");
                rail.outline = (0..=48)
                    .map(|i| {
                        let t = i as f32 / 48.0;
                        [(8.0 + 104.0 * t) / 120.0, (25.0 + 14.0 * (t * std::f32::consts::TAU).sin()) / 50.0]
                    })
                    .collect();
                rail.more.sweep = 5.0;
                rail.more.open = true;
                rail.more.rise = rise;
            }
            m.0.bp.details[front_shape].more.off = true;
            m.done()
        }
        _ => return None,
    };
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long every example takes: `cargo test --release -p gc-app timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn timing() {
        let mut all = Vec::new();
        for name in NAMES {
            let session = make(name).unwrap();
            let start = std::time::Instant::now();
            let mesh = gc_blueprint::build(&session.bp, 0.0);
            all.push((start.elapsed().as_secs_f32(), name, mesh.triangles.len()));
            if session.bp.edge > 0.0 || session.bp.inner > 0.0 {
                let (lo, hi) = mesh.bounds().unwrap();
                println!("VOL {name}: {:.1} mm3, {:?} {:?}", mesh.volume(), lo, hi);
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let total: f32 = all.iter().map(|a| a.0).sum();
        println!("TOTAL {total:.2} s");
        for (t, name, n) in all.iter().take(12) {
            println!("{t:.2} s  {name}  ({n} triangles)");
        }
    }

    #[test]
    fn every_example_builds_a_solid() {
        for name in NAMES {
            let session = make(name).unwrap_or_else(|| panic!("no example {name}"));
            let mesh = gc_blueprint::build(&session.bp, 0.0);
            // Measured against the box around everything it reaches (a
            // thin plate can carry bumps many times its own volume).
            let (lo, hi) = mesh.bounds().unwrap_or_else(|| panic!("{name} is empty"));
            let block = ((hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2])) as f64;
            assert!(
                mesh.volume() > 0.03 * block && mesh.volume() < block,
                "{name}: {} mm3 in a {block} mm3 box",
                mesh.volume()
            );
        }
    }
}

#[cfg(test)]
mod case_tests {
    use super::*;

    #[test]
    fn a_case_for_the_pi_has_a_post_and_a_pin_for_every_hole_and_an_opening_for_every_plug() {
        let board = pi_3b_plus();
        let bottom = case("pi", &board, false);
        let standing = bottom.bp.details.iter().filter(|d| d.pin).count();
        assert_eq!(standing, 2 * board.holes.len());
        let openings = bottom.bp.details.iter().filter(|d| d.view != Some(View::Top) && d.raise < 0.0).count();
        assert_eq!(openings, board.ports.len());
        // Room for the board, the wall, and height for the lid's lip above the plugs.
        assert!((bottom.bp.width - (85.0 + 2.0 * Board::AROUND)).abs() < 1e-3);
        assert!(bottom.bp.height > 2.0 + 3.5 + board.thick + board.tall + 3.0);
        let lid = case("pi lid", &board, true);
        assert_eq!((lid.bp.width, lid.bp.depth), (bottom.bp.width, bottom.bp.depth));
    }
}
