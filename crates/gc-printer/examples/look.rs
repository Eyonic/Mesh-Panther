//! Read-only: find printers, or show one's status and limits.
fn main() {
    match std::env::args().nth(1) {
        None => {
            let t = std::time::Instant::now();
            for f in gc_printer::find() {
                println!("{} {:?} {}", f.address, f.hostname, f.klippy);
            }
            println!("searched in {:?}", t.elapsed());
        }
        Some(address) => {
            let printer = gc_printer::Printer::parse(&address).unwrap();
            println!("{:#?}", printer.status());
            println!("{:#?}", printer.limits());
        }
    }
}
