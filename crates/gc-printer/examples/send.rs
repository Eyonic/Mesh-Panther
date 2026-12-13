//! Sends a G-code file to the printer, and starts it when asked:
//! `cargo run -p gc-printer --example send -- ADDRESS FILE.gcode [print]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: send ADDRESS FILE.gcode [print]");
        std::process::exit(2);
    }
    let start = args.get(2).is_some_and(|word| word == "print");
    let run = || -> Result<String, String> {
        let printer = gc_printer::Printer::parse(&args[0])?;
        let status = printer.status()?;
        if !status.is_ready() || status.is_busy() {
            return Err("the printer is not ready, or busy".into());
        }
        let data = std::fs::read(&args[1]).map_err(|e| e.to_string())?;
        let name = std::path::Path::new(&args[1])
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "part.gcode".into());
        printer.upload(&name, &data, start)
    };
    match run() {
        Ok(stored) if start => println!("printing {stored}"),
        Ok(stored) => println!("{stored} is on the printer"),
        Err(why) => {
            eprintln!("not sent: {why}");
            std::process::exit(1);
        }
    }
}
