use gc_slice::{cut, read_stl, slice, Settings, Triangle};

/// A block from corner to corner, its faces looking outward.
fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<Triangle> {
    let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
    let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect()
}

fn area(shapes: &gc_slice::Shapes) -> f64 {
    shapes
        .iter()
        .flatten()
        .map(|c| (0..c.len()).map(|i| c[i][0] * c[(i + 1) % c.len()][1] - c[(i + 1) % c.len()][0] * c[i][1]).sum::<f64>() / 2.0)
        .sum()
}

#[test]
fn a_block_is_cut_to_its_outline() {
    let shapes = cut(&block([0.0; 3], [20.0, 10.0, 5.0]), 2.5);
    assert_eq!(shapes.len(), 1);
    assert!((area(&shapes) - 200.0).abs() < 1e-6, "{}", area(&shapes));
    // Above its top there is nothing.
    assert!(cut(&block([0.0; 3], [20.0, 10.0, 5.0]), 5.5).is_empty());
}

#[test]
fn a_full_block_takes_the_plastic_of_its_volume() {
    let settings = Settings { infill: 100.0, skirt: false, ..Settings::default() };
    let sliced = slice(&block([0.0; 3], [20.0, 20.0, 10.0]), &settings).unwrap();
    assert_eq!(sliced.layers, 50);
    let thread = std::f64::consts::PI * (1.75f64 / 2.0).powi(2);
    let printed = sliced.filament_mm * thread;
    assert!((printed / 4000.0 - 1.0).abs() < 0.06, "printed {printed} mm3 of 4000");
}

#[test]
fn a_hollow_block_has_closed_layers_and_open_ones() {
    let settings = Settings { infill: 15.0, ..Settings::default() };
    let sliced = slice(&block([0.0; 3], [30.0, 30.0, 10.0]), &settings).unwrap();
    let kinds_of = |layer: usize| {
        let text: Vec<&str> = sliced.gcode.split(";LAYER_CHANGE").collect();
        let l = text[layer + 1];
        (l.contains(";TYPE:Solid infill"), l.contains(";TYPE:Internal infill"), l.contains(";TYPE:Skirt"))
    };
    assert_eq!(kinds_of(0), (true, false, true));
    assert_eq!(kinds_of(3), (true, false, false));
    assert_eq!(kinds_of(4), (false, true, false));
    assert_eq!(kinds_of(44), (false, true, false));
    assert_eq!(kinds_of(45), (true, false, false));
    assert_eq!(kinds_of(49), (true, false, false));
    // Every printed move stays inside the block (set down in the middle
    // of the bed) and pushes plastic out, never in.
    let after_first = sliced.gcode.splitn(3, ";LAYER_CHANGE").nth(2).unwrap();
    for line in after_first.lines().filter(|l| l.starts_with("G1 X") && l.contains(" E")) {
        let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok()).unwrap();
        assert!((94.9..=125.1).contains(&num('X')) && (94.9..=125.1).contains(&num('Y')), "{line}");
        assert!(num('E') > 0.0, "{line}");
    }
}

#[test]
fn an_stl_is_read_in_both_its_forms() {
    let text = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid a\n";
    assert_eq!(read_stl(text.as_bytes()).unwrap(), vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
    let mut binary = vec![0u8; 80];
    binary.extend(1u32.to_le_bytes());
    binary.extend([0.0f32; 3].iter().flat_map(|f| f.to_le_bytes()));
    for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        binary.extend(v.iter().flat_map(|f| f.to_le_bytes()));
    }
    binary.extend([0u8; 2]);
    assert_eq!(read_stl(&binary).unwrap().len(), 1);
    assert!(read_stl(b"hello").is_err());
}
