//! Build every example part, report what came out and write each as a
//! design file (and STL) into the folder given.
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&dir).unwrap();
    for model in gc_model::showcase::all() {
        let t = std::time::Instant::now();
        let solid = gc_kernel::build(&model.resolve());
        let built = t.elapsed();
        let mesh = gc_kernel::mesh(&solid, 0.0, &gc_kernel::Cancel::new()).unwrap();
        let size = solid.bounds.map(|b| b.size()).unwrap_or([0.0; 3]);
        println!(
            "{}: build {built:?}, mesh {:?}, {} triangles, {:.1} x {:.1} x {:.1} mm, {:.1} cm3, hangs {:.0} mm2",
            model.name,
            t.elapsed(),
            mesh.triangles.len(),
            size[0], size[1], size[2],
            mesh.volume() / 1000.0,
            mesh.overhang_area(),
        );
        for (feature, problem) in model.features.iter().zip(&solid.problems) {
            if let Some(problem) = problem {
                println!("  PROBLEM in {}: {problem}", feature.name);
            }
        }
        let file = model.name.replace(' ', "-");
        std::fs::write(
            dir.join(format!("{file}.gcode")),
            format!("; gcode-cad design\n{}", gc_model::embed(&model)),
        )
        .unwrap();
        std::fs::write(dir.join(format!("{file}.stl")), mesh.to_stl([0.0; 3])).unwrap();
    }
}
