//! Meaning of the comments slicers write: line types, layer changes,
//! settings and time estimates.

use crate::Kind;

/// Map a slicer type name (PrusaSlicer, OrcaSlicer, Bambu Studio, Cura,
/// Simplify3D, ideaMaker wording) to a [`Kind`].
pub(crate) fn kind_from_type(name: &[u8]) -> Kind {
    let mut buf = [0u8; 48];
    let n = name.len().min(buf.len());
    for (d, s) in buf.iter_mut().zip(&name[..n]) {
        *d = s.to_ascii_lowercase();
    }
    let s = std::str::from_utf8(&buf[..n]).unwrap_or("").trim();
    let has = |needle: &str| s.contains(needle);

    if has("interface") || has("transition") {
        Kind::SupportInterface
    } else if has("support") {
        Kind::Support
    } else if has("skirt") || has("brim") {
        Kind::Skirt
    } else if has("tower") {
        Kind::PrimeTower
    } else if has("ironing") {
        Kind::Ironing
    } else if has("bridge") {
        Kind::Bridge
    } else if has("gap") || has("thin wall") {
        Kind::GapFill
    } else if has("top") {
        Kind::TopSurface
    } else if has("outer") || has("external") || has("overhang") {
        Kind::OuterWall
    } else if has("inner") || has("perimeter") || has("wall") {
        Kind::InnerWall
    } else if has("solid") || has("skin") || has("bottom surface") {
        Kind::SolidInfill
    } else if has("fill") {
        Kind::Infill
    } else if has("custom") {
        Kind::Custom
    } else {
        Kind::Unknown
    }
}

/// Parse times such as `1d 2h 3m 4s`, `2h 3m`, `45s` into seconds.
pub(crate) fn parse_hms(text: &str) -> Option<f32> {
    let mut total = 0.0f32;
    let mut num = String::new();
    let mut any = false;
    for c in text.chars() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
        } else if !num.is_empty() {
            let v: f32 = num.parse().ok()?;
            num.clear();
            let mult = match c.to_ascii_lowercase() {
                'd' => 86400.0,
                'h' => 3600.0,
                'm' => 60.0,
                's' => 1.0,
                _ => return if any { Some(total) } else { None },
            };
            total += v * mult;
            any = true;
        }
    }
    any.then_some(total)
}

/// Parse a bed outline like `0x0,350x0,350x350,0x350` into
/// `[min_x, min_y, max_x, max_y]`.
pub(crate) fn parse_bed(text: &str) -> Option<[f32; 4]> {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut n = 0;
    for pt in text.split(',') {
        let (x, y) = pt.trim().split_once('x')?;
        let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
        n += 1;
    }
    (n >= 3 && b[2] - b[0] > 1.0 && b[3] - b[1] > 1.0).then_some(b)
}

/// First number in a settings value (`1.75`, `1.75,1.75`, `"1.24"`).
pub(crate) fn first_number(text: &str) -> Option<f32> {
    let t = text.trim().trim_matches('"');
    let end = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(t.len());
    t[..end].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_from_common_slicers() {
        let cases: &[(&str, Kind)] = &[
            ("WALL-OUTER", Kind::OuterWall),
            ("WALL-INNER", Kind::InnerWall),
            ("FILL", Kind::Infill),
            ("SKIN", Kind::SolidInfill),
            ("SUPPORT", Kind::Support),
            ("SUPPORT-INTERFACE", Kind::SupportInterface),
            ("SKIRT", Kind::Skirt),
            ("PRIME-TOWER", Kind::PrimeTower),
            ("External perimeter", Kind::OuterWall),
            ("Perimeter", Kind::InnerWall),
            ("Overhang perimeter", Kind::OuterWall),
            ("Internal infill", Kind::Infill),
            ("Solid infill", Kind::SolidInfill),
            ("Top solid infill", Kind::TopSurface),
            ("Bridge infill", Kind::Bridge),
            ("Gap fill", Kind::GapFill),
            ("Skirt/Brim", Kind::Skirt),
            ("Support material", Kind::Support),
            ("Support material interface", Kind::SupportInterface),
            ("Wipe tower", Kind::PrimeTower),
            ("Outer wall", Kind::OuterWall),
            ("Inner wall", Kind::InnerWall),
            ("Sparse infill", Kind::Infill),
            ("Internal solid infill", Kind::SolidInfill),
            ("Top surface", Kind::TopSurface),
            ("Bottom surface", Kind::SolidInfill),
            ("Ironing", Kind::Ironing),
            ("Custom", Kind::Custom),
            ("something new", Kind::Unknown),
        ];
        for (name, want) in cases {
            assert_eq!(kind_from_type(name.as_bytes()), *want, "{name}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(parse_hms("1h 2m 3s"), Some(3723.0));
        assert_eq!(parse_hms("1d 0h 1m 0s"), Some(86460.0));
        assert_eq!(parse_hms("45s"), Some(45.0));
        assert_eq!(parse_hms("nothing"), None);
    }

    #[test]
    fn bed_outline() {
        assert_eq!(
            parse_bed("0x0,350x0,350x350,0x350"),
            Some([0.0, 0.0, 350.0, 350.0])
        );
        assert_eq!(parse_bed("garbage"), None);
    }
}
