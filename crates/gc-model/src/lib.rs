//! The part as a list of features (extrude a drawing, drill a hole, turn a
//! profile, hollow out), applied in order. Every size is typed as a number
//! or a formula over named sizes, so changing one name changes the part.
//!
//! The model is plain data: it is stored as JSON in comment lines of the
//! G-code file, and turned into a solid by `gc-kernel`.
//!
//! Coordinates are mm. The part's own origin is the middle of its
//! footprint on the bed: x to the right, y to the back, z up from the bed.

mod beside;
mod embed;
pub mod showcase;
mod expr;

use serde::{Deserialize, Serialize};

pub use beside::{Beside, Bought, Placed, What};
pub use embed::{embed, extract, strip};
pub use expr::{eval, name_problem, Env};

/// A size as typed: a number or a formula.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Num(pub String);

impl Default for Num {
    fn default() -> Self {
        Num("0".into())
    }
}

impl Num {
    /// A plain number, written without needless digits.
    pub fn of(value: f32) -> Self {
        let rounded = (value as f64 * 100.0).round() / 100.0;
        Num(format!("{rounded}"))
    }
}

impl From<&str> for Num {
    fn from(text: &str) -> Self {
        Num(text.to_string())
    }
}

impl From<f32> for Num {
    fn from(value: f32) -> Self {
        Num::of(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Material is added to the part.
    Add,
    /// Material is taken away.
    Cut,
    /// Only what lies inside both is kept.
    Intersect,
}

/// Where a drawing lies. Its own axes (u right, v up) and the direction it
/// is pulled out in are: Top: x, y, up. Front: x, z, to the back.
/// Side: y, z, to the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Plane {
    Top,
    Front,
    Side,
}

impl Plane {
    pub const ALL: [Plane; 3] = [Plane::Top, Plane::Front, Plane::Side];

    pub fn label(self) -> &'static str {
        match self {
            Plane::Top => "From above (lies on the bed)",
            Plane::Front => "From the front",
            Plane::Side => "From the side",
        }
    }

    /// Indices of the part's axes that are the drawing's u, v and depth.
    pub fn axes(self) -> [usize; 3] {
        match self {
            Plane::Top => [0, 1, 2],
            Plane::Front => [0, 2, 1],
            Plane::Side => [1, 2, 0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn label(self) -> &'static str {
        match self {
            Axis::X => "X (left-right)",
            Axis::Y => "Y (front-back)",
            Axis::Z => "Z (up)",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// The two other axes, in the order positions across this axis are
    /// given (Z: x, y. X: y, z. Y: x, z).
    pub fn across(self) -> [usize; 2] {
        match self {
            Axis::X => [1, 2],
            Axis::Y => [0, 2],
            Axis::Z => [0, 1],
        }
    }
}

/// What happens to the edges at the ends of an extrusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    Sharp,
    Round,
    Chamfer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Head {
    Plain,
    /// A wider flat-bottomed recess for a cap screw head.
    Counterbore,
    /// A cone for a countersunk screw head.
    Countersink,
}

/// Which side of a hollowed part is left open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Open {
    Closed,
    Top,
    Bottom,
}

/// One closed figure in a drawing. Figures marked `hole` are taken out of
/// the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape2<T> {
    #[serde(default)]
    pub hole: bool,
    pub kind: Kind2<T>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind2<T> {
    /// Centre, width, height and corner radius.
    Rect { x: T, y: T, w: T, h: T, r: T },
    /// Centre and diameter.
    Circle { x: T, y: T, d: T },
    /// A slot with round ends: the two end centres and its width.
    Slot { x1: T, y1: T, x2: T, y2: T, w: T },
    /// A regular polygon (hexagon for a nut): centre, size across the
    /// flats, number of sides.
    Ngon { x: T, y: T, d: T, sides: u32 },
    /// A free outline, point by point.
    Poly { points: Vec<[f32; 2]> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Body<T> {
    /// A drawing pulled out into a solid.
    Extrude {
        plane: Plane,
        /// Where the drawing lies along its depth direction.
        offset: T,
        height: T,
        /// Pull out half to each side of the drawing instead of one way.
        #[serde(default)]
        centred: bool,
        edge: Edge,
        edge_size: T,
        #[serde(default = "yes")]
        edge_far: bool,
        #[serde(default)]
        edge_near: bool,
        /// Degrees the sides lean inwards on the way out (a cone, a draft
        /// for moulds); negative leans outwards.
        #[serde(default)]
        taper: Option<T>,
        sketch: Vec<Shape2<T>>,
    },
    /// A drawing turned around an axis, like on a lathe. In the drawing,
    /// u is the distance from the axis and v the position along it.
    Revolve {
        axis: Axis,
        at: [T; 2],
        sketch: Vec<Shape2<T>>,
    },
    /// A drilled hole along an axis, starting at the outside of the part.
    Hole {
        axis: Axis,
        at: [T; 2],
        diameter: T,
        /// 0 goes all the way through.
        depth: T,
        /// Drill from the low side (from below, from the front, from the
        /// left) instead of the high side.
        #[serde(default)]
        flip: bool,
        head: Head,
        head_diameter: T,
        head_depth: T,
    },
    Sphere { at: [T; 3], diameter: T },
    /// Hollow out everything made so far, leaving a wall.
    Shell { wall: T, open: Open },
}

fn yes() -> bool {
    true
}

/// Copies of a feature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pattern<T> {
    None,
    /// `count` in a row, each `step` further.
    Line { step: [T; 3], count: u32 },
    /// `count` spread over `angle` degrees around an axis.
    Ring {
        axis: Axis,
        at: [T; 2],
        count: u32,
        angle: T,
    },
}

/// A mirrored copy across the plane at `at` along `axis`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mirror<T> {
    pub axis: Option<Axis>,
    pub at: T,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature<T> {
    pub name: String,
    /// Switched off: the part is built as if this step were not there.
    #[serde(default)]
    pub off: bool,
    pub op: Op,
    /// Radius of the rounding where this feature meets the rest (0: sharp).
    pub blend: T,
    pub body: Body<T>,
    pub pattern: Pattern<T>,
    pub mirror: Mirror<T>,
    /// Moved and turned after it was made (before copies and mirror).
    #[serde(default)]
    pub place: Option<Place<T>>,
}

/// A step moved and turned: first turned by `angle` degrees around `axis`
/// through its own middle, then moved by `shift`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place<T> {
    pub shift: [T; 3],
    pub axis: Axis,
    pub angle: T,
}

/// A named size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub value: Num,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    pub params: Vec<Param>,
    pub features: Vec<Feature<Num>>,
    /// Shown beside the part to see whether they fit; never printed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<Beside>,
}

type Fallible<U> = Result<U, String>;

fn map2<T, U>(a: &[T; 2], f: &mut dyn FnMut(&T) -> Fallible<U>) -> Fallible<[U; 2]> {
    Ok([f(&a[0])?, f(&a[1])?])
}

impl<T> Shape2<T> {
    pub fn map<U>(&self, f: &mut dyn FnMut(&T) -> Fallible<U>) -> Fallible<Shape2<U>> {
        let kind = match &self.kind {
            Kind2::Rect { x, y, w, h, r } => Kind2::Rect {
                x: f(x)?,
                y: f(y)?,
                w: f(w)?,
                h: f(h)?,
                r: f(r)?,
            },
            Kind2::Circle { x, y, d } => Kind2::Circle {
                x: f(x)?,
                y: f(y)?,
                d: f(d)?,
            },
            Kind2::Slot { x1, y1, x2, y2, w } => Kind2::Slot {
                x1: f(x1)?,
                y1: f(y1)?,
                x2: f(x2)?,
                y2: f(y2)?,
                w: f(w)?,
            },
            Kind2::Ngon { x, y, d, sides } => Kind2::Ngon {
                x: f(x)?,
                y: f(y)?,
                d: f(d)?,
                sides: *sides,
            },
            Kind2::Poly { points } => Kind2::Poly {
                points: points.clone(),
            },
        };
        Ok(Shape2 {
            hole: self.hole,
            kind,
        })
    }

    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind2::Rect { .. } => "Rectangle",
            Kind2::Circle { .. } => "Circle",
            Kind2::Slot { .. } => "Slot",
            Kind2::Ngon { .. } => "Polygon",
            Kind2::Poly { .. } => "Outline",
        }
    }
}

impl<T> Body<T> {
    pub fn map<U>(&self, f: &mut dyn FnMut(&T) -> Fallible<U>) -> Fallible<Body<U>> {
        let sketch_of = |sketch: &Vec<Shape2<T>>, f: &mut dyn FnMut(&T) -> Fallible<U>| {
            sketch.iter().map(|s| s.map(f)).collect::<Fallible<Vec<_>>>()
        };
        Ok(match self {
            Body::Extrude {
                plane,
                offset,
                height,
                centred,
                edge,
                edge_size,
                edge_far,
                edge_near,
                taper,
                sketch,
            } => Body::Extrude {
                plane: *plane,
                offset: f(offset)?,
                height: f(height)?,
                centred: *centred,
                edge: *edge,
                // The size only matters when the edge is not sharp.
                edge_size: if *edge == Edge::Sharp {
                    f(edge_size).or_else(|_| f(height))?
                } else {
                    f(edge_size)?
                },
                edge_far: *edge_far,
                edge_near: *edge_near,
                taper: taper.as_ref().map(&mut *f).transpose()?,
                sketch: sketch_of(sketch, f)?,
            },
            Body::Revolve { axis, at, sketch } => Body::Revolve {
                axis: *axis,
                at: map2(at, f)?,
                sketch: sketch_of(sketch, f)?,
            },
            Body::Hole {
                axis,
                at,
                diameter,
                depth,
                flip,
                head,
                head_diameter,
                head_depth,
            } => Body::Hole {
                axis: *axis,
                at: map2(at, f)?,
                diameter: f(diameter)?,
                depth: f(depth)?,
                flip: *flip,
                head: *head,
                head_diameter: if *head == Head::Plain {
                    f(head_diameter).or_else(|_| f(diameter))?
                } else {
                    f(head_diameter)?
                },
                head_depth: if *head == Head::Counterbore {
                    f(head_depth)?
                } else {
                    f(head_depth).or_else(|_| f(diameter))?
                },
            },
            Body::Sphere { at, diameter } => Body::Sphere {
                at: [f(&at[0])?, f(&at[1])?, f(&at[2])?],
                diameter: f(diameter)?,
            },
            Body::Shell { wall, open } => Body::Shell {
                wall: f(wall)?,
                open: *open,
            },
        })
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Body::Extrude { .. } => "Extrude",
            Body::Revolve { .. } => "Turn",
            Body::Hole { .. } => "Hole",
            Body::Sphere { .. } => "Ball",
            Body::Shell { .. } => "Hollow",
        }
    }

    pub fn sketch(&self) -> Option<&Vec<Shape2<T>>> {
        match self {
            Body::Extrude { sketch, .. } | Body::Revolve { sketch, .. } => Some(sketch),
            _ => None,
        }
    }

    pub fn sketch_mut(&mut self) -> Option<&mut Vec<Shape2<T>>> {
        match self {
            Body::Extrude { sketch, .. } | Body::Revolve { sketch, .. } => Some(sketch),
            _ => None,
        }
    }
}

impl<T> Feature<T> {
    pub fn map<U>(&self, f: &mut dyn FnMut(&T) -> Fallible<U>) -> Fallible<Feature<U>> {
        let pattern = match &self.pattern {
            Pattern::None => Pattern::None,
            Pattern::Line { step, count } => Pattern::Line {
                step: [f(&step[0])?, f(&step[1])?, f(&step[2])?],
                count: *count,
            },
            Pattern::Ring {
                axis,
                at,
                count,
                angle,
            } => Pattern::Ring {
                axis: *axis,
                at: map2(at, f)?,
                count: *count,
                angle: f(angle)?,
            },
        };
        let mirror = Mirror {
            axis: self.mirror.axis,
            at: if self.mirror.axis.is_some() {
                f(&self.mirror.at)?
            } else {
                f(&self.mirror.at).or_else(|_| f(&self.blend))?
            },
        };
        Ok(Feature {
            name: self.name.clone(),
            off: self.off,
            op: self.op,
            blend: f(&self.blend)?,
            body: self.body.map(f)?,
            pattern,
            mirror,
            place: match &self.place {
                Some(p) => Some(Place {
                    shift: [f(&p.shift[0])?, f(&p.shift[1])?, f(&p.shift[2])?],
                    axis: p.axis,
                    angle: f(&p.angle)?,
                }),
                None => None,
            },
        })
    }
}

impl Feature<Num> {
    fn plain(name: &str, op: Op, body: Body<Num>) -> Self {
        Feature {
            name: name.to_string(),
            off: false,
            op,
            blend: Num::of(0.0),
            body,
            pattern: Pattern::None,
            mirror: Mirror {
                axis: None,
                at: Num::of(0.0),
            },
            place: None,
        }
    }

    /// A block lying on the bed.
    pub fn block(name: &str, w: f32, d: f32, h: f32) -> Self {
        Feature::plain(
            name,
            Op::Add,
            Body::Extrude {
                plane: Plane::Top,
                offset: Num::of(0.0),
                height: Num::of(h),
                centred: false,
                edge: Edge::Sharp,
                edge_size: Num::of(1.0),
                edge_far: true,
                edge_near: false,
                taper: None,
                sketch: vec![Shape2 {
                    hole: false,
                    kind: Kind2::Rect {
                        x: Num::of(0.0),
                        y: Num::of(0.0),
                        w: Num::of(w),
                        h: Num::of(d),
                        r: Num::of(0.0),
                    },
                }],
            },
        )
    }

    /// A standing cylinder.
    pub fn cylinder(name: &str, d: f32, h: f32) -> Self {
        let mut f = Feature::block(name, d, d, h);
        if let Body::Extrude { sketch, .. } = &mut f.body {
            sketch[0].kind = Kind2::Circle {
                x: Num::of(0.0),
                y: Num::of(0.0),
                d: Num::of(d),
            };
        }
        f
    }

    /// A hole straight down through the part.
    pub fn hole(name: &str, x: f32, y: f32, d: f32) -> Self {
        Feature::plain(
            name,
            Op::Cut,
            Body::Hole {
                axis: Axis::Z,
                at: [Num::of(x), Num::of(y)],
                diameter: Num::of(d),
                depth: Num::of(0.0),
                flip: false,
                head: Head::Plain,
                head_diameter: Num::of(d * 2.0),
                head_depth: Num::of(d * 0.6),
            },
        )
    }

    /// A profile turned around the upright axis: a simple knob to start
    /// from.
    pub fn turned(name: &str, d: f32, h: f32) -> Self {
        Feature::plain(
            name,
            Op::Add,
            Body::Revolve {
                axis: Axis::Z,
                at: [Num::of(0.0), Num::of(0.0)],
                sketch: vec![Shape2 {
                    hole: false,
                    kind: Kind2::Rect {
                        x: Num::of(d / 4.0),
                        y: Num::of(h / 2.0),
                        w: Num::of(d / 2.0),
                        h: Num::of(h),
                        r: Num::of(0.0),
                    },
                }],
            },
        )
    }

    pub fn ball(name: &str, d: f32) -> Self {
        Feature::plain(
            name,
            Op::Add,
            Body::Sphere {
                at: [Num::of(0.0), Num::of(0.0), Num::of(d / 2.0)],
                diameter: Num::of(d),
            },
        )
    }

    pub fn shell(name: &str, wall: f32) -> Self {
        Feature::plain(
            name,
            Op::Cut,
            Body::Shell {
                wall: Num::of(wall),
                open: Open::Top,
            },
        )
    }
}

/// Clearance hole, head diameter and head height of common metric screws
/// (cap screws; a little room added so printed holes fit).
pub const SCREWS: [(&str, f32, f32, f32); 7] = [
    ("M2", 2.4, 4.4, 2.2),
    ("M2.5", 2.9, 5.2, 2.7),
    ("M3", 3.4, 6.2, 3.2),
    ("M4", 4.5, 7.8, 4.2),
    ("M5", 5.5, 9.4, 5.2),
    ("M6", 6.6, 11.0, 6.2),
    ("M8", 8.8, 14.2, 8.2),
];

/// How a screw sits in a printed hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrewUse {
    /// The screw slides through; a nut or another part holds it.
    Through,
    /// The screw cuts its own thread in the plastic.
    Bites,
    /// A brass threaded insert is melted in with a soldering iron.
    Insert,
}

impl ScrewUse {
    pub const ALL: [ScrewUse; 3] = [ScrewUse::Through, ScrewUse::Bites, ScrewUse::Insert];

    pub fn label(self) -> &'static str {
        match self {
            ScrewUse::Through => "slides through",
            ScrewUse::Bites => "bites into the plastic",
            ScrewUse::Insert => "goes in a brass insert",
        }
    }

    /// The hole for screw number `index` of `SCREWS`, in mm. The sizes
    /// for inserts are the common ones; makers differ, so check the
    /// sheet that came with yours.
    pub fn hole(self, index: usize) -> f32 {
        let bites = [1.7, 2.1, 2.6, 3.5, 4.4, 5.3, 7.1];
        let insert = [3.2, 4.0, 4.2, 5.6, 6.4, 8.0, 9.7];
        let index = index.min(SCREWS.len() - 1);
        match self {
            ScrewUse::Through => SCREWS[index].1,
            ScrewUse::Bites => bites[index],
            ScrewUse::Insert => insert[index],
        }
    }
}

/// The model with every formula worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// One per named size: its value, or what is wrong with it.
    pub params: Vec<Result<f32, String>>,
    /// One per feature.
    pub features: Vec<Result<Feature<f32>, String>>,
    pub env: Env2,
}

/// Wrapper so `Resolved` can be compared (the values, not the map order).
#[derive(Clone, Debug)]
pub struct Env2(pub Env);

impl PartialEq for Env2 {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Model {
    pub fn new(name: &str) -> Self {
        Model {
            name: name.to_string(),
            params: Vec::new(),
            features: Vec::new(),
            beside: Vec::new(),
        }
    }

    /// Work out every formula. Named sizes may use the ones above them.
    pub fn resolve(&self) -> Resolved {
        let mut env = Env::new();
        let mut params = Vec::with_capacity(self.params.len());
        for (i, p) in self.params.iter().enumerate() {
            let value = if let Some(problem) = name_problem(&p.name) {
                Err(problem)
            } else if self.params[..i].iter().any(|q| q.name == p.name) {
                Err(format!("\"{}\" is used twice", p.name))
            } else {
                eval(&p.value.0, &env)
            };
            if let Ok(v) = value {
                env.set(&p.name, v);
            }
            params.push(value.map(|v| v as f32));
        }
        let features = self
            .features
            .iter()
            .map(|feature| feature.map(&mut |n: &Num| eval(&n.0, &env).map(|v| v as f32)))
            .collect();
        Resolved {
            params,
            features,
            env: Env2(env),
        }
    }

    /// A name for a new named size that is not taken yet.
    pub fn free_param_name(&self, base: &str) -> String {
        if !self.params.iter().any(|p| p.name == base) {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base}{i}"))
            .find(|name| !self.params.iter().any(|p| &p.name == name))
            .expect("some number is free")
    }

    /// A small wall bracket that uses every kind of feature: the part
    /// shown when starting a new design from the example.
    pub fn example() -> Self {
        let n = |s: &str| Num::from(s);
        let mut model = Model::new("bracket");
        for (name, value) in [
            ("width", "60"),
            ("depth", "40"),
            ("thick", "5"),
            ("height", "36"),
            ("screw", "4.5"),
        ] {
            model.params.push(Param {
                name: name.into(),
                value: n(value),
            });
        }

        let mut base = Feature::block("Base plate", 60.0, 40.0, 5.0);
        base.body = Body::Extrude {
            plane: Plane::Top,
            offset: n("0"),
            height: n("thick"),
            centred: false,
            edge: Edge::Round,
            edge_size: n("1.2"),
            edge_far: true,
            edge_near: false,
            taper: None,
            sketch: vec![Shape2 {
                hole: false,
                kind: Kind2::Rect {
                    x: n("0"),
                    y: n("0"),
                    w: n("width"),
                    h: n("depth"),
                    r: n("6"),
                },
            }],
        };
        model.features.push(base);

        let mut wall = Feature::block("Back wall", 60.0, 5.0, 36.0);
        wall.blend = n("5");
        wall.body = Body::Extrude {
            plane: Plane::Top,
            offset: n("0"),
            height: n("height"),
            centred: false,
            edge: Edge::Round,
            edge_size: n("1.2"),
            edge_far: true,
            edge_near: false,
            taper: None,
            sketch: vec![Shape2 {
                hole: false,
                kind: Kind2::Rect {
                    x: n("0"),
                    y: n("depth/2 - thick/2"),
                    w: n("width"),
                    h: n("thick"),
                    r: n("0"),
                },
            }],
        };
        model.features.push(wall);

        let mut screws = Feature::hole("Screw holes", 0.0, 0.0, 4.5);
        screws.body = Body::Hole {
            axis: Axis::Z,
            at: [n("width/2 - 10"), n("-depth/2 + 11")],
            diameter: n("screw"),
            depth: n("0"),
            flip: false,
            head: Head::Countersink,
            head_diameter: n("2*screw"),
            head_depth: n("2"),
        };
        screws.mirror = Mirror {
            axis: Some(Axis::X),
            at: n("0"),
        };
        model.features.push(screws);

        let mut slot = Feature::block("Hanging slot", 1.0, 1.0, 1.0);
        slot.op = Op::Cut;
        slot.body = Body::Extrude {
            plane: Plane::Front,
            offset: n("depth/2 - thick - 1"),
            height: n("thick + 2"),
            centred: false,
            edge: Edge::Sharp,
            edge_size: n("1"),
            edge_far: true,
            edge_near: false,
            taper: None,
            sketch: vec![Shape2 {
                hole: false,
                kind: Kind2::Slot {
                    x1: n("-12"),
                    y1: n("height - 12"),
                    x2: n("12"),
                    y2: n("height - 12"),
                    w: n("6"),
                },
            }],
        };
        model.features.push(slot);
        model
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_resolves() {
        let model = Model::example();
        let r = model.resolve();
        assert!(r.params.iter().all(Result::is_ok));
        for (f, done) in model.features.iter().zip(&r.features) {
            assert!(done.is_ok(), "{}: {:?}", f.name, done);
        }
        let Body::Hole { at, diameter, .. } = &r.features[2].as_ref().unwrap().body else {
            panic!("the third feature is the hole");
        };
        assert_eq!(*at, [20.0, -9.0]);
        assert_eq!(*diameter, 4.5);
    }

    #[test]
    fn a_wrong_formula_only_breaks_its_own_feature() {
        let mut model = Model::example();
        if let Body::Extrude { height, .. } = &mut model.features[1].body {
            *height = Num::from("heigt");
        }
        let r = model.resolve();
        assert!(r.features[0].is_ok());
        assert!(r.features[1].as_ref().unwrap_err().contains("heigt"));
        assert!(r.features[2].is_ok());
    }

    #[test]
    fn named_sizes_use_the_ones_above_them() {
        let mut model = Model::new("t");
        model.params.push(Param {
            name: "a".into(),
            value: Num::from("b + 1"),
        });
        model.params.push(Param {
            name: "b".into(),
            value: Num::from("4"),
        });
        model.params.push(Param {
            name: "c".into(),
            value: Num::from("b * 2"),
        });
        model.params.push(Param {
            name: "b".into(),
            value: Num::from("5"),
        });
        let r = model.resolve();
        assert!(r.params[0].is_err());
        assert_eq!(r.params[1], Ok(4.0));
        assert_eq!(r.params[2], Ok(8.0));
        assert!(r.params[3].as_ref().unwrap_err().contains("twice"));
    }

    #[test]
    fn stored_in_gcode_and_read_back() {
        let model = Model::example();
        let gcode = format!("G28\nG1 X1 Y1\n{}", embed(&model));
        assert!(gcode.lines().all(|l| l.len() < 200));
        assert_eq!(extract(gcode.as_bytes()), Some(model));
        assert_eq!(strip(&gcode), "G28\nG1 X1 Y1\n");
        assert_eq!(extract(b"G28\n"), None);
    }

    #[test]
    fn numbers_are_written_short() {
        assert_eq!(Num::of(5.0).0, "5");
        assert_eq!(Num::of(2.5).0, "2.5");
        assert_eq!(Num::of(1.0 / 3.0).0, "0.33");
        assert_eq!(Num::of(-0.0).0, "-0");
    }
}

#[cfg(test)]
mod screw_tests {
    use super::*;

    #[test]
    fn a_hole_for_a_screw_is_smaller_to_bite_and_larger_for_an_insert() {
        for (i, (name, clear, _, _)) in SCREWS.iter().enumerate() {
            let thread: f32 = name[1..].parse().unwrap();
            assert_eq!(ScrewUse::Through.hole(i), *clear);
            assert!(*clear > thread, "{name} slides through");
            let bites = ScrewUse::Bites.hole(i);
            assert!(bites < thread && bites > thread * 0.8, "{name} bites");
            assert!(ScrewUse::Insert.hole(i) > thread * 1.15, "{name} insert");
        }
    }
}
