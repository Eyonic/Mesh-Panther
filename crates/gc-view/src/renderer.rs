use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use gc_gcode::{Kind, Print};
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::Camera;

/// Format of the image the renderer produces. Colours are written already
/// gamma-encoded, which is what egui expects from a user texture.
pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// Instances per GPU buffer. Keeps every buffer far below wgpu's size limit
/// no matter how large the file is.
const CHUNK: usize = 1 << 20;
/// Above this many visible moves the cheaper 18-vertex shape is drawn.
const FULL_DETAIL_LIMIT: u32 = 2_500_000;

/// GPU data for one move: a box from `p0` to `p1`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct Instance {
    pub p0: [f32; 3],
    pub p1: [f32; 3],
    /// width and height in 0.01 mm, then the shape: 0 extrusion, 1 travel,
    /// 2 marker (retraction), and one unused byte.
    pub size: [u8; 4],
}

const SHAPE_EXTRUSION: u8 = 0;
const SHAPE_TRAVEL: u8 = 1;
const SHAPE_MARKER: u8 = 2;

/// The instance that draws move `i`.
pub fn instance_for(print: &Print, i: usize) -> Instance {
    let m = &print.moves[i];
    let start = print.move_start(i);
    match m.kind {
        Kind::Travel => Instance {
            p0: start,
            p1: m.pos(),
            size: [12, 12, SHAPE_TRAVEL, 0],
        },
        Kind::Retract | Kind::Unretract => Instance {
            p0: m.pos(),
            p1: [m.x, m.y, m.z + 0.7],
            size: [22, 22, SHAPE_MARKER, 0],
        },
        _ => Instance {
            p0: start,
            p1: m.pos(),
            size: [m.width.max(5), m.height.max(2), SHAPE_EXTRUSION, 0],
        },
    }
}

/// One instance per move, in file order, so a range of moves is a range of
/// instances. Pure CPU work: safe to run on a loading thread.
pub fn build_instances(print: &Print) -> Vec<Instance> {
    (0..print.moves.len())
        .map(|i| instance_for(print, i))
        .collect()
}

/// The printer bed and build volume, in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bed {
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub height: f32,
}

impl Default for Bed {
    fn default() -> Self {
        Bed {
            min: [0.0, 0.0],
            max: [250.0, 250.0],
            height: 250.0,
        }
    }
}

impl Bed {
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (
            Vec3::new(self.min[0], self.min[1], 0.0),
            Vec3::new(self.max[0], self.max[1], self.height),
        )
    }
}

pub struct FrameParams<'a> {
    pub camera: &'a Camera,
    /// Moves to draw (indices into `Print::moves`).
    pub range: Range<u32>,
    /// Background colour, gamma-encoded RGB 0..=1.
    pub clear: [f32; 3],
    /// A move to draw highlighted on top (the scrubber position), with a
    /// nozzle marker above its end point.
    pub highlight: Option<Instance>,
    /// Draw the markers set with `set_markers` (seams).
    pub show_markers: bool,
    pub show_bed: bool,
    /// Draw the solid model set with `set_mesh`.
    pub show_mesh: bool,
    /// Draw at most this many moves, skipping evenly, to stay fluid while
    /// the camera is moving. `None` draws everything in `range`.
    pub max_moves: Option<u32>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [f32; 16],
    px_world: f32,
    pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PlainVertex {
    pos: [f32; 3],
    color: [u8; 4],
}

struct Target {
    size: [u32; 2],
    resolve: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

struct Chunk {
    geometry: wgpu::Buffer,
    colors: wgpu::Buffer,
    count: u32,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    segment_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    plate_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh: Option<(wgpu::Buffer, u32)>,
    target: Option<Target>,
    chunks: Vec<Chunk>,
    move_count: u32,
    highlight_geometry: wgpu::Buffer,
    highlight_colors: wgpu::Buffer,
    markers: Option<Markers>,
    bed: Option<BedBuffers>,
}

/// Extra instances tied to moves (seams), drawn only for moves in range.
struct Markers {
    geometry: wgpu::Buffer,
    colors: wgpu::Buffer,
    /// Move index of each marker, ascending.
    moves: Vec<u32>,
}

struct BedBuffers {
    plate: wgpu::Buffer,
    plate_count: u32,
    lines: wgpu::Buffer,
    line_count: u32,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gc-view shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gc-view globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gc-view globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gc-view globals"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gc-view"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let depth = |write: bool| wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(write),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let multisample = wgpu::MultisampleState {
            count: SAMPLES,
            ..Default::default()
        };
        let opaque = [Some(wgpu::ColorTargetState {
            format: TARGET_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let blended = [Some(wgpu::ColorTargetState {
            format: TARGET_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let geometry_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint8x4];
        let color_attrs = wgpu::vertex_attr_array![3 => Unorm8x4];
        let segment_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gc-view segments"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_segment"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &geometry_attrs,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 4,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &color_attrs,
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth(true)),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &opaque,
            }),
            multiview_mask: None,
            cache: None,
        });

        let plain_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
        let plain = |label: &str, topology: wgpu::PrimitiveTopology, write_depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_plain"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<PlainVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &plain_attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(depth(write_depth)),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &blended,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let line_pipeline = plain("gc-view lines", wgpu::PrimitiveTopology::LineList, true);
        let plate_pipeline = plain(
            "gc-view plate",
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );

        let mesh_pipeline = plain("gc-view mesh", wgpu::PrimitiveTopology::TriangleList, true);

        let highlight_geometry = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gc-view highlight geometry"),
            size: 2 * std::mem::size_of::<Instance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The highlighted move in white, the nozzle marker in light blue.
        let highlight_colors = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gc-view highlight colour"),
            contents: &[255, 255, 255, 255, 120, 200, 255, 255],
            usage: wgpu::BufferUsages::VERTEX,
        });

        Renderer {
            device: device.clone(),
            queue: queue.clone(),
            globals,
            bind_group,
            segment_pipeline,
            line_pipeline,
            plate_pipeline,
            mesh_pipeline,
            mesh: None,
            target: None,
            chunks: Vec::new(),
            move_count: 0,
            highlight_geometry,
            highlight_colors,
            markers: None,
            bed: None,
        }
    }

    /// Show a solid model: triangles as three corners each, with one colour
    /// per triangle (already shaded). An empty list removes it.
    pub fn set_mesh(&mut self, triangles: &[[[f32; 3]; 3]], colors: &[[u8; 4]]) {
        if triangles.is_empty() {
            self.mesh = None;
            return;
        }
        let mut vertices = Vec::with_capacity(triangles.len() * 3);
        for (tri, color) in triangles.iter().zip(colors) {
            for pos in tri {
                vertices.push(PlainVertex {
                    pos: *pos,
                    color: *color,
                });
            }
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("gc-view mesh"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        self.mesh = Some((buffer, vertices.len() as u32));
    }

    pub fn move_count(&self) -> u32 {
        self.move_count
    }

    /// Replace the toolpath on the GPU. `colors` has one entry per instance.
    pub fn set_toolpath(&mut self, instances: &[Instance], colors: &[[u8; 4]]) {
        assert_eq!(instances.len(), colors.len());
        self.chunks.clear();
        for (geo, col) in instances.chunks(CHUNK).zip(colors.chunks(CHUNK)) {
            let geometry = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gc-view geometry"),
                    contents: bytemuck::cast_slice(geo),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let colors = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gc-view colours"),
                    contents: bytemuck::cast_slice(col),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                });
            self.chunks.push(Chunk {
                geometry,
                colors,
                count: geo.len() as u32,
            });
        }
        self.move_count = instances.len() as u32;
    }

    /// Recolour the current toolpath (colour mode or visibility changed).
    pub fn set_colors(&mut self, colors: &[[u8; 4]]) {
        assert_eq!(colors.len(), self.move_count as usize);
        for (chunk, col) in self.chunks.iter().zip(colors.chunks(CHUNK)) {
            self.queue
                .write_buffer(&chunk.colors, 0, bytemuck::cast_slice(col));
        }
    }

    pub fn clear_toolpath(&mut self) {
        self.chunks.clear();
        self.move_count = 0;
        self.markers = None;
    }

    /// Markers that belong to moves (seams). `moves[i]` is the move marker
    /// `i` belongs to and must be ascending; a marker is drawn when its
    /// move is in the frame's range.
    pub fn set_markers(&mut self, instances: &[Instance], color: [u8; 4], moves: Vec<u32>) {
        assert_eq!(instances.len(), moves.len());
        if instances.is_empty() {
            self.markers = None;
            return;
        }
        let colors = vec![color; instances.len()];
        self.markers = Some(Markers {
            geometry: self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gc-view markers"),
                    contents: bytemuck::cast_slice(instances),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            colors: self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gc-view marker colours"),
                    contents: bytemuck::cast_slice(&colors),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            moves,
        });
    }

    /// Build the bed plate, grid and build-volume outline.
    pub fn set_bed(&mut self, bed: &Bed, dark: bool) {
        let (x0, y0, x1, y1) = (bed.min[0], bed.min[1], bed.max[0], bed.max[1]);
        let plate_color: [u8; 4] = if dark {
            [70, 78, 92, 150]
        } else {
            [150, 158, 170, 120]
        };
        let grid_minor: [u8; 4] = if dark {
            [120, 130, 146, 110]
        } else {
            [90, 98, 112, 110]
        };
        let grid_major: [u8; 4] = if dark {
            [160, 172, 190, 200]
        } else {
            [60, 68, 82, 200]
        };
        let volume: [u8; 4] = if dark {
            [120, 130, 146, 90]
        } else {
            [90, 98, 112, 90]
        };

        let v = |x: f32, y: f32, z: f32, color: [u8; 4]| PlainVertex {
            pos: [x, y, z],
            color,
        };
        let z = -0.02; // just under the first layer
        let plate = [
            v(x0, y0, z, plate_color),
            v(x1, y0, z, plate_color),
            v(x1, y1, z, plate_color),
            v(x0, y0, z, plate_color),
            v(x1, y1, z, plate_color),
            v(x0, y1, z, plate_color),
        ];

        let mut lines: Vec<PlainVertex> = Vec::new();
        let step = 10.0f32;
        // Grid lines on whole multiples of 10 mm, every fifth one stronger.
        let mut k = (x0 / step).ceil() as i32;
        while k as f32 * step <= x1 + 1e-3 {
            let x = k as f32 * step;
            let c = if k % 5 == 0 { grid_major } else { grid_minor };
            lines.push(v(x, y0, 0.0, c));
            lines.push(v(x, y1, 0.0, c));
            k += 1;
        }
        let mut k = (y0 / step).ceil() as i32;
        while k as f32 * step <= y1 + 1e-3 {
            let y = k as f32 * step;
            let c = if k % 5 == 0 { grid_major } else { grid_minor };
            lines.push(v(x0, y, 0.0, c));
            lines.push(v(x1, y, 0.0, c));
            k += 1;
        }
        // Bed outline and build volume.
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            lines.push(v(a.0, a.1, 0.0, grid_major));
            lines.push(v(b.0, b.1, 0.0, grid_major));
            lines.push(v(a.0, a.1, bed.height, volume));
            lines.push(v(b.0, b.1, bed.height, volume));
            lines.push(v(a.0, a.1, 0.0, volume));
            lines.push(v(a.0, a.1, bed.height, volume));
        }
        // Origin axes: X red, Y green, Z blue.
        let len = 20.0;
        lines.push(v(0.0, 0.0, 0.0, [230, 70, 70, 255]));
        lines.push(v(len, 0.0, 0.0, [230, 70, 70, 255]));
        lines.push(v(0.0, 0.0, 0.0, [70, 200, 90, 255]));
        lines.push(v(0.0, len, 0.0, [70, 200, 90, 255]));
        lines.push(v(0.0, 0.0, 0.0, [80, 130, 240, 255]));
        lines.push(v(0.0, 0.0, len, [80, 130, 240, 255]));

        let make = |label: &str, data: &[PlainVertex]| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(data),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        };
        self.bed = Some(BedBuffers {
            plate: make("gc-view bed plate", &plate),
            plate_count: plate.len() as u32,
            lines: make("gc-view bed lines", &lines),
            line_count: lines.len() as u32,
        });
    }

    fn ensure_target(&mut self, size: [u32; 2]) {
        let size = [size[0].clamp(1, 8192), size[1].clamp(1, 8192)];
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let texture = |label: &str, format, samples, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let resolve = texture(
            "gc-view image",
            TARGET_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let msaa = texture(
            "gc-view msaa",
            TARGET_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = texture(
            "gc-view depth",
            DEPTH_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        self.target = Some(Target {
            size,
            resolve_view: resolve.create_view(&Default::default()),
            resolve,
            msaa_view: msaa.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
        });
    }

    /// Size of the current image in pixels.
    pub fn target_size(&self) -> Option<[u32; 2]> {
        self.target.as_ref().map(|t| t.size)
    }

    /// Draw a frame into the renderer's own image and return a view of it.
    /// The view changes whenever `size` does.
    pub fn render(&mut self, size: [u32; 2], frame: &FrameParams) -> &wgpu::TextureView {
        self.ensure_target(size);
        let target = self.target.as_ref().expect("target was just created");
        let [w, h] = target.size;
        let aspect = w as f32 / h as f32;
        let globals = Globals {
            view_proj: frame.camera.view_proj(aspect).to_cols_array(),
            px_world: frame.camera.pixel_scale(h as f32),
            pad: [0.0; 3],
        };
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        if let Some(hl) = &frame.highlight {
            // Slightly fatter than the real move so it shows through.
            let mut hl = *hl;
            hl.size[0] = hl.size[0].saturating_add(14);
            hl.size[1] = hl.size[1].saturating_add(14);
            self.queue
                .write_buffer(&self.highlight_geometry, 0, bytemuck::bytes_of(&hl));
        }

        let start = frame.range.start.min(self.move_count);
        let end = frame.range.end.min(self.move_count).max(start);
        let visible = end - start;
        // When asked to thin out, draw the first part of every block of
        // `BLOCK` moves, which keeps whole stretches of path together.
        const BLOCK: u32 = 4096;
        let keep_per_block = match frame.max_moves {
            Some(max) if visible > max && max > 0 => {
                ((max as u64 * BLOCK as u64 / visible as u64) as u32).clamp(64, BLOCK)
            }
            _ => BLOCK,
        };
        let drawn = if keep_per_block == BLOCK {
            visible
        } else {
            visible / BLOCK * keep_per_block
        };
        let vertices = if drawn > FULL_DETAIL_LIMIT { 18 } else { 36 };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gc-view frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gc-view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: frame.clear[0] as f64,
                            g: frame.clear[1] as f64,
                            b: frame.clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);

            // Toolpath first, so the translucent bed blends over what is below it.
            pass.set_pipeline(&self.segment_pipeline);
            let mut base = 0u32;
            for chunk in &self.chunks {
                let lo = start.max(base);
                let hi = end.min(base + chunk.count);
                if lo < hi {
                    pass.set_vertex_buffer(0, chunk.geometry.slice(..));
                    pass.set_vertex_buffer(1, chunk.colors.slice(..));
                    if keep_per_block == BLOCK {
                        pass.draw(0..vertices, lo - base..hi - base);
                    } else {
                        let mut at = lo;
                        while at < hi {
                            let stop = (at + keep_per_block).min(hi);
                            pass.draw(0..vertices, at - base..stop - base);
                            at += BLOCK;
                        }
                    }
                }
                base += chunk.count;
            }
            if frame.highlight.is_some() {
                pass.set_vertex_buffer(0, self.highlight_geometry.slice(..));
                pass.set_vertex_buffer(1, self.highlight_colors.slice(..));
                pass.draw(0..36, 0..2);
            }
            if let (true, Some(markers)) = (frame.show_markers, &self.markers) {
                let lo = markers.moves.partition_point(|&m| m < start) as u32;
                let hi = markers.moves.partition_point(|&m| m < end) as u32;
                if lo < hi {
                    pass.set_vertex_buffer(0, markers.geometry.slice(..));
                    pass.set_vertex_buffer(1, markers.colors.slice(..));
                    pass.draw(0..36, lo..hi);
                }
            }

            if let (true, Some((buffer, count))) = (frame.show_mesh, &self.mesh) {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }

            if let (true, Some(bed)) = (frame.show_bed, &self.bed) {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, bed.lines.slice(..));
                pass.draw(0..bed.line_count, 0..1);
                pass.set_pipeline(&self.plate_pipeline);
                pass.set_vertex_buffer(0, bed.plate.slice(..));
                pass.draw(0..bed.plate_count, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        &self.target.as_ref().expect("target exists").resolve_view
    }

    /// Read the last rendered image back as tightly packed RGBA rows.
    pub fn read_pixels(&self) -> Option<(u32, u32, Vec<u8>)> {
        let target = self.target.as_ref()?;
        let [w, h] = target.size;
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gc-view readback"),
            size: row as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.resolve.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        rx.recv().ok()?.ok()?;
        let data = buffer.slice(..).get_mapped_range().ok()?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let at = y * row as usize;
            out.extend_from_slice(&data[at..at + (w * 4) as usize]);
        }
        Some((w, h, out))
    }
}

/// A device without a window, for rendering to an image file and for tests.
/// `None` when the machine has no usable graphics adapter.
pub async fn headless_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .ok()?;
    adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .ok()
}
