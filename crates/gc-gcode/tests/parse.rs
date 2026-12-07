use gc_gcode::{parse_bytes, Flavor, Kind, Print};

fn corpus(name: &str) -> Print {
    let path = format!("{}/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"));
    parse_bytes(&std::fs::read(path).unwrap())
}

fn extrusions(p: &Print) -> usize {
    p.moves.iter().filter(|m| m.kind.is_extrusion()).count()
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn absolute_and_relative_extrusion_give_the_same_filament() {
    let abs = parse_bytes(
        b"G90\nM82\nG92 E0\nG1 Z0.2 F600\nG1 X10 E1 F1200\nG1 X20 E2\nG92 E0\nG1 X30 E1\n",
    );
    let rel = parse_bytes(b"G90\nM83\nG1 Z0.2 F600\nG1 X10 E1 F1200\nG1 X20 E1\nG1 X30 E1\n");
    assert_eq!(extrusions(&abs), 3);
    assert_eq!(extrusions(&rel), 3);
    assert!(close(abs.stats.filament_mm as f32, 3.0, 1e-4));
    assert!(close(rel.stats.filament_mm as f32, 3.0, 1e-4));
}

#[test]
fn relative_positioning_and_g92() {
    let p = parse_bytes(b"G91\nG1 X5 Y5 F600\nG1 X5\nG90\nG92 X0\nG1 X3\n");
    let last = p.moves.last().unwrap();
    // After G92 X0 the machine position is renamed, so X3 is 3 mm further on.
    assert!(close(last.x, 3.0, 1e-5) && close(last.y, 5.0, 1e-5));
    assert_eq!(p.moves.len(), 3);
    assert!(p.moves.iter().all(|m| m.kind == Kind::Travel));
}

#[test]
fn retract_and_unretract_are_marked() {
    let p = parse_bytes(b"M83\nG1 Z0.2\nG1 X10 E0.5 F1200\nG1 E-0.8 F2100\nG0 X50\nG1 E0.8\nG1 X60 E0.5\nG10\nG11\n");
    let kinds: Vec<Kind> = p.moves.iter().map(|m| m.kind).collect();
    assert_eq!(
        &kinds[1..],
        &[
            Kind::Infill,
            Kind::Retract,
            Kind::Travel,
            Kind::Unretract,
            Kind::Infill,
            Kind::Retract,
            Kind::Unretract
        ]
    );
    assert_eq!(p.stats.retractions, 2);
    assert!(close(p.stats.filament_mm as f32, 1.0, 1e-5));
    assert!(close(p.stats.travel_mm as f32, 40.2, 0.01));
}

#[test]
fn arcs_are_tessellated_on_the_circle() {
    // Full circle of radius 10 around (50,50), counter-clockwise, as two halves.
    let p = parse_bytes(
        b"M83\nG0 X60 Y50 Z0.2 F6000\nG3 X40 Y50 I-10 J0 E1 F1200\nG3 X60 Y50 I10 J0 E1\n",
    );
    let arc: Vec<_> = p.moves.iter().filter(|m| m.kind.is_extrusion()).collect();
    assert!(arc.len() > 40, "only {} segments", arc.len());
    for m in &arc {
        let r = ((m.x - 50.0).powi(2) + (m.y - 50.0).powi(2)).sqrt();
        assert!(close(r, 10.0, 0.01), "point off the circle: r = {r}");
    }
    assert!(close(p.stats.filament_mm as f32, 2.0, 1e-3));
    // Counter-clockwise from (60,50) goes through the top (50,60) first.
    let quarter = arc[arc.len() / 4];
    assert!(quarter.y > 55.0, "wrong direction, y = {}", quarter.y);
    let end = p.moves.last().unwrap();
    assert!(close(end.x, 60.0, 1e-4) && close(end.y, 50.0, 1e-4));
}

#[test]
fn clockwise_arc_with_radius() {
    // Quarter circle from (0,10) to (10,0) around the origin, clockwise.
    let p = parse_bytes(b"M83\nG0 X0 Y10 Z0.2\nG2 X10 Y0 R10 E1 F1200\n");
    let arc: Vec<_> = p.moves.iter().filter(|m| m.kind.is_extrusion()).collect();
    assert!(arc.len() >= 8);
    for m in &arc {
        let r = (m.x * m.x + m.y * m.y).sqrt();
        assert!(close(r, 10.0, 0.01), "r = {r}");
        assert!(m.x >= -1e-3 && m.y >= -1e-3, "left the first quadrant");
    }
}

#[test]
fn inches_are_converted() {
    let p = parse_bytes(b"G20\nG1 X1 Y2 F60\n");
    let m = p.moves[0];
    assert!(close(m.x, 25.4, 1e-4) && close(m.y, 50.8, 1e-4));
    assert!(close(m.feed, 25.4, 1e-4));
}

#[test]
fn line_numbers_checksums_and_inline_comments() {
    let p = parse_bytes(
        b"N1 G28*18\nN2 G1 X10 Y10 F3000 ; move*not a checksum\n  g1 x20 y10 e1 ; lower case\n",
    );
    assert_eq!(p.moves.len(), 2);
    assert!(close(p.moves[1].x, 20.0, 1e-5));
    assert_eq!(p.moves[1].line, 3);
}

#[test]
fn layers_from_z_when_there_are_no_comments() {
    let mut g = String::from("M83\n");
    for layer in 1..=5 {
        g += &format!(
            "G1 Z{:.1} F600\nG1 X10 Y0 E0.4 F1200\nG1 X10 Y10 E0.4\nG1 Z{:.1}\nG0 X0 Y0\n",
            layer as f32 * 0.2,
            layer as f32 * 0.2 + 0.4
        );
    }
    let p = parse_bytes(g.as_bytes());
    // Z-hops must not create layers.
    assert_eq!(p.layers.len(), 5);
    assert!(close(p.layers[2].z, 0.6, 1e-4));
    assert!(!p.meta.has_layer_comments);
    let h = p
        .moves
        .iter()
        .find(|m| m.kind.is_extrusion())
        .unwrap()
        .height_mm();
    assert!(close(h, 0.2, 0.011));
}

#[test]
fn width_from_extrusion_amount() {
    // 0.45 x 0.2 mm line, 10 mm long, 1.75 mm filament.
    let area = (0.45 - 0.2) * 0.2 + std::f32::consts::PI * 0.01;
    let e = area * 10.0 / (std::f32::consts::PI * 0.875 * 0.875);
    let p = parse_bytes(format!("M83\nG1 Z0.2\nG1 X10 E{e:.5} F1200\n").as_bytes());
    let m = p.moves.last().unwrap();
    assert!(close(m.width_mm(), 0.45, 0.011), "width {}", m.width_mm());
}

#[test]
fn fan_and_temperatures() {
    let p = parse_bytes(b"M104 S200\nM140 S60\nM83\nG1 Z0.2\nG1 X10 E1 F600\nM106 S127\nM109 S215\nG1 X20 E1\nM107\nG1 X30 E1\n");
    assert_eq!(p.moves[1].fan, 0);
    assert_eq!(p.moves[2].fan, 127);
    assert_eq!(p.moves[3].fan, 0);
    assert_eq!(p.nozzle_temps, vec![(0, 200.0), (2, 215.0)]);
    assert_eq!(p.bed_temps, vec![(0, 60.0)]);
    let per_move = p.nozzle_temp_per_move();
    assert_eq!(per_move, vec![200.0, 200.0, 215.0, 215.0]);
}

#[test]
fn time_matches_a_hand_calculated_trapezoid() {
    // 100 mm at 100 mm/s with 1000 mm/s² from rest to rest:
    // 0.1 s up, 0.1 s down (5 mm each), 90 mm cruising = 1.1 s.
    let p = parse_bytes(b"M204 S1000\nG1 X100 F6000\n");
    assert!(close(p.stats.time as f32, 1.1, 1e-3), "{}", p.stats.time);
    // Too short to reach full speed: 10 mm -> 2 * sqrt(5 / 500) = 0.2 s.
    let p = parse_bytes(b"M204 S1000\nG1 X10 F6000\n");
    assert!(close(p.stats.time as f32, 0.2, 1e-3), "{}", p.stats.time);
}

#[test]
fn collinear_moves_do_not_slow_down_and_corners_do() {
    let straight = parse_bytes(b"M204 S1000\nG1 X50 F6000\nG1 X100\n");
    assert!(
        close(straight.stats.time as f32, 1.1, 1e-3),
        "{}",
        straight.stats.time
    );
    let corner = parse_bytes(b"M204 S1000\nG1 X50 F6000\nG1 X50 Y50\n");
    // Each 50 mm leg: 0.1 s up to speed, 0.095 s braking to the 5 mm/s
    // corner speed (or leaving it), 40.01 mm cruising = 0.595 s.
    assert!(
        close(corner.stats.time as f32, 1.19, 2e-3),
        "{}",
        corner.stats.time
    );
    let dwell = parse_bytes(b"M204 S1000\nG1 X50 F6000\nG4 P2500\nG1 X100\n");
    assert!(close(
        dwell.stats.time as f32,
        straight.stats.time as f32 + 2.5,
        0.2
    ));
}

#[test]
fn klipper_file_orca_style() {
    let p = corpus("cylinder-orca.gcode");
    assert_eq!(p.meta.flavor, Flavor::Klipper);
    assert_eq!(p.meta.slicer.as_deref(), Some("OrcaSlicer 2.2.0"));
    assert!(p.meta.has_type_comments && p.meta.has_layer_comments && !p.meta.types_guessed);
    assert_eq!(p.layers.len(), 6);
    assert_eq!(p.meta.bed, Some([0.0, 0.0, 350.0, 350.0]));
    assert!(close(p.meta.filament_density, 1.27, 1e-5));
    assert_eq!(p.meta.filament_cost_per_kg, Some(22.0));
    assert_eq!(p.meta.slicer_time, Some(754.0));
    assert_eq!(p.nozzle_temps.first().map(|t| t.1), Some(215.0));
    for k in [
        Kind::Skirt,
        Kind::OuterWall,
        Kind::InnerWall,
        Kind::Infill,
        Kind::SolidInfill,
        Kind::TopSurface,
    ] {
        assert!(p.stats.per_kind[k as usize].moves > 0, "no {k:?} moves");
    }
    assert_eq!(p.stats.per_kind[Kind::Unknown as usize].moves, 0);
    let (min, max) = p.stats.bounds.unwrap();
    assert!(
        close(min[0], 48.0, 0.01) && close(max[0], 72.0, 0.01),
        "{min:?} {max:?}"
    );
    assert!(close(min[2], 0.2, 1e-4) && close(max[2], 1.2, 1e-4));
    let wall = p.moves.iter().find(|m| m.kind == Kind::OuterWall).unwrap();
    assert!(close(wall.width_mm(), 0.45, 0.001) && close(wall.height_mm(), 0.2, 0.001));
    assert_eq!(p.times.len(), p.moves.len());
    let layer_time: f32 = p.layers.iter().map(|l| l.time).sum();
    assert!(close(layer_time, p.stats.time as f32, 0.05));
    // Every move is in exactly one layer range.
    for (i, l) in p.layers.iter().enumerate() {
        assert!(l.first < l.end);
        assert!(p.moves[l.first as usize..l.end as usize]
            .iter()
            .all(|m| m.layer as usize == i));
    }
}

#[test]
fn the_same_part_reads_the_same_in_every_style() {
    let orca = corpus("cylinder-orca.gcode");
    let cura = corpus("cylinder-cura.gcode");
    let plain = corpus("cylinder-plain.gcode");
    let arcs = corpus("cylinder-arcs.gcode");

    assert_eq!(cura.meta.flavor, Flavor::Marlin);
    assert_eq!(cura.meta.slicer.as_deref(), Some("Cura 5.8.0"));
    assert_eq!(cura.meta.slicer_time, Some(1234.0));
    assert!(cura.meta.has_layer_comments);
    assert!(!plain.meta.has_type_comments && plain.meta.types_guessed);

    for p in [&cura, &plain, &arcs] {
        assert_eq!(p.layers.len(), 6);
        let rel = (p.stats.filament_mm - orca.stats.filament_mm).abs() / orca.stats.filament_mm;
        assert!(rel < 0.01, "filament differs by {:.2}%", rel * 100.0);
        let (min, max) = p.stats.bounds.unwrap();
        let (omin, omax) = orca.stats.bounds.unwrap();
        for a in 0..3 {
            assert!(close(min[a], omin[a], 0.02) && close(max[a], omax[a], 0.02));
        }
    }
    // Same geometry and speeds, different acceleration settings: times are
    // in the same range but not equal.
    assert!(orca.stats.time > 20.0 && cura.stats.time > orca.stats.time);

    // Guessing: the rings are walls, the zigzag is infill.
    assert!(plain.stats.per_kind[Kind::Wall as usize].moves > 100);
    assert!(plain.stats.per_kind[Kind::Infill as usize].moves > 50);
    assert_eq!(plain.stats.per_kind[Kind::Unknown as usize].moves, 0);
    assert_eq!(
        plain.stats.per_kind[Kind::Wall as usize].moves,
        orca.stats.per_kind[Kind::Skirt as usize].moves
            + orca.stats.per_kind[Kind::OuterWall as usize].moves
            + orca.stats.per_kind[Kind::InnerWall as usize].moves
    );
}

#[test]
fn prusaslicer_and_bambu_comment_forms() {
    let g = b"; generated by PrusaSlicer 2.8.1+linux-x64-GTK3 on 2026-01-02 at 10:00:00 UTC\nM83\n;LAYER_CHANGE\n;Z:0.2\n;HEIGHT:0.2\nG1 Z0.2 F600\n;TYPE:External perimeter\n;WIDTH:0.45\nG1 X10 E0.4 F1200\n;TYPE:Bridge infill\nG1 X20 E0.4\n; CHANGE_LAYER\n; Z_HEIGHT: 0.4\nG1 Z0.4\n; FEATURE: Sparse infill\nG1 X30 E0.4\n; estimated printing time (normal mode) = 1h 2m 3s\n; estimated printing time (silent mode) = 2h 0m 0s\n; bed_shape = 0x0,250x0,250x210,0x210\n; filament_diameter = 2.85\n";
    let p = parse_bytes(g);
    assert_eq!(
        p.meta.slicer.as_deref(),
        Some("PrusaSlicer 2.8.1+linux-x64-GTK3")
    );
    assert_eq!(p.meta.slicer_time, Some(3723.0));
    assert_eq!(p.meta.bed, Some([0.0, 0.0, 250.0, 210.0]));
    assert!(close(p.meta.filament_diameter, 2.85, 1e-5));
    let kinds: Vec<Kind> = p
        .moves
        .iter()
        .filter(|m| m.kind.is_extrusion())
        .map(|m| m.kind)
        .collect();
    assert_eq!(kinds, vec![Kind::OuterWall, Kind::Bridge, Kind::Infill]);
    assert_eq!(p.layers.len(), 2);
}

#[test]
fn reprapfirmware_is_recognised() {
    let p = parse_bytes(b"M572 D0 S0.05\nG10 P0 S210 R180\nG1 X10 F600\n");
    assert_eq!(p.meta.flavor, Flavor::RepRapFirmware);
    // G10 with parameters is a tool setting there, not a retraction.
    assert_eq!(p.stats.retractions, 0);
}

#[test]
fn empty_and_junk_input_do_not_panic() {
    for input in [
        &b""[..],
        b"\n\n\n",
        b";only a comment",
        b"G1",
        b"G1 X",
        b"G2 X1",
        b"\xff\xfe\x00garbage\nG1 Xnan Yinf E-\n",
        b"M106 P1 S255\nUNKNOWN_MACRO A=B\nT0\n",
    ] {
        let p = parse_bytes(input);
        assert_eq!(p.times.len(), p.moves.len());
        assert!(p.stats.time.is_finite());
    }
}

/// Real PrusaSlicer 2.9 output: our totals must agree with the figures the
/// slicer wrote into the same file.
#[test]
fn real_prusaslicer_files_match_the_slicers_own_numbers() {
    let cases = [
        ("cube-klipper.gcode", Flavor::Klipper, 66),
        ("cube-rrf-abs.gcode", Flavor::RepRapFirmware, 66),
        ("cyl-arcs.gcode", Flavor::Klipper, 40),
        ("table-fwretract.gcode", Flavor::Klipper, 43),
    ];
    for (name, flavor, layers) in cases {
        let path = format!("{}/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        let p = parse_bytes(text.as_bytes());
        assert_eq!(p.meta.flavor, flavor, "{name}");
        assert_eq!(p.layers.len(), layers, "{name}");
        assert_eq!(
            p.meta.slicer.as_deref(),
            Some("PrusaSlicer 2.9.6"),
            "{name}"
        );
        assert!(
            p.meta.has_type_comments || name == "table-fwretract.gcode",
            "{name}"
        );

        let used: f64 = text
            .lines()
            .find_map(|l| l.strip_prefix("; filament used [mm] = "))
            .and_then(|v| v.trim().parse().ok())
            .unwrap();
        let rel = (p.stats.filament_mm - used).abs() / used;
        assert!(
            rel < 0.002,
            "{name}: filament {} vs slicer {used}",
            p.stats.filament_mm
        );

        let slicer_time = p.meta.slicer_time.unwrap() as f64;
        let rel = (p.stats.time - slicer_time).abs() / slicer_time;
        assert!(
            rel < 0.10,
            "{name}: time {} vs slicer {slicer_time}",
            p.stats.time
        );

        assert_eq!(p.stats.per_kind[Kind::Unknown as usize].moves, 0, "{name}");
        let (min, max) = p.stats.bounds.unwrap();
        assert!(
            min[0] > 50.0 && max[0] < 150.0 && min[2] > 0.1 && max[2] < 21.0,
            "{name}"
        );
    }
    // Arcs: the arc-fitted cylinder has G2/G3 and still measures 30 mm across.
    let arcs = corpus("cyl-arcs.gcode");
    let wall: Vec<_> = arcs
        .moves
        .iter()
        .filter(|m| m.kind == Kind::OuterWall && m.layer == 20)
        .collect();
    let (min, max) = wall.iter().fold((f32::MAX, f32::MIN), |(lo, hi), m| {
        (lo.min(m.x), hi.max(m.x))
    });
    assert!(
        close(max - min, 30.0 - 0.45, 0.1),
        "outer wall spans {}",
        max - min
    );
}
