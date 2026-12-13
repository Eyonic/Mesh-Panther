//! The size of the part alone, without what is printed around it.
use gc_gcode::parse_bytes;

#[test]
fn the_part_is_measured_without_its_priming_line_and_skirt() {
    let text = "\
;TYPE:Custom
G1 Z0.2 F3000
G1 X2 Y10 F3000
G1 X2 Y140 E10 F1500
;TYPE:Skirt/Brim
G1 X90 Y90 F6000
G1 X130 Y90 E11 F1500
;TYPE:External perimeter
G1 X100 Y100 F6000
G1 X120 Y100 E12 F1500
G1 X120 Y110 E13
G1 X100 Y110 E14
G1 X100 Y100 E15
";
    let print = parse_bytes(text.as_bytes());
    let (lo, hi) = print.stats.part_bounds.expect("the part");
    // The middles of its lines run from 100 to 120 and 100 to 110; the
    // lines themselves reach half their width further out.
    assert!(lo[0] < 100.0 && lo[0] > 99.0 && hi[0] > 120.0 && hi[0] < 121.0, "{lo:?} {hi:?}");
    assert!(lo[1] < 100.0 && lo[1] > 99.0 && hi[1] > 110.0 && hi[1] < 111.0, "{lo:?} {hi:?}");
    let (lo, hi) = print.stats.bounds.expect("everything printed");
    assert_eq!((lo[0], lo[1], hi[0], hi[1]), (2.0, 10.0, 130.0, 140.0));
}
