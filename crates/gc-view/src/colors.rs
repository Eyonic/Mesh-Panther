//! Colours for toolpaths: a fixed colour per line type, or a gradient over
//! speed, flow, fan, temperature or layer time.

use gc_gcode::{Kind, Print};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ColorMode {
    #[default]
    LineType,
    Speed,
    Flow,
    Fan,
    Temperature,
    LayerTime,
}

impl ColorMode {
    pub const ALL: [ColorMode; 6] = [
        ColorMode::LineType,
        ColorMode::Speed,
        ColorMode::Flow,
        ColorMode::Fan,
        ColorMode::Temperature,
        ColorMode::LayerTime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::LineType => "Line type",
            ColorMode::Speed => "Speed",
            ColorMode::Flow => "Flow",
            ColorMode::Fan => "Fan",
            ColorMode::Temperature => "Temperature",
            ColorMode::LayerTime => "Layer time",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            ColorMode::LineType => "",
            ColorMode::Speed => "mm/s",
            ColorMode::Flow => "mm³/s",
            ColorMode::Fan => "%",
            ColorMode::Temperature => "°C",
            ColorMode::LayerTime => "s",
        }
    }
}

/// The value range a gradient covers, for drawing a legend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Legend {
    pub min: f32,
    pub max: f32,
}

pub fn kind_color(kind: Kind) -> [u8; 3] {
    match kind {
        Kind::Travel => [96, 112, 132],
        Kind::Retract => [224, 64, 208],
        Kind::Unretract => [64, 208, 224],
        Kind::OuterWall => [255, 137, 46],
        Kind::InnerWall => [246, 208, 72],
        Kind::Wall => [250, 170, 60],
        Kind::Infill => [196, 62, 62],
        Kind::SolidInfill => [176, 92, 214],
        Kind::TopSurface => [240, 84, 104],
        Kind::Bridge => [72, 140, 240],
        Kind::GapFill => [236, 236, 236],
        Kind::Skirt => [44, 170, 160],
        Kind::Support => [70, 190, 90],
        Kind::SupportInterface => [36, 130, 64],
        Kind::Ironing => [255, 150, 200],
        Kind::PrimeTower => [168, 196, 64],
        Kind::Custom => [130, 160, 190],
        Kind::Unknown => [170, 170, 170],
    }
}

/// Blue → cyan → green → yellow → red for `t` in 0..=1.
pub fn gradient(t: f32) -> [u8; 3] {
    const STOPS: [[f32; 3]; 5] = [
        [48.0, 84.0, 214.0],
        [40.0, 190.0, 220.0],
        [70.0, 200.0, 90.0],
        [240.0, 210.0, 50.0],
        [226.0, 56.0, 48.0],
    ];
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = t * (STOPS.len() - 1) as f32;
    let i = (x as usize).min(STOPS.len() - 2);
    let f = x - i as f32;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    [
        (a[0] + (b[0] - a[0]) * f) as u8,
        (a[1] + (b[1] - a[1]) * f) as u8,
        (a[2] + (b[2] - a[2]) * f) as u8,
    ]
}

/// One RGBA colour per move. Alpha 0 hides the move (its kind is switched
/// off in `visible`). Returns the legend range for gradient modes.
pub fn compute_colors(
    print: &Print,
    mode: ColorMode,
    visible: &[bool; Kind::COUNT],
) -> (Vec<[u8; 4]>, Option<Legend>) {
    let n = print.moves.len();
    let mut colors = vec![[0u8; 4]; n];

    // The value each extrusion is coloured by.
    let values: Option<Vec<f32>> = match mode {
        ColorMode::LineType => None,
        ColorMode::Speed => Some(print.moves.iter().map(|m| m.feed).collect()),
        ColorMode::Flow => Some((0..n).map(|i| print.flow(i)).collect()),
        ColorMode::Fan => Some(print.moves.iter().map(|m| m.fan as f32 / 2.55).collect()),
        ColorMode::Temperature => Some(print.nozzle_temp_per_move()),
        ColorMode::LayerTime => Some(
            print
                .moves
                .iter()
                .map(|m| print.layers.get(m.layer as usize).map_or(0.0, |l| l.time))
                .collect(),
        ),
    };

    let legend = values.as_ref().map(|v| {
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for (m, &x) in print.moves.iter().zip(v) {
            if m.kind.is_extrusion() && x.is_finite() {
                min = min.min(x);
                max = max.max(x);
            }
        }
        if min > max {
            Legend { min: 0.0, max: 1.0 }
        } else {
            Legend { min, max }
        }
    });

    for (i, (m, out)) in print.moves.iter().zip(colors.iter_mut()).enumerate() {
        if !visible[m.kind as usize] {
            continue;
        }
        let rgb = match (&values, legend) {
            (Some(v), Some(l)) if m.kind.is_extrusion() => {
                let span = l.max - l.min;
                gradient(if span > 1e-6 {
                    (v[i] - l.min) / span
                } else {
                    0.5
                })
            }
            _ => kind_color(m.kind),
        };
        *out = [rgb[0], rgb[1], rgb[2], 255];
    }
    (colors, legend)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = b"M83\nM104 S200\nG1 Z0.2 F600\n;TYPE:Outer wall\nG1 X10 E0.4 F1200\nG0 X20 F6000\n;TYPE:Sparse infill\nM106 S255\nM104 S220\nG1 X30 E0.4 F3000\n";

    #[test]
    fn line_type_colours_and_hidden_kinds() {
        let print = gc_gcode::parse_bytes(SAMPLE);
        let mut visible = [true; Kind::COUNT];
        visible[Kind::Travel as usize] = false;
        let (colors, legend) = compute_colors(&print, ColorMode::LineType, &visible);
        assert!(legend.is_none());
        assert_eq!(colors.len(), print.moves.len());
        for (m, c) in print.moves.iter().zip(&colors) {
            if m.kind == Kind::Travel {
                assert_eq!(c[3], 0);
            } else {
                assert_eq!(&c[..3], &kind_color(m.kind));
                assert_eq!(c[3], 255);
            }
        }
    }

    #[test]
    fn gradient_modes_span_the_extrusion_values() {
        let print = gc_gcode::parse_bytes(SAMPLE);
        let visible = [true; Kind::COUNT];
        let cases = [
            (ColorMode::Speed, 20.0, 50.0),
            (ColorMode::Fan, 0.0, 100.0),
            (ColorMode::Temperature, 200.0, 220.0),
        ];
        for (mode, min, max) in cases {
            let (colors, legend) = compute_colors(&print, mode, &visible);
            let legend = legend.unwrap();
            assert!(
                (legend.min - min).abs() < 0.01 && (legend.max - max).abs() < 0.01,
                "{mode:?} {legend:?}"
            );
            let ext: Vec<_> = print
                .moves
                .iter()
                .zip(&colors)
                .filter(|(m, _)| m.kind.is_extrusion())
                .collect();
            assert_eq!(&ext[0].1[..3], &gradient(0.0), "{mode:?}");
            assert_eq!(&ext[1].1[..3], &gradient(1.0), "{mode:?}");
        }
    }

    #[test]
    fn gradient_is_safe_for_bad_input() {
        assert_eq!(gradient(-5.0), gradient(0.0));
        assert_eq!(gradient(7.0), gradient(1.0));
        assert_eq!(gradient(f32::NAN), gradient(0.0));
    }
}
