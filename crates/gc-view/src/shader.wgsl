struct Globals {
    view_proj: mat4x4<f32>,
    // World units covered by one pixel at clip-space w = 1.
    px_world: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// ---- Toolpath segments: one instanced box per move ------------------------
//
// Six faces of six vertices each, as (along 0..1, side -1..1, up -1..1).
// The order is top, both sides, bottom, start cap, end cap, so drawing only
// the first 18 vertices gives a cheaper open-bottomed shape for huge files.

fn corner(vi: u32) -> vec3<f32> {
    let quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let q = quad[vi % 6u];
    switch vi / 6u {
        case 0u: { return vec3<f32>(q.x, q.y, 1.0); }
        case 1u: { return vec3<f32>(q.x, 1.0, q.y); }
        case 2u: { return vec3<f32>(q.x, -1.0, q.y); }
        case 3u: { return vec3<f32>(q.x, q.y, -1.0); }
        case 4u: { return vec3<f32>(0.0, q.x * 2.0 - 1.0, q.y); }
        default: { return vec3<f32>(1.0, q.x * 2.0 - 1.0, q.y); }
    }
}

@vertex
fn vs_segment(
    @builtin(vertex_index) vi: u32,
    @location(0) p0: vec3<f32>,
    @location(1) p1: vec3<f32>,
    @location(2) size: vec4<u32>,
    @location(3) color: vec4<f32>,
) -> VOut {
    var out: VOut;
    if color.a < 0.5 {
        // Hidden move: put the vertex outside the clip volume.
        out.pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        out.color = vec4<f32>(0.0);
        return out;
    }
    let c = corner(vi);
    let face = vi / 6u;
    let shape = size.z;

    let d = p1 - p0;
    let len = length(d);
    var dir = vec3<f32>(1.0, 0.0, 0.0);
    if len > 1e-6 {
        dir = d / len;
    }
    var side = cross(dir, vec3<f32>(0.0, 0.0, 1.0));
    let side_len = length(side);
    if side_len < 1e-3 {
        side = vec3<f32>(1.0, 0.0, 0.0);
    } else {
        side = side / side_len;
    }
    let up = cross(side, dir);

    // Never thinner than a pixel, so distant paths do not flicker away.
    let mid = g.view_proj * vec4<f32>((p0 + p1) * 0.5, 1.0);
    let px = max(mid.w, 0.0) * g.px_world;
    var w = max(f32(size.x) * 0.01, px);
    var h = max(f32(size.y) * 0.01, px);
    var drop = 0.0;
    var extend = 0.0;
    if shape == 0u {
        // An extrusion lies below the nozzle and overlaps its neighbours at corners.
        drop = h * 0.5;
        extend = w * 0.5;
    } else if shape == 2u {
        w = max(w, px * 2.5);
        h = w;
    }

    let along = c.x * len + (c.x * 2.0 - 1.0) * extend;
    let world = p0 + dir * along + side * (c.y * w * 0.5) + up * (c.z * h * 0.5)
        - vec3<f32>(0.0, 0.0, drop);

    var n = up;
    switch face {
        case 0u: { n = up; }
        case 1u: { n = side; }
        case 2u: { n = -side; }
        case 3u: { n = -up; }
        case 4u: { n = -dir; }
        default: { n = dir; }
    }
    let shade = clamp(0.62 + 0.30 * n.z + 0.10 * n.x + 0.05 * n.y, 0.2, 1.0);

    out.pos = g.view_proj * vec4<f32>(world, 1.0);
    out.color = vec4<f32>(color.rgb * shade, 1.0);
    return out;
}

// ---- Bed, grid and outlines: plain coloured vertices ------------------------

@vertex
fn vs_plain(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> VOut {
    var out: VOut;
    out.pos = g.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    return in.color;
}
