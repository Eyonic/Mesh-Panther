// Translated to Rust from OrcaSlicer (src/libslic3r/Arachne/BeadingStrategy),
// which took it from PrusaSlicer, which took it from CuraEngine.
// Copyright (c) 2022 Ultimaker B.V.; Prusa Research; the OrcaSlicer authors.
// Licensed under the GNU Affero General Public License, version 3.

//! How a given thickness of the part is covered by lines ("beads") side
//! by side: how many, how wide each, and where each one's middle lies.

use super::{scaled, Coord};

/// The lines across one thickness of the part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beading {
    pub total_thickness: Coord,
    /// The width of each line, from the outline inward.
    pub bead_widths: Vec<Coord>,
    /// How far the middle of each line lies from the outline.
    pub toolpath_locations: Vec<Coord>,
    /// What no line covers.
    pub left_over: Coord,
}

/// What every strategy carries (the same through a whole chain).
#[derive(Clone, Copy, Debug)]
pub struct Base {
    /// The usual width of a line.
    pub optimal_width: Coord,
    /// When a middle line is split in two, as a part of the usual width.
    pub wall_split_middle_threshold: f64,
    /// When a middle line is added between an even number of lines.
    pub wall_add_middle_threshold: f64,
    /// Over what length the number of lines changes.
    pub default_transition_length: Coord,
    /// Outline corners sharper than this get no change-over.
    pub transitioning_angle: f64,
}

/// A way of covering a thickness with lines; the later ones each wrap
/// another and change part of what it does.
#[derive(Clone, Debug)]
pub enum Strategy {
    /// The number of lines that keeps them nearest their usual width,
    /// the difference spread over the lines round the middle.
    Distributed { base: Base, one_over_distribution_radius_squared: f32 },
    /// The outermost lines keep a width of their own.
    Redistribute { base: Base, parent: Box<Strategy>, optimal_width_outer: Coord, minimum_variable_line_ratio: f64 },
    /// What is too thin for a line still gets one of a least width.
    Widening { base: Base, parent: Box<Strategy>, min_input_width: Coord, min_output_width: Coord },
    /// The outermost line a little further in.
    OuterWallInset { base: Base, parent: Box<Strategy>, outer_wall_offset: Coord },
    /// Never more lines than asked; the room left is marked by lines of
    /// no width.
    Limited { base: Base, parent: Box<Strategy>, max_bead_count: Coord },
}

impl Strategy {
    pub fn base(&self) -> &Base {
        match self {
            Strategy::Distributed { base, .. } | Strategy::Redistribute { base, .. } | Strategy::Widening { base, .. } | Strategy::OuterWallInset { base, .. } | Strategy::Limited { base, .. } => base,
        }
    }

    pub fn split_middle_threshold(&self) -> f64 {
        self.base().wall_split_middle_threshold
    }

    pub fn transitioning_angle(&self) -> f64 {
        self.base().transitioning_angle
    }

    pub fn distributed(optimal_width: Coord, default_transition_length: Coord, transitioning_angle: f64, wall_split_middle_threshold: f64, wall_add_middle_threshold: f64, distribution_radius: i32) -> Strategy {
        let one_over_distribution_radius_squared = if distribution_radius >= 2 { 1.0f32 / (distribution_radius - 1) as f32 * 1.0f32 / (distribution_radius - 1) as f32 } else { 1.0 };
        Strategy::Distributed { base: Base { optimal_width, wall_split_middle_threshold, wall_add_middle_threshold, default_transition_length, transitioning_angle }, one_over_distribution_radius_squared }
    }

    /// The lines with which to cover a thickness, given how many.
    pub fn compute(&self, thickness: Coord, bead_count: Coord) -> Beading {
        match self {
            Strategy::Distributed { base, one_over_distribution_radius_squared } => {
                let mut ret = Beading { total_thickness: thickness, ..Beading::default() };
                let optimal_width = base.optimal_width;
                if bead_count > 2 {
                    let to_be_divided = thickness - bead_count * optimal_width;
                    let middle = (bead_count - 1) as f32 / 2.0;
                    let weights: Vec<f32> = (0..bead_count)
                        .map(|bead_idx| {
                            let dev_from_middle = bead_idx as f32 - middle;
                            (1.0f32 - one_over_distribution_radius_squared * dev_from_middle * dev_from_middle).max(0.0)
                        })
                        .collect();
                    let total_weight: f32 = weights.iter().sum();
                    let mut accumulated_width: Coord = 0;
                    for bead_idx in 0..bead_count {
                        let weight_fraction = weights[bead_idx as usize] / total_weight;
                        let splitup_left_over_weight = (to_be_divided as f32 * weight_fraction) as Coord;
                        let width = if bead_idx == bead_count - 1 { thickness - accumulated_width } else { optimal_width + splitup_left_over_weight };
                        if bead_idx == 0 {
                            ret.toolpath_locations.push(width / 2);
                        } else {
                            let at = ret.toolpath_locations[ret.toolpath_locations.len() - 1] + (ret.bead_widths[ret.bead_widths.len() - 1] + width) / 2;
                            ret.toolpath_locations.push(at);
                        }
                        ret.bead_widths.push(width);
                        accumulated_width += width;
                    }
                    ret.left_over = 0;
                } else if bead_count == 2 {
                    let outer_width = thickness / 2;
                    ret.bead_widths = vec![outer_width, outer_width];
                    ret.toolpath_locations = vec![outer_width / 2, thickness - outer_width / 2];
                    ret.left_over = 0;
                } else if bead_count == 1 {
                    ret.bead_widths.push(thickness);
                    ret.toolpath_locations.push(thickness / 2);
                    ret.left_over = 0;
                } else {
                    ret.left_over = thickness;
                }
                ret
            }
            Strategy::Redistribute { parent, optimal_width_outer, minimum_variable_line_ratio, .. } => {
                let mut ret = Beading::default();
                if bead_count == 0 || (thickness as f64) < minimum_variable_line_ratio * *optimal_width_outer as f64 {
                    ret.left_over = thickness;
                    ret.total_thickness = thickness;
                    return ret;
                }
                let inner_bead_count = bead_count - 2;
                let inner_thickness = thickness - 2 * optimal_width_outer;
                if inner_bead_count > 0 && inner_thickness > 0 {
                    ret = parent.compute(inner_thickness, inner_bead_count);
                    for toolpath_location in &mut ret.toolpath_locations {
                        *toolpath_location += optimal_width_outer;
                    }
                }
                let actual_outer_thickness = if bead_count > 2 { (thickness / 2).min(*optimal_width_outer) } else { thickness / bead_count };
                ret.bead_widths.insert(0, actual_outer_thickness);
                ret.toolpath_locations.insert(0, actual_outer_thickness / 2);
                if bead_count > 1 {
                    ret.bead_widths.push(actual_outer_thickness);
                    ret.toolpath_locations.push(thickness - actual_outer_thickness / 2);
                }
                ret.total_thickness = thickness;
                ret.left_over = thickness - ret.bead_widths.iter().sum::<Coord>();
                ret
            }
            Strategy::Widening { parent, min_input_width, min_output_width, .. } => {
                if bead_count <= 1 && thickness < self.transition_thickness(1) {
                    let mut ret = Beading { total_thickness: thickness, ..Beading::default() };
                    if thickness >= *min_input_width {
                        ret.bead_widths.push(thickness.max(*min_output_width));
                        ret.toolpath_locations.push(thickness / 2);
                        ret.left_over = 0;
                    } else {
                        ret.left_over = thickness;
                    }
                    ret
                } else {
                    parent.compute(thickness, bead_count)
                }
            }
            Strategy::OuterWallInset { parent, outer_wall_offset, .. } => {
                let mut ret = parent.compute(thickness, bead_count);
                let bead_count = ret.bead_widths.iter().filter(|width| **width > 0).count();
                if bead_count < 2 {
                    return ret;
                }
                ret.toolpath_locations[0] = (ret.toolpath_locations[0] + outer_wall_offset).min(thickness / 2);
                ret
            }
            Strategy::Limited { parent, max_bead_count, .. } => {
                let max_bead_count = *max_bead_count;
                let half = (max_bead_count / 2) as usize;
                if bead_count <= max_bead_count {
                    let mut ret = parent.compute(thickness, bead_count);
                    let bead_count = ret.toolpath_locations.len() as Coord;
                    if bead_count % 2 == 0 && bead_count == max_bead_count && half >= 1 {
                        let innermost_toolpath_location = ret.toolpath_locations[half - 1];
                        let innermost_toolpath_width = ret.bead_widths[half - 1];
                        ret.toolpath_locations.insert(half, innermost_toolpath_location + innermost_toolpath_width / 2);
                        ret.bead_widths.insert(half, 0);
                    }
                    return ret;
                }
                // (One more than allowed: the allowed ones at their usual
                // width, the rest left over.)
                let optimal_thickness = parent.optimal_thickness(max_bead_count);
                let mut ret = parent.compute(optimal_thickness, max_bead_count);
                let bead_count = ret.toolpath_locations.len();
                ret.left_over += thickness - ret.total_thickness;
                ret.total_thickness = thickness;
                if bead_count == 0 || half == 0 {
                    return ret;
                }
                if bead_count % 2 == 1 {
                    ret.toolpath_locations[bead_count / 2] = thickness / 2;
                    ret.bead_widths[bead_count / 2] = thickness - optimal_thickness;
                }
                for bead_idx in 0..(bead_count + 1) / 2 {
                    ret.toolpath_locations[bead_count - 1 - bead_idx] = thickness - ret.toolpath_locations[bead_idx];
                }
                // Lines of no width mark where the walls end.
                let innermost_toolpath_location = ret.toolpath_locations[half - 1];
                let innermost_toolpath_width = ret.bead_widths[half - 1];
                ret.toolpath_locations.insert(half, innermost_toolpath_location + innermost_toolpath_width / 2);
                ret.bead_widths.insert(half, 0);
                let opposite_bead = bead_count - (half - 1);
                let innermost_toolpath_location = ret.toolpath_locations[opposite_bead];
                let innermost_toolpath_width = ret.bead_widths[opposite_bead];
                ret.toolpath_locations.insert(opposite_bead, innermost_toolpath_location - innermost_toolpath_width / 2);
                ret.bead_widths.insert(opposite_bead, 0);
                ret
            }
        }
    }

    /// The thickness that suits a number of lines best.
    pub fn optimal_thickness(&self, bead_count: Coord) -> Coord {
        match self {
            Strategy::Distributed { base, .. } => base.optimal_width * bead_count,
            Strategy::Redistribute { parent, optimal_width_outer, .. } => {
                let inner_bead_count = (bead_count - 2).max(0);
                let outer_bead_count = bead_count - inner_bead_count;
                parent.optimal_thickness(inner_bead_count) + optimal_width_outer * outer_bead_count
            }
            Strategy::Widening { parent, .. } | Strategy::OuterWallInset { parent, .. } => parent.optimal_thickness(bead_count),
            Strategy::Limited { parent, max_bead_count, .. } => {
                if bead_count <= *max_bead_count {
                    parent.optimal_thickness(bead_count)
                } else {
                    scaled(1000.0)
                }
            }
        }
    }

    /// The thickness at which the best number of lines goes from
    /// `lower_bead_count` to one more.
    pub fn transition_thickness(&self, lower_bead_count: Coord) -> Coord {
        match self {
            Strategy::Distributed { base, .. } => {
                let lower_ideal_width = self.optimal_thickness(lower_bead_count);
                let higher_ideal_width = self.optimal_thickness(lower_bead_count + 1);
                let threshold = if lower_bead_count % 2 == 1 { base.wall_split_middle_threshold } else { base.wall_add_middle_threshold };
                (lower_ideal_width as f64 + threshold * (higher_ideal_width - lower_ideal_width) as f64) as Coord
            }
            Strategy::Redistribute { parent, optimal_width_outer, minimum_variable_line_ratio, .. } => match lower_bead_count {
                0 => (minimum_variable_line_ratio * *optimal_width_outer as f64) as Coord,
                1 => ((1.0 + parent.split_middle_threshold()) * *optimal_width_outer as f64) as Coord,
                _ => parent.transition_thickness(lower_bead_count - 2) + 2 * optimal_width_outer,
            },
            Strategy::Widening { parent, min_input_width, .. } => {
                if lower_bead_count == 0 {
                    *min_input_width
                } else {
                    parent.transition_thickness(lower_bead_count)
                }
            }
            Strategy::OuterWallInset { parent, .. } => parent.transition_thickness(lower_bead_count),
            Strategy::Limited { parent, max_bead_count, .. } => {
                if lower_bead_count < *max_bead_count {
                    parent.transition_thickness(lower_bead_count)
                } else if lower_bead_count == *max_bead_count {
                    parent.optimal_thickness(lower_bead_count + 1) - scaled(0.01)
                } else {
                    scaled(900.0)
                }
            }
        }
    }

    /// How many lines suit a thickness best.
    pub fn optimal_bead_count(&self, thickness: Coord) -> Coord {
        match self {
            Strategy::Distributed { base, .. } => {
                let naive_count = thickness / base.optimal_width;
                let remainder = thickness - naive_count * base.optimal_width;
                let minimum_line_width = (base.optimal_width as f64 * if naive_count % 2 == 1 { base.wall_split_middle_threshold } else { base.wall_add_middle_threshold }) as Coord;
                naive_count + (remainder >= minimum_line_width) as Coord
            }
            Strategy::Redistribute { parent, optimal_width_outer, minimum_variable_line_ratio, .. } => {
                if (thickness as f64) < minimum_variable_line_ratio * *optimal_width_outer as f64 {
                    return 0;
                }
                if thickness <= 2 * optimal_width_outer {
                    return if thickness as f64 > (1.0 + parent.split_middle_threshold()) * *optimal_width_outer as f64 { 2 } else { 1 };
                }
                parent.optimal_bead_count(thickness - 2 * optimal_width_outer) + 2
            }
            Strategy::Widening { parent, min_input_width, .. } => {
                if thickness < *min_input_width {
                    return 0;
                }
                parent.optimal_bead_count(thickness).max(1)
            }
            Strategy::OuterWallInset { parent, .. } => parent.optimal_bead_count(thickness),
            Strategy::Limited { parent, max_bead_count, .. } => {
                let parent_bead_count = parent.optimal_bead_count(thickness);
                if parent_bead_count <= *max_bead_count {
                    parent_bead_count
                } else if parent_bead_count == max_bead_count + 1 {
                    if thickness < parent.optimal_thickness(max_bead_count + 1) - scaled(0.01) {
                        *max_bead_count
                    } else {
                        max_bead_count + 1
                    }
                } else {
                    max_bead_count + 1
                }
            }
        }
    }

    /// Over what length along the skeleton the number of lines changes.
    pub fn transitioning_length(&self, lower_bead_count: Coord) -> Coord {
        match self {
            Strategy::Distributed { base, .. } => {
                if lower_bead_count == 0 {
                    scaled(0.01)
                } else {
                    base.default_transition_length
                }
            }
            Strategy::Redistribute { parent, .. } | Strategy::Widening { parent, .. } | Strategy::OuterWallInset { parent, .. } | Strategy::Limited { parent, .. } => parent.transitioning_length(lower_bead_count),
        }
    }

    /// Which part of that length lies before the point where the plain
    /// number of lines jumps.
    pub fn transition_anchor_pos(&self, lower_bead_count: Coord) -> f32 {
        match self {
            Strategy::Distributed { .. } | Strategy::OuterWallInset { .. } => {
                let lower_optimum = self.optimal_thickness(lower_bead_count);
                let transition_point = self.transition_thickness(lower_bead_count);
                let upper_optimum = self.optimal_thickness(lower_bead_count + 1);
                1.0 - (transition_point - lower_optimum) as f32 / (upper_optimum - lower_optimum) as f32
            }
            Strategy::Redistribute { parent, .. } | Strategy::Widening { parent, .. } | Strategy::Limited { parent, .. } => parent.transition_anchor_pos(lower_bead_count),
        }
    }

    /// Thicknesses within one number of lines at which the widths bend.
    /// (None: the outermost strategy of the chain gives none.)
    pub fn nonlinear_thicknesses(&self, lower_bead_count: Coord) -> Vec<Coord> {
        match self {
            Strategy::Widening { parent, min_output_width, .. } => {
                let mut ret = vec![*min_output_width];
                ret.extend(parent.nonlinear_thicknesses(lower_bead_count));
                ret
            }
            _ => Vec::new(),
        }
    }
}

/// The chain of strategies as the slicer uses it.
#[allow(clippy::too_many_arguments)]
pub fn make_strategy(
    preferred_bead_width_outer: Coord,
    preferred_bead_width_inner: Coord,
    preferred_transition_length: Coord,
    transitioning_angle: f64,
    print_thin_walls: bool,
    min_bead_width: Coord,
    min_feature_size: Coord,
    wall_split_middle_threshold: f64,
    wall_add_middle_threshold: f64,
    max_bead_count: Coord,
    outer_wall_offset: Coord,
    inward_distributed_center_wall_count: i32,
    minimum_variable_line_ratio: f64,
) -> Strategy {
    let optimal_width = if max_bead_count <= 2 { preferred_bead_width_outer } else { preferred_bead_width_inner };
    let mut ret = Strategy::distributed(optimal_width, preferred_transition_length, transitioning_angle, wall_split_middle_threshold, wall_add_middle_threshold, inward_distributed_center_wall_count);
    let base = *ret.base();
    ret = Strategy::Redistribute { base, parent: Box::new(ret), optimal_width_outer: preferred_bead_width_outer, minimum_variable_line_ratio };
    if print_thin_walls {
        ret = Strategy::Widening { base, parent: Box::new(ret), min_input_width: min_feature_size, min_output_width: min_bead_width };
    }
    if outer_wall_offset != 0 {
        ret = Strategy::OuterWallInset { base, parent: Box::new(ret), outer_wall_offset };
    }
    Strategy::Limited { base, parent: Box::new(ret), max_bead_count }
}
