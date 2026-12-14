//! gcode-cad: G-code viewer (the first part of the gcode-cad plan).

mod app;
mod document;
mod edits;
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
    gcode-cad --edit IN.gcode -o OUT.gcode EDIT...
                                           change a file without the window; edits are
        move=DX,DY  rotate=DEG  scale=PERCENT  centre=X,Y
        speed=PERCENT  flow=PERCENT  nozzle=C  bed=C  fan=PERCENT
        pause=LAYER  filament=LAYER        insert a pause / filament change
        layers=FROM-TO | layers=all        which layers the edits after it apply to
    gcode-cad --screenshot OUT.png FILE.gcode
                                           open the window, save a picture of it, close
        [--color MODE] [--layers N] [--light] [--seams] [--tab info|edit|code]
        [--do 'EDIT...'] [--undo N] [--redo N] [--save-as FILE] [--line N]
        with a photo instead of G-code: [--turned] [--flat] [--width MM] [--thickness MM] [--case pi|pi-lid|box|box-lid] [--stl OUT.stl] [--save-as OUT.gcode]
    gcode-cad --slice PART.stl OUT.gcode [quick|good-looking|strong] [20%] [supports|trees] [supports-from-bed] [supports-under30] [raft] [best-side] [smooth] [fine] [lines|squares|triangles|gyroid|cubes|honeycomb|rings] [vase] [ears] [polyholes] [one-top-wall] [tidy-corners] [exact-outside] [gentle-flow] [thick-infill] [follow-shape] [seam-back|seam-front|seam-left|seam-right|seam-nearest|seam-scattered] [sandwich] [inside-travel] [light-inside|adaptive|roof-only] [slanted-seam] [rough] [three-ways|four-ways] [x3] [holes+0.1] [size150] [turn90] [mirror] [below20|above20] [pins] [also=OTHER.stl] [one-by-one] [walls3] [top5] [bottom4] [brim5] [speed80] [on-front|on-back|on-left|on-right|upside-down|on-flat1]
                                        slice with gcode-cad's own slicer and your printer profile
    gcode-cad --tune temperature|pressure|pull-back|flow|max-flow|corners|shaper|speed FROM TO OUT.gcode
                                           a print for tuning your printer: the setting changes
                                           step by step from the bed up (pressure: Klipper only;
                                           flow: tiles side by side)
    gcode-cad --tune fit OUT.gcode         a strip of holes and a peg, to find how much wider
                                           holes must be made to fit
    gcode-cad --tuned WHAT VALUE           keep the value that came out best for new prints
    gcode-cad --printer-profile FILE.gcode take the printer settings (start and end G-code,
                                           speeds, retraction) from a file PrusaSlicer made;
                                           parts designed here are then sliced the same way
    gcode-cad new:example | new:empty      start designing a part
    gcode-cad --screenshot OUT.png new:example [--do 'NAME=VALUE...'] [--line STEP] [--flat] [--no-guide] [--bed]
        [--mouse 'X,Y X,Y>X2,Y2 =TEXT']    click, drag and type in the window first
                                           [--stl OUT.stl] [--save-as OUT.gcode]
        with --tab printer|send|print: show the printer window (and its send dialog; nothing is sent)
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
        Some("--edit") => report(headless::edit(&args[1..])),
        Some("--printer-profile") => match args.get(1) {
            Some(file) => report(app::install_profile(&PathBuf::from(file)).map(|ini| {
                let name = ini
                    .lines()
                    .find_map(|l| l.strip_prefix("printer_settings_id = "))
                    .unwrap_or("unnamed printer");
                println!("New parts are now sliced with the settings of {name}");
            })),
            None => usage_error("--printer-profile needs a G-code file sliced by PrusaSlicer"),
        },
        Some("--slice") => match (args.get(1), args.get(2)) {
            (Some(stl), Some(out)) => report(app::slice_file(&PathBuf::from(stl), &PathBuf::from(out), &args[3..]).map(|done| println!("{done}"))),
            _ => usage_error("--slice needs an STL file and a name for the G-code"),
        },
        Some("--tune") => match (args.get(1).map(String::as_str), args.get(2).and_then(|n| n.parse::<f64>().ok()), args.get(3).and_then(|n| n.parse::<f64>().ok()), args.get(4)) {
            (Some("fit"), _, _, _) if args.len() == 3 => report(app::tune_file("fit", 0.0, 0.0, &PathBuf::from(&args[2])).map(|done| println!("{done}"))),
            (Some(what), Some(from), Some(to), Some(out)) => report(app::tune_file(what, from, to, &PathBuf::from(out)).map(|done| println!("{done}"))),
            _ => usage_error("--tune needs what to tune (temperature, pressure, pull-back, flow, max-flow, corners, shaper or speed), the first and the last value, and a name for the G-code; or: --tune fit OUT.gcode"),
        },
        Some("--tuned") => match (args.get(1), args.get(2).and_then(|n| n.parse::<f64>().ok())) {
            (Some(what), Some(value)) => report(app::use_tuned(what, value).map(|done| println!("{done}"))),
            _ => usage_error("--tuned needs what was tuned (temperature, pressure, pull-back, flow, max-flow or fit) and the value that came out best"),
        },
        Some("--render") => match headless::RenderArgs::parse(&args[1..]) {
            Ok(render) => report(headless::render(&render)),
            Err(e) => usage_error(&e),
        },
        Some("--screenshot") => match headless::RenderArgs::parse(&args[1..]) {
            Ok(r) => {
                let tab = match r.tab.as_deref() {
                    None => None,
                    Some("info") => Some(app::Tab::Info),
                    Some("edit") => Some(app::Tab::Edit),
                    Some("code") => Some(app::Tab::Code),
                    Some("printer" | "send" | "print") => Some(app::Tab::Info),
                    Some(other) => return usage_error(&format!("unknown tab {other}")),
                };
                let outcome = std::sync::Arc::new(std::sync::Mutex::new(Ok(())));
                let options = app::SelfTestOptions {
                    out: r.out,
                    color: Some(r.color),
                    layer: r.layers,
                    light: r.light,
                    tab,
                    ops: r.ops,
                    undo: r.undo,
                    redo: r.redo,
                    save_as: r.save_as,
                    line: r.line,
                    seams: r.seams,
                    printer: match r.tab.as_deref() {
                        Some("printer") => Some(0),
                        Some("send") => Some(1),
                        Some("print") => Some(2),
                        _ => None,
                    },
                    stl: r.stl,
                    mouse: r.mouse,
                    with: r.with,
                    turned: r.turned,
                    flat: r.flat,
                    no_guide: r.no_guide,
                    bed: r.bed,
                    width: r.width,
                    thickness: r.thickness,
                    case: r.case,
                    outcome: outcome.clone(),
                };
                let ran = app::run_with(Some(r.file), Some(options));
                let checked = outcome.lock().unwrap().clone();
                report(ran.and(checked))
            }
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
