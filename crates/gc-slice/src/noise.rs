//! Noise that hangs together from place to place, for a rough skin whose
//! bumps flow on from layer to layer instead of being loose specks.
//! All of it gives a number from -1 to 1 for a place in mm.

/// What kind of roughness a rough skin has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Noise {
    /// Every point loose from the next (the classic fuzzy skin).
    #[default]
    Random,
    /// Flowing waves (Perlin noise).
    Waves,
    /// Rounded bumps with sharp creases between them (billow).
    Bumps,
    /// Sharp ridges with round valleys between them (ridged).
    Ridges,
    /// Flat patches, each a little in or out (Voronoi cells).
    Cells,
}

fn hash(x: i64, y: i64, z: i64) -> u64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 29)
}

fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Perlin's noise: smooth, 0 on every whole number, about -1 to 1.
fn perlin(p: [f64; 3]) -> f64 {
    let cell = p.map(f64::floor);
    let f = [p[0] - cell[0], p[1] - cell[1], p[2] - cell[2]];
    let fade = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let corner = |dx: usize, dy: usize, dz: usize| -> f64 {
        // (One of twelve ways, to the middles of a cube's edges.)
        const WAYS: [[f64; 3]; 12] = [[1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0], [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0]];
        let way = WAYS[(hash(cell[0] as i64 + dx as i64, cell[1] as i64 + dy as i64, cell[2] as i64 + dz as i64) % 12) as usize];
        way[0] * (f[0] - dx as f64) + way[1] * (f[1] - dy as f64) + way[2] * (f[2] - dz as f64)
    };
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let level = |dz: usize| mix(mix(corner(0, 0, dz), corner(1, 0, dz), fade[0]), mix(corner(0, 1, dz), corner(1, 1, dz), fade[0]), fade[1]);
    (mix(level(0), level(1), fade[2]) * 1.6).clamp(-1.0, 1.0)
}

/// The patch a place lies in: the number of the nearest of the points
/// strewn one to a cell.
fn cells(p: [f64; 3]) -> f64 {
    let cell = p.map(|v| v.floor() as i64);
    let (mut least, mut value) = (f64::MAX, 0.0);
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let c = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                let h = hash(c[0], c[1], c[2]);
                let at = [c[0] as f64 + unit(h), c[1] as f64 + unit(hash(c[0] + 7, c[1] + 13, c[2] + 29)), c[2] as f64 + unit(hash(c[0] + 31, c[1] + 3, c[2] + 17))];
                let d = (0..3).map(|k| (at[k] - p[k]).powi(2)).sum::<f64>();
                if d < least {
                    (least, value) = (d, unit(hash(c[0] + 101, c[1] + 103, c[2] + 107)) * 2.0 - 1.0);
                }
            }
        }
    }
    value
}

/// The noise at a place in mm: features `scale` mm big, with `octaves`
/// layers of ever finer detail on top, each `keep` times as strong as
/// the one before.
pub fn at(kind: Noise, p: [f64; 3], scale: f64, octaves: u8, keep: f64) -> f64 {
    let scale = scale.max(0.05);
    let p = p.map(|v| v / scale);
    if kind == Noise::Cells {
        return cells(p);
    }
    let (mut sum, mut all, mut strength, mut fine) = (0.0, 0.0, 1.0, 1.0);
    for octave in 0..octaves.clamp(1, 8) {
        // (Each layer of detail shifted, so they do not all cross 0 at
        // the same places.)
        let q = [p[0] * fine + octave as f64 * 17.3, p[1] * fine + octave as f64 * 31.7, p[2] * fine + octave as f64 * 5.9];
        let n = perlin(q);
        sum += strength
            * match kind {
                Noise::Bumps => n.abs() * 2.0 - 1.0,
                Noise::Ridges => (1.0 - n.abs()).powi(2) * 2.0 - 1.0,
                _ => n,
            };
        all += strength;
        strength *= keep.clamp(0.0, 1.0);
        fine *= 2.0;
    }
    (sum / all).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_hangs_together_and_stays_in_bounds() {
        for kind in [Noise::Waves, Noise::Bumps, Noise::Ridges, Noise::Cells] {
            let (mut least, mut most, mut jump, mut steps) = (f64::MAX, f64::MIN, 0.0f64, 0);
            let mut before = at(kind, [0.0, 3.3, 1.1], 1.0, 4, 0.5);
            for k in 1..4000 {
                let now = at(kind, [k as f64 * 0.01, 3.3 + k as f64 * 0.003, 1.1], 1.0, 4, 0.5);
                (least, most) = (least.min(now), most.max(now));
                if (now - before).abs() > 0.25 {
                    steps += 1;
                }
                jump = jump.max((now - before).abs());
                before = now;
            }
            assert!((-1.0..=1.0).contains(&least) && (-1.0..=1.0).contains(&most) && most - least > 0.8, "{kind:?} {least} {most}");
            // Smooth from point to point; patches step, but seldom.
            if kind == Noise::Cells {
                assert!(steps > 5 && steps < 200, "{steps}");
            } else {
                assert!(jump < 0.25, "{kind:?} {jump}");
            }
            // The same place gives the same number.
            assert_eq!(at(kind, [1.5, 2.5, 3.5], 1.0, 4, 0.5), at(kind, [1.5, 2.5, 3.5], 1.0, 4, 0.5));
        }
    }
}
