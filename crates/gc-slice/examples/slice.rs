//! slice IN.stl OUT.gcode [infill%] [supports|-] [lines|grid|triangles|gyroid] [open]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("read the STL");
    let triangles = gc_slice::read_stl(&bytes).expect("an STL");
    let mut settings = gc_slice::Settings::default();
    if let Some(infill) = args.get(3).and_then(|a| a.parse().ok()) {
        settings.infill = infill;
    }
    settings.supports = args.get(4).is_some_and(|a| a == "supports");
    settings.pattern = match args.get(5).map(String::as_str) {
        Some("grid") => gc_slice::Pattern::Grid,
        Some("triangles") => gc_slice::Pattern::Triangles,
        Some("gyroid") => gc_slice::Pattern::Gyroid,
        _ => gc_slice::Pattern::Lines,
    };
    if args.get(6).is_some() {
        (settings.top, settings.bottom) = (0, 0);
    }
    let began = std::time::Instant::now();
    let sliced = gc_slice::slice(&triangles, &settings).expect("sliced");
    std::fs::write(&args[2], &sliced.gcode).expect("write the G-code");
    println!(
        "{} triangles, {} layers, {:.0} mm filament, {:.1} m of travel, {:.0} min of moves, sliced in {:.2} s",
        triangles.len(), sliced.layers, sliced.filament_mm, sliced.travel_mm / 1000.0, sliced.seconds / 60.0, began.elapsed().as_secs_f32()
    );
}
