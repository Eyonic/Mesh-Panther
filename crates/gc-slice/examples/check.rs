//! check FILE.gcode [BED_X BED_Y BED_Z] — is this file safe and sane to
//! send to a printer? Every test says in a line what it looked at.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = gc_slice::arcs::straighten(&std::fs::read_to_string(&args[1]).expect("read the G-code"), 0.01);
    let bed: Vec<f64> = args[2..].iter().filter_map(|a| a.parse().ok()).collect();
    let bed = if bed.len() == 3 { [bed[0], bed[1], bed[2]] } else { [220.0, 220.0, 280.0] };
    let thread = std::f64::consts::PI * (1.75f64 / 2.0).powi(2);

    let (mut at, mut e_abs, mut relative, mut feed) = ([0.0f64; 3], 0.0f64, false, 0.0f64);
    let (mut nozzle_set, mut nozzle_waited, mut bed_set, mut homed) = (0.0f64, false, -1.0f64, false);
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut cold, mut unhomed, mut no_feed) = (0usize, 0usize, 0usize);
    let (mut top_flow, mut top_speed, mut top_print_speed) = (0.0f64, 0.0f64, 0.0f64);
    let (mut pulled, mut deepest_pull, mut over_push) = (0.0f64, 0.0f64, 0.0f64);
    let (mut fat, mut fattest) = (0usize, 0.0f64);
    let (mut printed, mut started) = (0.0f64, false);
    let (mut lowest_print, mut z_drops, mut last_layer_z) = (f64::MAX, 0usize, 0.0f64);
    let (mut off_nozzle, mut off_bed, mut fan_on, mut motors_off) = (false, false, false, false);
    let mut blobs = 0usize;
    // Where plastic lies in this layer and the one below, in squares of
    // half a mm, to see that every line has something to lie on.
    let cell = |p: [f64; 2]| ((p[0] * 2.0).floor() as i32, (p[1] * 2.0).floor() as i32);
    let (mut here, mut below) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    let (mut kind, mut layer_no) = (String::new(), 0usize);
    let (mut in_air, mut walls_and_closed, mut worst_air) = (0.0f64, 0.0f64, (0.0f64, 0usize));
    let mut air_here = 0.0f64;
    let mut layer_high = 0.0f64;
    for line in text.lines() {
        if line.starts_with(";LAYER_CHANGE") {
            started = true;
            if air_here > worst_air.0 {
                worst_air = (air_here, layer_no);
            }
            air_here = 0.0;
            layer_no += 1;
            below = std::mem::take(&mut here);
        }
        if let Some(h) = line.strip_prefix(";HEIGHT:").and_then(|h| h.trim().parse::<f64>().ok()) {
            layer_high = h;
        }
        if let Some(k) = line.strip_prefix(";TYPE:") {
            kind = k.to_lowercase();
        }
        let code = line.split(';').next().unwrap_or("").trim();
        let mut words = code.split_whitespace();
        let Some(command) = words.next() else {
            continue;
        };
        let num = |tag: char| code.split_whitespace().skip(1).find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
        match command {
            "M83" => relative = true,
            "M82" => relative = false,
            "G92" => e_abs = num('E').unwrap_or(e_abs),
            "G28" => homed = true,
            "M104" | "M109" => {
                nozzle_set = num('S').unwrap_or(nozzle_set);
                nozzle_waited |= command == "M109" && nozzle_set >= 170.0;
                off_nozzle = nozzle_set == 0.0;
            }
            "M140" | "M190" => {
                bed_set = num('S').unwrap_or(bed_set);
                off_bed = bed_set == 0.0;
            }
            "M106" => fan_on = num('S').unwrap_or(255.0) > 0.0,
            "M107" => fan_on = false,
            "M84" | "M18" => motors_off = true,
            "G0" | "G1" => {
                if let Some(f) = num('F') {
                    feed = f / 60.0;
                }
                let e = match (num('E'), relative) {
                    (Some(v), true) => v,
                    (Some(v), false) => {
                        let d = v - e_abs;
                        e_abs = v;
                        d
                    }
                    (None, _) => 0.0,
                };
                let to = [num('X').unwrap_or(at[0]), num('Y').unwrap_or(at[1]), num('Z').unwrap_or(at[2])];
                let long = ((to[0] - at[0]).powi(2) + (to[1] - at[1]).powi(2) + (to[2] - at[2]).powi(2)).sqrt();
                if !homed {
                    unhomed += 1;
                }
                if feed <= 0.0 {
                    no_feed += 1;
                }
                if homed {
                    for a in 0..3 {
                        lo[a] = lo[a].min(to[a]);
                        hi[a] = hi[a].max(to[a]);
                    }
                }
                top_speed = top_speed.max(if long > 0.0 { feed } else { 0.0 });
                if e > 0.0 && long > 0.0 {
                    if !nozzle_waited || nozzle_set < 170.0 {
                        cold += 1;
                    }
                    let flow = e * thread / (long / feed.max(1e-9));
                    top_flow = top_flow.max(flow);
                    top_print_speed = top_print_speed.max(feed);
                    if started {
                        printed += e;
                        lowest_print = lowest_print.min(to[2]);
                        // (More plastic per mm than a line 1 mm wide and
                        // 0.4 high takes is a blob.)
                        let per = e * thread / long;
                        fattest = fattest.max(per);
                        if per > 0.4 {
                            fat += 1;
                        }
                        // (A slanted seam begins a little under its layer:
                        // by less than the layer is high.)
                        // (A slanted seam dips under its layer; a top that follows a
                        // slope goes half a layer up and down.)
                        if to[2] < last_layer_z - 1e-6
                            && !(kind.contains("external perimeter") && last_layer_z - to[2] < layer_high * 0.9)
                            && !(kind.contains("solid infill") && last_layer_z - to[2] < layer_high * 1.1)
                        {
                            z_drops += 1;
                        }
                        // (What such a top rises above its layer does not count
                        // as where the layer is.)
                        if !kind.contains("solid infill") {
                            last_layer_z = last_layer_z.max(to[2]);
                        }
                        // Walls and closed layers lie on the layer below;
                        // bridges, overhangs, supports and the thin infill
                        // (which spans its own lines) are let off.
                        let spans = ["bridge", "overhang", "support", "skirt", "internal infill", "custom"].iter().any(|k| kind.contains(k));
                        let steps = (long / 0.25).ceil().max(1.0) as usize;
                        for n in 0..=steps {
                            let t = n as f64 / steps as f64;
                            let c = cell([at[0] + (to[0] - at[0]) * t, at[1] + (to[1] - at[1]) * t]);
                            here.insert(c);
                            if layer_no > 1 && !spans {
                                let held = (-2..=2).any(|dx| (-2..=2).any(|dy| below.contains(&(c.0 + dx, c.1 + dy))));
                                walls_and_closed += long / (steps + 1) as f64;
                                if !held {
                                    in_air += long / (steps + 1) as f64;
                                    air_here += long / (steps + 1) as f64;
                                }
                            }
                        }
                    }
                    if pulled > 1e-4 {
                        over_push += 1.0;
                    }
                } else if e < 0.0 {
                    // Pulling back while moving on (a wipe).
                    pulled -= e;
                    deepest_pull = deepest_pull.max(pulled);
                } else if e != 0.0 && long == 0.0 {
                    // Pulling back and pushing out again, on the spot.
                    pulled -= e;
                    deepest_pull = deepest_pull.max(pulled);
                    if pulled < -0.05 && started {
                        blobs += 1;
                    }
                    pulled = pulled.max(0.0);
                }
                at = to;
            }
            _ => {}
        }
    }
    let mut bad = 0;
    let mut say = |ok: bool, what: String| {
        println!("{} {what}", if ok { "ok  " } else { "BAD " });
        bad += !ok as usize;
    };
    say(unhomed == 0, format!("homed before the first move ({unhomed} moves before G28)"));
    say(cold == 0, format!("the nozzle is waited for before any plastic ({cold} printing moves before M109)"));
    say((170.0..=260.0).contains(&nozzle_set) || off_nozzle, "nozzle temperature between 170 and 260".to_string());
    say(
        lo[0] >= -0.01 && lo[1] >= -0.01 && hi[0] <= bed[0] + 0.01 && hi[1] <= bed[1] + 0.01,
        format!("every move on the bed: x {:.1}..{:.1} of {}, y {:.1}..{:.1} of {}", lo[0], hi[0], bed[0], lo[1], hi[1], bed[1]),
    );
    say(lo[2] >= 0.0 && hi[2] <= bed[2] + 0.01, format!("height within the printer: {:.2}..{:.1} of {}", lo[2], hi[2], bed[2]));
    say(lowest_print >= 0.1 && lowest_print <= 0.4, format!("the first layer is printed at {lowest_print:.2} mm"));
    // (Parts printed one after the other each begin at the bed again.)
    let one_by_one = text.contains("\n; one part after the other\n");
    say(z_drops == 0 || one_by_one, format!("the nozzle never prints lower than it has been ({z_drops} times)"));
    say(no_feed == 0, format!("every move has a speed ({no_feed} without)"));
    say(top_speed <= 300.0, format!("fastest move {top_speed:.0} mm/s (at most 300)"));
    say(top_flow <= 15.0, format!("most plastic at once {top_flow:.1} mm³/s at up to {top_print_speed:.0} mm/s (a usual hot end melts about 12 to 15)"));
    say(fat == 0, format!("no line fatter than a 1 x 0.4 mm strip ({fat} are; the fattest {fattest:.2} mm² across)"));
    say(deepest_pull <= 8.0, format!("pulled back {deepest_pull:.1} mm at most"));
    say(blobs == 0, format!("never pushes out more than was pulled back while standing still ({blobs} times)"));
    say(over_push == 0.0, format!("never prints while the plastic is pulled back ({over_push:.0} moves)"));
    // (Not counted as wrong: a part with an overhang and no supports has
    // this in any slicer. It is for a person to look at.)
    println!(
        "{} walls and closed layers lie on the layer below: {:.0} mm of {:.0} m has nothing within 1 mm under it (most in layer {}: {:.0} mm){}",
        if in_air <= walls_and_closed * 0.002 + 5.0 { "ok  " } else { "LOOK" },
        in_air,
        walls_and_closed / 1000.0,
        worst_air.1,
        worst_air.0,
        if in_air <= walls_and_closed * 0.002 + 5.0 { "" } else { " - an overhang: does this part want supports?" }
    );
    say(printed > 10.0, format!("{:.2} m of plastic in the part", printed / 1000.0));
    say(off_nozzle && off_bed, "nozzle and bed switched off at the end".to_string());
    say(!fan_on, "fan off at the end".to_string());
    say(motors_off, "motors released at the end".to_string());
    println!("{}", if bad == 0 { "ALL OK".to_string() } else { format!("{bad} THINGS WRONG") });
    std::process::exit((bad > 0) as i32);
}
