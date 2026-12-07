//! Generates synthetic G-code for tests and benchmarks: a cylinder with two
//! walls and zigzag infill, written in the style of a chosen slicer.
//!
//!   cargo run --release -p gc-gcode --example gen -- <style> <out.gcode> [layers] [radius_mm] [target_mb]
//!
//! Styles: orca (Klipper, relative E, ;TYPE: comments), cura (Marlin,
//! absolute E, ;LAYER:n), plain (no comments at all), arcs (walls as G2/G3).
//! With `target_mb`, extra objects are added on a grid until the file is
//! about that size.

use std::f32::consts::TAU;
use std::fmt::Write as _;
use std::io::Write as _;

struct Gen {
    out: String,
    style: Style,
    e: f32,
    pos: (f32, f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Orca,
    Cura,
    Plain,
    Arcs,
}

const LAYER_H: f32 = 0.2;
const WIDTH: f32 = 0.45;
const FIL_AREA: f32 = std::f32::consts::PI * 0.875 * 0.875;

impl Gen {
    fn relative_e(&self) -> bool {
        matches!(self.style, Style::Orca | Style::Arcs)
    }

    fn e_for(len: f32) -> f32 {
        let area = (WIDTH - LAYER_H) * LAYER_H + std::f32::consts::PI * (LAYER_H / 2.0).powi(2);
        area * len / FIL_AREA
    }

    fn travel(&mut self, x: f32, y: f32) {
        let far = ((x - self.pos.0).powi(2) + (y - self.pos.1).powi(2)).sqrt() > 2.0;
        if far {
            self.filament(-0.8, 2100);
        }
        let _ = writeln!(self.out, "G0 X{x:.3} Y{y:.3} F12000");
        if far {
            self.filament(0.8, 2100);
        }
        self.pos = (x, y);
    }

    fn filament(&mut self, de: f32, f: u32) {
        if self.relative_e() {
            let _ = writeln!(self.out, "G1 E{de:.5} F{f}");
        } else {
            self.e += de;
            let _ = writeln!(self.out, "G1 E{:.5} F{f}", self.e);
        }
    }

    fn line(&mut self, x: f32, y: f32, f: u32) {
        let len = ((x - self.pos.0).powi(2) + (y - self.pos.1).powi(2)).sqrt();
        let de = Self::e_for(len);
        if self.relative_e() {
            let _ = writeln!(self.out, "G1 X{x:.3} Y{y:.3} E{de:.5} F{f}");
        } else {
            self.e += de;
            let _ = writeln!(self.out, "G1 X{x:.3} Y{y:.3} E{:.5} F{f}", self.e);
        }
        self.pos = (x, y);
    }

    fn kind(&mut self, orca: &str, cura: &str) {
        match self.style {
            Style::Orca | Style::Arcs => {
                let _ = writeln!(self.out, ";TYPE:{orca}\n;WIDTH:{WIDTH}");
            }
            Style::Cura => {
                let _ = writeln!(self.out, ";TYPE:{cura}");
            }
            Style::Plain => {}
        }
    }

    fn ring(&mut self, cx: f32, cy: f32, r: f32, f: u32) {
        self.travel(cx + r, cy);
        if self.style == Style::Arcs {
            // Two half circles, counter-clockwise.
            let de = Self::e_for(TAU * r / 2.0);
            let _ = writeln!(
                self.out,
                "G3 X{:.3} Y{cy:.3} I{:.3} J0 E{de:.5} F{f}",
                cx - r,
                -r
            );
            let _ = writeln!(self.out, "G3 X{:.3} Y{cy:.3} I{:.3} J0 E{de:.5}", cx + r, r);
            self.pos = (cx + r, cy);
            return;
        }
        let n = ((TAU * r / 0.6) as usize).clamp(24, 720);
        for k in 1..=n {
            let a = TAU * k as f32 / n as f32;
            self.line(cx + r * a.cos(), cy + r * a.sin(), f);
        }
    }

    fn infill(&mut self, cx: f32, cy: f32, r: f32, layer: usize, spacing: f32, f: u32) {
        let mut flip = false;
        let mut t = -r + spacing / 2.0;
        while t < r {
            let half = (r * r - t * t).max(0.0).sqrt();
            let (a, b) = if layer.is_multiple_of(2) {
                ((cx - half, cy + t), (cx + half, cy + t))
            } else {
                ((cx + t, cy - half), (cx + t, cy + half))
            };
            let (a, b) = if flip { (b, a) } else { (a, b) };
            self.travel(a.0, a.1);
            self.line(b.0, b.1, f);
            flip = !flip;
            t += spacing;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: gen <orca|cura|plain|arcs> <out.gcode> [layers] [radius_mm] [target_mb]");
        std::process::exit(2);
    }
    let style = match args[1].as_str() {
        "orca" => Style::Orca,
        "cura" => Style::Cura,
        "plain" => Style::Plain,
        "arcs" => Style::Arcs,
        other => {
            eprintln!("unknown style {other}");
            std::process::exit(2);
        }
    };
    let layers: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);
    let radius: f32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let target_mb: Option<f64> = args.get(5).and_then(|s| s.parse().ok());

    let file = std::fs::File::create(&args[2]).expect("create output file");
    let mut file = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut written: u64 = 0;
    let mut g = Gen {
        out: String::new(),
        style,
        e: 0.0,
        pos: (0.0, 0.0),
    };

    // Header and start G-code.
    match style {
        Style::Orca | Style::Arcs => {
            g.out
                .push_str("; generated by OrcaSlicer 2.2.0 on 2026-12-07 (synthetic test file)\n");
            g.out.push_str("; total layer number: ");
            let _ = writeln!(g.out, "{layers}");
            g.out.push_str("M140 S60\nM104 S215\nSTART_PRINT EXTRUDER_TEMP=215 BED_TEMP=60\nG90\nM83\nSET_VELOCITY_LIMIT ACCEL=5000 SQUARE_CORNER_VELOCITY=5\n");
        }
        Style::Cura => {
            g.out
                .push_str(";FLAVOR:Marlin\n;TIME:1234\n;Generated with Cura_SteamEngine 5.8.0\n");
            g.out.push_str(
                "M140 S60\nM104 S210\nM190 S60\nM109 S210\nM82\nG28\nG92 E0\nM204 S1500\n",
            );
            let _ = writeln!(g.out, ";LAYER_COUNT:{layers}");
        }
        Style::Plain => {
            g.out
                .push_str("M104 S200\nM140 S55\nG28\nG90\nM82\nG92 E0\n");
        }
    }

    // Objects on a grid; more of them when a file size is requested.
    let pitch = radius * 2.0 + 6.0;
    let mut objects: Vec<(f32, f32)> = vec![(60.0, 60.0)];
    let mut layer = 0usize;
    let mut estimate_done = target_mb.is_none();
    while layer < layers {
        let z = LAYER_H * (layer + 1) as f32;
        match style {
            Style::Orca | Style::Arcs => {
                let _ = writeln!(g.out, ";LAYER_CHANGE\n;Z:{z:.3}\n;HEIGHT:{LAYER_H}");
            }
            Style::Cura => {
                let _ = writeln!(g.out, ";LAYER:{layer}");
            }
            Style::Plain => {}
        }
        let _ = writeln!(g.out, "G1 Z{z:.3} F6000");
        if layer == 1 {
            g.out.push_str("M106 S255\n");
        }
        let top = layer + 1 == layers;
        for &(cx, cy) in &objects.clone() {
            if layer == 0 && cx == 60.0 && cy == 60.0 {
                g.kind("Skirt", "SKIRT");
                g.ring(cx, cy, radius + 4.0, 1800);
            }
            g.kind("Outer wall", "WALL-OUTER");
            g.ring(cx, cy, radius - WIDTH / 2.0, 1800);
            g.kind("Inner wall", "WALL-INNER");
            g.ring(cx, cy, radius - WIDTH * 1.5, 3600);
            if layer == 0 {
                g.kind("Bottom surface", "SKIN");
                g.infill(cx, cy, radius - WIDTH * 2.0, layer, WIDTH, 2400);
            } else if top {
                g.kind("Top surface", "SKIN");
                g.infill(cx, cy, radius - WIDTH * 2.0, layer, WIDTH, 2400);
            } else {
                g.kind("Sparse infill", "FILL");
                g.infill(cx, cy, radius - WIDTH * 2.0, layer, 2.5, 6000);
            }
        }
        // After the first layer of one object we know the bytes per
        // object-layer and can size the grid for the requested file.
        if !estimate_done {
            estimate_done = true;
            let per_layer = (g.out.len() as f64 * 0.6).max(1.0);
            let want = target_mb.unwrap() * 1024.0 * 1024.0 / (per_layer * layers as f64);
            let count = (want.ceil() as usize).max(1);
            let side = (count as f32).sqrt().ceil() as usize;
            objects.clear();
            'grid: for row in 0..side {
                for col in 0..side {
                    if objects.len() == count {
                        break 'grid;
                    }
                    objects.push((60.0 + col as f32 * pitch, 60.0 + row as f32 * pitch));
                }
            }
            // The first object already has its first layer; print the rest.
            let rest: Vec<(f32, f32)> = objects.iter().copied().skip(1).collect();
            for (cx, cy) in rest {
                g.kind("Outer wall", "WALL-OUTER");
                g.ring(cx, cy, radius - WIDTH / 2.0, 1800);
                g.kind("Inner wall", "WALL-INNER");
                g.ring(cx, cy, radius - WIDTH * 1.5, 3600);
                g.kind("Bottom surface", "SKIN");
                g.infill(cx, cy, radius - WIDTH * 2.0, layer, WIDTH, 2400);
            }
        }
        written += g.out.len() as u64;
        file.write_all(g.out.as_bytes()).expect("write");
        g.out.clear();
        layer += 1;
    }

    match style {
        Style::Orca | Style::Arcs => {
            g.out.push_str("G1 E-0.8 F2100\nEND_PRINT\n");
            g.out.push_str(
                "; filament_diameter = 1.75\n; filament_density = 1.27\n; filament_cost = 22\n",
            );
            g.out
                .push_str("; printable_area = 0x0,350x0,350x350,0x350\n; gcode_flavor = klipper\n");
            g.out
                .push_str("; estimated printing time (normal mode) = 12m 34s\n");
        }
        Style::Cura => g
            .out
            .push_str("M107\nM104 S0\nM140 S0\nM84\n;End of Gcode\n"),
        Style::Plain => g.out.push_str("M107\nM104 S0\nM140 S0\nM84\n"),
    }
    written += g.out.len() as u64;
    file.write_all(g.out.as_bytes()).expect("write");
    file.flush().expect("flush");
    eprintln!(
        "{}: {:.1} MB, {} object(s), {layers} layers",
        args[2],
        written as f64 / 1048576.0,
        objects.len()
    );
}
