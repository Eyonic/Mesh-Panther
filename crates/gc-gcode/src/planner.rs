//! Print-time estimate with acceleration, modelled on Klipper's planner:
//! every move is a trapezoid (accelerate, cruise, decelerate) and the speed
//! carried through a corner is limited by the square-corner velocity.

use crate::{Kind, Print};

pub(crate) struct Settings {
    pub accel: f32,
    pub square_corner_velocity: f32,
    /// `(first move, accel, square_corner_velocity)` as set by the file.
    pub changes: Vec<(u32, f32, f32)>,
}

pub(crate) const DEFAULT_ACCEL: f32 = 3000.0;
pub(crate) const DEFAULT_SCV: f32 = 5.0;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            accel: DEFAULT_ACCEL,
            square_corner_velocity: DEFAULT_SCV,
            changes: Vec::new(),
        }
    }
}

pub(crate) fn move_times(print: &Print, settings: &Settings) -> Vec<f32> {
    let n = print.moves.len();
    let mut times = vec![0.0f32; n];
    if n == 0 {
        return times;
    }

    // Per move: length, acceleration, and the squared speed limit at its start.
    let mut dist = vec![0.0f32; n];
    let mut accel = vec![DEFAULT_ACCEL; n];
    let mut entry2 = vec![0.0f32; n];

    let mut a = DEFAULT_ACCEL;
    let mut scv = DEFAULT_SCV;
    let mut change = settings.changes.iter().peekable();
    let mut prev_pos = print.start;
    let mut prev_dir: Option<[f32; 3]> = None;
    let mut prev_feed = 0.0f32;

    for i in 0..n {
        while let Some(&&(at, na, nscv)) = change.peek() {
            if at as usize <= i {
                a = na;
                scv = nscv;
                change.next();
            } else {
                break;
            }
        }
        let m = &print.moves[i];
        accel[i] = a;
        let d = [m.x - prev_pos[0], m.y - prev_pos[1], m.z - prev_pos[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        prev_pos = m.pos();
        if matches!(m.kind, Kind::Retract | Kind::Unretract) || len < 1e-6 {
            // Filament-only moves stop the toolhead.
            dist[i] = m.e.abs();
            entry2[i] = 0.0;
            prev_dir = None;
            continue;
        }
        dist[i] = len;
        let dir = [d[0] / len, d[1] / len, d[2] / len];
        entry2[i] = match prev_dir {
            None => 0.0,
            Some(p) => {
                let limit = m.feed.min(prev_feed);
                junction_speed2(p, dir, a, scv).min(limit * limit)
            }
        };
        prev_dir = Some(dir);
        prev_feed = m.feed;
    }

    // Backward pass: a move must be able to brake to the next move's entry speed.
    let mut next_entry2 = 0.0f32;
    for i in (0..n).rev() {
        let reachable = next_entry2 + 2.0 * accel[i] * dist[i];
        entry2[i] = entry2[i].min(reachable);
        next_entry2 = entry2[i];
    }
    // Forward pass: and it cannot leave faster than it can accelerate to.
    let mut v0_2 = 0.0f32;
    for i in 0..n {
        let m = &print.moves[i];
        let d = dist[i];
        let a = accel[i];
        let feed = m.feed.max(0.01);
        v0_2 = v0_2.min(entry2[i]);
        if d < 1e-6 {
            times[i] = 0.0;
            v0_2 = 0.0;
            continue;
        }
        if matches!(m.kind, Kind::Retract | Kind::Unretract) {
            times[i] = d / feed;
            v0_2 = 0.0;
            continue;
        }
        let next2 = if i + 1 < n { entry2[i + 1] } else { 0.0 };
        let v1_2 = next2.min(v0_2 + 2.0 * a * d);
        let cruise2 = (feed * feed).min((2.0 * a * d + v0_2 + v1_2) * 0.5);
        let cruise2 = cruise2.max(v0_2).max(v1_2);
        let (v0, v1, vc) = (v0_2.sqrt(), v1_2.sqrt(), cruise2.sqrt());
        let accel_d = (cruise2 - v0_2) / (2.0 * a);
        let decel_d = (cruise2 - v1_2) / (2.0 * a);
        let cruise_d = (d - accel_d - decel_d).max(0.0);
        times[i] = (vc - v0) / a + (vc - v1) / a + cruise_d / vc.max(0.01);
        v0_2 = v1_2;
    }
    times
}

/// Squared speed allowed through the corner between two unit directions
/// (Klipper's junction-deviation formula).
fn junction_speed2(prev: [f32; 3], next: [f32; 3], accel: f32, scv: f32) -> f32 {
    let cos_theta = -(prev[0] * next[0] + prev[1] * next[1] + prev[2] * next[2]);
    if cos_theta > 0.999_999 {
        return 0.0; // full reversal
    }
    if cos_theta < -0.999_999 {
        return f32::MAX; // straight on
    }
    let sin_half = (0.5 * (1.0 - cos_theta)).max(0.0).sqrt();
    let r = sin_half / (1.0 - sin_half);
    let deviation = scv * scv * (std::f32::consts::SQRT_2 - 1.0) / accel;
    r * deviation * accel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_angle_corner_is_taken_at_square_corner_velocity() {
        let v2 = junction_speed2([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 3000.0, 5.0);
        assert!((v2.sqrt() - 5.0).abs() < 0.01, "{}", v2.sqrt());
    }

    #[test]
    fn reversal_stops_and_straight_does_not_limit() {
        assert_eq!(
            junction_speed2([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 3000.0, 5.0),
            0.0
        );
        assert_eq!(
            junction_speed2([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 3000.0, 5.0),
            f32::MAX
        );
    }
}
