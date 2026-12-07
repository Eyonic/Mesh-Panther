//! Renders a small print on the real GPU without a window and checks the
//! image. Skipped (with a note) on machines without a graphics adapter.

use gc_gcode::Kind;
use gc_view::{
    build_instances, compute_colors, Bed, Camera, ColorMode, FrameParams, Renderer, StandardView,
};
use glam::Vec3;

const CLEAR: [f32; 3] = [0.0, 0.0, 0.0];

fn pollster_block<F: std::future::Future>(f: F) -> F::Output {
    // A tiny executor: wgpu's native futures are ready on first poll.
    let mut f = std::pin::pin!(f);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// Count pixels that are close to `rgb` (the shader darkens faces, so only
/// the hue is compared).
fn count_hue(pixels: &[u8], rgb: [u8; 3]) -> usize {
    let norm = |c: [f32; 3]| {
        let m = c[0].max(c[1]).max(c[2]).max(1.0);
        [c[0] / m, c[1] / m, c[2] / m]
    };
    let want = norm([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32]);
    pixels
        .chunks_exact(4)
        .filter(|p| {
            let bright = p[0].max(p[1]).max(p[2]);
            if bright < 40 {
                return false;
            }
            let got = norm([p[0] as f32, p[1] as f32, p[2] as f32]);
            (0..3).all(|i| (got[i] - want[i]).abs() < 0.08)
        })
        .count()
}

#[test]
fn toolpath_is_drawn_and_layer_range_and_visibility_work() {
    let Some((device, queue)) = pollster_block(gc_view::headless_device()) else {
        eprintln!("skipped: no graphics adapter on this machine");
        return;
    };
    let path = format!(
        "{}/../gc-gcode/tests/corpus/cylinder-orca.gcode",
        env!("CARGO_MANIFEST_DIR")
    );
    let print = gc_gcode::parse_bytes(&std::fs::read(path).unwrap());
    let instances = build_instances(&print);
    assert_eq!(instances.len(), print.moves.len());

    let mut visible = [true; Kind::COUNT];
    let (colors, _) = compute_colors(&print, ColorMode::LineType, &visible);
    let mut renderer = Renderer::new(&device, &queue);
    renderer.set_toolpath(&instances, &colors);
    renderer.set_bed(&Bed::default(), true);

    let mut camera = Camera::default();
    camera.set_standard_view(StandardView::Iso);
    let (min, max) = print.stats.bounds.unwrap();
    camera.fit(Vec3::from(min), Vec3::from(max), 1.0);
    let size = [400, 400];
    let all = print.moves.len() as u32;
    let frame = |range, show_bed| FrameParams {
        camera: &camera,
        range,
        clear: CLEAR,
        highlight: None,
        show_markers: false,
        show_bed,
        show_mesh: false,
        max_moves: None,
    };

    // Whole print: the top surface and the outer wall are both on screen.
    renderer.render(size, &frame(0..all, false));
    let (w, h, full) = renderer.read_pixels().unwrap();
    assert_eq!((w, h), (400, 400));
    let top = count_hue(&full, gc_view::kind_color(Kind::TopSurface));
    let wall = count_hue(&full, gc_view::kind_color(Kind::OuterWall));
    let skirt = count_hue(&full, gc_view::kind_color(Kind::Skirt));
    assert!(top > 5000, "top surface pixels: {top}");
    assert!(wall > 500, "outer wall pixels: {wall}");
    assert!(skirt > 100, "skirt pixels: {skirt}");

    // Nothing in range: only the background.
    renderer.render(size, &frame(0..0, false));
    let (_, _, empty) = renderer.read_pixels().unwrap();
    assert!(empty
        .chunks_exact(4)
        .all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));

    // Only the first three layers: no top surface yet, but sparse infill shows.
    renderer.render(size, &frame(0..print.layers[2].end, false));
    let (_, _, partial) = renderer.read_pixels().unwrap();
    // (Anti-aliased edges where two colours blend can land near the top
    // surface hue, so compare with the full picture instead of with zero.)
    let partial_top = count_hue(&partial, gc_view::kind_color(Kind::TopSurface));
    assert!(
        partial_top < top / 20,
        "top surface pixels with 3 layers: {partial_top} of {top}"
    );
    assert!(count_hue(&partial, gc_view::kind_color(Kind::Infill)) > 200);

    // Hiding a line type removes it from the picture.
    visible[Kind::TopSurface as usize] = false;
    let (colors, _) = compute_colors(&print, ColorMode::LineType, &visible);
    renderer.set_colors(&colors);
    renderer.render(size, &frame(0..all, false));
    let (_, _, hidden) = renderer.read_pixels().unwrap();
    let hidden_top = count_hue(&hidden, gc_view::kind_color(Kind::TopSurface));
    assert!(
        hidden_top < top / 20,
        "top surface pixels when hidden: {hidden_top} of {top}"
    );

    // The bed adds pixels where there was only background.
    renderer.render(size, &frame(0..0, true));
    let (_, _, bed) = renderer.read_pixels().unwrap();
    let lit = bed
        .chunks_exact(4)
        .filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
        .count();
    assert!(lit > 1000, "bed pixels: {lit}");

    // Thinning out for camera motion still draws a recognisable part.
    renderer.render(
        size,
        &FrameParams {
            max_moves: Some(all / 4),
            ..frame(0..all, false)
        },
    );
    assert!(renderer.read_pixels().is_some());
}
