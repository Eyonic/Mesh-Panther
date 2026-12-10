//! compare A.gcode B.gcode — two sliced files of the same part side by
//! side: per kind of line how far is printed and how much plastic goes
//! in, the travel, the retractions, the layers.
use std::collections::BTreeMap;

#[derive(Default, Clone)]
struct Kind {
    printed_mm: f64,
    filament_mm: f64,
    seconds: f64,
}

#[derive(Default)]
struct File {
    kinds: BTreeMap<String, Kind>,
    travel_mm: f64,
    hops: usize,
    long_hops: usize,
    retractions: usize,
    layers: Vec<(f64, f64)>,
    lo: [f64; 2],
    hi: [f64; 2],
}

/// The usual name of a kind of line, whatever the slicer calls it.
fn usual(name: &str) -> &'static str {
    match name.trim() {
        "External perimeter" | "Outer wall" => "outer wall",
        "Perimeter" | "Inner wall" | "Overhang perimeter" | "Overhang wall" => "inner wall",
        "Internal infill" | "Sparse infill" => "infill",
        "Solid infill" | "Internal solid infill" | "Top solid infill" | "Top surface" | "Bottom surface" => "closed layers",
        "Bridge infill" | "Bridge" => "bridge",
        "Gap fill" | "Gap infill" => "thin / gap",
        "Skirt/Brim" | "Skirt" | "Brim" => "skirt",
        "Support material" | "Support" | "Support material interface" | "Support interface" => "support",
        "Ironing" => "ironing",
        _ => "other",
    }
}

fn read(path: &str) -> File {
    let text = gc_slice::arcs::straighten(&std::fs::read_to_string(path).expect("read the G-code"), 0.01);
    let mut f = File { lo: [f64::MAX; 2], hi: [f64::MIN; 2], ..File::default() };
    let (mut at, mut z, mut e_abs, mut relative, mut feed) = ([0.0f64; 2], 0.0f64, 0.0f64, false, 1800.0f64);
    let mut kind = "other";
    let mut printing = false;
    let mut started = false;
    let mut by_z: BTreeMap<i64, f64> = BTreeMap::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix(";TYPE:") {
            kind = usual(name);
            printing = true;
            continue;
        }
        if line.starts_with(";LAYER_CHANGE") {
            started = true;
            continue;
        }
        let code = line.split(';').next().unwrap_or("").trim();
        match code.split_whitespace().next() {
            Some("M83") => relative = true,
            Some("M82") => relative = false,
            Some("G92") => e_abs = 0.0,
            Some("G0") | Some("G1") => {
                let num = |tag: char| code.split_whitespace().skip(1).find_map(|w| w.strip_prefix(tag)).and_then(|n| n.parse::<f64>().ok());
                if let Some(v) = num('F') {
                    feed = v;
                }
                if let Some(v) = num('Z') {
                    z = v;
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
                let to = [num('X').unwrap_or(at[0]), num('Y').unwrap_or(at[1])];
                let long = (to[0] - at[0]).hypot(to[1] - at[1]);
                if !printing || !started {
                    at = to;
                    continue;
                }
                if long > 0.0 && e > 0.0 {
                    let k = f.kinds.entry(kind.to_string()).or_default();
                    k.printed_mm += long;
                    k.filament_mm += e;
                    k.seconds += long / (feed / 60.0);
                    *by_z.entry((z * 1000.0).round() as i64).or_default() += e;
                    for a in 0..2 {
                        f.lo[a] = f.lo[a].min(to[a]);
                        f.hi[a] = f.hi[a].max(to[a]);
                    }
                } else if long > 0.0 {
                    f.travel_mm += long;
                    f.hops += 1;
                    f.long_hops += (long > 20.0) as usize;
                } else if e < 0.0 {
                    f.retractions += 1;
                }
                at = to;
            }
            _ => {}
        }
    }
    f.layers = by_z.into_iter().map(|(z, e)| (z as f64 / 1000.0, e)).collect();
    f
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (a, b) = (read(&args[1]), read(&args[2]));
    let names: std::collections::BTreeSet<&String> = a.kinds.keys().chain(b.kinds.keys()).collect();
    println!("{:<14} {:>10} {:>10} {:>7}   {:>9} {:>9} {:>7}   {:>7} {:>7}", "", "A printed", "B printed", "B/A", "A plastic", "B plastic", "B/A", "A mm/mm", "B mm/mm");
    let (mut ta, mut tb) = (Kind::default(), Kind::default());
    for name in names {
        let none = Kind::default();
        let (x, y) = (a.kinds.get(name).unwrap_or(&none), b.kinds.get(name).unwrap_or(&none));
        let per = |k: &Kind| if k.printed_mm > 0.0 { k.filament_mm / k.printed_mm } else { 0.0 };
        let ratio = |p: f64, q: f64| if p > 0.0 { format!("{:.2}", q / p) } else { "-".to_string() };
        println!(
            "{:<14} {:>8.1} m {:>8.1} m {:>7}   {:>7.0}mm {:>7.0}mm {:>7}   {:>7.4} {:>7.4}",
            name, x.printed_mm / 1000.0, y.printed_mm / 1000.0, ratio(x.printed_mm, y.printed_mm), x.filament_mm, y.filament_mm, ratio(x.filament_mm, y.filament_mm), per(x), per(y)
        );
        for (t, k) in [(&mut ta, x), (&mut tb, y)] {
            t.printed_mm += k.printed_mm;
            t.filament_mm += k.filament_mm;
            t.seconds += k.seconds;
        }
    }
    println!("{:<14} {:>8.1} m {:>8.1} m {:>7.2}   {:>7.0}mm {:>7.0}mm {:>7.2}", "all", ta.printed_mm / 1000.0, tb.printed_mm / 1000.0, tb.printed_mm / ta.printed_mm, ta.filament_mm, tb.filament_mm, tb.filament_mm / ta.filament_mm);
    println!("printing time  {:>8.0} min {:>6.0} min (at the speeds asked, no speeding up or slowing down)", ta.seconds / 60.0, tb.seconds / 60.0);
    println!("travel         {:>8.1} m {:>8.1} m    hops {} / {}    over 20 mm {} / {}    retractions {} / {}", a.travel_mm / 1000.0, b.travel_mm / 1000.0, a.hops, b.hops, a.long_hops, b.long_hops, a.retractions, b.retractions);
    println!("layers         {:>10} {:>10}    top at {:.2} / {:.2} mm", a.layers.len(), b.layers.len(), a.layers.last().map_or(0.0, |l| l.0), b.layers.last().map_or(0.0, |l| l.0));
    println!("printed area   A {:.1}..{:.1} x {:.1}..{:.1}   B {:.1}..{:.1} x {:.1}..{:.1}", a.lo[0], a.hi[0], a.lo[1], a.hi[1], b.lo[0], b.hi[0], b.lo[1], b.hi[1]);
    // The layers where the plastic differs most.
    let mut worst: Vec<(f64, usize, f64, f64)> = a.layers.iter().zip(&b.layers).enumerate().map(|(n, (x, y))| ((y.1 - x.1).abs(), n, x.1, y.1)).collect();
    worst.sort_by(|p, q| q.0.total_cmp(&p.0));
    for (_, n, x, y) in worst.iter().take(5) {
        println!("layer {:>3} (z {:.2}): A {:.1} mm of plastic, B {:.1} mm", n + 1, a.layers[*n].0, x, y);
    }
}
