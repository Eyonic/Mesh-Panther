//! Things shown beside the part: put in place, and checked for clashes.
use gc_kernel::{beside, build, mesh, Cancel};
use gc_model::{Axis, Beside, Bought, Feature, Model, Num, Op, Place};

fn clash(model: &Model) -> f64 {
    let part = build(&model.resolve());
    let others = beside(model);
    let other = others[0].clone().unwrap().unwrap();
    mesh(&part.overlap(&other), 0.0, &Cancel::new()).unwrap().volume()
}

#[test]
fn a_servo_through_a_plate_clashes_until_the_plate_has_its_opening() {
    let mut model = Model::new("plate");
    model.features.push(Feature::block("Plate", 80.0, 40.0, 4.0));
    // The servo hangs through the plate: its lugs lie on top of it.
    let mut servo = Beside::bought(Bought::ServoMg996r);
    servo.shift[2] = Num::of(4.0);
    model.beside.push(servo);
    // Body 40.7 x 19.7 through 4 mm of plate, less its rounded corners.
    let before = clash(&model);
    assert!((before - 40.7 * 19.7 * 4.0).abs() < 25.0, "{before}");
    let mut opening = Feature::block("Opening", 41.3, 20.5, 10.0);
    opening.op = Op::Cut;
    opening.place = Some(Place {
        shift: [Num::of(-10.15), Num::of(0.0), Num::of(-1.0)],
        axis: Axis::Z,
        angle: Num::of(0.0),
    });
    model.features.push(opening);
    let after = clash(&model);
    assert!(after < 0.5, "{after}");
}

#[test]
fn a_placed_solid_is_turned_and_then_moved() {
    let mut model = Model::new("bar");
    model.features.push(Feature::block("Bar", 30.0, 4.0, 2.0));
    let bar = build(&model.resolve()).placed([100.0, 0.0, 5.0], Axis::Z, 90.0);
    let b = bar.bounds.unwrap();
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    assert!(near(b.lo[0], 98.0) && near(b.hi[0], 102.0), "{b:?}");
    assert!(near(b.lo[1], -15.0) && near(b.hi[1], 15.0), "{b:?}");
    assert!(near(b.lo[2], 5.0) && near(b.hi[2], 7.0), "{b:?}");
    // The solid itself went along with its box.
    let mesh = mesh(&bar, 0.0, &Cancel::new()).unwrap();
    assert!((mesh.volume() - 240.0).abs() < 1.0, "{}", mesh.volume());
    assert!(mesh.vertices.iter().all(|v| v[0] > 97.9 && v[0] < 102.1));
}

#[test]
fn parts_that_only_touch_or_stand_apart_do_not_clash() {
    let mut model = Model::new("plate");
    model.features.push(Feature::block("Plate", 80.0, 40.0, 4.0));
    // A rail lying on top of the plate touches it and nothing more.
    let mut rail = Beside::bought(Bought::Rail9);
    rail.shift[2] = Num::of(4.0);
    model.beside.push(rail);
    assert!(clash(&model) < 0.5);
    model.beside[0].shift[2] = Num::of(50.0);
    assert_eq!(clash(&model), 0.0);
    // Switched off, it is not built at all.
    model.beside[0].off = true;
    assert!(beside(&model)[0].is_none());
}

#[test]
fn another_design_can_stand_beside_the_part() {
    let mut peg = Model::new("peg");
    peg.features.push(Feature::cylinder("Peg", 6.0, 20.0));
    let mut model = Model::new("plate");
    model.features.push(Feature::block("Plate", 40.0, 40.0, 4.0));
    model.beside.push(Beside::part(peg));
    // A 6 mm peg through 4 mm of plate.
    let v = clash(&model);
    assert!((v - 113.1).abs() < 3.0, "{v}");
    model.features.push(Feature::hole("Hole", 0.0, 0.0, 6.4));
    assert!(clash(&model) < 0.5);
}

#[test]
fn only_the_step_that_is_wrong_is_blamed() {
    // A plate of no height, with a hole and a cut-out after it.
    let mut model = Model::new("plate");
    model.features.push(Feature::block("Plate", 40.0, 40.0, 0.0));
    model.features.push(Feature::hole("Hole", 0.0, 0.0, 4.0));
    let mut cut = Feature::block("Cut-out", 5.0, 5.0, 10.0);
    cut.op = Op::Cut;
    model.features.push(cut);
    let solid = build(&model.resolve());
    let problems: Vec<String> = solid.problems.iter().map(|p| p.clone().unwrap_or_default()).collect();
    assert!(!problems[0].is_empty() && !problems[0].starts_with(gc_kernel::WAITS), "{problems:?}");
    assert!(problems[1].starts_with("Waits for step 1"), "{problems:?}");
    assert!(problems[2].starts_with("Waits for step 1"), "{problems:?}");
}
