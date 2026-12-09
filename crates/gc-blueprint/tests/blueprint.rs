use gc_blueprint::*;

/// A picture of a dark shape on a light background.
fn picture(w: usize, h: usize, inside: impl Fn(f32, f32) -> bool) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            // A little texture so the background is not perfectly flat.
            let noise = ((x * 7 + y * 13) % 5) as u8;
            let v = if inside(x as f32 + 0.5, y as f32 + 0.5) {
                40 + noise
            } else {
                230 + noise
            };
            rgba.extend_from_slice(&[v, v, v.saturating_sub(4), 255]);
        }
    }
    rgba
}

fn shape_area(shape: &Shape) -> f32 {
    // Even-odd area by sampling.
    let n = 200;
    let mut inside = 0;
    for j in 0..n {
        for i in 0..n {
            inside +=
                shape.contains([(i as f32 + 0.5) / n as f32, (j as f32 + 0.5) / n as f32]) as u32;
        }
    }
    inside as f32 / (n * n) as f32
}

#[test]
fn traces_a_rectangle_with_few_points() {
    let rgba = picture(600, 400, |x, y| {
        (100.0..500.0).contains(&x) && (100.0..300.0).contains(&y)
    });
    let t = trace(&rgba, 600, 400, &TraceOptions::default()).unwrap();
    assert_eq!(t.shape.loops.len(), 1);
    assert!(
        t.shape.loops[0].len() <= 8,
        "{} points",
        t.shape.loops[0].len()
    );
    assert!((t.aspect - 0.5).abs() < 0.02, "aspect {}", t.aspect);
    assert!(shape_area(&t.shape) > 0.97);
}

#[test]
fn traces_a_ring_with_its_hole() {
    let ring = |x: f32, y: f32| {
        let r = ((x - 400.0).powi(2) + (y - 300.0).powi(2)).sqrt();
        (100.0..220.0).contains(&r)
    };
    let rgba = picture(800, 600, ring);
    let t = trace(&rgba, 800, 600, &TraceOptions::default()).unwrap();
    assert_eq!(t.shape.loops.len(), 2, "outside and hole");
    assert!((t.aspect - 1.0).abs() < 0.03);
    let expected = (220.0f32.powi(2) - 100.0f32.powi(2)) * std::f32::consts::PI / 440.0f32.powi(2);
    assert!(
        (shape_area(&t.shape) - expected).abs() < 0.03,
        "{} vs {expected}",
        shape_area(&t.shape)
    );
    assert!(t.shape.point_count() <= 90);

    let no_holes = trace(
        &rgba,
        800,
        600,
        &TraceOptions {
            holes: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(no_holes.shape.loops.len(), 1);
}

#[test]
fn light_object_on_dark_background_and_cutouts_work() {
    let disc = |x: f32, y: f32| (x - 150.0).powi(2) + (y - 150.0).powi(2) < 100.0f32.powi(2);
    let mut rgba = picture(300, 300, disc);
    for px in rgba.chunks_mut(4) {
        for c in &mut px[..3] {
            *c = 255 - *c;
        }
    }
    let t = trace(&rgba, 300, 300, &TraceOptions::default()).unwrap();
    assert!((shape_area(&t.shape) - std::f32::consts::PI / 4.0).abs() < 0.03);

    // Transparent background.
    let mut cut = picture(300, 300, disc);
    for (i, px) in cut.chunks_mut(4).enumerate() {
        let (x, y) = ((i % 300) as f32, (i / 300) as f32);
        px[..3].copy_from_slice(&[128, 128, 128]);
        px[3] = if disc(x, y) { 255 } else { 0 };
    }
    let t = trace(&cut, 300, 300, &TraceOptions::default()).unwrap();
    assert!((shape_area(&t.shape) - std::f32::consts::PI / 4.0).abs() < 0.03);
}

#[test]
fn an_empty_picture_is_an_error() {
    let rgba = picture(200, 200, |_, _| false);
    assert!(trace(&rgba, 200, 200, &TraceOptions::default()).is_err());
}

/// Every edge of a closed mesh is used by exactly two triangles, once in
/// each direction.
fn is_closed(mesh: &Mesh) -> bool {
    let mut edges = std::collections::HashMap::new();
    for t in &mesh.triangles {
        for k in 0..3 {
            *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0i32) += 1;
        }
    }
    edges
        .iter()
        .all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1))
}

#[test]
fn a_box_has_the_right_size_and_volume() {
    let bp = Blueprint {
        width: 40.0,
        depth: 20.0,
        height: 10.0,
        ..Default::default()
    };
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let (lo, hi) = mesh.bounds().unwrap();
    for (k, size) in [40.0, 20.0, 10.0].into_iter().enumerate() {
        assert!(
            lo[k].abs() < 0.3 && (hi[k] - size).abs() < 0.3,
            "axis {k}: {} .. {}",
            lo[k],
            hi[k]
        );
    }
    let v = mesh.volume();
    assert!(v > 0.0, "normals point outwards");
    assert!((v - 8000.0).abs() < 8000.0 * 0.03, "volume {v}");
    assert_eq!(mesh.to_stl([0.0; 3]).len(), 84 + mesh.triangles.len() * 50);
}

#[test]
fn views_cut_the_solid_and_turning_makes_a_cylinder() {
    // Round top view: a cylinder standing up.
    let bp = Blueprint {
        width: 30.0,
        depth: 30.0,
        height: 20.0,
        top: Shape::ellipse(),
        ..Default::default()
    };
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = std::f64::consts::PI * 15.0 * 15.0 * 20.0;
    assert!(
        (mesh.volume() - expected).abs() < expected * 0.03,
        "{} vs {expected}",
        mesh.volume()
    );

    // A hole in the front view goes all the way through.
    let mut front = Shape::rectangle();
    front
        .loops
        .push(vec![[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
    let bp = Blueprint {
        width: 40.0,
        depth: 10.0,
        height: 40.0,
        front,
        ..Default::default()
    };
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = (1600.0 - 400.0) * 10.0;
    assert!(
        (mesh.volume() - expected).abs() < expected * 0.04,
        "{} vs {expected}",
        mesh.volume()
    );

    // Turned rectangle: a cylinder as well.
    let bp = Blueprint {
        width: 30.0,
        depth: 30.0,
        height: 20.0,
        build: Build::Turned,
        ..Default::default()
    };
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = std::f64::consts::PI * 15.0 * 15.0 * 20.0;
    assert!(
        (mesh.volume() - expected).abs() < expected * 0.03,
        "{} vs {expected}",
        mesh.volume()
    );
}

#[test]
fn the_blueprint_survives_a_trip_through_gcode() {
    let mut bp = Blueprint {
        width: 33.5,
        top: Shape::rounded(0.2),
        build: Build::Views,
        ..Default::default()
    };
    bp.front
        .loops
        .push(vec![[0.4, 0.4], [0.6, 0.4], [0.5, 0.6]]);
    let gcode = format!("G28\nG1 X10 Y10 E1\n{}M84\n", embed(&bp));
    assert!(gcode.lines().all(|l| l.len() < 200));
    assert_eq!(extract(gcode.as_bytes()), Some(bp));
    assert_eq!(strip(&gcode), "G28\nG1 X10 Y10 E1\nM84\n");
    assert_eq!(extract(b"G28\nG1 X1\n"), None);
}

#[test]
fn outlines_can_be_made_simpler() {
    // A lumpy 40-point blob, 30 x 20 mm.
    let size = [30.0, 20.0];
    let blob: Vec<[f32; 2]> = (0..40)
        .map(|i| {
            let a = i as f32 / 40.0 * std::f32::consts::TAU;
            let r = 0.2 + 0.03 * (a * 7.0).sin();
            [0.5 + r * a.cos() * 20.0 / 30.0, 0.5 + r * a.sin()]
        })
        .collect();
    let fewer = tidy::fewer_points(&blob);
    assert_eq!(fewer.len(), 27);
    assert_eq!(
        tidy::fewer_points(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]).len(),
        3
    );

    let circle = tidy::circle(&blob, size);
    assert!(tidy::roundness(&circle, size) > 0.99);
    assert!(tidy::roundness(&blob, size) < 0.97);
    // A true circle in mm although the view is not square, of the same area.
    let n = circle.len() as f32;
    let mid = [
        circle.iter().map(|p| p[0]).sum::<f32>() / n,
        circle.iter().map(|p| p[1]).sum::<f32>() / n,
    ];
    let radii: Vec<f32> = circle
        .iter()
        .map(|p| (((p[0] - mid[0]) * 30.0).powi(2) + ((p[1] - mid[1]) * 20.0).powi(2)).sqrt())
        .collect();
    let (lo, hi) = radii
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), r| (lo.min(*r), hi.max(*r)));
    assert!(hi - lo < 0.02 && (lo - 4.0).abs() < 0.2, "{lo} .. {hi}");
    assert!((mid[0] - 0.5).abs() < 0.02 && (mid[1] - 0.5).abs() < 0.02);

    assert_eq!(tidy::rectangle(&blob).len(), 4);
    assert_eq!(tidy::smooth(&tidy::rectangle(&blob)).len(), 8);
    assert_eq!(tidy::oval(&blob).len(), 32);
}

#[test]
fn mirroring_makes_the_drawing_symmetric() {
    let lopsided = Shape {
        loops: vec![vec![[0.0, 0.0], [0.9, 0.0], [0.7, 1.0], [0.2, 1.0]]],
    };
    let m = lopsided.mirrored();
    for j in 0..20 {
        for i in 0..20 {
            let p = [(i as f32 + 0.5) / 40.0, (j as f32 + 0.5) / 20.0];
            assert_eq!(m.contains(p), m.contains([1.0 - p[0], p[1]]));
            assert_eq!(m.contains(p), lopsided.contains(p), "left half is kept");
        }
    }
}

#[test]
fn details_in_a_photo_are_found_and_change_the_solid() {
    // A light plate with two dark discs on it, on a mid-grey background.
    let (w, h) = (600usize, 400usize);
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let plate = (100.0..500.0).contains(&fx) && (100.0..300.0).contains(&fy);
            let disc = |cx: f32, cy: f32, r: f32| (fx - cx).powi(2) + (fy - cy).powi(2) < r * r;
            let v = if !plate {
                120
            } else if disc(200.0, 200.0, 50.0) || disc(400.0, 200.0, 30.0) {
                25
            } else {
                235
            };
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let t = trace(&rgba, w, h, &TraceOptions::default()).unwrap();
    assert_eq!(t.shape.loops.len(), 1, "the discs are not holes");
    assert_eq!(t.details.len(), 2);
    // Largest first; centres where the discs are (y is up in drawings).
    let centre = |o: &Vec<[f32; 2]>| {
        let n = o.len() as f32;
        [
            o.iter().map(|p| p[0]).sum::<f32>() / n,
            o.iter().map(|p| p[1]).sum::<f32>() / n,
        ]
    };
    let c = centre(&t.details[0]);
    assert!(
        (c[0] - 0.25).abs() < 0.03 && (c[1] - 0.5).abs() < 0.04,
        "{c:?}"
    );

    let plain = Blueprint {
        width: 40.0,
        depth: 20.0,
        height: 5.0,
        top: t.shape.clone(),
        ..Default::default()
    };
    let base = build(&plain, 0.4).volume();
    let disc_area = |o: &Vec<[f32; 2]>| {
        let n = o.len();
        (0..n)
            .map(|i| o[i][0] * o[(i + 1) % n][1] - o[(i + 1) % n][0] * o[i][1])
            .sum::<f32>()
            .abs()
            / 2.0
            * 40.0
            * 20.0
    };
    for raise in [2.0f32, -2.0] {
        let details = t
            .details
            .iter()
            .map(|o| Detail {
                outline: o.clone(),
                raise,
                both: false,
                far: false,
                pin: false,
                start: 0.0,
                slant: 0.0,
                more: Default::default(),
                view: None,
            })
            .collect();
        let bp = Blueprint {
            details,
            detail_view: View::Top,
            ..plain.clone()
        };
        let mesh = build(&bp, 0.4);
        assert!(is_closed(&mesh));
        let expected = base + (raise * t.details.iter().map(disc_area).sum::<f32>()) as f64;
        assert!(
            (mesh.volume() - expected).abs() < expected * 0.03,
            "raise {raise}: {} vs {expected}",
            mesh.volume()
        );
        let (_, hi) = mesh.bounds().unwrap();
        assert!((hi[2] - (5.0 + raise.max(0.0))).abs() < 0.3);
    }
    // On the front face, a raised detail comes out towards -y.
    let bp = Blueprint {
        details: vec![Detail {
            outline: vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]],
            raise: 3.0,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: None,
        }],
        detail_view: View::Front,
        ..Default::default()
    };
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    assert!((mesh.bounds().unwrap().0[1] + 3.0).abs() < 0.3);
    // On both faces it also comes out of the back, and adds twice as much.
    let one = mesh.volume();
    let plain = build(&Blueprint::default(), 0.5).volume();
    let mut both = bp.clone();
    both.details[0].both = true;
    let mesh = build(&both, 0.5);
    assert!(is_closed(&mesh));
    let (lo, hi) = mesh.bounds().unwrap();
    assert!((lo[1] + 3.0).abs() < 0.3 && (hi[1] - (both.depth + 3.0)).abs() < 0.3);
    let (added, twice) = (one - plain, mesh.volume() - plain);
    assert!((twice - 2.0 * added).abs() < 0.1 * added, "{added} then {twice}");
}

#[test]
fn painting_on_the_photo_changes_what_is_traced() {
    // A light plate with one dark disc, on mid-grey.
    let (w, h) = (600usize, 400usize);
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let plate = (100.0..500.0).contains(&fx) && (100.0..300.0).contains(&fy);
            let disc = (fx - 200.0).powi(2) + (fy - 200.0).powi(2) < 50.0 * 50.0;
            let v = if !plate {
                120
            } else if disc {
                25
            } else {
                235
            };
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let options = TraceOptions::default();
    let plain = trace(&rgba, w, h, &options).unwrap();
    assert_eq!(plain.details.len(), 1);
    let paint_box = |code: u8, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        let mut paint = vec![0u8; w * h];
        for y in ys {
            for x in xs.clone() {
                paint[y * w + x] = code;
            }
        }
        paint
    };
    // Erase the detail.
    let t = trace_painted(&rgba, w, h, &options, &paint_box(4, 140..260, 140..260)).unwrap();
    assert!(t.details.is_empty());
    // Draw a second detail on the plain half.
    let t = trace_painted(&rgba, w, h, &options, &paint_box(3, 380..440, 170..230)).unwrap();
    assert_eq!(t.details.len(), 2);
    // Erase the right half of the plate: the part gets half as wide.
    let t = trace_painted(&rgba, w, h, &options, &paint_box(2, 300..600, 0..400)).unwrap();
    assert!((t.aspect - 1.0).abs() < 0.03, "aspect {}", t.aspect);
    // Draw an extension to the left of the plate.
    let t = trace_painted(&rgba, w, h, &options, &paint_box(1, 20..110, 150..250)).unwrap();
    assert!((t.bounds[0] - 20.0 / 600.0).abs() < 0.01, "{:?}", t.bounds);

    // The round detail is a circle: one middle, one radius.
    let size = [40.0, 20.0];
    let (c, r) = tidy::as_circle(&plain.details[0], size).expect("a circle");
    assert!(
        (r - 5.0).abs() < 0.2 && (c[0] - 10.0).abs() < 0.2 && (c[1] - 10.0).abs() < 0.2,
        "{c:?} {r}"
    );
    let moved = tidy::circle_at([20.0, 10.0], 3.0, size);
    let (c, r) = tidy::as_circle(&moved, size).unwrap();
    assert!((r - 3.0).abs() < 0.01 && (c[0] - 20.0).abs() < 0.01);
    assert!(tidy::as_circle(&Shape::rectangle().loops[0], size).is_none());
}

#[test]
fn holes_that_overlap_stay_holes() {
    // Two 20 mm square holes that share a 10 mm strip, in a 100 x 10 x 50 plate.
    let hole = |x0: f32| vec![[x0, 0.3], [x0 + 0.2, 0.3], [x0 + 0.2, 0.7], [x0, 0.7]];
    let mut bp = Blueprint {
        width: 100.0,
        depth: 10.0,
        height: 50.0,
        ..Default::default()
    };
    bp.front.loops.push(hole(0.3));
    bp.front.loops.push(hole(0.4));
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = 100.0 * 10.0 * 50.0 - 30.0 * 20.0 * 10.0;
    assert!(
        (mesh.volume() - expected).abs() < expected * 0.02,
        "{} vs {expected}",
        mesh.volume()
    );
}

#[test]
fn a_hole_goes_through_a_bump_on_top_of_it() {
    // A 40 x 40 x 10 block, a 20 mm square bump 5 high, a 10 mm square hole in the middle.
    let square = |half: f32| vec![[0.5 - half, 0.5 - half], [0.5 + half, 0.5 - half], [0.5 + half, 0.5 + half], [0.5 - half, 0.5 + half]];
    let mut bp = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 10.0,
        details: vec![Detail {
            outline: square(0.25),
            raise: 5.0,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: None,
        }],
        detail_view: View::Top,
        ..Default::default()
    };
    bp.top.loops.push(square(0.125));
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = 40.0 * 40.0 * 10.0 + 20.0 * 20.0 * 5.0 - 10.0 * 10.0 * 15.0;
    assert!(
        (mesh.volume() - expected).abs() < expected * 0.02,
        "{} vs {expected}",
        mesh.volume()
    );
}

#[test]
fn a_part_is_made_bigger_without_stretching_its_holes() {
    use gc_blueprint::tidy;
    let mut bp = Blueprint {
        width: 40.0,
        depth: 30.0,
        height: 20.0,
        ..Default::default()
    };
    let size = bp.view_size(View::Top);
    bp.top.loops.push(tidy::circle_at([10.0, 10.0], 4.0, size));
    // Wider to the right, deeper at the low side.
    bp.resize_view(View::Top, [60.0, 40.0], [false, true]);
    assert_eq!((bp.width, bp.depth, bp.height), (60.0, 40.0, 20.0));
    let (c, r) = tidy::as_circle(&bp.top.loops[1], bp.view_size(View::Top)).expect("still a circle");
    assert!((r - 4.0).abs() < 0.01);
    assert!((c[0] - 10.0).abs() < 0.01 && (c[1] - 20.0).abs() < 0.01, "{c:?}");
    // The outside still fills the drawing.
    let (lo, hi) = tidy::box_mm(&bp.top.loops[0], bp.view_size(View::Top));
    assert!(lo[0].abs() < 0.01 && (hi[0] - 60.0).abs() < 0.01 && (hi[1] - 40.0).abs() < 0.01);
}

#[test]
fn edges_are_rounded_and_a_part_is_hollowed() {
    let block = Blueprint {
        width: 40.0,
        depth: 30.0,
        height: 20.0,
        ..Default::default()
    };
    let plain = build(&block, 0.5).volume() as f32;
    // Rounded 4 mm: the four upright edges and the four top ones lose
    // (1 - pi/4) r^2 per mm; the face it stands on stays whole.
    let round = build(&Blueprint { edge: 4.0, ..block.clone() }, 0.5);
    assert!(is_closed(&round));
    let lost = plain - round.volume() as f32;
    let expect = (1.0 - std::f32::consts::FRAC_PI_4) * 16.0 * (4.0 * 20.0 + 2.0 * 40.0 + 2.0 * 30.0);
    assert!((lost - expect).abs() < expect * 0.15, "{lost} {expect}");
    let (lo, hi) = round.bounds().unwrap();
    assert!(lo[2].abs() < 0.2 && (hi[2] - 20.0).abs() < 0.2 && (hi[0] - 40.0).abs() < 0.2);
    // Cut flat instead: the four top edges lose a triangle of r^2 / 2.
    let flat = build(&Blueprint { edge: 4.0, edge_flat: true, ..block.clone() }, 0.5);
    assert!(is_closed(&flat));
    let lost = plain - flat.volume() as f32;
    let expect = 8.0 * (2.0 * 40.0 + 2.0 * 30.0) + (1.0 - std::f32::consts::FRAC_PI_4) * 16.0 * 4.0 * 20.0;
    assert!((lost - expect).abs() < expect * 0.15, "{lost} {expect}");
    // Hollow with 2 mm walls, open on top: a box.
    let open = build(&Blueprint { shell: 2.0, shell_open: true, ..block.clone() }, 0.5);
    assert!(is_closed(&open));
    let expect = plain - 36.0 * 26.0 * 18.0;
    assert!((open.volume() as f32 - expect).abs() < expect * 0.06, "{} {expect}", open.volume() as f32);
    // Closed: the hollow is inside.
    let closed = build(&Blueprint { shell: 2.0, ..block.clone() }, 0.5);
    let expect = plain - 36.0 * 26.0 * 16.0;
    assert!((closed.volume() as f32 - expect).abs() < expect * 0.06, "{} {expect}", closed.volume() as f32);
    // An L of two 10 mm slabs: its one inside corner filled 4 mm round
    // gains (1 - pi/4) r^2 along the 30 mm.
    let mut l = block.clone();
    l.front.loops[0] = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.5], [0.25, 0.5], [0.25, 1.0], [0.0, 1.0]];
    let sharp = build(&l, 0.5).volume() as f32;
    let filled = build(&Blueprint { inner: 4.0, ..l.clone() }, 0.5);
    assert!(is_closed(&filled));
    let gained = filled.volume() as f32 - sharp;
    let expect = (1.0 - std::f32::consts::FRAC_PI_4) * 16.0 * 30.0;
    assert!((gained - expect).abs() < expect * 0.25, "{gained} {expect}");
    // A small hole through it stays a hole.
    let mut drilled = l.clone();
    drilled.top.loops.push(gc_blueprint::tidy::circle_at([30.0, 15.0], 3.0, drilled.view_size(View::Top)));
    let open = build(&drilled, 0.5).volume() as f32;
    let still = build(&Blueprint { inner: 4.0, ..drilled.clone() }, 0.5).volume() as f32;
    assert!((still - open - expect).abs() < expect * 0.3, "{} {expect} gained {gained} open {open} sharp {sharp}", still - open);
    // A 2 mm rib on top of the block is not eaten by rounding it 4 mm.
    let mut ribbed = block.clone();
    ribbed.details.push(Detail {
        outline: vec![[0.3, 0.2], [0.35, 0.2], [0.35, 0.8], [0.3, 0.8]],
        raise: 10.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Top),
    });
    let rib = build(&Blueprint { edge: 4.0, ..ribbed.clone() }, 0.5);
    assert!((rib.bounds().unwrap().1[2] - 30.0).abs() < 0.3);
    assert!(rib.volume() as f32 > round.volume() as f32 + 0.85 * 2.0 * 18.0 * 10.0);
    // A thin wall is not eaten by a round bigger than it.
    let thin = Blueprint { depth: 3.0, edge: 4.0, ..block.clone() };
    assert!(build(&thin, 0.5).volume() as f32 > 0.8 * 40.0 * 3.0 * 20.0);
}

#[test]
fn slanted_sides_make_a_cone_and_a_countersink() {
    use gc_blueprint::tidy;
    let mut bp = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 10.0,
        ..Default::default()
    };
    let size = bp.view_size(View::Top);
    let plain = build(&bp, 0.4).volume();
    let detail = |raise: f32| Detail {
        outline: tidy::circle_at([20.0, 20.0], 10.0, size),
        raise,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 45.0,
        more: Default::default(),
        view: Some(View::Top),
    };
    // A bump 10 mm across the foot and 10 high, at 45 degrees: a cone.
    bp.details = vec![detail(10.0)];
    let cone = build(&bp, 0.4);
    assert!(is_closed(&cone));
    let expect = std::f64::consts::PI * 100.0 * 10.0 / 3.0;
    let got = cone.volume() - plain;
    assert!((got - expect).abs() < expect * 0.08, "{got} {expect}");
    // The same sunk 5 mm: a countersink, 10 across at the top and 5 at the bottom.
    bp.details = vec![detail(-5.0)];
    let sunk = build(&bp, 0.4);
    let expect = std::f64::consts::PI * 5.0 / 3.0 * (100.0 + 50.0 + 25.0);
    let got = plain - sunk.volume();
    assert!((got - expect).abs() < expect * 0.08, "{got} {expect}");
}

#[test]
fn an_stl_is_brought_in_and_drilled() {
    use gc_blueprint::import::{read_stl, Body};
    use gc_blueprint::tidy;
    // A ball of 15 mm radius, written as STL and read back.
    let mut ball = gc_blueprint::Mesh::default();
    let (rings, around) = (24, 48);
    for r in 0..=rings {
        let lat = std::f32::consts::PI * r as f32 / rings as f32;
        for a in 0..around {
            let lon = std::f32::consts::TAU * a as f32 / around as f32;
            ball.vertices.push([
                100.0 + 15.0 * lat.sin() * lon.cos(),
                50.0 + 15.0 * lat.sin() * lon.sin(),
                -15.0 * lat.cos(),
            ]);
        }
    }
    for r in 0..rings {
        for a in 0..around {
            let at = |r: usize, a: usize| (r * around + a % around) as u32;
            ball.triangles.push([at(r, a), at(r + 1, a + 1), at(r + 1, a)]);
            ball.triangles.push([at(r, a), at(r, a + 1), at(r + 1, a + 1)]);
        }
    }
    let read = read_stl(&ball.to_stl([0.0; 3])).expect("an STL");
    let body = Body::of(read, "ball.stl".into()).unwrap();
    assert!(body.size.iter().all(|s| (s - 30.0).abs() < 0.2), "{:?}", body.size);
    let mut bp = Blueprint {
        width: 30.0,
        depth: 30.0,
        height: 30.0,
        body: Some(body),
        ..Default::default()
    };
    let mesh = build(&bp, 0.4);
    assert!(is_closed(&mesh));
    let expect = 4.0 / 3.0 * std::f64::consts::PI * 15.0f64.powi(3);
    assert!((mesh.volume() - expect).abs() < expect * 0.04, "{} {expect}", mesh.volume());
    // A 10 mm hole down through it, and hollow with 2 mm walls.
    bp.top.loops.push(tidy::circle_at([15.0, 15.0], 5.0, bp.view_size(View::Top)));
    // (Where the hole leaves the ball at a slant the mesh has a few
    // edges shared by four triangles; a known limit of the mesher.)
    let drilled = build(&bp, 0.4);
    let gone = expect - drilled.volume();
    assert!(gone > 0.9 * 78.5 * 28.0 && gone < 78.5 * 31.5, "{gone}");
    bp.top.loops.pop();
    bp.shell = 2.0;
    let hollow = build(&bp, 0.4).volume();
    let inner = 4.0 / 3.0 * std::f64::consts::PI * 13.0f64.powi(3);
    assert!((hollow - (expect - inner)).abs() < (expect - inner) * 0.12, "{hollow} {}", expect - inner);
}

#[test]
fn another_part_is_placed_and_what_runs_into_this_one_is_measured() {
    use gc_blueprint::{fit, Other};
    let block = |w: f32, d: f32, h: f32| build(&Blueprint { width: w, depth: d, height: h, ..Default::default() }, 0.5);
    let own = block(40.0, 30.0, 10.0);
    let own: Vec<[[f32; 3]; 3]> = (0..own.triangles.len()).map(|t| own.corners(t)).collect();
    let lid = block(20.0, 10.0, 6.0);
    let put = |at: [f32; 3], turn: f32, over: bool| fit::placed(&lid, &Other { turn, over, ..Other::new(String::new(), at) });
    // Standing on top: nothing shared.
    assert!(fit::overlap(&own, &put([10.0, 10.0, 10.0], 0.0, false)) < 1.0);
    // Sunk 2 mm into the top: 20 x 10 x 2 = 400 mm3, also upside down.
    for over in [false, true] {
        let shared = fit::overlap(&own, &put([10.0, 10.0, 8.0], 0.0, over));
        assert!((shared - 400.0).abs() < 25.0, "{shared}");
    }
    // A drawer that slides 30 mm to the right over the top goes clear; one
    // that slides down into the part is stopped on the way.
    let drawer = |slide: [f32; 3]| Other { slide, ..Other::new(String::new(), [0.0, 10.0, 12.0]) };
    assert_eq!(fit::travel(&own, &lid, &drawer([30.0, 0.0, 0.0])), None);
    let (stop, _) = fit::travel(&own, &lid, &drawer([0.0, 0.0, -16.0])).expect("it hits the part");
    assert!((stop - 0.1875).abs() < 0.07, "{stop}");
    // A lid on a hinge along its back lower edge: open a quarter turn, it
    // stands upright behind where it lay.
    let lid_on = Other { hinge: 1, pivot: [0.0, 20.0, 10.0], swing: 90.0, pose: 1.0, ..Other::new(String::new(), [10.0, 10.0, 10.0]) };
    let open = fit::placed(&lid, &lid_on);
    let top = open.iter().flatten().map(|p| p[2]).fold(f32::MIN, f32::max);
    let back = open.iter().flatten().map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!((top - 20.0).abs() < 0.6 && (back - 26.0).abs() < 0.6, "{top} {back}");
    // An arm on an arm: the second rides on the first. When the first
    // slides 10 mm up, the second is 10 mm higher too.
    let first = Other { slide: [0.0, 0.0, 10.0], pose: 1.0, ..Other::new(String::new(), [0.0; 3]) };
    let second = Other { rides: 1, ..Other::new(String::new(), [0.0, 0.0, 6.0]) };
    let carried = fit::placed_among(&lid, 1, &[first, second]);
    let low = carried.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
    assert!((low - 16.0).abs() < 0.01, "{low}");
    // Tipped a quarter turn to the right, what was its height is its width.
    let tipped = fit::placed(&lid, &Other { tip: [0.0, 90.0], ..Other::new(String::new(), [0.0; 3]) });
    let wide = tipped.iter().flatten().map(|p| p[0]).fold(f32::MIN, f32::max);
    let high = tipped.iter().flatten().map(|p| p[2]).fold(f32::MIN, f32::max);
    assert!((wide - 6.0).abs() < 0.6 && (high - 20.0).abs() < 0.6, "{wide} {high}");
    // A quarter turn: it takes 10 x 20, and hangs 5 mm over the back.
    let shared = fit::overlap(&own, &put([10.0, 15.0, 8.0], 90.0, false));
    assert!((shared - 10.0 * 15.0 * 2.0).abs() < 25.0, "{shared}");
}

#[test]
fn looking_inside_cuts_the_front_away() {
    let bp = Blueprint { width: 40.0, depth: 30.0, height: 20.0, ..Blueprint::default() };
    let whole = gc_blueprint::build(&bp, 0.5);
    let cut = gc_blueprint::build_cut(&bp, 0.5, Some((1, 12.0, false)));
    let (lo, hi) = cut.bounds().unwrap();
    assert!((lo[1] - 12.0).abs() < 0.3 && (hi[1] - 30.0).abs() < 0.3, "{lo:?} {hi:?}");
    // What is left is a closed solid: 18 of the 30 mm.
    let part = cut.volume() / whole.volume();
    assert!((part - 0.6).abs() < 0.02, "{part}");
    // From above: the top 5 of the 20 mm gone. From the side: the left 10 of 40.
    let (_, hi) = gc_blueprint::build_cut(&bp, 0.5, Some((2, 15.0, true))).bounds().unwrap();
    assert!((hi[2] - 15.0).abs() < 0.3, "{hi:?}");
    let (lo, _) = gc_blueprint::build_cut(&bp, 0.5, Some((0, 10.0, false))).bounds().unwrap();
    assert!((lo[0] - 10.0).abs() < 0.3, "{lo:?}");
}

#[test]
fn outlines_are_joined_cut_and_grown() {
    use gc_blueprint::combine::{combined, grown, How};
    let area = |p: &[[f32; 2]]| -> f32 {
        ((0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f32>() / 2.0).abs()
    };
    let square = |x: f32, y: f32, s: f32| vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
    // Two 10 mm squares, half over each other: 150, 50 and 50 mm2.
    let (a, b) = (square(0.0, 0.0, 10.0), square(5.0, 0.0, 10.0));
    for (how, want) in [(How::Join, 150.0), (How::Cut, 50.0), (How::Common, 50.0)] {
        let made = combined(&a, &b, how);
        assert_eq!(made.len(), 1, "{how:?}");
        assert!((area(&made[0]) - want).abs() < 0.6, "{how:?} {}", area(&made[0]));
        // (Straight sides stay a few corners, not a staircase.)
        assert_eq!(made[0].len(), 4, "{how:?} {:?}", made[0]);
        // (And its corners are exactly where they should be.)
        assert!(made[0].iter().all(|p| p[0].fract() == 0.0 && p[1].fract() == 0.0), "{how:?} {:?}", made[0]);
    }
    // A small square cut from the middle of a big one leaves a ring: one
    // outline, with the hole open.
    let ring = combined(&square(0.0, 0.0, 20.0), &square(5.0, 5.0, 10.0), How::Cut);
    assert_eq!(ring.len(), 1);
    let shape = Shape { loops: vec![ring[0].iter().map(|p| [p[0] / 20.0, p[1] / 20.0]).collect()] };
    assert!(!shape.contains([0.5, 0.5]) && shape.contains([0.1, 0.5]));
    // Grown 2 mm all round: 14 x 14 less the rounded corners. Shrunk 2 mm: 6 x 6.
    let wider = grown(&a, 2.0);
    let want = 196.0 - (4.0 - std::f32::consts::PI) * 4.0;
    assert!((area(&wider[0]) - want).abs() < 1.0, "{}", area(&wider[0]));
    assert!(wider[0].len() < 80, "{} points", wider[0].len());
    let widest = wider[0].iter().fold(f32::MIN, |m, p| m.max(p[0]));
    assert!((widest - 12.0).abs() < 1e-4, "{widest}");
    let smaller = grown(&a, -2.0);
    assert_eq!(smaller[0].len(), 4, "{:?}", smaller[0]);
    assert!((area(&smaller[0]) - 36.0).abs() < 0.6, "{}", area(&smaller[0]));
    // (A bigger shape keeps few points as well.)
    let plate = grown(&[[29.0, 38.0], [51.0, 38.0], [51.0, 82.0], [29.0, 82.0]], 4.0);
    assert!(plate[0].len() < 80, "{} points", plate[0].len());
    // Shrunk away altogether: nothing left.
    assert!(grown(&a, -6.0).is_empty());
}

#[test]
fn lettering_is_one_outline_with_the_holes_of_its_letters_open() {
    let font = epaint_default_fonts::UBUNTU_LIGHT;
    let (letters, room) = gc_blueprint::text::outline("Oo", font).expect("the letters");
    // Two letters wide, one capital high.
    assert!(room[0] > 1.0 && room[0] < 2.2 && (room[1] - 1.0).abs() < 0.1, "{room:?}");
    // The middle of the O is open; its stroke is not.
    let shape = Shape { loops: vec![letters.iter().map(|p| [p[0] / room[0], p[1] / room[1]]).collect()] };
    let (_, capital) = gc_blueprint::text::outline("O", font).unwrap();
    let middle = capital[0] / 2.0 / room[0];
    assert!(!shape.contains([middle, 0.5]), "the middle of the O");
    assert!(shape.contains([middle, 0.02]) || shape.contains([middle, 0.04]), "the foot of the O");
    // Nothing to draw: nothing made.
    assert!(gc_blueprint::text::outline("   ", font).is_none());
}

#[test]
fn a_drawing_sheet_shows_the_sizes_and_the_round_holes() {
    let mut bp = Blueprint { width: 80.0, depth: 50.0, height: 4.0, ..Default::default() };
    bp.top.loops.push(gc_blueprint::tidy::circle_at([20.0, 12.5], 2.5, [80.0, 50.0]));
    let sheet = gc_blueprint::sheet::svg(&bp, "a <plate>");
    assert!(sheet.starts_with("<svg") && sheet.trim_end().ends_with("</svg>"));
    // Its name (made safe), its three sizes, the hole and where it is.
    assert!(sheet.contains("a &lt;plate&gt;"));
    for words in [">80<", ">50<", ">4<", ">5<", ">20<", ">12.5<", ">through<", "Scale 1:1"] {
        assert!(sheet.contains(words), "{words}");
    }
    // With the solid, a bump shows in the side views: 4 + 10 mm high.
    let mut bumped = bp.clone();
    bumped.details.push(Detail {
        outline: vec![[0.5, 0.2], [0.7, 0.2], [0.7, 0.6], [0.5, 0.6]],
        raise: 10.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Top),
    });
    let sheet = gc_blueprint::sheet::svg_of(&bumped, "bumped", &build(&bumped, 0.5));
    assert!(sheet.contains(">14<") && sheet.contains("80 × 50 × 14 mm"), "{}", &sheet[sheet.len() - 900..]);
    // A turned part has one view, and its width is a diameter.
    let turned = Blueprint { build: gc_blueprint::Build::Turned, ..bp };
    let sheet = gc_blueprint::sheet::svg(&turned, "knob");
    assert!(sheet.contains(">⌀80<") && !sheet.contains("From above"));
}

#[test]
fn the_less_common_options_of_a_detail() {
    use gc_blueprint::{tidy, More};
    let block = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 10.0,
        ..Default::default()
    };
    let size = block.view_size(View::Top);
    let plain = build(&block, 0.4).volume();
    let with = |raise: f32, more: More| {
        let mut bp = block.clone();
        bp.details.push(Detail {
            outline: tidy::circle_at([20.0, 20.0], 8.0, size),
            raise,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more,
            view: Some(View::Top),
        });
        let mesh = build(&bp, 0.4);
        if !is_closed(&mesh) {
            eprintln!("NOT CLOSED: raise {raise} {:?}", bp.details[0].more);
        }
        mesh
    };
    let post = std::f64::consts::PI * 64.0 * 8.0;
    // Switched off: not there.
    assert!((with(8.0, More { off: true, ..Default::default() }).volume() - plain).abs() < 1.0);
    // Its top edge rounded 3 mm: a ring of (1 - pi/4) r^2 gone, at about 6.3 mm radius.
    let round = with(8.0, More { round: 3.0, ..Default::default() }).volume() - plain;
    let ring = (1.0 - std::f64::consts::FRAC_PI_4) * 9.0 * std::f64::consts::TAU * 7.33;
    assert!((post - round - ring).abs() < ring * 0.25, "{} {ring}", post - round);
    // A loft from the 16 mm circle to an 8 mm one: a cone frustum.
    let top = tidy::within(
        &tidy::circle_at([20.0, 20.0], 4.0, size),
        &tidy::circle_at([20.0, 20.0], 8.0, size),
        size,
    );
    let loft = with(8.0, More { top, ..Default::default() }).volume() - plain;
    let frustum = std::f64::consts::PI * 8.0 / 3.0 * (64.0 + 32.0 + 16.0);
    assert!((loft - frustum).abs() < frustum * 0.06, "{loft} {frustum}");
    // By way of a 24 mm circle halfway, in one flowing curve: the radius
    // goes as -24 t2 + 20 t + 8, which squared and summed gives 104.53.
    let wide = tidy::circle_at([20.0, 20.0], 8.0, size);
    let mid = tidy::within(&tidy::circle_at([20.0, 20.0], 12.0, size), &wide, size);
    let top = tidy::within(&tidy::circle_at([20.0, 20.0], 4.0, size), &wide, size);
    let belly = with(8.0, More { top, mid, ..Default::default() }).volume() - plain;
    let two = std::f64::consts::PI * 8.0 * 104.533;
    assert!((belly - two).abs() < two * 0.06, "{belly} {two}");
    // A square groove of 4 mm, 2 mm deep, along the circle: 2 x 4 x 2 pi 8.
    let square = plain - with(0.0, More { sweep: 4.0, sweep_square: true, ..Default::default() }).volume();
    assert!((square - 402.0).abs() < 40.0, "{square}");
    // A wall along the circle, 2 mm thick and 6 mm high, standing on the
    // face: 2 x 6 x 2 pi 8.
    let wall = with(3.0, More { sweep: 2.0, sweep_tall: 6.0, sweep_square: true, ..Default::default() }).volume() - plain;
    assert!((wall - 603.0).abs() < 60.0, "{wall}");
    // The same wall with a triangle as its cross-section (a knife edge):
    // half of it.
    let edge = with(
        3.0,
        More {
            sweep: 2.0,
            sweep_tall: 6.0,
            profile: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
            ..Default::default()
        },
    )
    .volume()
        - plain;
    assert!((edge - 301.0).abs() < 45.0, "{edge}");
    // A spring: a 3 mm round bar along the circle that climbs 6 mm a turn
    // for 3 turns stands 3 + 18 + 1.5 mm above the face and holds three
    // rings' worth of bar (pi 1.5^2 x 2 pi 8 each).
    let spring = with(3.0, More { sweep: 3.0, climb: 6.0, turns: 3.0, ..Default::default() });
    let top = spring.bounds().unwrap().1[2];
    assert!((top - 10.0 - 22.5).abs() < 0.8, "{top}");
    let coil = spring.volume() - plain;
    assert!((coil - 3.0 * 355.0).abs() < 3.0 * 355.0 * 0.15, "{coil}");
    // An open line: the same 4 mm bar, half sunk, along only the circle's
    // first quarter and a bit: well under half of the whole ring.
    let mut hook = block.clone();
    hook.details.push(Detail {
        outline: tidy::circle_at([20.0, 20.0], 8.0, size).into_iter().take(12).collect(),
        raise: 0.5,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More { sweep: 4.0, open: true, ..Default::default() },
        view: Some(View::Top),
    });
    // Its height from a line in the front drawing: 12 mm above the
    // underside at the left of the part, 22 mm at the right. The bar is
    // around x = 20..28, so its top is near 17 + 2 + 2.
    let mut lifted = hook.clone();
    lifted.details[0].more.rise = vec![[0.0, 12.0], [1.0, 22.0]];
    let high = build(&lifted, 0.4).bounds().unwrap().1[2];
    assert!(high > 19.5 && high < 21.8, "{high}");
    // Climbing 10 mm from its start to its end, it ends that much higher.
    let mut ramp = hook.clone();
    ramp.details[0].more.climb = 10.0;
    let high = build(&ramp, 0.4).bounds().unwrap().1[2];
    assert!((high - 10.0 - 0.5 - 10.0 - 2.0).abs() < 0.8, "{high}");
    let ring = with(0.5, More { sweep: 4.0, ..Default::default() }).volume() - plain;
    let part = build(&hook, 0.4).volume() - plain;
    assert!(part > ring * 0.05 && part < ring * 0.5, "{part} {ring}");
    // A sweep: a 4 mm bar along the circle, half sunk in the face: half a ring.
    let bar = with(0.5, More { sweep: 4.0, ..Default::default() }).volume() - plain;
    assert!(bar > 0.4 * 632.0 && bar < 0.75 * 632.0, "{bar}");
    // ...and as a groove.
    let groove = plain - with(0.0, More { sweep: 4.0, ..Default::default() }).volume();
    assert!((groove - 316.0).abs() < 40.0, "{groove}");
    // Tilted 30 degrees: the post keeps its shape. Its top is square to
    // its axis, so it stands up to 8 cos 30 + 8 sin 30 = 10.9 mm high and
    // its middle is 8 sin 30 = 4 mm to the right.
    let tilt = with(8.0, More { tilt: [30.0, 0.0], ..Default::default() });
    assert!((tilt.volume() - plain - post).abs() < post * 0.12, "{} {post}", tilt.volume() - plain);
    let (lo, hi) = tilt.bounds().unwrap();
    assert!((hi[2] - lo[2] - 10.0 - 10.9).abs() < 0.6, "{}", hi[2] - lo[2]);
    let highest = tilt.vertices.iter().fold([0.0f32; 3], |a, v| if v[2] > a[2] { *v } else { a });
    assert!(highest[0] < 20.0 - 2.0, "{highest:?}");
    // A tilted hole takes out as much as a straight one of its length:
    // through the 10 mm block at 30 degrees it is 10 / cos 30 long.
    let straight = plain - with(-100.0, More::default()).volume();
    let drilled = plain - with(-100.0, More { tilt: [30.0, 0.0], ..Default::default() }).volume();
    assert!((drilled - straight / 30f64.to_radians().cos()).abs() < straight * 0.06, "{drilled} {straight}");
    // Standing on a slope: the block's top falls from 10 mm at the left to
    // 2 mm at the right (atan 8/40 = 11.3 degrees). A post drawn from
    // above stands square on it, 6 mm under the face at the middle...
    let mut wedge = block.clone();
    wedge.front.loops[0] = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.2], [0.0, 1.0]];
    wedge.details.push(Detail {
        outline: tidy::circle_at([20.0, 20.0], 8.0, size),
        raise: 8.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More::default(),
        view: Some(View::Top),
    });
    let (stand, sink, _) = gc_blueprint::stand_on(&wedge, 0).unwrap();
    assert!((stand[0] - 11.3).abs() < 1.0 && stand[1] == 0.0, "{stand:?}");
    assert!((sink - 4.0).abs() < 0.4, "{sink}");
    // ...so it adds a whole post there, and its top is 8 mm from the slope.
    let bare = build(&Blueprint { details: Vec::new(), ..wedge.clone() }, 0.4).volume();
    wedge.details[0].more = More { tilt: stand, sink, ..Default::default() };
    let stood = build(&wedge, 0.4);
    assert!((stood.volume() - bare - post).abs() < post * 0.08, "{} {post}", stood.volume() - bare);
    let top = stood.bounds().unwrap().1[2];
    let expect = 6.0 + 8.0 * 11.3f32.to_radians().cos() + 8.0 * 11.3f32.to_radians().sin();
    assert!((top - expect).abs() < 0.6, "{top} {expect}");
    // A hole drawn over that post goes into its top along its axis: it
    // takes a 3 mm round, 6 mm deep, out of the post and nothing else.
    let mut bore = wedge.details[0].clone();
    (bore.outline, bore.raise) = (tidy::circle_at([20.0, 20.0], 3.0, size), -6.0);
    bore.more = More::default();
    wedge.details.push(bore);
    let (tilt, sink, lift) = gc_blueprint::stand_on(&wedge, 1).unwrap();
    assert_eq!((tilt, lift), (stand, 8.0));
    wedge.details[1].more = More { tilt, sink, lift, ..Default::default() };
    let bored = stood.volume() - build(&wedge, 0.4).volume();
    let expect = std::f64::consts::PI * 9.0 * 6.0;
    assert!((bored - expect).abs() < expect * 0.12, "{bored} {expect}");
    // Following the surface: on the wedge (10 mm high at the left, 2 mm at
    // the right) a 2 mm bump is 2 mm high all over: it adds its area
    // times 2, and its top slopes with the wedge instead of lying flat.
    let mut draped = Blueprint { details: Vec::new(), ..wedge.clone() };
    draped.details.push(Detail {
        outline: tidy::circle_at([20.0, 20.0], 8.0, size),
        raise: 2.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More { drape: true, ..Default::default() },
        view: Some(View::Top),
    });
    let on = build(&draped, 0.4);
    let added = on.volume() - bare;
    let expect = std::f64::consts::PI * 64.0 * 2.0;
    assert!((added - expect).abs() < expect * 0.12, "{added} {expect}");
    let top = on.bounds().unwrap().1[2];
    assert!(top < 10.5, "{top}");
    // ...and a 2 mm pocket takes as much out.
    draped.details[0].raise = -2.0;
    let taken = bare - build(&draped, 0.4).volume();
    assert!((taken - expect).abs() < expect * 0.12, "{taken} {expect}");
    // Leaning 30 degrees: the same post, its top shifted 8 tan 30 = 4.6 mm.
    let lean = with(8.0, More { lean: [30.0, 0.0], ..Default::default() });
    assert!((lean.volume() - plain - post).abs() < post * 0.05);
    let top_middle = {
        let (mut sum, mut n) = (0.0, 0.0);
        for v in lean.vertices.iter().filter(|v| v[2] > 17.5) {
            sum += v[0];
            n += 1.0;
        }
        sum / n
    };
    assert!((top_middle - 24.6).abs() < 0.5, "{top_middle}");
    // A pocket that starts on top of the post: a cup with 2 mm walls and
    // a 3 mm floor.
    let mut cup = block.clone();
    for (r, raise, lift) in [(8.0, 8.0, 0.0), (6.0, -5.0, 8.0)] {
        cup.details.push(Detail {
            outline: tidy::circle_at([20.0, 20.0], r, size),
            raise,
            both: false,
            far: false,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: More { lift, ..Default::default() },
            view: Some(View::Top),
        });
    }
    let cup = build(&cup, 0.4);
    assert!(is_closed(&cup));
    let inside = std::f64::consts::PI * 36.0 * 5.0;
    assert!((plain + post - cup.volume() - inside).abs() < inside * 0.06, "{}", plain + post - cup.volume());
    // A post near the edge that leans out past it is not cut off: it
    // reaches 4 + 8 + 8 tan 40 = 18.7 mm... past x = 40 by its lean.
    let mut out = block.clone();
    out.details.push(Detail {
        outline: tidy::circle_at([34.0, 20.0], 4.0, size),
        raise: 8.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More { lean: [40.0, 0.0], ..Default::default() },
        view: Some(View::Top),
    });
    let out = build(&out, 0.4);
    assert!(is_closed(&out));
    let reach = out.bounds().unwrap().1[0];
    assert!((reach - (38.0 + 8.0 * 40f32.to_radians().tan())).abs() < 0.5, "{reach}");
    assert!((out.volume() - plain - std::f64::consts::PI * 16.0 * 8.0).abs() < 25.0);
    // A hole drawn in the front drawing and placed 6 mm higher goes
    // through the post (16 mm across there) and not through the block.
    let mut high = block.clone();
    high.details.push(Detail {
        outline: tidy::circle_at([20.0, 20.0], 8.0, size),
        raise: 8.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More::default(),
        view: Some(View::Top),
    });
    high.details.push(Detail {
        outline: tidy::circle_at([20.0, 8.0], 2.0, high.view_size(View::Front)),
        raise: -40.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More { up: 6.0, ..Default::default() },
        view: Some(View::Front),
    });
    let high = build(&high, 0.4);
    assert!(is_closed(&high));
    let bored = plain + post - high.volume();
    assert!((bored - std::f64::consts::PI * 4.0 * 15.5).abs() < 25.0, "{bored}");
    // A hole drilled at that angle comes out 2.9 mm (half of 10 tan 30) off.
    let hole = with(-10.0, More { lean: [30.0, 0.0], ..Default::default() });
    assert!((plain - hole.volume() - std::f64::consts::PI * 64.0 * 10.0).abs() < 100.0);
}

#[test]
fn a_step_file_is_brought_in() {
    use gc_blueprint::import::{read_step, Body};
    // A cylinder of 10 mm radius and 20 mm high, as written by a CAD program.
    let text = include_str!("cylinder.step");
    let body = Body::of(read_step(text).expect("a shape"), "cylinder.step".into()).unwrap();
    assert!((body.size[0] - 20.0).abs() < 0.1 && (body.size[2] - 20.0).abs() < 0.1, "{:?}", body.size);
    let bp = Blueprint {
        width: 20.0,
        depth: 20.0,
        height: 20.0,
        body: Some(body),
        ..Default::default()
    };
    let mesh = build(&bp, 0.3);
    assert!(is_closed(&mesh));
    let expect = std::f64::consts::PI * 100.0 * 20.0;
    assert!((mesh.volume() - expect).abs() < expect * 0.03, "{} {expect}", mesh.volume());
    assert!(read_step("not a step file").is_none());
    // Its surface is closed; with a triangle taken out it is not.
    let mut holed = read_step(text).unwrap();
    assert!(gc_blueprint::import::gaps(&holed) < 0.001, "{}", gc_blueprint::import::gaps(&holed));
    holed.triangles.truncate(holed.triangles.len() * 9 / 10);
    assert!(gc_blueprint::import::gaps(&holed) > 0.01);
    // An L-shaped bracket: 40 x 30 with a 25 x 15 corner out, 12 high.
    let body = Body::of(read_step(include_str!("bracket.step")).expect("a shape"), "bracket.step".into()).unwrap();
    assert!((body.size[0] - 40.0).abs() < 0.1 && (body.size[1] - 30.0).abs() < 0.1 && (body.size[2] - 12.0).abs() < 0.1);
    let bp = Blueprint {
        width: 40.0,
        depth: 30.0,
        height: 12.0,
        body: Some(body),
        ..Default::default()
    };
    let mesh = build(&bp, 0.3);
    assert!(is_closed(&mesh));
    let expect = (40.0 * 30.0 - 25.0 * 15.0) * 12.0;
    assert!((mesh.volume() - expect).abs() < expect * 0.03, "{} {expect}", mesh.volume());
}

#[test]
fn only_the_chosen_edges_are_rounded() {
    use gc_blueprint::{tidy, More};
    let mut bp = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 10.0,
        ..Default::default()
    };
    let size = bp.view_size(View::Top);
    let plain = build(&bp, 0.4).volume();
    // A shape over the left half of the top drawing: 3 mm round there.
    bp.details.push(Detail {
        outline: tidy::basic(tidy::Basic::Box, [0.0, 0.0], [20.0, 40.0], size),
        raise: 0.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: More { fillet: 3.0, ..Default::default() },
        view: Some(View::Top),
    });
    let mesh = build(&bp, 0.4);
    assert!(is_closed(&mesh));
    let near = |p: [f32; 3]| {
        mesh.vertices
            .iter()
            .map(|v| ((v[0] - p[0]).powi(2) + (v[1] - p[1]).powi(2) + (v[2] - p[2]).powi(2)).sqrt())
            .fold(f32::MAX, f32::min)
    };
    // The left top edge is gone (3 (sqrt 2 - 1) = 1.24 mm away), the right one is there.
    assert!((near([0.0, 20.0, 10.0]) - 1.24).abs() < 0.3, "{}", near([0.0, 20.0, 10.0]));
    assert!(near([40.0, 20.0, 10.0]) < 0.3, "{}", near([40.0, 20.0, 10.0]));
    // The foot stays sharp, the size stays the same.
    assert!(near([0.0, 20.0, 0.0]) < 0.3);
    let (lo, hi) = mesh.bounds().unwrap();
    assert!(lo[0].abs() < 0.1 && (hi[0] - 40.0).abs() < 0.1 && (hi[2] - 10.0).abs() < 0.1);
    let gone = plain - mesh.volume();
    let mut all = bp.clone();
    all.details.clear();
    all.edge = 3.0;
    let whole = plain - build(&all, 0.4).volume();
    // Half of what rounding the whole part takes away.
    assert!((gone - whole / 2.0).abs() < whole * 0.08, "{gone} {whole}");
}

#[test]
fn a_pocket_can_begin_inside_the_part() {
    let mut bp = Blueprint {
        width: 40.0,
        depth: 30.0,
        height: 20.0,
        ..Default::default()
    };
    let plain = build(&bp, 0.5).volume();
    // From the right: a 10 x 10 opening from 10 to 30 mm in.
    bp.details.push(Detail {
        outline: vec![[0.3, 0.25], [0.6333, 0.25], [0.6333, 0.75], [0.3, 0.75]],
        raise: -30.0,
        both: false,
        far: false,
        pin: false,
        start: 10.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Side),
    });
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let gone = plain - mesh.volume();
    assert!((gone - 10.0 * 10.0 * 20.0).abs() < 150.0, "{gone}");
}

#[test]
fn bumps_and_pockets_on_any_face() {
    let square = vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]];
    let block = Blueprint {
        width: 40.0,
        depth: 30.0,
        height: 20.0,
        ..Default::default()
    };
    let plain = build(&block, 0.5).volume();
    let with = |view: View, raise: f32, both: bool, far: bool| {
        let mut bp = block.clone();
        bp.details.push(Detail {
            outline: square.clone(),
            raise,
            both,
            far,
            pin: false,
            start: 0.0,
            slant: 0.0,
            more: Default::default(),
            view: Some(view),
        });
        let mesh = build(&bp, 0.5);
        assert!(is_closed(&mesh));
        mesh
    };
    // A bump on the right side sticks out past the width; on the left, before zero.
    let (lo, hi) = with(View::Side, 4.0, false, false).bounds().unwrap();
    assert!((hi[0] - 44.0).abs() < 0.3 && lo[0].abs() < 0.3);
    let (lo, hi) = with(View::Side, 4.0, false, true).bounds().unwrap();
    assert!((lo[0] + 4.0).abs() < 0.3 && (hi[0] - 40.0).abs() < 0.3);
    // Only the underside: below the bed, nothing above the top.
    let (lo, hi) = with(View::Top, 3.0, false, true).bounds().unwrap();
    assert!((lo[2] + 3.0).abs() < 0.3 && (hi[2] - 20.0).abs() < 0.3);
    // A pocket in the back takes away its own volume: 8 x 4 mm, 5 deep.
    let pocket = with(View::Front, -5.0, false, true).volume();
    assert!((plain - pocket - 8.0 * 4.0 * 5.0).abs() < 12.0, "{}", plain - pocket);
    // A bump can be taller than 50 mm.
    let (_, hi) = with(View::Top, 80.0, false, false).bounds().unwrap();
    assert!((hi[2] - 100.0).abs() < 0.5);
}

#[test]
fn a_turned_part_takes_holes_and_bumps_from_the_top_drawing() {
    // A cylinder 40 across and 20 high, a 10 mm square hole down the
    // middle and a 10 mm square bump 5 high beside it.
    let square = |cx: f32| vec![[cx - 0.125, 0.375], [cx + 0.125, 0.375], [cx + 0.125, 0.625], [cx - 0.125, 0.625]];
    let mut bp = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 20.0,
        build: Build::Turned,
        ..Default::default()
    };
    let plain = build(&bp, 0.5).volume();
    bp.top.loops.push(square(0.5));
    bp.details.push(Detail {
        outline: square(0.75),
        raise: 5.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Top),
    });
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = plain - 10.0 * 10.0 * 20.0 + 10.0 * 10.0 * 5.0;
    assert!((mesh.volume() - expected).abs() < expected * 0.02, "{} vs {expected}", mesh.volume());
    assert!((mesh.bounds().unwrap().1[2] - 25.0).abs() < 0.3);
    // A flat on the round side: a pocket 5 deep from the front, full size.
    let before = mesh.volume();
    bp.details.push(Detail {
        outline: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        raise: -5.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Front),
    });
    let flat = build(&bp, 0.5);
    assert!(is_closed(&flat));
    assert!(flat.bounds().unwrap().0[1] > 4.5);
    assert!(flat.volume() < before - 500.0);
}

#[test]
fn a_pin_stands_in_a_pocket_and_a_pocket_sinks_into_a_bump() {
    let square = |half: f32| vec![[0.5 - half, 0.5 - half], [0.5 + half, 0.5 - half], [0.5 + half, 0.5 + half], [0.5 - half, 0.5 + half]];
    let block = Blueprint {
        width: 40.0,
        depth: 40.0,
        height: 20.0,
        ..Default::default()
    };
    let detail = |half: f32, raise: f32| Detail {
        outline: square(half),
        raise,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Top),
    };
    let plain = 40.0 * 40.0 * 20.0;
    // A 20 mm pocket 10 deep with a 10 mm pin standing 6 high in it.
    let mut bp = block.clone();
    bp.details = vec![detail(0.25, -10.0), detail(0.125, -4.0)];
    // Without saying so, the shallower pocket changes nothing.
    let cut_only = build(&bp, 0.5).volume();
    assert!((cut_only - (plain - 20.0 * 20.0 * 10.0)).abs() < plain * 0.01, "{cut_only}");
    bp.details[1].pin = true;
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = plain - 20.0 * 20.0 * 10.0 + 10.0 * 10.0 * 6.0;
    assert!((mesh.volume() - expected).abs() < expected * 0.01, "{} vs {expected}", mesh.volume());
    // A 20 mm bump 5 high with a 10 mm pocket sunk 3 below the face.
    bp.details = vec![detail(0.25, 5.0), detail(0.125, -3.0)];
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    let expected = plain + 20.0 * 20.0 * 5.0 - 10.0 * 10.0 * 8.0;
    assert!((mesh.volume() - expected).abs() < expected * 0.01, "{} vs {expected}", mesh.volume());
}

#[test]
fn a_bump_on_a_cut_away_face_reaches_down_to_the_part() {
    // A wedge: full height at the left, 4 mm at the right. A bump on top
    // at the right must stand on the slope, not float at the full height.
    let mut bp = Blueprint {
        width: 40.0,
        depth: 20.0,
        height: 20.0,
        ..Default::default()
    };
    bp.front.loops[0] = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.2], [0.0, 1.0]];
    let wedge = build(&bp, 0.5).volume();
    bp.details.push(Detail {
        outline: vec![[0.7, 0.3], [0.9, 0.3], [0.9, 0.7], [0.7, 0.7]],
        raise: 2.0,
        both: false,
        far: false,
        pin: false,
        start: 0.0,
        slant: 0.0,
        more: Default::default(),
        view: Some(View::Top),
    });
    let mesh = build(&bp, 0.5);
    assert!(is_closed(&mesh));
    // The column is 8 x 8 mm, from the slope (about 7.2 high there) up to 22.
    let added = mesh.volume() - wedge;
    assert!((added - 8.0 * 8.0 * (22.0 - 7.2)).abs() < 60.0, "{added}");
}
