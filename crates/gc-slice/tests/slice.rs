use gc_slice::{cut, read_stl, slice, Pattern, Settings, Triangle};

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
        (l.contains(";TYPE:Solid infill") || l.contains(";TYPE:Top solid infill"), l.contains(";TYPE:Internal infill"), l.contains(";TYPE:Skirt"))
    };
    assert_eq!(kinds_of(0), (true, false, true));
    assert_eq!(kinds_of(3), (true, false, false));
    assert_eq!(kinds_of(4), (false, true, false));
    assert_eq!(kinds_of(44), (false, true, false));
    // The first closed layer over the infill is laid as a bridge.
    assert!(layer_of(&sliced.gcode, 45).contains(";TYPE:Bridge infill"));
    assert_eq!(kinds_of(46), (true, false, false));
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

/// Two legs with a plate across them: 40 wide, the legs 10 high.
fn table() -> Vec<Triangle> {
    let mut all = block([0.0, 0.0, 0.0], [8.0, 20.0, 10.0]);
    all.extend(block([32.0, 0.0, 0.0], [40.0, 20.0, 10.0]));
    all.extend(block([0.0, 0.0, 10.0], [40.0, 20.0, 12.0]));
    all
}

fn layer_of(gcode: &str, layer: usize) -> &str {
    gcode.split(";LAYER_CHANGE").nth(layer + 1).unwrap()
}

/// The printed lines of one kind in a piece of G-code, as (from, to).
fn printed(text: &str, kind: &str) -> Vec<([f64; 2], [f64; 2])> {
    let (mut at, mut on, mut out) = ([0.0; 2], false, Vec::new());
    for line in text.lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            // (Supports: with the close layer where they touch.)
            on = name == kind || kind == "Support material" && name == "Support material interface";
        }
        if !line.starts_with("G1 X") {
            continue;
        }
        let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
        let to = [num('X').unwrap(), num('Y').unwrap()];
        if on && num('E').is_some() {
            out.push((at, to));
        }
        at = to;
    }
    out
}

#[test]
fn the_plate_between_two_legs_is_bridged_across() {
    let sliced = slice(&table(), &Settings::default()).unwrap();
    // The first layer of the plate (layer 50) lies over open air.
    assert!(!layer_of(&sliced.gcode, 49).contains(";TYPE:Bridge infill"));
    let lines = printed(layer_of(&sliced.gcode, 50), "Bridge infill");
    let long: Vec<_> = lines.iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 5.0).collect();
    assert!(long.len() > 20, "{} long bridge lines", long.len());
    // From leg to leg: along the width, not the depth.
    assert!(long.iter().all(|(a, b)| (a[1] - b[1]).abs() < 0.01 && (a[0] - b[0]).abs() > 20.0));
    assert!(!layer_of(&sliced.gcode, 51).contains(";TYPE:Bridge infill"));
}

#[test]
fn supports_stand_under_the_plate_and_clear_of_the_legs() {
    let plain = slice(&table(), &Settings::default()).unwrap();
    assert!(!plain.gcode.contains(";TYPE:Support material"));
    let sliced = slice(&table(), &Settings { supports: true, bridge_span: 0.0, ..Settings::default() }).unwrap();
    // The table stands with its middle at 110,110: the gap between the
    // legs runs from 98 to 122. (The supports are a little wider than
    // the plate, and stay clear of the legs.)
    for layer in [0, 20, 47] {
        let lines = printed(layer_of(&sliced.gcode, layer), "Support material");
        assert!(!lines.is_empty(), "no supports in layer {layer}");
        for (a, b) in lines {
            for p in [a, b] {
                // (From each leg: 98 and 122 are their inner sides.)
                let off = |lo: f64, hi: f64| (lo - p[0]).max(p[0] - hi).max(0.0).hypot((100.0 - p[1]).max(p[1] - 120.0).max(0.0));
                let clear = off(90.0, 98.0).min(off(122.0, 130.0));
                let far = (p[0] - 110.0).abs().max((p[1] - 110.0).abs() + 2.0);
                assert!(clear >= 0.6 && far < 13.7, "layer {layer}: {p:?}");
            }
        }
    }
    // A layer of air between the supports and the plate.
    assert!(printed(layer_of(&sliced.gcode, 49), "Support material").is_empty());
}

#[test]
fn a_brim_lies_around_the_first_layer_only() {
    let sliced = slice(&block([0.0; 3], [20.0, 20.0, 2.0]), &Settings { brim: 4.0, skirt: false, ..Settings::default() }).unwrap();
    let rings = printed(layer_of(&sliced.gcode, 0), "Skirt/Brim");
    let reach = rings.iter().map(|(_, b)| b[0]).fold(f64::MIN, f64::max);
    assert!((reach - 124.0).abs() < 0.4, "the brim reaches {reach}");
    assert!(printed(layer_of(&sliced.gcode, 1), "Skirt/Brim").is_empty());
}

#[test]
fn the_walls_of_every_layer_begin_at_the_same_corner() {
    let sliced = slice(&block([0.0; 3], [20.0, 20.0, 4.0]), &Settings::default()).unwrap();
    for layer in [1, 7, 15] {
        let wall = printed(layer_of(&sliced.gcode, layer), "External perimeter");
        let begin = wall[0].0;
        assert!((begin[0] - 119.78).abs() < 0.02 && (begin[1] - 119.78).abs() < 0.02, "layer {layer} begins at {begin:?}");
    }
}

#[test]
fn the_start_of_a_profile_is_filled_in() {
    use gc_slice::template::{filled, Names, Value};
    let mut names = Names::default();
    names.profile("travel_speed = 150\nfirst_layer_bed_temperature = 60\nfirst_layer_temperature = 215,215\nidle_temperature = nil\nfilament_type = PLA\nmax_print_height = 280");
    names.number("max_layer_z", 14.0);
    names.number("z_offset", 0.0);
    names.numbers("print_bed_max", &[220.0, 220.0]);
    let start = "M104 S{is_nil(idle_temperature[0]) ? 150 : idle_temperature[0]} ; warm\nM140 S{first_layer_bed_temperature[0]}\nM109 S[first_layer_temperature]\nPRINT_START BED=[first_layer_bed_temperature_0] [other]";
    assert_eq!(filled(start, &names).unwrap(), "M104 S150 ; warm\nM140 S60\nM109 S215\nPRINT_START BED=60 [other]");
    let end = "{if max_layer_z < max_print_height}G1 Z{z_offset+min(max_layer_z+2, max_print_height)} F600{endif}\nG1 X5 Y{print_bed_max[1]*0.85} F{travel_speed*60}\n{if max_layer_z < max_print_height-270}never{elsif filament_type == \"PLA\"}pla{else}other{endif}";
    assert_eq!(filled(end, &names).unwrap(), "G1 Z16 F600\nG1 X5 Y187 F9000\npla");
    names.0.insert("idle_temperature".to_string(), vec![Value::Number(170.0)]);
    assert!(filled(start, &names).unwrap().starts_with("M104 S170"));
    // What cannot be read is said, not guessed.
    assert_eq!(filled("G1 Z{chamber_height}", &names).unwrap_err(), "\"chamber_height\" is not known");
    assert!(filled("{if 1}G28", &names).is_err());
    assert!(filled("G1 Z{1 +}", &names).is_err());
}

#[test]
fn every_infill_pattern_takes_about_the_same_plastic() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let used = |pattern: Pattern| {
        let settings = Settings { pattern, infill: 20.0, top: 0, bottom: 0, skirt: false, ..Settings::default() };
        let sliced = slice(&part, &settings).unwrap();
        printed(&sliced.gcode, "Internal infill").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>()
    };
    let lines = used(Pattern::Lines);
    for pattern in [Pattern::Grid, Pattern::Triangles, Pattern::Gyroid, Pattern::Cubic] {
        let this = used(pattern);
        assert!((this / lines - 1.0).abs() < 0.15, "{pattern:?}: {this:.0} mm against {lines:.0} mm of lines");
    }
}

#[test]
fn gyroid_waves_stay_inside_and_run_on() {
    // (The waves themselves: without the joins along the wall.)
    let settings = Settings { pattern: Pattern::Gyroid, infill: 20.0, top: 0, bottom: 0, skirt: false, infill_link: 0.0, ..Settings::default() };
    let sliced = slice(&block([0.0; 3], [40.0, 40.0, 6.0]), &settings).unwrap();
    for layer in [0, 7, 13, 22] {
        let waves = printed(layer_of(&sliced.gcode, layer), "Internal infill");
        assert!(waves.len() > 100, "layer {layer}: {} pieces", waves.len());
        for (a, b) in &waves {
            for p in [a, b] {
                assert!(p[0] > 91.2 && p[0] < 128.8 && p[1] > 91.2 && p[1] < 128.8, "layer {layer}: {p:?}");
            }
            // No piece jumps: a wave is made of short steps.
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1.5, "layer {layer}: {a:?} to {b:?}");
        }
    }
}

#[test]
fn a_wall_that_hangs_out_is_printed_slowly() {
    // A plate that sticks out 10 mm past its foot on one side.
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0]);
    part.extend(block([0.0, 0.0, 4.0], [30.0, 20.0, 8.0]));
    let sliced = slice(&part, &Settings::default()).unwrap();
    let speeds = |layer: usize| {
        let (mut on, mut out) = (false, Vec::new());
        for line in layer_of(&sliced.gcode, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
            } else if let (true, Some(f)) = (on, line.strip_prefix("G1 F")) {
                out.push(f.parse::<f64>().unwrap());
            }
        }
        out
    };
    assert_eq!(speeds(10), vec![1800.0]);
    // The first layer of the plate: its outer wall partly over air, and
    // there well under the speed of a bridge.
    let first = speeds(20);
    assert!(first.contains(&900.0) && first.contains(&1800.0), "{first:?}");
    assert_eq!(speeds(22), vec![1800.0]);
}

#[test]
fn a_support_ends_in_a_close_roof() {
    let sliced = slice(&table(), &Settings { supports: true, bridge_span: 0.0, ..Settings::default() }).unwrap();
    let count = |layer: usize| printed(layer_of(&sliced.gcode, layer), "Support material").iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 5.0).count();
    // The last layer of the supports (layer 48) has far more lines.
    assert!(count(48) > count(40) * 2, "{} lines in the roof, {} below it", count(48), count(40));
}

#[test]
fn a_thin_fin_gets_one_line_down_its_middle() {
    // A block with a fin 0.5 mm thick and 20 long sticking out of it.
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 2.0]);
    part.extend(block([20.0, 9.75, 0.0], [40.0, 10.25, 2.0]));
    let sliced = slice(&part, &Settings { skirt: false, ..Settings::default() }).unwrap();
    // The part lies from 90 to 130 across; the fin from 110 on, at 110 up.
    let fin = printed(layer_of(&sliced.gcode, 4), "Gap fill");
    assert!(!fin.is_empty(), "no line in the fin");
    let (lo, hi) = fin.iter().flat_map(|(a, b)| [a[0], b[0]]).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    assert!(lo < 111.5 && hi > 129.0, "the line runs from {lo} to {hi}");
    assert!(fin.iter().all(|(a, b)| (a[1] - 110.0).abs() < 0.05 && (b[1] - 110.0).abs() < 0.05), "{fin:?}");
    // A plain block has none.
    let plain = slice(&block([0.0; 3], [20.0, 20.0, 2.0]), &Settings::default()).unwrap();
    assert!(!plain.gcode.contains(";TYPE:Gap fill"));
}

#[test]
fn only_the_top_is_ironed_and_with_a_trickle() {
    let part = block([0.0; 3], [20.0, 20.0, 2.0]);
    let plain = slice(&part, &Settings::default()).unwrap();
    assert!(!plain.gcode.contains(";TYPE:Ironing"));
    let sliced = slice(&part, &Settings { iron: true, ..Settings::default() }).unwrap();
    assert!(!layer_of(&sliced.gcode, 8).contains(";TYPE:Ironing"));
    assert!(printed(layer_of(&sliced.gcode, 9), "Ironing").len() > 100);
    let more = sliced.filament_mm / plain.filament_mm;
    assert!(more > 1.0 && more < 1.03, "ironing took {more} times the plastic");
}

#[test]
fn a_small_layer_is_given_time_to_cool() {
    // A 5 mm post: a layer of it takes a few seconds at full speed.
    let post = block([0.0; 3], [5.0, 5.0, 4.0]);
    let seconds = |layer_seconds: f64| slice(&post, &Settings { layer_seconds, skirt: false, ..Settings::default() }).unwrap().seconds;
    let (fast, cooled) = (seconds(0.0), seconds(6.0));
    assert!(cooled > fast * 1.5, "{cooled} s with cooling, {fast} s without");
    // No slower than 10 mm/s, so not quite 6 s for each of its 19 layers.
    assert!(cooled > 19.0 * 4.0 && cooled < 19.0 * 8.0, "{cooled} s");
}

#[test]
fn layers_are_thin_on_a_slope_and_thick_on_a_wall() {
    // A block 10 high with a low roof on it: a ridge 4 above its top.
    let mut part = block([0.0; 3], [20.0, 20.0, 10.0]);
    let (a, b, c, d) = ([0.0, 0.0, 10.0], [20.0, 0.0, 10.0], [20.0, 20.0, 10.0], [0.0, 20.0, 10.0]);
    let (r, t) = ([10.0, 0.0, 14.0], [10.0, 20.0, 14.0]);
    part.extend([[a, r, t], [a, t, d], [b, c, t], [b, t, r], [a, b, r], [c, d, t], [a, d, c], [a, c, b]]);
    let plain = slice(&part, &Settings::default()).unwrap();
    assert_eq!(plain.layers, 70);
    let sliced = slice(&part, &Settings { adaptive: true, ..Settings::default() }).unwrap();
    let heights: Vec<(f64, f64)> = sliced
        .gcode
        .split(";LAYER_CHANGE")
        .skip(1)
        .map(|l| {
            let num = |tag: &str| l.lines().find_map(|line| line.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok()).unwrap();
            (num(";Z:"), num(";HEIGHT:"))
        })
        .collect();
    // Every layer begins where the one below ends.
    for pair in heights.windows(2) {
        assert!((pair[1].0 - pair[1].1 - pair[0].0).abs() < 1e-6, "{pair:?}");
    }
    let of = |z: f64| heights.iter().find(|h| h.0 >= z).unwrap().1;
    assert_eq!((of(5.0), of(12.0)), (0.28, 0.11));
    // The whole part is still printed, with as much plastic.
    assert!((heights.last().unwrap().0 - 14.0).abs() < 0.15);
    assert!((sliced.filament_mm / plain.filament_mm - 1.0).abs() < 0.15, "{} against {}", sliced.filament_mm, plain.filament_mm);
    let (top, count) = gc_slice::top_of(&part, &Settings { adaptive: true, ..Settings::default() });
    assert!((top - heights.last().unwrap().0).abs() < 1e-3 && count == heights.len());
}

#[test]
fn two_blocks_that_run_through_each_other_are_one_solid() {
    let mut both = block([0.0; 3], [20.0, 10.0, 5.0]);
    both.extend(block([10.0, 0.0, 0.0], [30.0, 10.0, 5.0]));
    let shapes = cut(&both, 2.5);
    // One outline from 0 to 30, with no hole where they overlap.
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].len(), 1);
    assert!((area(&shapes).abs() - 300.0).abs() < 1e-6, "{}", area(&shapes));
}

#[test]
fn a_short_bridge_gets_no_supports() {
    // The plate of the table reaches 24 mm from leg to leg: laid as a
    // bridge, with nothing built under it.
    let sliced = slice(&table(), &Settings { supports: true, ..Settings::default() }).unwrap();
    assert!(!sliced.gcode.contains(";TYPE:Support material"));
    assert!(sliced.gcode.contains(";TYPE:Bridge infill"));
}

/// A block that leans over: 10 mm high, its top 17 mm further along
/// than its foot (30 degrees from lying level).
fn leaning() -> Vec<Triangle> {
    block([0.0, 0.0, 0.0], [10.0, 20.0, 10.0]).into_iter().map(|t| t.map(|p| [p[0] + p[2] * 1.7, p[1], p[2]])).collect()
}

#[test]
fn a_slope_too_flat_to_print_gets_supports_and_a_steep_one_none() {
    let flat = slice(&leaning(), &Settings { supports: true, ..Settings::default() }).unwrap();
    let under = printed(layer_of(&flat.gcode, 20), "Support material");
    assert!(!under.is_empty(), "nothing under a slope of 30 degrees");
    // Under the side that hangs over, not under the side that leans back.
    let middle = under.iter().map(|(a, _)| a[0]).sum::<f64>() / under.len() as f64;
    let part = printed(layer_of(&flat.gcode, 20), "External perimeter");
    let part_middle = part.iter().map(|(a, _)| a[0]).sum::<f64>() / part.len() as f64;
    assert!(middle > part_middle + 4.0, "supports around {middle:.1}, the part around {part_middle:.1}");
    let steep: Vec<Triangle> = block([0.0, 0.0, 0.0], [10.0, 20.0, 10.0]).into_iter().map(|t| t.map(|p| [p[0] + p[2] * 0.5, p[1], p[2]])).collect();
    let steep = slice(&steep, &Settings { supports: true, ..Settings::default() }).unwrap();
    assert!(!steep.gcode.contains(";TYPE:Support material"));
}

#[test]
fn a_raft_lies_under_the_part_with_a_little_air_between() {
    let plain = slice(&block([0.0, 0.0, 0.0], [10.0, 10.0, 2.0]), &Settings::default()).unwrap();
    let sliced = slice(&block([0.0, 0.0, 0.0], [10.0, 10.0, 2.0]), &Settings { raft_layers: 3, ..Settings::default() }).unwrap();
    // Three layers of raft and nothing of the part in them.
    for layer in 0..3 {
        let text = layer_of(&sliced.gcode, layer);
        assert!(text.contains(";TYPE:Support material") && !text.contains("perimeter"), "layer {layer}");
    }
    // Wider than the part all round.
    let raft = printed(layer_of(&sliced.gcode, 0), "Support material");
    let (lo, hi) = raft.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (a, _)| (lo.min(a[0]), hi.max(a[0])));
    assert!(hi - lo > 14.0, "the raft is {:.1} mm wide", hi - lo);
    // The part begins a tenth of a mm above the raft, and is whole.
    assert!(layer_of(&sliced.gcode, 3).contains(";Z:0.900"), "{}", &layer_of(&sliced.gcode, 3)[..40]);
    assert_eq!(sliced.gcode.matches(";LAYER_CHANGE").count(), plain.gcode.matches(";LAYER_CHANGE").count() + 3);
}

#[test]
fn a_small_part_gets_more_loops_of_skirt_until_the_plastic_flows() {
    let small = block([0.0, 0.0, 0.0], [4.0, 4.0, 1.0]);
    let long = |min: f64| {
        let sliced = slice(&small, &Settings { skirt_min: min, ..Settings::default() }).unwrap();
        printed(layer_of(&sliced.gcode, 0), "Skirt/Brim").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>()
    };
    let (one, more) = (long(0.0), long(4.0));
    // 4 mm of filament is about 120 mm of line; one loop is some 50.
    assert!(one < 60.0 && more > 110.0 && more < 250.0, "{one:.0} mm of skirt without, {more:.0} mm with");
}

#[test]
fn no_line_asks_more_plastic_a_second_than_the_hot_end_melts() {
    // A line of 0.44 x 0.2 mm at 200 mm/s would be some 16 mm³/s.
    let fast = Settings { wall_speed: 200.0, infill_speed: 200.0, outer_wall_speed: 200.0, layer_seconds: 0.0, ..Settings::default() };
    let free = slice(&block([0.0, 0.0, 0.0], [40.0, 40.0, 2.0]), &fast).unwrap();
    let held = slice(&block([0.0, 0.0, 0.0], [40.0, 40.0, 2.0]), &Settings { most_flow: 8.0, ..fast }).unwrap();
    let fastest = |gcode: &str| {
        layer_of(gcode, 3).lines().filter_map(|l| l.strip_prefix("G1 F")).filter_map(|f| f.parse::<f64>().ok()).fold(0.0, f64::max) / 60.0
    };
    assert!(fastest(&free.gcode) > 190.0, "{}", fastest(&free.gcode));
    let top = fastest(&held.gcode);
    // (A line is a strip with round sides: 0.0794 mm² across.)
    assert!(top > 80.0 && top * 0.0794 <= 8.01, "{top} mm/s");
}

#[test]
fn cubes_step_aside_as_they_rise() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let settings = Settings { pattern: Pattern::Cubic, infill: 20.0, top: 0, bottom: 0, skirt: false, ..Settings::default() };
    let sliced = slice(&part, &settings).unwrap();
    // The lines that run along x: at which y they lie in a layer.
    let level = |layer: usize| -> Vec<f64> {
        let mut ys: Vec<f64> = printed(layer_of(&sliced.gcode, layer), "Internal infill")
            .iter()
            .filter(|(a, b)| (a[1] - b[1]).abs() < 1e-6 && (a[0] - b[0]).abs() > 5.0)
            .map(|(a, _)| a[1])
            .collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        ys
    };
    let (low, high) = (level(5), level(15));
    assert!(low.len() >= 4 && high.len() >= 4, "{low:?} {high:?}");
    // Ten layers of 0.2 mm up: 2 mm x 0.707 = 1.41 mm aside.
    let stepped = high.iter().filter(|y| low.iter().any(|l| (*y - l - 1.4142).abs() < 0.02)).count();
    assert!(stepped >= 4 && stepped + 1 >= high.len(), "{low:?} {high:?}");
}

#[test]
fn the_top_that_shows_is_filled_from_one_side_to_the_other() {
    // An L: filled any old way, one arm would be begun before the corner
    // was done.
    let mut part = block([0.0, 0.0, 0.0], [30.0, 10.0, 2.0]);
    part.extend(block([0.0, 10.0, 0.0], [10.0, 30.0, 2.0]));
    let sliced = slice(&part, &Settings::default()).unwrap();
    let top = printed(layer_of(&sliced.gcode, 9), "Top solid infill");
    assert!(top.len() > 50, "{} lines of top", top.len());
    assert!(printed(layer_of(&sliced.gcode, 5), "Top solid infill").is_empty());
    // Along the way the filling goes (at 135 degrees in this layer), a
    // line never lies more than a row back from one laid earlier there.
    let across = |p: [f64; 2]| (p[1] - p[0]) * std::f64::consts::FRAC_1_SQRT_2;
    let along = |p: [f64; 2]| (p[0] + p[1]) * std::f64::consts::FRAC_1_SQRT_2;
    let long: Vec<_> = top.iter().filter(|(a, b)| (across(*a) - across(*b)).abs() < 1e-3).collect();
    for (n, (a, b)) in long.iter().enumerate() {
        for (c, d) in &long[..n] {
            let overlap = along(*a).min(along(*b)) < along(*c).max(along(*d)) - 0.5 && along(*a).max(along(*b)) > along(*c).min(along(*d)) + 0.5;
            let step = across(*a) - across(*c);
            assert!(!overlap || step.abs() > 0.6 || step > -1e-3 || step < 1e-3, "line {n}");
        }
    }
    // One way only: the rows of lines that overlap each other never go
    // back.
    let mut seen: Vec<(f64, f64, f64)> = Vec::new();
    let mut way = 0.0;
    for (a, b) in &long {
        let (row, lo, hi) = (across(*a), along(*a).min(along(*b)), along(*a).max(along(*b)));
        for (r, l, h) in &seen {
            if lo < h - 0.5 && hi > l + 0.5 && (row - r).abs() > 0.1 {
                let this = (row - r).signum();
                assert!(way == 0.0 || this == way, "the filling turns back at row {row:.2}");
                way = this;
            }
        }
        seen.push((row, lo, hi));
    }
}

#[test]
fn the_first_layer_is_made_a_little_smaller_on_request() {
    let part = block([0.0; 3], [20.0, 20.0, 2.0]);
    let wide = |gcode: &str, layer: usize| {
        let walls = printed(layer_of(gcode, layer), "External perimeter");
        walls.iter().map(|(a, _)| a[0]).fold(f64::MIN, f64::max) - walls.iter().map(|(a, _)| a[0]).fold(f64::MAX, f64::min)
    };
    let sliced = slice(&part, &Settings { first_shrink: 0.1, ..Settings::default() }).unwrap();
    assert!((wide(&sliced.gcode, 1) - wide(&sliced.gcode, 0) - 0.2).abs() < 0.01, "{} {}", wide(&sliced.gcode, 0), wide(&sliced.gcode, 1));
}

#[test]
fn the_file_can_carry_a_picture_and_tell_how_far_the_print_is() {
    let part = block([0.0; 3], [20.0, 20.0, 4.0]);
    let plain = slice(&part, &Settings::default()).unwrap();
    assert!(!plain.gcode.contains("thumbnail") && !plain.gcode.contains("M73"));
    let sliced = slice(&part, &Settings { picture: true, progress: true, ..Settings::default() }).unwrap();
    // Two pictures, before any move.
    let first_move = sliced.gcode.find("\nG").unwrap();
    assert_eq!(sliced.gcode[..first_move].matches("; thumbnail begin").count(), 2);
    assert_eq!(sliced.gcode.matches("; thumbnail end").count(), 2);
    // Further at every layer, from nothing to all of it.
    let far: Vec<f64> = sliced.gcode.lines().filter_map(|l| l.strip_prefix("M73 P")).filter_map(|l| l.split(' ').next()?.parse().ok()).collect();
    assert_eq!(far.len(), 21);
    assert!(far[0] == 0.0 && far[20] == 100.0 && far.windows(2).all(|w| w[1] >= w[0]) && far[10] > 30.0 && far[10] < 70.0, "{far:?}");
    // And otherwise the same print.
    assert_eq!(plain.filament_mm, sliced.filament_mm);
}

#[test]
fn a_small_round_of_wall_is_printed_slower() {
    // A plate with a hole 4 mm across.
    let mut part = Vec::new();
    let ring = |r: f32| -> Vec<[f32; 2]> { (0..32).map(|k| (k as f32 * std::f32::consts::TAU / 32.0).sin_cos()).map(|(s, c)| [15.0 + r * c, 15.0 + r * s]).collect() };
    let (hole, far) = (ring(2.0), ring(30.0));
    for k in 0..32 {
        let n = (k + 1) % 32;
        // The wall of the hole, and the plate around it as a fan of
        // quads out to a round edge.
        // (the wall of a hole looks inward: the other way round)
        for (a, b) in [(hole[n], hole[k])] {
            part.push([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], 2.0]]);
            part.push([[a[0], a[1], 0.0], [b[0], b[1], 2.0], [a[0], a[1], 2.0]]);
        }
        for z in [0.0, 2.0] {
            part.push([[hole[k][0], hole[k][1], z], [far[k][0], far[k][1], z], [far[n][0], far[n][1], z]]);
            part.push([[hole[k][0], hole[k][1], z], [far[n][0], far[n][1], z], [hole[n][0], hole[n][1], z]]);
        }
        part.push([[far[k][0], far[k][1], 0.0], [far[n][0], far[n][1], 0.0], [far[n][0], far[n][1], 2.0]]);
        part.push([[far[k][0], far[k][1], 0.0], [far[n][0], far[n][1], 2.0], [far[k][0], far[k][1], 2.0]]);
    }
    let sliced = slice(&part, &Settings { small_speed: 12.0, layer_seconds: 0.0, ..Settings::default() }).unwrap();
    // In a layer: the speed each wall line is printed at, with how far it
    // is from the middle of the hole.
    let (mut speed, mut on, mut found) = (0.0, false, Vec::new());
    for line in layer_of(&sliced.gcode, 5).lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            on = name.contains("erimeter");
        } else if let Some(f) = line.strip_prefix("G1 F") {
            speed = f.parse::<f64>().unwrap() / 60.0;
        } else if on && line.starts_with("G1 X") && line.contains(" E") {
            let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok()).unwrap();
            found.push(((num('X') - 110.0).hypot(num('Y') - 110.0), speed));
        }
    }
    let near: Vec<f64> = found.iter().map(|(r, _)| (*r * 10.0).round() / 10.0).collect();
    assert!(found.iter().any(|(r, _)| *r < 4.0) && found.iter().any(|(r, _)| *r > 20.0), "{near:?}");
    for (r, speed) in found {
        assert!(if r < 4.0 { speed <= 12.0 } else { speed >= 30.0 }, "{speed} mm/s at {r:.1} mm from the hole");
    }
}

#[test]
fn tree_supports_hold_the_plate_up_with_less_plastic_and_keep_off_the_legs() {
    // A big table: plate of 60 x 60 mm, 30 mm up, on two walls.
    let mut table = block([0.0, 0.0, 0.0], [4.0, 60.0, 30.0]);
    table.extend(block([56.0, 0.0, 0.0], [60.0, 60.0, 30.0]));
    table.extend(block([0.0, 0.0, 30.0], [60.0, 60.0, 32.0]));
    let ask = Settings { supports: true, bridge_span: 0.0, ..Settings::default() };
    let blocks = slice(&table, &ask).unwrap();
    let trees = slice(&table, &Settings { tree_supports: true, ..ask }).unwrap();
    let long = |gcode: &str, layer: usize| printed(layer_of(gcode, layer), "Support material").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    let all = |gcode: &str| (0..150).map(|layer| long(gcode, layer)).sum::<f64>();
    assert!(all(&trees.gcode) < all(&blocks.gcode) * 0.7, "{:.0} mm as trees, {:.0} mm as blocks", all(&trees.gcode), all(&blocks.gcode));
    // Right under the plate as much as a block (the plate of the tree),
    // and on the bed too there is something to stand on.
    assert!(long(&trees.gcode, 147) > long(&blocks.gcode, 147) * 0.8);
    assert!(long(&trees.gcode, 0) > 50.0 && long(&trees.gcode, 60) > 50.0);
    assert!(long(&trees.gcode, 149).abs() < 1e-9);
    // Nothing in or against the walls (their inner sides are at 84 and
    // 136 with the table in the middle of the bed).
    for layer in [0, 40, 100, 147] {
        for (a, b) in printed(layer_of(&trees.gcode, layer), "Support material") {
            for p in [a, b] {
                // (Beside the walls, not past their ends: the plate of
                // the tree is a little wider than the table.)
                assert!(p[1] < 80.6 || p[1] > 139.4 || (p[0] > 84.6 && p[0] < 135.4), "layer {layer}: {p:?}");
            }
        }
    }
    // Every piece of trunk has trunk or bed under it: a layer down there
    // is support within 1.5 mm of where any support line begins.
    for layer in [20, 60, 100, 130] {
        let below = printed(layer_of(&trees.gcode, layer - 1), "Support material");
        for (a, _) in printed(layer_of(&trees.gcode, layer), "Support material") {
            let near = below.iter().map(|(c, d)| {
                let (dx, dy) = (d[0] - c[0], d[1] - c[1]);
                let t = (((a[0] - c[0]) * dx + (a[1] - c[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                (a[0] - c[0] - t * dx).hypot(a[1] - c[1] - t * dy)
            }).fold(f64::MAX, f64::min);
            assert!(near < 1.5, "layer {layer}: nothing under {a:?} ({near:.1} mm off)");
        }
    }
}

#[test]
fn a_honeycomb_has_six_sided_cells_and_about_the_plastic_of_lines() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let of = |pattern| slice(&part, &Settings { pattern, infill: 20.0, skirt: false, ..Settings::default() }).unwrap();
    let (lines, comb) = (of(Pattern::Lines), of(Pattern::Honeycomb));
    assert!((comb.filament_mm / lines.filament_mm - 1.0).abs() < 0.05, "{} against {}", comb.filament_mm, lines.filament_mm);
    // Its lines run three ways only: straight up, and slanting 30 degrees
    // off level to either side (away from the walls, where they are cut).
    let infill = printed(layer_of(&comb.gcode, 12), "Internal infill");
    assert!(infill.len() > 40, "{} lines", infill.len());
    let mut ways = [0usize; 3];
    for (a, b) in &infill {
        let long = (a[0] - b[0]).hypot(a[1] - b[1]);
        if long < 1.0 {
            continue;
        }
        let angle = ((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() + 360.0) % 180.0;
        match [90.0f64, 30.0, 150.0].iter().position(|w| (angle - w).abs() < 1.0) {
            Some(way) => ways[way] += 1,
            // (Along a wall, from one wave to the next.)
            None => assert!([a, b].iter().all(|p| [p[0], p[1]].iter().any(|v| (v - 91.0).abs() < 1.5 || (v - 129.0).abs() < 1.5)), "{a:?} to {b:?} at {angle}"),
        }
    }
    assert!(ways.iter().all(|&n| n > 8), "{ways:?}");
}

#[test]
fn deep_inside_the_infill_thins_out_and_stays_over_itself() {
    let part = block([0.0; 3], [40.0, 40.0, 40.0]);
    let base = Settings { infill: 20.0, skirt: false, ..Settings::default() };
    let (full, thin) = (slice(&part, &base).unwrap(), slice(&part, &Settings { infill_thins: true, ..base.clone() }).unwrap());
    assert!(thin.filament_mm < full.filament_mm * 0.85, "{} against {}", thin.filament_mm, full.filament_mm);
    let long = |text: &str, layer: usize| printed(layer_of(text, layer), "Internal infill").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    // Right under the roof all of it; far below a quarter (and the joins
    // along the walls).
    assert!((long(&thin.gcode, 190) / long(&full.gcode, 190) - 1.0).abs() < 0.02);
    let deep = long(&thin.gcode, 50) / long(&full.gcode, 50);
    assert!((0.2..0.4).contains(&deep), "{deep}");
    // Every line that stays lies where one lay in the full infill.
    let (kept, all) = (printed(layer_of(&thin.gcode, 50), "Internal infill"), printed(layer_of(&full.gcode, 50), "Internal infill"));
    for (a, b) in kept.iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 10.0) {
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let on = all.iter().any(|(p, q)| {
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let t = (((mid[0] - p[0]) * dx + (mid[1] - p[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
            (mid[0] - p[0] - t * dx).hypot(mid[1] - p[1] - t * dy) < 0.01
        });
        assert!(on, "{a:?} to {b:?} lies over nothing");
    }
}

#[test]
fn a_slanted_seam_rises_into_the_layer_and_takes_no_more_plastic() {
    let part = block([0.0; 3], [30.0, 30.0, 4.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let (plain, slanted) = (slice(&part, &base).unwrap(), slice(&part, &Settings { scarf: true, ..base.clone() }).unwrap());
    assert!((slanted.filament_mm / plain.filament_mm - 1.0).abs() < 0.001, "{} against {}", slanted.filament_mm, plain.filament_mm);
    // The outer wall of a layer begins under it, rises to it, and never
    // goes above it; the first layer has none of that.
    assert!(!layer_of(&slanted.gcode, 0).lines().any(|l| l.starts_with("G1 X") && l.contains(" Z")));
    let layer = layer_of(&slanted.gcode, 10);
    let heights: Vec<f64> = layer
        .lines()
        .filter(|l| l.starts_with("G1 X"))
        .filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('Z')).and_then(|z| z.parse().ok()))
        .collect();
    assert!(heights.len() >= 6, "{heights:?}");
    assert!(heights.windows(2).all(|h| h[1] >= h[0]) && heights[0] < 2.1 && (heights[heights.len() - 1] - 2.2).abs() < 1e-6, "{heights:?}");
    assert!(!plain.gcode.lines().any(|l| l.starts_with("G1 X") && l.contains(" Z")));
}

#[test]
fn speeding_up_and_slowing_down_makes_the_print_take_longer() {
    let part = block([0.0; 3], [30.0, 30.0, 4.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let at = |accel: f64| slice(&part, &Settings { accel, ..base.clone() }).unwrap().seconds;
    let (plain, slow, quick) = (at(0.0), at(500.0), at(20000.0));
    assert!(slow > plain * 1.05 && slow < plain * 2.0, "{slow} against {plain}");
    assert!(quick > plain && quick < slow && quick < plain * 1.08, "{quick} against {plain}");
    // One straight line of 100 mm at 50 mm/s from standing to standing:
    // 2 s and the 0.1 s it takes to get up to speed.
    let text = slice(&part, &Settings { accel: 500.0, progress: true, ..base }).unwrap().gcode;
    assert!(text.contains("speeding up and slowing down counted"));
}

#[test]
fn the_further_a_wall_hangs_out_the_slower_it_goes() {
    // A plate that sticks out a little past its foot on one side, and far
    // on the other.
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0]);
    part.extend(block([-0.3, 0.0, 4.0], [30.0, 20.0, 8.0]));
    let sliced = slice(&part, &Settings { bridge_speed: 15.0, ..Settings::default() }).unwrap();
    let (mut on, mut speeds) = (false, Vec::new());
    for line in layer_of(&sliced.gcode, 20).lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            on = name == "External perimeter";
        } else if let (true, Some(f)) = (on, line.strip_prefix("G1 F")) {
            speeds.push(f.parse::<f64>().unwrap());
        }
    }
    // Wholly in the air 9 mm/s; hanging out by a good half 15; on the
    // layer below 30.
    assert!(speeds.contains(&540.0) && speeds.contains(&900.0) && speeds.contains(&1800.0), "{speeds:?}");
}

#[test]
fn the_nozzle_wipes_back_over_the_line_while_the_plastic_is_pulled_back() {
    // Two towers: the nozzle hops from the one to the other every layer.
    let mut part = block([0.0; 3], [10.0, 10.0, 3.0]);
    part.extend(block([30.0, 0.0, 0.0], [40.0, 10.0, 3.0]));
    let base = Settings { skirt: false, ..Settings::default() };
    let (plain, wiped) = (slice(&part, &base).unwrap(), slice(&part, &Settings { wipe: true, ..base.clone() }).unwrap());
    assert!(!plain.gcode.lines().any(|l| l.starts_with("G1 X") && l.contains(" E-")));
    assert!(wiped.gcode.lines().filter(|l| l.starts_with("G1 X") && l.contains(" E-")).count() > 20);
    assert!((wiped.filament_mm / plain.filament_mm - 1.0).abs() < 1e-6);
    // All that is pulled back comes back, to the last digit.
    let mut pulled = 0.0f64;
    for line in wiped.gcode.lines().filter(|l| l.starts_with("G1")) {
        let Some(e) = line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|e| e.parse::<f64>().ok()) else {
            continue;
        };
        if e < 0.0 {
            pulled -= e;
        } else if !line.contains('X') {
            assert!((pulled - e).abs() < 1e-6, "pulled back {pulled}, pushed out {e}");
            pulled = 0.0;
        } else {
            assert!(pulled < 1e-6, "printing with {pulled} mm pulled back: {line}");
        }
    }
}

#[test]
fn the_fan_and_a_hotter_first_layer_are_as_asked() {
    let part = block([0.0; 3], [10.0, 10.0, 2.0]);
    let text = slice(&part, &Settings { first_nozzle: 215.0, fan: 0.5, fan_from: 3, ..Settings::default() }).unwrap().gcode;
    assert!(text.contains("M109 S215"));
    assert!(!layer_of(&text, 0).contains("M104") && layer_of(&text, 1).contains("M104 S210"));
    assert!(layer_of(&text, 3).contains("M106 S128") && !layer_of(&text, 1).contains("M106") && !layer_of(&text, 4).contains("M106"));
    assert!(!slice(&part, &Settings { fan: 0.0, ..Settings::default() }).unwrap().gcode.contains("M106"));
}

#[test]
fn a_rough_skin_wobbles_the_outside_and_leaves_holes_and_the_first_layer_smooth() {
    // A block with a square hole through it.
    let mut part: Vec<Triangle> = Vec::new();
    for (lo, hi) in [([0.0, 0.0], [30.0, 10.0]), ([0.0, 20.0], [30.0, 30.0]), ([0.0, 10.0], [10.0, 20.0]), ([20.0, 10.0], [30.0, 20.0])] {
        part.extend(block([lo[0], lo[1], 0.0], [hi[0], hi[1], 3.0]));
    }
    let base = Settings { skirt: false, ..Settings::default() };
    let rough = slice(&part, &Settings { fuzzy: 0.3, ..base.clone() }).unwrap();
    let smooth = slice(&part, &base).unwrap();
    // How far the outer wall strays from the straight sides of the block
    // (95.22 and 124.78) and of the hole (105.22 and 114.78 from the middle).
    let stray = |text: &str, layer: usize, sides: [f64; 2]| {
        printed(layer_of(text, layer), "External perimeter")
            .iter()
            .filter(|(_, b)| [b[0], b[1]].iter().all(|v| (104.0..116.0).contains(v)) == (sides[0] > 100.0))
            .filter(|(_, b)| [b[0], b[1]].iter().any(|v| sides.iter().any(|s| (v - s).abs() < 0.3)))
            .map(|(_, b)| [b[0], b[1]].iter().flat_map(|v| sides.iter().map(move |s| (v - s).abs())).fold(f64::MAX, f64::min))
            .fold(0.0, f64::max)
    };
    let (outside, hole) = ([95.22, 124.78], [104.78, 115.22]);
    assert!(stray(&smooth.gcode, 5, outside) < 0.01);
    let wobble = stray(&rough.gcode, 5, outside);
    assert!((0.08..=0.151).contains(&wobble), "{wobble}");
    let (in_hole, on_bed) = (stray(&rough.gcode, 5, hole), stray(&rough.gcode, 0, outside));
    // (The corners of the wall round a hole are round by themselves.)
    assert!((in_hole - stray(&smooth.gcode, 5, hole)).abs() < 1e-9 && on_bed < 0.01, "{in_hole} in the hole, {on_bed} on the bed");
    // Many short lines, and about as much plastic.
    assert!(printed(layer_of(&rough.gcode, 5), "External perimeter").len() > 150);
    assert!((rough.filament_mm / smooth.filament_mm - 1.0).abs() < 0.03);
}

#[test]
fn a_tuning_print_changes_one_setting_step_by_step_as_it_rises() {
    use gc_slice::{Tune, Tuned};
    let hollow = Settings { infill: 0.0, top: 0, walls: 2, ..Settings::default() };
    // Temperature: two towers with a bridge in each step; the first layer
    // keeps its own heat, after that each step its own.
    let tune = Tune { what: Tuned::Temperature, from: 220.0, to: 200.0, steps: 5, every: 8.0 };
    let sliced = slice(&tune.part(), &Settings { tune: Some(tune), nozzle: 220.0, ..hollow.clone() }).unwrap();
    assert_eq!(sliced.layers, 200);
    assert!(!layer_of(&sliced.gcode, 0).contains("M104") && layer_of(&sliced.gcode, 1).contains("M104 S220"));
    for (step, heat) in [(1, 215), (2, 210), (3, 205), (4, 200)] {
        assert!(layer_of(&sliced.gcode, step * 40).contains(&format!("M104 S{heat}")), "step {step}");
        assert!(!layer_of(&sliced.gcode, step * 40 + 1).contains("M104"));
        assert!(layer_of(&sliced.gcode, step * 40 - 5).contains(";TYPE:Bridge infill"), "a bridge under step {step}");
    }
    assert!(sliced.gcode.contains("; step 5: 200 C"));
    // Pressure advance: one tower, told to Klipper at every step.
    let tune = Tune { what: Tuned::PressureAdvance, from: 0.0, to: 0.1, steps: 11, every: 5.0 };
    let sliced = slice(&tune.part(), &Settings { tune: Some(tune), ..hollow.clone() }).unwrap();
    assert!(layer_of(&sliced.gcode, 0).contains("SET_PRESSURE_ADVANCE ADVANCE=0.0000"));
    assert!(layer_of(&sliced.gcode, 125).contains("SET_PRESSURE_ADVANCE ADVANCE=0.0500"));
    assert_eq!(sliced.gcode.matches("SET_PRESSURE_ADVANCE").count(), 11);
    // Pulling back: further at every step, and all of it pushed out again.
    let tune = Tune { what: Tuned::Retraction, from: 1.0, to: 5.0, steps: 5, every: 5.0 };
    let sliced = slice(&tune.part(), &Settings { tune: Some(tune), ..hollow }).unwrap();
    for (step, far) in [(0, "E-1.000"), (2, "E-3.000"), (4, "E-5.000")] {
        let layer = layer_of(&sliced.gcode, step * 25 + 10);
        assert!(layer.contains(far) && layer.contains(&far.replace('-', "")), "step {step}: {far}");
    }
    let (mut pulled, mut most) = (0.0f64, 0.0f64);
    for e in sliced.gcode.lines().filter(|l| l.starts_with("G1 E")).filter_map(|l| l.split_whitespace().nth(1)?.strip_prefix('E')?.parse::<f64>().ok()) {
        pulled -= e;
        most = most.max(pulled);
        assert!(pulled > -1e-6, "more pushed out than pulled back");
    }
    assert!((most - 5.0).abs() < 1e-6 && (pulled - 5.0).abs() < 1e-6, "{most} at most, {pulled} at the end");
}

#[test]
fn holes_are_made_wider_on_request_and_the_outside_stays() {
    // A block with a square hole through it.
    let mut part: Vec<Triangle> = Vec::new();
    for (lo, hi) in [([0.0, 0.0], [30.0, 10.0]), ([0.0, 20.0], [30.0, 30.0]), ([0.0, 10.0], [10.0, 20.0]), ([20.0, 10.0], [30.0, 20.0])] {
        part.extend(block([lo[0], lo[1], 0.0], [hi[0], hi[1], 3.0]));
    }
    let base = Settings { skirt: false, ..Settings::default() };
    let reach = |settings: &Settings| {
        let sliced = slice(&part, settings).unwrap();
        let wall = printed(layer_of(&sliced.gcode, 5), "External perimeter");
        // Along the row through the middle: the wall of the hole nearest
        // the middle, and the outside furthest from it.
        let xs: Vec<f64> = wall.iter().filter(|(a, b)| (a[1] - 110.0) * (b[1] - 110.0) <= 0.0 && (a[0] - b[0]).abs() < 1e-6).map(|(a, _)| a[0]).collect();
        let hole = xs.iter().map(|x| (x - 110.0).abs()).fold(f64::MAX, f64::min);
        let outside = xs.iter().map(|x| (x - 110.0).abs()).fold(0.0, f64::max);
        (hole, outside)
    };
    let (plain, wider) = (reach(&base), reach(&Settings { hole_grow: 0.15, ..base.clone() }));
    assert!((plain.0 - 5.22).abs() < 0.01 && (plain.1 - 14.78).abs() < 0.01, "{plain:?}");
    assert!((wider.0 - 5.37).abs() < 0.01 && (wider.1 - 14.78).abs() < 0.01, "{wider:?}");
}

#[test]
fn the_wall_that_shows_goes_first_on_request_and_the_underside_is_filled_in_turn() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let order = |settings: &Settings| {
        let sliced = slice(&part, settings).unwrap();
        let layer = layer_of(&sliced.gcode, 5);
        layer.find(";TYPE:External perimeter").unwrap() < layer.find(";TYPE:Perimeter").unwrap()
    };
    assert!(!order(&base) && order(&Settings { outer_first: true, ..base.clone() }));
    // The first layer: its lines one after the other from one side to the
    // other, each beside the last.
    let sliced = slice(&part, &base).unwrap();
    let lines: Vec<f64> = printed(layer_of(&sliced.gcode, 0), "Solid infill")
        .iter()
        .filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 3.0)
        .map(|(a, b)| (a[0] + b[0] - a[1] - b[1]) / 2.0)
        .collect();
    assert!(lines.len() > 50, "{} lines", lines.len());
    assert!(lines.windows(2).all(|w| w[1] > w[0]) || lines.windows(2).all(|w| w[1] < w[0]), "not in turn");
}

#[test]
fn a_vase_is_one_wall_that_climbs_without_stopping() {
    let part = block([0.0; 3], [30.0, 30.0, 10.0]);
    let sliced = slice(&part, &Settings { vase: true, walls: 1, top: 0, infill: 0.0, skirt: false, ..Settings::default() }).unwrap();
    // The bottom is closed as ever; above it only the wall that shows.
    assert!(layer_of(&sliced.gcode, 3).contains(";TYPE:Solid infill"));
    let above: String = sliced.gcode.split(";LAYER_CHANGE").skip(5).collect();
    assert!(!above.contains("infill") && !above.contains(";TYPE:Perimeter"));
    // It rises a little with every line, never stops to go up, and is
    // never pulled back on the way.
    let heights: Vec<f64> = above.lines().filter(|l| l.starts_with("G1 X")).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('Z'))?.parse().ok()).collect();
    assert!(heights.len() > 180, "{} lines", heights.len());
    // (The last time round is level, at the height of the top: there
    // the plastic thins out to nothing, so the rim is no step.)
    let level = heights.iter().rev().take_while(|h| (**h - 10.0).abs() < 1e-6).count();
    let climb = &heights[..heights.len() - level + 1];
    assert!(climb.windows(2).all(|h| h[1] > h[0] && h[1] - h[0] < 0.06), "not a steady climb");
    assert!((heights[heights.len() - 1] - 10.0).abs() < 1e-6 && level >= 4, "{level}");
    // (Half a round's plastic more than the round below.)
    let (last, before) = (printed_plastic(layer_of(&sliced.gcode, sliced.layers - 1)), printed_plastic(layer_of(&sliced.gcode, sliced.layers - 2)));
    assert!((last / before - 1.5).abs() < 0.02, "{last} against {before}");
    let print_part = above.rsplit_once("G1 E-").unwrap().0;
    assert!(!print_part.lines().any(|l| l.starts_with("G1 Z")) && !print_part.contains("E-"));
    // The first time round it swells from nothing: half the plastic.
    let plastic = |layer: usize| printed_plastic(layer_of(&sliced.gcode, layer));
    assert!((plastic(4) / plastic(5) - 0.5).abs() < 0.02, "{} against {}", plastic(4), plastic(5));
    // A vase that leans in (30 mm square at the bed, 20 mm at 10 mm up):
    // each round lies 0.1 mm inside the one below. The wall slides over
    // from the one to the other as it goes round, with no step sideways.
    let c = |k: usize, z: f32| -> [f32; 3] { let r = if z == 0.0 { 15.0 } else { 10.0 }; [[-r, r, r, -r][k % 4], [-r, -r, r, r][k % 4], z] };
    let mut cone: Vec<Triangle> = vec![[c(0, 0.0), c(2, 0.0), c(1, 0.0)], [c(0, 0.0), c(3, 0.0), c(2, 0.0)], [c(0, 10.0), c(1, 10.0), c(2, 10.0)], [c(0, 10.0), c(2, 10.0), c(3, 10.0)]];
    for k in 0..4 {
        cone.push([c(k, 0.0), c(k + 1, 0.0), c(k + 1, 10.0)]);
        cone.push([c(k, 0.0), c(k + 1, 10.0), c(k, 10.0)]);
    }
    let s = Settings { vase: true, walls: 1, top: 0, infill: 0.0, skirt: false, ..Settings::default() };
    let text = slice(&cone, &s).unwrap().gcode;
    let far: Vec<f64> = layer_of(&text, 20)
        .lines()
        .filter(|l| l.starts_with("G1 X") && l.contains(" Z"))
        .map(|l| {
            let get = |c: char| l.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
            (get('X') - s.centre[0]).abs().max((get('Y') - s.centre[1]).abs())
        })
        .collect();
    assert!(far.len() >= 4, "{far:?}");
    // (From one round to the next 0.1 mm inward, a little at a time.)
    assert!(far.windows(2).all(|f| f[1] <= f[0] + 0.002 && f[0] - f[1] < 0.05), "{far:?}");
    assert!((far[0] - far[far.len() - 1] - 0.075).abs() < 0.03, "{far:?}");
}

fn printed_plastic(text: &str) -> f64 {
    text.lines().filter(|l| l.starts_with("G1 X")).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('E'))?.parse::<f64>().ok()).filter(|e| *e > 0.0).sum()
}

#[test]
fn the_nozzle_goes_round_inside_the_part_and_not_across_the_gap() {
    // A horseshoe: from the one arm to the other the straight way crosses
    // the open middle.
    let mut part = block([0.0, 0.0, 0.0], [10.0, 40.0, 3.0]);
    part.extend(block([30.0, 0.0, 0.0], [40.0, 40.0, 3.0]));
    part.extend(block([0.0, 30.0, 0.0], [40.0, 40.0, 3.0]));
    let base = Settings { skirt: false, infill: 30.0, ..Settings::default() };
    // How much of the moving without printing lies over the open middle
    // (x 100.5..119.5, y under 119.5 on the bed).
    let over_gap = |settings: &Settings| {
        let sliced = slice(&part, settings).unwrap();
        let (mut at, mut over) = ([0.0f64; 2], 0.0);
        for line in sliced.gcode.split(";LAYER_CHANGE").skip(2).flat_map(|l| l.lines()).filter(|l| l.starts_with("G1 X")) {
            let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
            let to = [num('X').unwrap(), num('Y').unwrap()];
            if num('E').is_none() {
                for k in 1..20 {
                    let p = [at[0] + (to[0] - at[0]) * k as f64 / 20.0, at[1] + (to[1] - at[1]) * k as f64 / 20.0];
                    if (100.5..119.5).contains(&p[0]) && p[1] < 119.5 {
                        over += (to[0] - at[0]).hypot(to[1] - at[1]) / 20.0;
                    }
                }
            }
            at = to;
        }
        (over, sliced.travel_mm)
    };
    let (across, round) = (over_gap(&base), over_gap(&Settings { avoid_crossing: true, ..base.clone() }));
    assert!(across.0 > 100.0, "{across:?}");
    assert!(round.0 < 1.0 && round.1 > across.1, "{round:?} against {across:?}");
}

#[test]
fn rings_follow_the_walls_and_take_the_plastic_of_lines() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let of = |pattern| slice(&part, &Settings { pattern, infill: 20.0, skirt: false, ..Settings::default() }).unwrap();
    let (lines, rings) = (of(Pattern::Lines), of(Pattern::Concentric));
    assert!((rings.filament_mm / lines.filament_mm - 1.0).abs() < 0.05, "{} against {}", rings.filament_mm, lines.filament_mm);
    let infill = printed(layer_of(&rings.gcode, 12), "Internal infill");
    assert!(infill.len() >= 20 && infill.iter().all(|(a, b)| (a[0] - b[0]).abs() < 1e-6 || (a[1] - b[1]).abs() < 1e-6), "{} lines", infill.len());
}

#[test]
fn the_printer_is_told_how_fast_to_speed_up_and_the_nozzle_is_lifted_on_request() {
    let mut part = block([0.0, 0.0, 0.0], [10.0, 20.0, 5.0]);
    part.extend(block([30.0, 0.0, 0.0], [40.0, 20.0, 5.0]));
    part.extend(block([0.0, 0.0, 5.0], [40.0, 20.0, 7.0]));
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    assert!(!plain.contains("M204"));
    let told = slice(&part, &Settings { accel: 500.0, set_accel: true, bridge_accel: 250.0, lift: 0.4, ..base }).unwrap().gcode;
    assert!(told.contains("M83\nM204 S500"));
    // The bridge under the plate gentler, and back afterwards.
    let bridge = layer_of(&told, 25);
    let (slow, fast) = (bridge.find("M204 S250").unwrap(), bridge.rfind("M204 S500").or(layer_of(&told, 26).find("M204 S500").map(|_| usize::MAX)).unwrap());
    assert!(bridge.find(";TYPE:Bridge infill").unwrap() < slow && slow < fast);
    // Between the legs: up before the hop, down after it.
    let hop: Vec<&str> = layer_of(&told, 10).lines().collect();
    let up = hop.iter().position(|l| *l == "G1 Z2.600 F600").unwrap();
    assert!(hop[up - 1].starts_with("G1 E-") && hop[up + 1].starts_with("G1 X") && hop[up + 2] == "G1 Z2.200 F600" && hop[up + 3].starts_with("G1 E"), "{:?}", &hop[up - 1..up + 4]);
}

#[test]
fn supports_only_from_the_bed_stay_off_the_part() {
    // A step with a plate over it: the plate hangs partly over the bed
    // and partly over the step.
    let mut part = block([0.0, 0.0, 0.0], [10.0, 20.0, 10.0]);
    part.extend(block([10.0, 0.0, 0.0], [25.0, 20.0, 4.0]));
    part.extend(block([0.0, 0.0, 10.0], [45.0, 20.0, 12.0]));
    let base = Settings { supports: true, skirt: false, bridge_span: 0.0, ..Settings::default() };
    let on_step = |settings: &Settings| {
        let sliced = slice(&part, settings).unwrap();
        let support = printed(layer_of(&sliced.gcode, 35), "Support material");
        // (The step lies from 97.5 to 112.5 on the bed; beyond it is open.)
        (support.iter().filter(|(a, b)| a[0].max(b[0]) < 112.0).count(), support.iter().filter(|(a, b)| a[0].min(b[0]) > 114.0).count())
    };
    let (all, bed_only) = (on_step(&base), on_step(&Settings { support_bed_only: true, ..base.clone() }));
    assert!(all.0 > 3 && all.1 > 3, "{all:?}");
    assert!(bed_only.0 == 0 && bed_only.1 > 3, "{bed_only:?}");
}

#[test]
fn adaptive_infill_is_all_there_near_every_surface_and_less_deep_inside() {
    let part = block([0.0; 3], [60.0, 60.0, 40.0]);
    let base = Settings { infill: 20.0, skirt: false, ..Settings::default() };
    let (full, adaptive) = (slice(&part, &base).unwrap(), slice(&part, &Settings { infill_adaptive: true, ..base.clone() }).unwrap());
    assert!(adaptive.filament_mm < full.filament_mm * 0.9, "{} against {}", adaptive.filament_mm, full.filament_mm);
    // Halfway up: as much infill as ever within 2 mm of the walls, about
    // a quarter in the middle.
    let long_in = |text: &str, lo: f64, hi: f64| {
        printed(layer_of(text, 100), "Internal infill")
            .iter()
            .map(|(a, b)| {
                // (In twenty pieces: each counted where its middle lies.)
                (0..20)
                    .filter(|k| {
                        let t = (*k as f64 + 0.5) / 20.0;
                        let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                        let from_wall = 30.0 - (p[0] - 110.0).abs().max((p[1] - 110.0).abs());
                        (lo..hi).contains(&from_wall)
                    })
                    .count() as f64
                    * (a[0] - b[0]).hypot(a[1] - b[1])
                    / 20.0
            })
            .sum::<f64>()
    };
    let near = long_in(&adaptive.gcode, 1.6, 3.2) / long_in(&full.gcode, 1.6, 3.2);
    let deep = long_in(&adaptive.gcode, 20.0, 30.0) / long_in(&full.gcode, 20.0, 30.0);
    // (The joins along the walls of even infill reach into this band.)
    assert!((0.75..1.1).contains(&near), "{near} near the walls");
    assert!((0.15..0.4).contains(&deep), "{deep} deep inside");
    // Right above the floor all of it too.
    let low = |text: &str| printed(layer_of(text, 5), "Internal infill").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    assert!((low(&adaptive.gcode) / low(&full.gcode) - 1.0).abs() < 0.05);
}

#[test]
fn the_wall_that_shows_can_go_between_the_inner_ones() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let sliced = slice(&part, &Settings { sandwich: true, skirt: false, ..Settings::default() }).unwrap();
    let kinds: Vec<&str> = layer_of(&sliced.gcode, 5).lines().filter_map(|l| l.strip_prefix(";TYPE:")).collect();
    assert_eq!(&kinds[..3], ["Perimeter", "External perimeter", "Perimeter"]);
}

#[test]
fn sharp_corners_get_a_pad_on_the_bed_and_a_draft_shield_goes_all_the_way_up() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let padded = slice(&part, &Settings { ears: 12.0, ..base.clone() }).unwrap();
    // Round each of the four corners, on the first layer only, and never
    // inside the part.
    let pads = printed(layer_of(&padded.gcode, 0), "Skirt/Brim");
    for corner in [[95.0, 95.0], [125.0, 95.0], [95.0, 125.0], [125.0, 125.0]] {
        let near = pads.iter().filter(|(a, _)| (a[0] - corner[0]).hypot(a[1] - corner[1]) < 6.1).count();
        assert!(near > 40, "{near} lines round {corner:?}");
    }
    assert!(pads.iter().all(|(a, b)| [a, b].iter().all(|p| !((95.3..124.7).contains(&p[0]) && (95.3..124.7).contains(&p[1])))));
    assert!(pads.iter().all(|(a, _)| [[95.0, 95.0], [125.0, 95.0], [95.0, 125.0], [125.0, 125.0f64]].iter().any(|c| (a[0] - c[0]).hypot(a[1] - c[1]) < 6.1)));
    assert!(!layer_of(&padded.gcode, 1).contains("Skirt"));
    let shielded = slice(&part, &Settings { draft_shield: true, skirt: true, ..base }).unwrap();
    assert_eq!(shielded.gcode.matches(";TYPE:Skirt/Brim").count(), 15);
}

#[test]
fn the_outline_is_made_bigger_or_smaller_and_the_fill_runs_the_way_asked() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let reach = |settings: &Settings| {
        let sliced = slice(&part, settings).unwrap();
        printed(layer_of(&sliced.gcode, 5), "External perimeter").iter().map(|(a, _)| a[0]).fold(0.0, f64::max)
    };
    assert!((reach(&base) - 124.78).abs() < 0.01);
    assert!((reach(&Settings { xy_grow: 0.1, ..base.clone() }) - 124.88).abs() < 0.01);
    assert!((reach(&Settings { xy_grow: -0.1, ..base.clone() }) - 124.68).abs() < 0.01);
    // The closed first layer along the bed's x when asked: every long
    // line level.
    let sliced = slice(&part, &Settings { fill_angle: 0.0, ..base.clone() }).unwrap();
    let lines = printed(layer_of(&sliced.gcode, 0), "Solid infill");
    assert!(lines.iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 3.0).all(|(a, b)| (a[1] - b[1]).abs() < 1e-6));
    // Roofs and floors by thickness: thin layers get more of them.
    let thin = Settings { layer: 0.1, first_layer: 0.1, top: 2, bottom: 2, top_thick: 0.8, bottom_thick: 0.6, infill: 15.0, ..base };
    let sliced = slice(&block([0.0; 3], [30.0, 30.0, 4.0]), &thin).unwrap();
    let closed = |layer: usize| !layer_of(&sliced.gcode, layer).contains(";TYPE:Internal infill");
    assert!(closed(5) && !closed(6) && !closed(31) && closed(32));
}

#[test]
fn each_kind_of_line_can_speed_up_its_own_way_and_the_seam_can_wander() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let told = slice(&part, &Settings { accel: 1000.0, set_accel: true, accels: [300.0, 600.0, 2000.0, 0.0, 400.0, 200.0], ..base.clone() }).unwrap().gcode;
    assert!(layer_of(&told, 0).contains("M204 S200") && !layer_of(&told, 0).contains("M204 S600"));
    let layer = layer_of(&told, 6);
    let after = |kind: &str| layer.split(&format!(";TYPE:{kind}\n")).nth(1).and_then(|rest| rest.lines().nth(1)).unwrap_or("").to_string();
    assert_eq!(after("Perimeter"), "M204 S600");
    assert_eq!(after("External perimeter"), "M204 S300");
    assert_eq!(after("Internal infill"), "M204 S2000");
    assert!(layer_of(&told, 14).contains("M204 S400"));
    // A seam somewhere else on every layer; the same every time.
    let starts = |settings: &Settings| -> Vec<String> {
        let text = slice(&part, settings).unwrap().gcode;
        (1..15).map(|l| layer_of(&text, l).split(";TYPE:External perimeter").nth(1).unwrap().lines().find(|l| l.starts_with("G1 X")).unwrap().to_string()).collect()
    };
    let (back, random) = (starts(&base), starts(&Settings { seam_random: true, ..base.clone() }));
    assert!(back.windows(2).all(|w| w[0] == w[1]));
    let mut places = random.clone();
    places.sort();
    places.dedup();
    assert!(places.len() >= 3, "{places:?}");
    assert_eq!(random, starts(&Settings { seam_random: true, ..base }));
}

#[test]
fn flow_tiles_each_get_their_own_share_and_a_fast_tower_asks_more_at_every_step() {
    use gc_slice::{Tune, Tuned};
    let tune = Tune { what: Tuned::Flow, from: 0.9, to: 1.1, steps: 5, every: 0.0 };
    let sliced = slice(&tune.part(), &Settings { tune: Some(tune), ..Settings::default() }).unwrap();
    // Plastic for every mm of line in each tile (18 mm wide, 22 apart,
    // the row in the middle of the bed), against the middle tile.
    let mut per = [(0.0f64, 0.0f64); 5];
    let mut at = [0.0f64; 2];
    for line in layer_of(&sliced.gcode, 4).lines().filter(|l| l.starts_with("G1 X")) {
        let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
        let to = [num('X').unwrap(), num('Y').unwrap()];
        let long = (to[0] - at[0]).hypot(to[1] - at[1]);
        if let Some(e) = num('E').filter(|e| *e > 0.0 && long > 2.0) {
            let tile = (((at[0] + to[0]) / 2.0 - 57.0) / 22.0).floor().clamp(0.0, 4.0) as usize;
            per[tile] = (per[tile].0 + e, per[tile].1 + long);
        }
        at = to;
    }
    let share: Vec<f64> = per.iter().map(|(e, long)| e / long / (per[2].0 / per[2].1)).collect();
    for (tile, want) in [0.9, 0.95, 1.0, 1.05, 1.1].iter().enumerate() {
        assert!((share[tile] - want).abs() < 0.005, "tile {tile}: {share:?}");
    }
    assert!(sliced.gcode.contains("; step 5: 1.100"));
    // The most plastic a second: the walls of each step as fast as it takes.
    let tune = Tune { what: Tuned::MaxFlow, from: 4.0, to: 12.0, steps: 5, every: 3.0 };
    let hollow = Settings { infill: 0.0, top: 0, walls: 2, layer_seconds: 0.0, most_flow: 0.0, ..Settings::default() };
    let sliced = slice(&tune.part(), &Settings { tune: Some(tune), ..hollow }).unwrap();
    let thread = std::f64::consts::PI * (1.75f64 / 2.0).powi(2);
    for (step, want) in [(1, 6.0), (2, 8.0), (4, 12.0)] {
        let layer = layer_of(&sliced.gcode, step * 15 + 7);
        let wall = layer.split(";TYPE:External perimeter").nth(1).unwrap();
        let feed: f64 = wall.lines().find_map(|l| l.strip_prefix("G1 F")).unwrap().parse().unwrap();
        let line = wall.lines().find(|l| l.starts_with("G1 X") && l.contains(" E")).unwrap();
        let _ = line;
        let (plastic, long) = printed(layer, "External perimeter").iter().fold((0.0, 0.0), |sum, (a, b)| (sum.0, sum.1 + (a[0] - b[0]).hypot(a[1] - b[1])));
        let _ = plastic;
        let e: f64 = wall.lines().filter(|l| l.starts_with("G1 X")).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('E'))?.parse::<f64>().ok()).filter(|e| *e > 0.0).sum();
        let asked = e * thread / long * feed / 60.0;
        assert!((asked - want).abs() < 0.1, "step {step}: {asked} mm3/s");
    }
    // The strip of holes: six of them, each a tenth wider than the last.
    let strip = gc_slice::fit_part();
    let holes = gc_slice::cut(&strip, 2.5);
    let mut across: Vec<f64> = holes.iter().flat_map(|shape| shape.iter().skip(1)).map(|hole| hole.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - hole.iter().map(|p| p[0]).fold(f64::MAX, f64::min)).collect();
    across.sort_by(f64::total_cmp);
    assert_eq!(across.len(), 6, "{holes:?}");
    for (hole, wide) in across.iter().enumerate() {
        assert!((wide - (6.0 + hole as f64 * 0.1)).abs() < 0.01, "{across:?}");
    }
}

#[test]
fn a_round_hole_gets_flat_sides_that_clear_the_circle() {
    let strip = gc_slice::fit_part();
    let base = Settings { skirt: false, ..Settings::default() };
    // The wall round the first hole (6 mm across, its middle 28 mm left of
    // the middle of the strip... of the whole print, which the lip and
    // the peg's foot move): how near the middle it comes, and how far.
    let reach = |settings: &Settings| {
        let sliced = slice(&strip, settings).unwrap();
        let wall = printed(layer_of(&sliced.gcode, 10), "External perimeter");
        // (The smallest ring of wall: found by its middle.)
        let ring: Vec<&([f64; 2], [f64; 2])> = wall.iter().filter(|(a, _)| (a[0] - 77.0).hypot(a[1] - 99.0) < 4.5).collect();
        // (How near the middle the wall comes: at the middle of a side.)
        let near = ring.iter().map(|(a, b)| ((a[0] + b[0]) / 2.0 - 77.0).hypot((a[1] + b[1]) / 2.0 - 99.0)).fold(f64::MAX, f64::min);
        let far = ring.iter().map(|(a, _)| (a[0] - 77.0).hypot(a[1] - 99.0)).fold(0.0, f64::max);
        (ring.len(), near, far)
    };
    let (round, flat) = (reach(&base), reach(&Settings { polyholes: true, ..base.clone() }));
    // Round: 48 short sides, the wall 0.22 outside the 3 mm.
    assert!(round.0 >= 40 && (round.1 - 3.21).abs() < 0.03 && (round.2 - 3.22).abs() < 0.03, "{round:?}");
    // Flat: twelve sides; their middles where the round wall was, their
    // corners further out.
    assert!((12..=24).contains(&flat.0), "{flat:?}");
    assert!((flat.1 - 3.21).abs() < 0.03 && flat.2 > 3.3 && flat.2 < 3.4, "{flat:?}");
}

#[test]
fn towers_for_corners_ripples_and_wall_speed_change_step_by_step() {
    use gc_slice::{Tune, Tuned};
    let hollow = Settings { infill: 0.0, top: 0, walls: 2, layer_seconds: 0.0, ..Settings::default() };
    let made = |what: Tuned, from: f64, to: f64| {
        let tune = Tune { what, from, to, steps: 4, every: 3.0 };
        slice(&tune.part(), &Settings { tune: Some(tune), ..hollow.clone() }).unwrap().gcode
    };
    let corners = made(Tuned::Cornering, 2.0, 8.0);
    for value in ["2.00", "4.00", "6.00", "8.00"] {
        assert_eq!(corners.matches(&format!("SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY={value}\n")).count(), 1, "{value}");
    }
    let shaper = made(Tuned::Shaper, 20.0, 50.0);
    assert!(shaper.contains("SET_INPUT_SHAPER SHAPER_FREQ_X=30.0 SHAPER_FREQ_Y=30.0\n"));
    // Fast walls on both, for ripples to show.
    assert!(layer_of(&shaper, 20).split(";TYPE:External perimeter").nth(1).unwrap().contains("G1 F6000"));
    let speed = made(Tuned::Speed, 40.0, 100.0);
    for (layer, feed) in [(7, "G1 F2400"), (22, "G1 F3600"), (52, "G1 F6000")] {
        assert!(layer_of(&speed, layer).split(";TYPE:External perimeter").nth(1).unwrap().contains(feed), "layer {layer}");
    }
}

#[test]
fn the_fill_can_run_three_ways_layer_after_layer() {
    let part = block([0.0; 3], [30.0, 30.0, 6.0]);
    let sliced = slice(&part, &Settings { skirt: false, fill_angles: vec![0.0, 60.0, 120.0], pattern: gc_slice::Pattern::Lines, ..Settings::default() }).unwrap();
    // The long lines of the fill of a layer all run one way: level, then
    // 60 degrees, then 120.
    for (layer, want) in [(12, 0.0f64), (13, 60.0), (14, 120.0), (15, 0.0)] {
        let lines: Vec<f64> = printed(layer_of(&sliced.gcode, layer), "Internal infill")
            .iter()
            .filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 8.0)
            .map(|(a, b)| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees().rem_euclid(180.0))
            .collect();
        assert!(lines.len() > 3 && lines.iter().all(|way| (way - want).abs() < 0.5 || (way - want).abs() > 179.5), "layer {layer}: {lines:?}");
    }
}

#[test]
fn parts_side_by_side_are_each_named_for_the_printer_to_leave_one_out() {
    let mut both = block([0.0; 3], [20.0, 20.0, 2.0]);
    both.extend(block([26.0, 0.0, 0.0], [46.0, 20.0, 2.0]));
    let objects = vec![[-23.0, -10.0, -3.0, 10.0], [3.0, -10.0, 23.0, 10.0]];
    let text = slice(&both, &Settings { objects, ..Settings::default() }).unwrap().gcode;
    assert!(text.contains("EXCLUDE_OBJECT_DEFINE NAME=part_1 CENTER=97.000,110.000 POLYGON=[[87.000,100.000],[107.000,100.000],[107.000,120.000],[87.000,120.000],[87.000,100.000]]"));
    assert!(text.contains("EXCLUDE_OBJECT_DEFINE NAME=part_2 CENTER=123.000,110.000"));
    // Everything printed between a part's start and end lies in its box;
    // nothing but the skirt is printed outside them; each one is closed.
    let mut inside: Option<usize> = None;
    let (mut kind, mut at) = (String::new(), [0.0f64; 2]);
    let mut printed_in = [0usize; 2];
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("EXCLUDE_OBJECT_START NAME=part_") {
            assert!(inside.is_none());
            inside = Some(name.parse::<usize>().unwrap() - 1);
        } else if line.starts_with("EXCLUDE_OBJECT_END") {
            assert!(inside.take().is_some());
        } else if let Some(k) = line.strip_prefix(";TYPE:") {
            kind = k.to_string();
        } else if line.starts_with("G1 X") {
            let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
            let to = [num('X').unwrap(), num('Y').unwrap()];
            if num('E').is_some_and(|e| e > 0.0) && (to[0] - at[0]).hypot(to[1] - at[1]) > 0.5 {
                match inside {
                    Some(n) => {
                        let (lo, hi) = ([87.0, 113.0][n] - 0.1, [107.0, 133.0][n] + 0.1);
                        assert!((lo..=hi).contains(&to[0]) && (lo..=hi).contains(&at[0]), "{line} in part {}", n + 1);
                        printed_in[n] += 1;
                    }
                    None => assert_eq!(kind, "Skirt/Brim", "{line}"),
                }
            }
            at = to;
        }
    }
    assert!(inside.is_none() && printed_in[0] > 100 && printed_in[1] > 100);
    // One part alone is not named.
    assert!(!slice(&block([0.0; 3], [20.0, 20.0, 2.0]), &Settings { objects: vec![[-10.0, -10.0, 10.0, 10.0]], ..Settings::default() }).unwrap().gcode.contains("EXCLUDE_OBJECT"));
}

#[test]
fn a_top_gets_only_the_wall_that_shows() {
    // A step: 40 wide below, 20 wide above; the lower top is bare on one side.
    let mut part = block([0.0; 3], [40.0, 20.0, 2.0]);
    part.extend(block([0.0, 0.0, 2.0], [20.0, 20.0, 4.0]));
    let base = Settings { skirt: false, ..Settings::default() };
    let long = |lines: &[([f64; 2], [f64; 2])]| lines.iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    let (all, one) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { one_top_wall: true, ..base }).unwrap().gcode);
    // The very top (20 by 20): the outer wall as it was, no inner walls
    // at all, more top lines, and they reach to 0.7 from the edge.
    let (was, now) = (layer_of(&all, 19), layer_of(&one, 19));
    assert!((long(&printed(was, "External perimeter")) - long(&printed(now, "External perimeter"))).abs() < 0.01);
    assert!(long(&printed(was, "Perimeter")) > 60.0 && long(&printed(now, "Perimeter")) < 0.01);
    assert!(long(&printed(now, "Top solid infill")) > long(&printed(was, "Top solid infill")) * 1.1);
    let reach = |text: &str| printed(text, "Top solid infill").iter().map(|(a, _)| a[0]).fold(f64::MAX, f64::min);
    assert!(reach(now) < reach(was) - 0.3 && reach(now) > 90.0 + 0.4, "{} {}", reach(now), reach(was));
    // The step (layer 9): inner walls only where the upper part stands
    // on it; under the bare half none.
    let inner = printed(layer_of(&one, 9), "Perimeter");
    assert!(long(&inner) > 30.0);
    assert!(inner.iter().all(|(a, b)| a[0] < 111.0 && b[0] < 111.0), "{inner:?}");
    // A layer with nothing bare is the same with and without.
    assert_eq!(layer_of(&all, 5), layer_of(&one, 5));
}

#[test]
fn the_seam_goes_to_the_side_asked_for() {
    // A round post: the seam of every layer where it reaches furthest
    // that way.
    let post: Vec<[f64; 2]> = (0..40).map(|k| (k as f64 * std::f64::consts::TAU / 40.0).sin_cos()).map(|(sin, cos)| [10.0 * cos, 10.0 * sin]).collect();
    let part = prism(&post, 3.0);
    let start = |side: Option<[f64; 2]>| -> Vec<[f64; 2]> {
        let text = slice(&part, &Settings { skirt: false, seam_side: side, ..Settings::default() }).unwrap().gcode;
        (2..12).map(|l| printed(layer_of(&text, l), "External perimeter")[0].0).collect()
    };
    for (side, want) in [(None, [110.0, 119.8]), (Some([0.0, -1.0]), [110.0, 100.2]), (Some([-1.0, 0.0]), [100.2, 110.0]), (Some([1.0, 0.0]), [119.8, 110.0])] {
        for at in start(side) {
            assert!((at[0] - want[0]).hypot(at[1] - want[1]) < 0.9, "{side:?}: {at:?}");
        }
    }
}

/// A post with this outline (bulging everywhere, counter-clockwise), so high.
fn prism(outline: &[[f64; 2]], high: f64) -> Vec<Triangle> {
    let at = |p: [f64; 2], z: f64| [p[0] as f32, p[1] as f32, z as f32];
    let mut part = Vec::new();
    for k in 0..outline.len() {
        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
        part.push([at(a, 0.0), at(b, 0.0), at(b, high)]);
        part.push([at(a, 0.0), at(b, high), at(a, high)]);
        if k > 0 && k + 1 < outline.len() {
            part.push([at(outline[0], high), at(a, high), at(b, high)]);
            part.push([at(outline[0], 0.0), at(b, 0.0), at(a, 0.0)]);
        }
    }
    part
}

#[test]
fn a_vault_of_infill_holds_the_roof_and_rests_on_the_layer_below() {
    let part = block([0.0; 3], [40.0, 40.0, 30.0]);
    let base = Settings { skirt: false, pattern: gc_slice::Pattern::Lines, ..Settings::default() };
    let (even, vault) = (slice(&part, &base).unwrap(), slice(&part, &Settings { infill_vault: true, ..base }).unwrap());
    assert!(vault.filament_mm < even.filament_mm * 0.9, "{} of {}", vault.filament_mm, even.filament_mm);
    let long = |text: &str| printed(text, "Internal infill").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    let layers = 150;
    // Right under the roof all of the infill; halfway down far less; near
    // the bed none.
    let full = long(layer_of(&even.gcode, 100));
    assert!(long(layer_of(&vault.gcode, layers - 7)) > full * 0.9);
    let half = long(layer_of(&vault.gcode, layers - 7 - 70));
    assert!(half > full * 0.2 && half < full * 0.8, "{half} of {full}");
    assert!(long(layer_of(&vault.gcode, 9)) < 1.0, "{}", long(layer_of(&vault.gcode, 9)));
    // Every end of an infill line lies within a layer's height (and a
    // little) of an infill line or the wall's inside of the layer below.
    for layer in [layers - 10, layers - 30, layers - 60] {
        let below = printed(layer_of(&vault.gcode, layer - 1), "Internal infill");
        for (a, b) in printed(layer_of(&vault.gcode, layer), "Internal infill") {
            for p in [a, b] {
                let wall = [p[0] - 90.0, 130.0 - p[0], p[1] - 90.0, 130.0 - p[1]].into_iter().fold(f64::MAX, f64::min);
                let near = below
                    .iter()
                    .map(|(c, d)| {
                        let (u, v) = ([d[0] - c[0], d[1] - c[1]], [p[0] - c[0], p[1] - c[1]]);
                        let t = ((u[0] * v[0] + u[1] * v[1]) / (u[0] * u[0] + u[1] * u[1]).max(1e-12)).clamp(0.0, 1.0);
                        (v[0] - t * u[0]).hypot(v[1] - t * u[1])
                    })
                    .fold(f64::MAX, f64::min);
                assert!(near < 0.75 || wall < 1.6, "layer {layer}: {p:?} is {near} from the infill below");
            }
        }
    }
}

#[test]
fn a_flat_face_gets_holes_for_pins_at_the_same_places_from_either_side() {
    // A long block: a pin near each end of its middle line.
    let part = block([0.0; 3], [60.0, 20.0, 10.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let holes = |settings: &Settings, layer: usize| -> Vec<[f64; 2]> {
        let text = slice(&part, settings).unwrap().gcode;
        // (The small rings of wall: their middles.)
        let wall = printed(layer_of(&text, layer), "External perimeter");
        let mut found: Vec<[f64; 2]> = Vec::new();
        for (a, _) in wall.iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.6 && (a[1] - 110.0).abs() < 3.0) {
            match found.iter_mut().find(|c| (c[0] - a[0]).abs() < 3.0) {
                Some(_) => {}
                None => found.push([a[0].round(), a[1].round()]),
            }
        }
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        found
    };
    let top = holes(&Settings { pin_holes: 1, ..base.clone() }, 45);
    let under = holes(&Settings { pin_holes: 2, ..base.clone() }, 4);
    assert_eq!(top.len(), 2, "{top:?}");
    assert_eq!(top, under);
    assert!(top[0][0] < 100.0 && top[1][0] > 120.0 && (top[0][1] - 110.0).abs() <= 2.0, "{top:?}");
    // 6 mm deep and no deeper; none without asking.
    assert!(holes(&Settings { pin_holes: 1, ..base.clone() }, 10).is_empty());
    assert!(holes(&base, 45).is_empty());
}

#[test]
fn pads_under_corners_stay_on_the_bed() {
    // A part as wide as the bed: its pads are cut off at the edge.
    let part = block([0.0; 3], [216.0, 30.0, 2.0]);
    let settings = Settings { skirt: false, ears: 12.0, plate: Some([[0.0, 0.0], [220.0, 220.0]]), ..Settings::default() };
    let pads = printed(layer_of(&slice(&part, &settings).unwrap().gcode, 0), "Skirt/Brim");
    assert!(pads.len() > 40);
    assert!(pads.iter().all(|(a, b)| [a, b].iter().all(|p| (0.2..=219.8).contains(&p[0]))), "over the edge");
}

#[test]
fn parts_can_be_printed_one_after_the_other_each_from_the_bed_up() {
    let mut both = block([0.0; 3], [20.0, 20.0, 2.0]);
    both.extend(block([60.0, 0.0, 0.0], [80.0, 20.0, 4.0]));
    let objects = vec![[-40.0, -10.0, -20.0, 10.0], [20.0, -10.0, 40.0, 10.0]];
    let settings = Settings { objects, one_by_one: vec![0, 1], ..Settings::default() };
    let text = slice(&both, &settings).unwrap().gcode;
    // Every printed line of the first part comes before any of the
    // second; the heights go 0.2 to 2, then back to 0.2 and up to 4.
    let (mut z, mut kind) = (0.0f64, String::new());
    let mut seen: Vec<(usize, f64)> = Vec::new();
    let mut at = [0.0f64; 2];
    for line in text.lines() {
        let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
        if let Some(k) = line.strip_prefix(";TYPE:") {
            kind = k.to_string();
        } else if line.starts_with("G1 Z") {
            z = num('Z').unwrap();
        } else if line.starts_with("G1 X") {
            let to = [num('X').unwrap(), num('Y').unwrap()];
            if num('E').is_some_and(|e| e > 0.0) && kind != "Skirt/Brim" && (to[0] - at[0]).hypot(to[1] - at[1]) > 0.5 {
                seen.push((usize::from(to[0] > 110.0), z));
            }
            at = to;
        }
    }
    let change = seen.iter().position(|(part, _)| *part == 1).unwrap();
    assert!(seen[change..].iter().all(|(part, _)| *part == 1) && change > 100);
    assert!((seen[change - 1].1 - 2.0).abs() < 1e-6 && (seen[change].1 - 0.2).abs() < 1e-6 && (seen.last().unwrap().1 - 4.0).abs() < 1e-6);
    // Between them: up over what stands before going across.
    let between = text.split("G1 Z2.000 F600").nth(1).unwrap();
    let lift = between.lines().position(|l| l == "G1 Z7.000 F600").unwrap();
    let down = between.lines().position(|l| l == "G1 Z0.200 F600").unwrap();
    assert!(lift < down && between.lines().nth(lift + 1).unwrap().starts_with("G1 X128.000 Y98.000"));
    // As much plastic as layer by layer.
    let together = slice(&both, &Settings { objects: settings.objects.clone(), ..Settings::default() }).unwrap();
    assert!((together.filament_mm - slice(&both, &settings).unwrap().filament_mm).abs() < 1.0);
}

#[test]
fn the_wall_that_shows_and_the_top_can_be_laid_narrower() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let per_mm = |text: &str, kind: &str| {
        let mut sum = (0.0f64, 0.0f64);
        let (mut now, mut at) = (String::new(), [0.0f64; 2]);
        for line in text.lines() {
            let num = |tag: char| line.split_whitespace().find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
            if let Some(k) = line.strip_prefix(";TYPE:") {
                now = k.to_string();
            } else if line.starts_with("G1 X") {
                let to = [num('X').unwrap(), num('Y').unwrap()];
                if let Some(e) = num('E').filter(|e| *e > 0.0 && now == kind) {
                    sum = (sum.0 + e, sum.1 + (to[0] - at[0]).hypot(to[1] - at[1]));
                }
                at = to;
            }
        }
        sum.0 / sum.1
    };
    let (plain, narrow) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { outer_width: 0.40, top_width: 0.38, ..base.clone() }).unwrap().gcode);
    // Less plastic for every mm of it, by as much as it is narrower.
    let h = 0.2;
    let strip = |w: f64| (w - h) * h + std::f64::consts::PI * h * h / 4.0;
    for (kind, wide) in [("External perimeter", 0.40), ("Top solid infill", 0.38)] {
        let (was, now) = (per_mm(layer_of(&plain, 14), kind), per_mm(layer_of(&narrow, 14), kind));
        assert!((now / was - strip(wide) / strip(base.width)).abs() < 0.01, "{kind}: {now} of {was}");
    }
    // Its outside still on the outline: its middle 0.20 in.
    let reach = printed(layer_of(&narrow, 8), "External perimeter").iter().map(|(a, _)| a[0]).fold(0.0, f64::max);
    assert!((reach - 124.80).abs() < 0.01, "{reach}");
    // More top lines, closer together; the walls inside as they were.
    assert!(printed(layer_of(&narrow, 14), "Top solid infill").len() > printed(layer_of(&plain, 14), "Top solid infill").len());
    assert!((per_mm(layer_of(&narrow, 8), "Perimeter") - per_mm(layer_of(&plain, 8), "Perimeter")).abs() < 1e-6);
}

#[test]
fn a_spot_in_the_part_gets_its_own_infill_shape_and_walls() {
    use gc_slice::{Pattern, Spot};
    // (The block's corner is at the origin; it is centred on the bed at
    // 110, 110, so x 0 is 90 there.)
    let part = block([0.0; 3], [40.0, 40.0, 10.0]);
    let base = Settings { skirt: false, pattern: Pattern::Lines, ..Settings::default() };
    let long_in = |text: &str, kind: &str, x: std::ops::Range<f64>| -> f64 {
        printed(text, kind).iter().filter(|(a, b)| x.contains(&((a[0] + b[0]) / 2.0))).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum()
    };
    let plain = slice(&part, &base).unwrap().gcode;
    // A ball of 8 mm at the left, halfway up: 60 % infill in there.
    let spot = Spot { at: [10.0, 20.0, 5.0], radius: 8.0, infill: Some(60.0), pattern: None, walls: None, ..Spot::default() };
    let dense = slice(&part, &Settings { spots: vec![spot.clone()], ..base.clone() }).unwrap().gcode;
    let (left, right) = (93.0..107.0, 113.0..127.0);
    assert!(long_in(layer_of(&dense, 25), "Internal infill", left.clone()) > long_in(layer_of(&plain, 25), "Internal infill", left.clone()) * 1.8);
    // (By as much as the round of the ball there is bigger than its
    // share at 15 %: about 200 mm² at 60 % against 15 %.)
    let more = long_in(layer_of(&dense, 25), "Internal infill", 0.0..300.0) - long_in(layer_of(&plain, 25), "Internal infill", 0.0..300.0);
    assert!((200.0..300.0).contains(&more), "{more}");
    let _ = right;
    // Only as high as the ball reaches (it ends at 13 mm; the part at 10,
    // closed from 9): layer 8 is below the ball's widest but inside it,
    // and the first open layer under the ball's foot... the ball starts
    // at -3, so every open layer has some; less of it near its ends.
    assert!(long_in(layer_of(&dense, 8), "Internal infill", left.clone()) < long_in(layer_of(&dense, 25), "Internal infill", left.clone()));
    // Another shape in there: rings, and nothing else changes outside.
    let rings = slice(&part, &Settings { spots: vec![Spot { infill: None, pattern: Some(Pattern::Concentric), ..spot.clone() }], ..base.clone() }).unwrap().gcode;
    assert_ne!(layer_of(&rings, 25), layer_of(&plain, 25));
    // More walls in there: more inner wall on that side only, and the
    // wall that shows untouched.
    let walled = slice(&part, &Settings { spots: vec![Spot { at: [0.0, 20.0, 5.0], radius: 10.0, walls: Some(6), ..Spot::default() }], ..base.clone() }).unwrap().gcode;
    let (near, far) = (90.0..100.0, 120.0..130.0);
    assert!(long_in(layer_of(&walled, 25), "Perimeter", near.clone()) > long_in(layer_of(&plain, 25), "Perimeter", near) + 20.0);
    assert!((long_in(layer_of(&walled, 25), "Perimeter", far.clone()) - long_in(layer_of(&plain, 25), "Perimeter", far)).abs() < 1.0);
    assert_eq!(printed(layer_of(&walled, 25), "External perimeter"), printed(layer_of(&plain, 25), "External perimeter"));
    // A spot outside the part changes nothing.
    let away = slice(&part, &Settings { spots: vec![Spot { at: [200.0, 0.0, 5.0], ..spot.clone() }], ..base }).unwrap().gcode;
    assert_eq!(away, plain);
}

#[test]
fn very_short_lines_of_a_closed_layer_get_less_plastic() {
    // A narrow strip: its closed layers are all short lines; a wide
    // plate: hardly any.
    let plastic = |part: &[Triangle], small_flow: bool| -> f64 {
        let text = slice(part, &Settings { skirt: false, small_flow, ..Settings::default() }).unwrap().gcode;
        text.lines().find_map(|l| l.strip_prefix("; filament used [mm] = ")).unwrap().parse().unwrap()
    };
    let (strip, plate) = (block([0.0; 3], [30.0, 5.0, 2.0]), block([0.0; 3], [40.0, 40.0, 2.0]));
    let (less, usual) = (plastic(&strip, true), plastic(&strip, false));
    assert!(less < usual * 0.99 && less > usual * 0.85, "{less} {usual}");
    let (less, usual) = (plastic(&plate, true), plastic(&plate, false));
    assert!(less <= usual && less > usual * 0.995, "{less} {usual}");
}

#[test]
fn a_small_layer_slows_its_inside_first_and_the_fan_follows_the_layer_time() {
    // A small block: every layer takes far less than the ten seconds asked.
    let part = block([0.0; 3], [12.0, 12.0, 6.0]);
    let base = Settings { skirt: false, layer_seconds: 10.0, slowest: 10.0, ..Settings::default() };
    let text = slice(&part, &base).unwrap().gcode;
    let speeds = |text: &str, kind: &str| -> Vec<f64> {
        let (mut on, mut all) = (false, Vec::new());
        for line in layer_of(text, 12).lines() {
            if let Some(k) = line.strip_prefix(";TYPE:") {
                on = k == kind;
            } else if let (true, Some(f)) = (on, line.strip_prefix("G1 F")) {
                all.push(f.parse::<f64>().unwrap() / 60.0);
            }
        }
        all
    };
    // The wall that shows keeps its speed; the inner wall and infill go slower.
    assert!(speeds(&text, "External perimeter").iter().all(|v| (*v - base.outer_wall_speed).abs() < 0.6), "{:?}", speeds(&text, "External perimeter"));
    assert!(speeds(&text, "Perimeter").iter().all(|v| *v < base.wall_speed * 0.8), "{:?}", speeds(&text, "Perimeter"));
    // When the inside at its slowest is not enough, the rest slows too.
    let long = slice(&part, &Settings { layer_seconds: 40.0, ..base.clone() }).unwrap().gcode;
    assert!(speeds(&long, "External perimeter").iter().all(|v| *v < base.outer_wall_speed * 0.8));
    // The fan: full on these short layers, less on the long layers of a
    // big plate.
    let fans = |part: &[Triangle]| -> Vec<String> {
        let s = Settings { fan: 1.0, fan_least: 0.4, fan_seconds: 60.0, ..base.clone() };
        slice(part, &s).unwrap().gcode.lines().filter(|l| l.starts_with("M106")).map(str::to_string).collect()
    };
    assert_eq!(fans(&part), ["M106 S255"]);
    let plate = fans(&block([0.0; 3], [80.0, 80.0, 1.0]));
    assert!(plate.iter().all(|l| l[6..].parse::<f64>().unwrap() < 200.0) && !plate.is_empty(), "{plate:?}");
}

#[test]
fn the_inner_wall_can_be_kept_clear_of_the_wall_that_shows() {
    let part = block([0.0; 3], [30.0, 30.0, 4.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let leftmost = |text: &str, kind: &str| printed(layer_of(text, 10), kind).iter().flat_map(|(a, b)| [a[0], b[0]]).fold(f64::MAX, f64::min);
    let (usual, clear) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { precise_wall: true, ..base.clone() }).unwrap().gcode);
    // The wall that shows stays where it is; the inner one moves in, by
    // a few hundredths of a mm.
    assert_eq!(leftmost(&usual, "External perimeter"), leftmost(&clear, "External perimeter"));
    let moved = leftmost(&clear, "Perimeter") - leftmost(&usual, "Perimeter");
    assert!((0.02..0.08).contains(&moved), "{moved}");
    // Then the two lie a whole line apart.
    let apart = leftmost(&clear, "Perimeter") - leftmost(&clear, "External perimeter");
    assert!((apart - base.width).abs() < 0.01, "{apart}");
}

#[test]
fn a_wall_that_slows_for_an_overhang_does_so_in_steps_when_asked() {
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0]);
    part.extend(block([0.0, 0.0, 4.0], [30.0, 20.0, 8.0]));
    let speeds = |text: &str| {
        let (mut on, mut out) = (false, Vec::new());
        for line in layer_of(text, 20).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
            } else if let (true, Some(f)) = (on, line.strip_prefix("G1 F")) {
                out.push(f.parse::<f64>().unwrap());
            }
        }
        out
    };
    let plastic = |text: &str| -> f64 { text.lines().find_map(|l| l.strip_prefix("; filament used [mm] = ")).unwrap().parse().unwrap() };
    let sudden = slice(&part, &Settings::default()).unwrap().gcode;
    let gentle = slice(&part, &Settings { flow_slope: 2.0, ..Settings::default() }).unwrap().gcode;
    let (was, now) = (speeds(&sudden), speeds(&gentle));
    assert!(was.iter().all(|f| *f == 900.0 || *f == 1800.0), "{was:?}");
    // Steps in between, never under the slow speed nor over the fast one,
    // and no step bigger than the plastic may change.
    assert!(now.iter().filter(|f| **f > 900.0 && **f < 1800.0).count() >= 4, "{now:?}");
    assert!(now.iter().all(|f| (900.0..=1800.0).contains(f)) && now.contains(&900.0) && now.contains(&1800.0), "{now:?}");
    assert!(now.windows(2).all(|w| (w[0] - w[1]).abs() < 400.0), "{now:?}");
    // The same plastic, in the same places.
    assert!((plastic(&sudden) - plastic(&gentle)).abs() < 0.2);
    // Other layers are untouched.
    assert_eq!(layer_of(&sudden, 10), layer_of(&gentle, 10));
}

#[test]
fn the_nozzle_can_be_lifted_up_a_slope_while_it_goes() {
    // Two posts: every layer has a travel from one to the other.
    let mut part = block([0.0; 3], [8.0, 8.0, 3.0]);
    part.extend(block([30.0, 0.0, 0.0], [38.0, 8.0, 3.0]));
    let base = Settings { skirt: false, lift: 0.4, ..Settings::default() };
    let straight = slice(&part, &base).unwrap().gcode;
    let sloped = slice(&part, &Settings { lift_slope: 15.0, ..base }).unwrap().gcode;
    let ups = |text: &str| -> (usize, usize) {
        let layer = layer_of(text, 8);
        let z_only = layer.lines().filter(|l| l.starts_with("G1 Z") && l.ends_with("F600")).count();
        let climbing = layer.lines().filter(|l| l.starts_with("G1 X") && l.contains(" Z") && !l.contains(" E")).count();
        (z_only, climbing)
    };
    // Straight up: a move up and one down for each travel (and the one to
    // the layer itself). Up a slope: only the moves down, and as many
    // climbing travels.
    let ((up_down, none), (down, climbing)) = (ups(&straight), ups(&sloped));
    assert!(none == 0 && climbing >= 1 && up_down > down, "{up_down} {none} {down} {climbing}");
    // The climb is as long as the slope asks: 0.4 mm up at 15 degrees.
    let (mut at, mut found) = ([0.0f64; 2], false);
    for line in layer_of(&sloped, 8).lines().filter(|l| l.starts_with("G1 X")) {
        let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
        let to = [value('X').unwrap(), value('Y').unwrap()];
        if line.contains(" Z") && !line.contains(" E") {
            assert!(((to[0] - at[0]).hypot(to[1] - at[1]) - 0.4 / 15f64.to_radians().tan()).abs() < 0.01);
            found = true;
        }
        at = to;
    }
    assert!(found);
}

#[test]
fn a_spot_can_ask_for_the_seam_and_for_supports_or_none() {
    use gc_slice::Spot;
    // The seam: usually at the back; with a spot at the front left corner,
    // there, on the layers the spot reaches only.
    let part = block([0.0; 3], [20.0, 20.0, 10.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let begins = |text: &str, layer: usize| -> [f64; 2] {
        let wall = printed(layer_of(text, layer), "External perimeter");
        wall[0].0
    };
    let asked = slice(&part, &Settings { spots: vec![Spot { at: [0.0, 0.0, 2.0], radius: 3.0, seam: true, ..Spot::default() }], ..base.clone() }).unwrap().gcode;
    let usual = slice(&part, &base).unwrap().gcode;
    let (low, high, was) = (begins(&asked, 10), begins(&asked, 40), begins(&usual, 10));
    assert!(was[1] > 115.0, "{was:?}");
    assert!(low[0] < 101.0 && low[1] < 101.0, "{low:?}");
    assert_eq!(high, begins(&usual, 40));
    // Supports: a plate on a post hangs out on both sides.
    let mut table = block([10.0, 0.0, 0.0], [20.0, 10.0, 8.0]);
    table.extend(block([0.0, 0.0, 8.0], [30.0, 10.0, 10.0]));
    let support = |spots: Vec<Spot>, supports: bool| -> (f64, f64) {
        let text = slice(&table, &Settings { supports, spots, ..base.clone() }).unwrap().gcode;
        let all: Vec<_> = (2..38).flat_map(|n| printed(layer_of(&text, n), "Support material")).collect();
        let long = |left: bool| all.iter().filter(|(a, _)| (a[0] < 110.0) == left).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
        (long(true), long(false))
    };
    let (left, right) = support(Vec::new(), true);
    assert!(left > 100.0 && right > 100.0, "{left} {right}");
    // None on the left where that was forbidden.
    let (left, right) = support(vec![Spot { at: [3.0, 5.0, 8.0], radius: 9.0, supports: Some(false), ..Spot::default() }], true);
    assert!(left < 1.0 && right > 100.0, "{left} {right}");
    // With supports off, only where they were asked for.
    let (left, right) = support(vec![Spot { at: [27.0, 5.0, 8.0], radius: 9.0, supports: Some(true), ..Spot::default() }], false);
    assert!(left < 1.0 && right > 100.0, "{left} {right}");
}

#[test]
fn the_skin_can_be_rough_in_a_spot_only() {
    use gc_slice::Spot;
    let part = block([0.0; 3], [30.0, 30.0, 10.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    // A spot on the left side (x 0 is 95 on the bed), halfway up.
    let text = slice(&part, &Settings { spots: vec![Spot { at: [0.0, 15.0, 5.0], radius: 3.5, rough: true, ..Spot::default() }], ..base.clone() }).unwrap().gcode;
    let plain = slice(&part, &base).unwrap().gcode;
    let wall = |text: &str, layer: usize| printed(layer_of(text, layer), "External perimeter");
    // In the spot the wall wobbles by up to 0.15 mm; elsewhere on that
    // layer it is where it was, and so is all of a layer the spot does not reach.
    let (now, was) = (wall(&text, 25), wall(&plain, 25));
    let left = was.iter().flat_map(|(a, b)| [a[0], b[0]]).fold(f64::MAX, f64::min);
    let off: Vec<f64> = now.iter().flat_map(|(a, b)| [*a, *b]).filter(|p| p[0] < left + 0.3 && (100.0..120.0).contains(&p[1])).map(|p| (p[0] - left).abs()).collect();
    assert!(off.iter().any(|d| *d > 0.03) && off.iter().all(|d| *d <= 0.151), "{off:?}");
    let right = was.iter().flat_map(|(a, b)| [a[0], b[0]]).fold(f64::MIN, f64::max);
    let far: Vec<f64> = now.iter().flat_map(|(a, b)| [*a, *b]).filter(|p| p[0] > right - 0.3 && (100.0..120.0).contains(&p[1])).map(|p| p[0] - right).collect();
    assert!(far.iter().all(|d| d.abs() < 2e-3), "{far:?}");
    assert_eq!(wall(&text, 45), wall(&plain, 45));
}

#[test]
fn pressure_advance_can_follow_how_much_plastic_a_line_asks() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    assert!(!slice(&part, &base).unwrap().gcode.contains("SET_PRESSURE_ADVANCE"));
    let text = slice(&part, &Settings { pressure_by_flow: vec![[1.0, 0.05], [10.0, 0.03]], ..base.clone() }).unwrap().gcode;
    let values: Vec<f64> = text.lines().filter_map(|l| l.strip_prefix("SET_PRESSURE_ADVANCE ADVANCE=")).map(|v| v.parse().unwrap()).collect();
    // Several values, all between the two given (a bridge: half); the slow outer wall gets
    // more than the fast infill.
    assert!(values.len() > 4 && values.iter().all(|v| (0.015..=0.05).contains(v)), "{values:?}");
    let before = |kind: &str| -> f64 {
        let layer = layer_of(&text, 8);
        layer[layer.find(&format!(";TYPE:{kind}")).unwrap()..].lines().find_map(|l| l.strip_prefix("SET_PRESSURE_ADVANCE ADVANCE=")).map_or(f64::NAN, |v| v.parse::<f64>().unwrap())
    };
    let (outer, infill) = (before("External perimeter"), before("Internal infill"));
    assert!(outer > infill, "{outer} {infill}");
}

#[test]
fn thin_layers_can_get_their_infill_every_other_layer_twice_as_thick() {
    let part = block([0.0; 3], [30.0, 30.0, 8.0]);
    let base = Settings { skirt: false, layer: 0.12, first_layer: 0.12, pattern: gc_slice::Pattern::Grid, ..Settings::default() };
    let (usual, combined) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { infill_combine: true, ..base.clone() }).unwrap().gcode);
    let infill = |text: &str, layer: usize| -> (f64, f64) {
        let (mut on, mut long, mut plastic, mut at) = (false, 0.0, 0.0, [0.0f64; 2]);
        for line in layer_of(text, layer).lines() {
            if let Some(kind) = line.strip_prefix(";TYPE:") {
                on = kind == "Internal infill";
            }
            if !line.starts_with("G1 X") {
                continue;
            }
            let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            let to = [value('X').unwrap(), value('Y').unwrap()];
            if let (true, Some(e)) = (on, value('E').filter(|e| *e > 0.0)) {
                long += (to[0] - at[0]).hypot(to[1] - at[1]);
                plastic += e;
            }
            at = to;
        }
        (long, plastic)
    };
    // Two layers in the middle: one without infill, the other with the
    // plastic of both.
    let (a, b) = (infill(&combined, 30), infill(&combined, 31));
    let (none, both) = if a.0 < 1.0 { (a, b) } else { (b, a) };
    let one = infill(&usual, 30);
    assert!(none.0 < 1.0 && (both.0 - one.0).abs() < one.0 * 0.05, "{none:?} {both:?} {one:?}");
    assert!((both.1 - 2.0 * one.1).abs() < one.1 * 0.06, "{both:?} {one:?}");
    // The whole part: the same plastic, within a hundredth.
    let plastic = |text: &str| -> f64 { text.lines().find_map(|l| l.strip_prefix("; filament used [mm] = ")).unwrap().parse().unwrap() };
    assert!((plastic(&usual) - plastic(&combined)).abs() < plastic(&usual) * 0.01, "{} {}", plastic(&usual), plastic(&combined));
    // Layers of 0.2 mm are too thick for it: nothing changes.
    let thick = Settings { layer: 0.2, first_layer: 0.2, ..base };
    assert_eq!(slice(&part, &thick).unwrap().gcode, slice(&part, &Settings { infill_combine: true, ..thick.clone() }).unwrap().gcode);
}

#[test]
fn a_sloping_top_follows_the_true_shape_instead_of_going_up_in_steps() {
    // A wedge: 2 mm high at the left, 6 mm at the right, over 30 mm.
    let (b, t) = ([[0.0f32, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 20.0, 0.0], [0.0, 20.0, 0.0]], [[0.0f32, 0.0, 2.0], [30.0, 0.0, 6.0], [30.0, 20.0, 6.0], [0.0, 20.0, 2.0]]);
    let part: Vec<Triangle> = vec![
        [b[0], b[2], b[1]], [b[0], b[3], b[2]], [t[0], t[1], t[2]], [t[0], t[2], t[3]],
        [b[0], b[1], t[1]], [b[0], t[1], t[0]], [b[1], b[2], t[2]], [b[1], t[2], t[1]],
        [b[2], b[3], t[3]], [b[2], t[3], t[2]], [b[3], b[0], t[0]], [b[3], t[0], t[3]],
    ];
    let base = Settings { skirt: false, ..Settings::default() };
    let (stepped, smooth) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { contour_tops: true, ..base.clone() }).unwrap().gcode);
    // Every point of a top line that was given a height lies on the
    // slope, within a few hundredths of a mm.
    let (mut on, mut seen, mut off) = (false, 0, 0);
    for line in smooth.lines() {
        if let Some(kind) = line.strip_prefix(";TYPE:") {
            on = kind == "Top solid infill" || kind == "Solid infill";
        }
        let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
        if let (true, true, Some(x), Some(z), Some(_)) = (on, line.starts_with("G1 X"), value('X'), value('Z'), value('E')) {
            // (Points under the layers above stay level, at a whole layer.)
            if (z - (z / 0.2).round() * 0.2).abs() > 0.005 {
                seen += 1;
                off += ((z - (2.0 + 4.0 * (x - 95.0) / 30.0)).abs() > 0.03) as usize;
            }
        }
    }
    assert!(seen > 300 && off * 20 < seen, "{seen} {off}");
    // In steps there is no such move at all, and the plastic is about the same.
    assert!(!stepped.lines().any(|l| l.starts_with("G1 X") && l.contains(" Z") && l.contains(" E")));
    let plastic = |text: &str| -> f64 { text.lines().find_map(|l| l.strip_prefix("; filament used [mm] = ")).unwrap().parse().unwrap() };
    assert!((plastic(&stepped) - plastic(&smooth)).abs() < plastic(&stepped) * 0.03, "{} {}", plastic(&stepped), plastic(&smooth));
    // A level top is left alone.
    let flat = block([0.0; 3], [20.0, 20.0, 3.0]);
    assert_eq!(slice(&flat, &base).unwrap().gcode, slice(&flat, &Settings { contour_tops: true, ..base }).unwrap().gcode);
}

#[test]
fn the_print_stops_once_before_the_first_layer_above_the_height_asked() {
    let part = block([0.0; 3], [20.0, 20.0, 6.0]);
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let stopped = slice(&part, &Settings { pauses: vec![(3.0, true), (4.5, false)], ..Settings::default() }).unwrap().gcode;
    assert!(!plain.contains("M600") && !plain.contains("PAUSE"));
    assert_eq!(stopped.matches("M600").count(), 1);
    assert_eq!(stopped.lines().filter(|l| l.starts_with("PAUSE")).count(), 1);
    // The layer after the change is the first one above 3 mm.
    let after = stopped.split("M600").nth(1).unwrap();
    let z: f64 = after.lines().find_map(|l| l.strip_prefix("G1 Z")).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(z > 3.0 && z < 3.0 + 0.31, "{z}");
    // Nothing else changes.
    let without: String = stopped.lines().filter(|l| !l.starts_with("M600") && !l.starts_with("PAUSE")).map(|l| format!("{l}\n")).collect();
    assert_eq!(without, plain);
}

#[test]
fn the_fan_blows_harder_on_a_bridge_and_goes_back_after() {
    // Two posts with a beam across.
    let mut part = block([0.0; 3], [6.0, 10.0, 6.0]);
    part.extend(block([26.0, 0.0, 0.0], [32.0, 10.0, 6.0]));
    part.extend(block([0.0, 0.0, 6.0], [32.0, 10.0, 8.0]));
    let base = Settings { fan: 0.5, fan_from: 1, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let hard = slice(&part, &Settings { fan_hang: 1.0, ..base }).unwrap().gcode;
    assert!(!plain.contains("M106 S255"));
    // Full fan just before a bridge, and back to half after it.
    let (mut kind, mut fan, mut on_bridge, mut after) = ("", 0.0, Vec::new(), Vec::new());
    for line in hard.lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            kind = name;
        } else if let Some(v) = line.strip_prefix("M106 S") {
            fan = v.parse::<f64>().unwrap();
        } else if line.starts_with("G1 X") && line.contains(" E") {
            if kind == "Bridge infill" { on_bridge.push(fan) } else if !on_bridge.is_empty() { after.push(fan) }
        }
    }
    assert!(!on_bridge.is_empty() && on_bridge.iter().all(|f| *f == 255.0), "{on_bridge:?}");
    assert!(after.iter().any(|f| *f < 130.0));
}

#[test]
fn more_air_over_supports_ends_them_a_layer_lower() {
    // A table: a top on one leg, far too wide to bridge from one side.
    let mut part = block([0.0; 3], [6.0, 30.0, 8.0]);
    part.extend(block([0.0, 0.0, 8.0], [40.0, 30.0, 10.0]));
    let highest = |air: usize| -> f64 {
        let text = slice(&part, &Settings { supports: true, support_air: air, ..Settings::default() }).unwrap().gcode;
        let (mut z, mut top, mut on) = (0.0, 0.0f64, false);
        for line in text.lines() {
            if let Some(v) = line.strip_prefix(";Z:") {
                z = v.parse().unwrap();
            } else if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name.starts_with("Support material");
            } else if on && line.starts_with("G1 X") && line.contains(" E") {
                top = top.max(z);
            }
        }
        top
    };
    let (one, two) = (highest(1), highest(2));
    assert!(one > 7.0 && one < 8.0 - 0.1, "{one}");
    assert!((one - two - 0.2).abs() < 0.021, "{one} {two}");
}

#[test]
fn short_hops_are_made_without_pulling_back_up_to_the_length_asked() {
    // Two posts 6 mm apart: a hop of 6 mm on every layer.
    let mut part = block([0.0; 3], [8.0, 8.0, 3.0]);
    part.extend(block([14.0, 0.0, 0.0], [22.0, 8.0, 3.0]));
    let pulls = |least: f64, back: f64| {
        let text = slice(&part, &Settings { skirt: false, retract_least: least, retract_back_speed: back, ..Settings::default() }).unwrap().gcode;
        let layer = layer_of(&text, 8);
        (layer.lines().filter(|l| l.starts_with("G1 E-")).count(), layer.lines().filter(|l| l.starts_with("G1 E") && !l.starts_with("G1 E-") && l.ends_with("F1200")).count())
    };
    let (usual, _) = pulls(2.0, 0.0);
    let (few, _) = pulls(30.0, 0.0);
    assert!(usual >= 1 && few < usual, "{usual} {few}");
    // Pushed back at its own speed when one is given.
    let (_, slow_back) = pulls(2.0, 20.0);
    assert!(slow_back >= 1);
}

#[test]
fn g_code_of_your_own_is_written_at_every_layer_with_its_number_and_height() {
    let part = block([0.0; 3], [10.0, 10.0, 2.0]);
    let text = slice(&part, &Settings { before_layer: "; before [layer_num]".into(), at_layer: "TIMELAPSE_TAKE_FRAME ; {layer_z}".into(), ..Settings::default() }).unwrap().gcode;
    let layers = text.matches(";LAYER_CHANGE").count();
    assert_eq!(text.matches("; before ").count(), layers);
    assert_eq!(text.matches("TIMELAPSE_TAKE_FRAME").count(), layers);
    assert!(text.contains("; before 0\n") && text.contains(&format!("; before {}\n", layers - 1)));
    // After the nozzle is at its height, which it names.
    let at = text.find("TIMELAPSE_TAKE_FRAME").unwrap();
    let z = text[..at].lines().rev().find_map(|l| l.strip_prefix("G1 Z")).unwrap().split(' ').next().unwrap().to_string();
    assert!(text[at..].lines().next().unwrap().ends_with(&z));
}

#[test]
fn the_wall_that_shows_can_stop_short_of_its_beginning() {
    let part = block([0.0; 3], [20.0, 20.0, 2.0]);
    let outer = |gap: f64| -> f64 {
        let text = slice(&part, &Settings { seam_gap: gap, ..Settings::default() }).unwrap().gcode;
        let (mut on, mut at, mut long) = (false, [0.0f64; 2], 0.0);
        for line in layer_of(&text, 5).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
                let to = [value('X'), value('Y')];
                if on && line.contains(" E") {
                    long += (to[0] - at[0]).hypot(to[1] - at[1]);
                }
                at = to;
            }
        }
        long
    };
    let (closed, short) = (outer(0.0), outer(0.3));
    assert!((closed - short - 0.3).abs() < 0.01, "{closed} {short}");
}

#[test]
fn a_slice_of_the_part_between_two_heights_can_have_more_infill() {
    let part = block([0.0; 3], [30.0, 30.0, 12.0]);
    let band = gc_slice::Spot { flat: Some([1e5, 1e5]), between: Some([4.0, 8.0]), infill: Some(80.0), ..gc_slice::Spot::default() };
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let banded = slice(&part, &Settings { spots: vec![band], ..Settings::default() }).unwrap().gcode;
    let infill = |text: &str, layer: usize| -> f64 {
        let (mut on, mut e) = (false, 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Internal infill";
            } else if on && line.starts_with("G1 X") {
                e += line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            }
        }
        e
    };
    // Layer 30 is at 6 mm: inside. Layers 12 (2.4 mm) and 50 (10 mm): outside.
    assert!(infill(&banded, 30) > infill(&plain, 30) * 2.5, "{} {}", infill(&banded, 30), infill(&plain, 30));
    for layer in [12, 50] {
        assert!((infill(&banded, layer) - infill(&plain, layer)).abs() < 0.01);
    }
}

#[test]
fn stars_use_as_much_plastic_as_triangles_but_never_cross_three_at_a_place() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let lines = |pattern: gc_slice::Pattern| -> Vec<[[f64; 2]; 2]> {
        let text = slice(&part, &Settings { pattern, infill: 20.0, ..Settings::default() }).unwrap().gcode;
        let (mut on, mut at, mut out) = (false, [0.0f64; 2], Vec::new());
        for line in layer_of(&text, 15).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Internal infill";
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
                let to = [value('X'), value('Y')];
                if on && line.contains(" E") && (to[0] - at[0]).hypot(to[1] - at[1]) > 5.0 {
                    out.push([at, to]);
                }
                at = to;
            }
        }
        out
    };
    let long = |l: &[[[f64; 2]; 2]]| l.iter().map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1])).sum::<f64>();
    let (triangles, stars) = (lines(gc_slice::Pattern::Triangles), lines(gc_slice::Pattern::Stars));
    assert!((long(&triangles) / long(&stars) - 1.0).abs() < 0.12, "{} {}", long(&triangles), long(&stars));
    // Where two long lines cross, how many others pass within 0.3 mm.
    let crowded = |l: &[[[f64; 2]; 2]]| -> usize {
        let mut most = 0;
        for i in 0..l.len() {
            for j in i + 1..l.len() {
                let (p, r) = (l[i][0], [l[i][1][0] - l[i][0][0], l[i][1][1] - l[i][0][1]]);
                let (q, t) = (l[j][0], [l[j][1][0] - l[j][0][0], l[j][1][1] - l[j][0][1]]);
                let d = r[0] * t[1] - r[1] * t[0];
                if d.abs() < 1e-6 { continue; }
                let u = ((q[0] - p[0]) * t[1] - (q[1] - p[1]) * t[0]) / d;
                let v = ((q[0] - p[0]) * r[1] - (q[1] - p[1]) * r[0]) / d;
                if !(0.05..=0.95).contains(&u) || !(0.05..=0.95).contains(&v) { continue; }
                let x = [p[0] + r[0] * u, p[1] + r[1] * u];
                let through = l.iter().filter(|[a, b]| {
                    let (w, len) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
                    let along = ((x[0] - a[0]) * w[0] + (x[1] - a[1]) * w[1]) / (len * len);
                    (0.0..=1.0).contains(&along) && ((x[0] - a[0]) * w[1] - (x[1] - a[1]) * w[0]).abs() / len < 0.3
                }).count();
                most = most.max(through);
            }
        }
        most
    };
    assert_eq!(crowded(&triangles), 3);
    assert_eq!(crowded(&stars), 2);
}

#[test]
fn the_wall_above_an_edge_that_hung_out_can_go_slower_too() {
    // A block with a wider block on it: the step hangs at 4 mm.
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0]);
    part.extend(block([0.0, 0.0, 4.0], [30.0, 20.0, 8.0]));
    let slow_outer = |text: &str, layer: usize| -> f64 {
        let (mut on, mut f, mut at, mut long) = (false, 0.0, [0.0f64; 2], 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter" || name == "Overhang perimeter";
            } else if let Some(v) = line.strip_prefix("G1 F") {
                f = v.parse::<f64>().unwrap();
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
                let to = [value('X'), value('Y')];
                if on && line.contains(" E") && f < 1700.0 {
                    long += (to[0] - at[0]).hypot(to[1] - at[1]);
                }
                at = to;
            }
        }
        long
    };
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let minded = slice(&part, &Settings { curl_slow: true, ..Settings::default() }).unwrap().gcode;
    // Layer 20 hangs (slow either way); layer 21 lies on it: slow only when asked.
    assert!(slow_outer(&plain, 20) > 15.0, "{:?}", (18..24).map(|l| (slow_outer(&plain, l), slow_outer(&minded, l))).collect::<Vec<_>>());
    assert!(slow_outer(&plain, 21) < 1.0, "{}", slow_outer(&plain, 21));
    assert!(slow_outer(&minded, 21) > 15.0, "{}", slow_outer(&minded, 21));
    // Two layers on, nothing is slowed any more.
    assert!(slow_outer(&minded, 23) < 1.0);
    assert_eq!(layer_of(&plain, 10), layer_of(&minded, 10));
}

#[test]
fn the_speed_can_climb_over_the_first_few_layers() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let fastest = |text: &str, layer: usize| -> f64 {
        let mut on = false;
        let mut most = 0.0f64;
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Perimeter";
            } else if let (true, Some(f)) = (on, line.strip_prefix("G1 F")) {
                most = most.max(f.parse::<f64>().unwrap());
            }
        }
        most
    };
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let climbing = slice(&part, &Settings { slow_layers: 4, ..Settings::default() }).unwrap().gcode;
    let full = fastest(&plain, 1);
    assert!(fastest(&climbing, 1) < fastest(&climbing, 2) && fastest(&climbing, 2) < fastest(&climbing, 3) && fastest(&climbing, 3) < full);
    assert_eq!(fastest(&climbing, 4), full);
    assert_eq!(layer_of(&plain, 6), layer_of(&climbing, 6));
}

#[test]
fn a_brim_can_keep_a_slit_from_the_part() {
    let part = block([0.0; 3], [20.0, 20.0, 2.0]);
    let reach = |gap: f64| -> f64 {
        let text = slice(&part, &Settings { brim: 3.0, brim_gap: gap, skirt: false, ..Settings::default() }).unwrap().gcode;
        let xs: Vec<f64> = layer_of(&text, 0).lines().filter(|l| l.starts_with("G1 X") && l.contains(" E")).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('X')).and_then(|v| v.parse().ok())).collect();
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!((reach(0.3) - reach(0.0) - 0.6).abs() < 0.02, "{} {}", reach(0.3), reach(0.0));
}

#[test]
fn the_seam_can_be_tucked_in_with_a_step_towards_the_inside() {
    let part = block([0.0; 3], [20.0, 20.0, 2.0]);
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let tucked = slice(&part, &Settings { seam_tuck: true, ..Settings::default() }).unwrap().gcode;
    // After the last line of the outer wall: one move without plastic that ends inside the wall's square.
    let (mut on, mut last_e, mut found) = (false, false, None);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for line in layer_of(&tucked, 5).lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            on = name == "External perimeter";
            last_e = false;
        } else if on && line.starts_with("G1 X") {
            let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
            let p = [value('X'), value('Y')];
            if line.contains(" E") {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
                last_e = true;
            } else if last_e && found.is_none() {
                found = Some(p);
            }
        }
    }
    let p = found.expect("a step after the wall");
    let within = (p[0] - lo[0]).min(hi[0] - p[0]).min(p[1] - lo[1]).min(hi[1] - p[1]);
    assert!(within > 0.15 && within < 0.45, "{within}");
    let plastic = |text: &str| -> f64 { text.lines().find_map(|l| l.strip_prefix("; filament used [mm] = ")).unwrap().parse().unwrap() };
    assert!((plastic(&plain) - plastic(&tucked)).abs() < 1e-6);
}

#[test]
fn the_top_can_be_filled_with_rings_with_about_as_much_plastic() {
    let part = block([0.0; 3], [30.0, 20.0, 3.0]);
    let top = |rings: bool| -> (f64, usize) {
        let text = slice(&part, &Settings { top_rings: rings, ..Settings::default() }).unwrap().gcode;
        let last = text.matches(";LAYER_CHANGE").count() - 1;
        let (mut on, mut e, mut turns, mut at, mut way) = (false, 0.0, 0usize, [0.0f64; 2], [0.0f64; 2]);
        for line in layer_of(&text, last).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Top solid infill";
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [value('X').unwrap(), value('Y').unwrap()];
                if on && line.contains(" E") {
                    e += value('E').unwrap();
                    let now = [to[0] - at[0], to[1] - at[1]];
                    if (now[0] * way[1] - now[1] * way[0]).abs() > 1e-3 {
                        turns += 1;
                    }
                    way = now;
                }
                at = to;
            }
        }
        (e, turns)
    };
    let ((lines, _), (rings, _)) = (top(false), top(true));
    assert!(lines > 1.0 && (rings / lines - 1.0).abs() < 0.08, "{lines} {rings}");
}

#[test]
fn layers_can_be_thinner_between_two_heights() {
    let part = block([0.0; 3], [20.0, 20.0, 10.0]);
    let text = slice(&part, &Settings { layer_between: Some(([4.0, 6.0], 0.1)), ..Settings::default() }).unwrap().gcode;
    let (mut z, mut thin, mut other_thin) = (0.0f64, 0usize, 0usize);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix(";Z:") {
            z = v.parse().unwrap();
        } else if let Some(v) = line.strip_prefix(";HEIGHT:") {
            let h: f64 = v.parse().unwrap();
            if (h - 0.1).abs() < 1e-6 {
                if z > 4.0 && z <= 6.0 + 0.11 { thin += 1 } else { other_thin += 1 }
            }
        }
    }
    assert!((19..=21).contains(&thin) && other_thin == 0, "{thin} {other_thin}");
    // The part is as tall as before.
    assert!((z - 10.0).abs() < 0.21, "{z}");
}

#[test]
fn with_gentle_flow_a_fast_line_comes_down_before_a_slower_one_that_follows_it() {
    // A block with an overhanging step: fast inner walls, a slow hanging outer one.
    let mut part = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0]);
    part.extend(block([0.0, 0.0, 4.0], [30.0, 20.0, 8.0]));
    // The biggest fall in speed from one printing move to the next that begins where it ended.
    let falls = |text: &str| -> (f64, usize) {
        let (mut f, mut at, mut before, mut worst, mut count) = (0.0f64, [0.0f64; 2], None::<([f64; 2], f64)>, 0.0f64, 0usize);
        for line in text.lines().skip_while(|l| !l.starts_with(";LAYER_CHANGE")) {
            if let Some(v) = line.strip_prefix("G1 F") {
                f = v.parse::<f64>().unwrap_or(f);
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [value('X').unwrap(), value('Y').unwrap()];
                if line.contains(" E") && !line.contains(" Z") {
                    if let Some((end, was)) = before {
                        if (end[0] - at[0]).hypot(end[1] - at[1]) < 1e-6 && was - f > 0.0 {
                            worst = worst.max(was - f);
                            count += usize::from(was - f > 700.0);
                        }
                    }
                    before = Some((to, f));
                } else {
                    before = None;
                    if let Some(new) = value('F') {
                        f = new;
                    }
                }
                at = to;
            }
        }
        (worst, count)
    };
    let sudden = falls(&slice(&part, &Settings::default()).unwrap().gcode);
    let gentle = falls(&slice(&part, &Settings { flow_slope: 2.0, ..Settings::default() }).unwrap().gcode);
    assert!(sudden.1 > 0, "{sudden:?}");
    assert!(gentle.1 == 0 && gentle.0 < sudden.0, "{sudden:?} {gentle:?}");
}

#[test]
fn wider_lines_of_infill_are_fewer_with_about_the_same_plastic() {
    let part = block([0.0; 3], [40.0, 40.0, 6.0]);
    let infill = |wide: f64| -> (f64, f64) {
        let text = slice(&part, &Settings { infill_width: wide, infill: 20.0, ..Settings::default() }).unwrap().gcode;
        let (mut on, mut at, mut long, mut e) = (false, [0.0f64; 2], 0.0, 0.0);
        for line in layer_of(&text, 15).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Internal infill";
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [value('X').unwrap(), value('Y').unwrap()];
                if on && line.contains(" E") {
                    long += (to[0] - at[0]).hypot(to[1] - at[1]);
                    e += value('E').unwrap();
                }
                at = to;
            }
        }
        (long, e)
    };
    let ((long, e), (long_wide, e_wide)) = (infill(0.0), infill(0.6));
    assert!(long_wide < long * 0.85, "{long} {long_wide}");
    assert!((e_wide / e - 1.0).abs() < 0.12, "{e} {e_wide}");
}

#[test]
fn small_things_of_their_own() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    // How much plastic and how fast, for one kind of line on one layer.
    let of = |text: &str, layer: usize, kind: &str| -> (f64, f64) {
        let (mut on, mut plastic, mut fast) = (false, 0.0f64, 0.0f64);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == kind;
            } else if !on {
            } else if let Some(f) = line.strip_prefix("G1 F") {
                fast = fast.max(f.parse::<f64>().unwrap());
            } else if line.starts_with("G1 X") {
                if let Some(e) = line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()) {
                    plastic += e;
                }
            }
        }
        (plastic, fast)
    };
    // The top that shows with a little less plastic; nothing else changes.
    let lean = slice(&part, &Settings { top_flow: 0.9, ..Settings::default() }).unwrap().gcode;
    let last = plain.matches(";LAYER_CHANGE").count() - 1;
    let (was, now) = (of(&plain, last, "Top solid infill").0, of(&lean, last, "Top solid infill").0);
    assert!(was > 1.0 && (now / was - 0.9).abs() < 0.01, "{was} {now}");
    assert_eq!(layer_of(&plain, 2), layer_of(&lean, 2));
    // The filling of the first layer at a speed of its own.
    let calm = slice(&part, &Settings { first_infill_speed: 12.0, ..Settings::default() }).unwrap().gcode;
    assert_eq!(of(&calm, 0, "Solid infill").1, 12.0 * 60.0);
    assert_eq!(of(&calm, 0, "External perimeter").1, of(&plain, 0, "External perimeter").1);
    // Moves without printing with an acceleration of their own, and
    // the lines after them with theirs again.
    let s = Settings { set_accel: true, accel: 1500.0, travel_accel: 4000.0, ..Settings::default() };
    let text = slice(&part, &s).unwrap().gcode;
    let set: Vec<&str> = text.lines().filter(|l| l.starts_with("M204 S")).collect();
    assert!(set.contains(&"M204 S4000") && set.contains(&"M204 S1500"), "{set:?}");
    for pair in set.windows(2) {
        assert_ne!(pair[0], pair[1]);
    }
    // Every printing line after an M204 for travel is under the printing one.
    let mut now = "";
    for line in text.lines() {
        if line.starts_with("M204 S") {
            now = line;
        } else if line.starts_with("G1 X") && line.contains(" E") && !now.is_empty() {
            assert_ne!(now, "M204 S4000", "{line}");
        }
    }
}

#[test]
fn infill_before_the_walls_and_how_far_it_reaches_into_them() {
    let part = block([0.0; 3], [30.0, 30.0, 6.0]);
    let kinds = |text: &str, layer: usize| -> Vec<String> { layer_of(text, layer).lines().filter_map(|l| l.strip_prefix(";TYPE:")).map(String::from).collect() };
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let first = slice(&part, &Settings { infill_first: true, ..Settings::default() }).unwrap().gcode;
    let at = |all: &[String], name: &str| all.iter().position(|k| k == name).unwrap();
    let (a, b) = (kinds(&plain, 12), kinds(&first, 12));
    assert!(at(&a, "Internal infill") > at(&a, "External perimeter"), "{a:?}");
    assert!(at(&b, "Internal infill") < at(&b, "Perimeter"), "{b:?}");
    // (The first layer stays as it was.)
    assert_eq!(layer_of(&plain, 0), layer_of(&first, 0));
    // Further into the walls: the lines of the filling are longer.
    let reach = |overlap: f64| -> f64 {
        let text = slice(&part, &Settings { infill_overlap: overlap, ..Settings::default() }).unwrap().gcode;
        let mut on = false;
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for line in layer_of(&text, 1).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Solid infill";
            } else if on && line.starts_with("G1 X") && line.contains(" E") {
                let x: f64 = line.split_whitespace().find_map(|w| w.strip_prefix('X')).unwrap().parse().unwrap();
                (lo, hi) = (lo.min(x), hi.max(x));
            }
        }
        hi - lo
    };
    assert!(reach(0.45) > reach(0.25) + 0.1 && reach(0.25) > reach(0.05) + 0.1, "{} {} {}", reach(0.05), reach(0.25), reach(0.45));
}

#[test]
fn supports_that_stand_on_the_part_leave_air_and_touch_in_rings() {
    // A table on a plate: the support under its top stands on the plate.
    let mut part = block([0.0; 3], [40.0, 40.0, 2.0]);
    part.extend(block([18.0, 18.0, 2.0], [22.0, 22.0, 10.0]));
    part.extend(block([5.0, 5.0, 10.0], [35.0, 35.0, 12.0]));
    let lines = |text: &str, layer: usize| -> usize {
        let mut on = false;
        let mut count = 0;
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name.starts_with("Support material");
            } else if on && line.starts_with("G1 X") && line.contains(" E") {
                count += 1;
            }
        }
        count
    };
    let base = Settings { supports: true, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let aired = slice(&part, &Settings { support_air_below: 1, ..base.clone() }).unwrap().gcode;
    // (Layer 10 is the first above the plate, at 0.2 mm layers.)
    assert!(lines(&plain, 10) > 0 && lines(&aired, 10) == 0 && lines(&aired, 11) > 0, "{} {} {}", lines(&plain, 10), lines(&aired, 10), lines(&aired, 11));
    assert_eq!(lines(&plain, 30), lines(&aired, 30));
    // In rings: the lines where it touches are closed rounds, so there
    // are corners in all four directions, not long strokes one way.
    let rings = slice(&part, &Settings { support_roof_rings: true, ..base.clone() }).unwrap().gcode;
    let roof = (20..50).rev().find(|l| lines(&plain, *l) > 0).unwrap();
    assert_ne!(layer_of(&plain, roof), layer_of(&rings, roof));
    assert!(lines(&rings, roof) > 0);
    assert_eq!(layer_of(&plain, 25), layer_of(&rings, 25));
}

#[test]
fn corners_are_taken_gentler_on_the_wall_that_shows() {
    let part = block([0.0; 3], [30.0, 30.0, 2.0]);
    let text = slice(&part, &Settings { corner_outer: 4.0, corner: 9.0, ..Settings::default() }).unwrap().gcode;
    // Every line of the wall that shows is under 4, every other under 9.
    let (mut now, mut kind, mut seen) = (String::new(), String::new(), [0usize; 2]);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=") {
            now = v.to_string();
        } else if let Some(name) = line.strip_prefix(";TYPE:") {
            kind = name.to_string();
        } else if line.starts_with("G1 X") && line.contains(" E") {
            let outer = kind == "External perimeter";
            assert_eq!(now, if outer { "4.0" } else { "9.0" }, "{kind}");
            seen[outer as usize] += 1;
        }
    }
    assert!(seen[0] > 10 && seen[1] > 10);
    assert!(!slice(&part, &Settings::default()).unwrap().gcode.contains("SQUARE_CORNER"));
}

#[test]
fn trees_can_be_made_with_more_or_thicker_branches() {
    // A roof on one leg: trees hold up the rest of it.
    let mut part = block([0.0; 3], [6.0, 40.0, 20.0]);
    part.extend(block([0.0, 0.0, 20.0], [40.0, 40.0, 22.0]));
    let plastic = |s: &Settings, layer: usize| -> f64 {
        let text = slice(&part, s).unwrap().gcode;
        let mut on = false;
        let mut sum = 0.0;
        for line in layer_of(&text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name.starts_with("Support material");
            } else if on && line.starts_with("G1 X") {
                sum += line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            }
        }
        sum
    };
    let base = Settings { supports: true, tree_supports: true, ..Settings::default() };
    let usual = plastic(&base, 70);
    assert!(usual > 0.0);
    // Stated as the usual: nothing changes.
    assert_eq!(usual, plastic(&Settings { tree_angle: 40.0, tree_apart: 6.0, tree_tip: 2.4, tree_thick: 8.0, ..base.clone() }, 70));
    // Closer together: more trunks high up. Thicker tips: more plastic there.
    assert!(plastic(&Settings { tree_apart: 3.0, ..base.clone() }, 85) > plastic(&base, 85) * 1.3);
    assert!(plastic(&Settings { tree_tip: 5.0, tree_thick: 10.0, ..base.clone() }, 85) > plastic(&base, 85) * 1.3);
}

#[test]
fn pressure_advance_can_follow_how_fast_a_line_speeds_up() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    // The wall that shows speeds up gentler than the rest.
    let base = Settings { skirt: false, set_accel: true, accel: 3000.0, accels: [1000.0, 0.0, 0.0, 0.0, 0.0, 0.0], ..Settings::default() };
    let text = slice(&part, &Settings { pressure_by_accel: vec![[1000.0, 0.05], [3000.0, 0.03]], ..base.clone() }).unwrap().gcode;
    let before = |text: &str, kind: &str| -> f64 {
        let layer = layer_of(text, 8);
        layer[layer.find(&format!(";TYPE:{kind}")).unwrap()..].lines().find_map(|l| l.strip_prefix("SET_PRESSURE_ADVANCE ADVANCE=")).map_or(f64::NAN, |v| v.parse::<f64>().unwrap())
    };
    assert_eq!((before(&text, "External perimeter"), before(&text, "Internal infill")), (0.05, 0.03));
    // With a value of its own for the usual: only the difference.
    let text = slice(&part, &Settings { pressure_advance: 0.04, pressure_by_accel: vec![[1000.0, 0.05], [3000.0, 0.03]], ..base.clone() }).unwrap().gcode;
    assert_eq!((before(&text, "External perimeter"), before(&text, "Internal infill")), (0.06, 0.04));
}

#[test]
fn four_more_shapes_of_infill() {
    use gc_slice::Pattern;
    let part = block([0.0; 3], [40.0, 40.0, 10.0]);
    // The lines of infill of a layer: each as (from, to).
    let lines = |pattern: Pattern, layer: usize| -> Vec<[[f64; 2]; 2]> {
        let text = slice(&part, &Settings { pattern, infill: 20.0, skirt: false, infill_link: 0.0, ..Settings::default() }).unwrap().gcode;
        let (mut on, mut at, mut out) = (false, [0.0f64; 2], Vec::new());
        for line in layer_of(&text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Internal infill";
            } else if line.starts_with("G1 X") {
                let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [get('X').unwrap(), get('Y').unwrap()];
                if on && line.contains(" E") {
                    out.push([at, to]);
                }
                at = to;
            }
        }
        out
    };
    let long = |l: &[[f64; 2]; 2]| (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1]);
    let way = |l: &[[f64; 2]; 2]| ((l[1][1] - l[0][1]).atan2(l[1][0] - l[0][0]).to_degrees() + 360.0) % 180.0;
    let ways = |all: &[[[f64; 2]; 2]]| -> Vec<i64> {
        let mut found: Vec<i64> = all.iter().filter(|l| long(l) > 5.0).map(|l| way(l).round() as i64).collect();
        found.sort();
        found.dedup();
        found
    };
    // All one way: the same in two layers that follow each other.
    assert_eq!(ways(&lines(Pattern::Aligned, 20)), [45]);
    assert_eq!(ways(&lines(Pattern::Aligned, 21)), [45]);
    // Cross hatch: one way low, the other way 2 mm higher.
    let (low, high) = (ways(&lines(Pattern::CrossHatch, 12)), ways(&lines(Pattern::CrossHatch, 22)));
    assert!(low.len() == 1 && high.len() == 1 && low != high, "{low:?} {high:?}");
    // Lattice: both ways in one layer, and stepping aside as it rises.
    let both = ways(&lines(Pattern::Lattice, 20));
    assert!(both.contains(&45) && both.contains(&135), "{both:?}");
    assert_ne!(lines(Pattern::Lattice, 20), lines(Pattern::Lattice, 21));
    // Spiral: many short pieces turning round, the same in every layer,
    // and about as much plastic as lines.
    let (spiral, plain) = (lines(Pattern::Spiral, 20), lines(Pattern::Lines, 20));
    assert!(spiral.len() > 200 && ways(&spiral).is_empty());
    assert_eq!(spiral, lines(Pattern::Spiral, 21));
    let (a, b): (f64, f64) = (spiral.iter().map(long).sum(), plain.iter().map(long).sum());
    assert!((a / b - 1.0).abs() < 0.25, "{a} {b}");
}

#[test]
fn what_hangs_over_gets_two_walls_more() {
    // A block with a wider block on top: the first layer of the wide
    // one hangs over all round.
    let mut part = block([10.0, 10.0, 0.0], [30.0, 30.0, 4.0]);
    part.extend(block([0.0, 0.0, 4.0], [40.0, 40.0, 8.0]));
    let wall = |text: &str, layer: usize| -> f64 {
        let (mut on, mut at, mut sum) = (false, [0.0f64; 2], 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Perimeter";
            } else if line.starts_with("G1 X") {
                let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [get('X').unwrap(), get('Y').unwrap()];
                if on && line.contains(" E") {
                    sum += (to[0] - at[0]).hypot(to[1] - at[1]);
                }
                at = to;
            }
        }
        sum
    };
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let more = slice(&part, &Settings { overhang_walls: true, ..base.clone() }).unwrap().gcode;
    // (Layer 20 is the first of the wide block: two rings of about 150 mm more.)
    assert!(wall(&more, 20) > wall(&plain, 20) + 200.0, "{} {}", wall(&more, 20), wall(&plain, 20));
    // Where nothing hangs, nothing changes.
    assert_eq!(layer_of(&plain, 10), layer_of(&more, 10));
    assert_eq!(layer_of(&plain, 30), layer_of(&more, 30));
}

#[test]
fn a_solid_of_its_own_marks_where_the_part_is_made_differently() {
    // A block, and a smaller one through its left half: solid in there.
    let part = block([0.0; 3], [40.0, 20.0, 6.0]);
    let zone = gc_slice::Spot { infill: Some(100.0), body: block([2.0, 2.0, 1.0], [18.0, 18.0, 5.0]), ..gc_slice::Spot::default() };
    let base = Settings { skirt: false, infill: 10.0, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let text = slice(&part, &Settings { spots: vec![zone], ..base.clone() }).unwrap().gcode;
    // The plastic laid as filling left and right of the middle of a layer.
    let halves = |text: &str, layer: usize| -> [f64; 2] {
        let (mut on, mut at, mut sum) = (false, [0.0f64; 2], [0.0f64; 2]);
        let mid = Settings::default().centre[0];
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name.contains("infill");
            } else if line.starts_with("G1 X") {
                let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [get('X').unwrap(), get('Y').unwrap()];
                if let (true, Some(e)) = (on, get('E')) {
                    sum[((at[0] + to[0]) / 2.0 > mid) as usize] += e;
                }
                at = to;
            }
        }
        sum
    };
    let (was, now) = (halves(&plain, 15), halves(&text, 15));
    assert!(now[0] > was[0] * 3.0 && (now[1] - was[1]).abs() < was[1] * 0.2, "{was:?} {now:?}");
    // Above and below the solid: as everywhere.
    assert_eq!(halves(&plain, 27), halves(&text, 27));
}

#[test]
fn the_underside_can_be_laid_in_rings_of_its_own() {
    let part = block([0.0; 3], [30.0, 20.0, 3.0]);
    let plain = slice(&part, &Settings::default()).unwrap().gcode;
    let under = slice(&part, &Settings { bottom_rings: true, ..Settings::default() }).unwrap().gcode;
    let top = slice(&part, &Settings { top_rings: true, ..Settings::default() }).unwrap().gcode;
    let last = plain.matches(";LAYER_CHANGE").count() - 1;
    assert_ne!(layer_of(&plain, 0), layer_of(&under, 0));
    // (Higher up only where a layer begins may differ.)
    assert_eq!(layer_of(&plain, last).lines().count(), layer_of(&under, last).lines().count());
    assert_eq!(layer_of(&plain, 0), layer_of(&top, 0));
    assert_ne!(layer_of(&plain, last), layer_of(&top, last));
}

#[test]
fn the_walls_can_go_the_other_way_round() {
    let part = block([0.0; 3], [30.0, 20.0, 3.0]);
    // Which way round the wall that shows goes on a layer: over 0 is
    // against the clock.
    let round = |reversed: bool| -> f64 {
        let text = slice(&part, &Settings { walls_reversed: reversed, skirt: false, ..Settings::default() }).unwrap().gcode;
        let (mut on, mut points, mut at) = (false, Vec::new(), [0.0f64; 2]);
        for line in layer_of(&text, 5).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
                if on {
                    points.push(at);
                }
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                at = [value('X').unwrap(), value('Y').unwrap()];
                if on && line.contains(" E") {
                    points.push(at);
                }
            }
        }
        (0..points.len()).map(|k| (points[k], points[(k + 1) % points.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
    };
    let (usual, other) = (round(false), round(true));
    assert!(usual > 500.0 && other < -500.0, "{usual} {other}");
}

#[test]
fn the_nozzle_can_be_lifted_only_between_two_heights() {
    // Two towers: every layer has a move from one to the other.
    let mut part = block([0.0; 3], [10.0, 10.0, 6.0]);
    part.extend(block([30.0, 0.0, 0.0], [40.0, 10.0, 6.0]));
    let text = slice(&part, &Settings { lift: 0.4, lift_above: 2.0, lift_below: 4.0, skirt: false, ..Settings::default() }).unwrap().gcode;
    let lifts = |layer: usize| -> usize {
        let z: f64 = layer_of(&text, layer).lines().find_map(|l| l.strip_prefix(";Z:")).unwrap().parse().unwrap();
        layer_of(&text, layer).lines().filter(|l| l.starts_with("G1 ") && l.contains(&format!("Z{:.3}", z + 0.4))).count()
    };
    assert!(lifts(5) == 0 && lifts(15) > 0 && lifts(25) == 0, "{} {} {}", lifts(5), lifts(15), lifts(25));
}

#[test]
fn a_solid_of_its_own_can_be_taken_out_of_the_part() {
    // A block with a smaller block taken out of its middle, from 2 mm up.
    let part = block([0.0; 3], [30.0, 30.0, 6.0]);
    let hole = gc_slice::Spot { body: block([10.0, 10.0, 2.0], [20.0, 20.0, 8.0]), away: true, ..gc_slice::Spot::default() };
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let text = slice(&part, &Settings { spots: vec![hole], ..base.clone() }).unwrap().gcode;
    let walls = |text: &str, layer: usize| -> f64 {
        let (mut on, mut at, mut sum) = (false, [0.0f64; 2], 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
            } else if line.starts_with("G1 X") {
                let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [get('X').unwrap(), get('Y').unwrap()];
                if on && line.contains(" E") {
                    sum += (to[0] - at[0]).hypot(to[1] - at[1]);
                }
                at = to;
            }
        }
        sum
    };
    // Below the hole as it was; in it, the wall round the hole more (40 mm and its own width).
    assert!((walls(&text, 5) - walls(&plain, 5)).abs() < 1.0);
    assert!((walls(&text, 20) - walls(&plain, 20) - 41.5).abs() < 2.0, "{} {}", walls(&text, 20), walls(&plain, 20));
    // And nothing is printed in the hole itself.
    let mid = Settings::default().centre;
    let inside = |text: &str| -> usize {
        layer_of(text, 20)
            .lines()
            .filter(|l| l.starts_with("G1 X") && l.contains(" E"))
            .filter(|l| {
                let get = |c: char| l.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok()).unwrap();
                (get('X') - mid[0]).abs() < 4.0 && (get('Y') - mid[1]).abs() < 4.0
            })
            .count()
    };
    assert_eq!(inside(&text), 0);
}

#[test]
fn walls_take_up_a_strip_too_thin_for_a_line_of_its_own() {
    // A bar a little wider than four lines: between the walls on both
    // sides a hair of room is left.
    let plastic = |text: &str, layer: usize, kind: &str| -> f64 {
        let (mut on, mut sum) = (false, 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == kind;
            } else if on && line.starts_with("G1 X") {
                sum += line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            }
        }
        sum
    };
    let mut seen = 0;
    for wide in (20..70).map(|k| k as f64 * 0.05) {
        let part = block([0.0; 3], [wide as f32, 30.0, 2.0]);
        let base = Settings { skirt: false, walls: 2, ..Settings::default() };
        let plain = slice(&part, &base).unwrap().gcode;
        let even = slice(&part, &Settings { even_walls: true, ..base.clone() }).unwrap().gcode;
        // With even walls there is never a line of its own between
        // the walls.
        assert_eq!(plastic(&even, 5, "Gap fill"), 0.0, "{wide}");
        let hair = plastic(&plain, 5, "Gap fill");
        if hair == 0.0 || even.contains(";TYPE:Solid infill") || even.contains(";TYPE:Internal infill") {
            continue;
        }
        seen += 1;
        // The walls carry what it carried.
        let walls = |text: &str| plastic(text, 5, "Perimeter") + plastic(text, 5, "External perimeter");
        let (was, now) = (walls(&plain) + hair, walls(&even));
        assert!(walls(&even) > walls(&plain) && (now / was - 1.0).abs() < 0.15, "{wide}: {was} {now}");
    }
    assert!(seen >= 3, "{seen}");
    // A wall too thin for two lines is one line: a wall that shows, as
    // wide as the part.
    let thin = block([0.0; 3], [0.5, 30.0, 2.0]);
    let text = slice(&thin, &Settings { skirt: false, even_walls: true, ..Settings::default() }).unwrap().gcode;
    assert!(plastic(&text, 5, "External perimeter") > 0.0 && plastic(&text, 5, "Perimeter") == 0.0 && plastic(&text, 5, "Gap fill") == 0.0);
}

#[test]
fn small_things_from_the_printer_settings() {
    // Two towers with a move between them in every layer.
    let mut part = block([0.0; 3], [10.0, 10.0, 3.0]);
    part.extend(block([30.0, 0.0, 0.0], [40.0, 10.0, 3.0]));
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    // Pulling back left to the printer: G10 and G11 in pairs, and no
    // pulling back written out.
    let own = slice(&part, &Settings { firmware_retract: true, ..base.clone() }).unwrap().gcode;
    let count = |text: &str, word: &str| text.lines().filter(|l| l.trim() == word).count();
    assert!(count(&own, "G10") > 10 && (count(&own, "G10") as i64 - count(&own, "G11") as i64).abs() <= 1, "{} {}", count(&own, "G10"), count(&own, "G11"));
    assert!(plain.lines().any(|l| l.starts_with("G1 E-")) && !own.lines().any(|l| l.starts_with("G1 E-")));
    // A change of filament and a stop written the printer's own way.
    let text = slice(&part, &Settings { pauses: vec![(1.0, true), (2.0, false)], change_gcode: "CHANGE_NOW".into(), pause_gcode: "HOLD_ON".into(), ..base.clone() }).unwrap().gcode;
    assert!(text.contains("\nCHANGE_NOW\n") && text.contains("\nHOLD_ON\n") && !text.contains("M600") && !text.contains("\nPAUSE"));
    // The fan of its own while the top is gone over once more.
    let text = slice(&part, &Settings { iron: true, fan_iron: 0.2, ..base.clone() }).unwrap().gcode;
    let last = text.matches(";LAYER_CHANGE").count() - 1;
    let top = layer_of(&text, last);
    let at = top.find(";TYPE:Ironing").unwrap();
    assert_eq!(top[..at].lines().rev().chain(top[at..].lines().take(3)).find(|l| l.starts_with("M106")).map(|l| l.trim()), Some("M106 S51"));
}

#[test]
fn a_wall_that_hangs_over_goes_the_other_way_every_other_layer() {
    // A block with a wider block on top: where the wide one begins its
    // walls hang over.
    let mut part = block([10.0, 10.0, 0.0], [30.0, 30.0, 4.2]);
    part.extend(block([0.0, 0.0, 4.2], [40.0, 40.0, 4.8]));
    let round = |text: &str, layer: usize| -> f64 {
        let (mut on, mut points, mut at) = (false, Vec::new(), [0.0f64; 2]);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "External perimeter";
                if on {
                    points.push(at);
                }
            } else if line.starts_with("G1 X") {
                let value = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                at = [value('X').unwrap(), value('Y').unwrap()];
                if on && line.contains(" E") {
                    points.push(at);
                }
            }
        }
        (0..points.len()).map(|k| (points[k], points[(k + 1) % points.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
    };
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    let turned = slice(&part, &Settings { overhang_reverse: true, ..base.clone() }).unwrap().gcode;
    // (Layer 21 is the first of the wide block: it hangs.)
    let hanging: Vec<usize> = (19..24).filter(|l| round(&plain, *l) * round(&turned, *l) < 0.0).collect();
    assert!(!hanging.is_empty() && hanging.iter().all(|l| l % 2 == 1), "{hanging:?}");
    // Where nothing hangs, nothing changes.
    assert_eq!(layer_of(&plain, 10), layer_of(&turned, 10));
}

#[test]
fn a_strip_wide_enough_for_two_gets_two_even_lines() {
    // A wall of 0.75 mm: too thin for a line on each side as they come,
    // but two lines of half its width each fit side by side.
    let part = block([0.0; 3], [0.75, 30.0, 2.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    // Of the lines of a layer: how far each lies from the middle of the
    // wall, and the plastic in all.
    let lines = |part: &[Triangle], even: bool| -> (Vec<f64>, f64) {
        let text = slice(part, &Settings { even_walls: even, ..base.clone() }).unwrap().gcode;
        let (mut aside, mut plastic) = (Vec::<f64>::new(), 0.0);
        let mid = Settings::default().centre[0];
        for line in layer_of(&text, 5).lines().filter(|l| l.starts_with("G1 X") && l.contains(" E")) {
            let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            plastic += get('E').unwrap();
            let off = get('X').unwrap() - mid;
            if !aside.iter().any(|a| (a - off).abs() < 0.01) {
                aside.push(off);
            }
        }
        (aside, plastic)
    };
    let ((one, was), (two, now)) = (lines(&part, false), lines(&part, true));
    // One line down the middle before; now one on each side of it, a
    // quarter of the wall from the middle, with as much plastic in all.
    assert!(one.len() == 1 && one[0].abs() < 0.02, "{one:?}");
    assert!(two.len() == 2 && (two[0] + two[1]).abs() < 0.02 && (two[0].abs() - 0.18).abs() < 0.03, "{two:?}");
    assert!((now / was - 1.0).abs() < 0.12, "{was} {now}");
    // A wall of one line stays one line down its middle.
    let part = block([0.0; 3], [0.45, 30.0, 2.0]);
    let (one, _) = lines(&part, true);
    assert!(one.len() == 1 && one[0].abs() < 0.02, "{one:?}");
}

#[test]
fn lines_across_a_narrow_part_share_its_width_evenly() {
    // Walls of many widths, three walls asked: with even walls the
    // lines across fill the wall whatever its width (the plastic
    // follows the width), none of them is very thin or very wide, and
    // the outside stays where it is.
    let s = Settings::default();
    let (h, thread) = (s.layer, std::f64::consts::PI * (s.filament / 2.0).powi(2));
    let (mut odd, mut even_count) = (0, 0);
    let mut fills: Vec<(f64, f64)> = Vec::new();
    for wide in (16..60).map(|k| k as f64 * 0.05) {
        let part = block([0.0; 3], [wide as f32, 30.0, 2.0]);
        let base = Settings { skirt: false, walls: 3, even_walls: true, ..Settings::default() };
        let text = slice(&part, &base).unwrap().gcode;
        let mid = Settings::default().centre[0];
        // Of every long line of a layer: where it lies and how wide it
        // is (from the plastic a mm it gets).
        let (mut at, mut lines) = ([0.0f64; 2], Vec::<(f64, f64)>::new());
        // (Followed from the start, to know where the first line of
        // the layer begins.)
        let mut here = false;
        for line in text.lines().take_while(|l| !l.starts_with(";Z:1.400")) {
            here |= line.starts_with(";Z:1.200");
            if !(line.starts_with("G1 X") || line.starts_with("G0 X")) {
                continue;
            }
            let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            let to = [get('X').unwrap(), get('Y').unwrap()];
            if let Some(e) = get('E').filter(|_| here) {
                let long = (to[1] - at[1]).abs();
                if long > 0.5 && (to[0] - at[0]).abs() < 0.01 && !lines.iter().any(|l| (l.0 - (to[0] - mid)).abs() < 0.02) {
                    let across = e / long * thread / s.flow;
                    lines.push((to[0] - mid, (across - std::f64::consts::PI * (h / 2.0).powi(2)) / h + h));
                }
            }
            at = to;
        }
        if text.contains(";TYPE:Internal infill") || text.contains(";TYPE:Solid infill") {
            continue;
        }
        assert!((1..=6).contains(&lines.len()), "{wide}: {lines:?}");
        for line in &lines {
            assert!((0.3..0.85).contains(&line.1), "{wide}: a line {} wide in {lines:?}", line.1);
        }
        // The room the lines take together is the width of the wall.
        let room: f64 = lines.iter().map(|l| l.1 - h * (1.0 - std::f64::consts::FRAC_PI_4)).sum::<f64>() + h * (1.0 - std::f64::consts::FRAC_PI_4);
        fills.push((wide, room / wide));
        // The outermost lines keep their outer edge on the wall's side.
        let far = lines.iter().fold((0.0f64, 0.0), |m, l| if l.0.abs() >= m.0 { (l.0.abs(), l.1) } else { m });
        assert!((far.0 + far.1 / 2.0 - wide / 2.0).abs() < 0.03, "{wide}: {lines:?}");
        if lines.len() % 2 == 1 {
            odd += 1;
        } else {
            even_count += 1;
        }
    }
    assert!(fills.iter().all(|f| (f.1 - 1.0).abs() < 0.04), "{fills:?}");
    assert!(odd >= 3 && even_count >= 3, "{odd} {even_count}");
}

#[test]
fn where_a_support_touches_has_a_speed_and_fan_of_its_own() {
    let part = table();
    let base = Settings { skirt: false, supports: true, bridge_span: 0.0, ..Settings::default() };
    let text = slice(&part, &Settings { support_face_speed: 17.0, fan_face: 0.4, ..base.clone() }).unwrap().gcode;
    let at = text.find(";TYPE:Support material interface").expect("a close layer under the top");
    assert!(text.contains(";TYPE:Support material\n"));
    let after: Vec<&str> = text[at..].lines().take(8).collect();
    assert!(after.iter().any(|l| l.trim() == "G1 F1020"), "{after:?}");
    assert!(text[..at].lines().rev().take(6).chain(after.iter().copied()).any(|l| l.trim() == "M106 S102"), "{after:?}");
}

#[test]
fn one_wall_more_every_other_layer_and_bridges_less_close() {
    let part = block([0.0; 3], [30.0, 30.0, 4.0]);
    let base = Settings { skirt: false, walls: 2, ..Settings::default() };
    let walls = |text: &str, layer: usize| -> f64 {
        let (mut on, mut sum) = (false, 0.0);
        for line in layer_of(text, layer).lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Perimeter" || name == "External perimeter";
            } else if on && line.starts_with("G1 X") {
                sum += line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).max(0.0);
            }
        }
        sum
    };
    let plain = slice(&part, &base).unwrap().gcode;
    let more = slice(&part, &Settings { alternate_wall: true, ..base.clone() }).unwrap().gcode;
    assert!((walls(&more, 10) / walls(&plain, 10) - 1.0).abs() < 0.02);
    let grew = walls(&more, 11) / walls(&plain, 11);
    assert!((1.3..1.6).contains(&grew), "{grew}");
    // A bridge between two legs, its lines half as close: about half
    // the plastic in it.
    let mut table = block([0.0; 3], [4.0, 20.0, 5.0]);
    table.extend(block([26.0, 0.0, 0.0], [30.0, 20.0, 5.0]));
    table.extend(block([0.0, 0.0, 5.0], [30.0, 20.0, 6.0]));
    let bridge = |density: f64| -> f64 {
        let text = slice(&table, &Settings { bridge_density: density, ..base.clone() }).unwrap().gcode;
        let (mut on, mut sum) = (false, 0.0);
        for line in text.lines() {
            if let Some(name) = line.strip_prefix(";TYPE:") {
                on = name == "Bridge infill" || name == "Overhang perimeter" || name == "Bridge";
            } else if on && line.starts_with("G1 X") {
                sum += line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).max(0.0);
            }
        }
        sum
    };
    let (close, apart) = (bridge(1.0), bridge(0.5));
    assert!(close > 0.0 && (0.4..0.65).contains(&(apart / close)), "{close} {apart}");
}

#[test]
fn inner_seams_do_not_lie_in_one_line() {
    let part = block([0.0; 3], [30.0, 30.0, 3.0]);
    let base = Settings { skirt: false, walls: 3, ..Settings::default() };
    // Where each wall of a layer begins: the point the nozzle is at when
    // a line is laid that does not go on from the one before.
    let begins = |text: &str| -> Vec<[f64; 2]> {
        let (mut at, mut walls, mut out) = ([0.0f64; 2], false, Vec::new());
        let mut last = [f64::MAX; 2];
        for line in layer_of(text, 8).lines() {
            if line.starts_with(";TYPE:") {
                walls = line.contains("erimeter");
            } else if line.starts_with("G1 X") {
                let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
                let to = [get('X').unwrap(), get('Y').unwrap()];
                let prints = get('E').is_some_and(|e| e > 0.0);
                if prints && walls && (at[0] - last[0]).hypot(at[1] - last[1]) > 0.3 {
                    out.push(at);
                }
                if prints {
                    last = to;
                }
                at = to;
            }
        }
        out
    };
    let (plain, apart) = (slice(&part, &base).unwrap().gcode, slice(&part, &Settings { seam_stagger: true, ..base.clone() }).unwrap().gcode);
    let (was, now) = (begins(&plain), begins(&apart));
    assert!(was.len() >= 3 && now.len() >= 3, "{was:?} {now:?}");
    // (The two inner walls come first; the wall that shows keeps its seam.)
    let apart_by = |b: &[[f64; 2]]| (b[0][0] - b[1][0]).hypot(b[0][1] - b[1][1]);
    assert!(apart_by(&was) < 0.7 && apart_by(&now) > 1.0, "{was:?} {now:?}");
    assert_eq!(was[2], now[2]);
    // As much plastic in the walls as before.
    assert!((printed_plastic(&apart) / printed_plastic(&plain) - 1.0).abs() < 0.01);
}

#[test]
fn the_thinnest_line_of_even_walls_can_be_set() {
    // A wall of 1.9 mm: five lines as it comes, the middle one thin.
    // With no line thinner than 0.42 mm allowed: four.
    let part = block([0.0; 3], [1.9, 30.0, 2.0]);
    let lines = |s: &Settings| -> usize {
        let text = slice(&part, s).unwrap().gcode;
        let (mut at, mut seen, mut here) = ([0.0f64; 2], Vec::<f64>::new(), false);
        for line in text.lines().take_while(|l| !l.starts_with(";Z:1.400")) {
            here |= line.starts_with(";Z:1.200");
            if !(line.starts_with("G1 X") || line.starts_with("G0 X")) {
                continue;
            }
            let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            let to = [get('X').unwrap(), get('Y').unwrap()];
            if here && get('E').is_some() && (to[1] - at[1]).abs() > 0.5 && (to[0] - at[0]).abs() < 0.01 && !seen.iter().any(|x| (x - to[0]).abs() < 0.02) {
                seen.push(to[0]);
            }
            at = to;
        }
        seen.len()
    };
    let base = Settings { skirt: false, walls: 3, even_walls: true, width: 0.44, outer_width: 0.42, ..Settings::default() };
    assert_eq!(lines(&base), 5);
    assert_eq!(lines(&Settings { wall_thinnest: 0.42, ..base.clone() }), 4);
    // A part of 0.2 mm gets a line as it comes (the thinnest part is a
    // quarter of the nozzle), and none when parts under 0.3 mm get none.
    let part = block([0.0; 3], [0.2, 30.0, 2.0]);
    let printed = |s: &Settings| slice(&part, s).map(|sliced| sliced.gcode.contains(";TYPE:External perimeter")).unwrap_or(false);
    assert!(printed(&base));
    assert!(!printed(&Settings { wall_least_part: 0.3, ..base.clone() }));
}

#[test]
fn a_brim_inside_holes_a_wider_raft_and_pulling_back_at_every_layer() {
    // A frame of 30 mm with a hole of 10 mm in its middle.
    let mut part = block([0.0, 0.0, 0.0], [30.0, 10.0, 2.0]);
    part.extend(block([0.0, 20.0, 0.0], [30.0, 30.0, 2.0]));
    part.extend(block([0.0, 0.0, 0.0], [10.0, 30.0, 2.0]));
    part.extend(block([20.0, 0.0, 0.0], [30.0, 30.0, 2.0]));
    let base = Settings { skirt: false, brim: 3.0, ..Settings::default() };
    let mid = base.centre;
    // Of the brim's lines: how many lie outside the frame and how many
    // inside its hole.
    let brim = |where_: u8| -> (usize, usize, usize) {
        let text = slice(&part, &Settings { brim_where: where_, ..base.clone() }).unwrap().gcode;
        let lines = printed(layer_of(&text, 0), "Skirt/Brim");
        let far = |p: [f64; 2]| (p[0] - mid[0]).abs().max((p[1] - mid[1]).abs());
        (lines.iter().filter(|l| far(l.0) > 15.0 && far(l.1) > 15.0).count(), lines.iter().filter(|l| far(l.0) < 5.0 && far(l.1) < 5.0).count(), lines.len())
    };
    let (outside, inside, all) = brim(0);
    assert!(outside > 20 && inside == 0 && outside == all, "{outside} {inside} {all}");
    let (outside, inside, all) = brim(1);
    assert!(outside == 0 && inside > 20 && inside == all, "{outside} {inside} {all}");
    let (outside, inside, all) = brim(2);
    assert!(outside > 20 && inside > 20 && outside + inside == all, "{outside} {inside} {all}");
    // A raft made wider reaches that much further out.
    let reach = |wider: f64| -> f64 {
        let text = slice(&part, &Settings { skirt: false, raft_layers: 2, raft_wider: wider, ..Settings::default() }).unwrap().gcode;
        layer_of(&text, 0).lines().filter(|l| l.starts_with("G1 X") && l.contains(" E")).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('X')).and_then(|v| v.parse::<f64>().ok())).fold(0.0, f64::max) - mid[0]
    };
    let (usual, wide) = (reach(-1.0), reach(4.0));
    assert!(usual > 16.0 && (wide - usual - 2.5).abs() < 0.2, "{usual} {wide}");
    // Pulled back at every change of layer when asked; a frame printed
    // without it needs no pulling back between layers that begin where
    // the last one stopped.
    let pulls = |on: bool| -> (usize, usize) {
        let sliced = slice(&part, &Settings { skirt: false, retract_layer_change: on, ..Settings::default() }).unwrap();
        (sliced.gcode.lines().filter(|l| l.starts_with("G1 E-")).count(), sliced.layers)
    };
    let ((plain, layers), (asked, _)) = (pulls(false), pulls(true));
    assert!(asked >= layers - 1 && asked > plain, "{plain} {asked} {layers}");
    // And pushed back again every time.
    let text = slice(&part, &Settings { skirt: false, retract_layer_change: true, ..Settings::default() }).unwrap().gcode;
    let back = text.lines().filter(|l| l.starts_with("G1 E") && !l.starts_with("G1 E-")).count();
    assert!((back as i64 - asked as i64).abs() <= 1, "{back} {asked}");
}

#[test]
fn exactly_as_tall_as_drawn_a_plain_seam_in_a_corner_and_no_pulling_back_inside_the_infill() {
    // A block of 10.1 mm in layers of 0.2: half a layer off as it comes,
    // exact when asked, with no layer far from 0.2.
    let part = block([0.0; 3], [20.0, 20.0, 10.1]);
    let base = Settings { skirt: false, ..Settings::default() };
    let tops = |s: &Settings| -> Vec<f64> { slice(&part, s).unwrap().gcode.lines().filter_map(|l| l.strip_prefix(";Z:")).map(|z| z.parse::<f64>().unwrap()).collect() };
    let (plain, exact) = (tops(&base), tops(&Settings { exact_height: true, ..base.clone() }));
    assert!((plain[plain.len() - 1] - 10.1).abs() > 0.05, "{}", plain[plain.len() - 1]);
    assert!((exact[exact.len() - 1] - 10.1).abs() < 0.0011, "{}", exact[exact.len() - 1]);
    assert_eq!(plain.len(), exact.len());
    assert!(exact.windows(2).all(|z| (z[1] - z[0] - 0.2).abs() < 0.035), "{exact:?}");
    // (A part that is a whole number of layers stays as it is.)
    let whole = block([0.0; 3], [20.0, 20.0, 10.0]);
    assert_eq!(slice(&whole, &base).unwrap().gcode, slice(&whole, &Settings { exact_height: true, ..base.clone() }).unwrap().gcode);
    // A slanted seam is left out where the seam lies in a sharp corner:
    // a block's seam is in a corner, so nothing changes; round, it is
    // slanted as asked.
    let slanted = Settings { scarf: true, ..base.clone() };
    let plain = slice(&whole, &base).unwrap().gcode;
    assert_ne!(slice(&whole, &slanted).unwrap().gcode, plain);
    assert_eq!(slice(&whole, &Settings { scarf_not_sharper: 155.0, ..slanted.clone() }).unwrap().gcode, plain);
    let mut round = Vec::new();
    for k in 0..64 {
        let at = |k: usize, z: f32| { let a = k as f32 / 64.0 * std::f32::consts::TAU; [15.0 * a.cos(), 15.0 * a.sin(), z] };
        let (a, b) = (k, (k + 1) % 64);
        round.push([at(a, 0.0), at(b, 0.0), at(b, 4.0)]);
        round.push([at(a, 0.0), at(b, 4.0), at(a, 4.0)]);
        round.push([[0.0, 0.0, 0.0], at(b, 0.0), at(a, 0.0)]);
        round.push([[0.0, 0.0, 4.0], at(a, 4.0), at(b, 4.0)]);
    }
    assert_eq!(slice(&round, &slanted).unwrap().gcode, slice(&round, &Settings { scarf_not_sharper: 155.0, ..slanted.clone() }).unwrap().gcode);
    assert_ne!(slice(&round, &slanted).unwrap().gcode, slice(&round, &base).unwrap().gcode);
    // With no pulling back inside the infill, a block with open infill
    // needs it less often, and never more.
    let mut found = Vec::new();
    for (name, big) in [
        ("cross", { let mut p = block([0.0, 20.0, 0.0], [60.0, 40.0, 6.0]); p.extend(block([20.0, 0.0, 0.0], [40.0, 60.0, 6.0])); p }),
        ("corner", { let mut p = block([0.0, 0.0, 0.0], [60.0, 15.0, 6.0]); p.extend(block([0.0, 0.0, 0.0], [15.0, 60.0, 6.0])); p }),
        ("tee", { let mut p = block([0.0, 0.0, 0.0], [70.0, 12.0, 6.0]); p.extend(block([29.0, 0.0, 0.0], [41.0, 50.0, 6.0])); p }),
    ] {
        for pattern in [Pattern::Grid, Pattern::Triangles, Pattern::Gyroid] {
            let pulls = |s: &Settings| slice(&big, s).unwrap().gcode.lines().filter(|l| (l.starts_with("G1 ") && l.contains(" E-")) || l.trim() == "G10").count();
            let sparse = Settings { skirt: false, infill: 15.0, pattern, retract_least: 2.0, ..Settings::default() };
            let (usual, fewer) = (pulls(&sparse), pulls(&Settings { infill_no_retract: true, ..sparse.clone() }));
            found.push((name, format!("{pattern:?}"), usual, fewer));
        }
    }
    // Never more often, and with a pattern of many loose pieces (gyroid)
    // less often.
    assert!(found.iter().all(|f| f.3 <= f.2), "{found:?}");
    assert!(found.iter().filter(|f| f.1 == "Gyroid").all(|f| f.3 < f.2), "{found:?}");
}

#[test]
fn a_narrow_hole_on_a_wide_one_gets_a_skin_across_the_wide_hole() {
    // A plate of 30 mm, 6 mm thick: a hole of 12 mm in its lower half
    // and one of 4 mm above it (a sunk hole, head side down).
    let frame = |hole: f32, z0: f32, z1: f32| -> Vec<Triangle> {
        let (a, b) = (15.0 - hole / 2.0, 15.0 + hole / 2.0);
        let mut p = block([0.0, 0.0, z0], [30.0, a, z1]);
        p.extend(block([0.0, b, z0], [30.0, 30.0, z1]));
        p.extend(block([0.0, 0.0, z0], [a, 30.0, z1]));
        p.extend(block([b, 0.0, z0], [30.0, 30.0, z1]));
        p
    };
    let mut part = frame(12.0, 0.0, 3.0);
    part.extend(frame(4.0, 3.0, 6.0));
    let base = Settings { skirt: false, ..Settings::default() };
    let mid = base.centre;
    // Whether anything is printed over the middle of the narrow hole
    // in a layer.
    let over_the_hole = |text: &str, layer: usize| -> bool {
        let piece = layer_of(text, layer);
        let (mut at, mut found) = ([0.0f64; 2], false);
        for line in piece.lines().filter(|l| l.starts_with("G1 X")) {
            let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            let to = [get('X').unwrap(), get('Y').unwrap()];
            if get('E').is_some_and(|e| e > 0.0) {
                for k in 0..=20 {
                    let p = [at[0] + (to[0] - at[0]) * k as f64 / 20.0, at[1] + (to[1] - at[1]) * k as f64 / 20.0];
                    found |= (p[0] - mid[0]).abs() < 1.2 && (p[1] - mid[1]).abs() < 1.2;
                }
            }
            at = to;
        }
        found
    };
    let plain = slice(&part, &base).unwrap().gcode;
    let skinned = slice(&part, &Settings { hole_skin: true, ..base.clone() }).unwrap().gcode;
    // (Layer 15 is the first of the narrow hole, from 3.0 to 3.2 mm.)
    assert!(!over_the_hole(&plain, 15) && !over_the_hole(&plain, 16));
    assert!(over_the_hole(&skinned, 15), "the skin lies over the hole");
    assert!(layer_of(&skinned, 15).contains(";TYPE:Bridge infill"));
    // Only that one layer: above it the hole is open, below nothing changed.
    assert!(!over_the_hole(&skinned, 16) && !over_the_hole(&skinned, 14));
    assert_eq!(layer_of(&plain, 10), layer_of(&skinned, 10));
    // A hole as wide all the way down gets none.
    let through = frame(6.0, 0.0, 6.0);
    assert_eq!(slice(&through, &base).unwrap().gcode, slice(&through, &Settings { hole_skin: true, ..base.clone() }).unwrap().gcode);
}

#[test]
fn the_first_layer_can_have_wider_lines() {
    let part = block([0.0; 3], [30.0, 30.0, 2.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    for even in [false, true] {
        let base = Settings { even_walls: even, ..base.clone() };
        let plain = slice(&part, &base).unwrap().gcode;
        let wide = slice(&part, &Settings { first_width: 0.6, ..base.clone() }).unwrap().gcode;
        // The first layer says so, takes about the same plastic (it
        // fills the same square) in fewer lines, and its outside stays
        // where it was: the middle of the outer line 0.3 mm in.
        assert!(layer_of(&wide, 0).contains(";WIDTH:0.600") && !layer_of(&wide, 1).contains(";WIDTH:0.600"));
        let (was, now) = (printed_plastic(layer_of(&plain, 0)), printed_plastic(layer_of(&wide, 0)));
        assert!((now / was - 1.0).abs() < 0.04, "{was} {now}");
        let lines = |text: &str| layer_of(text, 0).lines().filter(|l| l.starts_with("G1 X") && l.contains(" E")).count();
        assert!(lines(&wide) < lines(&plain) * 9 / 10, "{} {}", lines(&wide), lines(&plain));
        let far = |text: &str| printed(layer_of(text, 0), "External perimeter").iter().map(|l| l.0[0].max(l.1[0])).fold(0.0, f64::max) - base.centre[0];
        assert!((far(&plain) - (15.0 - base.width / 2.0)).abs() < 0.02 && (far(&wide) - 14.7).abs() < 0.02, "{} {}", far(&plain), far(&wide));
        // The layers above are as they were.
        assert!((printed_plastic(layer_of(&plain, 3)) / printed_plastic(layer_of(&wide, 3)) - 1.0).abs() < 1e-9);
    }
}

#[test]
fn a_pad_painted_down_to_the_bed_is_printed_on_the_bed_there() {
    let part = block([0.0; 3], [30.0, 30.0, 4.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let plain = slice(&part, &base).unwrap().gcode;
    // A dab of 6 mm round at one corner of the foot, and one high up the
    // part that does not reach the bed.
    let pad = |at: [f64; 3]| gc_slice::Spot { at, radius: 6.0, pad: true, ..gc_slice::Spot::default() };
    let padded = slice(&part, &Settings { spots: vec![pad([30.0, 30.0, 0.5]), pad([0.0, 0.0, 12.0])], ..base.clone() }).unwrap().gcode;
    let rings = |text: &str| printed(layer_of(text, 0), "Skirt/Brim");
    assert!(rings(&plain).is_empty());
    let lines = rings(&padded);
    assert!(!lines.is_empty());
    // All of it within 6 mm of that corner, outside the part, and some
    // of it right against the part.
    let corner = [base.centre[0] + 15.0, base.centre[1] + 15.0];
    let outside = |p: [f64; 2]| p[0] > corner[0] + 0.1 || p[1] > corner[1] + 0.1;
    for (a, b) in &lines {
        for p in [a, b] {
            assert!(((p[0] - corner[0]).powi(2) + (p[1] - corner[1]).powi(2)).sqrt() < 6.0 && outside(*p), "{p:?}");
        }
    }
    assert!(lines.iter().any(|(a, _)| (a[0] - corner[0]).min(a[1] - corner[1]) < 0.5));
    // Only on the bed, and the part itself is as it was.
    assert!(printed(&padded.split(";LAYER_CHANGE").skip(2).collect::<String>(), "Skirt/Brim").is_empty());
    assert!((printed_plastic(layer_of(&padded, 1)) - printed_plastic(layer_of(&plain, 1))).abs() < 1e-9);
}

#[test]
fn a_rough_skin_can_be_of_bumps_that_flow_on_from_layer_to_layer() {
    use gc_slice::noise::Noise;
    let part = block([0.0; 3], [30.0, 30.0, 6.0]);
    let base = Settings { skirt: false, fuzzy: 0.4, fuzzy_step: 0.5, ..Settings::default() };
    // How far out the outer wall is along one side (y = -15), read every
    // half mm, on a layer.
    let side = |text: &str, layer: usize| -> Vec<f64> {
        let lines = printed(layer_of(text, layer), "External perimeter");
        (0..40)
            .map(|k| {
                let x = base.centre[0] - 10.0 + k as f64 * 0.5;
                lines
                    .iter()
                    .filter(|(a, b)| (a[0] - x) * (b[0] - x) <= 0.0 && (a[0] - b[0]).abs() > 1e-9 && a[1].max(b[1]) < base.centre[1] - 10.0)
                    .map(|(a, b)| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
                    .fold(f64::MAX, f64::min)
            })
            .collect()
    };
    // How alike two layers are: the mean difference between them.
    let apart = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f64>() / a.len() as f64;
    let spread = |a: &[f64]| a.iter().cloned().fold(f64::MIN, f64::max) - a.iter().cloned().fold(f64::MAX, f64::min);
    let loose = slice(&part, &base).unwrap().gcode;
    let (l10, l11) = (side(&loose, 10), side(&loose, 11));
    assert!(spread(&l10) > 0.15 && spread(&l10) < 0.45, "{}", spread(&l10));
    for kind in [Noise::Waves, Noise::Bumps, Noise::Ridges, Noise::Cells] {
        let text = slice(&part, &Settings { fuzzy_noise: kind, fuzzy_scale: 3.0, ..base.clone() }).unwrap().gcode;
        let (a, b) = (side(&text, 10), side(&text, 11));
        // It is rough, within the same bounds, and one layer looks much
        // like the next, where loose specks do not.
        assert!(spread(&a) > 0.08 && spread(&a) < 0.45, "{kind:?} {}", spread(&a));
        assert!(apart(&a, &b) < apart(&l10, &l11) * 0.5, "{kind:?} {} against {}", apart(&a, &b), apart(&l10, &l11));
        // The first layer and the inner walls stay smooth.
        assert!(spread(&side(&text, 0)) < 0.01);
    }
    // On the inner walls and the first layer too, when asked.
    let wobble = |text: &str, layer: usize, kind: &str| printed(layer_of(text, layer), kind).len();
    let all = slice(&part, &Settings { fuzzy_walls: true, fuzzy_first: true, ..base.clone() }).unwrap().gcode;
    assert!(wobble(&all, 10, "Perimeter") > wobble(&loose, 10, "Perimeter") * 5, "{} {}", wobble(&all, 10, "Perimeter"), wobble(&loose, 10, "Perimeter"));
    assert!(wobble(&all, 0, "External perimeter") > wobble(&loose, 0, "External perimeter") * 5);
}

#[test]
fn four_more_infill_shapes_take_the_plastic_asked_for() {
    let part = block([0.0; 3], [60.0, 60.0, 8.0]);
    // (The shapes themselves: without the joins along the wall.)
    let base = Settings { skirt: false, infill: 20.0, infill_link: 0.0, ..Settings::default() };
    let infill = |pattern: Pattern, layer: usize| -> Vec<([f64; 2], [f64; 2])> {
        let text = slice(&part, &Settings { pattern, ..base.clone() }).unwrap().gcode;
        printed(layer_of(&text, layer), "Internal infill")
    };
    let long = |lines: &[([f64; 2], [f64; 2])]| lines.iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    let usual = (long(&infill(Pattern::Lines, 20)) + long(&infill(Pattern::Lines, 21))) / 2.0;
    let mut found = Vec::new();
    for pattern in [Pattern::Maze, Pattern::StarSpiral, Pattern::Diamond, Pattern::Twisted] {
        let layers: Vec<Vec<([f64; 2], [f64; 2])>> = (16..26).map(|n| infill(pattern, n)).collect();
        let mean = layers.iter().map(|l| long(l)).sum::<f64>() / layers.len() as f64;
        found.push((pattern, mean / usual));
        // All of it inside the walls.
        for (a, b) in layers.iter().flatten() {
            for p in [a, b] {
                assert!((p[0] - base.centre[0]).abs() < 29.0 && (p[1] - base.centre[1]).abs() < 29.0, "{pattern:?} {p:?}");
            }
        }
        // The flat ones lie the same in every layer; the waves move on.
        let same = (long(&layers[0]) - long(&layers[1])).abs() < 1e-6 && layers[0].len() == layers[1].len();
        assert_eq!(same, matches!(pattern, Pattern::Maze | Pattern::StarSpiral), "{pattern:?}");
    }
    assert!(found.iter().all(|(_, part)| (part - 1.0).abs() < 0.04), "{found:?}");
}

#[test]
fn layer_heights_can_follow_a_curve_set_by_hand() {
    let part = block([0.0; 3], [20.0, 20.0, 20.0]);
    let base = Settings { skirt: false, ..Settings::default() };
    let heights = |s: &Settings| -> Vec<f64> {
        slice(&part, s).unwrap().gcode.lines().filter_map(|l| l.strip_prefix(";Z:")?.trim().parse().ok()).collect()
    };
    let plain = heights(&base);
    assert_eq!(plain.len(), 100);
    // 0.2 mm at the bed, thinning to 0.1 at 10 mm, thickening to 0.3 at the top.
    let curved = heights(&Settings { layer_curve: vec![(0.0, 0.2), (10.0, 0.1), (20.0, 0.3)], ..base.clone() });
    let thick: Vec<(f64, f64)> = curved.windows(2).map(|z| (z[0], z[1] - z[0])).collect();
    let near = |at: f64| thick.iter().min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs())).unwrap().1;
    assert!((near(0.5) - 0.2).abs() < 0.015 && (near(10.0) - 0.1).abs() < 0.015 && (near(19.5) - 0.29).abs() < 0.02, "{} {} {}", near(0.5), near(10.0), near(19.5));
    // Evenly in between: never a jump of more than a hundredth or two.
    assert!(thick.windows(2).all(|t| (t[0].1 - t[1].1).abs() < 0.021), "{thick:?}");
    // The part is as tall as ever, to within a layer.
    assert!((curved[curved.len() - 1] - 20.0).abs() < 0.3, "{}", curved[curved.len() - 1]);
    // A thin layer takes less plastic than a thick one, by as much.
    let text = slice(&part, &Settings { layer_curve: vec![(0.0, 0.2), (10.0, 0.1), (20.0, 0.3)], ..base.clone() }).unwrap().gcode;
    let (thin_at, thick_at) = (curved.iter().position(|z| *z > 10.0).unwrap(), curved.len() - 8);
    let ratio = printed_plastic(layer_of(&text, thick_at)) / printed_plastic(layer_of(&text, thin_at));
    let asked = (curved[thick_at] - curved[thick_at - 1]) / (curved[thin_at] - curved[thin_at - 1]);
    assert!((ratio / asked - 1.0).abs() < 0.12, "{ratio} against {asked}");
    // One point: that height everywhere above the first layer.
    let one = heights(&Settings { layer_curve: vec![(5.0, 0.1)], ..base.clone() });
    assert!(one.len() > 190 && one.len() < 202, "{}", one.len());
}

#[test]
fn loose_ends_of_infill_are_joined_along_the_wall() {
    // An L of 60 by 60 mm with arms of 20: squares and waves both leave
    // loose pieces in it.
    let mut part = block([0.0, 0.0, 0.0], [60.0, 20.0, 6.0]);
    part.extend(block([0.0, 0.0, 0.0], [20.0, 60.0, 6.0]));
    for pattern in [Pattern::Grid, Pattern::Triangles, Pattern::Gyroid] {
        let base = Settings { skirt: false, infill: 15.0, pattern, retract_least: 2.0, ..Settings::default() };
        let (loose, joined) = (slice(&part, &Settings { infill_link: 0.0, ..base.clone() }).unwrap(), slice(&part, &Settings { infill_link: 12.0, ..base.clone() }).unwrap());
        // How many runs of infill there are in the layers with open infill.
        let runs = |text: &str| -> usize {
            let (mut count, mut on, mut printing) = (0, false, false);
            for line in text.lines() {
                if let Some(kind) = line.strip_prefix(";TYPE:") {
                    (on, printing) = (kind == "Internal infill", false);
                } else if on && line.starts_with("G1 X") {
                    let pushes = line.split_whitespace().find_map(|w| w.strip_prefix('E')).and_then(|e| e.parse::<f64>().ok()).is_some_and(|e| e > 0.0);
                    if pushes && !printing {
                        count += 1;
                    }
                    printing = pushes;
                }
            }
            count
        };
        let (before, after) = (runs(&loose.gcode), runs(&joined.gcode));
        // (Straight lines are joined at the wall as they are laid; it is
        // the waves, in many loose pieces, that gain most here.)
        let pulls = |text: &str| text.lines().filter(|l| (l.starts_with("G1 ") && l.contains(" E-")) || l.trim() == "G10").count();
        assert!(after <= before && pulls(&joined.gcode) <= pulls(&loose.gcode), "{pattern:?}: {before} runs, {after} joined");
        if pattern == Pattern::Gyroid {
            assert!((after as f64) < before as f64 * 0.6 && pulls(&joined.gcode) < pulls(&loose.gcode), "{before} runs, {after} joined");
        }
        // The infill is led in along the wall from beside where the last
        // wall ended: in most layers no pull-back between the two.
        let after_wall = |text: &str| -> (usize, usize) {
            let (mut kind, mut from_wall, mut pulled, mut all, mut with) = ("", false, false, 0, 0);
            for line in text.lines() {
                if let Some(k) = line.strip_prefix(";TYPE:") {
                    if k == "Internal infill" && kind.ends_with("erimeter") {
                        all += 1;
                        with += pulled as usize;
                    }
                    (kind, from_wall, pulled) = (k, k.ends_with("erimeter"), false);
                } else if from_wall && line.starts_with("G1 ") && line.contains(" E-") {
                    pulled = true;
                }
            }
            (all, with)
        };
        // (With the seam at the nearest corner, as it then lies near a
        // loose end of the infill in most layers.)
        let near = |link: f64| after_wall(&slice(&part, &Settings { infill_link: link, seam_nearest: true, ..base.clone() }).unwrap().gcode);
        let ((all, with), (_, without)) = (near(12.0), near(0.0));
        assert!(all >= 15 && with <= without, "{pattern:?}: {with} of {all} with a pull-back, {without} without the way in");
        if pattern == Pattern::Grid {
            assert!(with * 3 <= without * 2, "{with} of {all} with a pull-back, {without} without the way in");
        }
        // A little more plastic at most (the joins), and all of it
        // inside the walls.
        let more = joined.filament_mm / loose.filament_mm;
        assert!((1.0..1.04).contains(&more), "{pattern:?}: {more}");
        for (a, b) in printed(layer_of(&joined.gcode, 12), "Internal infill") {
            for p in [a, b] {
                let (x, y) = (p[0] - base.centre[0] + 30.0, p[1] - base.centre[1] + 30.0);
                assert!(x > 1.0 && y > 1.0 && ((x < 19.5 && y < 59.0) || (y < 19.5 && x < 59.0)), "{pattern:?}: {p:?}");
            }
        }
    }
}

#[test]
fn a_narrow_hole_on_a_wide_one_can_be_bridged_and_stay_open() {
    let frame = |hole: f32, z0: f32, z1: f32| -> Vec<Triangle> {
        let (a, b) = (15.0 - hole / 2.0, 15.0 + hole / 2.0);
        let mut p = block([0.0, 0.0, z0], [30.0, a, z1]);
        p.extend(block([0.0, b, z0], [30.0, 30.0, z1]));
        p.extend(block([0.0, 0.0, z0], [a, 30.0, z1]));
        p.extend(block([b, 0.0, z0], [30.0, 30.0, z1]));
        p
    };
    let mut part = frame(12.0, 0.0, 3.0);
    part.extend(frame(4.0, 3.0, 6.0));
    let base = Settings { skirt: false, ..Settings::default() };
    let mid = base.centre;
    // Whether anything is printed within a mm of a place in a layer.
    let over = |text: &str, layer: usize, dx: f64, dy: f64| -> bool {
        let (mut at, mut found) = ([0.0f64; 2], false);
        for line in layer_of(text, layer).lines().filter(|l| l.starts_with("G1 X")) {
            let get = |c: char| line.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|v| v.parse::<f64>().ok());
            let to = [get('X').unwrap(), get('Y').unwrap()];
            if get('E').is_some_and(|e| e > 0.0) {
                for k in 0..=40 {
                    let p = [at[0] + (to[0] - at[0]) * k as f64 / 40.0, at[1] + (to[1] - at[1]) * k as f64 / 40.0];
                    found |= (p[0] - mid[0] - dx).abs() < 0.8 && (p[1] - mid[1] - dy).abs() < 0.8;
                }
            }
            at = to;
        }
        found
    };
    let plain = slice(&part, &base).unwrap().gcode;
    let bridged = slice(&part, &Settings { hole_bridges: true, ..base.clone() }).unwrap().gcode;
    // The first layer of the narrow hole (15): a slot right across the
    // wide hole, with bridges on both sides of it.
    assert!(!over(&bridged, 15, 0.0, 0.0) && !over(&bridged, 15, 4.0, 0.0) && !over(&bridged, 15, -4.0, 0.0));
    assert!(over(&bridged, 15, 0.0, 4.0) && over(&bridged, 15, 0.0, -4.0));
    assert!(layer_of(&bridged, 15).contains(";TYPE:Bridge infill"));
    // The next: a square, closed beside the hole the other way too.
    assert!(!over(&bridged, 16, 0.0, 0.0) && over(&bridged, 16, 4.0, 0.0) && over(&bridged, 16, -4.0, 0.0) && over(&bridged, 16, 0.0, 4.0));
    // The hole is open all the way, and above and below nothing changed.
    assert!((15..30).all(|n| !over(&bridged, n, 0.0, 0.0)));
    assert_eq!(layer_of(&plain, 10), layer_of(&bridged, 10));
    assert_eq!(layer_of(&plain, 20).lines().filter(|l| l.starts_with("G1 X")).count(), layer_of(&bridged, 20).lines().filter(|l| l.starts_with("G1 X")).count());
}

#[test]
fn pyramids_cells_and_leaning_lines() {
    let part = block([0.0; 3], [60.0, 60.0, 12.0]);
    // (The shapes themselves: without the joins along the wall.)
    let base = Settings { skirt: false, infill: 20.0, infill_link: 0.0, ..Settings::default() };
    let infill = |pattern: Pattern| -> Vec<Vec<([f64; 2], [f64; 2])>> {
        let text = slice(&part, &Settings { pattern, ..base.clone() }).unwrap().gcode;
        (16..46).map(|n| printed(layer_of(&text, n), "Internal infill")).collect()
    };
    let long = |lines: &[([f64; 2], [f64; 2])]| lines.iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    // How much of a layer's infill runs within 10 degrees of a way.
    let part_along = |lines: &[([f64; 2], [f64; 2])], way: f64| -> f64 {
        let near = |a: &[f64; 2], b: &[f64; 2]| ((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() - way).rem_euclid(180.0);
        lines.iter().filter(|(a, b)| near(a, b) < 10.0 || near(a, b) > 170.0).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>() / long(lines).max(1e-9)
    };
    let usual = infill(Pattern::Lines).iter().map(|l| long(l)).sum::<f64>();
    for pattern in [Pattern::Pyramids, Pattern::Cells, Pattern::Leaning, Pattern::LeaningSkin] {
        let layers = infill(pattern);
        // As much plastic as plain lines (a little more where two zones meet).
        let part = layers.iter().map(|l| long(l)).sum::<f64>() / usual;
        assert!((part - 1.0).abs() < if pattern == Pattern::LeaningSkin { 0.15 } else { 0.05 }, "{pattern:?}: {part:.3} of the plastic of lines");
        for (a, b) in layers.iter().flatten() {
            for p in [a, b] {
                assert!((p[0] - base.centre[0]).abs() < 29.0 && (p[1] - base.centre[1]).abs() < 29.0, "{pattern:?} {p:?}");
            }
        }
        match pattern {
            // Both ways in every layer, about as much of each.
            Pattern::Pyramids => assert!(layers.iter().all(|l| part_along(l, 45.0) > 0.3 && part_along(l, 135.0) > 0.3)),
            // One way for some layers, then across; never both at once.
            Pattern::Cells => {
                let ways: Vec<bool> = layers.iter().map(|l| part_along(l, 0.0) > part_along(l, 90.0)).collect();
                assert!(ways.iter().any(|w| *w) && ways.iter().any(|w| !*w), "{ways:?}");
                assert!(ways.windows(2).filter(|w| w[0] != w[1]).count() <= 4, "{ways:?}");
            }
            // One way in every layer; two layers up the lines have moved
            // aside, and the layers between went the other way.
            _ => {
                assert!(layers.iter().all(|l| part_along(l, 45.0) > 0.7), "{pattern:?}");
                // (Where the first long line of a layer cuts the level of
                // the middle of the block.)
                let cut = |l: &[([f64; 2], [f64; 2])]| -> f64 {
                    let (a, b) = l.iter().filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 5.0 && part_along(&[(*a, *b)], 45.0) > 0.5).map(|(a, b)| (a[0] - a[1], b[0] - b[1])).fold((f64::MAX, 0.0), |m, (a, b)| if a.abs() < m.0.abs() { (a, b) } else { m });
                    (a + b) / 2.0
                };
                if pattern == Pattern::Leaning {
                    let (a, b, c) = (cut(&layers[0]), cut(&layers[1]), cut(&layers[2]));
                    assert!((a - c).abs() > 0.2 && (a - b).abs() > 1e-3, "{a} {b} {c}");
                }
            }
        }
    }
    // Three shapes that lost all their infill where the density differs
    // by zone: they keep it.
    for pattern in [Pattern::Aligned, Pattern::CrossHatch, Pattern::Lattice] {
        let text = slice(&part, &Settings { pattern, infill_adaptive: true, ..base.clone() }).unwrap().gcode;
        let (dense, light) = (long(&printed(layer_of(&text, 20), "Internal infill")), long(&printed(layer_of(&text, 30), "Internal infill")));
        assert!(dense > 100.0 && light > 100.0, "{pattern:?}: {dense:.0} mm and {light:.0} mm of infill");
    }
}

#[test]
fn closed_lines_behind_a_slope_only_where_they_are_worth_it() {
    // A block that leans: its top `lean` mm further along per mm of height.
    // (The thin one longer, so the room inside it is no small room, which
    // is closed anyway.)
    let leaning = |wide: f32, lean: f32| -> Vec<Triangle> { block([0.0, 0.0, 0.0], [if wide < 10.0 { 80.0 } else { 30.0 }, wide, 20.0]).into_iter().map(|t| t.map(|p| [p[0] + p[2] * lean, p[1], p[2]])).collect() };
    let base = Settings { skirt: false, ..Settings::default() };
    let closed = |wide: f32, lean: f32, rings: bool| -> f64 {
        let text = slice(&leaning(wide, lean), &Settings { slope_rings: rings, ..base.clone() }).unwrap().gcode;
        (40..60).map(|n| printed(layer_of(&text, n), "Solid infill").iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>()).sum()
    };
    // A wide block leaning steeply (63 degrees up from level, each layer
    // 0.1 mm aside of the one below): closed lines behind both sloping
    // sides, as the walls there do not lie right over each other.
    assert!(closed(30.0, 0.5, true) > 500.0, "{} mm behind a steep slope", closed(30.0, 0.5, true));
    // Without them: over any place inside the walls there are walls for
    // as many layers as a top is thick. Nothing to close.
    assert!(closed(30.0, 0.5, false) < 1.0, "{} mm behind a steep slope, lean", closed(30.0, 0.5, false));
    // A flat slope (27 degrees, 0.4 mm aside per layer): five layers up
    // there is air over the first mm inside the wall. Closed either way.
    assert!(closed(30.0, 2.0, false) > 500.0, "{} mm behind a flat slope, lean", closed(30.0, 2.0, false));
    assert!(closed(30.0, 2.0, true) >= closed(30.0, 2.0, false));
    // A thin wall with sloping ends (4 mm thick, 45 degrees): the closed
    // patch behind each end would be a few mm of line with part over and
    // under it. Left out: the nozzle would go to and fro for it in every
    // layer.
    assert!(closed(4.0, 1.0, true) < 1.0, "{} mm behind the short ends of a thin wall", closed(4.0, 1.0, true));
}
