//! A slicer of gcode-cad's own, in Rust: a solid of triangles in, G-code
//! for a Klipper or Marlin printer out.
//!
//! What it does, layer by layer: cut the solid at the middle of the
//! layer, walls along the outline, closed floors and roofs where the part
//! begins or ends above or below, lines of infill in between, and a skirt
//! around the first layer. What it does not do yet is listed in `NOT_YET`.

#[allow(dead_code)]
pub mod arachne;
pub mod arcs;
mod fill;
mod gcode;
mod layers;
pub mod noise;
mod picture;
mod side;
pub mod template;
mod thin;
mod tree;

pub use gcode::write;
pub use side::{best_side_down, flat_sides, hangs_and_rests, laid_on};
pub use layers::{cut, Layer};

/// A point of a layer, in mm.
pub type P = [f64; 2];
/// Closed outlines: of each island its outside first, then its holes.
pub type Shapes = Vec<Vec<Vec<P>>>;

/// What this slicer leaves out for now, in plain words.
pub const NOT_YET: &[&str] = &[
    "more than one material",
];

/// How to print.
/// A ball somewhere in the part inside which it is made differently:
/// more or less infill, another infill shape, more walls. Many of them
/// side by side are a painted patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Its middle, measured like the part's triangles, and how big it is.
    pub at: [f64; 3],
    pub radius: f64,
    /// Infill in percent in there (none: as everywhere).
    pub infill: Option<f64>,
    /// The shape of the infill in there (none: as everywhere).
    pub pattern: Option<Pattern>,
    /// Walls in there, when that is more than everywhere.
    pub walls: Option<usize>,
    /// The seam of a wall that passes through it lies in there.
    pub seam: bool,
    /// Supports in there: never (false) or always under what does not
    /// rest on the layer below (true). None: as everywhere.
    pub supports: Option<bool>,
    /// The skin of the part is rough in there.
    pub rough: bool,
    /// Where it reaches the bed, a pad lies on the bed against the part:
    /// a corner that would curl up is held down there.
    pub pad: bool,
    /// Not a ball but a box at every height, this far each way from
    /// `at` along x and y: one whole part among others on the bed.
    pub flat: Option<[f64; 2]>,
    /// Such a box only between these two heights above the bed.
    pub between: Option<[f64; 2]>,
    /// Not a ball or a box but a solid of its own, measured like the
    /// part's triangles: where it runs through the part.
    pub body: Vec<Triangle>,
    /// That solid is taken out of the part: a hole in its shape.
    pub away: bool,
}

impl Default for Spot {
    fn default() -> Self {
        Spot { at: [0.0; 3], radius: 0.0, infill: None, pattern: None, walls: None, seam: false, supports: None, rough: false, pad: false, flat: None, between: None, body: Vec::new(), away: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Layer height in mm, and that of the first layer.
    pub layer: f64,
    pub first_layer: f64,
    /// How wide the lines of the first layer are, in mm (0: as wide as
    /// the others). Wider lines hold on to the bed better.
    pub first_width: f64,
    /// Width of a printed line in mm.
    pub width: f64,
    pub filament: f64,
    /// How many walls, closed layers on top and below.
    pub walls: usize,
    pub top: usize,
    pub bottom: usize,
    /// Infill in percent.
    pub infill: f64,
    /// A room of infill smaller than this many mm² is closed instead.
    pub solid_below: f64,
    pub pattern: Pattern,
    /// All of the infill only in the few mm under a roof; half of it
    /// under that, and a quarter deeper down. Saves plastic and time in
    /// tall parts.
    pub infill_thins: bool,
    /// The same, and close to every other surface as well: all of the
    /// infill near the walls and above a floor too, less of it only deep
    /// inside. As strong as full infill where the load is, for less
    /// plastic.
    pub infill_adaptive: bool,
    /// Infill only where it holds a roof up: all of it right under the
    /// roof, and going down ever less of it, in towards the walls like a
    /// vault, each layer resting on the one below. Deeper than that the
    /// part is hollow. The least plastic of all; not for parts that must
    /// take a load.
    pub infill_vault: bool,
    /// The wall that shows begins and ends on a slope, so its seam is a
    /// long thin overlap and no bump.
    pub scarf: bool,
    /// No slanted seam where the seam lies in a corner sharper than
    /// this many degrees (180 is straight on; 0: slanted everywhere).
    /// A corner hides a plain seam better than a slanted one.
    pub scarf_not_sharper: f64,
    /// The part comes out exactly as tall as it is drawn: what its
    /// height is off from a whole number of layers is spread over the
    /// last few layers.
    pub exact_height: bool,
    /// Round stretches are written as arcs (`G2`/`G3`) instead of many
    /// short lines. The printer must know arcs (Klipper: `[gcode_arcs]`).
    pub arcs: bool,
    /// Where a narrow hole stands on a wide one (a sunk hole for a
    /// screw head, printed with the head's side down), the first layer
    /// over the wide hole is laid right across it as a thin skin, to be
    /// poked through afterwards: its ring would otherwise hang in the
    /// air round the narrow hole.
    pub hole_skin: bool,
    /// The other way for such a hole: the first layer over the wide hole
    /// leaves a slot as wide as the narrow hole, the next a square, each
    /// laid as bridges; the hole stays open and nothing is poked through.
    pub hole_bridges: bool,
    /// Closed lines behind every sloping wall, wherever the walls of the
    /// layers above or below step aside of this layer's (OrcaSlicer's
    /// "ensure vertical shell thickness: all"). Without it only what has
    /// air over or under it within a roof's thickness is closed: less
    /// plastic and fewer stops, the skin still as thick as a roof.
    pub slope_rings: bool,
    /// From one line of infill to the next inside the same room, the
    /// plastic is not pulled back, on every layer (what oozes there is
    /// inside the part and not seen).
    pub infill_no_retract: bool,
    /// Loose ends of infill are joined along the wall when the next one
    /// is no further than this many mm along it (0: not at all).
    pub infill_link: f64,
    pub skirt: bool,
    /// How far the skirt lies from the part, in mm.
    pub skirt_distance: f64,
    /// On how many layers the skirt is drawn.
    pub skirt_layers: usize,
    /// The skirt takes at least this many mm of filament, in more loops
    /// if one is too short: enough to get the plastic flowing.
    pub skirt_min: f64,
    /// Where the wall that shows begins: at the back (one neat line up
    /// the part), or at the corner nearest to where the nozzle is (less
    /// moving about).
    pub seam_nearest: bool,
    /// The side of the part the seam is put on, as a way to look along
    /// the bed (none: the back, `[0, 1]`).
    pub seam_side: Option<P>,
    /// The seam of every layer somewhere else: no line up the part, but
    /// dots all over it.
    pub seam_random: bool,
    /// A brim this many mm wide around the first layer (0: none).
    pub brim: f64,
    /// A slit this wide between the brim and the part, so it breaks off
    /// clean (0: against the part).
    pub brim_gap: f64,
    /// Where the brim lies: 0 round the outside of the part, 1 only
    /// inside its holes, 2 both.
    pub brim_where: u8,
    /// How much wider than the part the raft is all round, in mm (under
    /// 0: 1.5).
    pub raft_wider: f64,
    /// The plastic is pulled back at every change of layer, also when
    /// the next layer begins where the last one stopped.
    pub retract_layer_change: bool,
    /// Supports under what hangs in the air.
    pub supports: bool,
    /// Supports as trees: a thin plate under what hangs, on trunks that
    /// lean together and keep off the part.
    pub tree_supports: bool,
    /// How far a bridge may reach from side to side without supports
    /// under it, in mm.
    pub bridge_span: f64,
    /// A slope flatter than this many degrees (from lying level) gets
    /// supports under it.
    pub support_angle: f64,
    /// The gap between the lines of a support, in mm, and between those
    /// of the close layers where it meets the part.
    pub support_spacing: f64,
    pub support_roof_spacing: f64,
    /// How many close layers a support has where it meets the part.
    pub support_roof_layers: usize,
    /// How far supports stay from the side of the part, in mm.
    pub support_gap: f64,
    /// How many layers of air lie between a support and what it carries
    /// (1 holds the underside best, 2 or 3 comes off easier).
    pub support_air: usize,
    /// A raft: this many throwaway layers under the part (0: none).
    pub raft_layers: usize,
    /// The air between the raft and the part, in mm.
    pub raft_gap: f64,
    /// The hole of the nozzle in mm.
    pub nozzle_hole: f64,
    /// Speed over open air in mm/s.
    pub bridge_speed: f64,
    /// The top is gone over once more with a hot nozzle and a trickle of
    /// plastic, to make it smooth.
    /// The wall that shows stops this many mm short of its own beginning,
    /// so the two ends do not pile up into a bump (0: closes fully).
    pub seam_gap: f64,
    /// Layers of another height between two heights above the bed:
    /// from, to, and the layer height there.
    pub layer_between: Option<([f64; 2], f64)>,
    /// Layer heights set by hand: points of (height above the bed, layer
    /// height there), lowest first. Between two points the layer height
    /// changes evenly; under the first and over the last it stays as at
    /// that point. Empty: no such curve.
    pub layer_curve: Vec<(f64, f64)>,
    /// The top that shows filled with rings that follow its edge,
    /// instead of straight lines.
    pub top_rings: bool,
    /// And the underside on the bed.
    pub bottom_rings: bool,
    /// Rough skin also inside holes.
    pub fuzzy_holes: bool,
    /// When the wall that shows has gone round, the nozzle steps a
    /// little inward before it leaves, so the last drop lands inside.
    pub seam_tuck: bool,
    /// The wall that shows also goes slower where the layer under it
    /// hung out: such an edge curls up, and a fast nozzle knocks into it.
    pub curl_slow: bool,
    pub iron: bool,
    /// Its lines this far apart, with this share of a line's plastic,
    /// at this speed (0: that of the wall that shows).
    pub iron_spacing: f64,
    pub iron_flow: f64,
    pub iron_speed: f64,
    /// Thin layers where the outside slopes, thick ones where it stands
    /// upright (between half and 1.4 times the layer height).
    pub adaptive: bool,
    /// A layer takes at least this many seconds, so it can cool before
    /// the next one comes: small layers are printed slower.
    pub layer_seconds: f64,
    /// Speeds in mm/s.
    pub wall_speed: f64,
    pub outer_wall_speed: f64,
    pub infill_speed: f64,
    /// Closed layers inside, supports, thin lines and small rounds of
    /// wall (under 13 mm across), in mm/s; 0: as the kind they are most
    /// like.
    pub solid_speed: f64,
    pub support_speed: f64,
    /// Where a support touches the part: its speed (0: as the rest of
    /// the support) and its fan (0 to 1; under 0: as the layer).
    pub support_face_speed: f64,
    pub fan_face: f64,
    /// How close the lines of a bridge lie (1: side by side; less:
    /// apart, so air gets between them).
    pub bridge_density: f64,
    /// The inner walls begin a little further along than the wall
    /// before them: their seams do not lie in one line through the wall.
    pub seam_stagger: bool,
    /// One wall more on every other layer: the infill grips the walls
    /// better.
    pub alternate_wall: bool,
    pub thin_speed: f64,
    pub small_speed: f64,
    /// The top that shows, in mm/s.
    pub top_speed: f64,
    pub first_speed: f64,
    /// Over this many layers the speed climbs from that of the first
    /// layer to the full speed (0 or 1: full from the second layer).
    pub slow_layers: usize,
    /// The first layer is made this much smaller all round, in mm: it
    /// is squashed onto the bed and would stand out otherwise.
    pub first_shrink: f64,
    pub travel_speed: f64,
    /// How fast the printer speeds up and slows down, in mm/s² (0: not
    /// counted): only for working out how long the print takes.
    pub accel: f64,
    /// The most plastic the hot end melts, in mm³ a second (0: no
    /// limit): lines that would take more are printed slower.
    pub most_flow: f64,
    /// Retraction in mm and mm/s.
    pub retract: f64,
    pub retract_speed: f64,
    /// A hop shorter than this many mm is made without pulling back.
    pub retract_least: f64,
    /// How fast the plastic is pushed back after a hop (0: as fast as
    /// it was pulled), and how many mm more than was pulled.
    pub retract_back_speed: f64,
    pub retract_extra: f64,
    /// While the plastic is pulled back the nozzle goes back over the
    /// line it just printed, so the last drop is wiped off there and not
    /// left as a blob.
    pub wipe: bool,
    /// Temperatures in degrees.
    pub nozzle: f64,
    pub bed: f64,
    /// The nozzle during the first layer, in degrees (0: as all others).
    pub first_nozzle: f64,
    /// How hard the fan blows (0 to 1), and from which layer on (0 is
    /// the first).
    pub fan: f64,
    pub fan_from: usize,
    /// The fan on layers that take long: it blows `fan_least` (0 to 1)
    /// where a layer takes `fan_seconds` or more, `fan` where it must be
    /// slowed to cool, and in between in between. (0: always `fan`.)
    pub fan_least: f64,
    /// How hard it blows on a bridge and on a wall that hangs far out,
    /// when that is harder than the layer asks (0: no harder).
    pub fan_hang: f64,
    pub fan_seconds: f64,
    /// A bridge gets this much of its plastic (1 = as worked out).
    pub bridge_flow: f64,
    /// A small layer is slowed down to cool, but never under this speed
    /// in mm/s.
    pub slowest: f64,
    /// A rough skin: the wall that shows wobbles in and out by this many
    /// mm in all (0: smooth), with a point every `fuzzy_step` mm. Hides
    /// layer lines and gives grip. Holes stay smooth, so things still fit.
    pub fuzzy: f64,
    pub fuzzy_step: f64,
    /// What kind of roughness: loose specks, or bumps that flow on from
    /// place to place and from layer to layer, `fuzzy_scale` mm big, with
    /// `fuzzy_octaves` layers of finer detail, each `fuzzy_keep` times as
    /// strong as the one before.
    pub fuzzy_noise: noise::Noise,
    pub fuzzy_scale: f64,
    pub fuzzy_octaves: u8,
    pub fuzzy_keep: f64,
    /// Rough on the inner walls too, and on the first layer too.
    pub fuzzy_walls: bool,
    pub fuzzy_first: bool,
    /// More or less plastic than worked out (1 = as worked out).
    pub flow: f64,
    /// A small picture of the part in the file, for the screen of the
    /// printer.
    pub picture: bool,
    /// How far the print is, told to the printer at every layer (M73).
    pub progress: bool,
    /// The speeding up of `accel` is also told to the printer (M204),
    /// and a slower one for bridges (0: the same).
    pub set_accel: bool,
    pub bridge_accel: f64,
    /// The nozzle is lifted this many mm while it goes somewhere with the
    /// plastic pulled back (0: not).
    pub lift: f64,
    /// The lift made while already going, up a slope of this many
    /// degrees, instead of straight up first (0: straight up). No stop
    /// over the wall, so no blob there.
    pub lift_slope: f64,
    /// Supports only where they can stand on the bed, never on the part.
    pub support_bed_only: bool,
    /// A vase: after the closed bottom, one wall that climbs round and
    /// round without ever stopping, so it has no seam.
    pub vase: bool,
    /// Where going straight to the next line would leave the part and
    /// come back in, the nozzle goes along the inside of the wall: no
    /// threads and scars across the outside.
    pub avoid_crossing: bool,
    /// Holes (and every other opening inside the part) are made this
    /// much wider all round, in mm: printed holes come out a little
    /// small, and a screw or a shaft has to fit.
    pub hole_grow: f64,
    /// Small round holes (up to 5 mm across) are made this much wider
    /// all round, in mm, the smallest the most: they print tighter than
    /// drawn. Nothing when `hole_grow` already widens every hole.
    pub small_hole_grow: f64,
    /// A hole that begins in a roof bridged over nothing is closed for
    /// its first two layers, so the bridge is laid whole; the thin skin
    /// is pushed through afterwards.
    pub roof_hole_skin: bool,
    /// Where a layer is the top of the part, only the wall that shows is
    /// printed and the top's lines run right up to it: a top without the
    /// rings of the inner walls in it.
    pub one_top_wall: bool,
    /// Holes for pins in a flat face of the part, to line two pieces up
    /// when gluing them: 1 in its top, 2 in its underside (0: none). In
    /// the middle of every island of that face, two where it is long.
    pub pin_holes: u8,
    /// How wide those holes are and how deep, in mm. 2 mm takes a bit of
    /// 1.75 mm filament as the pin.
    pub pin_hole: [f64; 2],
    /// How wide the wall that shows is laid, and the lines of a top that
    /// shows, in mm (0: as wide as every line). A little narrower gives
    /// truer sizes and a smoother top.
    pub outer_width: f64,
    pub top_width: f64,
    /// And of the lines of infill (0: as every line). A little wider
    /// makes the infill stronger and quicker, with the same plastic.
    pub infill_width: f64,
    /// How far the filling reaches into the walls, as a part of a line's
    /// width (a quarter is usual; more holds better, less shows less
    /// on the outside).
    pub infill_overlap: f64,
    /// The sparse infill of a layer before its walls (the walls then
    /// lean on it; its lines may show through a thin wall).
    pub infill_first: bool,
    /// Tree supports: how far a branch leans (degrees from upright,
    /// usual 40), how far apart branches begin (mm, usual 6), how thick
    /// a branch is at its tip and at most (mm across, usual 2.4 and 8).
    /// 0: the usual.
    pub tree_angle: f64,
    pub tree_apart: f64,
    pub tree_tip: f64,
    pub tree_thick: f64,
    /// The nozzle is lifted for a move only from this height above the
    /// bed, and up to this one (0: all the way up).
    pub lift_above: f64,
    pub lift_below: f64,
    /// A wall that hangs over is laid the other way round on every
    /// other layer: the pull of the cooling plastic then evens out, and
    /// a steep overhang curls less.
    pub overhang_reverse: bool,
    /// Pulling back is left to the printer (G10 and G11), which does it
    /// as its own settings say.
    pub firmware_retract: bool,
    /// How hard the fan blows while the top is gone over once more
    /// (0 to 1; under 0: as on the rest of the layer).
    pub fan_iron: f64,
    /// What is written for a change of filament and for a stop at a
    /// height (empty: M600 and PAUSE).
    pub change_gcode: String,
    pub pause_gcode: String,
    /// The walls are laid the other way round (clockwise round the
    /// outside of the part).
    pub walls_reversed: bool,
    /// A strip between walls that is too thin for a good line of its
    /// own (under half a line) gets none: the walls on both sides are
    /// laid that much wider there, half of the strip each.
    pub even_walls: bool,
    /// The fine settings of those even walls, in mm (0: the usual for
    /// the nozzle): the thinnest line laid (85 % of the nozzle), the
    /// thinnest part that still gets a line (25 %), the length over
    /// which the number of lines changes (the nozzle's width) and how
    /// much a line may be off in width to save such a change (25 %).
    pub wall_thinnest: f64,
    pub wall_least_part: f64,
    pub wall_change_length: f64,
    pub wall_change_slack: f64,
    /// Corners of the outline sharper than this many degrees get no
    /// change in the number of lines (0: 10).
    pub wall_change_angle: f64,
    /// Over how many lines round the middle a difference in width is
    /// spread (0: 1).
    pub wall_spread: usize,
    /// Where a layer sticks out over the one below, two walls more:
    /// rings that each lean on the one before reach further out than
    /// lines of filling laid across the gap.
    pub overhang_walls: bool,
    /// Layers of air under a support that stands on the part itself
    /// (0: it stands right on it).
    pub support_air_below: usize,
    /// Where a support touches the part it is laid in rings that follow
    /// its outline, not in straight lines.
    pub support_roof_rings: bool,
    /// And of the lines of supports (0: as every line).
    pub support_width: f64,
    /// How fast moves without printing speed up, in mm/s2 (0: as the
    /// line before them). Only with `set_accel`.
    pub travel_accel: f64,
    /// How fast the printer takes a corner (Klipper's square corner
    /// velocity, mm/s): on the wall that shows, and on everything else.
    /// Both must be set (0: left as the printer has it).
    pub corner_outer: f64,
    pub corner: f64,
    /// How much plastic the top that shows gets, against other lines
    /// (0 or 1: as much). A little less leaves no ridges.
    pub top_flow: f64,
    /// How fast the filling of the first layer is laid, in mm/s (0: as
    /// everything on the first layer).
    pub first_infill_speed: f64,
    /// Round holes that stand upright are printed as holes with a few
    /// flat sides that just clear the circle (polyholes): the nozzle cuts
    /// the corners of a round hole and leaves it too small, and does not
    /// on flat sides.
    pub polyholes: bool,
    /// The wall that shows is printed before the ones inside it: truer
    /// to size, but worse on overhangs.
    pub outer_first: bool,
    /// The wall that shows between the ones inside it (inner, outer,
    /// inner): true to size and still good on overhangs. Needs three
    /// walls or more.
    pub sandwich: bool,
    /// The whole outline this much bigger all round, in mm (smaller when
    /// negative): for a printer whose parts come out too small or too big.
    pub xy_grow: f64,
    /// The way the infill and the closed layers run, in degrees (every
    /// other layer across it).
    pub fill_angle: f64,
    /// The way the fill runs layer after layer, in degrees, over and over
    /// (empty: `fill_angle`, and across it every other layer). Two or
    /// more different ways, so that lines of one layer cross the next.
    pub fill_angles: Vec<f64>,
    /// A skirt as high as the part: keeps the draught off plastic that
    /// warps.
    pub draft_shield: bool,
    /// The bed, from its lowest corner to its highest (none: not known).
    /// Pads under corners stay on it.
    pub plate: Option<[P; 2]>,
    /// Round pads this many mm across under the sharp corners of the
    /// first layer (0: none): they keep corners from lifting, with far
    /// less to cut off than a brim.
    pub ears: f64,
    /// Roofs and floors at least this thick in mm, in more closed layers
    /// when the layers are thin (0: just the count).
    pub top_thick: f64,
    pub bottom_thick: f64,
    /// How fast the printer speeds up on each kind of line, in mm/s²
    /// (0: as `accel`): the wall that shows, the other walls, infill,
    /// closed layers, the top that shows, the first layer.
    pub accels: [f64; 6],
    /// The parts on the bed when there is more than one: the box round
    /// each (lowest x and y, highest x and y), measured from the middle
    /// of them all. Each is named in the file, so that Klipper can leave
    /// one out that came loose while the others go on (needs
    /// `[exclude_object]` in the printer's settings).
    pub objects: Vec<[f64; 4]>,
    /// How fast the plastic a second may change along a line, in mm³/s²
    /// (0: as fast as the speeds ask): a wall that slows for an overhang
    /// does so in steps, so the pressure in the nozzle can follow.
    pub flow_slope: f64,
    /// The inner walls laid just clear of the wall that shows instead of
    /// pressed a little into it: the outside of the part keeps its size.
    pub precise_wall: bool,
    /// Less plastic on the very short lines of a closed layer, where the
    /// nozzle still pushes out what the line before left: no bulge in
    /// narrow corners of a top.
    pub small_flow: bool,
    /// Tops that slope follow the true shape of the part instead of
    /// going up in steps: the nozzle rises and falls along each line,
    /// by at most half a layer. Not together with smoothing the top.
    pub contour_tops: bool,
    /// With thin layers, the infill laid only every other layer and twice
    /// as thick: the same plastic in about half the moves. Only where two
    /// layers have the same inside, and where the nozzle can lay a line
    /// that thick.
    pub infill_combine: bool,
    /// Stops on the way up: at the first layer above this many mm the
    /// printer waits, for another colour of filament (`true`, M600) or
    /// to lay something in the part (`false`, PAUSE).
    pub pauses: Vec<(f64, bool)>,
    /// Places where the part is made differently.
    pub spots: Vec<Spot>,
    /// The parts in `objects` printed one after the other, each from the
    /// bed to its top, in the order given here (their numbers). Whoever
    /// asks must have made sure the print head clears what already
    /// stands. Fewer threads between the parts, and what is finished
    /// stays finished if a later one fails.
    pub one_by_one: Vec<usize>,
    /// Klipper's pressure advance for this print (0: left as the printer
    /// has it).
    pub pressure_advance: f64,
    /// Pressure advance that follows the flow: pairs of plastic a second
    /// (mm³/s) and the value that suits it, by rising flow. Each line is
    /// printed with the value between the two nearest; a bridge with half.
    /// (Empty: one value for all. Klipper only.)
    pub pressure_by_flow: Vec<[f64; 2]>,
    /// And by how fast a line speeds up (mm/s2, value): lines with an
    /// acceleration of their own get what suits it. Alone, the table
    /// gives the value; with `pressure_by_flow` or `pressure_advance`,
    /// only how much it differs from that of the usual acceleration.
    pub pressure_by_accel: Vec<[f64; 2]>,
    /// A print for tuning the printer: one setting changes step by step
    /// as the print rises.
    pub tune: Option<Tune>,
    /// Where the middle of the part goes on the bed, in mm.
    pub centre: P,
    /// G-code before and after the print; empty: a plain, safe one.
    pub start: String,
    pub end: String,
    /// G-code of your own before every layer begins and when the nozzle
    /// has come to its height. `[layer_num]` and `[layer_z]` are filled in.
    pub before_layer: String,
    pub at_layer: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layer: 0.2,
            first_layer: 0.2,
            first_width: 0.0,
            width: 0.44,
            filament: 1.75,
            walls: 3,
            top: 5,
            bottom: 4,
            infill: 15.0,
            solid_below: 70.0,
            pattern: Pattern::Lines,
            infill_thins: false,
            infill_adaptive: false,
            infill_vault: false,
            scarf: false,
            scarf_not_sharper: 0.0,
            exact_height: false,
            arcs: false,
            hole_skin: false,
            hole_bridges: false,
            slope_rings: true,
            infill_no_retract: false,
            infill_link: 12.0,
            skirt: true,
            skirt_distance: 6.0,
            skirt_layers: 1,
            skirt_min: 0.0,
            seam_nearest: false,
            seam_side: None,
            seam_random: false,
            brim: 0.0,
            brim_gap: 0.0,
            brim_where: 0,
            raft_wider: -1.0,
            retract_layer_change: false,
            supports: false,
            tree_supports: false,
            bridge_span: 60.0,
            support_angle: 45.0,
            support_spacing: 2.0,
            support_roof_spacing: 0.2,
            support_roof_layers: 2,
            support_gap: 0.5,
            support_air: 1,
            raft_layers: 0,
            raft_gap: 0.1,
            nozzle_hole: 0.4,
            bridge_speed: 25.0,
            seam_gap: 0.0,
            layer_between: None,
            layer_curve: Vec::new(),
            top_rings: false,
            bottom_rings: false,
            fuzzy_holes: false,
            seam_tuck: false,
            curl_slow: false,
            iron: false,
            iron_spacing: 0.1,
            iron_flow: 0.15,
            iron_speed: 0.0,
            adaptive: false,
            layer_seconds: 6.0,
            wall_speed: 60.0,
            outer_wall_speed: 30.0,
            infill_speed: 60.0,
            solid_speed: 0.0,
            support_speed: 0.0,
            support_face_speed: 0.0,
            fan_face: -1.0,
            bridge_density: 1.0,
            alternate_wall: false,
            seam_stagger: false,
            thin_speed: 0.0,
            small_speed: 0.0,
            top_speed: 30.0,
            first_speed: 20.0,
            slow_layers: 0,
            first_shrink: 0.0,
            travel_speed: 150.0,
            accel: 0.0,
            most_flow: 0.0,
            retract: 5.0,
            retract_speed: 60.0,
            retract_least: 2.0,
            retract_back_speed: 0.0,
            retract_extra: 0.0,
            wipe: false,
            nozzle: 210.0,
            bed: 60.0,
            first_nozzle: 0.0,
            fan: 1.0,
            fan_from: 1,
            fan_least: 0.0,
            fan_hang: 0.0,
            fan_seconds: 0.0,
            bridge_flow: 1.0,
            slowest: 10.0,
            fuzzy: 0.0,
            fuzzy_step: 0.8,
            fuzzy_noise: noise::Noise::Random,
            fuzzy_scale: 1.0,
            fuzzy_octaves: 4,
            fuzzy_keep: 0.5,
            fuzzy_walls: false,
            fuzzy_first: false,
            flow: 1.0,
            picture: false,
            progress: false,
            set_accel: false,
            bridge_accel: 0.0,
            lift: 0.0,
            lift_slope: 0.0,
            support_bed_only: false,
            vase: false,
            avoid_crossing: false,
            hole_grow: 0.0,
            small_hole_grow: 0.0,
            roof_hole_skin: false,
            one_top_wall: false,
            pin_holes: 0,
            pin_hole: [2.0, 6.0],
            outer_width: 0.0,
            top_width: 0.0,
            infill_width: 0.0,
            support_width: 0.0,
            support_air_below: 0,
            overhang_walls: false,
            even_walls: false,
            wall_thinnest: 0.0,
            wall_least_part: 0.0,
            wall_change_length: 0.0,
            wall_change_slack: 0.0,
            wall_change_angle: 0.0,
            wall_spread: 0,
            walls_reversed: false,
            overhang_reverse: false,
            firmware_retract: false,
            fan_iron: -1.0,
            change_gcode: String::new(),
            pause_gcode: String::new(),
            lift_above: 0.0,
            lift_below: 0.0,
            tree_angle: 0.0,
            tree_apart: 0.0,
            tree_tip: 0.0,
            tree_thick: 0.0,
            support_roof_rings: false,
            infill_overlap: 0.25,
            infill_first: false,
            travel_accel: 0.0,
            top_flow: 0.0,
            corner_outer: 0.0,
            corner: 0.0,
            first_infill_speed: 0.0,
            polyholes: false,
            outer_first: false,
            sandwich: false,
            xy_grow: 0.0,
            fill_angle: 45.0,
            fill_angles: Vec::new(),
            draft_shield: false,
            plate: None,
            ears: 0.0,
            top_thick: 0.0,
            bottom_thick: 0.0,
            accels: [0.0; 6],
            objects: Vec::new(),
            flow_slope: 0.0,
            precise_wall: false,
            contour_tops: false,
            infill_combine: false,
            pauses: Vec::new(),
            small_flow: false,
            spots: Vec::new(),
            one_by_one: Vec::new(),
            pressure_advance: 0.0,
            pressure_by_flow: Vec::new(),
            pressure_by_accel: Vec::new(),
            tune: None,
            centre: [110.0, 110.0],
            start: String::new(),
            end: String::new(),
            before_layer: String::new(),
            at_layer: String::new(),
        }
    }
}

/// What a tuning print changes as it rises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuned {
    /// The nozzle temperature in degrees: look for the step with the
    /// cleanest bridge and the fewest threads between the towers.
    Temperature,
    /// Klipper's pressure advance: look for the step with the sharpest
    /// corners, neither bulging nor rounded off.
    PressureAdvance,
    /// How far the plastic is pulled back in mm: look for the lowest
    /// step with no threads between the towers.
    Retraction,
    /// How much plastic a line gets (1 = as worked out): flat tiles side
    /// by side, each with its own; look for the smoothest top, with no
    /// gaps between the lines and no ridges.
    Flow,
    /// How much plastic the hot end melts, in mm³ a second: a long thin
    /// tower printed faster at every step; look for where the wall turns
    /// dull or gets holes, and stay a little under that.
    MaxFlow,
    /// How fast Klipper takes a sharp corner (square corner velocity),
    /// in mm/s: a square tower with fast walls; look for the highest
    /// step whose corners are still sharp and do not ring.
    Cornering,
    /// The frequency of Klipper's input shaper, in Hz, for both ways: a
    /// square tower with fast walls; look for the step with the least
    /// ripples after the corners. (Needs input shaping switched on in
    /// the printer.)
    Shaper,
    /// How fast the walls are printed, in mm/s: a square tower; look for
    /// fine stripes on the flat sides, and which speeds are free of them.
    Speed,
}

/// A tuning print: what changes, from what (at the bed) to what (at the
/// top), in how many steps, each so many mm high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    pub what: Tuned,
    pub from: f64,
    pub to: f64,
    pub steps: usize,
    pub every: f64,
}

impl Tune {
    const TILE: f64 = 18.0;
    const TILE_PITCH: f64 = 22.0;

    /// Which tile of a flow print lies at so many mm from the middle of
    /// the row, counted from the left.
    pub fn tile_at(&self, from_middle: f64) -> usize {
        let steps = self.steps.max(2);
        let row = (steps - 1) as f64 * Self::TILE_PITCH + Self::TILE;
        (((from_middle + row / 2.0 + (Self::TILE_PITCH - Self::TILE) / 2.0) / Self::TILE_PITCH).floor().max(0.0) as usize).min(steps - 1)
    }

    /// The value in a step (the lowest is 0).
    pub fn value(&self, step: usize) -> f64 {
        let last = self.steps.max(2) - 1;
        self.from + (self.to - self.from) * step.min(last) as f64 / last as f64
    }

    /// The part to print: for pressure advance one hollow square tower
    /// with sharp corners; else two thin towers the nozzle hops between
    /// (with a bridge from the one to the other in every step when the
    /// temperature is tuned). A groove all round marks where a step
    /// begins.
    pub fn part(&self) -> Vec<Triangle> {
        fn block(lo: [f64; 3], hi: [f64; 3]) -> Vec<Triangle> {
            let c = |i: usize| [0, 1, 2].map(|a| if i >> a & 1 == 0 { lo[a] as f32 } else { hi[a] as f32 });
            let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
            faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect()
        }
        if self.what == Tuned::Flow {
            // (Tiles in a row; a lip on the first, to know which is which.)
            let mut part = block([6.0, -3.0, 0.0], [12.0, 0.0, 1.6]);
            for step in 0..self.steps.max(2) {
                let x = step as f64 * Self::TILE_PITCH;
                part.extend(block([x, 0.0, 0.0], [x + Self::TILE, Self::TILE, 1.6]));
            }
            return part;
        }
        let towers: Vec<([f64; 2], [f64; 2])> = match self.what {
            Tuned::PressureAdvance | Tuned::Cornering | Tuned::Shaper | Tuned::Speed => vec![([0.0, 0.0], [40.0, 40.0])],
            Tuned::MaxFlow => vec![([0.0, 0.0], [100.0, 20.0])],
            _ => vec![([0.0, 0.0], [12.0, 12.0]), ([32.0, 0.0], [44.0, 12.0])],
        };
        let mut part = Vec::new();
        for step in 0..self.steps.max(2) {
            let (z0, z1) = (step as f64 * self.every, (step + 1) as f64 * self.every);
            for (lo, hi) in &towers {
                part.extend(block([lo[0] + 0.4, lo[1] + 0.4, z0], [hi[0] - 0.4, hi[1] - 0.4, z0 + 0.4]));
                part.extend(block([lo[0], lo[1], z0 + 0.4], [hi[0], hi[1], z1]));
            }
            if self.what == Tuned::Temperature {
                part.extend(block([11.0, 2.0, z1 - 1.0], [33.0, 10.0, z1]));
            }
        }
        part
    }
}

/// A part for finding how much wider holes must be drawn to fit: a strip
/// with six round holes, drawn 6.0, 6.1 … 6.5 mm across (counted from
/// the end with the lip), and a peg 6.0 mm across to try in them.
pub fn fit_part() -> Vec<Triangle> {
    const SIDES: usize = 48;
    let round = |cx: f64, cy: f64, r: f64| -> Vec<[f64; 2]> {
        (0..SIDES).map(|k| (k as f64 * std::f64::consts::TAU / SIDES as f64).sin_cos()).map(|(sin, cos)| [cx + r * cos, cy + r * sin]).collect()
    };
    let at = |p: [f64; 2], z: f64| [p[0] as f32, p[1] as f32, z as f32];
    let mut part: Vec<Triangle> = Vec::new();
    let wall = |part: &mut Vec<Triangle>, a: [f64; 2], b: [f64; 2], lo: f64, hi: f64| {
        part.push([at(a, lo), at(b, lo), at(b, hi)]);
        part.push([at(a, lo), at(b, hi), at(a, hi)]);
    };
    let (cell, high) = (14.0, 5.0);
    for hole in 0..6 {
        let (cx, cy) = (cell * (hole as f64 + 0.5), cell / 2.0);
        let inner = round(cx, cy, 3.0 + hole as f64 * 0.05);
        // (The same way out from the middle, to the edge of the square.)
        let outer: Vec<[f64; 2]> = round(0.0, 0.0, 1.0).iter().map(|d| [cx + d[0] * cell / 2.0 / d[0].abs().max(d[1].abs()), cy + d[1] * cell / 2.0 / d[0].abs().max(d[1].abs())]).collect();
        for k in 0..SIDES {
            let n = (k + 1) % SIDES;
            wall(&mut part, inner[n], inner[k], 0.0, high);
            wall(&mut part, outer[k], outer[n], 0.0, high);
            part.push([at(inner[k], high), at(outer[k], high), at(outer[n], high)]);
            part.push([at(inner[k], high), at(outer[n], high), at(inner[n], high)]);
            part.push([at(inner[k], 0.0), at(outer[n], 0.0), at(outer[k], 0.0)]);
            part.push([at(inner[k], 0.0), at(inner[n], 0.0), at(outer[n], 0.0)]);
        }
    }
    // The lip at the end with the smallest hole, and the peg on its foot.
    let block = |lo: [f64; 3], hi: [f64; 3]| -> Vec<Triangle> {
        let c = |i: usize| [0, 1, 2].map(|a| if i >> a & 1 == 0 { lo[a] as f32 } else { hi[a] as f32 });
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect()
    };
    part.extend(block([-4.0, 4.0, 0.0], [0.0, 10.0, high]));
    part.extend(block([0.0, 22.0, 0.0], [14.0, 36.0, 1.2]));
    let peg = round(7.0, 29.0, 3.0);
    let (lo, hi, mid) = (1.2, 13.2, [7.0, 29.0]);
    for k in 0..SIDES {
        let n = (k + 1) % SIDES;
        wall(&mut part, peg[k], peg[n], lo, hi);
        part.push([at(mid, hi), at(peg[k], hi), at(peg[n], hi)]);
        part.push([at(mid, lo), at(peg[n], lo), at(peg[k], lo)]);
    }
    part
}

/// The shape of the infill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Straight lines, each layer across the one below.
    Lines,
    /// Both ways in every layer: squares.
    Grid,
    /// Three ways in every layer: triangles.
    Triangles,
    /// Three ways, the third beside where the other two cross: stars of
    /// six-sided holes with triangles between. No more than two lines
    /// ever cross at one place, so the nozzle bumps over less.
    Stars,
    /// Waves that turn as they rise: equally strong every way.
    Gyroid,
    /// Cubes standing on a corner: three ways in every layer, stepping
    /// aside as they rise. Strong every way, also upward.
    Cubic,
    /// Six-sided cells with walls two lines thick: stiff for its weight.
    Honeycomb,
    /// Rings that follow the walls inward: bends evenly every way, good
    /// for soft plastic.
    Concentric,
    /// Straight lines the same way in every layer: walls of one line,
    /// open from end to end (bends easily across them).
    Aligned,
    /// One long spiral from the middle of the bed outward: no crossings
    /// and hardly a stop.
    Spiral,
    /// Lines one way for a few mm of height, then the other way: stiff
    /// across both, with far fewer crossings than squares.
    CrossHatch,
    /// Two ways in every layer, both leaning as they rise: a lattice of
    /// slanted walls, strong upward too.
    Lattice,
    /// One line that winds through the room like a maze, the same in
    /// every layer (a Hilbert curve): no crossings, bends every way.
    Maze,
    /// One line from the middle of the bed outward in eight-pointed
    /// stars: for show, under a see-through top say.
    StarSpiral,
    /// Waves that turn as they rise, like the gyroid, with straighter
    /// runs: strong every way (Schwarz's diamond surface).
    Diamond,
    /// Waves with more twists than the gyroid: stiff every way, and
    /// they damp shaking well (Fischer and Koch's S surface).
    Twisted,
    /// Two ways in every layer, in pairs of lines that come together and
    /// part again as they rise: pyramids on their sides, half as large
    /// one way up as the other. Strong every way (quarter cubic).
    Pyramids,
    /// Wavy lines one way for some layers, then across: cells of eight
    /// six-sided and six square faces, stacked without a gap. Strong
    /// every way, also upward (3D honeycomb).
    Cells,
    /// Lines the same way in every layer, stepping aside as they rise,
    /// one layer to the left and the next to the right: walls that lean
    /// both ways and cross (cross zag).
    Leaning,
    /// Such leaning lines near the walls and upright ones deeper inside,
    /// the two gripping into each other (locked zag).
    LeaningSkin,
}

/// What a line is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Skirt,
    Wall,
    OuterWall,
    Solid,
    /// A closed layer with nothing above it: the top that shows.
    Top,
    Infill,
    /// Over open air, from one side to the other.
    Bridge,
    Support,
    /// The close layer of a support, where it touches the part.
    SupportFace,
    /// A wall too thin for a line on each side: one line down its middle.
    Thin,
    /// Smoothing the top.
    Iron,
}

/// A run of printed lines: the nozzle goes from point to point.
#[derive(Clone, Debug)]
pub struct Path {
    pub kind: Kind,
    pub points: Vec<P>,
    /// It ends where it began.
    pub closed: bool,
    /// Of each line from point to point (after the last: back to the
    /// first, when closed), whether it hangs in the air and is printed
    /// slowly: 0 not at all, 1 a quarter of its width and more, 2 half
    /// and more, 3 nearly all of it. Empty: none does.
    pub slow: Vec<u8>,
    /// As wide as this in mm (0: as wide as every line).
    pub width: f64,
    /// Of each point, how far above (or, under 0, below) the layer the
    /// nozzle is there: a top that follows a slope. Empty: level.
    pub lift: Vec<f64>,
    /// Of each line from point to point, how much wider it is than the
    /// rest, in mm: it takes up a strip beside it that is too thin for a
    /// line of its own. Empty: none is.
    pub more: Vec<f64>,
}

/// What came of slicing.
pub struct Sliced {
    pub gcode: String,
    pub layers: usize,
    /// Filament used in mm, and the time the moves take in seconds
    /// (speeding up and slowing down counted when `accel` is set).
    pub filament_mm: f64,
    pub seconds: f64,
    /// How far the nozzle goes without printing, in mm.
    pub travel_mm: f64,
}

/// The triangles of a solid, each three corners in mm.
pub type Triangle = [[f32; 3]; 3];

/// Slice a solid. It is put with its underside on the bed and its middle
/// at `settings.centre`.
pub fn slice(triangles: &[Triangle], settings: &Settings) -> Result<Sliced, String> {
    if triangles.is_empty() {
        return Err("There is no part to slice.".to_string());
    }
    if settings.layer <= 0.01 || settings.width <= 0.05 {
        return Err("The layer height and line width must be more than nothing.".to_string());
    }
    let layers = layers::plan(triangles, settings);
    if layers.is_empty() {
        return Err("The part is thinner than one layer.".to_string());
    }
    let mut sliced = gcode::write(&layers, settings);
    if settings.picture {
        // (Before everything else: that is where screens look for it.)
        let pictures = picture::as_comment(triangles, 32) + &picture::as_comment(triangles, 300);
        let after = sliced.gcode.find('\n').map_or(0, |n| n + 1);
        sliced.gcode.insert_str(after, &pictures);
    }
    Ok(sliced)
}

/// How high the last layer of a solid ends, and how many layers it has:
/// known before slicing, for the start G-code.
pub fn top_of(triangles: &[Triangle], settings: &Settings) -> (f64, usize) {
    let lo = triangles.iter().flatten().map(|p| p[2]).fold(f32::MAX, f32::min);
    let placed: Vec<Triangle> = triangles.iter().map(|t| t.map(|p| [p[0], p[1], p[2] - lo])).collect();
    let heights = layers::heights_of(&placed, settings);
    (heights.last().map_or(0.0, |h| h.0), heights.len())
}

/// The triangles of a binary or text STL file.
pub fn read_stl(bytes: &[u8]) -> Result<Vec<Triangle>, String> {
    let binary = bytes.len() >= 84 && {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        bytes.len() == 84 + n * 50
    };
    if binary {
        return Ok(bytes[84..]
            .chunks_exact(50)
            .map(|t| {
                let f = |at: usize| f32::from_le_bytes([t[at], t[at + 1], t[at + 2], t[at + 3]]);
                [0, 1, 2].map(|c| [0, 1, 2].map(|a| f(12 + c * 12 + a * 4)))
            })
            .collect());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "This is not an STL file.".to_string())?;
    let mut corners = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("vertex") {
            let v: Vec<f32> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            if v.len() != 3 {
                return Err("This STL file has a broken corner.".to_string());
            }
            corners.push([v[0], v[1], v[2]]);
        }
    }
    if corners.is_empty() || corners.len() % 3 != 0 {
        return Err("This is not an STL file.".to_string());
    }
    Ok(corners.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}
