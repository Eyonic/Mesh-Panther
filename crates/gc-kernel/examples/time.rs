//! Time the example bracket at a few detail sizes and write it as STL.
fn main() {
    let model = gc_model::Model::example();
    let t = std::time::Instant::now();
    let solid = gc_kernel::build(&model.resolve());
    println!("build {:?}", t.elapsed());
    for cell in [1.0, 0.5, 0.0, 0.15] {
        let t = std::time::Instant::now();
        let mesh = gc_kernel::mesh(&solid, cell, &gc_kernel::Cancel::new()).unwrap();
        println!(
            "cell {cell}: {:?}, {} triangles, {:.0} mm3",
            t.elapsed(),
            mesh.triangles.len(),
            mesh.volume()
        );
        if let Some(path) = std::env::args().nth(1) {
            std::fs::write(path, mesh.to_stl([110.0, 110.0, 0.0])).unwrap();
        }
    }
}
