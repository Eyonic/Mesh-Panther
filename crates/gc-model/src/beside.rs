//! Things shown beside the part to see whether they fit together: a
//! bought part (a servo, a rail, a nut) or another design. They are
//! never printed and never saved to an STL; they are only there to look
//! at and to be checked for clashes with the part.

use serde::{Deserialize, Serialize};

use crate::{eval, Axis, Body, Edge, Env, Feature, Kind2, Model, Num, Op, Plane, Shape2};

/// A bought part with its usual sizes. These are catalogue sizes: makers
/// differ by tenths of a millimetre, so measure before trusting a tight
/// fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bought {
    ServoMg996r,
    ServoSg90,
    Rail9,
    Carriage9,
    Rail12,
    Carriage12,
    Extrusion2020,
    NutM3,
    NutM4,
    NutM5,
    ScrewM3,
    ScrewM4,
    ScrewM5,
    Bearing608,
}

impl Bought {
    pub const ALL: [Bought; 14] = [
        Bought::ServoMg996r,
        Bought::ServoSg90,
        Bought::Rail9,
        Bought::Carriage9,
        Bought::Rail12,
        Bought::Carriage12,
        Bought::Extrusion2020,
        Bought::NutM3,
        Bought::NutM4,
        Bought::NutM5,
        Bought::ScrewM3,
        Bought::ScrewM4,
        Bought::ScrewM5,
        Bought::Bearing608,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Bought::ServoMg996r => "Servo, standard size (MG996R)",
            Bought::ServoSg90 => "Servo, small (SG90)",
            Bought::Rail9 => "Linear rail, 9 mm wide",
            Bought::Carriage9 => "Carriage of a 9 mm rail",
            Bought::Rail12 => "Linear rail, 12 mm wide",
            Bought::Carriage12 => "Carriage of a 12 mm rail",
            Bought::Extrusion2020 => "Aluminium profile 20 x 20",
            Bought::NutM3 => "Nut M3",
            Bought::NutM4 => "Nut M4",
            Bought::NutM5 => "Nut M5",
            Bought::ScrewM3 => "Screw M3",
            Bought::ScrewM4 => "Screw M4",
            Bought::ScrewM5 => "Screw M5",
            Bought::Bearing608 => "Ball bearing 608 (22 x 8 x 7)",
        }
    }

    /// Where its own zero point is, so it can be put in place by numbers.
    pub fn zero(self) -> &'static str {
        match self {
            Bought::ServoMg996r | Bought::ServoSg90 => {
                "Zero is on the line of the shaft, at the underside of the two lugs; the shaft points up and the body runs to the left"
            }
            Bought::Rail9 | Bought::Rail12 | Bought::Extrusion2020 => {
                "Zero is in the middle of its length, at its underside; it runs left to right"
            }
            Bought::Carriage9 | Bought::Carriage12 => {
                "Zero is in its middle, at the underside of the rail it rides on"
            }
            Bought::NutM3 | Bought::NutM4 | Bought::NutM5 | Bought::Bearing608 => {
                "Zero is in the middle of its hole, at its underside"
            }
            Bought::ScrewM3 | Bought::ScrewM4 | Bought::ScrewM5 => {
                "Zero is right under the head; the thread points down"
            }
        }
    }

    /// The length that can be chosen, with its usual value, for the
    /// parts that come in lengths.
    pub fn length(self) -> Option<f32> {
        match self {
            Bought::Rail9 | Bought::Rail12 | Bought::Extrusion2020 => Some(100.0),
            Bought::ScrewM3 => Some(10.0),
            Bought::ScrewM4 => Some(12.0),
            Bought::ScrewM5 => Some(16.0),
            _ => None,
        }
    }

    /// The part as a design of its own.
    pub fn model(self, length: f32) -> Model {
        let mut m = Model::new(self.label());
        let length = length.max(1.0);
        let f = &mut m.features;
        match self {
            Bought::ServoMg996r => {
                f.push(pulled("Body", Op::Add, -27.6, 37.7, vec![rect(-10.15, 0.0, 40.7, 19.7, 1.0)]));
                f.push(pulled("Lugs", Op::Add, 0.0, 2.5, vec![rect(-10.15, 0.0, 54.5, 19.7, 1.0)]));
                f.push(pulled("Collar", Op::Add, 10.1, 1.9, vec![circle(0.0, 0.0, 13.0)]));
                f.push(pulled("Shaft", Op::Add, 12.0, 3.3, vec![circle(0.0, 0.0, 5.96)]));
            }
            Bought::ServoSg90 => {
                f.push(pulled("Body", Op::Add, -15.9, 22.7, vec![rect(-5.35, 0.0, 22.5, 12.2, 0.5)]));
                f.push(pulled("Lugs", Op::Add, 0.0, 2.5, vec![rect(-5.35, 0.0, 32.3, 12.2, 0.5)]));
                f.push(pulled("Collar", Op::Add, 6.8, 4.0, vec![circle(0.0, 0.0, 11.8)]));
                f.push(pulled("Shaft", Op::Add, 10.8, 3.1, vec![circle(0.0, 0.0, 4.8)]));
            }
            Bought::Rail9 => f.push(pulled("Rail", Op::Add, 0.0, 6.5, vec![rect(0.0, 0.0, length, 9.0, 0.0)])),
            Bought::Carriage9 => {
                f.push(pulled("Block", Op::Add, 2.0, 8.0, vec![rect(0.0, 0.0, 28.9, 20.0, 0.5)]));
                f.push(pulled("Room for the rail", Op::Cut, 0.0, 6.6, vec![rect(0.0, 0.0, 40.0, 9.2, 0.0)]));
            }
            Bought::Rail12 => f.push(pulled("Rail", Op::Add, 0.0, 8.0, vec![rect(0.0, 0.0, length, 12.0, 0.0)])),
            Bought::Carriage12 => {
                f.push(pulled("Block", Op::Add, 3.0, 10.0, vec![rect(0.0, 0.0, 34.7, 27.0, 0.5)]));
                f.push(pulled("Room for the rail", Op::Cut, 0.0, 8.1, vec![rect(0.0, 0.0, 45.0, 12.2, 0.0)]));
            }
            Bought::Extrusion2020 => {
                f.push(pulled("Profile", Op::Add, 0.0, 20.0, vec![rect(0.0, 0.0, length, 20.0, 0.0)]));
                f.push(pulled(
                    "Grooves at the sides",
                    Op::Cut,
                    6.9,
                    6.2,
                    vec![rect(0.0, 8.5, length + 2.0, 6.0, 0.0), rect(0.0, -8.5, length + 2.0, 6.0, 0.0)],
                ));
                f.push(pulled("Groove on top", Op::Cut, 14.0, 7.0, vec![rect(0.0, 0.0, length + 2.0, 6.2, 0.0)]));
                f.push(pulled("Groove underneath", Op::Cut, -1.0, 7.0, vec![rect(0.0, 0.0, length + 2.0, 6.2, 0.0)]));
            }
            Bought::NutM3 | Bought::NutM4 | Bought::NutM5 => {
                let (flats, height, hole) = match self {
                    Bought::NutM3 => (5.5, 2.4, 3.0),
                    Bought::NutM4 => (7.0, 3.2, 4.0),
                    _ => (8.0, 4.7, 5.0),
                };
                f.push(pulled(
                    "Nut",
                    Op::Add,
                    0.0,
                    height,
                    vec![Kind2::Ngon { x: Num::of(0.0), y: Num::of(0.0), d: Num::of(flats), sides: 6 }],
                ));
                f.push(Feature::hole("Thread", 0.0, 0.0, hole));
            }
            Bought::ScrewM3 | Bought::ScrewM4 | Bought::ScrewM5 => {
                let (thread, head, head_height) = match self {
                    Bought::ScrewM3 => (3.0, 5.5, 3.0),
                    Bought::ScrewM4 => (4.0, 7.0, 4.0),
                    _ => (5.0, 8.5, 5.0),
                };
                f.push(pulled("Head", Op::Add, 0.0, head_height, vec![circle(0.0, 0.0, head)]));
                f.push(pulled("Thread", Op::Add, -length, length + 0.1, vec![circle(0.0, 0.0, thread)]));
            }
            Bought::Bearing608 => {
                f.push(pulled("Bearing", Op::Add, 0.0, 7.0, vec![circle(0.0, 0.0, 22.0)]));
                f.push(Feature::hole("Bore", 0.0, 0.0, 8.0));
            }
        }
        m
    }
}

fn pulled(name: &str, op: Op, from: f32, height: f32, sketch: Vec<Kind2<Num>>) -> Feature<Num> {
    let mut f = Feature::block(name, 1.0, 1.0, 1.0);
    f.op = op;
    f.body = Body::Extrude {
        plane: Plane::Top,
        offset: Num::of(from),
        height: Num::of(height),
        centred: false,
        edge: Edge::Sharp,
        edge_size: Num::of(1.0),
        edge_far: true,
        edge_near: false,
        taper: None,
        sketch: sketch.into_iter().map(|kind| Shape2 { hole: false, kind }).collect(),
    };
    f
}

fn rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Kind2<Num> {
    Kind2::Rect { x: Num::of(x), y: Num::of(y), w: Num::of(w), h: Num::of(h), r: Num::of(r) }
}

fn circle(x: f32, y: f32, d: f32) -> Kind2<Num> {
    Kind2::Circle { x: Num::of(x), y: Num::of(y), d: Num::of(d) }
}

/// What is shown beside the part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Bought { kind: Bought, length: Num },
    /// Another design, kept as a copy inside this one.
    Part(Box<Model>),
}

/// One thing shown beside the part, and where: first turned around its
/// own zero point, then moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    pub name: String,
    #[serde(default)]
    pub off: bool,
    pub what: What,
    pub shift: [Num; 3],
    pub axis: Axis,
    pub angle: Num,
    /// It is meant to sit inside the part (a pressed-in nut, a shaft in
    /// a tight socket): an overlap is not reported.
    #[serde(default)]
    pub may_touch: bool,
}

/// A thing beside the part with its formulas worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub model: Model,
    pub shift: [f32; 3],
    pub axis: Axis,
    pub angle: f32,
}

impl Beside {
    pub fn bought(kind: Bought) -> Self {
        Beside {
            name: kind.label().to_string(),
            off: false,
            what: What::Bought { kind, length: Num::of(kind.length().unwrap_or(0.0)) },
            shift: [Num::of(0.0), Num::of(0.0), Num::of(0.0)],
            axis: Axis::Z,
            angle: Num::of(0.0),
            may_touch: false,
        }
    }

    pub fn part(model: Model) -> Self {
        let mut model = model;
        // One level is enough: what was shown beside the other design
        // does not come along.
        model.beside.clear();
        Beside {
            name: model.name.clone(),
            off: false,
            what: What::Part(Box::new(model)),
            shift: [Num::of(0.0), Num::of(0.0), Num::of(0.0)],
            axis: Axis::Z,
            angle: Num::of(0.0),
            may_touch: false,
        }
    }

    /// Work out its formulas with the named sizes of the part it stands
    /// beside.
    pub fn placed(&self, env: &Env) -> Result<Placed, String> {
        let number = |n: &Num| eval(&n.0, env).map(|v| v as f32);
        let model = match &self.what {
            What::Bought { kind, length } => {
                let length = if kind.length().is_some() { number(length)? } else { 0.0 };
                if kind.length().is_some() && length <= 0.0 {
                    return Err("The length must be above zero".into());
                }
                kind.model(length)
            }
            What::Part(model) => (**model).clone(),
        };
        Ok(Placed {
            model,
            shift: [number(&self.shift[0])?, number(&self.shift[1])?, number(&self.shift[2])?],
            axis: self.axis,
            angle: number(&self.angle)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bought_part_has_a_shape_and_reads_back() {
        for kind in Bought::ALL {
            let beside = Beside::bought(kind);
            let placed = beside.placed(&Env::new()).unwrap();
            assert!(!placed.model.features.is_empty(), "{}", kind.label());
            let text = serde_json::to_string(&beside).unwrap();
            assert_eq!(serde_json::from_str::<Beside>(&text).unwrap(), beside);
        }
    }

    #[test]
    fn a_place_can_use_the_named_sizes_of_the_part() {
        let mut env = Env::new();
        env.set("gap", 12.5);
        let mut beside = Beside::bought(Bought::Rail9);
        beside.shift[0] = Num::from("gap * 2");
        let placed = beside.placed(&env).unwrap();
        assert_eq!(placed.shift, [25.0, 0.0, 0.0]);
        beside.shift[0] = Num::from("nothing");
        assert!(beside.placed(&env).is_err());
    }

    #[test]
    fn an_old_design_without_things_beside_it_still_opens() {
        let mut value = serde_json::to_value(Model::example()).unwrap();
        value.as_object_mut().unwrap().remove("beside");
        let model: Model = serde_json::from_value(value).unwrap();
        assert!(model.beside.is_empty());
    }
}
