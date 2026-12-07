//! Each edit is applied to real PrusaSlicer output (and small hand-written
//! cases), the result is parsed again, and the parsed print must show
//! exactly the requested change and nothing else.

use gc_edit::*;
use gc_gcode::{parse_bytes, Kind, Print};

fn corpus(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../gc-gcode/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

struct Doc {
    text: Vec<u8>,
    starts: Vec<usize>,
    print: Print,
    sections: Sections,
}

fn doc(text: Vec<u8>) -> Doc {
    let starts = line_starts(&text);
    let print = parse_bytes(&text);
    let sections = sections(&text, &starts, &print);
    Doc {
        text,
        starts,
        print,
        sections,
    }
}

/// Where the nozzle is when the body begins.
fn start_pos(d: &Doc) -> [f64; 2] {
    let line = d.sections.body_start as u32 + 1;
    let i = d.print.moves.partition_point(|m| m.line < line);
    let p = d.print.move_start(i);
    [p[0] as f64, p[1] as f64]
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn bounds(p: &Print) -> ([f32; 3], [f32; 3]) {
    p.stats.bounds.unwrap()
}

/// Bounds of the extrusions in the print body only.
fn body_bounds(d: &Doc) -> ([f64; 2], [f64; 2]) {
    let (lo, hi) = (d.sections.body_start as u32 + 1, d.sections.body_end as u32);
    let mut min = [f64::MAX; 2];
    let mut max = [f64::MIN; 2];
    for (i, m) in d.print.moves.iter().enumerate() {
        if m.kind.is_extrusion() && m.line >= lo && m.line <= hi {
            let s = d.print.move_start(i);
            for a in 0..2 {
                min[a] = min[a].min(s[a] as f64).min(m.pos()[a] as f64);
                max[a] = max[a].max(s[a] as f64).max(m.pos()[a] as f64);
            }
        }
    }
    (min, max)
}

const FILES: [&str; 5] = [
    "cube-klipper.gcode",
    "cube-rrf-abs.gcode",
    "cyl-arcs.gcode",
    "table-fwretract.gcode",
    "cylinder-cura.gcode",
];

#[test]
fn sections_of_prusaslicer_output() {
    let d = doc(corpus("cube-klipper.gcode"));
    let s = &d.sections;
    assert_eq!(s.layer_starts.len(), d.print.layers.len());
    let line = |i: usize| {
        String::from_utf8_lossy(&d.text[d.starts[i]..d.starts[i + 1]])
            .trim_end()
            .to_string()
    };
    assert_eq!(line(s.body_start), ";LAYER_CHANGE");
    // Every later layer starts at its own layer-change comment.
    for &at in &s.layer_starts[1..] {
        assert_eq!(line(at), ";LAYER_CHANGE");
    }
    assert!(s.layer_starts.windows(2).all(|w| w[0] < w[1]));
    // The end G-code starts with the fan going off, after the last wipe.
    assert!(line(s.body_end).starts_with("M107"), "{}", line(s.body_end));
    assert!(s.body_end > *s.layer_starts.last().unwrap());
    assert_eq!(s.layer_of_line(s.body_start), Some(0));
    assert_eq!(s.layer_of_line(s.layer_starts[5] + 3), Some(5));
    assert_eq!(s.layer_of_line(0), None);
    assert_eq!(s.layers(2, 4), s.layer_starts[2]..s.layer_starts[5]);
    assert_eq!(s.layers(0, 999).end, s.body_end);
}

#[test]
fn moving_shifts_the_body_and_nothing_else() {
    for name in FILES {
        let d = doc(corpus(name));
        let t = Transform {
            dx: 12.5,
            dy: -7.25,
            ..Default::default()
        };
        let out = doc(transform_xy(
            &d.text,
            &d.starts,
            d.sections.body(),
            start_pos(&d),
            &t,
        ));
        assert_eq!(out.print.moves.len(), d.print.moves.len(), "{name}");
        assert_eq!(out.print.layers.len(), d.print.layers.len(), "{name}");
        let (min0, max0) = body_bounds(&d);
        let (min1, max1) = body_bounds(&out);
        assert!(
            close(min1[0], min0[0] + 12.5, 0.002) && close(max1[0], max0[0] + 12.5, 0.002),
            "{name}"
        );
        assert!(
            close(min1[1], min0[1] - 7.25, 0.002) && close(max1[1], max0[1] - 7.25, 0.002),
            "{name}"
        );
        assert!(
            close(out.print.stats.filament_mm, d.print.stats.filament_mm, 1e-3),
            "{name}"
        );
        assert_eq!(bounds(&out.print).1[2], bounds(&d.print).1[2], "{name}");
        // Start and end G-code are byte-for-byte the same.
        let (a, b) = (&d.sections, &out.sections);
        assert_eq!(
            &d.text[..d.starts[a.body_start]],
            &out.text[..out.starts[b.body_start]],
            "{name}"
        );
        assert_eq!(
            &d.text[d.starts[a.body_end]..],
            &out.text[out.starts[b.body_end]..],
            "{name}"
        );
        // Moving back restores the original coordinates.
        let back = Transform {
            dx: -12.5,
            dy: 7.25,
            ..Default::default()
        };
        let again = doc(transform_xy(
            &out.text,
            &out.starts,
            out.sections.body(),
            start_pos(&out),
            &back,
        ));
        for (m0, m2) in d.print.moves.iter().zip(&again.print.moves) {
            assert!(
                close(m0.x as f64, m2.x as f64, 0.002) && close(m0.y as f64, m2.y as f64, 0.002),
                "{name}"
            );
        }
    }
}

#[test]
fn rotating_a_quarter_turn_swaps_width_and_depth() {
    for name in [
        "table-fwretract.gcode",
        "cyl-arcs.gcode",
        "cube-rrf-abs.gcode",
    ] {
        let d = doc(corpus(name));
        let (min0, max0) = body_bounds(&d);
        let pivot = [(min0[0] + max0[0]) / 2.0, (min0[1] + max0[1]) / 2.0];
        let t = Transform {
            rotate_deg: 90.0,
            pivot,
            ..Default::default()
        };
        let out = doc(transform_xy(
            &d.text,
            &d.starts,
            d.sections.body(),
            start_pos(&d),
            &t,
        ));
        let (min1, max1) = body_bounds(&out);
        assert!(
            close(max1[0] - min1[0], max0[1] - min0[1], 0.01),
            "{name}: {min0:?} {max0:?} -> {min1:?} {max1:?}"
        );
        assert!(close(max1[1] - min1[1], max0[0] - min0[0], 0.01), "{name}");
        // Still centred on the same spot, same filament, same path lengths.
        assert!(close((min1[0] + max1[0]) / 2.0, pivot[0], 0.01), "{name}");
        assert!(close((min1[1] + max1[1]) / 2.0, pivot[1], 0.01), "{name}");
        assert!(
            close(out.print.stats.filament_mm, d.print.stats.filament_mm, 1e-3),
            "{name}"
        );
        // Travel inside the print is the same length; only the hops from the
        // start G-code and to the end G-code differ.
        assert!(
            close(out.print.stats.travel_mm, d.print.stats.travel_mm, 250.0),
            "{name}"
        );
        assert_eq!(out.print.moves.len(), d.print.moves.len(), "{name}");
        // Every body point is the rotated original point (arcs included).
        let (lo, hi) = (d.sections.body_start as u32 + 1, d.sections.body_end as u32);
        let mut checked = 0;
        for (m0, m1) in d.print.moves.iter().zip(&out.print.moves) {
            if m0.line > lo && m0.line <= hi && m0.kind.is_extrusion() {
                let (x, y) = t.point(m0.x as f64, m0.y as f64);
                assert!(
                    close(x, m1.x as f64, 0.03) && close(y, m1.y as f64, 0.03),
                    "{name} line {}",
                    m0.line
                );
                checked += 1;
            }
        }
        assert!(checked > 1000, "{name}");
    }
}

#[test]
fn an_odd_angle_keeps_lengths() {
    let d = doc(corpus("cube-klipper.gcode"));
    let t = Transform {
        rotate_deg: 33.0,
        pivot: [100.0, 100.0],
        dx: 3.0,
        ..Default::default()
    };
    let out = doc(transform_xy(
        &d.text,
        &d.starts,
        d.sections.body(),
        start_pos(&d),
        &t,
    ));
    assert!(close(
        out.print.stats.filament_mm,
        d.print.stats.filament_mm,
        1e-3
    ));
    assert!(close(
        out.print.stats.time,
        d.print.stats.time,
        d.print.stats.time * 0.01
    ));
    // Widths computed from E and path length are unchanged.
    for (m0, m1) in d.print.moves.iter().zip(&out.print.moves) {
        assert!((m0.width as i32 - m1.width as i32).abs() <= 1);
    }
}

#[test]
fn scaling_grows_the_part_and_the_filament() {
    for name in [
        "cube-klipper.gcode",
        "cube-rrf-abs.gcode",
        "cylinder-cura.gcode",
    ] {
        let d = doc(corpus(name));
        let (min0, max0) = body_bounds(&d);
        let pivot = [(min0[0] + max0[0]) / 2.0, (min0[1] + max0[1]) / 2.0];
        let t = Transform {
            scale: 1.5,
            pivot,
            ..Default::default()
        };
        let out = doc(transform_xy(
            &d.text,
            &d.starts,
            d.sections.body(),
            start_pos(&d),
            &t,
        ));
        let (min1, max1) = body_bounds(&out);
        assert!(
            close(max1[0] - min1[0], (max0[0] - min0[0]) * 1.5, 0.01),
            "{name}"
        );
        assert!(
            close(max1[1] - min1[1], (max0[1] - min0[1]) * 1.5, 0.01),
            "{name}"
        );
        // Filament in the body grows by the same factor; retractions do not.
        let body_e = |d: &Doc| -> f64 {
            let (lo, hi) = (d.sections.body_start as u32 + 1, d.sections.body_end as u32);
            d.print
                .moves
                .iter()
                .filter(|m| m.kind.is_extrusion() && m.line >= lo && m.line <= hi)
                .map(|m| m.e as f64)
                .sum()
        };
        assert!(
            close(body_e(&out), body_e(&d) * 1.5, body_e(&d) * 2e-3),
            "{name}: {} vs {}",
            body_e(&out),
            body_e(&d)
        );
        let retract = |p: &Print| -> f64 {
            p.moves
                .iter()
                .filter(|m| m.kind == Kind::Retract)
                .map(|m| m.e as f64)
                .sum()
        };
        assert!(
            close(retract(&out.print), retract(&d.print), 0.01),
            "{name}"
        );
        assert_eq!(
            out.print.stats.retractions, d.print.stats.retractions,
            "{name}"
        );
    }
}

#[test]
fn klipper_object_outlines_follow_the_move() {
    let text = b"EXCLUDE_OBJECT_DEFINE NAME=cube CENTER=100,100 POLYGON=[[90,90],[110,90],[110,110],[90,110]]\nM83\n;LAYER_CHANGE\nG1 Z0.2 F600\nG1 X90 Y90 F6000\nG1 X110 Y90 E1 F1200\nM107\n".to_vec();
    let d = doc(text);
    let t = Transform {
        dx: 10.0,
        dy: 5.0,
        ..Default::default()
    };
    let out = transform_xy(&d.text, &d.starts, d.sections.body(), start_pos(&d), &t);
    let s = String::from_utf8(out).unwrap();
    assert!(
        s.contains("CENTER=110,105 POLYGON=[[100,95],[120,95],[120,115],[100,115]]"),
        "{s}"
    );
    assert!(s.contains("G1 X120 Y95 E1 F1200"), "{s}");
}

#[test]
fn rotation_adds_the_missing_axis() {
    let text = b"M83\n;LAYER_CHANGE\nG1 Z0.2 F600\nG1 X10 Y10 F6000\nG1 X20 E1 F1200\nG91\nG1 X5 E1\nG90\nM107\n".to_vec();
    let d = doc(text);
    let t = Transform {
        rotate_deg: 90.0,
        pivot: [10.0, 10.0],
        ..Default::default()
    };
    let s = String::from_utf8(transform_xy(
        &d.text,
        &d.starts,
        d.sections.body(),
        start_pos(&d),
        &t,
    ))
    .unwrap();
    // (20,10) turned a quarter around (10,10) is (10,20); the relative move
    // of +5 in X becomes +5 in Y.
    assert!(s.contains("G1 X10 E1 F1200 Y20\n"), "{s}");
    assert!(s.contains("G1 X0 E1 Y5\n"), "{s}");
}

#[test]
fn speed_changes_only_the_chosen_layers() {
    for name in ["cube-klipper.gcode", "cylinder-cura.gcode"] {
        let d = doc(corpus(name));
        let range = d.sections.layers(2, 4);
        let out = doc(scale_speed(&d.text, &d.starts, range, 0.5));
        assert_eq!(out.print.layers.len(), d.print.layers.len(), "{name}");
        // The two inserted feed lines add no moves.
        assert_eq!(out.print.moves.len(), d.print.moves.len(), "{name}");
        for (m0, m1) in d.print.moves.iter().zip(&out.print.moves) {
            let inside = (2..=4).contains(&m0.layer);
            let moving = !matches!(m0.kind, Kind::Retract | Kind::Unretract);
            if inside && moving {
                assert!(
                    close(m1.feed as f64, m0.feed as f64 * 0.5, 0.02),
                    "{name} line {}: {} -> {}",
                    m0.line,
                    m0.feed,
                    m1.feed
                );
            } else if !inside {
                assert!(
                    close(m1.feed as f64, m0.feed as f64, 1e-3),
                    "{name} line {}: {} -> {}",
                    m0.line,
                    m0.feed,
                    m1.feed
                );
            }
        }
        for l in 0..d.print.layers.len() {
            let (t0, t1) = (d.print.layers[l].time, out.print.layers[l].time);
            if (2..=4).contains(&l) {
                assert!(t1 > t0 * 1.5, "{name} layer {l}: {t0} -> {t1}");
            } else if l != 1 && l != 5 {
                // (Neighbours can shift by the speed they enter or leave with.)
                assert!((t1 - t0).abs() < 0.05, "{name} layer {l}: {t0} -> {t1}");
            }
        }
        assert!(
            close(out.print.stats.filament_mm, d.print.stats.filament_mm, 1e-6),
            "{name}"
        );
    }
}

#[test]
fn flow_changes_only_the_chosen_layers() {
    for name in [
        "cube-klipper.gcode",
        "cube-rrf-abs.gcode",
        "cylinder-cura.gcode",
    ] {
        let d = doc(corpus(name));
        let range = d.sections.layers(3, 6);
        let out = doc(scale_flow(&d.text, &d.starts, range, 1.1));
        assert_eq!(out.print.moves.len(), d.print.moves.len(), "{name}");
        let per_layer = |p: &Print, l: u32| -> f64 {
            p.moves
                .iter()
                .filter(|m| m.layer == l && m.kind.is_extrusion())
                .map(|m| m.e as f64)
                .sum()
        };
        for l in 0..d.print.layers.len() as u32 {
            let (e0, e1) = (per_layer(&d.print, l), per_layer(&out.print, l));
            let want = if (3..=6).contains(&l) { e0 * 1.1 } else { e0 };
            assert!(
                close(e1, want, e0 * 2e-3 + 1e-3),
                "{name} layer {l}: {e0} -> {e1}, wanted {want}"
            );
        }
        // Retractions and positions are untouched.
        for (m0, m1) in d.print.moves.iter().zip(&out.print.moves) {
            assert_eq!(m0.pos(), m1.pos(), "{name}");
            if m0.kind == Kind::Retract {
                assert!(
                    close(m0.e as f64, m1.e as f64, 2e-4),
                    "{name} line {}",
                    m0.line
                );
            }
        }
    }
}

#[test]
fn flow_then_inverse_flow_gives_back_the_same_extrusion() {
    let d = doc(corpus("cube-rrf-abs.gcode"));
    let all = 0..d.sections.lines;
    let up = doc(scale_flow(&d.text, &d.starts, all, 1.25));
    assert!(close(
        up.print.stats.filament_mm,
        d.print.stats.filament_mm * 1.25,
        0.5
    ));
    let down = doc(scale_flow(&up.text, &up.starts, 0..up.sections.lines, 0.8));
    assert!(close(
        down.print.stats.filament_mm,
        d.print.stats.filament_mm,
        0.05
    ));
}

#[test]
fn nozzle_temperature_for_the_whole_file() {
    let d = doc(corpus("cube-klipper.gcode"));
    let before: Vec<f32> = d.print.nozzle_temps.iter().map(|t| t.1).collect();
    assert!(before.iter().any(|t| *t > 0.0));
    let out = doc(set_temperature(
        &d.text,
        &d.starts,
        0..d.sections.lines,
        Heater::Nozzle,
        235.0,
    )
    .unwrap());
    for (_, t) in &out.print.nozzle_temps {
        assert!(*t == 235.0 || *t == 0.0, "{t}");
    }
    assert_eq!(out.print.nozzle_temps.len(), d.print.nozzle_temps.len());
    // The bed is not touched, and the moves are the same.
    assert_eq!(out.print.bed_temps, d.print.bed_temps);
    assert_eq!(out.print.moves.len(), d.print.moves.len());

    // This PrusaSlicer profile has no heated bed, which must be reported.
    assert!(set_temperature(&d.text, &d.starts, 0..d.sections.lines, Heater::Bed, 70.0).is_err());
    let d = doc(corpus("cylinder-cura.gcode"));
    let bed =
        doc(set_temperature(&d.text, &d.starts, 0..d.sections.lines, Heater::Bed, 70.0).unwrap());
    assert!(bed
        .print
        .bed_temps
        .iter()
        .all(|t| t.1 == 70.0 || t.1 == 0.0));
    assert!(bed.print.bed_temps.iter().any(|t| t.1 == 70.0));
    assert_eq!(bed.print.nozzle_temps, d.print.nozzle_temps);
}

#[test]
fn nozzle_temperature_for_a_layer_range_goes_back_afterwards() {
    let d = doc(corpus("cube-klipper.gcode"));
    let range = d.sections.layers(10, 19);
    let out = doc(set_temperature(&d.text, &d.starts, range, Heater::Nozzle, 190.0).unwrap());
    let temps = out.print.nozzle_temp_per_move();
    let original = d.print.nozzle_temp_per_move();
    for (i, m) in out.print.moves.iter().enumerate() {
        if m.kind.is_extrusion() {
            let want = if (10..=19).contains(&m.layer) {
                190.0
            } else {
                original[i]
            };
            assert_eq!(temps[i], want, "layer {} line {}", m.layer, m.line);
        }
    }
}

#[test]
fn klipper_macro_temperatures_are_changed_too() {
    let text = b"START_PRINT EXTRUDER_TEMP=215 BED_TEMP=60\nSET_HEATER_TEMPERATURE HEATER=extruder TARGET=210\nM83\nG1 Z0.2\nG1 X10 E1 F600\n";
    let starts = line_starts(text);
    let out =
        String::from_utf8(set_temperature(text, &starts, 0..5, Heater::Nozzle, 240.0).unwrap())
            .unwrap();
    assert!(
        out.contains("START_PRINT EXTRUDER_TEMP=240 BED_TEMP=60\n"),
        "{out}"
    );
    assert!(out.contains("HEATER=extruder TARGET=240\n"), "{out}");
    let out = String::from_utf8(set_temperature(text, &starts, 0..5, Heater::Bed, 75.0).unwrap())
        .unwrap();
    assert!(
        out.contains("START_PRINT EXTRUDER_TEMP=215 BED_TEMP=75\n"),
        "{out}"
    );
    // Nothing to change is reported, not silently ignored.
    assert!(set_temperature(
        b"G1 X1\n",
        &line_starts(b"G1 X1\n"),
        0..1,
        Heater::Bed,
        60.0
    )
    .is_err());
}

#[test]
fn fan_for_a_layer_range() {
    let d = doc(corpus("cube-klipper.gcode"));
    let range = d.sections.layers(5, 9);
    let out = doc(set_fan(&d.text, &d.starts, range, 40.0));
    assert_eq!(out.print.moves.len(), d.print.moves.len());
    for (m0, m1) in d.print.moves.iter().zip(&out.print.moves) {
        if !m1.kind.is_extrusion() {
            continue;
        }
        if (5..=9).contains(&m1.layer) {
            assert_eq!(m1.fan, 102, "layer {} line {}", m1.layer, m1.line);
        } else {
            assert_eq!(m1.fan, m0.fan, "layer {} line {}", m1.layer, m1.line);
        }
    }
    // Fan off for a range uses M107 and still restores afterwards.
    let off = doc(set_fan(&d.text, &d.starts, d.sections.layers(5, 9), 0.0));
    assert!(off
        .print
        .moves
        .iter()
        .filter(|m| (5..=9).contains(&m.layer) && m.kind.is_extrusion())
        .all(|m| m.fan == 0));
    let after = off
        .print
        .moves
        .iter()
        .find(|m| m.layer == 10 && m.kind.is_extrusion())
        .unwrap();
    let wanted = d
        .print
        .moves
        .iter()
        .find(|m| m.layer == 10 && m.kind.is_extrusion())
        .unwrap();
    assert_eq!(after.fan, wanted.fan);
}

#[test]
fn pause_is_inserted_at_the_layer_and_can_be_removed() {
    let d = doc(corpus("cube-klipper.gcode"));
    let at = d.sections.layer_starts[12];
    let text = insert_block(
        &d.text,
        &d.starts,
        at,
        "pause",
        pause_command(d.print.meta.flavor),
    );
    let out = doc(text);
    assert_eq!(out.print.moves.len(), d.print.moves.len());
    let found = list_insertions(&out.text, &out.starts);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].label, "pause");
    assert_eq!(found[0].body, "PAUSE\n");
    assert_eq!(found[0].lines, at..at + 3);
    // It sits between layer 12 (1-based) and 13: after every move of the
    // layer below, before every move of the layer it was asked for.
    let pause_line = (at + 2) as u32;
    assert!(out
        .print
        .moves
        .iter()
        .filter(|m| m.layer < 12)
        .all(|m| m.line < pause_line));
    assert!(out
        .print
        .moves
        .iter()
        .filter(|m| m.layer >= 12)
        .all(|m| m.line > pause_line));
    assert_eq!(out.sections.layer_of_line(at), Some(11));

    let removed = remove_lines(&out.text, &out.starts, found[0].lines.clone());
    assert_eq!(removed, d.text);
}

#[test]
fn several_insertions_and_multi_line_bodies() {
    let d = doc(corpus("cylinder-cura.gcode"));
    let a = insert_block(
        &d.text,
        &d.starts,
        d.sections.layer_starts[2],
        "filament change",
        "M600",
    );
    let da = doc(a);
    let b = insert_block(
        &da.text,
        &da.starts,
        da.sections.layer_starts[4],
        "custom",
        "M117 Insert the nut\nM0\n",
    );
    let db = doc(b);
    let found = list_insertions(&db.text, &db.starts);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].label, "filament change");
    assert_eq!(found[1].body, "M117 Insert the nut\nM0\n");
    assert_eq!(db.print.layers.len(), d.print.layers.len());
    assert_eq!(db.sections.layer_of_line(found[1].lines.start), Some(3));
}

#[test]
fn start_and_end_gcode_can_be_replaced() {
    let d = doc(corpus("cube-klipper.gcode"));
    let new_end = "M104 S0\nM140 S0\nG28 X\nM84\n";
    let text = replace_lines(&d.text, &d.starts, d.sections.end_gcode(), new_end);
    let out = doc(text);
    assert!(out.text.ends_with(new_end.as_bytes()));
    assert_eq!(out.sections.body_end, d.sections.body_end);
    assert_eq!(out.print.stats.filament_mm, d.print.stats.filament_mm);

    let new_start = "START_PRINT EXTRUDER_TEMP=215 BED_TEMP=60\nG90\nM83";
    let text = replace_lines(&d.text, &d.starts, d.sections.start_gcode(), new_start);
    let out = doc(text);
    assert!(out
        .text
        .starts_with(b"START_PRINT EXTRUDER_TEMP=215 BED_TEMP=60\nG90\nM83\n;LAYER_CHANGE\n"));
    assert_eq!(out.sections.body_start, 3);
    assert_eq!(out.print.layers.len(), d.print.layers.len());
}

#[test]
fn single_line_edits() {
    let text = b"G28\nG1 X10 F600\nG1 X20\n";
    let starts = line_starts(text);
    assert_eq!(
        replace_lines(text, &starts, 1..2, "G1 X15 F900"),
        b"G28\nG1 X15 F900\nG1 X20\n"
    );
    assert_eq!(remove_lines(text, &starts, 1..2), b"G28\nG1 X20\n");
    assert_eq!(
        replace_lines(text, &starts, 3..3, "M84"),
        b"G28\nG1 X10 F600\nG1 X20\nM84"
    );
    assert_eq!(
        replace_lines(text, &starts, 1..1, "M117 hi\n"),
        b"G28\nM117 hi\nG1 X10 F600\nG1 X20\n"
    );
    // A file without a final newline.
    let text = b"G28\nG1 X10";
    let starts = line_starts(text);
    assert_eq!(
        replace_lines(text, &starts, 2..2, "M84\n"),
        b"G28\nG1 X10\nM84\n"
    );
}

#[test]
fn files_without_extrusion_have_no_body() {
    let d = doc(b"G28\nG1 X10 F600\n".to_vec());
    assert_eq!(d.sections.body(), 2..2);
    assert!(d.sections.layer_starts.is_empty());
    let out = transform_xy(
        &d.text,
        &d.starts,
        d.sections.body(),
        [0.0, 0.0],
        &Transform {
            dx: 5.0,
            ..Default::default()
        },
    );
    assert_eq!(out, d.text);
}
