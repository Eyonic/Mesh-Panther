//! gcode-cad: G-code viewer (the first part of the gcode-cad plan).

mod app;
mod headless;
mod loader;
mod settings;

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
gcode-cad - G-code viewer

USAGE:
    gcode-cad [FILE.gcode]                 open the window (optionally with a file)
    gcode-cad --info FILE.gcode            print layers, time and filament estimates
    gcode-cad --render OUT.png FILE.gcode  draw the toolpath to an image, no window
        [--size WIDTHxHEIGHT]              image size, default 1600x1000
        [--color type|speed|flow|fan|temp|layertime]
        [--view iso|top|front|back|left|right]
        [--layers N]                       draw only the first N layers
        [--no-travel]                      hide travel moves and retractions
    gcode-cad --screenshot OUT.png FILE.gcode [--color MODE] [--layers N] [--light]
                                           open the window, save a picture of it, close
    gcode-cad --help | --version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help") | Some("-h") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("--version") | Some("-V") => {
            println!("gcode-cad {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--info") => match args.get(1) {
            Some(file) => report(headless::info(&PathBuf::from(file))),
            None => usage_error("--info needs a file"),
        },
        Some("--render") => match headless::RenderArgs::parse(&args[1..]) {
            Ok(render) => report(headless::render(&render)),
            Err(e) => usage_error(&e),
        },
        Some("--screenshot") => match headless::RenderArgs::parse(&args[1..]) {
            Ok(r) => report(app::run_with(
                Some(r.file),
                Some(app::SelfTestOptions {
                    out: r.out,
                    color: Some(r.color),
                    layer: r.layers,
                    light: r.light,
                }),
            )),
            Err(e) => usage_error(&e),
        },
        Some(flag) if flag.starts_with("--") => usage_error(&format!("unknown option {flag}")),
        file => match app::run(file.map(PathBuf::from)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("gcode-cad: could not start the window: {e}");
                ExitCode::FAILURE
            }
        },
    }
}

fn report(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gcode-cad: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("gcode-cad: {message}\n\n{HELP}");
    ExitCode::from(2)
}
