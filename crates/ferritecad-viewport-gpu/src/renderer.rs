// SPDX-License-Identifier: MIT
//! The device, the targets and one pass over a snapshot.

mod picture;
pub use picture::WindowStyle;
mod pointer;
mod section;
mod window;
use window::{Attachments, Target};

use std::collections::HashMap;
use std::sync::{Arc, Weak};

#[cfg(fcad_memory_stress)]
use crate::memory::{Buffer, Texture, owned_buffer, owned_texture};
use ferritecad_types::{CadError, ContentHash, Result};
use ferritecad_viewport::{
    Camera, EdgePickId, FacePickId, Hovered, Marked, PickId, PixelRect, RenderSnapshot,
    SketchDrawing, SketchStyle, VERTEX_FLOATS, VertexPickId, Visibility,
};
#[cfg(not(fcad_memory_stress))]
use std::convert::{identity as owned_buffer, identity as owned_texture};

#[cfg(not(fcad_memory_stress))]
use wgpu::{Buffer, Texture};

/// Linear, not sRGB. The snapshot's colours are linear because that is what the
/// importer read out of the file, and a target that encoded on write would make
/// the bytes read back a statement about a transfer function rather than about
/// what was drawn.
pub const COLOUR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One unsigned integer per pixel: an identity is not a colour, and storing it
/// in one would mean packing it into channels and hoping nothing filters it.
pub const PICK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// Where a face identity is written, offscreen and nowhere else.
///
/// The same format as the identities beside it, and drawn in the same pass so
/// the two answers about one pixel are answers about the same triangle.
pub const FACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// Where a topological edge identity is written, offscreen and nowhere else.
///
/// Its own target rather than a fourth channel of the pass beside it. An edge
/// is drawn over the surface it belongs to, so a pixel has both an edge and a
/// face, and one attachment cannot hold two answers. Cleared to zero, which is
/// what a pixel with no edge on it reads as.
pub const EDGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// What the vertex identity target holds, one `u32` per pixel.
pub const VERTEX_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// Pointer reach in logical points, measured to a depth-tested sample.
pub const EDGE_PICK_RADIUS_POINTS: f32 = 6.0;
pub const VERTEX_PICK_RADIUS_POINTS: f32 = 7.0;

/// The footprint for pixel-level inspection of an offscreen image. Pointer
/// frames use only the samples bracketing the projection.
pub const INSPECTION_VERTEX_HALF_WIDTH_PIXELS: f32 = 3.0;

/// How wide a sketch curve is drawn, in screen pixels.
///
/// Screen pixels and not millimetres: a drawing is something to read, and a
/// line whose width was a length in the world would be a smear when zoomed in
/// and invisible when zoomed out. The width is applied after the shared
/// view-projection, in the vertex stage, so it is the same number under both
/// projections and at every distance.
pub const SKETCH_STROKE_PIXELS: f32 = 3.0;

/// How wide a construction curve is drawn, in screen pixels.
///
/// Thinner than the geometry that bounds a face, which is half of what tells
/// the two apart; the other half is [`SKETCH_CONSTRUCTION_COLOUR`]. Both are
/// stated here and both are gated, because "visually distinct" is otherwise a
/// claim nobody can check.
pub const SKETCH_CONSTRUCTION_STROKE_PIXELS: f32 = 1.6;

/// How large a sketch point is drawn, across, in screen pixels.
///
/// A point covers no area of the world, so it is given one on the screen: a
/// square of this width centred where the shared view-projection puts it. Not
/// a hit area – nothing in this slice is pointed at – only something to see.
pub const SKETCH_POINT_PIXELS: f32 = 7.0;

/// What a sketch curve that could bound a face is drawn in.
///
/// An amber nothing else in the picture uses. The grid is achromatic, its axes
/// are a dull red and green, and the two marks are a warm accent and a cool
/// one; a drawing has to be recognisable as a drawing at a glance and not as a
/// brighter edge of the model.
pub const SKETCH_COLOUR: [f32; 3] = [1.0, 0.78, 0.25];

/// What a construction curve is drawn in.
///
/// A cool blue against the amber above, so the two differ in hue as well as in
/// width. Two axes of difference rather than one: a person reading a drawing
/// at a glance uses colour, and a person measuring one uses the width.
pub const SKETCH_CONSTRUCTION_COLOUR: [f32; 3] = [0.45, 0.56, 0.86];

/// Selected draft curves, distinct from main and construction geometry.
pub const SKETCH_SELECTED_COLOUR: [f32; 3] = [0.35, 0.75, 1.0];
/// A hovered draft curve or an exact endpoint snap target.
pub const SKETCH_HOVER_COLOUR: [f32; 3] = [0.7, 1.0, 0.55];

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// One vertex of the expanded edge stream.
///
/// Sixteen bytes: a position and the identity of the edge this end belongs to.
/// See `vertex_edge` in the shader for why the identity travels with a vertex
/// of its own rather than beside the model's positions.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EdgeVertex {
    position: [f32; 3],
    edge: u32,
}

/// One corner of the footprint that lets a topological vertex be hit.
///
/// The same world position six times over, with the six corner offsets of two
/// triangles. Expanding in the vertex shader rather than here is what keeps the
/// aperture a fixed number of pixels at any zoom without a second projection
/// on the processor.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CornerVertex {
    position: [f32; 3],
    vertex: u32,
    offset: [f32; 2],
}

/// One corner of one segment of a drawing.
///
/// Forty-eight bytes: both ends of the segment, the colour, which way to push
/// this corner, and how far. Both ends travel with every vertex because the
/// widening happens after the projection - a corner has to know which way the
/// segment runs on screen, and that is not knowable from its own position. See
/// `sketch.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SketchVertex {
    here: [f32; 3],
    there: [f32; 3],
    colour: [f32; 3],
    /// Along the segment and across it, each -1 or +1.
    offset: [f32; 2],
    half_width: f32,
}

/// What a drawing pass needs to know, and all it is allowed to know.
///
/// No model, no selection and no identity. A drawing is looked at and not
/// pointed at in this slice, and a pass that could see a pick would be a pass
/// somebody could make answer for one.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SketchUniform {
    view_projection: [f32; 16],
    viewport: [f32; 2],
    light: f32,
    padding: f32,
}

/// Per-draw uniform data, as the shader declares it.
///
/// Ninety-six bytes, and the shader's `Draw` must come to the same number: a
/// uniform binding whose size disagrees with the shader's view of it is
/// rejected when the pipeline is created, which is at least a loud place to
/// find out. See the note in `shader.wgsl` about why the pick bases are three
/// scalars and not a `vec3<u32>`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawUniform {
    transform: [f32; 16],
    colour: [f32; 4],
    pick: u32,
    pick_bases: [u32; 3],
}

/// What every draw in one frame is drawn against.
///
/// The selection lives here rather than in the per-draw uniforms, and that is
/// what makes every placement of one definition light up together: they carry
/// the same identity, so one comparison in the shader covers all of them. It
/// also means that selecting something rewrites nothing that was uploaded
/// once.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlobalsUniform {
    view_projection: [f32; 16],
    /// The identity to draw as selected, or zero for none. Zero is what the
    /// background reads as, and no definition is ever numbered zero.
    selected: u32,
    /// The face to draw as selected, or zero. Never set beside `selected`:
    /// choosing a face is choosing that face and not the part around it.
    selected_face: u32,
    /// The face the pointer is over, or zero. A face of the picture, so the
    /// same face is marked in every placement of its definition.
    hovered_face: u32,
    /// The identity the pointer is over, or zero. Kept apart from the
    /// selection because they are different states and a person must be able
    /// to tell which is which: one is a decision and the other is a question.
    hovered: u32,
    /// The topological edge the pointer is over, or zero.
    hovered_edge: u32,
    /// The topological edge that has been chosen, or zero.
    selected_edge: u32,
    /// Two scalars, written down rather than left to a compiler.
    ///
    /// The size of what is being drawn into, in pixels.
    ///
    /// The vertex identity pass needs it to turn a radius in pixels into an
    /// offset in clip space, and taking it from the uniform the camera already
    /// fills keeps that arithmetic on the same projection as the picture.
    viewport: [f32; 2],
    /// The topological vertex the pointer is over, or zero.
    hovered_vertex: u32,
    /// The topological vertex that has been chosen, or zero.
    ///
    /// Taken out of the padding beside it rather than appended: the struct was
    /// already rounded up to 112 bytes, so a chosen corner costs nothing here
    /// and neither side's layout moves. Kept apart from `hovered_vertex`
    /// because a choice and a question about one corner are two states and are
    /// drawn differently.
    selected_vertex: u32,
    corner_half_width: f32,
    mark_scale: f32,
}

// One hundred and twelve bytes, matching `Globals` in `shader.wgsl` exactly. A change to
// either that forgets the other stops the build here rather than at whichever
// driver notices first.
const _: () = assert!(std::mem::size_of::<GlobalsUniform>() == 112);

/// What a grid pass needs to know, and all it is allowed to know.
///
/// No model, no selection and no identity: a backdrop that could see any of
/// those could be made to depend on them.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GridUniform {
    view_projection: [f32; 16],
    minor: f32,
    major: f32,
    extent: f32,
    half_lines: u32,
    fade: [f32; 4],
    floor: [f32; 4],
    theme: f32,
    bottom: f32,
    padding: [f32; 2],
}

/// Distinguishes one renderer from another.
///
/// The same idea as the kernel's `SessionId`, for the same reason: a buffer
/// belongs to the device that allocated it, and handing it to another one is a
/// lifetime mistake that would otherwise surface as a driver error far from its
/// cause. Every renderer gets a value no earlier one in this process has used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RendererId(u64);

impl RendererId {
    pub(crate) fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

impl std::fmt::Display for RendererId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "renderer#{}", self.0)
    }
}

/// A device, a pipeline and the buffers a frame is drawn with.
#[derive(Debug)]
pub struct Renderer {
    faults: Option<Arc<crate::faults::Faults>>,
    style: Option<WindowStyle>,
    id: RendererId,
    /// Kept so a window's surface can be asked what it supports, and so the
    /// adapter that was checked for compatibility is the one that draws.
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The offscreen pipeline, which writes colour and identities together.
    pipeline: ModelPipelines,
    /// The offscreen pipeline that draws where faces stop. Built beside the
    /// fill, from the same shader and layout, so the two cannot disagree
    /// about where the model is.
    line_pipeline: wgpu::RenderPipeline,
    /// One pipeline per surface format met so far. A window chooses its own
    /// format and a pipeline is built for the format it is drawn into, not for
    /// the one this crate would have preferred.
    surface_pipelines: std::collections::HashMap<Target, ModelPipelines>,
    /// The same linework for a window format, learned when a window is.
    line_surface_pipelines: std::collections::HashMap<Target, wgpu::RenderPipeline>,
    /// Draws the topological edges into their own identity target. Offscreen
    /// only: a window has no such attachment and is not asked for one.
    edge_pipeline: wgpu::RenderPipeline,
    pointer_pipelines: pointer::Pipelines,
    pointer_targets: Option<pointer::Targets>,
    window_targets: Option<Attachments>,
    transfers: std::collections::HashMap<Target, wgpu::RenderPipeline>,
    corner_pipeline: wgpu::RenderPipeline,
    /// Marks the edge under the pointer, offscreen.
    edge_mark_pipeline: wgpu::RenderPipeline,
    corner_mark_pipeline: wgpu::RenderPipeline,
    /// The same mark for a window format, learned when a window is.
    edge_mark_surface_pipelines: std::collections::HashMap<Target, wgpu::RenderPipeline>,
    /// And the corner mark, learned the same way and for the same reason.
    corner_mark_surface_pipelines: std::collections::HashMap<Target, wgpu::RenderPipeline>,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    layout: wgpu::BindGroupLayout,
    /// The camera's matrix, rewritten each frame rather than reallocated.
    /// Shared by every prepared snapshot this renderer owns, which is why
    /// drawing takes `&mut self`: two frames in flight would race on it.
    globals: Buffer,
    /// The alignment a dynamic uniform offset must be a multiple of, which is a
    /// property of the device and not a constant anyone may assume.
    draw_stride: u64,
    geometry_uploads: u64,
    geometry_bytes: u64,
    resident: HashMap<ContentHash, Weak<GpuMesh>>,
    /// How many times drawings have been put on this device. Counted apart
    /// from the meshes because they are a different channel with a different
    /// life: see [`Renderer::sketch_uploads`].
    sketch_uploads: u64,
    /// The backdrop, kept beside the model's pipelines and built the same way
    /// for both targets so the window and the offscreen path cannot draw
    /// different grids.
    grid_shader: wgpu::ShaderModule,
    grid_pipeline_layout: wgpu::PipelineLayout,
    grid_pipeline: GridPipelines,
    grid_surface_pipelines: std::collections::HashMap<Target, GridPipelines>,
    grid_globals: Buffer,
    grid_bindings: wgpu::BindGroup,
    /// The drawings, kept beside the model's pipelines and built the same way
    /// for both targets so the window and the offscreen path cannot draw
    /// different sketches.
    sketch_shader: wgpu::ShaderModule,
    sketch_pipeline_layout: wgpu::PipelineLayout,
    sketch_pipeline: wgpu::RenderPipeline,
    sketch_surface_pipelines: std::collections::HashMap<Target, wgpu::RenderPipeline>,
    sketch_globals: Buffer,
    sketch_bindings: wgpu::BindGroup,
}

impl Renderer {
    /// Opens a device, or explains that there is none.
    ///
    /// A headless machine with no adapter is an ordinary condition, not a
    /// defect: the failure is returned so a caller can skip rather than
    /// panicking somewhere less obvious.
    pub fn new() -> Result<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|error| {
                CadError::unsupported(format!(
                    "no graphics adapter is available to draw with: {error}"
                ))
            })?;
        Self::on(adapter, None::<fn()>)
    }

    /// Opens a device on an adapter that can present to `surface`.
    ///
    /// The distinction matters and is not cosmetic. A machine may hold several
    /// adapters, and the first one that can compute is not always one that can
    /// put pixels in a particular window – a discrete card with no connection
    /// to the display the window is on, or a software adapter with no
    /// presentation support at all. Asking for any adapter and then handing it
    /// a surface fails later, inside the driver, with a message about neither.
    ///
    /// The surface must outlive nothing here: it is borrowed only for the
    /// question. Give it to [`WindowSurface::new`][crate::WindowSurface::new]
    /// afterwards.
    pub fn for_surface(instance: &wgpu::Instance, surface: &wgpu::Surface<'_>) -> Result<Self> {
        Self::on(Self::preferred(instance, surface)?, Some(|| {}))
    }

    /// Preserve the platform choice for the first attempt.
    pub fn preferred(
        instance: &wgpu::Instance,
        surface: &wgpu::Surface<'_>,
    ) -> Result<wgpu::Adapter> {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(surface),
            ..Default::default()
        }))
        .map_err(|error| {
            CadError::unsupported(format!(
                "no graphics adapter can present to this window: {error}"
            ))
        })
    }

    /// Enumerate fresh adapter handles. A handle that has already opened a
    /// device cannot portably be asked for another one.
    pub fn adapters(instance: &wgpu::Instance) -> Vec<wgpu::Adapter> {
        pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
    }

    /// Install callbacks before allocating even the first pipeline.
    pub fn for_window(
        adapter: wgpu::Adapter,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::on(adapter, Some(wake))
    }

    /// Consume an asynchronous fault. A destroyed device stays lost.
    pub fn check_device(&self) -> Result<()> {
        if let Some(faults) = &self.faults {
            faults.check()?;
        }
        Ok(())
    }

    fn on(adapter: wgpu::Adapter, wake: Option<impl Fn() + Send + Sync + 'static>) -> Result<Self> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ferritecad viewport"),
            ..Default::default()
        }))
        .map_err(|error| {
            CadError::rendering_because("a graphics adapter was found but refused a device", error)
        })?;

        let faults = wake.map(|wake| crate::faults::Faults::watch(&device, wake));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferritecad viewport shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ferritecad viewport bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // Both stages: the vertex stage projects with it, and the
                    // fragment stage asks it what is selected.
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        // One buffer holding every draw, walked by offset. The
                        // alternative is a bind group per draw, which is more
                        // objects to keep in step for no gain at this size.
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<DrawUniform>() as u64
                        ),
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ferritecad viewport pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        // Watched, because a device that refuses a pipeline reports it through
        // the uncaptured-error handler, which panics the process. Validation
        // is our rendering defect and an internal failure is an unsupported
        // driver; both are answers a caller can act on rather than a crash.
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let pipeline = build_pipeline(
            &device,
            &shader,
            &pipeline_layout,
            Target::single(COLOUR_FORMAT),
            true,
        );

        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferritecad grid shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("grid.wgsl").into()),
        });
        let grid_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ferritecad grid bindings"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let grid_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ferritecad grid pipeline layout"),
            bind_group_layouts: &[Some(&grid_layout)],
            immediate_size: 0,
        });
        let grid_globals = owned_buffer(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ferritecad grid globals"),
            size: std::mem::size_of::<GridUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        let grid_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ferritecad grid bind group"),
            layout: &grid_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: grid_globals.as_entire_binding(),
            }],
        });
        let grid_pipeline = build_grid_pipeline(
            &device,
            &grid_shader,
            &grid_pipeline_layout,
            Target::single(COLOUR_FORMAT),
            true,
        );
        let sketch_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferritecad sketch shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sketch.wgsl").into()),
        });
        let sketch_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ferritecad sketch bindings"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                // The vertex stage alone: the fragment stage of a drawing
                // returns the colour it was handed and asks nothing.
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let sketch_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ferritecad sketch pipeline layout"),
                bind_group_layouts: &[Some(&sketch_layout)],
                immediate_size: 0,
            });
        let sketch_globals = owned_buffer(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ferritecad sketch globals"),
            size: std::mem::size_of::<SketchUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        let sketch_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ferritecad sketch bind group"),
            layout: &sketch_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sketch_globals.as_entire_binding(),
            }],
        });
        let sketch_pipeline = build_sketch_pipeline(
            &device,
            &sketch_shader,
            &sketch_pipeline_layout,
            Target::single(COLOUR_FORMAT),
        );
        let line_pipeline = build_line_pipeline(
            &device,
            &shader,
            &pipeline_layout,
            Target::single(COLOUR_FORMAT),
            true,
        );
        let pointer_pipelines = pointer::Pipelines::new(&device, &shader, &pipeline_layout);
        let edge_pipeline = build_edge_pipeline(&device, &shader, &pipeline_layout);
        let corner_pipeline = build_corner_pipeline(&device, &shader, &pipeline_layout);
        let edge_mark_pipeline = build_edge_mark_pipeline(
            &device,
            &shader,
            &pipeline_layout,
            Target::single(COLOUR_FORMAT),
        );
        let corner_mark_pipeline = build_corner_mark_pipeline(
            &device,
            &shader,
            &pipeline_layout,
            Target::single(COLOUR_FORMAT),
        );
        // Pop both even when the inner scope caught an error. Leaving the
        // outer one installed would make a later, unrelated device error look
        // as though it belonged to this build.
        let internal_refusal = pollster::block_on(internal.pop()).map(|error| error.to_string());
        let validation_refusal =
            pollster::block_on(validation.pop()).map(|error| error.to_string());
        pipeline_refusal(validation_refusal, internal_refusal)?;

        let draw_stride = align_to(
            std::mem::size_of::<DrawUniform>() as u64,
            u64::from(device.limits().min_uniform_buffer_offset_alignment),
        );

        let globals = owned_buffer(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ferritecad viewport globals"),
            size: std::mem::size_of::<GlobalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        if let Some(faults) = &faults {
            faults.check()?;
        }
        Ok(Self {
            faults,
            style: None,
            id: RendererId::next(),
            adapter,
            device,
            queue,
            pipeline,
            line_pipeline,
            surface_pipelines: std::collections::HashMap::new(),
            line_surface_pipelines: std::collections::HashMap::new(),
            edge_pipeline,
            pointer_pipelines,
            pointer_targets: None,
            window_targets: None,
            transfers: std::collections::HashMap::new(),
            corner_pipeline,
            edge_mark_pipeline,
            corner_mark_pipeline,
            edge_mark_surface_pipelines: std::collections::HashMap::new(),
            corner_mark_surface_pipelines: std::collections::HashMap::new(),
            shader,
            pipeline_layout,
            layout,
            globals,
            draw_stride,
            geometry_uploads: 0,
            geometry_bytes: 0,
            resident: HashMap::new(),
            sketch_uploads: 0,
            grid_shader,
            grid_pipeline_layout,
            grid_pipeline,
            grid_surface_pipelines: std::collections::HashMap::new(),
            grid_globals,
            grid_bindings,
            sketch_shader,
            sketch_pipeline_layout,
            sketch_pipeline,
            sketch_surface_pipelines: std::collections::HashMap::new(),
            sketch_globals,
            sketch_bindings,
        })
    }

    pub fn id(&self) -> RendererId {
        self.id
    }

    /// The adapter this renderer draws with.
    ///
    /// A surface must be asked what *this* adapter supports, not what some
    /// other one would have.
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Draws the backdrop into a pass that has just cleared.
    ///
    /// Before the model and without writing depth, which is what makes the
    /// model win wherever it draws: a part below the plane is drawn over the
    /// lines rather than hidden by them.
    fn draw_grid(
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        bindings: &wgpu::BindGroup,
    ) {
        let per_axis = 2 * ferritecad_viewport::HALF_LINES + 1;
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bindings, &[]);
        // Two vertices per line, two axes' worth of lines, and no buffer: the
        // shader derives every position from the vertex number.
        pass.draw(0..(per_axis * 2 * 2), 0..1);
    }

    /// Prepares the drawings' view of the camera.
    ///
    /// The same [`Camera::view_projection`] the model and the grid go through,
    /// written into a buffer of its own because a drawing pass is given
    /// nothing else - no selection, no identity, no per-draw transform. The
    /// viewport size rides along because that is what turns a width in pixels
    /// into an offset in clip space; it is not a second camera and computes
    /// nothing about where the world is.
    fn write_sketch(&self, camera: &Camera, viewport: [f32; 2]) {
        self.queue.write_buffer(
            &self.sketch_globals,
            0,
            bytemuck::bytes_of(&SketchUniform {
                view_projection: camera.view_projection(),
                viewport,
                light: f32::from(self.style.is_some_and(|s| s.light)),
                padding: 0.,
            }),
        );
    }

    /// Writes what every draw in the coming frame is drawn against.
    ///
    /// A selection from another snapshot selects nothing. The identity a pick
    /// carries is only meaningful inside the snapshot that issued it, and the
    /// same number in another one names a different definition – so the
    /// snapshot about to be drawn is asked, and an answer it does not
    /// recognise becomes no selection at all.
    fn write_globals(
        &self,
        camera: &Camera,
        prepared: &PreparedSnapshot,
        selected: Marked,
        hovered: Hovered,
        viewport: [f32; 2],
        corner_half_width: f32,
    ) {
        // Every identity asked of the picture about to be drawn, and by the
        // same question. A number that named a definition of some other
        // picture would otherwise light up whichever one occupies it here.
        let snapshot = prepared.snapshot();
        // The rule, asked once and before the raw values shadow their marks:
        // an edge the choice already covers is not marked, so the shader is
        // never told to mark one.
        let marked_edge =
            Self::marked_edge(snapshot, selected, hovered).map_or(0, |edge| edge.to_raw());
        // The corner rules, asked here for the same reason: a question the
        // choice already covers is not written into the uniform at all, so the
        // shader cannot mark it however the passes are arranged.
        let hovered_vertex =
            Self::marked_vertex(snapshot, selected, hovered).map_or(0, |vertex| vertex.to_raw());
        let selected_vertex =
            Self::chosen_vertex(snapshot, selected).map_or(0, |vertex| vertex.to_raw());
        let (selected, selected_face, selected_edge) = match selected.known_to(snapshot) {
            Marked::Nothing => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Marked::Definition(pick) => (
                pick.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Marked::Face(face) => (
                PickId::NOTHING.to_raw(),
                face.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Marked::Edge(edge) => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                edge.to_raw(),
            ),
            // A chosen corner uses its dedicated field above rather than any
            // of the definition, face and edge fields in this tuple: choosing
            // a corner chooses that corner and not the line or part it is on.
            Marked::Vertex(_) => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
        };
        let (hovered, hovered_face, hovered_edge) = match hovered.known_to(snapshot) {
            Hovered::Nothing => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Hovered::Definition(pick) => (
                pick.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Hovered::Face(face) => (
                PickId::NOTHING.to_raw(),
                face.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
            Hovered::Edge(_) => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                marked_edge,
            ),
            // A vertex uses its dedicated fields above rather than any of the
            // definition, face and edge fields in this tuple.
            Hovered::Vertex(_) => (
                PickId::NOTHING.to_raw(),
                FacePickId::NOTHING.to_raw(),
                EdgePickId::NOTHING.to_raw(),
            ),
        };
        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&GlobalsUniform {
                view_projection: camera.view_projection(),
                selected,
                selected_face,
                hovered_face,
                hovered,
                hovered_edge,
                selected_edge,
                viewport,
                hovered_vertex,
                selected_vertex,
                corner_half_width,
                mark_scale: self.style.map_or(0., |s| s.pixels_per_point),
            }),
        );
    }

    /// The largest texture this device will make, which is also the largest
    /// window it can be asked to fill.
    pub fn max_texture_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Draws a prepared snapshot into a view somebody else owns.
    ///
    /// Used for a window, whose texture comes from its surface and is presented
    /// rather than read back. The geometry is the geometry that was prepared;
    /// nothing is uploaded here.
    ///
    /// Identities are not written on this path. A window frame is drawn many
    /// times a second and a pick is asked for when somebody clicks, so paying
    /// for the second on every one of the first would be paying continuously
    /// for something wanted occasionally. Picking renders offscreen, through
    /// [`Self::render`], at the same camera.
    ///
    /// The model is drawn into `region` and nowhere else on the target. The
    /// whole target is cleared, so what is outside the region is the clear
    /// colour for an interface to cover; the viewport maps the camera's clip
    /// space onto the region, and the scissor rectangle keeps anything the
    /// viewport transform does not bound - a wide line, a marker - from
    /// reaching a neighbouring panel. The camera must have the region's size:
    /// its aspect ratio is the one thing that would stretch the model, so a
    /// disagreement is refused rather than drawn.
    ///
    /// An empty region draws nothing but the clear.
    // Eight of these are one thing each: what to draw, from where, what is
    // chosen, where to put it, and the facts about that target. A struct built
    // at the one call site would hide the count rather than reduce it.
    #[expect(clippy::too_many_arguments, reason = "see above")]
    pub fn draw_into(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        region: PixelRect,
    ) -> Result<()> {
        let target = Target::window(&self.adapter, format);
        self.draw_window(
            prepared, camera, selected, hovered, visibility, view, target, width, height, region,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "same scene and region as draw_into"
    )]
    fn draw_window(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        view: &wgpu::TextureView,
        format: Target,
        width: u32,
        height: u32,
        region: PixelRect,
    ) -> Result<()> {
        self.require_own(prepared)?;
        if u64::from(region.x()) + u64::from(region.width()) > u64::from(width)
            || u64::from(region.y()) + u64::from(region.height()) > u64::from(height)
        {
            return Err(CadError::rendering(format!(
                "the viewport region {}x{} at ({}, {}) does not lie inside the {width}x{height} target",
                region.width(),
                region.height(),
                region.x(),
                region.y()
            )));
        }
        if !region.is_empty()
            && (camera.width(), camera.height()) != (region.width(), region.height())
        {
            return Err(CadError::rendering(format!(
                "the camera is {}x{} but the viewport region is {}x{}: drawing through one \
                 and pointing through the other would stretch the model",
                camera.width(),
                camera.height(),
                region.width(),
                region.height()
            )));
        }

        self.ensure_surface_pipeline(format)?;
        // After closing the last document the window still needs depth,
        // but no pointer storage should survive the return to an empty view.
        if prepared.snapshot().draws().is_empty() {
            self.pointer_targets = None;
        }
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self
            .window_targets
            .as_ref()
            .is_some_and(|t| !t.matches(format, extent))
        {
            // Release the old pair before allocating the replacement on resize.
            self.window_targets = None;
        }
        // The size the camera projects to, which is the region's and not the
        // target's: a line's width in pixels is a width in the picture's.
        let viewport = [region.width() as f32, region.height() as f32];
        let drawn = !region.is_empty();
        if drawn {
            self.write_globals(
                camera,
                prepared,
                selected,
                hovered,
                viewport,
                INSPECTION_VERTEX_HALF_WIDTH_PIXELS,
            );
        }
        let grid = drawn && self.write_floor(camera, prepared.snapshot(), visibility);
        if drawn {
            self.write_sketch(camera, viewport);
        }

        let transfer = self.transfers.get(&format);
        let attachments = self
            .window_targets
            .get_or_insert_with(|| Attachments::new(&self.device, format, extent, transfer));
        let depth_view = attachments.depth.create_view(&Default::default());
        let colour = attachments
            .colour
            .as_ref()
            .map(|t| t.create_view(&Default::default()));

        let resolved = attachments
            .resolved
            .as_ref()
            .map(|t| t.create_view(&Default::default()));
        let destination = resolved.as_ref().unwrap_or(view);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ferritecad viewport window frame"),
            });
        'scene: {
            let pipeline = self
                .surface_pipelines
                .get(&format)
                .expect("the pipeline for this format was just ensured");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport window pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: colour.as_ref().unwrap_or(destination),
                    depth_slice: None,
                    resolve_target: colour.as_ref().map(|_| destination),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: if colour.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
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
            if !drawn {
                // Nothing to draw into: the clear is the whole frame.
                break 'scene;
            }
            pass.set_viewport(
                region.x() as f32,
                region.y() as f32,
                region.width() as f32,
                region.height() as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(region.x(), region.y(), region.width(), region.height());

            if grid || self.style.is_some() {
                let grid_pipeline = self
                    .grid_surface_pipelines
                    .get(&format)
                    .expect("the grid pipeline for this format was just ensured");
                if self.style.is_some() {
                    grid_pipeline.background(&mut pass, &self.grid_bindings);
                }
                if grid {
                    Self::draw_grid(&mut pass, &grid_pipeline.lines, &self.grid_bindings);
                }
            }

            Self::draw_model(&mut pass, prepared, visibility, self.draw_stride, pipeline);

            // Last, over the surfaces they bound and behind anything nearer.
            let line_pipeline = self
                .line_surface_pipelines
                .get(&format)
                .expect("the line pipeline for this format was just ensured");
            pass.set_pipeline(line_pipeline);
            Self::draw_lines(&mut pass, prepared, visibility, self.draw_stride);

            if let (Some(ghost), Some(pipelines)) = (&prepared.ghost, &pipeline.ghost) {
                ghost.draw(&mut pass, self.draw_stride, pipelines);
            }

            // The document's drawings, over the model and under the marks,
            // exactly where the readback puts them and through the very same
            // call. A window's pass is colour-only already, so the drawings
            // need no pass of their own here.
            if let Some(sketch) = prepared.sketch.as_ref() {
                let sketch_pipeline = self
                    .sketch_surface_pipelines
                    .get(&format)
                    .expect("the sketch pipeline for this format was just ensured");
                Self::draw_sketches(&mut pass, sketch_pipeline, &self.sketch_bindings, sketch);
            }

            if self.style.is_some() {
                pipeline.marks.as_ref().expect("colour pass").draw(
                    &mut pass,
                    prepared,
                    visibility,
                    self.draw_stride,
                    selected,
                    hovered,
                );
                break 'scene;
            }
            // And the marked edge over all of it, from the same stream and
            // the same rule the readback uses. A window pass is colour-only
            // already, so the mark needs no pass of its own here.
            if Self::marked_edge(prepared.snapshot(), selected, hovered).is_some()
                || Self::chosen_edge(prepared.snapshot(), selected).is_some()
            {
                let mark_pipeline = self
                    .edge_mark_surface_pipelines
                    .get(&format)
                    .expect("the edge mark pipeline for this format was just ensured");
                pass.set_pipeline(mark_pipeline);
                Self::draw_edges(&mut pass, prepared, visibility, self.draw_stride);
            }

            // And the chosen corner and the one under the pointer, by the same
            // rule and from the same stream the readback uses.
            if Self::marked_vertex(prepared.snapshot(), selected, hovered).is_some()
                || Self::chosen_vertex(prepared.snapshot(), selected).is_some()
            {
                let corner_pipeline = self
                    .corner_mark_surface_pipelines
                    .get(&format)
                    .expect("the vertex mark pipeline for this format was just ensured");
                pass.set_pipeline(corner_pipeline);
                Self::draw_corners(&mut pass, prepared, visibility, self.draw_stride);
            }
        }
        if let Some(pipeline) = transfer {
            attachments.present(&mut encoder, pipeline, view);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// What a window frame looks like, read back.
    ///
    /// Use the single-sample window path so every pixel can be compared with
    /// the offscreen identity pass. A multisampled window blends boundary pixels.
    /// `target` is the size of the window's texture and `region` the part of it
    /// the model is drawn into; the colour is linear RGBA, the clear colour
    /// everywhere else.
    // Seven of these are one thing each, as for `draw_into`, which this is the
    // readable twin of.
    #[expect(clippy::too_many_arguments, reason = "see above")]
    pub fn draw_window_image(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        target: (u32, u32),
        region: PixelRect,
    ) -> Result<WindowImage> {
        let (width, height) = target;
        if width == 0 || height == 0 {
            return Err(CadError::input("a window image needs an area to draw into"));
        }
        let layout = self.validate_frame(width, height)?;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.target("ferritecad window image", extent, COLOUR_FORMAT);
        let view = texture.create_view(&Default::default());
        self.draw_window(
            prepared,
            camera,
            selected,
            hovered,
            visibility,
            &view,
            Target::single(COLOUR_FORMAT),
            width,
            height,
            region,
        )?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ferritecad window image readback"),
            });
        let readback = self.readback(&mut encoder, &texture, extent, layout);
        self.queue.submit(Some(encoder.finish()));
        let colour = self.take(readback, height, layout)?;
        Ok(WindowImage {
            width,
            height,
            colour,
        })
    }

    /// Queue a display-only displacement. The matching restore follows the
    /// frame submission, before the next frame or identity readback.
    pub(crate) fn translate_draw(
        &self,
        prepared: &PreparedSnapshot,
        definition: usize,
        offset: [f32; 3],
    ) -> Result<()> {
        self.require_own(prepared)?;
        for (index, draw) in prepared.snapshot.draws().iter().enumerate() {
            if draw.mesh == definition {
                let column: [f32; 3] = std::array::from_fn(|i| draw.transform[12 + i] + offset[i]);
                let at = self.draw_stride * index as u64 + 12 * 4;
                self.queue
                    .write_buffer(&prepared.draws, at, bytemuck::bytes_of(&column));
                if let Some(section) = &prepared.section {
                    self.queue
                        .write_buffer(&section.uniforms, at, bytemuck::bytes_of(&column));
                }
            }
        }
        Ok(())
    }

    /// Refuses buffers that live on another device.
    ///
    /// One definition, used by the offscreen path and the window one alike. A
    /// second copy would be a second thing to keep in step, and the one that
    /// drifted would be whichever is harder to reach from a test.
    fn require_own(&self, prepared: &PreparedSnapshot) -> Result<()> {
        self.check_device()?;
        if prepared.renderer != self.id {
            return Err(CadError::rendering(format!(
                "this snapshot was prepared by {} and cannot be drawn by {}: its buffers \
                 belong to the other device",
                prepared.renderer, self.id
            )));
        }
        Ok(())
    }

    /// Hands a drawn surface texture to the compositor.
    /// Draws every visible definition of a prepared picture, in order.
    ///
    /// One loop, called by the window path and by the offscreen one, so a
    /// definition that is not drawn in a window cannot still be drawn into the
    /// identities a click reads. A hidden definition is skipped rather than
    /// dimmed: what is not drawn writes no colour, no identity and no face,
    /// which is the whole of what hiding means here.
    fn draw_model(
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
        pipelines: &ModelPipelines,
    ) {
        if let Some(section) = &prepared.section {
            pass.set_pipeline(&pipelines.cap);
            section.draw_caps(pass, prepared, visibility, stride);
        }
        pass.set_pipeline(&pipelines.surface);
        let hidden = visibility.hidden_in(prepared.snapshot());
        // In the order the snapshot lists them. A renderer that sorted to save
        // state changes would make two frames of one model differ.
        for (index, item) in prepared.snapshot.draws().iter().enumerate() {
            if hidden.get(item.mesh).copied().unwrap_or(false) {
                continue;
            }
            let Some(mesh) = prepared.mesh(index, item.mesh) else {
                continue;
            };
            if mesh.index_count == 0 {
                continue;
            }
            pass.set_bind_group(0, &prepared.bindings, &[(index as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, mesh.faces.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, index as u32..index as u32 + 1);
        }
    }

    /// Draws where every visible definition's faces stop, in the same order.
    ///
    /// The same visibility, the same placements and the same vertices as the
    /// fill: a definition that is not drawn has no boundary drawn either, and
    /// a definition placed twice has its boundary drawn twice. Called after
    /// the fill so that a line is over the surface it belongs to and behind
    /// anything nearer.
    fn draw_lines(
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
    ) {
        let hidden = visibility.hidden_in(prepared.snapshot());
        for (index, item) in prepared.snapshot.draws().iter().enumerate() {
            if hidden.get(item.mesh).copied().unwrap_or(false) {
                continue;
            }
            let Some(mesh) = prepared.mesh(index, item.mesh) else {
                continue;
            };
            if mesh.line_index_count == 0 {
                continue;
            }
            pass.set_bind_group(0, &prepared.bindings, &[(index as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, mesh.faces.slice(..));
            pass.set_index_buffer(mesh.lines.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.line_index_count, 0, 0..1);
        }
    }

    /// Draws every visible definition's topological edges, in the same order.
    ///
    /// The same visibility and the same placements as the fill, for the same
    /// reasons: a definition that is not drawn leaves no edge identity behind,
    /// and a definition placed twice answers with the same edge identities in
    /// both places, because an edge belongs to a definition and not to an
    /// occurrence of one.
    ///
    /// One draw per placement rather than one per edge. What distinguishes the
    /// edges is in the vertex stream, so the whole of a definition's linework
    /// is one call however many edges it has.
    fn draw_edges(
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
    ) {
        let hidden = visibility.hidden_in(prepared.snapshot());
        for (index, item) in prepared.snapshot.draws().iter().enumerate() {
            if hidden.get(item.mesh).copied().unwrap_or(false) {
                continue;
            }
            let Some(mesh) = prepared.mesh(index, item.mesh) else {
                continue;
            };
            if mesh.edge_vertex_count == 0 {
                continue;
            }
            pass.set_bind_group(0, &prepared.bindings, &[(index as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, mesh.edges.slice(..));
            pass.draw(0..mesh.edge_vertex_count, 0..1);
        }
    }

    /// Every corner footprint of every visible placement.
    ///
    /// The same placement loop the model and the edges use, so a corner is
    /// drawn wherever its definition is and nowhere it is not. A hidden
    /// definition contributes nothing, which is what leaves the target empty
    /// there rather than leaving a stale answer.
    fn draw_corners(
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
    ) {
        let hidden = visibility.hidden_in(prepared.snapshot());
        for (index, item) in prepared.snapshot.draws().iter().enumerate() {
            if hidden.get(item.mesh).copied().unwrap_or(false) {
                continue;
            }
            let Some(mesh) = prepared.mesh(index, item.mesh) else {
                continue;
            };
            if mesh.corner_vertex_count == 0 {
                continue;
            }
            pass.set_bind_group(0, &prepared.bindings, &[(index as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, mesh.corners.slice(..));
            pass.draw(0..mesh.corner_vertex_count, 0..1);
        }
    }

    /// Which edge, if any, this frame marks under the pointer.
    ///
    /// A question loses to a decision wherever the two are about the same
    /// geometry, and this is the whole of that rule. A part that has been
    /// chosen keeps its chosen look, so an edge of it is not marked; a face
    /// that has been chosen keeps its chosen look, so an edge bounding it is
    /// not marked either. An edge of the same part that does not bound the
    /// chosen face is marked, because nothing about it overlaps the choice,
    /// and a choice made in another part does not reach here at all.
    ///
    /// Adjacency is asked of the picture, which reads it out of the packed
    /// partition. It is a property of the edge rather than of either side of
    /// it, so the answer cannot depend on which of two coincident face-side
    /// lines happened to be drawn last.
    /// Which topological vertex, if any, this frame marks under the pointer.
    ///
    /// A question about a corner survives only where the selection does not
    /// already cover that very corner. Overlap is read from the packed facts,
    /// never from where things landed on screen: a chosen part covers its own
    /// corners, a chosen face covers the corners it touches, and a chosen edge
    /// covers only the corners that end it. A chosen edge of the same part that
    /// this corner does not end leaves the question alone, and so does any
    /// selection in another definition.
    // DeviceExt::create_buffer_init expects a successful mapping even after
    // an allocation error. Keep this upload fallible on a lost or full device.
    fn upload_buffer(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> Result<Buffer> {
        let size = (desc.contents.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: desc.label,
            usage: desc.usage,
            size,
            mapped_at_creation: size != 0,
        });
        self.check_device()?;
        if size != 0 {
            buffer
                .get_mapped_range_mut(..)
                .map_err(|e| CadError::rendering_because("mapping a graphics buffer", e))?
                .slice(..desc.contents.len())
                .copy_from_slice(desc.contents);
            buffer.unmap();
        }
        Ok(owned_buffer(buffer))
    }

    /// Turns drawings into the vertices a device rasterises, once.
    ///
    /// A document with nothing to draw gets no buffer at all rather than an
    /// empty one, which is what lets a picture with no drawing behind it run
    /// exactly the passes it ran before drawings existed.
    fn upload_sketches(&mut self, drawings: &[SketchDrawing]) -> Result<Option<GpuSketch>> {
        let vertices = sketch_stream(drawings)?;
        if vertices.is_empty() {
            return Ok(None);
        }
        let vertex_count = vertices.len() as u32;
        let buffer = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
            label: Some("ferritecad viewport sketch vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        })?;
        Ok(Some(GpuSketch {
            vertices: buffer,
            vertex_count,
        }))
    }

    /// Draws a picture's drawings, in whichever pass is given.
    ///
    /// One statement of what drawing a sketch is, called by the window and by
    /// the readback. Two similar loops would be two places for a stroke width,
    /// a bind group or a vertex range to drift, and the one that drifted would
    /// be whichever is harder to reach from a test.
    fn draw_sketches(
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        bindings: &wgpu::BindGroup,
        sketch: &GpuSketch,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bindings, &[]);
        pass.set_vertex_buffer(0, sketch.vertices.slice(..));
        pass.draw(0..sketch.vertex_count, 0..1);
    }

    fn marked_vertex(
        snapshot: &RenderSnapshot,
        selected: Marked,
        hovered: Hovered,
    ) -> Option<VertexPickId> {
        let Hovered::Vertex(vertex) = hovered.known_to(snapshot) else {
            return None;
        };
        match selected.known_to(snapshot) {
            Marked::Nothing => Some(vertex),
            Marked::Definition(pick) => (snapshot.definition(pick)
                != snapshot.definition_of_vertex(vertex))
            .then_some(vertex),
            Marked::Face(face) => (!snapshot.vertex_touches_face(vertex, face)).then_some(vertex),
            Marked::Edge(edge) => (!snapshot.vertex_ends_edge(vertex, edge)).then_some(vertex),
            // A chosen corner covers exactly itself. Pointing at the corner
            // that is already chosen asks nothing new; pointing at any other
            // corner is still a question worth answering.
            Marked::Vertex(chosen) => (chosen != vertex).then_some(vertex),
        }
    }

    fn marked_edge(
        snapshot: &RenderSnapshot,
        selected: Marked,
        hovered: Hovered,
    ) -> Option<EdgePickId> {
        let Hovered::Edge(edge) = hovered.known_to(snapshot) else {
            return None;
        };
        match selected.known_to(snapshot) {
            Marked::Nothing => Some(edge),
            Marked::Definition(pick) => {
                (snapshot.definition(pick) != snapshot.definition_of_edge(edge)).then_some(edge)
            }
            Marked::Face(face) => (!snapshot.edge_bounds_face(edge, face)).then_some(edge),
            // The chosen edge is drawn as chosen, so a question about it is
            // not asked again in another colour. A question about a different
            // edge of the same part is still worth answering.
            Marked::Edge(chosen) => (chosen != edge).then_some(edge),
            // A chosen corner is a point, and an edge is a line. The two
            // overlap in at most the corner's own few pixels, so a question
            // about an edge that merely ends at the chosen corner is still
            // answered along the whole of that edge.
            Marked::Vertex(_) => Some(edge),
        }
    }

    /// Which edge, if any, this frame draws as chosen.
    fn chosen_edge(snapshot: &RenderSnapshot, selected: Marked) -> Option<EdgePickId> {
        match selected.known_to(snapshot) {
            Marked::Edge(edge) => Some(edge),
            _ => None,
        }
    }

    /// Which topological vertex, if any, this frame draws as chosen.
    ///
    /// Resolved against the picture about to be drawn, exactly as the chosen
    /// edge is: a corner of another picture, or of one that has been replaced,
    /// is chosen nowhere here.
    fn chosen_vertex(snapshot: &RenderSnapshot, selected: Marked) -> Option<VertexPickId> {
        match selected.known_to(snapshot) {
            Marked::Vertex(vertex) => Some(vertex),
            _ => None,
        }
    }

    pub(crate) fn present(&self, texture: wgpu::SurfaceTexture) {
        self.queue.present(texture);
    }

    /// Builds the pipeline for a window format, once per format and sample count.
    fn ensure_surface_pipeline(&mut self, format: Target) -> Result<()> {
        let transfer = format
            .encode_into
            .filter(|_| !self.transfers.contains_key(&format));
        let needs_model = !self.surface_pipelines.contains_key(&format);
        let needs_grid = !self.grid_surface_pipelines.contains_key(&format);
        let needs_lines = !self.line_surface_pipelines.contains_key(&format);
        let needs_marks = !self.edge_mark_surface_pipelines.contains_key(&format);
        let needs_corner_marks = !self.corner_mark_surface_pipelines.contains_key(&format);
        let needs_sketches = !self.sketch_surface_pipelines.contains_key(&format);
        // Every one of the six, including the corner mark and the drawings.
        // Today the six maps
        // move together - they are written only here and only after the single
        // refusal check below, so either all the requested pipelines are
        // published or none are - which makes leaving one out of this condition
        // unreachable rather than wrong. It is named here anyway: the invariant
        // that makes the omission harmless is not stated anywhere the compiler
        // can see, and the next map added to this function would inherit the
        // trap. `the_window_learns_every_pipeline_for_a_format_together` is
        // what holds the invariant itself.
        if transfer.is_none()
            && !needs_model
            && !needs_grid
            && !needs_lines
            && !needs_marks
            && !needs_corner_marks
            && !needs_sketches
        {
            return Ok(());
        }

        // Surface formats are learned only after a window exists, so these
        // pipelines are necessarily lazy. Watch them just like the offscreen
        // pipelines: a validation failure is our rendering defect, while an
        // internal driver refusal is an unsupported adapter. Neither belongs
        // in wgpu's uncaptured-error handler, which would panic the process.
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let display = transfer.map(|output| window::pipeline(&self.device, output));
        let model = needs_model.then(|| {
            build_pipeline(
                &self.device,
                &self.shader,
                &self.pipeline_layout,
                format,
                // No identity target: see `draw_into`.
                false,
            )
        });
        let grid = needs_grid.then(|| {
            build_grid_pipeline(
                &self.device,
                &self.grid_shader,
                &self.grid_pipeline_layout,
                format,
                false,
            )
        });
        let lines = needs_lines.then(|| {
            build_line_pipeline(
                &self.device,
                &self.shader,
                &self.pipeline_layout,
                format,
                false,
            )
        });
        let marks = needs_marks.then(|| {
            build_edge_mark_pipeline(&self.device, &self.shader, &self.pipeline_layout, format)
        });
        let corner_marks = needs_corner_marks.then(|| {
            build_corner_mark_pipeline(&self.device, &self.shader, &self.pipeline_layout, format)
        });
        let sketches = needs_sketches.then(|| {
            build_sketch_pipeline(
                &self.device,
                &self.sketch_shader,
                &self.sketch_pipeline_layout,
                format,
            )
        });
        let internal_refusal = pollster::block_on(internal.pop()).map(|error| error.to_string());
        let validation_refusal =
            pollster::block_on(validation.pop()).map(|error| error.to_string());
        pipeline_refusal(validation_refusal, internal_refusal)?;

        // Publish none until every requested pipeline was accepted. A retry
        // after a refusal therefore starts from one coherent state.
        if let Some(pipeline) = display {
            self.transfers.insert(format, pipeline);
        }
        if let Some(model) = model {
            self.surface_pipelines.insert(format, model);
        }
        if let Some(grid) = grid {
            self.grid_surface_pipelines.insert(format, grid);
        }
        if let Some(lines) = lines {
            self.line_surface_pipelines.insert(format, lines);
        }
        if let Some(marks) = marks {
            self.edge_mark_surface_pipelines.insert(format, marks);
        }
        if let Some(corner_marks) = corner_marks {
            self.corner_mark_surface_pipelines
                .insert(format, corner_marks);
        }
        if let Some(sketches) = sketches {
            self.sketch_surface_pipelines.insert(format, sketches);
        }
        Ok(())
    }

    /// How many mesh buffers this renderer has uploaded.
    ///
    /// Exposed so "the geometry is uploaded once" can be asserted from outside
    /// rather than believed. The kernel adapter offers `live_shape_count` for
    /// the same reason: an ownership claim nobody can check is a comment.
    pub fn geometry_uploads(&self) -> u64 {
        self.geometry_uploads
    }

    /// Bytes allocated for uploaded geometry, including alignment and empty buffers.
    pub fn geometry_bytes(&self) -> u64 {
        self.geometry_bytes
    }

    /// Buffer allocations still owned by keyed prepared scenes on this device.
    pub fn resident_geometry_buffers(&self) -> usize {
        self.resident
            .values()
            .filter(|entry| entry.strong_count() != 0)
            .count()
            * 6
    }

    /// How many times this renderer has put a document's drawings on the
    /// device.
    ///
    /// Its own count rather than a wider reading of
    /// [`Self::geometry_uploads`], which is documented as mesh buffers and
    /// would stop meaning that. One upload per accepted
    /// [`Self::prepare_sketches`], whatever the drawings turn out to contain,
    /// so "the drawings are uploaded once and a frame uploads nothing" is a
    /// number anyone can read rather than a claim in a comment.
    pub fn sketch_uploads(&self) -> u64 {
        self.sketch_uploads
    }

    /// Uploads the drawings that belong beside a prepared picture.
    ///
    /// Consuming and returning rather than taking `&mut`: a picture with its
    /// drawings and the same picture without them are two different things to
    /// draw, and a caller that meant the first must not be left holding the
    /// second. A second call rather than an argument to [`Self::prepare`],
    /// because a picture and the drawings behind it are two channels of one
    /// load that fail separately - and both happen before anything is
    /// committed, so a refusal here leaves the caller with neither.
    ///
    /// Everything the camera does not decide happens here and once. A frame
    /// writes a matrix and runs a pass; no vertex is built or uploaded again,
    /// which is what [`Self::sketch_uploads`] is there to show.
    pub fn prepare_sketches(
        &mut self,
        mut prepared: PreparedSnapshot,
        drawings: &[SketchDrawing],
    ) -> Result<PreparedSnapshot> {
        self.replace_sketches(&mut prepared, drawings)?;
        Ok(prepared)
    }

    /// Replaces resident drawings on a tool transition, keeping the prepared solids.
    /// A failed upload leaves the old drawings intact. Frames never call this method.
    pub fn replace_sketches(
        &mut self,
        prepared: &mut PreparedSnapshot,
        drawings: &[SketchDrawing],
    ) -> Result<()> {
        self.check_device()?;
        self.require_own(prepared)?;
        let sketch = self.upload_sketches(drawings)?;
        prepared.sketch = sketch;
        self.sketch_uploads += 1;
        Ok(())
    }

    /// Uploads a snapshot's geometry and keeps it on the device.
    ///
    /// Everything that does not depend on the camera happens here and once:
    /// vertex and index buffers, the per-draw uniforms, and the bindings that
    /// tie them to this renderer's camera buffer. Drawing the result again
    /// costs a matrix write and a pass.
    ///
    /// The result belongs to this renderer. Another one will refuse it – see
    /// [`Self::render`].
    pub fn prepare(&mut self, snapshot: Arc<RenderSnapshot>) -> Result<PreparedSnapshot> {
        self.prepare_keyed(snapshot, &[])
    }

    fn draw_bindings(
        &self,
        snapshot: &RenderSnapshot,
        draw_buffer_size: usize,
        colour: impl Fn(usize, [f32; 4]) -> [f32; 4],
    ) -> Result<(wgpu::BindGroup, Buffer)> {
        // Every draw's uniform data in one buffer, each at a device-aligned
        // offset. An empty snapshot still needs one stride of buffer, because a
        // zero-sized uniform buffer is not a thing a device will bind.
        let mut draw_bytes = Vec::new();
        draw_bytes
            .try_reserve_exact(draw_buffer_size)
            .map_err(|error| CadError::rendering_because("allocating draw uniforms", error))?;
        draw_bytes.resize(draw_buffer_size, 0);
        for (index, item) in snapshot.draws().iter().enumerate() {
            let uniform = DrawUniform {
                transform: item.transform,
                colour: colour(index, item.colour),
                pick: item.pick.to_raw(),
                pick_bases: snapshot.meshes()[item.mesh].pick_bases(),
            };
            let at = index * self.draw_stride as usize;
            draw_bytes[at..at + std::mem::size_of::<DrawUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&uniform));
        }
        let draws = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
            label: Some("ferritecad viewport draws"),
            contents: &draw_bytes,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        })?;

        let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ferritecad viewport bindings"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &draws,
                        offset: 0,
                        size: wgpu::BufferSize::new(std::mem::size_of::<DrawUniform>() as u64),
                    }),
                },
            ],
        });

        Ok((bindings, draws))
    }

    /// Shares immutable definition buffers while any prepared scene still owns them.
    pub fn prepare_keyed(
        &mut self,
        snapshot: Arc<RenderSnapshot>,
        keys: &[Option<ContentHash>],
    ) -> Result<PreparedSnapshot> {
        self.check_device()?;
        if !keys.is_empty() && keys.len() != snapshot.meshes().len() {
            return Err(CadError::rendering("the mesh keys do not match the scene"));
        }
        self.resident
            .retain(|_, buffers| buffers.strong_count() != 0);
        let draw_buffer_size = self.validate_snapshot(&snapshot)?;

        let (bindings, _draws) =
            self.draw_bindings(&snapshot, draw_buffer_size, |_, colour| colour)?;
        // One vertex and one index buffer per packed mesh.
        let mut meshes = Vec::new();
        meshes
            .try_reserve_exact(snapshot.meshes().len())
            .map_err(|error| CadError::rendering_because("recording mesh buffers", error))?;
        for (index, mesh) in snapshot.meshes().iter().enumerate() {
            let key = keys.get(index).copied().flatten();
            if let Some(buffers) = key.and_then(|k| self.resident.get(&k)?.upgrade()) {
                meshes.push(buffers);
                continue;
            }
            let vertices = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport vertices"),
                contents: bytemuck::cast_slice(mesh.vertices()),
                usage: wgpu::BufferUsages::VERTEX,
            })?;
            let indices = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport indices"),
                contents: bytemuck::cast_slice(mesh.indices()),
                usage: wgpu::BufferUsages::INDEX,
            })?;
            // Which face each vertex belongs to, beside the vertices rather
            // than woven into them: the positions and normals keep the layout
            // every other part of this crate agrees on, and a face is one more
            // buffer whose contents were decided when the picture was packed.
            let base = mesh.pick_bases()[0];
            let local_faces: Vec<u32> = mesh
                .faces_of_vertices()
                .iter()
                .map(|&face| if face == 0 { 0 } else { face - base })
                .collect();
            let faces = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport faces"),
                contents: bytemuck::cast_slice(&local_faces),
                usage: wgpu::BufferUsages::VERTEX,
            })?;
            // Where the faces stop, decided when the picture was packed and
            // uploaded here once with everything else. An empty buffer is not
            // a buffer, so a mesh with no boundary carries none.
            let lines = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport face boundaries"),
                contents: bytemuck::cast_slice(if mesh.line_indices().is_empty() {
                    &[0u32]
                } else {
                    mesh.line_indices()
                }),
                usage: wgpu::BufferUsages::INDEX,
            })?;
            // The topological edges, expanded so that each segment carries
            // its own two ends. Built here, once, from the partition the
            // picture was packed with: no position is matched against another,
            // and nothing the kernel called an edge is uploaded — only the
            // number this picture gave it.
            let edge_vertices = edge_stream(mesh)?;
            let edge_vertex_count = edge_vertices.len() as u32;
            let edges = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport edge identities"),
                contents: if edge_vertices.is_empty() {
                    // A zero-sized buffer is not a buffer. Nothing draws
                    // from this one: the count above is what decides.
                    bytemuck::bytes_of(&EdgeVertex {
                        position: [0.0; 3],
                        edge: 0,
                    })
                } else {
                    bytemuck::cast_slice(&edge_vertices)
                },
                usage: wgpu::BufferUsages::VERTEX,
            })?;
            // The corner footprints, uploaded once here with everything else.
            // Nothing is built or uploaded per frame.
            let corner_vertices = corner_stream(mesh)?;
            let corner_vertex_count = corner_vertices.len() as u32;
            let corners = self.upload_buffer(&wgpu::util::BufferInitDescriptor {
                label: Some("ferritecad viewport vertex identities"),
                contents: if corner_vertices.is_empty() {
                    // A zero-sized buffer is not a buffer. Nothing draws
                    // from this one: the count above is what decides.
                    bytemuck::bytes_of(&CornerVertex {
                        position: [0.0; 3],
                        vertex: 0,
                        offset: [0.0; 2],
                    })
                } else {
                    bytemuck::cast_slice(&corner_vertices)
                },
                usage: wgpu::BufferUsages::VERTEX,
            })?;
            self.geometry_bytes += vertices.size()
                + indices.size()
                + faces.size()
                + lines.size()
                + edges.size()
                + corners.size();
            let buffers = Arc::new(GpuMesh {
                vertices,
                faces,
                indices,
                index_count: mesh.indices().len() as u32,
                lines,
                line_index_count: mesh.line_indices().len() as u32,
                edges,
                edge_vertex_count,
                corners,
                corner_vertex_count,
            });
            if let Some(key) = key {
                self.resident.insert(key, Arc::downgrade(&buffers));
            }
            meshes.push(buffers);
            self.geometry_uploads += 1;
        }

        self.check_device()?;
        Ok(PreparedSnapshot {
            renderer: self.id,
            snapshot,
            meshes,
            section: None,
            ghost: None,
            bindings,
            draws: _draws,
            // Not here. A picture and the drawings behind it arrive from two
            // halves of one load, and this half knows only the picture.
            sketch: None,
        })
    }

    /// Draws a prepared snapshot through one camera and reads the result back.
    ///
    /// The snapshot travels into the returned frame, so what was drawn and what
    /// a pick is interpreted against cannot come apart.
    ///
    /// Only the camera changes between frames. The geometry was uploaded when
    /// the snapshot was prepared and is not touched here.
    pub fn render(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
    ) -> Result<Frame> {
        self.render_frame(
            prepared,
            camera,
            selected,
            hovered,
            visibility,
            INSPECTION_VERTEX_HALF_WIDTH_PIXELS,
        )
    }

    /// Read the same targets once. Keep the two samples bracketing each
    /// coordinate: the nearest pixel centre alone can lie behind the
    /// incident sloping face and lose a visible vertex to the depth test.
    pub fn render_for_picking(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        visibility: &Visibility,
    ) -> Result<Frame> {
        self.render_frame(
            prepared,
            camera,
            Marked::Nothing,
            Hovered::Nothing,
            visibility,
            1.0,
        )
    }

    fn render_frame(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        corner_half_width: f32,
    ) -> Result<Frame> {
        self.require_own(prepared)?;

        let snapshot = Arc::clone(&prepared.snapshot);
        let (width, height) = (camera.width(), camera.height());
        if !camera.is_drawable() {
            // A minimised window, or the moment before a first layout. There is
            // nothing to draw into and nothing to read back, and that is an
            // answer rather than an error.
            return Ok(Frame {
                sectioned: prepared.section.is_some(),
                snapshot,
                width,
                height,
                colour: Vec::new(),
                picks: Vec::new(),
                faces: Vec::new(),
                edges: Vec::new(),
                vertices: Vec::new(),
            });
        }

        let readback = self.validate_frame(width, height)?;

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let colour = self.target("colour", extent, COLOUR_FORMAT);
        let pick = self.target("pick", extent, PICK_FORMAT);
        let face = self.target("face", extent, FACE_FORMAT);
        let edge = self.target("edge", extent, EDGE_FORMAT);
        let corner = self.target("vertex", extent, VERTEX_FORMAT);
        let depth = Self::depth_target(&self.device, extent);

        // The things that differ from frame to frame.
        self.write_globals(
            camera,
            prepared,
            selected,
            hovered,
            [width as f32, height as f32],
            corner_half_width,
        );
        let grid = self.write_floor(camera, prepared.snapshot(), visibility);
        self.write_sketch(camera, [width as f32, height as f32]);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ferritecad viewport frame"),
            });

        {
            let colour_view = colour.create_view(&Default::default());
            let pick_view = pick.create_view(&Default::default());
            let face_view = face.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());

            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &colour_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &pick_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Zero is what nothing reads as, which is why a
                            // definition's identity is its index plus one.
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &face_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Zero again, and for the same reason: a face's
                            // identity is its number within the picture plus
                            // one, so nowhere reads as some face.
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        // Kept, because the edge pass that follows tests
                        // against exactly this depth. Discarding it would make
                        // that pass answer for edges the model hides.
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if self.style.is_some() {
                self.grid_pipeline
                    .background(&mut pass, &self.grid_bindings);
            }
            if grid {
                // First, and without writing depth: what follows covers it
                // wherever it draws, on either side of the plane.
                Self::draw_grid(&mut pass, &self.grid_pipeline.lines, &self.grid_bindings);
            }

            Self::draw_model(
                &mut pass,
                prepared,
                visibility,
                self.draw_stride,
                &self.pipeline,
            );

            // Last, over the surfaces they bound and behind anything nearer.
            pass.set_pipeline(&self.line_pipeline);
            Self::draw_lines(&mut pass, prepared, visibility, self.draw_stride);
            if self.style.is_some() {
                self.pipeline.marks.as_ref().expect("colour pass").draw(
                    &mut pass,
                    prepared,
                    visibility,
                    self.draw_stride,
                    selected,
                    hovered,
                );
            }
        }

        if let Some(sketch) = prepared.sketch.as_ref() {
            // The document's drawings, over the model and under the marks.
            //
            // Its own pass with the colour and the depth loaded, and with no
            // identity target attached at all: a sketch is drawn and is not
            // pointed at in this slice, so nothing here can reach what a pixel
            // *is*. Skipped entirely when there is nothing to draw, so a
            // picture with no drawing behind it is drawn by exactly the passes
            // it was drawn by before.
            let colour_view = colour.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport sketch pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        // The model's own depth, tested and never written, and
                        // kept because every pass after this reads it.
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            Self::draw_sketches(
                &mut pass,
                &self.sketch_pipeline,
                &self.sketch_bindings,
                sketch,
            );
        }

        if self.style.is_none()
            && (Self::marked_edge(prepared.snapshot(), selected, hovered).is_some()
                || Self::chosen_edge(prepared.snapshot(), selected).is_some())
        {
            // The edge under the pointer and the edge that was chosen, over
            // the picture and nothing
            // else. Its own pass, with the colour and the depth loaded: the
            // identity targets are not attached, so marking an edge cannot
            // change what any pixel *is*. Skipped entirely when there is no
            // edge to mark, so a picture with no question in it is drawn by
            // exactly the passes it was drawn by before.
            let colour_view = colour.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport edge mark pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        // The model's own depth, kept for the identity pass
                        // that follows. Nothing here writes it.
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.edge_mark_pipeline);
            Self::draw_edges(&mut pass, prepared, visibility, self.draw_stride);
        }

        if self.style.is_none()
            && (Self::marked_vertex(prepared.snapshot(), selected, hovered).is_some()
                || Self::chosen_vertex(prepared.snapshot(), selected).is_some())
        {
            // The chosen corner and the one under the pointer, over the
            // picture and nothing else.
            // Its own pass with the colour and depth loaded, so marking a
            // corner cannot change what any pixel *is*. Skipped entirely when
            // there is no corner to mark, so a picture with no question in it
            // is drawn by exactly the passes it was drawn by before.
            let colour_view = colour.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport vertex mark pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.corner_mark_pipeline);
            Self::draw_corners(&mut pass, prepared, visibility, self.draw_stride);
        }

        {
            // Which topological vertex is under each pixel, in a pass of its
            // own against the depth the picture was drawn to.
            //
            // Before the edge pass rather than after it, because that one
            // discards the depth it borrowed and this one needs the same
            // depth. Nothing here writes depth either.
            //
            // The colour, definition, face and edge targets are not attached
            // at all, so nothing in this pass can reach them.
            let corner_view = corner.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport vertex identity pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &corner_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Zero, which is what a pixel with no corner on it
                        // reads as: a vertex identity is its number within the
                        // picture plus one.
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        // The model's own depth, which is what stops a corner
                        // on the far side answering through the near surface.
                        // Kept, because the edge pass after this reads it too.
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.corner_pipeline);
            Self::draw_corners(&mut pass, prepared, visibility, self.draw_stride);
        }

        {
            // Which topological edge is under each pixel, in a pass of its own
            // against the depth the picture was drawn to.
            //
            // A separate pass rather than a fourth attachment on the one
            // above. The grid, the fill and the face boundaries would all have
            // to declare a target they never write, and "the backdrop leaves
            // the edge target alone" would then be a write mask somebody could
            // change. Here they are simply not drawn into it.
            //
            // The colour, definition and face targets are not attached at all,
            // so nothing in this pass can reach them.
            let edge_view = edge.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad viewport edge identity pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &edge_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Zero, which is what a pixel with no edge on it reads
                        // as: an edge's identity is its number within the
                        // picture plus one.
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        // Loaded, not cleared: this is the model's own depth,
                        // which is what stops an edge answering through the
                        // part in front of it. Discarded afterwards, because
                        // nothing else reads it and this pass wrote none of it.
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.edge_pipeline);
            Self::draw_edges(&mut pass, prepared, visibility, self.draw_stride);
        }

        let colour_read = self.readback(&mut encoder, &colour, extent, readback);
        let pick_read = self.readback(&mut encoder, &pick, extent, readback);
        let face_read = self.readback(&mut encoder, &face, extent, readback);
        let edge_read = self.readback(&mut encoder, &edge, extent, readback);
        let corner_read = self.readback(&mut encoder, &corner, extent, readback);
        self.queue.submit(Some(encoder.finish()));

        let colour = self.take(colour_read, height, readback)?;
        let picks = self.take(pick_read, height, readback)?;
        let faces = self.take(face_read, height, readback)?;
        let edges = self.take(edge_read, height, readback)?;
        let corners = self.take(corner_read, height, readback)?;

        Ok(Frame {
            sectioned: prepared.section.is_some(),
            snapshot,
            width,
            height,
            colour,
            picks: unpack(&picks),
            faces: unpack(&faces),
            edges: unpack(&edges),
            vertices: unpack(&corners),
        })
    }

    /// Drop size-dependent storage when the window is minimised. No scene
    /// resources need to be uploaded again on restore.
    pub fn release_targets(&mut self) {
        self.pointer_targets = None;
        self.window_targets = None;
    }

    fn depth_target(device: &wgpu::Device, extent: wgpu::Extent3d) -> Texture {
        owned_texture(device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ferritecad viewport depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }))
    }

    fn target(&self, name: &str, extent: wgpu::Extent3d, format: wgpu::TextureFormat) -> Texture {
        owned_texture(self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }))
    }

    fn validate_frame(&self, width: u32, height: u32) -> Result<ReadbackLayout> {
        self.validate_extent(width, height)?;
        self.readback_layout(width, height, 4)
    }

    fn validate_extent(&self, width: u32, height: u32) -> Result<()> {
        let maximum = self.device.limits().max_texture_dimension_2d;
        if width > maximum || height > maximum {
            return Err(CadError::input(format!(
                "viewport {width}x{height} exceeds this device's {maximum}x{maximum} texture limit"
            )));
        }

        Ok(())
    }

    fn readback_layout(
        &self,
        width: u32,
        height: u32,
        bytes_per_pixel: u64,
    ) -> Result<ReadbackLayout> {
        let limits = self.device.limits();
        let row = u64::from(width)
            .checked_mul(bytes_per_pixel)
            .ok_or_else(|| CadError::input("viewport row size overflows its number format"))?;
        let padded = align_to(row, u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
        let padded = u32::try_from(padded)
            .map_err(|_| CadError::input("viewport padded row does not fit the graphics API"))?;
        let buffer_size = u64::from(padded)
            .checked_mul(u64::from(height))
            .ok_or_else(|| CadError::input("viewport readback size overflows its number format"))?;
        if buffer_size > limits.max_buffer_size {
            return Err(CadError::input(format!(
                "viewport readback needs {buffer_size} bytes, exceeding this device's {}-byte buffer limit",
                limits.max_buffer_size
            )));
        }
        let tight_size = row
            .checked_mul(u64::from(height))
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(|| CadError::input("viewport does not fit in host address space"))?;

        Ok(ReadbackLayout {
            row: row as usize,
            padded,
            buffer_size,
            tight_size,
        })
    }

    fn validate_snapshot(&self, snapshot: &RenderSnapshot) -> Result<usize> {
        let limits = self.device.limits();
        let draws = snapshot.draws().len().max(1);
        let buffer_size = self.draw_stride.checked_mul(draws as u64).ok_or_else(|| {
            CadError::input("draw uniform buffer size overflows its number format")
        })?;
        if buffer_size > limits.max_buffer_size {
            return Err(CadError::input(format!(
                "draw uniforms need {buffer_size} bytes, exceeding this device's {}-byte buffer limit",
                limits.max_buffer_size
            )));
        }
        if let Some(last) = snapshot.draws().len().checked_sub(1) {
            let offset = self
                .draw_stride
                .checked_mul(last as u64)
                .ok_or_else(|| CadError::input("dynamic uniform offset overflows"))?;
            if offset > u64::from(u32::MAX) {
                return Err(CadError::input(
                    "draw uniforms exceed the u32 dynamic-offset address space",
                ));
            }
        }

        for (index, mesh) in snapshot.meshes().iter().enumerate() {
            for (what, elements, element_size) in [
                ("vertex", mesh.vertices().len(), std::mem::size_of::<f32>()),
                ("index", mesh.indices().len(), std::mem::size_of::<u32>()),
            ] {
                let bytes = elements.checked_mul(element_size).ok_or_else(|| {
                    CadError::input(format!("mesh {index} {what} buffer size overflows"))
                })?;
                if bytes as u64 > limits.max_buffer_size {
                    return Err(CadError::input(format!(
                        "mesh {index} {what} buffer needs {bytes} bytes, exceeding this device's {}-byte limit",
                        limits.max_buffer_size
                    )));
                }
            }
        }

        usize::try_from(buffer_size)
            .map_err(|_| CadError::input("draw uniform buffer does not fit in host address space"))
    }

    /// Copies a target into a buffer a host can map.
    ///
    /// Rows are padded to the alignment a copy demands, which is why the result
    /// is unpacked again rather than used as it lands.
    fn readback(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        extent: wgpu::Extent3d,
        layout: ReadbackLayout,
    ) -> Buffer {
        let buffer = owned_buffer(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ferritecad viewport readback"),
            size: layout.buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }));

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(layout.padded),
                    rows_per_image: Some(extent.height),
                },
            },
            extent,
        );
        buffer
    }

    /// Waits for a readback and strips the row padding back out.
    fn take(&self, buffer: Buffer, height: u32, layout: ReadbackLayout) -> Result<Vec<u8>> {
        self.with_readback(&buffer, |mapped| {
            let mut out = Vec::new();
            out.try_reserve_exact(layout.tight_size).map_err(|error| {
                CadError::rendering_because("allocating the frame readback", error)
            })?;
            for line in 0..height as usize {
                let at = line * layout.padded as usize;
                out.extend_from_slice(&mapped[at..at + layout.row]);
            }
            Ok(out)
        })
    }

    fn with_readback<T>(
        &self,
        buffer: &Buffer,
        read: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let slice = buffer.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| CadError::rendering_because("waiting for the frame", error))?;
        receiver
            .recv()
            .map_err(|error| CadError::rendering_because("the frame was never read back", error))?
            .map_err(|error| CadError::rendering_because("reading the frame back", error))?;

        let result = slice
            .get_mapped_range()
            .map_err(|error| CadError::rendering_because("mapping the frame", error))
            .and_then(|mapped| read(&mapped));
        buffer.unmap();
        result
    }
}

#[derive(Debug, Clone, Copy)]
struct ReadbackLayout {
    row: usize,
    padded: u32,
    buffer_size: u64,
    tight_size: usize,
}

/// One definition's geometry, resident on a device.
#[derive(Debug)]
struct GpuMesh {
    vertices: Buffer,
    /// One face identity per vertex, parallel to `vertices`.
    faces: Buffer,
    indices: Buffer,
    index_count: u32,
    /// Where each face of this mesh stops, as pairs into the same vertices.
    ///
    /// Uploaded once beside the triangles and never rebuilt: a boundary is a
    /// fact about the tessellation, and neither the camera, the pointer, the
    /// selection nor what is hidden can change one.
    lines: Buffer,
    line_index_count: u32,
    /// Two vertices per drawn edge segment, each carrying the identity this
    /// picture gave the topological edge it belongs to.
    ///
    /// Expanded rather than indexed, and that is the whole point. One position
    /// can be an end of several topological edges — a corner of a box is an end
    /// of three — so an identity stored once per position could not say which
    /// of them a segment belongs to. Uploaded once beside the triangles; no
    /// camera, pointer or selection changes it.
    edges: Buffer,
    edge_vertex_count: u32,
    corners: Buffer,
    corner_vertex_count: u32,
}

/// A snapshot whose geometry is on a device and stays there.
///
/// Holds the [`RenderSnapshot`] it was built from as well as the buffers, so
/// what is on the device and what it means cannot be separated – the same
/// arrangement [`Frame`] uses, one step earlier.
///
/// Belongs to the renderer that prepared it. Another renderer refuses it rather
/// than drawing another device's memory.
#[derive(Debug)]
pub struct PreparedSnapshot {
    renderer: RendererId,
    snapshot: Arc<RenderSnapshot>,
    meshes: Vec<Arc<GpuMesh>>,
    section: Option<section::Section>,
    ghost: Option<section::Ghost>,
    bindings: wgpu::BindGroup,
    // The same uniforms as in bindings. A drag writes only the placement column.
    draws: Buffer,
    /// The drawings that go with this picture, once somebody has uploaded
    /// them. `None` until [`Renderer::prepare_sketches`] is called, and `None`
    /// afterwards too when the document had nothing to draw: a picture with no
    /// drawings runs no sketch pass at all, so a frame of one is byte for byte
    /// the frame it was before drawings existed.
    sketch: Option<GpuSketch>,
}

/// One document's drawings, resident on a device.
///
/// Render primitives and nothing else. There is no plane here, no circle, no
/// arc, no curve identifier and no construction flag: what a drawing means was
/// settled at the boundary that knew, and what is left is the vertices two
/// triangles per segment are rasterised from.
#[derive(Debug)]
struct GpuSketch {
    vertices: Buffer,
    vertex_count: u32,
}

impl PreparedSnapshot {
    /// What this was prepared from.
    pub fn snapshot(&self) -> &Arc<RenderSnapshot> {
        &self.snapshot
    }

    /// Which renderer owns these buffers.
    pub fn renderer(&self) -> RendererId {
        self.renderer
    }
}

/// One definition of the pipeline, whatever it is drawn into.
///
/// The colour format is the window's when there is a window and this crate's
/// own when there is not, and `with_identities` says whether the pick target is
/// there to be written. A second copy of this for the window path would be a
/// second place for the vertex layout, the depth state and the culling rule to
/// drift from each other.
#[derive(Debug)]
struct GridPipelines {
    lines: wgpu::RenderPipeline,
    backdrop: wgpu::RenderPipeline,
}

impl GridPipelines {
    fn background(&self, pass: &mut wgpu::RenderPass<'_>, bindings: &wgpu::BindGroup) {
        pass.set_pipeline(&self.backdrop);
        pass.set_bind_group(0, bindings, &[]);
        pass.draw(0..9, 0..1);
    }
}

/// The grid's pipeline, for whichever target it is drawn into.
///
/// One function for both, exactly as the model has one: the offscreen path
/// writes identities beside the colour and the window does not, and that is
/// the only difference there is allowed to be between the two grids.
///
/// Depth is tested and not written. The grid is a backdrop, so anything drawn
/// afterwards covers it wherever it appears, and a part below the plane is
/// still a part rather than something the floor hides.
fn build_grid_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
    with_identities: bool,
) -> GridPipelines {
    let mut targets = vec![Some(wgpu::ColorTargetState {
        format: target.format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    if with_identities {
        targets.push(Some(wgpu::ColorTargetState {
            format: PICK_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }));
        targets.push(Some(wgpu::ColorTargetState {
            format: FACE_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }));
    }

    let build = |entry, topology| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ferritecad grid pipeline"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                // No buffers at all: every position comes from the vertex number,
                // so a zoom changes a uniform rather than uploading geometry.
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(identities_entry_point(with_identities)),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: target.sampling(),
            multiview_mask: None,
            cache: None,
        })
    };
    GridPipelines {
        lines: build("vertex_main", wgpu::PrimitiveTopology::LineList),
        backdrop: build("backdrop", wgpu::PrimitiveTopology::TriangleList),
    }
}

/// Which fragment entry point writes exactly the given targets.
///
/// A shader whose output signature is wider than its pipeline is not a
/// harmless waste: Direct3D refuses to compile it. So the window and the
/// readback have an entry point each, over one shading function.
fn identities_entry_point(with_identities: bool) -> &'static str {
    if with_identities {
        "fragment_main"
    } else {
        "fragment_colour"
    }
}

/// Turns watched pipeline failures into the class callers can act on.
///
/// Validation means the renderer asked wgpu to build an invalid pipeline. It
/// is a rendering defect and must never look like a missing adapter to a pixel
/// test that is allowed to skip. An internal failure comes from the driver
/// after adapter discovery and remains an unsupported device. Validation wins
/// if a batch of pipeline builds reported both: hiding our own invalid request
/// behind a simultaneous driver problem would make the gate green by skipping.
fn pipeline_refusal(validation: Option<String>, internal: Option<String>) -> Result<()> {
    if let Some(refusal) = validation {
        return Err(CadError::rendering(format!(
            "the graphics pipeline this crate asked for is invalid: {refusal}"
        )));
    }
    if let Some(refusal) = internal {
        return Err(CadError::unsupported(format!(
            "this graphics adapter failed internally while building the pipeline: {refusal}"
        )));
    }
    Ok(())
}

/// The pipeline that draws where each face of a model stops.
///
/// The same shader, the same layout and the same vertices as the fill: only
/// the primitive is different, and the indices it is given. Nothing about the
/// camera is recomputed here, and nothing about identity is written: the pick
/// and face targets keep whatever the fill beneath the line put there, so a
/// line is drawn over a pixel without changing what that pixel is.
fn build_line_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
    with_identities: bool,
) -> wgpu::RenderPipeline {
    let mut targets = vec![Some(wgpu::ColorTargetState {
        format: target.format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    if with_identities {
        for format in [PICK_FORMAT, FACE_FORMAT] {
            targets.push(Some(wgpu::ColorTargetState {
                format,
                blend: None,
                // Written by nothing. A line is a thing to look at, not a
                // thing to click, and the picture must still answer for the
                // face underneath it.
                write_mask: wgpu::ColorWrites::empty(),
            }));
        }
    }

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport line pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            // The model's own vertex stage. A line drawn through different
            // arithmetic from the surface it belongs to would part company
            // with it as soon as the camera moved.
            entry_point: Some("vertex_main"),
            compilation_options: Default::default(),
            buffers: &vertex_buffer_layouts(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if with_identities {
                "fragment_line"
            } else {
                "fragment_line_colour"
            }),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            // Lines lie exactly on the surface they bound, so they must not
            // lose to it, and they leave the depth buffer as the fill left it.
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            // No bias: wgpu rejects one on a line topology outright. A line
            // and the triangle edge it came from are drawn from the same two
            // vertices through the same matrix, so the comparison above is
            // what lets the line win its own ties.
            bias: Default::default(),
        }),
        multisample: target.sampling(),
        multiview_mask: None,
        cache: None,
    })
}

/// One definition's topological edges, as the vertices a line list draws.
///
/// Two vertices per segment, both carrying the identity this picture gave the
/// edge that owns the segment. Positions are read out of the packed mesh by
/// the very indices the kernel supplied, so an end that several edges meet at
/// is written once per edge rather than shared and guessed at afterwards.
///
/// A definition whose mesh carried no edge association, and one whose
/// association is empty, both produce nothing here: neither has an edge this
/// picture can name, so neither gets geometry.
fn edge_stream(mesh: &ferritecad_viewport::PackedMesh) -> Result<Vec<EdgeVertex>> {
    let mut stream: Vec<EdgeVertex> = Vec::new();
    for (ordinal, segments) in mesh.edge_runs().enumerate() {
        for pair in segments.as_chunks::<2>().0 {
            for index in pair {
                let at = *index as usize * VERTEX_FLOATS;
                let position = mesh.vertices().get(at..at + 3).ok_or_else(|| {
                    CadError::rendering(format!(
                        "an edge segment names vertex {index}, which this mesh does not have"
                    ))
                })?;
                stream.push(EdgeVertex {
                    position: [position[0], position[1], position[2]],
                    edge: ordinal as u32 + 1,
                });
            }
        }
    }
    Ok(stream)
}

/// What one style is drawn in, and how wide.
///
/// One function, so the colour and the width of a style are decided together
/// and in one place: a construction curve that kept the model's width, or the
/// model's colour, would be half a distinction.
fn style_of(style: SketchStyle) -> ([f32; 3], f32) {
    match style {
        SketchStyle::Model => (SKETCH_COLOUR, SKETCH_STROKE_PIXELS),
        SketchStyle::Construction => (
            SKETCH_CONSTRUCTION_COLOUR,
            SKETCH_CONSTRUCTION_STROKE_PIXELS,
        ),
        // The enum is `non_exhaustive`. A style this build has never heard of
        // is drawn as the geometry it most likely is, rather than dropped: a
        // curve nobody can see is worse than a curve in the wrong colour.
        _ => (SKETCH_COLOUR, SKETCH_STROKE_PIXELS),
    }
}

/// Every drawing of a document, as the vertices two triangles per segment are
/// rasterised from.
///
/// Built here, once, from render input that is already in world space. No
/// plane is applied, no arc is sampled and no circle is closed: all of that
/// happened where the document was still in the room, and doing any of it
/// again here would be a second opinion about what a sketch means.
fn sketch_stream(drawings: &[SketchDrawing]) -> Result<Vec<SketchVertex>> {
    let segments: usize = drawings
        .iter()
        .map(|drawing| {
            let strokes: usize = drawing
                .strokes()
                .iter()
                .map(|stroke| stroke.points().len().saturating_sub(1))
                .sum();
            strokes + drawing.points().len()
        })
        .sum();
    let mut vertices = Vec::new();
    vertices
        .try_reserve_exact(segments * CORNERS_PER_SEGMENT)
        .map_err(|error| CadError::rendering_because("collecting a drawing", error))?;

    for drawing in drawings {
        for stroke in drawing.strokes() {
            let (colour, width) = style_of(stroke.style());
            for pair in stroke.points().windows(2) {
                push_segment(&mut vertices, pair[0], pair[1], colour, width / 2.0);
            }
        }
        for point in drawing.points() {
            let (colour, _) = style_of(point.style());
            push_point(&mut vertices, point.at(), colour, SKETCH_POINT_PIXELS / 2.0);
        }
    }
    Ok(vertices)
}

/// Two triangles' worth of corners per segment.
const CORNERS_PER_SEGMENT: usize = 6;

/// One point, as the square two triangles rasterise.
///
/// Both ends are the same place, so the shader's fallback direction is the
/// screen's own x axis and the four offsets are a square around it. The same
/// expansion a stroke goes through, which is what stops a dot and a line
/// drifting into two different ideas of how large a pixel is - but the offsets
/// are given out here rather than by [`push_segment`], because that function's
/// far end relies on the direction reversing and a point's does not.
///
/// Its own size, because a dot as thin as a line is not a dot.
fn push_point(vertices: &mut Vec<SketchVertex>, at: [f32; 3], colour: [f32; 3], half_width: f32) {
    let corner = |offset: [f32; 2]| SketchVertex {
        here: at,
        there: at,
        colour,
        offset,
        half_width,
    };
    let back_left = corner([-1.0, 1.0]);
    let back_right = corner([-1.0, -1.0]);
    let front_left = corner([1.0, 1.0]);
    let front_right = corner([1.0, -1.0]);
    vertices.extend_from_slice(&[
        back_left,
        back_right,
        front_left,
        back_right,
        front_right,
        front_left,
    ]);
}

/// One segment, widened into two triangles by the offsets each corner carries.
///
/// The four corners are the two ends pushed across the segment either way and
/// backwards along it: backwards, so a stroke has square ends, which is also
/// what fills the join between two segments of one run without anything here
/// having to know that a run has joins.
fn push_segment(
    vertices: &mut Vec<SketchVertex>,
    from: [f32; 3],
    to: [f32; 3],
    colour: [f32; 3],
    half_width: f32,
) {
    let corner = |here: [f32; 3], there: [f32; 3], offset: [f32; 2]| SketchVertex {
        here,
        there,
        colour,
        offset,
        half_width,
    };
    // Across the segment is the second offset, and it flips with the end
    // because the direction does: at `to` the segment runs the other way.
    let near_left = corner(from, to, [-1.0, 1.0]);
    let near_right = corner(from, to, [-1.0, -1.0]);
    let far_left = corner(to, from, [-1.0, -1.0]);
    let far_right = corner(to, from, [-1.0, 1.0]);
    vertices.extend_from_slice(&[
        near_left, near_right, far_left, near_right, far_right, far_left,
    ]);
}

/// The pipeline that draws a document's drawings.
///
/// Colour and nothing else, whatever it is drawn into, which is what lets one
/// builder serve the window and the readback alike: both have a colour target
/// and a drawing writes no identity, so there is one statement of what drawing
/// a sketch means rather than an offscreen one and a window one that could
/// drift.
///
/// Depth is tested and never written. Tested, so the model hides a drawing
/// behind it and a drawing in front of the model is seen; never written, so
/// nothing drawn afterwards - the marked edge, the marked corner, the identity
/// passes - can be occluded by a drawing that is not part of the model.
///
/// Biased towards the eye, and that is the decision rather than an accident. A
/// sketch is very often exactly coplanar with the cap of the solid raised from
/// it, and two coplanar surfaces with independently interpolated depth fight
/// pixel by pixel. The bias is a few tens of units in the last place of the
/// depth format, which settles that tie without letting a drawing a whole
/// millimetre behind a surface show through it.
fn build_sketch_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport sketch pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_sketch"),
            compilation_options: Default::default(),
            buffers: &sketch_vertex_buffer_layout(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_sketch"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            // A widened segment has whatever winding the projection gives it,
            // and a drawing has no inside.
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: -32,
                slope_scale: -2.0,
                clamp: 0.0,
            },
        }),
        multisample: target.sampling(),
        multiview_mask: None,
        cache: None,
    })
}

/// What a corner of a drawing is, for the one pipeline that draws it.
fn sketch_vertex_buffer_layout() -> [Option<wgpu::VertexBufferLayout<'static>>; 1] {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x3,
        3 => Float32x2,
        4 => Float32,
    ];
    [Some(wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<SketchVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    })]
}

/// How large the drawn corner mark is, in pixels.
///
/// Deliberately smaller than [`INSPECTION_VERTEX_HALF_WIDTH_PIXELS`], and the difference
/// is the decision rather than an accident of rasterisation: what answers is a
/// little larger than what is drawn, so a corner is easy to hit without the
/// dot looking coarse. Both numbers are stated here and both are gated.
///
/// The mark is the whole of this smaller square, not a shape inside it.
pub const VERTEX_MARK_RADIUS_PIXELS: f32 = 2.0;

/// The drawn dot is smaller than the area that answers, and the compiler keeps
/// it that way: swapping the two numbers is the one way this decision could be
/// reversed by accident.
const _: () = assert!(VERTEX_MARK_RADIUS_PIXELS < INSPECTION_VERTEX_HALF_WIDTH_PIXELS);

/// The pipeline that marks the one topological vertex under the pointer.
///
/// Colour and nothing else, whatever it is drawn into, for the reason the edge
/// mark builder gives: one statement of what marking a corner means serves the
/// window and the readback alike, so the two cannot drift.
///
/// Depth is tested and not written. A corner sits exactly on the surfaces that
/// meet there, so `LessEqual` is what lets it draw at all, and a corner behind
/// a nearer part stays behind it. At a silhouette the square legitimately
/// reaches past the surface into the background, where nothing was drawn and
/// the depth is cleared, so part of the mark appears there; that is what the
/// gates say rather than pretending the surface clips it.
fn build_corner_mark_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport vertex mark pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_corner_mark"),
            compilation_options: Default::default(),
            buffers: &corner_vertex_buffer_layout(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_corner_mark"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: target.sampling(),
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline that marks the one topological edge under the pointer.
///
/// Colour and nothing else, whatever it is drawn into. That is what lets one
/// builder serve the window and the readback alike: both have a colour target
/// and the mark writes no identity, so there is one statement of what marking
/// an edge means rather than an offscreen one and a window one that could
/// drift.
///
/// Depth is tested and not written, exactly as the face boundaries are: the
/// mark lies on the surface it bounds and must not lose every tie to it, and
/// it must not answer through a nearer part. No bias, which wgpu refuses on a
/// line topology and which nothing here needs.
fn build_edge_mark_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport edge mark pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_edge_mark"),
            compilation_options: Default::default(),
            buffers: &edge_vertex_buffer_layout(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_edge_mark"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: target.sampling(),
        multiview_mask: None,
        cache: None,
    })
}

/// What a vertex of the expanded edge stream is, for either pipeline that
/// draws it. One layout, so the identity pass and the mark cannot disagree
/// about the buffer they share.
fn edge_vertex_buffer_layout() -> [Option<wgpu::VertexBufferLayout<'static>>; 1] {
    [Some(wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<EdgeVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: (3 * std::mem::size_of::<f32>()) as u64,
                shader_location: 1,
            },
        ],
    })]
}

fn corner_vertex_buffer_layout() -> [Option<wgpu::VertexBufferLayout<'static>>; 1] {
    [Some(wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<CornerVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: (3 * std::mem::size_of::<f32>()) as u64,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: (4 * std::mem::size_of::<f32>()) as u64,
                shader_location: 2,
            },
        ],
    })]
}

/// The pipeline that says which topological vertex a pixel is on.
///
/// Offscreen only, and one target: no colour, no definition, no face and no
/// edge. The pass it runs in has no such attachments, so this cannot disturb
/// them by accident rather than by policy.
///
/// Ordinary triangles, so the aperture is the same size wherever this runs:
/// no point size, no optional capability, nothing a backend may interpret its
/// own way. Depth is tested against the model already drawn and never written,
/// which is what stops a corner on the far side answering through the near
/// surface. No bias: a corner sits exactly on the surface it belongs to, and
/// `LessEqual` is what lets it pass there.
fn build_corner_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport vertex identity pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_corner"),
            compilation_options: Default::default(),
            buffers: &corner_vertex_buffer_layout(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_corner"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: VERTEX_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The footprint geometry for every corner of one definition.
///
/// One square per topological vertex, at the position of its first packed
/// occurrence. Every occurrence of a corner is the same point of the model -
/// they are the copies each adjoining face keeps - so which one is read does
/// not change where the square goes, and all of them carry the one identity
/// the picture gave that corner.
fn corner_stream(mesh: &ferritecad_viewport::PackedMesh) -> Result<Vec<CornerVertex>> {
    // Two triangles of a square, in the order a triangle list reads them.
    const OFFSETS: [[f32; 2]; 6] = [
        [-1.0, -1.0],
        [1.0, -1.0],
        [1.0, 1.0],
        [-1.0, -1.0],
        [1.0, 1.0],
        [-1.0, 1.0],
    ];
    let mut stream: Vec<CornerVertex> = Vec::new();
    for (ordinal, occurrences) in mesh.corner_runs().enumerate() {
        let first = *occurrences
            .first()
            .ok_or_else(|| CadError::rendering("a vertex of this picture owns no occurrence"))?;
        let at = first as usize * VERTEX_FLOATS;
        let position = mesh.vertices().get(at..at + 3).ok_or_else(|| {
            CadError::rendering(format!(
                "a vertex occurrence names position {first}, which this mesh does not have"
            ))
        })?;
        for offset in OFFSETS {
            stream.push(CornerVertex {
                position: [position[0], position[1], position[2]],
                vertex: ordinal as u32 + 1,
                offset,
            });
        }
    }
    Ok(stream)
}

/// The pipeline that says which topological edge a pixel is on.
///
/// Offscreen only, and one target: no colour, no definition and no face. The
/// pass it runs in has no such attachments, so this cannot disturb them by
/// accident rather than by policy.
///
/// Depth is tested against the model already drawn and never written. Tested,
/// so an edge behind a nearer part does not answer through it; `LessEqual`,
/// because an edge lies exactly on the surface it bounds and would otherwise
/// lose every tie to it; and not written, because this pass is about
/// identity and must leave the picture's depth exactly as the model left it.
/// No bias either way: wgpu rejects one outright on a line topology, and the
/// edge and the surface are projected from the same matrices, so there is
/// nothing to correct for.
fn build_edge_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferritecad viewport edge identity pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_edge"),
            compilation_options: Default::default(),
            buffers: &edge_vertex_buffer_layout(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_edge"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: EDGE_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// What a vertex of the model is, for whichever pipeline draws it.
fn vertex_buffer_layouts() -> [Option<wgpu::VertexBufferLayout<'static>>; 2] {
    [
        Some(wgpu::VertexBufferLayout {
            array_stride: (VERTEX_FLOATS * std::mem::size_of::<f32>()) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: (3 * std::mem::size_of::<f32>()) as u64,
                    shader_location: 1,
                },
            ],
        }),
        // The face identities, in their own buffer. A vertex belongs to
        // exactly one face, which is checked when the picture is packed, so
        // this says which face a fragment came from without asking the adapter
        // for a capability.
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<u32>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: 0,
                shader_location: 2,
            }],
        }),
    ]
}

/// A section through the face of one body meets that face where the bodies
/// overlap. The cap wins there, or rounding would mix the two pixel by pixel.
const CAP_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: -32,
    slope_scale: -1.0,
    clamp: 0.0,
};

#[derive(Debug)]
struct ModelPipelines {
    marks: Option<picture::Marks>,
    surface: wgpu::RenderPipeline,
    cap: wgpu::RenderPipeline,
    ghost: Option<[wgpu::RenderPipeline; 2]>,
}

fn build_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    target: Target,
    with_identities: bool,
) -> ModelPipelines {
    // The number of entries is part of the render-pass contract. `[colour,
    // None]` does not mean "one target" to wgpu: it means two attachment
    // slots, the second deliberately unwritten, and is incompatible with the
    // single attachment a window supplies. Build a genuinely shorter list for
    // that path.
    let mut targets = vec![Some(wgpu::ColorTargetState {
        format: target.format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    if with_identities {
        targets.push(Some(wgpu::ColorTargetState {
            format: PICK_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }));
        // Faces travel with the identities and only there. A window draws its
        // model many times a second and asks what a pixel is when somebody
        // points at one, so paying for either on every frame would be paying
        // continuously for something wanted occasionally.
        targets.push(Some(wgpu::ColorTargetState {
            format: FACE_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }));
    }

    let build = |compare, bias, targets: &[Option<wgpu::ColorTargetState>]| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ferritecad viewport pipeline"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &vertex_buffer_layouts(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                // The entry point that writes exactly the targets this pipeline
                // has. Both shade the model identically; they differ only in what
                // they record about each pixel.
                entry_point: Some(identities_entry_point(with_identities)),
                compilation_options: Default::default(),
                targets,
            }),
            primitive: wgpu::PrimitiveState {
                // No culling. An imported assembly is not obliged to have
                // consistent winding, and a part that vanished because of it
                // would be blamed on the import.
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias,
            }),
            multisample: target.sampling(),
            multiview_mask: None,
            cache: None,
        })
    };
    // Caps are coplanar. Tiny interpolation errors must not decide which
    // body wins at each sample. Write them in order before testing surfaces.
    ModelPipelines {
        marks: Some(picture::Marks::new(
            device,
            shader,
            pipeline_layout,
            target,
            &targets,
        )),
        cap: build(wgpu::CompareFunction::Always, CAP_BIAS, &targets),
        surface: build(wgpu::CompareFunction::Less, Default::default(), &targets),
        // Only the nearest skin contributes colour. Otherwise alpha would
        // depend on triangle order, especially inside a hollow part.
        ghost: (!with_identities).then(|| {
            let mut colour = targets[0].clone().expect("window colour");
            colour.write_mask = wgpu::ColorWrites::empty();
            // Before either half is moved away, the copy can occupy exactly
            // this surface. Apply the same bias to both passes so a different
            // triangulation cannot punch holes in the tint.
            let depth = build(
                wgpu::CompareFunction::Less,
                CAP_BIAS,
                &[Some(colour.clone())],
            );
            colour.write_mask = wgpu::ColorWrites::ALL;
            colour.blend = Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Constant,
                    dst_factor: wgpu::BlendFactor::OneMinusConstant,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            });
            [
                depth,
                build(wgpu::CompareFunction::Equal, CAP_BIAS, &[Some(colour)]),
            ]
        }),
    }
}

/// A window texture as the window path drew it, read back.
///
/// Colour only: a window frame writes no identities. See
/// [`Renderer::draw_window_image`].
#[derive(Debug)]
pub struct WindowImage {
    width: u32,
    height: u32,
    colour: Vec<u8>,
}

impl WindowImage {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The colour at one pixel of the window, or `None` outside it.
    pub fn colour_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 4;
        self.colour
            .get(at..at + 4)
            .map(|bytes| [bytes[0], bytes[1], bytes[2], bytes[3]])
    }
}

/// One drawn frame, and the snapshot it was drawn from.
#[derive(Debug)]
pub struct Frame {
    sectioned: bool,
    snapshot: Arc<RenderSnapshot>,
    width: u32,
    height: u32,
    colour: Vec<u8>,
    picks: Vec<u32>,
    faces: Vec<u32>,
    edges: Vec<u32>,
    vertices: Vec<u32>,
}

/// Coherent identities from one frame. A pointer hit carries the supporting
/// surface of the winning vertex or edge, even just outside the silhouette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    definition: PickId,
    face: FacePickId,
    edge: EdgePickId,
    vertex: VertexPickId,
}

impl Hit {
    /// Nothing was drawn here.
    pub const NOTHING: Self = Self {
        definition: PickId::NOTHING,
        face: FacePickId::NOTHING,
        edge: EdgePickId::NOTHING,
        vertex: VertexPickId::NOTHING,
    };

    /// Definition of the supporting surface, or the central definition.
    pub fn definition(self) -> PickId {
        self.definition
    }

    /// Which face of it, for as long as this picture is on screen.
    pub fn face(self) -> FacePickId {
        self.face
    }

    /// Which topological edge of it lies under this pixel, if one does.
    pub fn edge(self) -> EdgePickId {
        self.edge
    }

    /// Which topological vertex of it lies under this pixel, if one does.
    pub fn vertex(self) -> VertexPickId {
        self.vertex
    }
}

impl Frame {
    /// The snapshot this frame shows.
    ///
    /// Held rather than referenced by identifier: a pick read against a
    /// different snapshot would resolve to whichever definition now occupies
    /// the number, and the two are kept together so that cannot be arranged.
    pub fn snapshot(&self) -> &RenderSnapshot {
        &self.snapshot
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Linear RGBA, four bytes per pixel, top row first.
    pub fn colour(&self) -> &[u8] {
        &self.colour
    }

    /// The colour at one pixel, or `None` outside the frame.
    pub fn colour_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let at = self.index(x, y)? * 4;
        self.colour
            .get(at..at + 4)
            .map(|bytes| [bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    /// What was drawn at one pixel, resolved against this frame's own snapshot.
    ///
    /// Outside the frame, and anywhere nothing was drawn, this is
    /// [`PickId::NOTHING`].
    pub fn pick_at(&self, x: u32, y: u32) -> PickId {
        let Some(at) = self.index(x, y) else {
            return PickId::NOTHING;
        };
        match self.picks.get(at) {
            Some(raw) => PickId::from_raw(*raw, &self.snapshot),
            None => PickId::NOTHING,
        }
    }

    /// Inspect a single raster sample. For a pointer use [`Self::pointer_hit`],
    /// which can recover a silhouette edge from an adjacent surface sample.
    pub fn hit_at(&self, x: u32, y: u32) -> Hit {
        let Some(at) = self.index(x, y) else {
            return Hit::NOTHING;
        };
        let definition = self.picks.get(at).map_or(PickId::NOTHING, |raw| {
            PickId::from_raw(*raw, &self.snapshot)
        });
        let candidate = self.faces.get(at).map_or(FacePickId::NOTHING, |raw| {
            FacePickId::from_raw(*raw, &self.snapshot)
        });
        // Both targets describe one fragment. If a readback ever contradicts
        // itself, preserve the established definition-pick semantics and say
        // no face rather than manufacture a face of a different definition.
        let face = if self.snapshot.definition(definition)
            == self.snapshot.definition_of_face(candidate)
        {
            candidate
        } else {
            FacePickId::NOTHING
        };
        // The same rule again, for the edge, including the face it bounds. An
        // edge is drawn over a surface, so all three answers about one pixel
        // must agree. Where they do not — at the outer silhouette, or where
        // two independently rasterised identity targets choose incompatible
        // samples — this says no edge and leaves the definition and face
        // exactly as they were.
        let candidate = self.edges.get(at).map_or(EdgePickId::NOTHING, |raw| {
            EdgePickId::from_raw(*raw, &self.snapshot)
        });
        let edge = if self.snapshot.definition(definition)
            == self.snapshot.definition_of_edge(candidate)
            && self.snapshot.edge_bounds_face(candidate, face)
        {
            candidate
        } else {
            EdgePickId::NOTHING
        };
        // A corner is answered only where everything else at this sample
        // agrees with it. Its aperture is a few pixels wide, so it reaches
        // past the surface it belongs to and over neighbours; each of the
        // checks below is one way that can be wrong.
        //
        // The definition must be the corner's own, the face under the sample
        // must be a face the corner actually touches, and where this sample
        // already has a coherent edge the corner must be one of that edge's
        // ends. Adjacency comes from the packed partitions, never from where
        // things happen to be on screen.
        let claimed = self.vertices.get(at).map_or(VertexPickId::NOTHING, |raw| {
            VertexPickId::from_raw(*raw, &self.snapshot)
        });
        let coherent = self.snapshot.definition(definition)
            == self.snapshot.definition_of_vertex(claimed)
            && self.snapshot.vertex_touches_face(claimed, face)
            && (edge == EdgePickId::NOTHING || self.snapshot.vertex_ends_edge(claimed, edge));
        let vertex = if coherent {
            claimed
        } else {
            VertexPickId::NOTHING
        };
        Hit {
            definition,
            face,
            edge,
            vertex,
        }
    }

    /// Resolve both hover and click in a [`Renderer::render_for_picking`] frame.
    /// The centre supplies the fallback surface. Edges and corners may use
    /// any incident surface in their own open disk, including across a silhouette.
    pub fn pointer_hit(&self, x: u32, y: u32, pixels_per_point: f32) -> Hit {
        let Some(centre) = self.index(x, y) else {
            return Hit::NOTHING;
        };
        if !pixels_per_point.is_finite() || pixels_per_point <= 0.0 {
            return Hit::NOTHING;
        }
        // A section has a definition but no supporting face. Its centre
        // wins even when the aperture reaches the far lip of a pocket.
        if self.sectioned
            && self.pick_at(x, y) != PickId::NOTHING
            && self.faces.get(centre) == Some(&0)
        {
            return self.hit_at(x, y);
        }
        let edge_radius = EDGE_PICK_RADIUS_POINTS * pixels_per_point;
        let vertex_radius = VERTEX_PICK_RADIUS_POINTS * pixels_per_point;
        let reach = vertex_radius.max(edge_radius).ceil() as u32;
        let mut faces = Vec::new();
        let mut edges = Vec::new();
        let mut vertices = Vec::new();
        for py in y.saturating_sub(reach)..=y.saturating_add(reach).min(self.height - 1) {
            for px in x.saturating_sub(reach)..=x.saturating_add(reach).min(self.width - 1) {
                let d = u64::from(x.abs_diff(px)).pow(2) + u64::from(y.abs_diff(py)).pow(2);
                let in_edge = (d as f32) < edge_radius * edge_radius;
                let in_vertex = (d as f32) < vertex_radius * vertex_radius;
                if !in_edge && !in_vertex {
                    continue;
                }
                let i = (py as usize) * self.width as usize + px as usize;
                let raw = |a: &[u32]| a.get(i).copied().unwrap_or(0);
                if in_edge {
                    record_sample(&mut edges, raw(&self.edges), d);
                }
                if in_vertex {
                    record_sample(&mut vertices, raw(&self.vertices), d);
                }
                let face = raw(&self.faces);
                if face != 0
                    && self
                        .snapshot
                        .definition(self.pick_at(px, py))
                        .is_some_and(|owner| {
                            self.snapshot
                                .definition_of_face(FacePickId::from_raw(face, &self.snapshot))
                                == Some(owner)
                        })
                {
                    record_sample(&mut faces, face, d);
                }
            }
        }
        // Equal distances follow submission order: the last primitive wins
        // the depth tie in the ID pass. Within a mesh IDs follow stream order.
        let order = |id: u32, owner: Option<usize>| {
            (
                self.snapshot
                    .draws()
                    .iter()
                    .rposition(|item| Some(item.mesh) == owner),
                id,
            )
        };
        faces.sort_unstable();
        let support = |radius: f32, accepts: &dyn Fn(FacePickId) -> bool| {
            faces.iter().find_map(|&(d, raw)| {
                let face = FacePickId::from_raw(raw, &self.snapshot);
                if (d as f32) >= radius * radius || !accepts(face) {
                    return None;
                }
                let definition = self
                    .snapshot
                    .pick_of(self.snapshot.definition_of_face(face)?)?;
                Some(Hit {
                    definition,
                    face,
                    ..Hit::NOTHING
                })
            })
        };
        let edge_hit = edges
            .into_iter()
            .filter_map(|(d, raw)| {
                let edge = EdgePickId::from_raw(raw, &self.snapshot);
                let base = support(edge_radius, &|f| self.snapshot.edge_bounds_face(edge, f))?;
                Some((d, Hit { edge, ..base }))
            })
            .min_by(|(da, a), (db, b)| {
                da.cmp(db).then_with(|| {
                    order(b.edge.to_raw(), self.snapshot.definition_of_edge(b.edge)).cmp(&order(
                        a.edge.to_raw(),
                        self.snapshot.definition_of_edge(a.edge),
                    ))
                })
            })
            .map(|(_, hit)| hit);
        let edge = edge_hit.map_or(EdgePickId::NOTHING, |hit| hit.edge);
        vertices
            .into_iter()
            .filter_map(|(d, raw)| {
                let vertex = VertexPickId::from_raw(raw, &self.snapshot);
                if edge != EdgePickId::NOTHING && !self.snapshot.vertex_ends_edge(vertex, edge) {
                    return None;
                }
                let base = support(vertex_radius, &|f| {
                    self.snapshot.vertex_touches_face(vertex, f)
                })?;
                Some((
                    d,
                    Hit {
                        vertex,
                        edge,
                        ..base
                    },
                ))
            })
            .min_by(|(da, a), (db, b)| {
                da.cmp(db).then_with(|| {
                    order(
                        b.vertex.to_raw(),
                        self.snapshot.definition_of_vertex(b.vertex),
                    )
                    .cmp(&order(
                        a.vertex.to_raw(),
                        self.snapshot.definition_of_vertex(a.vertex),
                    ))
                })
            })
            .map(|(_, hit)| hit)
            .or(edge_hit)
            .unwrap_or_else(|| {
                let centre = self.hit_at(x, y);
                Hit {
                    definition: centre.definition,
                    face: centre.face,
                    ..Hit::NOTHING
                }
            })
    }

    /// Which topological edge of the model was drawn at one pixel.
    ///
    /// Resolved against this frame's own snapshot, exactly as a pick is.
    /// Outside the frame, over the cleared grid or backdrop and anywhere inside
    /// a face this is [`EdgePickId::NOTHING`]. At an outer silhouette the line
    /// rasteriser can cover a neighbouring sample the filled triangle did not;
    /// this raw target still reports the edge there, while [`Self::hit_at`]
    /// refuses it because that sample has no agreeing definition.
    ///
    /// The raw answer for the pixel and nothing more. [`Self::hit_at`] is
    /// where an edge is required to agree with the definition and face under
    /// it; this says what the target holds. A single integer target can retain
    /// only one answer where several edges cover the same sample, at a shared
    /// endpoint or projected crossing; the deterministic draw order decides
    /// which one.
    pub fn edge_at(&self, x: u32, y: u32) -> EdgePickId {
        let Some(at) = self.index(x, y) else {
            return EdgePickId::NOTHING;
        };
        match self.edges.get(at) {
            Some(raw) => EdgePickId::from_raw(*raw, &self.snapshot),
            None => EdgePickId::NOTHING,
        }
    }

    /// Which topological vertex of the model was drawn at one pixel.
    ///
    /// Resolved against this frame's own snapshot, exactly as a pick is. A
    /// corner covers no pixel by itself, so each is drawn with a square
    /// aperture of [`INSPECTION_VERTEX_HALF_WIDTH_PIXELS`] around its own projection;
    /// this reports the corner whose aperture covers the sample.
    ///
    /// The raw answer for the pixel and nothing more. [`Self::hit_at`] is
    /// where a corner is required to agree with the definition, face and edge
    /// under it, and where an aperture hanging off the surface is refused. A
    /// single integer target can retain only one answer where two apertures
    /// overlap; the deterministic draw order decides which one, and nothing
    /// here resolves between several candidates.
    pub fn vertex_at(&self, x: u32, y: u32) -> VertexPickId {
        let Some(at) = self.index(x, y) else {
            return VertexPickId::NOTHING;
        };
        match self.vertices.get(at) {
            Some(raw) => VertexPickId::from_raw(*raw, &self.snapshot),
            None => VertexPickId::NOTHING,
        }
    }

    fn index(&self, x: u32, y: u32) -> Option<usize> {
        (x < self.width && y < self.height).then(|| (y * self.width + x) as usize)
    }
}

/// Little-endian `u32` per pixel, as an `R32Uint` target lands.
/// Keep the closest pixel of each nonzero identity in the small cursor region.
fn record_sample(samples: &mut Vec<(u64, u32)>, id: u32, distance: u64) {
    if id == 0 {
        return;
    }
    if let Some(sample) = samples.iter_mut().find(|s| s.1 == id) {
        sample.0 = sample.0.min(distance);
    } else {
        samples.push((distance, id));
    }
}

fn unpack(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

fn align_to(value: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return value;
    }
    value.div_ceil(alignment) * alignment
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    mod lighting;

    use super::*;
    use ferritecad_kernel::{
        Mesh, MeshFaceRange, SessionId, ShapeHandle, SubShapeHandle, SubShapeKind,
    };
    use ferritecad_types::ErrorKind;
    use ferritecad_types::Transform;
    use ferritecad_viewport::SnapshotBuilder;

    #[test]
    fn an_invalid_pipeline_is_a_rendering_failure_and_never_a_skippable_adapter() {
        let validation = pipeline_refusal(Some("bad line state".to_owned()), None)
            .expect_err("an invalid pipeline was accepted");
        assert_eq!(validation.kind(), ErrorKind::Rendering, "{validation}");
        assert!(
            validation.to_string().contains("bad line state"),
            "the driver words were lost: {validation}"
        );

        let internal = pipeline_refusal(None, Some("driver stopped".to_owned()))
            .expect_err("an internal driver refusal was accepted");
        assert_eq!(internal.kind(), ErrorKind::Unsupported, "{internal}");

        let both = pipeline_refusal(
            Some("invalid request".to_owned()),
            Some("driver stopped too".to_owned()),
        )
        .expect_err("two failures were accepted");
        assert_eq!(
            both.kind(),
            ErrorKind::Rendering,
            "validation did not take priority: {both}"
        );
        pipeline_refusal(None, None).expect("no pipeline failure was reported");
    }

    pub(super) fn one_quad(width: u32, height: u32) -> (Arc<RenderSnapshot>, Camera) {
        let shape = ShapeHandle::new(SessionId::new(), 1);
        let mesh = Mesh {
            topological_vertices: None,
            // XZ, facing the camera that `frame` places along -Y.
            positions: vec![
                -10.0, 0.0, -10.0, 10.0, 0.0, -10.0, 10.0, 0.0, 10.0, -10.0, 0.0, 10.0,
            ],
            normals: vec![
                0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0,
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            faces: vec![MeshFaceRange {
                face: SubShapeHandle::new(shape, SubShapeKind::Face, 0),
                first_index: 0,
                index_count: 6,
            }],
            edges: None,
        };
        let mut builder = SnapshotBuilder::new();
        let definition = builder.add_mesh(&mesh).expect("packs the quad");
        builder
            .place(definition, None, &Transform::IDENTITY, [0.0, 1.0, 0.0])
            .expect("places the quad");
        let snapshot = Arc::new(builder.build());
        let mut camera = Camera::new();
        camera.resize(width, height);
        camera
            .frame(snapshot.bounds().expect("the quad has an extent"))
            .expect("frames the quad");
        (snapshot, camera)
    }

    #[test]
    fn the_window_pipeline_really_has_one_colour_target() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        // No surface is needed to state the contract that failed in the real
        // window: a surface contributes one colour view, and the pipeline used
        // with it must accept a pass with exactly that one attachment. Draw a
        // real quad and read it back so merely accepting an empty pass cannot
        // satisfy the gate.
        let width = 64;
        let height = 64;
        let format = wgpu::TextureFormat::Bgra8UnormSrgb;
        let (snapshot, camera) = one_quad(width, height);
        let prepared = renderer
            .prepare(snapshot)
            .expect("uploads the window scene");

        let pixels = surface_pixels(&mut renderer, &prepared, &camera, format);
        let centre = ((height / 2 * width + width / 2) * 4) as usize;
        assert!(
            pixels[centre + 1] > 0,
            "the one-target pass accepted its pipeline but drew no green quad"
        );
    }

    fn surface_pixels(
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        format: wgpu::TextureFormat,
    ) -> Vec<u8> {
        marked_pixels(
            renderer,
            prepared,
            camera,
            format,
            Marked::Nothing,
            Hovered::Nothing,
        )
    }

    fn marked_pixels(
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        format: wgpu::TextureFormat,
        selected: Marked,
        hovered: Hovered,
    ) -> Vec<u8> {
        let (width, height) = (camera.width(), camera.height());
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ferritecad single-target window gate"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        renderer
            .draw_into(
                prepared,
                camera,
                selected,
                hovered,
                &Visibility::default(),
                &view,
                format,
                width,
                height,
                PixelRect::sized(width, height),
            )
            .expect("one-target pass accepts the one-target pipeline");

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let layout = renderer
            .validate_frame(width, height)
            .expect("the frame fits");
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ferritecad single-target window readback"),
            });
        let readback = renderer.readback(&mut encoder, &target, extent, layout);
        renderer.queue.submit(Some(encoder.finish()));
        renderer
            .take(readback, height, layout)
            .expect("reads the window target")
    }

    #[test]
    fn sloping_boundaries_resolve_coverage_and_material_survives_srgb() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };
        let (snapshot, mut camera) = one_quad(128, 128);
        camera.roll(0.37);
        let prepared = renderer.prepare(snapshot).expect("upload");
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let single = window_colour(&mut renderer, &prepared, &camera, &Visibility::default());
        let regular = surface_pixels(&mut renderer, &prepared, &camera, format);
        let centre = (64 * 128 + 64) * 4 + 1;
        // The offscreen identity pass returns linear colour. Encoding
        // 177 / 255 with the sRGB transfer gives byte 217.
        assert_eq!(single[centre], 177);
        let srgb = surface_pixels(&mut renderer, &prepared, &camera, format.add_srgb_suffix());
        let adapter = renderer.adapter().get_info();
        assert_eq!(
            (regular[centre], srgb[centre]),
            (217, 217),
            "missing display transfer on {adapter:?}"
        );
        // The coloured grid axes have different red and blue components.
        let intermediate = |pixels: &[u8]| {
            let green = pixels[centre];
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] == p[2] && (2..green - 1).contains(&p[1].saturating_sub(p[0])))
                .count()
        };
        assert_eq!(intermediate(&single), 0);
        let supported = |f| renderer.adapter().get_texture_format_features(f).flags;
        use wgpu::TextureFormatFeatureFlags as Flags;
        let required = Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE;
        let four = supported(format).contains(required)
            && supported(wgpu::TextureFormat::Rgba8UnormSrgb).contains(required)
            && supported(DEPTH_FORMAT).contains(Flags::MULTISAMPLE_X4);
        if four {
            assert!(intermediate(&regular) > 80, "missing fractional coverage");
        } else {
            assert_eq!(intermediate(&regular), 0);
        }
        // Half coverage by white ink over pure green gives 0.5 in the
        // red and blue channels. Resolving encoded levels would give 128.
        let half_white = |image: &[u8]| {
            image
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] == p[2] && p[0].abs_diff(188) <= 1 && p[1] > 225)
                .count()
        };
        if four {
            assert!(
                half_white(&regular) > 0,
                "plain surface resolved in display space"
            );
        }
        let targets = renderer.window_targets.as_ref().expect("targets");
        assert!(targets.resolved.is_none());
        if targets.colour.is_some() {
            assert!(intermediate(&srgb) > 80);
            assert!(
                half_white(&srgb) > 0,
                "sRGB surface resolved in display space"
            );
        }
        let face = prepared
            .snapshot()
            .face_of(0, 0)
            .expect("the quad's only face");
        for (selection, hover, expected) in [
            (Marked::Face(face), Hovered::Nothing, 99),
            (Marked::Nothing, Hovered::Face(face), 194),
        ] {
            for surface in [format, format.add_srgb_suffix()] {
                let pixels =
                    marked_pixels(&mut renderer, &prepared, &camera, surface, selection, hover);
                assert!(pixels[centre].abs_diff(expected) <= 1, "{}", pixels[centre]);
            }
        }

        // Exercise the non-MSAA transfer even on a four-sample adapter.
        let plain = Target {
            samples: 1,
            ..Target::window(renderer.adapter(), format)
        };
        let fallback = window_bytes(
            &mut renderer,
            &prepared,
            &camera,
            Marked::Nothing,
            Hovered::Nothing,
            &Visibility::default(),
            plain,
        );
        assert_eq!(fallback[centre], 217);
        assert_eq!(intermediate(&fallback), 0);

        // The same logical square at 1.5x, 2x and back at 1x.
        for size in [192, 256, 128] {
            camera.resize(size, size);
            let frame = surface_pixels(&mut renderer, &prepared, &camera, format);
            if size == 128 {
                assert_eq!(frame, regular);
            }
            let targets = renderer.window_targets.as_ref().expect("resized");
            assert_eq!(targets.depth.sample_count(), if four { 4 } else { 1 });
            assert_eq!(
                (targets.depth.width(), targets.depth.height()),
                (size, size)
            );
            let resolved = targets.resolved.as_ref().expect("plain surface transfer");
            assert_eq!(resolved.sample_count(), 1);
            assert_eq!(resolved.size(), targets.depth.size());
            if let Some(colour) = &targets.colour {
                assert_eq!(colour.size(), targets.depth.size());
                assert_eq!(colour.sample_count(), targets.depth.sample_count());
            }
        }
        renderer.release_targets();
        assert!(renderer.window_targets.is_none());
    }

    /// Draws one frame through the window path and reads the colour back.
    ///
    /// The window path presents rather than reads back, so this is the only
    /// way to compare what it draws with what the readback path draws. It is
    /// the single-sample pass followed by a copy: nothing about which definitions
    /// are drawn is decided here.
    fn window_colour(
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        visibility: &Visibility,
    ) -> Vec<u8> {
        window_colour_marked(
            renderer,
            prepared,
            camera,
            Marked::Nothing,
            Hovered::Nothing,
            visibility,
        )
    }

    /// The same window path, told what is chosen and what is asked about.
    fn window_colour_marked(
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
    ) -> Vec<u8> {
        window_bytes(
            renderer,
            prepared,
            camera,
            selected,
            hovered,
            visibility,
            Target::single(COLOUR_FORMAT),
        )
    }

    fn window_bytes(
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        pass: Target,
    ) -> Vec<u8> {
        let (width, height) = (camera.width(), camera.height());
        let format = pass.encode_into.unwrap_or(pass.format);
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ferritecad window comparison"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        renderer
            .draw_window(
                prepared,
                camera,
                selected,
                hovered,
                visibility,
                &view,
                pass,
                width,
                height,
                PixelRect::sized(width, height),
            )
            .expect("the window path draws");

        let layout = renderer
            .validate_frame(width, height)
            .expect("the frame fits");
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ferritecad window comparison readback"),
            });
        let readback = renderer.readback(
            &mut encoder,
            &target,
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            layout,
        );
        renderer.queue.submit(Some(encoder.finish()));
        renderer
            .take(readback, height, layout)
            .expect("reads the window target")
    }

    #[test]
    fn the_window_pipeline_hides_exactly_what_the_readback_pipeline_hides() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        // Two quads, one behind the other, so hiding one changes the picture.
        let shape = |id| ShapeHandle::new(SessionId::new(), id);
        let plate = |half: f32, y: f32, id: u64| Mesh {
            topological_vertices: None,
            positions: vec![
                -half, y, -half, half, y, -half, half, y, half, -half, y, half,
            ],
            normals: vec![
                0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0,
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            faces: vec![MeshFaceRange {
                face: SubShapeHandle::new(shape(id), SubShapeKind::Face, 0),
                first_index: 0,
                index_count: 6,
            }],
            edges: None,
        };
        let mut builder = SnapshotBuilder::new();
        let front = builder.add_mesh(&plate(20.0, 0.0, 1)).expect("packs");
        let rear = builder.add_mesh(&plate(4.0, 9.0, 2)).expect("packs");
        builder
            .place(front, None, &Transform::IDENTITY, [0.8, 0.2, 0.2])
            .expect("places");
        builder
            .place(rear, None, &Transform::IDENTITY, [0.2, 0.4, 0.9])
            .expect("places");
        let snapshot = Arc::new(builder.build());
        let mut camera = Camera::new();
        camera.resize(64, 64);
        camera
            .frame(snapshot.bounds().expect("an extent"))
            .expect("frames");
        let prepared = renderer.prepare(Arc::clone(&snapshot)).expect("uploads");

        let everything = Visibility::new(&snapshot);
        let mut hiding = everything.clone();
        assert!(hiding.hide(
            Marked::Definition(snapshot.pick_of(0).expect("drawn")),
            &snapshot
        ));

        // Both paths, both states. A filter applied in one and not the other
        // would show a part in the window that a click cannot reach, or the
        // reverse.
        let offscreen_all = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &everything,
            )
            .expect("draws")
            .colour()
            .to_vec();
        let offscreen_hiding = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &hiding,
            )
            .expect("draws")
            .colour()
            .to_vec();
        assert_ne!(
            offscreen_all, offscreen_hiding,
            "the gate compared two identical pictures"
        );

        // A drag moves just one definition for the submitted frame. The
        // following identity read must still address the undisplaced model.
        renderer
            .translate_draw(&prepared, 0, [18., 0., 0.])
            .expect("shift");
        let displaced = window_colour(&mut renderer, &prepared, &camera, &everything);
        assert_ne!(displaced, offscreen_all);
        assert_eq!(
            window_colour(&mut renderer, &prepared, &camera, &hiding),
            offscreen_hiding
        );
        renderer
            .translate_draw(&prepared, 0, [0.; 3])
            .expect("restore");

        // The picture being compared contains linework, so the comparisons
        // below are comparisons of a picture with lines in it rather than of
        // one that happens to have none.
        let ink = offscreen_all
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| {
                let luminance = 0.2126 * f32::from(pixel[0])
                    + 0.7152 * f32::from(pixel[1])
                    + 0.0722 * f32::from(pixel[2]);
                luminance < 30.0 && pixel[3] > 0
            })
            .count();
        assert!(
            ink > 20,
            "the gate compared a picture with no linework: {ink}"
        );

        assert_eq!(
            window_colour(&mut renderer, &prepared, &camera, &everything),
            offscreen_all,
            "the window and the readback disagree about what is drawn"
        );
        assert_eq!(
            window_colour(&mut renderer, &prepared, &camera, &hiding),
            offscreen_hiding,
            "the window and the readback disagree about what is hidden"
        );

        // And the same through the other projection, which is one matrix and
        // not a second path: what a window draws and what a click reads must
        // agree about how the world reaches the screen.
        let mut flat = camera;
        assert!(flat.set_projection(ferritecad_viewport::Projection::Orthographic));
        let offscreen_flat = renderer
            .render(
                &prepared,
                &flat,
                Marked::Nothing,
                Hovered::Nothing,
                &everything,
            )
            .expect("draws")
            .colour()
            .to_vec();
        assert_ne!(
            offscreen_flat, offscreen_all,
            "the projection changed nothing"
        );
        assert_eq!(
            window_colour(&mut renderer, &prepared, &flat, &everything),
            offscreen_flat,
            "the window and the readback disagree about the projection"
        );

        // And the same after a wheel aimed away from the middle, in both
        // projections. An anchored zoom is camera state and nothing else, so a
        // window that read it differently from a readback would put the pointer
        // over one part and a click on another.
        for mut aimed in [camera, flat] {
            let projection = aimed.projection_mode();
            aimed.zoom_at(0.45, 22.0, -17.0);
            let offscreen_aimed = renderer
                .render(
                    &prepared,
                    &aimed,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &everything,
                )
                .expect("draws")
                .colour()
                .to_vec();
            assert_ne!(
                offscreen_aimed, offscreen_all,
                "{projection:?}: the wheel changed nothing"
            );
            assert_eq!(
                window_colour(&mut renderer, &prepared, &aimed, &everything),
                offscreen_aimed,
                "{projection:?}: the window and the readback disagree about an aimed zoom"
            );
        }

        // And the same with the horizon turned, in both projections. A roll
        // is camera state like any other, so a window that read it differently
        // from a readback would draw the model at one angle and answer clicks
        // at another.
        for mut turned in [camera, flat] {
            let projection = turned.projection_mode();
            turned.roll(0.6);
            let offscreen_turned = renderer
                .render(
                    &prepared,
                    &turned,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &everything,
                )
                .expect("draws")
                .colour()
                .to_vec();
            assert_ne!(
                offscreen_turned, offscreen_all,
                "{projection:?}: the turn changed nothing"
            );
            assert_eq!(
                window_colour(&mut renderer, &prepared, &turned, &everything),
                offscreen_turned,
                "{projection:?}: the window and the readback disagree about a turned view"
            );
        }

        // And the same for a camera that a smart magnification framed tight
        // on part of the picture, and for the one it would go back to. A
        // camera is a camera whatever moved it, so this is the window and the
        // readback agreeing about a fit rather than about a gesture.
        for mut fitted in [camera, flat] {
            let projection = fitted.projection_mode();
            fitted
                .frame(([-4.0, 8.0, -4.0], [4.0, 10.0, 4.0]))
                .expect("a part of the picture is framable");
            let offscreen_fitted = renderer
                .render(
                    &prepared,
                    &fitted,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &everything,
                )
                .expect("draws")
                .colour()
                .to_vec();
            assert_ne!(
                offscreen_fitted, offscreen_all,
                "{projection:?}: framing tight changed nothing"
            );
            assert_eq!(
                window_colour(&mut renderer, &prepared, &fitted, &everything),
                offscreen_fitted,
                "{projection:?}: the window and the readback disagree about a magnified view"
            );
        }

        // And the same for the mask isolating leaves behind, which is the same
        // mask reached a different way: one representation, one consumer.
        let mut isolating = everything.clone();
        assert!(isolating.isolate(
            Marked::Definition(snapshot.pick_of(1).expect("drawn")),
            &snapshot
        ));
        let offscreen_isolating = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &isolating,
            )
            .expect("draws")
            .colour()
            .to_vec();
        assert_ne!(offscreen_isolating, offscreen_all);
        assert_eq!(
            window_colour(&mut renderer, &prepared, &camera, &isolating),
            offscreen_isolating,
            "the window and the readback disagree about what is isolated"
        );

        // And once one definition has been asked back, which is a third mask
        // reached a third way through the one representation both paths read.
        let mut shown = isolating.clone();
        assert!(shown.show(
            Marked::Definition(snapshot.pick_of(0).expect("drawn")),
            &snapshot
        ));
        let offscreen_shown = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &shown,
            )
            .expect("draws")
            .colour()
            .to_vec();
        assert_ne!(offscreen_shown, offscreen_isolating);
        assert_eq!(
            window_colour(&mut renderer, &prepared, &camera, &shown),
            offscreen_shown,
            "the window and the readback disagree about what came back"
        );
    }

    #[test]
    fn what_a_frame_is_drawn_against_is_the_size_the_shader_declares() {
        // The assertion beside the type is the real gate; this states the
        // number in a place a reader looking for it will find, and fails
        // loudly rather than at whichever driver notices a short binding.
        assert_eq!(
            std::mem::size_of::<GlobalsUniform>(),
            112,
            "Globals must stay the size WGSL rounds it to"
        );
        assert_eq!(std::mem::align_of::<GlobalsUniform>(), 4);
    }

    #[test]
    fn a_window_marks_the_same_edge_the_readback_marks() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        // Two faces of one definition meeting along an edge, so there is a
        // real edge to mark rather than an empty frame to compare.
        let shape = ShapeHandle::new(SessionId::new(), 9);
        let mesh = Mesh {
            topological_vertices: None,
            positions: vec![
                -6.0, 0.0, -6.0, 6.0, 0.0, -6.0, 6.0, 0.0, 0.0, -6.0, 0.0, 0.0, //
                -6.0, 0.0, 0.0, 6.0, 0.0, 0.0, 6.0, 0.0, 6.0, -6.0, 0.0, 6.0,
            ],
            normals: [0.0, -1.0, 0.0].repeat(8),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            faces: (0..2)
                .map(|face| MeshFaceRange {
                    face: SubShapeHandle::new(shape, SubShapeKind::Face, face),
                    first_index: face as u32 * 6,
                    index_count: 6,
                })
                .collect(),
            edges: Some(ferritecad_kernel::MeshEdges {
                segments: vec![3, 2, 4, 5, 0, 1],
                ranges: vec![
                    ferritecad_kernel::MeshEdgeRange {
                        edge: SubShapeHandle::new(shape, SubShapeKind::Edge, 0),
                        first_segment: 0,
                        segment_count: 2,
                    },
                    ferritecad_kernel::MeshEdgeRange {
                        edge: SubShapeHandle::new(shape, SubShapeKind::Edge, 1),
                        first_segment: 2,
                        segment_count: 1,
                    },
                ],
            }),
        };
        let mut builder = SnapshotBuilder::new();
        let definition = builder.add_mesh(&mesh).expect("packs");
        builder
            .place(definition, None, &Transform::IDENTITY, [0.15, 0.5, 0.85])
            .expect("places");
        let snapshot = Arc::new(builder.build());
        let mut camera = Camera::new();
        camera.resize(192, 192);
        camera
            .frame(snapshot.bounds().expect("drawn"))
            .expect("frames");
        let prepared = renderer.prepare(Arc::clone(&snapshot)).expect("prepares");
        let visibility = Visibility::new(&snapshot);
        let edge = snapshot.edge_of(0, 0).expect("numbered");

        let plain = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visibility,
            )
            .expect("draws")
            .colour()
            .to_vec();
        let marked = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Edge(edge),
                &visibility,
            )
            .expect("draws")
            .colour()
            .to_vec();
        // The comparison is worth making only if there is a mark in it.
        assert_ne!(plain, marked, "the readback drew no mark to compare");

        assert_eq!(
            window_colour_marked(
                &mut renderer,
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Edge(edge),
                &visibility,
            ),
            marked,
            "the window and the readback marked different pixels"
        );
        assert_eq!(
            window_colour_marked(
                &mut renderer,
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visibility,
            ),
            plain,
            "the window and the readback disagree without a mark"
        );
    }

    #[test]
    fn a_window_marks_the_same_corner_the_readback_marks() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        // Two faces of one definition with a real corner association, so there
        // is a corner to mark rather than an empty frame to compare.
        let shape = ShapeHandle::new(SessionId::new(), 9);
        let mesh = Mesh {
            positions: vec![
                -6.0, 0.0, -6.0, 6.0, 0.0, -6.0, 6.0, 0.0, 0.0, -6.0, 0.0, 0.0, //
                -6.0, 0.0, 0.0, 6.0, 0.0, 0.0, 6.0, 0.0, 6.0, -6.0, 0.0, 6.0,
            ],
            normals: [0.0, -1.0, 0.0].repeat(8),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            faces: (0..2)
                .map(|face| MeshFaceRange {
                    face: SubShapeHandle::new(shape, SubShapeKind::Face, face),
                    first_index: face as u32 * 6,
                    index_count: 6,
                })
                .collect(),
            edges: Some(ferritecad_kernel::MeshEdges {
                segments: vec![3, 2, 4, 5],
                ranges: vec![ferritecad_kernel::MeshEdgeRange {
                    edge: SubShapeHandle::new(shape, SubShapeKind::Edge, 0),
                    first_segment: 0,
                    segment_count: 2,
                }],
            }),
            // Position 3 and position 4 are the same model point, one copy in
            // each face: one corner with two face-local occurrences.
            topological_vertices: Some(ferritecad_kernel::MeshVertices {
                occurrences: vec![3, 4],
                ranges: vec![ferritecad_kernel::MeshVertexRange {
                    vertex: SubShapeHandle::new(shape, SubShapeKind::Vertex, 0),
                    first_occurrence: 0,
                    occurrence_count: 2,
                }],
            }),
        };
        let mut builder = SnapshotBuilder::new();
        let definition = builder.add_mesh(&mesh).expect("packs");
        builder
            .place(definition, None, &Transform::IDENTITY, [0.15, 0.5, 0.85])
            .expect("places");
        let snapshot = Arc::new(builder.build());
        let prepared = renderer.prepare(Arc::clone(&snapshot)).expect("prepares");
        let visibility = Visibility::new(&snapshot);

        // The picture's own identity, asked for rather than invented: a raw
        // number would name whatever happened to occupy it.
        let corner = snapshot.vertex_of(0, 0).expect("the picture numbers it");

        for projection in [
            ferritecad_viewport::Projection::Perspective,
            ferritecad_viewport::Projection::Orthographic,
        ] {
            let mut camera = Camera::new();
            camera.resize(192, 192);
            camera.set_projection(projection);
            camera
                .frame(snapshot.bounds().expect("drawn"))
                .expect("frames");

            let plain = renderer
                .render(
                    &prepared,
                    &camera,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &visibility,
                )
                .expect("draws")
                .colour()
                .to_vec();
            // A question about the corner and a choice of it, each drawn on
            // both paths. Both states, because a window that learned to draw
            // one and not the other would look right in every gate that asked
            // about a pointer only.
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for (what, selected, hovered) in [
                ("asked about", Marked::Nothing, Hovered::Vertex(corner)),
                ("chosen", Marked::Vertex(corner), Hovered::Nothing),
            ] {
                let marked = renderer
                    .render(&prepared, &camera, selected, hovered, &visibility)
                    .expect("draws")
                    .colour()
                    .to_vec();
                // The comparison is worth making only if there is a mark in it.
                assert_ne!(
                    plain, marked,
                    "{projection:?}: the readback drew no {what} corner mark to compare"
                );

                assert_eq!(
                    window_colour_marked(
                        &mut renderer,
                        &prepared,
                        &camera,
                        selected,
                        hovered,
                        &visibility,
                    ),
                    marked,
                    "{projection:?}: the window and the readback marked the {what} corner                      differently"
                );
                seen.push(marked);
            }
            // And the two states are not one state: a window drawing both the
            // same way would pass every comparison above.
            assert_ne!(
                seen[0], seen[1],
                "{projection:?}: a chosen corner is drawn exactly as a question about one"
            );

            assert_eq!(
                window_colour_marked(
                    &mut renderer,
                    &prepared,
                    &camera,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &visibility,
                ),
                plain,
                "{projection:?}: the window and the readback disagree without a mark"
            );
        }
    }

    #[test]
    fn a_window_draws_the_same_drawing_the_readback_draws() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        let (snapshot, camera) = one_quad(200, 200);
        // In front of the plate, so the drawing is over the model and over the
        // backdrop both, and reaching outside it so neither half is missing.
        let mut builder = ferritecad_viewport::SketchDrawingBuilder::new();
        let run: Vec<[f64; 3]> = vec![
            [-14.0, -4.0, -14.0],
            [14.0, -4.0, -14.0],
            [14.0, -4.0, 14.0],
            [-14.0, -4.0, 14.0],
            [-14.0, -4.0, -14.0],
        ];
        builder
            .stroke(ferritecad_viewport::SketchStyle::Model, &run)
            .expect("a square is drawable");
        builder
            .stroke(
                ferritecad_viewport::SketchStyle::Construction,
                &[[-14.0, -4.0, 0.0], [14.0, -4.0, 0.0]],
            )
            .expect("a guide is drawable");
        builder
            .point(ferritecad_viewport::SketchStyle::Model, [0.0, -4.0, 8.0])
            .expect("a point is drawable");

        let prepared = renderer.prepare(Arc::clone(&snapshot)).expect("uploads");
        let prepared = renderer
            .prepare_sketches(prepared, &[builder.build()])
            .expect("the drawings upload");
        let visibility = Visibility::new(&snapshot);

        let offscreen = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visibility,
            )
            .expect("draws");

        // Proven to contain a drawing before the two are compared: two frames
        // that agree because neither drew anything would pass a comparison
        // and say nothing at all.
        let ink = SKETCH_COLOUR.map(|channel| (channel * 255.0).round() as u8);
        let drawn = offscreen
            .colour()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| {
                pixel[0].abs_diff(ink[0]) <= 2
                    && pixel[1].abs_diff(ink[1]) <= 2
                    && pixel[2].abs_diff(ink[2]) <= 2
            })
            .count();
        assert!(drawn > 0, "the frame being compared holds no drawing");

        let window = window_colour(&mut renderer, &prepared, &camera, &visibility);
        assert_eq!(
            window,
            offscreen.colour(),
            "a window and a readback drew different pictures of one document's drawings"
        );
    }

    #[test]
    fn the_window_learns_every_pipeline_for_a_format_together() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        // What makes the early return in `ensure_surface_pipeline` safe is that
        // the six maps move together: they are written only there, and only
        // after one refusal check, so a format is either in all of them or in
        // none. Asked directly here, because the compiler cannot see it and the
        // early return would otherwise be free to drift out of step with them.
        let format = Target::single(COLOUR_FORMAT);
        assert!(!renderer.surface_pipelines.contains_key(&format));
        assert!(!renderer.corner_mark_surface_pipelines.contains_key(&format));
        assert!(!renderer.sketch_surface_pipelines.contains_key(&format));

        renderer
            .ensure_surface_pipeline(format)
            .expect("a window format this build draws into");

        for (what, present) in [
            ("model", renderer.surface_pipelines.contains_key(&format)),
            (
                "grid",
                renderer.grid_surface_pipelines.contains_key(&format),
            ),
            (
                "lines",
                renderer.line_surface_pipelines.contains_key(&format),
            ),
            (
                "edge marks",
                renderer.edge_mark_surface_pipelines.contains_key(&format),
            ),
            (
                "corner marks",
                renderer.corner_mark_surface_pipelines.contains_key(&format),
            ),
            (
                "sketches",
                renderer.sketch_surface_pipelines.contains_key(&format),
            ),
        ] {
            assert!(present, "the window learned no {what} pipeline");
        }

        // And asking again is a no-op rather than a rebuild.
        let again = renderer.ensure_surface_pipeline(format);
        assert!(again.is_ok());
        assert!(renderer.corner_mark_surface_pipelines.contains_key(&format));
    }

    #[test]
    fn contradictory_targets_never_make_a_face_of_another_definition() {
        let shape = ShapeHandle::new(SessionId::new(), 1);
        let mesh = |ordinal| Mesh {
            topological_vertices: None,
            positions: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            faces: vec![MeshFaceRange {
                face: SubShapeHandle::new(shape, SubShapeKind::Face, ordinal),
                first_index: 0,
                index_count: 3,
            }],
            edges: Some(ferritecad_kernel::MeshEdges {
                segments: vec![0, 1],
                ranges: vec![ferritecad_kernel::MeshEdgeRange {
                    edge: SubShapeHandle::new(shape, SubShapeKind::Edge, ordinal),
                    first_segment: 0,
                    segment_count: 1,
                }],
            }),
        };
        let mut builder = SnapshotBuilder::new();
        builder.add_mesh(&mesh(0)).expect("packs first");
        builder.add_mesh(&mesh(1)).expect("packs second");
        let snapshot = Arc::new(builder.build());
        let frame = Frame {
            sectioned: false,
            vertices: Vec::new(),
            snapshot: Arc::clone(&snapshot),
            width: 1,
            height: 1,
            colour: vec![0; 4],
            picks: vec![1],
            // Face two belongs to definition two, not the definition target.
            faces: vec![2],
            // And so does edge two.
            edges: vec![2],
        };

        let hit = frame.hit_at(0, 0);
        assert_eq!(hit.definition(), snapshot.pick_of(0).expect("first pick"));
        assert_eq!(hit.face(), FacePickId::NOTHING);
        assert_eq!(
            hit.edge(),
            EdgePickId::NOTHING,
            "an edge of another definition was kept"
        );
        // The raw target is reported as it stands. Refusing it is what a hit
        // does about a contradiction, not what a readback does about a value.
        assert_eq!(
            frame.edge_at(0, 0),
            snapshot
                .edge_of(1, 0)
                .expect("the second definition's edge"),
        );

        // The agreeing case, so the refusal above is about the contradiction
        // and not about edges never surviving at all.
        let agreeing = Frame {
            sectioned: false,
            vertices: Vec::new(),
            snapshot: Arc::clone(&snapshot),
            width: 1,
            height: 1,
            colour: vec![0; 4],
            picks: vec![1],
            faces: vec![1],
            edges: vec![1],
        };
        let hit = agreeing.hit_at(0, 0);
        assert_eq!(hit.definition(), snapshot.pick_of(0).expect("first pick"));
        assert_eq!(hit.face(), snapshot.face_of(0, 0).expect("first face"));
        assert_eq!(hit.edge(), snapshot.edge_of(0, 0).expect("first edge"));
    }

    #[test]
    fn an_edge_that_does_not_bound_the_pixels_face_is_not_a_hit() {
        let shape = ShapeHandle::new(SessionId::new(), 1);
        let mesh = Mesh {
            topological_vertices: None,
            positions: vec![
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0,
                1.0, 0.0,
            ],
            normals: vec![
                0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0,
                0.0, 1.0,
            ],
            indices: vec![0, 1, 2, 3, 4, 5],
            faces: (0..2)
                .map(|ordinal| MeshFaceRange {
                    face: SubShapeHandle::new(shape, SubShapeKind::Face, ordinal),
                    first_index: ordinal as u32 * 3,
                    index_count: 3,
                })
                .collect(),
            edges: Some(ferritecad_kernel::MeshEdges {
                segments: vec![0, 1],
                ranges: vec![ferritecad_kernel::MeshEdgeRange {
                    edge: SubShapeHandle::new(shape, SubShapeKind::Edge, 0),
                    first_segment: 0,
                    segment_count: 1,
                }],
            }),
        };
        let mut builder = SnapshotBuilder::new();
        builder.add_mesh(&mesh).expect("packs");
        let snapshot = Arc::new(builder.build());
        let first_face = snapshot.face_of(0, 0).expect("first face");
        let other_face = snapshot.face_of(0, 1).expect("other face");
        let edge = snapshot.edge_of(0, 0).expect("edge");
        assert!(snapshot.edge_bounds_face(edge, first_face));
        assert!(!snapshot.edge_bounds_face(edge, other_face));

        let frame = Frame {
            sectioned: false,
            vertices: Vec::new(),
            snapshot: Arc::clone(&snapshot),
            width: 1,
            height: 1,
            colour: vec![0; 4],
            picks: vec![1],
            faces: vec![other_face.to_raw()],
            edges: vec![edge.to_raw()],
        };
        let hit = frame.hit_at(0, 0);
        assert_eq!(hit.definition(), snapshot.pick_of(0).expect("definition"));
        assert_eq!(hit.face(), other_face);
        assert_eq!(hit.edge(), EdgePickId::NOTHING);
        assert_eq!(frame.edge_at(0, 0), edge, "the raw target is unchanged");

        let agreeing = Frame {
            sectioned: false,
            vertices: Vec::new(),
            snapshot,
            width: 1,
            height: 1,
            colour: vec![0; 4],
            picks: vec![1],
            faces: vec![first_face.to_raw()],
            edges: vec![edge.to_raw()],
        };
        assert_eq!(agreeing.hit_at(0, 0).edge(), edge);
    }

    #[test]
    fn an_edge_value_from_outside_the_frame_or_the_picture_names_nothing() {
        let shape = ShapeHandle::new(SessionId::new(), 1);
        let mesh = Mesh {
            topological_vertices: None,
            positions: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            faces: vec![MeshFaceRange {
                face: SubShapeHandle::new(shape, SubShapeKind::Face, 0),
                first_index: 0,
                index_count: 3,
            }],
            edges: Some(ferritecad_kernel::MeshEdges {
                segments: vec![0, 1],
                ranges: vec![ferritecad_kernel::MeshEdgeRange {
                    edge: SubShapeHandle::new(shape, SubShapeKind::Edge, 0),
                    first_segment: 0,
                    segment_count: 1,
                }],
            }),
        };
        let mut builder = SnapshotBuilder::new();
        builder.add_mesh(&mesh).expect("packs");
        let snapshot = Arc::new(builder.build());
        let frame = Frame {
            sectioned: false,
            vertices: Vec::new(),
            snapshot,
            width: 1,
            height: 1,
            colour: vec![0; 4],
            picks: vec![1],
            faces: vec![1],
            // A number no edge of this picture carries.
            edges: vec![9],
        };

        assert_eq!(frame.edge_at(0, 0), EdgePickId::NOTHING);
        assert_eq!(
            frame.edge_at(1, 0),
            EdgePickId::NOTHING,
            "outside the width"
        );
        assert_eq!(
            frame.edge_at(0, 1),
            EdgePickId::NOTHING,
            "outside the height"
        );
        assert_eq!(frame.hit_at(0, 0).edge(), EdgePickId::NOTHING);
    }
}

#[cfg(test)]
mod aperture_tests;
