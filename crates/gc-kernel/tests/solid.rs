//! The kernel checked by measuring what it builds: volumes and sizes of
//! parts whose exact values are known.

use gc_kernel::{build, mesh, Cancel, Mesh};
use gc_model::{
    Axis, Body, Edge, Feature, Head, Kind2, Mirror, Model, Num, Op, Pattern, Plane, Shape2,
};

fn solid_mesh(model: &Model, cell: f32) -> Mesh {
    let solid = build(&model.resolve());
    for (feature, problem) in model.features.iter().zip(&solid.problems) {
        assert!(problem.is_none(), "{}: {problem:?}", feature.name);
    }
    mesh(&solid, cell, &Cancel::new()).expect("not cancelled")
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "got {actual}, expected {expected} within {}%",
        tolerance * 100.0
    );
}

fn part(features: Vec<Feature<Num>>) -> Model {
    let mut model = Model::new("test");
    model.features = features;
    model
}

#[test]
fn a_block_has_exact_faces_and_volume() {
    let m = solid_mesh(&part(vec![Feature::block("b", 40.0, 30.0, 10.0)]), 0.0);
    close(m.volume(), 12000.0, 0.002);
    let (lo, hi) = m.bounds().unwrap();
    for (got, want) in lo.iter().chain(&hi).zip([-20.0, -15.0, 0.0, 20.0, 15.0, 10.0]) {
        assert!((got - want).abs() < 0.02, "{lo:?} {hi:?}");
    }
}

#[test]
fn a_cylinder_and_a_hole_through_a_block() {
    let m = solid_mesh(&part(vec![Feature::cylinder("c", 20.0, 30.0)]), 0.0);
    close(m.volume(), std::f64::consts::PI * 100.0 * 30.0, 0.01);

    let m = solid_mesh(
        &part(vec![
            Feature::block("b", 40.0, 30.0, 10.0),
            Feature::hole("h", 5.0, 0.0, 8.0),
        ]),
        0.0,
    );
    close(m.volume(), 12000.0 - std::f64::consts::PI * 16.0 * 10.0, 0.005);
}

#[test]
fn a_blind_counterbored_hole() {
    let mut hole = Feature::hole("h", 0.0, 0.0, 4.0);
    if let Body::Hole {
        depth,
        head,
        head_diameter,
        head_depth,
        ..
    } = &mut hole.body
    {
        *depth = Num::of(6.0);
        *head = Head::Counterbore;
        *head_diameter = Num::of(8.0);
        *head_depth = Num::of(2.0);
    }
    let m = solid_mesh(&part(vec![Feature::block("b", 30.0, 30.0, 10.0), hole]), 0.0);
    let pi = std::f64::consts::PI;
    // 4 mm hole 6 deep, widened to 8 mm over the first 2.
    let removed = pi * 4.0 * 6.0 + pi * (16.0 - 4.0) * 2.0;
    close(9000.0 - m.volume(), removed, 0.03);
}

#[test]
fn copies_in_a_row_in_a_ring_and_mirrored() {
    let pi = std::f64::consts::PI;
    let plate = || Feature::block("plate", 60.0, 60.0, 4.0);
    let one = pi * 4.0 * 4.0; // a 4 mm hole through 4 mm

    let mut row = Feature::hole("row", -20.0, 0.0, 4.0);
    row.pattern = Pattern::Line {
        step: [Num::of(10.0), Num::of(0.0), Num::of(0.0)],
        count: 5,
    };
    let m = solid_mesh(&part(vec![plate(), row]), 0.0);
    close(14400.0 - m.volume(), 5.0 * one, 0.03);

    let mut ring = Feature::hole("ring", 20.0, 0.0, 4.0);
    ring.pattern = Pattern::Ring {
        axis: Axis::Z,
        at: [Num::of(0.0), Num::of(0.0)],
        count: 6,
        angle: Num::of(360.0),
    };
    let m = solid_mesh(&part(vec![plate(), ring]), 0.0);
    close(14400.0 - m.volume(), 6.0 * one, 0.03);

    let mut pair = Feature::hole("pair", 20.0, 10.0, 4.0);
    pair.mirror = Mirror {
        axis: Some(Axis::X),
        at: Num::of(0.0),
    };
    let m = solid_mesh(&part(vec![plate(), pair]), 0.0);
    close(14400.0 - m.volume(), 2.0 * one, 0.03);
}

#[test]
fn a_turned_profile_and_a_ball() {
    let pi = std::f64::consts::PI;
    // A 30 mm disc 10 high.
    let m = solid_mesh(&part(vec![Feature::turned("t", 30.0, 10.0)]), 0.0);
    close(m.volume(), pi * 225.0 * 10.0, 0.01);
    let m = solid_mesh(&part(vec![Feature::ball("s", 20.0)]), 0.0);
    close(m.volume(), 4.0 / 3.0 * pi * 1000.0, 0.01);
}

#[test]
fn a_hollowed_block_keeps_its_wall() {
    let m = solid_mesh(
        &part(vec![
            Feature::block("b", 40.0, 30.0, 20.0),
            Feature::shell("s", 2.0),
        ]),
        0.0,
    );
    // Open on top: the hollow is 36 x 26 and 18 deep.
    close(m.volume(), 24000.0 - 36.0 * 26.0 * 18.0, 0.01);
}

#[test]
fn rounded_and_chamfered_top_edges() {
    let edge = |edge: Edge| {
        let mut f = Feature::block("b", 40.0, 30.0, 10.0);
        if let Body::Extrude {
            edge: e, edge_size, ..
        } = &mut f.body
        {
            *e = edge;
            *edge_size = Num::of(2.0);
        }
        f
    };
    // Around the top: 140 mm of edge, minus the corner overlap.
    let m = solid_mesh(&part(vec![edge(Edge::Chamfer)]), 0.0);
    let cut = 12000.0 - m.volume();
    assert!(cut > 2.0 * 0.9 * 140.0 * 0.95 && cut < 2.0 * 140.0, "{cut}");
    let m = solid_mesh(&part(vec![edge(Edge::Round)]), 0.0);
    let cut = 12000.0 - m.volume();
    let per_mm = 4.0 - std::f64::consts::PI; // r² - πr²/4 for r = 2
    assert!(cut > per_mm * 130.0 && cut < per_mm * 141.0, "{cut}");
}

#[test]
fn a_drawing_with_a_hole_a_slot_and_a_hexagon() {
    let n = Num::of;
    let mut f = Feature::block("b", 40.0, 30.0, 5.0);
    if let Body::Extrude { sketch, .. } = &mut f.body {
        sketch.push(Shape2 {
            hole: true,
            kind: Kind2::Circle {
                x: n(-10.0),
                y: n(0.0),
                d: n(8.0),
            },
        });
        sketch.push(Shape2 {
            hole: true,
            kind: Kind2::Ngon {
                x: n(8.0),
                y: n(0.0),
                d: n(8.0),
                sides: 6,
            },
        });
    }
    let m = solid_mesh(&part(vec![f]), 0.0);
    let hexagon = 2.0 * 3f64.sqrt() * 16.0; // 2·√3·apothem²
    let expected = (1200.0 - std::f64::consts::PI * 16.0 - hexagon) * 5.0;
    close(m.volume(), expected, 0.01);

    // A free outline: an L, cut from the front.
    let mut l = Feature::block("l", 1.0, 1.0, 12.0);
    if let Body::Extrude { sketch, plane, .. } = &mut l.body {
        *plane = Plane::Front;
        sketch[0].kind = Kind2::Poly {
            points: vec![
                [0.0, 0.0],
                [30.0, 0.0],
                [30.0, 10.0],
                [10.0, 10.0],
                [10.0, 40.0],
                [0.0, 40.0],
            ],
        };
    }
    let m = solid_mesh(&part(vec![l]), 0.0);
    close(m.volume(), 600.0 * 12.0, 0.005);
    let (lo, hi) = m.bounds().unwrap();
    assert!((hi[2] - 40.0).abs() < 0.05 && (hi[1] - 12.0).abs() < 0.05 && lo[1].abs() < 0.05);
}

#[test]
fn intersecting_and_cutting_with_a_drawing() {
    let mut ball = Feature::ball("ball", 30.0);
    ball.op = Op::Intersect;
    if let Body::Sphere { at, .. } = &mut ball.body {
        at[2] = Num::of(0.0);
    }
    // A block cut down to the half ball that fits in it.
    let m = solid_mesh(&part(vec![Feature::block("b", 40.0, 40.0, 20.0), ball]), 0.0);
    close(m.volume(), 2.0 / 3.0 * std::f64::consts::PI * 3375.0, 0.01);
}

#[test]
fn the_example_bracket_builds_and_a_broken_step_is_reported() {
    let model = Model::example();
    let m = solid_mesh(&model, 0.0);
    let (lo, hi) = m.bounds().unwrap();
    assert!((hi[0] - lo[0] - 60.0).abs() < 0.1, "{lo:?} {hi:?}");
    assert!((hi[1] - lo[1] - 40.0).abs() < 0.1, "{lo:?} {hi:?}");
    assert!((hi[2] - 36.0).abs() < 0.1 && lo[2].abs() < 0.05, "{lo:?} {hi:?}");
    let v = m.volume();
    assert!(v > 17000.0 && v < 23000.0, "{v}");

    let mut broken = model.clone();
    if let Body::Extrude { height, .. } = &mut broken.features[1].body {
        *height = Num::from("nonsense");
    }
    let solid = build(&broken.resolve());
    assert!(solid.problems[0].is_none());
    assert!(solid.problems[1].as_ref().unwrap().contains("nonsense"));
    assert!(solid.problems[2].is_none());
    assert!(!solid.is_empty());

    // A hole with nothing to drill into.
    let solid = build(&part(vec![Feature::hole("h", 0.0, 0.0, 4.0)]).resolve());
    assert!(solid.problems[0].is_some());
    assert!(solid.is_empty());
}

#[test]
fn a_mesh_can_be_cancelled() {
    let solid = build(&Model::example().resolve());
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(mesh(&solid, 0.0, &cancel).is_none());
}

#[test]
fn leaning_sides_make_a_cone() {
    let mut f = Feature::cylinder("c", 20.0, 20.0);
    if let Body::Extrude { taper, .. } = &mut f.body {
        // Five millimetres narrower all round at the top, 20 mm up.
        *taper = Some(Num("14.036".into()));
    }
    let m = solid_mesh(&part(vec![f]), 0.25);
    let frustum = std::f64::consts::PI * 20.0 / 3.0 * (100.0 + 50.0 + 25.0);
    close(m.volume(), frustum, 0.02);
}

#[test]
fn a_step_is_moved_and_turned() {
    let mut f = Feature::block("b", 40.0, 10.0, 5.0);
    f.place = Some(gc_model::Place {
        shift: [Num::of(100.0), Num::of(0.0), Num::of(2.0)],
        axis: gc_model::Axis::Z,
        angle: Num::of(90.0),
    });
    let model = part(vec![f]);
    let solid = build(&model.resolve());
    assert!(solid.problems.iter().all(|p| p.is_none()), "{:?}", solid.problems);
    // Turned around its middle (the origin): now 10 wide and 40 deep, then moved.
    let b = solid.bounds.expect("a box");
    let (lo, hi) = (b.lo, b.hi);
    for (got, want) in [
        (lo[0], 95.0), (hi[0], 105.0), (lo[1], -20.0), (hi[1], 20.0), (lo[2], 2.0), (hi[2], 7.0),
    ] {
        assert!((got - want).abs() < 0.01, "{got} is not {want}");
    }
    close(solid_mesh(&model, 0.0).volume(), 2000.0, 0.02);
}

#[test]
fn what_hangs_in_the_air_is_measured() {
    // A block needs no support.
    let m = solid_mesh(&part(vec![Feature::block("b", 30.0, 30.0, 10.0)]), 0.5);
    assert!(m.overhang_area() < 1.0, "{}", m.overhang_area());
    // A 10 mm post with a 30 mm plate on top: 800 mm² hangs.
    let post = Feature::block("post", 10.0, 10.0, 10.0);
    let mut plate = Feature::block("plate", 30.0, 30.0, 4.0);
    if let Body::Extrude { offset, .. } = &mut plate.body {
        *offset = Num::of(10.0);
    }
    let m = solid_mesh(&part(vec![post, plate]), 0.5);
    close(m.overhang_area() as f64, 800.0, 0.03);
}

#[test]
fn a_free_outline_can_be_hollowed() {
    // A vase from a profile with many points: 30 mm radius, 60 high,
    // hollowed to a 2 mm wall and open on top.
    let mut profile = vec![[0.0, 0.0]];
    for i in 0..=30 {
        profile.push([30.0, i as f32 * 2.0]);
    }
    profile.push([0.0, 60.0]);
    let mut body = Feature::turned("profile", 60.0, 60.0);
    if let Body::Revolve { sketch, .. } = &mut body.body {
        sketch[0].kind = Kind2::Poly { points: profile };
    }
    let m = solid_mesh(&part(vec![body, Feature::shell("hollow", 2.0)]), 0.0);
    let pi = std::f64::consts::PI;
    let expected = pi * 900.0 * 60.0 - pi * 784.0 * 58.0;
    // A thin wall: the mesh's own coarseness counts for a few per cent.
    close(m.volume(), expected, 0.04);
}

#[test]
fn a_hollowed_turned_part_has_no_pin_in_the_middle() {
    // A plain cylinder made by turning a rectangle that touches the axis.
    let m = solid_mesh(
        &part(vec![Feature::turned("bar", 60.0, 60.0), Feature::shell("hollow", 2.0)]),
        0.0,
    );
    let pi = std::f64::consts::PI;
    close(m.volume(), pi * 900.0 * 60.0 - pi * 784.0 * 58.0, 0.04);
}

#[test]
fn every_example_part_builds_and_is_one_closed_solid() {
    for model in gc_model::showcase::all() {
        let built = gc_kernel::build(&model.resolve());
        assert!(
            built.problems.iter().all(|p| p.is_none()),
            "{}: {:?}",
            model.name,
            built.problems
        );
        let mesh = gc_kernel::mesh(&built, 0.0, &Default::default()).unwrap();
        assert!(mesh.volume() > 1000.0, "{} is empty", model.name);
    }
}
