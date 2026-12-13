//! Example parts that show what the steps can do. They are also the
//! parts the kernel is tried on: each uses several kinds of step at once.

use crate::{
    Axis, Body, Edge, Feature, Head, Kind2, Mirror, Model, Num, Op, Open, Param, Pattern, Plane,
    Shape2,
};

fn n(s: &str) -> Num {
    Num::from(s)
}

fn figure(kind: Kind2<Num>) -> Shape2<Num> {
    Shape2 { hole: false, kind }
}

/// A drawing pulled out, sharp-edged, one way.
fn pulled(
    name: &str,
    op: Op,
    plane: Plane,
    offset: &str,
    height: &str,
    sketch: Vec<Shape2<Num>>,
) -> Feature<Num> {
    let mut f = Feature::block(name, 1.0, 1.0, 1.0);
    f.op = op;
    f.body = Body::Extrude {
        plane,
        offset: n(offset),
        height: n(height),
        centred: false,
        edge: Edge::Sharp,
        edge_size: n("1"),
        edge_far: true,
        edge_near: false,
        taper: None,
        sketch,
    };
    f
}

fn edges(f: &mut Feature<Num>, kind: Edge, size: &str, far: bool, near: bool) {
    if let Body::Extrude {
        edge,
        edge_size,
        edge_far,
        edge_near,
        ..
    } = &mut f.body
    {
        (*edge, *edge_size, *edge_far, *edge_near) = (kind, n(size), far, near);
    }
}

fn sizes(model: &mut Model, list: &[(&str, &str)]) {
    for (name, value) in list {
        model.params.push(Param {
            name: (*name).into(),
            value: n(value),
        });
    }
}

/// A knob with finger flutes, a hole for the shaft and a pocket for a nut.
pub fn knob() -> Model {
    let mut model = Model::new("knob");
    sizes(
        &mut model,
        &[("size", "34"), ("height", "16"), ("shaft", "4.3"), ("nut", "7.2")],
    );
    let mut body = pulled(
        "Body",
        Op::Add,
        Plane::Top,
        "0",
        "height",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("size"),
        })],
    );
    edges(&mut body, Edge::Round, "2.5", true, false);
    model.features.push(body);

    let mut flutes = pulled(
        "Finger flutes",
        Op::Cut,
        Plane::Top,
        "3",
        "height",
        vec![figure(Kind2::Circle {
            x: n("size/2 + 1.5"),
            y: n("0"),
            d: n("7"),
        })],
    );
    flutes.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        count: 10,
        angle: n("360"),
    };
    flutes.blend = n("0.8");
    model.features.push(flutes);

    let mut collar = pulled(
        "Collar",
        Op::Add,
        Plane::Top,
        "-6",
        "6",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("14"),
        })],
    );
    collar.blend = n("2");
    model.features.push(collar);

    let mut shaft = Feature::hole("Shaft hole", 0.0, 0.0, 4.3);
    if let Body::Hole { diameter, .. } = &mut shaft.body {
        *diameter = n("shaft");
    }
    model.features.push(shaft);

    model.features.push(pulled(
        "Nut pocket",
        Op::Cut,
        Plane::Top,
        "height - 4",
        "5",
        vec![figure(Kind2::Ngon {
            x: n("0"),
            y: n("0"),
            d: n("nut"),
            sides: 6,
        })],
    ));
    model
}

/// A phone stand: one side drawing pulled out, with a cable slot.
pub fn phone_stand() -> Model {
    let mut model = Model::new("phone stand");
    sizes(&mut model, &[("width", "70"), ("cable", "14")]);
    // Seen from the side: a foot, a lip in front and a leaning back.
    let side = vec![
        [-45.0, 0.0],
        [45.0, 0.0],
        [45.0, 6.0],
        [14.0, 6.0],
        [-6.0, 78.0],
        [-12.0, 78.0],
        [5.0, 14.0],
        [-30.0, 14.0],
        [-31.0, 22.0],
        [-37.0, 22.0],
        [-38.0, 6.0],
        [-45.0, 6.0],
    ];
    let mut stand = pulled(
        "Side drawing",
        Op::Add,
        Plane::Side,
        "0",
        "width",
        vec![figure(Kind2::Poly { points: side })],
    );
    if let Body::Extrude { centred, .. } = &mut stand.body {
        *centred = true;
    }
    edges(&mut stand, Edge::Round, "2", true, true);
    model.features.push(stand);

    model.features.push(pulled(
        "Cable slot",
        Op::Cut,
        Plane::Top,
        "5",
        "30",
        vec![figure(Kind2::Slot {
            x1: n("0"),
            y1: n("-60"),
            x2: n("0"),
            y2: n("-28"),
            w: n("cable"),
        })],
    ));

    let mut window = pulled(
        "Window in the back",
        Op::Cut,
        Plane::Front,
        "-20",
        "60",
        vec![figure(Kind2::Rect {
            x: n("0"),
            y: n("48"),
            w: n("width - 28"),
            h: n("30"),
            r: n("6"),
        })],
    );
    window.blend = n("1");
    model.features.push(window);
    model
}

/// A vase: a wavy profile turned round and hollowed out.
pub fn vase() -> Model {
    let mut model = Model::new("vase");
    sizes(&mut model, &[("wall", "1.6")]);
    let mut profile = vec![[0.0, 0.0]];
    for i in 0..=88 {
        let t = i as f32 / 88.0;
        let radius = 22.0 + 12.0 * (t * 3.4 - 0.4).sin() - 9.0 * t * t + 2.0 * (t * 21.0).sin();
        profile.push([radius, t * 110.0]);
    }
    profile.push([0.0, 110.0]);
    let mut body = Feature::turned("Profile", 40.0, 110.0);
    body.body = Body::Revolve {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        sketch: vec![figure(Kind2::Poly { points: profile })],
    };
    model.features.push(body);
    let mut hollow = Feature::shell("Hollow", 1.6);
    hollow.body = Body::Shell {
        wall: n("wall"),
        open: Open::Top,
    };
    model.features.push(hollow);
    model
}

/// A box for electronics: hollow, with screw posts, air slots and a
/// cable hole.
pub fn project_box() -> Model {
    let mut model = Model::new("project box");
    sizes(
        &mut model,
        &[
            ("length", "90"),
            ("width", "60"),
            ("height", "32"),
            ("wall", "2"),
            ("post", "8"),
        ],
    );
    let mut shell = pulled(
        "Outside",
        Op::Add,
        Plane::Top,
        "0",
        "height",
        vec![figure(Kind2::Rect {
            x: n("0"),
            y: n("0"),
            w: n("length"),
            h: n("width"),
            r: n("8"),
        })],
    );
    edges(&mut shell, Edge::Round, "2", false, true);
    model.features.push(shell);

    let mut hollow = Feature::shell("Hollow", 2.0);
    hollow.body = Body::Shell {
        wall: n("wall"),
        open: Open::Top,
    };
    model.features.push(hollow);

    let mut posts = pulled(
        "Screw posts",
        Op::Add,
        Plane::Top,
        "wall - 0.5",
        "height - wall - 3",
        vec![figure(Kind2::Circle {
            x: n("length/2 - wall - post/2"),
            y: n("width/2 - wall - post/2"),
            d: n("post"),
        })],
    );
    posts.pattern = Pattern::Line {
        step: [n("0"), n("-(width - 2*wall - post)"), n("0")],
        count: 2,
    };
    posts.mirror = Mirror {
        axis: Some(Axis::X),
        at: n("0"),
    };
    posts.blend = n("1.5");
    model.features.push(posts);

    let mut holes = Feature::hole("Post holes", 0.0, 0.0, 2.8);
    holes.body = Body::Hole {
        axis: Axis::Z,
        at: [n("length/2 - wall - post/2"), n("width/2 - wall - post/2")],
        diameter: n("2.8"),
        depth: n("12"),
        flip: false,
        head: Head::Plain,
        head_diameter: n("5"),
        head_depth: n("2"),
    };
    holes.pattern = Pattern::Line {
        step: [n("0"), n("-(width - 2*wall - post)"), n("0")],
        count: 2,
    };
    holes.mirror = Mirror {
        axis: Some(Axis::X),
        at: n("0"),
    };
    model.features.push(holes);

    let mut slots = pulled(
        "Air slots",
        Op::Cut,
        Plane::Front,
        "-width/2 - 1",
        "wall + 2",
        vec![figure(Kind2::Slot {
            x1: n("-24"),
            y1: n("10"),
            x2: n("-24"),
            y2: n("height - 9"),
            w: n("3"),
        })],
    );
    slots.pattern = Pattern::Line {
        step: [n("8"), n("0"), n("0")],
        count: 7,
    };
    model.features.push(slots);

    let mut cable = Feature::hole("Cable hole", 0.0, 0.0, 7.0);
    cable.body = Body::Hole {
        axis: Axis::X,
        at: [n("0"), n("height/2")],
        diameter: n("7"),
        depth: n("wall + 6"),
        flip: false,
        head: Head::Plain,
        head_diameter: n("9"),
        head_depth: n("1"),
    };
    model.features.push(cable);
    model
}

/// A gear: teeth as copies in a ring, a hub, a bore with a flat and
/// holes to make it lighter.
pub fn gear() -> Model {
    let mut model = Model::new("gear");
    sizes(
        &mut model,
        &[("teeth", "20"), ("module", "2.5"), ("thick", "8"), ("bore", "8")],
    );
    let mut wheel = pulled(
        "Wheel",
        Op::Add,
        Plane::Top,
        "0",
        "thick",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("module*teeth - 2.2*module"),
        })],
    );
    edges(&mut wheel, Edge::Chamfer, "0.6", true, true);
    model.features.push(wheel);

    // One tooth, drawn at the top of the wheel, narrower at its tip.
    let (root, pitch, tip) = (22.0, 25.0, 27.5);
    let tooth = vec![
        [-2.9, root - 1.0],
        [2.9, root - 1.0],
        [2.5, root + 0.6],
        [1.9, pitch],
        [1.0, tip],
        [-1.0, tip],
        [-1.9, pitch],
        [-2.5, root + 0.6],
    ];
    let mut teeth = pulled(
        "Teeth",
        Op::Add,
        Plane::Top,
        "0",
        "thick",
        vec![figure(Kind2::Poly { points: tooth })],
    );
    edges(&mut teeth, Edge::Chamfer, "0.6", true, true);
    teeth.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        count: 20,
        angle: n("360"),
    };
    model.features.push(teeth);

    let mut hub = pulled(
        "Hub",
        Op::Add,
        Plane::Top,
        "0",
        "thick + 5",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("bore + 10"),
        })],
    );
    hub.blend = n("2");
    edges(&mut hub, Edge::Chamfer, "0.8", true, false);
    model.features.push(hub);

    // The bore is round with one flat side, so the shaft cannot slip.
    model.features.push(pulled(
        "Bore with a flat",
        Op::Cut,
        Plane::Top,
        "-1",
        "thick + 7",
        vec![
            figure(Kind2::Circle {
                x: n("0"),
                y: n("0"),
                d: n("bore"),
            }),
            Shape2 {
                hole: true,
                kind: Kind2::Rect {
                    x: n("0"),
                    y: n("bore/2 + 1.2"),
                    w: n("bore"),
                    h: n("4"),
                    r: n("0"),
                },
            },
        ],
    ));

    let mut windows = pulled(
        "Lightening holes",
        Op::Cut,
        Plane::Top,
        "-1",
        "thick + 2",
        vec![figure(Kind2::Circle {
            x: n("14.5"),
            y: n("0"),
            d: n("7.5"),
        })],
    );
    windows.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        count: 6,
        angle: n("360"),
    };
    windows.blend = n("0.6");
    model.features.push(windows);
    model
}

/// A pen holder with a honeycomb wall: three rows of hexagons cut
/// through, each row copied round.
pub fn pen_holder() -> Model {
    let mut model = Model::new("pen holder");
    sizes(&mut model, &[("size", "70"), ("height", "95"), ("wall", "2.4")]);
    let mut cup = pulled(
        "Cup",
        Op::Add,
        Plane::Top,
        "0",
        "height",
        vec![figure(Kind2::Ngon {
            x: n("0"),
            y: n("0"),
            d: n("size"),
            sides: 12,
        })],
    );
    edges(&mut cup, Edge::Round, "3", false, true);
    model.features.push(cup);
    let mut hollow = Feature::shell("Hollow", 2.4);
    hollow.body = Body::Shell {
        wall: n("wall"),
        open: Open::Top,
    };
    model.features.push(hollow);
    for (row, (z, turn)) in [(22.0, 0.0), (40.0, 15.0), (58.0, 0.0), (76.0, 15.0)]
        .into_iter()
        .enumerate()
    {
        let mut cut = pulled(
            &format!("Honeycomb row {}", row + 1),
            Op::Cut,
            Plane::Front,
            "0",
            "size",
            vec![figure(Kind2::Ngon {
                x: n("0"),
                y: Num::of(z),
                d: n("14"),
                sides: 6,
            })],
        );
        cut.pattern = Pattern::Ring {
            axis: Axis::Z,
            at: [n("0"), n("0")],
            count: 12,
            angle: n("360"),
        };
        if turn != 0.0 {
            cut.place = Some(crate::Place {
                shift: [n("0"), n("0"), n("0")],
                axis: Axis::Z,
                angle: Num::of(turn),
            });
        }
        model.features.push(cut);
    }
    model
}

/// A fan wheel: leaning blades copied round a hub, on a disc.
pub fn fan_wheel() -> Model {
    let mut model = Model::new("fan wheel");
    sizes(&mut model, &[("size", "80"), ("blades", "9"), ("shaft", "5")]);
    let mut disc = pulled(
        "Disc",
        Op::Add,
        Plane::Top,
        "0",
        "2.4",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("size"),
        })],
    );
    edges(&mut disc, Edge::Chamfer, "0.8", false, true);
    model.features.push(disc);

    // A curved blade as a free outline, seen from above.
    let mut blade = Vec::new();
    let steps = 14;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let r = 11.0 + 27.5 * t;
        let a = (t * 55.0f32).to_radians();
        blade.push([r * a.cos(), r * a.sin()]);
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let r = 11.0 + 27.5 * t;
        let a = (t * 55.0 + 9.0 - 5.0 * t).to_radians();
        blade.push([r * a.cos(), r * a.sin()]);
    }
    let mut blades = pulled(
        "Blades",
        Op::Add,
        Plane::Top,
        "1",
        "22",
        vec![figure(Kind2::Poly { points: blade })],
    );
    if let Body::Extrude { taper, .. } = &mut blades.body {
        *taper = Some(n("1.5"));
    }
    blades.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        count: 9,
        angle: n("360"),
    };
    blades.blend = n("1.2");
    model.features.push(blades);

    let mut hub = pulled(
        "Hub",
        Op::Add,
        Plane::Top,
        "0",
        "26",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("26"),
        })],
    );
    if let Body::Extrude { taper, .. } = &mut hub.body {
        *taper = Some(n("8"));
    }
    edges(&mut hub, Edge::Round, "3", true, false);
    hub.blend = n("2");
    model.features.push(hub);

    let mut bore = Feature::hole("Shaft hole", 0.0, 0.0, 5.0);
    if let Body::Hole { diameter, .. } = &mut bore.body {
        *diameter = n("shaft");
    }
    model.features.push(bore);
    model
}

/// A chess rook: a turned profile, a hollow top and battlements.
pub fn rook() -> Model {
    let mut model = Model::new("rook");
    let profile = vec![
        [0.0, 0.0],
        [17.0, 0.0],
        [17.0, 3.0],
        [15.0, 5.0],
        [15.0, 7.0],
        [12.5, 9.5],
        [11.0, 14.0],
        [9.6, 26.0],
        [9.2, 34.0],
        [10.2, 36.0],
        [10.2, 38.0],
        [13.0, 40.5],
        [13.0, 52.0],
        [0.0, 52.0],
    ];
    let mut body = Feature::turned("Profile", 30.0, 52.0);
    body.body = Body::Revolve {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        sketch: vec![figure(Kind2::Poly { points: profile })],
    };
    model.features.push(body);

    let mut top = pulled(
        "Hollow top",
        Op::Cut,
        Plane::Top,
        "46",
        "8",
        vec![figure(Kind2::Circle {
            x: n("0"),
            y: n("0"),
            d: n("19"),
        })],
    );
    top.blend = n("0.6");
    model.features.push(top);

    let mut gaps = pulled(
        "Battlements",
        Op::Cut,
        Plane::Top,
        "48",
        "6",
        vec![figure(Kind2::Rect {
            x: n("12"),
            y: n("0"),
            w: n("10"),
            h: n("4.4"),
            r: n("0"),
        })],
    );
    gaps.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [n("0"), n("0")],
        count: 6,
        angle: n("360"),
    };
    model.features.push(gaps);

    let mut door = pulled(
        "Door",
        Op::Cut,
        Plane::Front,
        "-18",
        "3.2",
        vec![
            figure(Kind2::Rect {
                x: n("0"),
                y: n("4"),
                w: n("7"),
                h: n("8"),
                r: n("0"),
            }),
            figure(Kind2::Circle {
                x: n("0"),
                y: n("8"),
                d: n("7"),
            }),
        ],
    );
    door.blend = n("0.4");
    model.features.push(door);
    model
}

/// A wall hook: a side drawing with a rounded arm, a ball on the tip and
/// countersunk screw holes.
pub fn wall_hook() -> Model {
    let mut model = Model::new("wall hook");
    sizes(&mut model, &[("width", "26"), ("screw", "4.5")]);
    let mut plate = pulled(
        "Back plate",
        Op::Add,
        Plane::Front,
        "0",
        "5",
        vec![figure(Kind2::Rect {
            x: n("0"),
            y: n("40"),
            w: n("width"),
            h: n("80"),
            r: n("width/2"),
        })],
    );
    edges(&mut plate, Edge::Round, "1.5", false, true);
    model.features.push(plate);

    // The arm, seen from the side: out from the wall and up at the end.
    let arm = vec![
        [0.0, 14.0],
        [-5.0, 12.0],
        [-26.0, 12.0],
        [-34.0, 16.0],
        [-38.0, 24.0],
        [-38.0, 36.0],
        [-31.0, 36.0],
        [-31.0, 26.0],
        [-28.5, 21.5],
        [-24.0, 19.5],
        [-12.0, 19.5],
        [-5.0, 26.0],
        [0.0, 34.0],
    ];
    let mut hook = pulled(
        "Arm",
        Op::Add,
        Plane::Side,
        "0",
        "12",
        vec![figure(Kind2::Poly { points: arm })],
    );
    if let Body::Extrude { centred, .. } = &mut hook.body {
        *centred = true;
    }
    edges(&mut hook, Edge::Round, "3", true, true);
    hook.blend = n("3");
    model.features.push(hook);

    let mut tip = Feature::ball("Ball on the tip", 13.0);
    tip.body = Body::Sphere {
        at: [n("0"), n("-34.5"), n("37")],
        diameter: n("13"),
    };
    tip.blend = n("1.5");
    model.features.push(tip);

    let mut screws = Feature::hole("Screw holes", 0.0, 0.0, 4.5);
    screws.body = Body::Hole {
        axis: Axis::Y,
        at: [n("0"), n("66")],
        diameter: n("screw"),
        depth: n("0"),
        flip: true,
        head: Head::Countersink,
        head_diameter: n("2*screw"),
        head_depth: n("2.2"),
    };
    screws.pattern = Pattern::Line {
        step: [n("0"), n("0"), n("-22")],
        count: 2,
    };
    model.features.push(screws);
    model
}

/// A test piece for a printer and a slicer: two bridges, two leaning
/// faces, a shelf that needs supports, thin walls, pins, small holes
/// and two posts to show stringing.
pub fn print_test() -> Model {
    let mut model = Model::new("print test");
    sizes(&mut model, &[("deep", "8"), ("base", "2")]);
    model.features.push(pulled(
        "Base",
        Op::Add,
        Plane::Top,
        "0",
        "base",
        vec![figure(Kind2::Rect {
            x: n("0"),
            y: n("0"),
            w: n("80"),
            h: n("50"),
            r: n("3"),
        })],
    ));
    // Seen from the front: three legs under one beam, 20 and 36 mm apart.
    let bridges = vec![
        [-38.0, 1.0],
        [-34.0, 1.0],
        [-34.0, 12.0],
        [-14.0, 12.0],
        [-14.0, 1.0],
        [-10.0, 1.0],
        [-10.0, 12.0],
        [26.0, 12.0],
        [26.0, 1.0],
        [30.0, 1.0],
        [30.0, 14.0],
        [-38.0, 14.0],
    ];
    model.features.push(pulled(
        "Bridges 20 and 36",
        Op::Add,
        Plane::Front,
        "13",
        "deep",
        vec![figure(Kind2::Poly { points: bridges })],
    ));
    // A stem that leans out 45 degrees to the left and 55 to the right.
    let leaning = vec![
        [-30.0, 1.0],
        [-24.0, 1.0],
        [-24.0, 5.0],
        [-12.6, 13.0],
        [-38.0, 13.0],
        [-30.0, 5.0],
    ];
    model.features.push(pulled(
        "Leaning 45 and 55",
        Op::Add,
        Plane::Front,
        "-21",
        "deep",
        vec![figure(Kind2::Poly { points: leaning })],
    ));
    // A shelf on a post, hanging free on both sides: this wants supports.
    let shelf = vec![
        [10.0, 1.0],
        [16.0, 1.0],
        [16.0, 10.0],
        [34.0, 10.0],
        [34.0, 13.0],
        [4.0, 13.0],
        [4.0, 10.0],
        [10.0, 10.0],
    ];
    model.features.push(pulled(
        "Shelf on a post",
        Op::Add,
        Plane::Front,
        "-4",
        "deep",
        vec![figure(Kind2::Poly { points: shelf })],
    ));
    for (name, x, w) in [
        ("Wall 0.45", "2", "0.45"),
        ("Wall 0.8", "8", "0.8"),
        ("Wall 1.2", "14", "1.2"),
    ] {
        model.features.push(pulled(
            name,
            Op::Add,
            Plane::Top,
            "1",
            "7",
            vec![figure(Kind2::Rect {
                x: n(x),
                y: n("-17"),
                w: n(w),
                h: n("10"),
                r: n("0"),
            })],
        ));
    }
    for (name, x, d) in [("Pin 2", "21", "2"), ("Pin 3", "27", "3")] {
        model.features.push(pulled(
            name,
            Op::Add,
            Plane::Top,
            "1",
            "9",
            vec![figure(Kind2::Circle {
                x: n(x),
                y: n("-17"),
                d: n(d),
            })],
        ));
    }
    model.features.push(pulled(
        "Posts for strings",
        Op::Add,
        Plane::Top,
        "1",
        "21",
        vec![
            figure(Kind2::Circle {
                x: n("35"),
                y: n("-19"),
                d: n("5"),
            }),
            figure(Kind2::Circle {
                x: n("35"),
                y: n("20"),
                d: n("5"),
            }),
        ],
    ));
    model.features.push(pulled(
        "Holes 2, 3, 4 and a slot",
        Op::Cut,
        Plane::Top,
        "-1",
        "4",
        vec![
            figure(Kind2::Circle {
                x: n("-33"),
                y: n("0"),
                d: n("2"),
            }),
            figure(Kind2::Circle {
                x: n("-27"),
                y: n("0"),
                d: n("3"),
            }),
            figure(Kind2::Circle {
                x: n("-20"),
                y: n("0"),
                d: n("4"),
            }),
            figure(Kind2::Slot {
                x1: n("-13"),
                y1: n("-3"),
                x2: n("-13"),
                y2: n("3"),
                w: n("1"),
            }),
        ],
    ));
    model
}

/// All example parts, simplest first.
/// A plate that carries a servo and a linear rail in line with it. The
/// servo, the rail and its carriage are shown beside the plate, so it is
/// plain to see whether the opening and the slot are where they must be.
pub fn servo_mount() -> Model {
    let mut m = Model::new("servo mount");
    sizes(
        &mut m,
        &[("thick", "4"), ("rail_from", "40"), ("rail_long", "100"), ("servo_room", "41.3")],
    );
    m.features.push(pulled(
        "Plate",
        Op::Add,
        Plane::Top,
        "0",
        "thick",
        vec![figure(Kind2::Rect {
            x: n("rail_from / 2 + rail_long / 2 - 20"),
            y: n("0"),
            w: n("rail_from + rail_long + 50"),
            h: n("40"),
            r: n("3"),
        })],
    ));
    m.features.push(pulled(
        "Opening for the servo",
        Op::Cut,
        Plane::Top,
        "-1",
        "thick + 2",
        vec![figure(Kind2::Rect {
            x: n("-10.15"),
            y: n("0"),
            w: n("servo_room"),
            h: n("20.5"),
            r: n("0.5"),
        })],
    ));
    for (x, y) in [(-34.8, 5.0), (-34.8, -5.0), (14.7, 5.0), (14.7, -5.0)] {
        m.features.push(Feature::hole("Servo screw", x, y, 2.6));
    }
    m.features.push(pulled(
        "Slot for the rail's screws",
        Op::Cut,
        Plane::Top,
        "-1",
        "thick + 2",
        vec![figure(Kind2::Slot {
            x1: n("rail_from + 6"),
            y1: n("0"),
            x2: n("rail_from + rail_long - 6"),
            y2: n("0"),
            w: n("3.4"),
        })],
    ));
    let mut servo = crate::Beside::bought(crate::Bought::ServoMg996r);
    servo.shift[2] = n("thick");
    let mut rail = crate::Beside::bought(crate::Bought::Rail9);
    if let crate::What::Bought { length, .. } = &mut rail.what {
        *length = n("rail_long");
    }
    rail.shift = [n("rail_from + rail_long / 2"), n("0"), n("thick")];
    let mut carriage = crate::Beside::bought(crate::Bought::Carriage9);
    carriage.shift = [n("rail_from + 20"), n("0"), n("thick")];
    m.beside = vec![servo, rail, carriage];
    m
}

pub fn all() -> Vec<Model> {
    vec![
        Model::example(),
        knob(),
        wall_hook(),
        phone_stand(),
        project_box(),
        vase(),
        rook(),
        gear(),
        pen_holder(),
        fan_wheel(),
        print_test(),
        servo_mount(),
    ]
}
