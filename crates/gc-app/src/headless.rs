//! Command-line modes that need no window: `--info` and `--render`.

use std::path::{Path, PathBuf};

use gc_gcode::{format_duration, Kind, Print, Progress};
use gc_view::{Bed, Camera, ColorMode, FrameParams, Renderer, StandardView};
use glam::Vec3;

pub fn info(path: &Path) -> Result<(), String> {
    let started = std::time::Instant::now();
    let print = gc_gcode::parse_file(path, &Progress::default())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let took = started.elapsed().as_secs_f32();
    let m = &print.meta;
    println!(
        "File:       {} ({:.1} MB, {} lines)",
        path.display(),
        m.bytes as f64 / 1048576.0,
        m.lines
    );
    println!("Parsed in:  {took:.2} s ({} moves)", print.moves.len());
    println!("Slicer:     {}", m.slicer.as_deref().unwrap_or("unknown"));
    println!("Firmware:   {}", m.flavor.label());
    println!(
        "Layers:     {}{}",
        print.layers.len(),
        if m.has_layer_comments {
            " (from layer comments)"
        } else {
            " (from Z heights)"
        }
    );
    if let Some((min, max)) = print.stats.part_bounds {
        println!(
            "Part:       {:.1} x {:.1} x {:.1} mm (without priming line, skirt and supports)",
            max[0] - min[0],
            max[1] - min[1],
            max[2]
        );
    }
    if let Some((min, max)) = print.stats.bounds {
        println!(
            "Size:       {:.1} x {:.1} x {:.1} mm, from X{:.1} Y{:.1} to X{:.1} Y{:.1}",
            max[0] - min[0],
            max[1] - min[1],
            max[2],
            min[0],
            min[1],
            max[0],
            max[1]
        );
    }
    println!(
        "Print time: {} (estimate, without heat-up)",
        format_duration(print.stats.time)
    );
    if let Some(t) = m.slicer_time {
        println!(
            "            {} according to the slicer",
            format_duration(t as f64)
        );
    }
    println!(
        "Filament:   {:.2} m, {:.1} g ({} mm, {} g/cm3)",
        print.stats.filament_mm / 1000.0,
        print.filament_weight_g(),
        m.filament_diameter,
        m.filament_density
    );
    if let Some(price) = m.filament_cost_per_kg {
        println!(
            "Cost:       {:.2} at {price}/kg",
            print.filament_cost(price as f64)
        );
    }
    println!(
        "Travel:     {:.2} m, {} retractions",
        print.stats.travel_mm / 1000.0,
        print.stats.retractions
    );
    println!(
        "Line types{}:",
        if m.types_guessed {
            " (guessed, the file has no type comments)"
        } else {
            ""
        }
    );
    for kind in Kind::ALL {
        let s = print.stats.per_kind[kind as usize];
        if s.moves > 0 {
            println!(
                "  {:<18} {:>9} moves  {:>12}  {:>8.2} m",
                kind.label(),
                s.moves,
                format_duration(s.time as f64),
                s.filament_mm / 1000.0
            );
        }
    }
    Ok(())
}

pub struct RenderArgs {
    pub out: PathBuf,
    pub file: PathBuf,
    pub size: [u32; 2],
    pub color: ColorMode,
    pub view: StandardView,
    pub layers: Option<usize>,
    pub travel: bool,
    pub light: bool,
    pub tab: Option<String>,
    pub ops: Vec<String>,
    pub undo: usize,
    pub redo: usize,
    pub save_as: Option<PathBuf>,
    pub line: Option<usize>,
    pub seams: bool,
    pub stl: Option<PathBuf>,
    /// Mouse actions to play in the window: `X,Y` clicks there,
    /// `X,Y>X2,Y2` drags from the one to the other, `=TEXT` types.
    pub mouse: Vec<String>,
    pub with: Vec<String>,
    pub turned: bool,
    pub flat: bool,
    pub no_guide: bool,
    pub bed: bool,
    pub width: Option<f32>,
    pub thickness: Option<f32>,
    /// Make a case round what the photo shows: pi, pi-lid, box or box-lid.
    pub case: Option<String>,
}

impl RenderArgs {
    pub fn parse(args: &[String]) -> Result<RenderArgs, String> {
        let mut positional = Vec::new();
        let mut r = RenderArgs {
            out: PathBuf::new(),
            file: PathBuf::new(),
            size: [1600, 1000],
            color: ColorMode::LineType,
            view: StandardView::Iso,
            layers: None,
            travel: true,
            light: false,
            tab: None,
            ops: Vec::new(),
            undo: 0,
            redo: 0,
            save_as: None,
            line: None,
            seams: false,
            stl: None,
            mouse: Vec::new(),
            with: Vec::new(),
            turned: false,
            flat: false,
            no_guide: false,
            bed: false,
            width: None,
            thickness: None,
            case: None,
        };
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
            match arg.as_str() {
                "--size" => {
                    let v = value("--size")?;
                    let (w, h) = v.split_once('x').ok_or("--size wants WIDTHxHEIGHT")?;
                    r.size = [
                        w.parse().map_err(|_| "--size wants WIDTHxHEIGHT")?,
                        h.parse().map_err(|_| "--size wants WIDTHxHEIGHT")?,
                    ];
                }
                "--color" => {
                    r.color = match value("--color")?.as_str() {
                        "type" => ColorMode::LineType,
                        "speed" => ColorMode::Speed,
                        "flow" => ColorMode::Flow,
                        "fan" => ColorMode::Fan,
                        "temp" => ColorMode::Temperature,
                        "layertime" => ColorMode::LayerTime,
                        other => return Err(format!("unknown colour mode {other}")),
                    }
                }
                "--view" => {
                    r.view = match value("--view")?.as_str() {
                        "iso" => StandardView::Iso,
                        "top" => StandardView::Top,
                        "front" => StandardView::Front,
                        "back" => StandardView::Back,
                        "left" => StandardView::Left,
                        "right" => StandardView::Right,
                        other => return Err(format!("unknown view {other}")),
                    }
                }
                "--layers" => {
                    r.layers = Some(
                        value("--layers")?
                            .parse()
                            .map_err(|_| "--layers wants a number")?,
                    )
                }
                "--no-travel" => r.travel = false,
                "--light" => r.light = true,
                "--seams" => r.seams = true,
                "--turned" => r.turned = true,
                "--flat" => r.flat = true,
                "--no-guide" => r.no_guide = true,
                "--bed" => r.bed = true,
                "--case" => r.case = Some(value("--case")?.to_string()),
                "--width" => {
                    r.width = Some(
                        value("--width")?
                            .parse()
                            .map_err(|_| "--width wants millimetres")?,
                    )
                }
                "--thickness" => {
                    r.thickness = Some(
                        value("--thickness")?
                            .parse()
                            .map_err(|_| "--thickness wants millimetres")?,
                    )
                }
                "--stl" => r.stl = Some(PathBuf::from(value("--stl")?)),
                "--with" => r.with.push(value("--with")?.to_string()),
                "--mouse" => r.mouse = value("--mouse")?.split_whitespace().map(String::from).collect(),
                "--tab" => r.tab = Some(value("--tab")?.to_string()),
                "--do" => {
                    r.ops = value("--do")?
                        .split_whitespace()
                        .map(String::from)
                        .collect()
                }
                "--undo" => {
                    r.undo = value("--undo")?
                        .parse()
                        .map_err(|_| "--undo wants a number")?
                }
                "--redo" => {
                    r.redo = value("--redo")?
                        .parse()
                        .map_err(|_| "--redo wants a number")?
                }
                "--save-as" => r.save_as = Some(PathBuf::from(value("--save-as")?)),
                "--line" => {
                    r.line = Some(
                        value("--line")?
                            .parse()
                            .map_err(|_| "--line wants a number")?,
                    )
                }
                other if other.starts_with("--") => return Err(format!("unknown option {other}")),
                other => positional.push(other.to_string()),
            }
        }
        if positional.len() != 2 {
            return Err("an output image and a G-code file are needed".into());
        }
        r.out = PathBuf::from(&positional[0]);
        r.file = PathBuf::from(&positional[1]);
        Ok(r)
    }
}

/// The bed to show for a print: the file's own, else the given default,
/// grown if the print does not fit on it.
/// With `grow`, the bed is enlarged to hold a print that does not fit (for
/// pictures); the window instead keeps the real bed and warns.
pub fn bed_for(print: &Print, fallback: [f32; 3], use_file: bool, grow: bool) -> Bed {
    let mut bed = Bed {
        min: [0.0, 0.0],
        max: [fallback[0], fallback[1]],
        height: fallback[2],
    };
    if let (true, Some(b)) = (use_file, print.meta.bed) {
        bed.min = [b[0], b[1]];
        bed.max = [b[2], b[3]];
    }
    if let (true, Some((min, max))) = (grow, print.stats.bounds) {
        bed.min = [
            bed.min[0].min(min[0].floor()),
            bed.min[1].min(min[1].floor()),
        ];
        bed.max = [bed.max[0].max(max[0].ceil()), bed.max[1].max(max[1].ceil())];
        bed.height = bed.height.max(max[2].ceil());
    }
    bed
}

/// Bounding box to frame: the print, or the bed when nothing is extruded.
pub fn fit_box(print: &Print, bed: &Bed) -> (Vec3, Vec3) {
    match print.stats.bounds {
        Some((min, max)) => (Vec3::new(min[0], min[1], 0.0), Vec3::from(max)),
        None => {
            let (min, max) = bed.bounds();
            (min, Vec3::new(max.x, max.y, 0.0))
        }
    }
}

pub fn render(args: &RenderArgs) -> Result<(), String> {
    let mut visible = [true; Kind::COUNT];
    if !args.travel {
        for k in [Kind::Travel, Kind::Retract, Kind::Unretract] {
            visible[k as usize] = false;
        }
    }
    let loaded = crate::loader::load(
        &crate::loader::Source::File(args.file.clone()),
        &Progress::default(),
        args.color,
        visible,
    )?;
    let (device, queue) = pollster::block_on(gc_view::headless_device())
        .ok_or("no graphics adapter found (Vulkan or OpenGL is needed to render)")?;
    let mut renderer = Renderer::new(&device, &queue);
    renderer.set_toolpath(&loaded.instances, &loaded.colors);
    let bed = bed_for(&loaded.print, [250.0, 250.0, 250.0], true, true);
    renderer.set_bed(&bed, !args.light);

    let mut camera = Camera::default();
    camera.set_standard_view(args.view);
    let (min, max) = fit_box(&loaded.print, &bed);
    camera.fit(min, max, args.size[0] as f32 / args.size[1].max(1) as f32);

    let end = match args.layers {
        Some(n) if n > 0 && n <= loaded.print.layers.len() => loaded.print.layers[n - 1].end,
        _ => loaded.print.moves.len() as u32,
    };
    let started = std::time::Instant::now();
    renderer.render(
        args.size,
        &FrameParams {
            camera: &camera,
            range: 0..end,
            clear: if args.light {
                [0.91, 0.925, 0.94]
            } else {
                [0.105, 0.118, 0.141]
            },
            highlight: None,
            show_markers: false,
            show_bed: true,
            show_mesh: false,
            max_moves: None,
        },
    );
    let (w, h, pixels) = renderer
        .read_pixels()
        .ok_or("could not read the image back from the GPU")?;
    let frame_ms = started.elapsed().as_secs_f32() * 1000.0;

    let file =
        std::fs::File::create(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&pixels)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    println!(
        "{}: {w}x{h}, {} moves, loaded in {:.2} s, drawn in {frame_ms:.0} ms",
        args.out.display(),
        end,
        loaded.seconds
    );
    Ok(())
}

/// `--edit IN.gcode -o OUT.gcode name=value ...`: apply edits without a window.
pub fn edit(args: &[String]) -> Result<(), String> {
    use crate::edits::{apply, parse_ops, DocView};
    use crate::loader::{load, Source};
    use gc_view::ColorMode;

    let mut input = None;
    let mut output = None;
    let mut words = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => {
                output = Some(PathBuf::from(it.next().ok_or("-o needs a file name")?))
            }
            a if a.contains('=') => words.push(a.to_string()),
            a if input.is_none() => input = Some(PathBuf::from(a)),
            a => return Err(format!("unexpected argument {a}")),
        }
    }
    let input = input.ok_or("--edit needs a G-code file")?;
    let output = output.ok_or("--edit needs -o OUT.gcode (it may be the same file)")?;
    if words.is_empty() {
        return Err("no edits given, for example: speed=80 layers=3-10 fan=50".into());
    }
    let visible = [true; Kind::COUNT];
    let progress = Progress::default();
    let mut doc = load(
        &Source::File(input.clone()),
        &progress,
        ColorMode::LineType,
        visible,
    )?;
    let ops = parse_ops(&words, doc.print.meta.flavor)?;
    let summary = |p: &Print| {
        let size = match p.stats.bounds {
            Some((min, max)) => format!(
                "X{:.1}..{:.1} Y{:.1}..{:.1}",
                min[0], max[0], min[1], max[1]
            ),
            None => "nothing printed".into(),
        };
        format!(
            "{} layers, {}, {:.2} m filament, {size}",
            p.layers.len(),
            format_duration(p.stats.time),
            p.stats.filament_mm / 1000.0
        )
    };
    println!("Before: {}", summary(&doc.print));
    for op in &ops {
        let view = DocView {
            text: &doc.text,
            starts: &doc.starts,
            print: &doc.print,
            sections: &doc.sections,
        };
        let (text, what) = apply(&view, op)?;
        println!("  {what}");
        doc = load(
            &Source::Memory(std::sync::Arc::new(text)),
            &progress,
            ColorMode::LineType,
            visible,
        )?;
    }
    println!("After:  {}", summary(&doc.print));
    crate::document::write_atomically(&output, &doc.text)
        .map_err(|e| format!("{}: {e}", output.display()))?;
    println!("Wrote {}", output.display());
    Ok(())
}
