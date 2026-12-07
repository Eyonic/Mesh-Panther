//! The edits the app offers, as one list used by the window, by the
//! `--edit` command line and by the self-test. Each takes the document and
//! returns the new text with a short description for the undo list.

use gc_edit::{Heater, Sections, Transform};
use gc_gcode::Print;

/// What an edit needs to know about the open file.
pub struct DocView<'a> {
    pub text: &'a [u8],
    pub starts: &'a [usize],
    pub print: &'a Print,
    pub sections: &'a Sections,
}

/// Which part of the print an edit applies to. Layers are 1-based, inclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layers {
    All,
    Range(usize, usize),
}

impl Layers {
    fn describe(self) -> String {
        match self {
            Layers::All => "the whole print".into(),
            Layers::Range(a, b) if a == b => format!("layer {a}"),
            Layers::Range(a, b) => format!("layers {a}-{b}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditOp {
    /// Shift by mm, turn by degrees (counter-clockwise) and scale by percent,
    /// around the middle of the part.
    Place {
        dx: f64,
        dy: f64,
        rotate_deg: f64,
        scale_pct: f64,
    },
    /// Put the middle of the part on the point `(x, y)`.
    CentreOn {
        x: f64,
        y: f64,
    },
    Speed {
        percent: f64,
        layers: Layers,
    },
    Flow {
        percent: f64,
        layers: Layers,
    },
    Temperature {
        heater: Heater,
        celsius: f64,
        layers: Layers,
    },
    Fan {
        percent: f64,
        layers: Layers,
    },
    /// Insert G-code before the given layer (1-based) starts.
    Insert {
        layer: usize,
        label: String,
        gcode: String,
    },
    RemoveLines {
        lines: std::ops::Range<usize>,
        what: String,
    },
    ReplaceLines {
        lines: std::ops::Range<usize>,
        text: String,
        what: String,
    },
}

/// Bounding box `(min, max)` in X and Y of what is extruded in the print
/// body, leaving out purge lines in the start G-code.
pub fn body_bounds(doc: &DocView) -> Option<([f64; 2], [f64; 2])> {
    let (lo, hi) = (
        doc.sections.body_start as u32 + 1,
        doc.sections.body_end as u32,
    );
    let mut min = [f64::MAX; 2];
    let mut max = [f64::MIN; 2];
    let first = doc.print.moves.partition_point(|m| m.line < lo);
    for i in first..doc.print.moves.len() {
        let m = &doc.print.moves[i];
        if m.line > hi {
            break;
        }
        if m.kind.is_extrusion() {
            let s = doc.print.move_start(i);
            for a in 0..2 {
                min[a] = min[a].min(s[a] as f64).min(m.pos()[a] as f64);
                max[a] = max[a].max(s[a] as f64).max(m.pos()[a] as f64);
            }
        }
    }
    (min[0] <= max[0]).then_some((min, max))
}

/// Where the nozzle is when the print body begins.
fn body_start_pos(doc: &DocView) -> [f64; 2] {
    let line = doc.sections.body_start as u32 + 1;
    let i = doc.print.moves.partition_point(|m| m.line < line);
    if doc.print.moves.is_empty() {
        return [0.0, 0.0];
    }
    let p = doc.print.move_start(i.min(doc.print.moves.len() - 1));
    [p[0] as f64, p[1] as f64]
}

fn lines_for(
    doc: &DocView,
    layers: Layers,
    whole_file: bool,
) -> Result<std::ops::Range<usize>, String> {
    let count = doc.sections.layer_starts.len();
    match layers {
        Layers::All if whole_file => Ok(0..doc.sections.lines),
        Layers::All => Ok(doc.sections.body()),
        Layers::Range(a, b) => {
            if count == 0 {
                return Err("this file has no layers".into());
            }
            if a == 0 || a > b || a > count {
                return Err(format!(
                    "layers {a}-{b} are not in this print (it has {count})"
                ));
            }
            Ok(doc.sections.layers(a - 1, b.min(count) - 1))
        }
    }
}

/// Apply one edit. `Ok` carries the new text and a description.
pub fn apply(doc: &DocView, op: &EditOp) -> Result<(Vec<u8>, String), String> {
    let (text, starts) = (doc.text, doc.starts);
    match op {
        EditOp::Place {
            dx,
            dy,
            rotate_deg,
            scale_pct,
        } => {
            if *scale_pct <= 0.0 {
                return Err("the scale must be above 0%".into());
            }
            let (min, max) =
                body_bounds(doc).ok_or("there is nothing printed in this file to move")?;
            let t = Transform {
                dx: *dx,
                dy: *dy,
                rotate_deg: *rotate_deg,
                scale: scale_pct / 100.0,
                pivot: [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0],
            };
            if t.is_identity() {
                return Err("nothing to change: the move, turn and scale are all zero".into());
            }
            let mut parts = Vec::new();
            if *dx != 0.0 || *dy != 0.0 {
                parts.push(format!("moved {dx:+.2}, {dy:+.2} mm"));
            }
            if rotate_deg.rem_euclid(360.0) != 0.0 {
                parts.push(format!("turned {rotate_deg}°"));
            }
            if *scale_pct != 100.0 {
                parts.push(format!("scaled to {scale_pct}%"));
            }
            let out =
                gc_edit::transform_xy(text, starts, doc.sections.body(), body_start_pos(doc), &t);
            Ok((out, format!("Print {}", parts.join(", "))))
        }
        EditOp::CentreOn { x, y } => {
            let (min, max) =
                body_bounds(doc).ok_or("there is nothing printed in this file to move")?;
            let (dx, dy) = (x - (min[0] + max[0]) / 2.0, y - (min[1] + max[1]) / 2.0);
            if dx.abs() < 0.0005 && dy.abs() < 0.0005 {
                return Err("the print is already centred there".into());
            }
            apply(
                doc,
                &EditOp::Place {
                    dx,
                    dy,
                    rotate_deg: 0.0,
                    scale_pct: 100.0,
                },
            )
            .map(|(out, _)| (out, format!("Print centred on X{x:.1} Y{y:.1}")))
        }
        EditOp::Speed { percent, layers } => {
            if *percent <= 0.0 {
                return Err("the speed must be above 0%".into());
            }
            if *percent == 100.0 {
                return Err("100% leaves the speed as it is".into());
            }
            let range = lines_for(doc, *layers, false)?;
            Ok((
                gc_edit::scale_speed(text, starts, range, percent / 100.0),
                format!("Speed {percent}% for {}", layers.describe()),
            ))
        }
        EditOp::Flow { percent, layers } => {
            if *percent <= 0.0 {
                return Err("the flow must be above 0%".into());
            }
            if *percent == 100.0 {
                return Err("100% leaves the flow as it is".into());
            }
            let range = lines_for(doc, *layers, false)?;
            Ok((
                gc_edit::scale_flow(text, starts, range, percent / 100.0),
                format!("Flow {percent}% for {}", layers.describe()),
            ))
        }
        EditOp::Temperature {
            heater,
            celsius,
            layers,
        } => {
            let limit = if *heater == Heater::Nozzle {
                350.0
            } else {
                150.0
            };
            if !(0.0..=limit).contains(celsius) {
                return Err(format!("{celsius} °C is outside 0-{limit} °C"));
            }
            // For the whole print the start G-code is included, so the
            // printer heats to the new temperature from the beginning.
            let range = lines_for(doc, *layers, true)?;
            let out = gc_edit::set_temperature(text, starts, range, *heater, *celsius)?;
            let name = if *heater == Heater::Nozzle {
                "Nozzle"
            } else {
                "Bed"
            };
            Ok((
                out,
                format!("{name} {celsius} °C for {}", layers.describe()),
            ))
        }
        EditOp::Fan { percent, layers } => {
            if !(0.0..=100.0).contains(percent) {
                return Err("the fan goes from 0 to 100%".into());
            }
            let range = lines_for(doc, *layers, false)?;
            Ok((
                gc_edit::set_fan(text, starts, range, *percent),
                format!("Fan {percent}% for {}", layers.describe()),
            ))
        }
        EditOp::Insert {
            layer,
            label,
            gcode,
        } => {
            let count = doc.sections.layer_starts.len();
            if *layer < 2 || *layer > count {
                return Err(format!(
                    "choose a layer from 2 to {count}: the insert goes in before that layer starts"
                ));
            }
            if gcode.trim().is_empty() {
                return Err("there is no G-code to insert".into());
            }
            let at = doc.sections.layer_starts[layer - 1];
            Ok((
                gc_edit::insert_block(text, starts, at, label, gcode),
                format!("Inserted {label} before layer {layer}"),
            ))
        }
        EditOp::RemoveLines { lines, what } => Ok((
            gc_edit::remove_lines(text, starts, lines.clone()),
            format!("Removed {what}"),
        )),
        EditOp::ReplaceLines {
            lines,
            text: new,
            what,
        } => Ok((
            gc_edit::replace_lines(text, starts, lines.clone(), new),
            format!("Changed {what}"),
        )),
    }
}

/// Parse the edit list of `--edit` / `--do`:
/// `move=10,5 rotate=90 scale=110 centre=125,125 speed=80 flow=105
///  nozzle=215 bed=60 fan=50 pause=12 filament=20 layers=3-10 layers=all`.
/// A `layers=` entry applies to the edits after it.
pub fn parse_ops(words: &[String], flavor: gc_gcode::Flavor) -> Result<Vec<EditOp>, String> {
    let mut ops = Vec::new();
    let mut layers = Layers::All;
    let number = |v: &str| {
        v.parse::<f64>()
            .map_err(|_| format!("'{v}' is not a number"))
    };
    let pair = |v: &str| -> Result<(f64, f64), String> {
        let (a, b) = v
            .split_once(',')
            .ok_or(format!("'{v}' should be two numbers like 10,5"))?;
        Ok((number(a)?, number(b)?))
    };
    for word in words {
        let (key, value) = word
            .split_once('=')
            .ok_or(format!("'{word}' should look like name=value"))?;
        match key {
            "layers" => {
                layers = if value == "all" {
                    Layers::All
                } else {
                    let (a, b) = value.split_once('-').unwrap_or((value, value));
                    let parse = |v: &str| {
                        v.parse::<usize>()
                            .map_err(|_| format!("'{v}' is not a layer number"))
                    };
                    Layers::Range(parse(a)?, parse(b)?)
                }
            }
            "move" => {
                let (dx, dy) = pair(value)?;
                ops.push(EditOp::Place {
                    dx,
                    dy,
                    rotate_deg: 0.0,
                    scale_pct: 100.0,
                });
            }
            "rotate" => ops.push(EditOp::Place {
                dx: 0.0,
                dy: 0.0,
                rotate_deg: number(value)?,
                scale_pct: 100.0,
            }),
            "scale" => ops.push(EditOp::Place {
                dx: 0.0,
                dy: 0.0,
                rotate_deg: 0.0,
                scale_pct: number(value)?,
            }),
            "centre" | "center" => {
                let (x, y) = pair(value)?;
                ops.push(EditOp::CentreOn { x, y });
            }
            "speed" => ops.push(EditOp::Speed {
                percent: number(value)?,
                layers,
            }),
            "flow" => ops.push(EditOp::Flow {
                percent: number(value)?,
                layers,
            }),
            "nozzle" => ops.push(EditOp::Temperature {
                heater: Heater::Nozzle,
                celsius: number(value)?,
                layers,
            }),
            "bed" => ops.push(EditOp::Temperature {
                heater: Heater::Bed,
                celsius: number(value)?,
                layers,
            }),
            "fan" => ops.push(EditOp::Fan {
                percent: number(value)?,
                layers,
            }),
            "pause" | "filament" => {
                let layer = value
                    .parse::<usize>()
                    .map_err(|_| format!("'{value}' is not a layer number"))?;
                let (label, gcode) = if key == "pause" {
                    ("pause", gc_edit::pause_command(flavor))
                } else {
                    ("filament change", gc_edit::filament_change_command(flavor))
                };
                ops.push(EditOp::Insert {
                    layer,
                    label: label.into(),
                    gcode: gcode.into(),
                });
            }
            other => return Err(format!("unknown edit '{other}'")),
        }
    }
    Ok(ops)
}
