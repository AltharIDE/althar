//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred.
//!
//! A frame that has one is drawn into a texture of its own, as a window's can't be read, a stretch at a time: what is
//! under the box, then the box from it, then the rest over it; then it is copied to the window. What is under a box is
//! halved until its blur is a few pixels wide, so the blur costs as little for a wide one as for a narrow one. All of it
//! is made when a box first shows, and its textures are let go with the last.

use bytemuck::{Pod, Zeroable};
use gpui::{Backdrop, Bounds, Corners, DevicePixels, ScaledPixels, Size};

/// Written after either of the renderer's own shaders, whose functions it calls.
pub(crate) const SHADERS: &str = include_str!("shaders_backdrop.wgsl");

/// The widest a blur is drawn, in the pixels it is drawn in: what is wider is drawn smaller.
const WIDEST: f32 = 4.;

/// Textures are made this many pixels larger than they need be at most, so a box that grows as it opens keeps them.
const GRAIN: u32 = 64;

/// As `BackdropParams` in shaders_backdrop.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Params {
    source: [f32; 4],
    size: [f32; 2],
    direction: [f32; 2],
    bounds: [f32; 4],
    content_mask: [f32; 4],
    rounding: [f32; 4],
    corner_radii: [f32; 4],
    rounding_radii: [f32; 4],
    viewport_size: [f32; 2],
    sigma: f32,
    saturation: f32,
    opacity: f32,
    pad: [u32; 3],
}

fn corners(corners: Corners<ScaledPixels>) -> [f32; 4] {
    [
        corners.top_left.as_f32(),
        corners.top_right.as_f32(),
        corners.bottom_right.as_f32(),
        corners.bottom_left.as_f32(),
    ]
}

fn rectangle(bounds: Bounds<ScaledPixels>) -> [f32; 4] {
    [
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    ]
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// What a box's blur is drawn in: what is under it halved, once and again, and the last of them blurred one way.
#[derive(Default)]
struct Levels {
    halved: Vec<Target>,
    across: Option<Target>,
}

/// The passes, and the textures of the boxes that show now.
pub(crate) struct Backdrops {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    halve: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    draw: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    frame: Option<Target>,
    levels: Vec<Levels>,
    uniforms: Vec<wgpu::Buffer>,
    /// How many of `uniforms` this frame has taken.
    taken: usize,
}

/// A box's blur as it was drawn, ready to be laid in it.
pub(crate) struct Blurred(wgpu::BindGroup);

impl Backdrops {
    pub(crate) fn new(
        device: &wgpu::Device,
        shaders: &str,
        format: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
    ) -> Backdrops {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_shaders"),
            source: wgpu::ShaderSource::Wgsl(format!("{shaders}\n{SHADERS}").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("backdrop_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name: &str, vertex: &str, fragment: &str, over: bool| {
            // The one drawn among the frame's own is under all that its stretch draws, which it is drawn before.
            let depth_stencil = over.then_some(wgpu::DepthStencilState {
                format: depth,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            });
            let blend = over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Backdrops {
            halve: pipeline(
                "backdrop_halve",
                "vs_backdrop_whole",
                "fs_backdrop_halve",
                false,
            ),
            blur: pipeline(
                "backdrop_blur",
                "vs_backdrop_whole",
                "fs_backdrop_blur",
                false,
            ),
            draw: pipeline("backdrop", "vs_backdrop", "fs_backdrop", true),
            present: pipeline(
                "backdrop_present",
                "vs_backdrop_whole",
                "fs_backdrop_present",
                false,
            ),
            layout,
            sampler,
            format,
            frame: None,
            levels: Vec::new(),
            uniforms: Vec::new(),
            taken: 0,
        }
    }

    /// Whether what it draws into is of this format still.
    pub(crate) fn draws(&self, format: wgpu::TextureFormat) -> bool {
        self.format == format
    }

    /// Lets go of the textures: no box shows.
    pub(crate) fn release(&mut self) {
        self.frame = None;
        self.levels.clear();
        self.uniforms.clear();
    }

    /// Starts a frame `size` large with `count` boxes: what it is drawn into.
    pub(crate) fn begin(
        &mut self,
        device: &wgpu::Device,
        size: Size<DevicePixels>,
        count: usize,
    ) -> wgpu::TextureView {
        self.taken = 0;
        self.levels.truncate(count);
        self.levels.resize_with(count, Levels::default);
        let (width, height) = (size.width.0 as u32, size.height.0 as u32);
        let frame = self
            .frame
            .take()
            .filter(|frame| (frame.texture.width(), frame.texture.height()) == (width, height))
            .unwrap_or_else(|| texture(device, self.format, "backdrop_frame", width, height));
        self.frame.insert(frame).view.clone()
    }

    /// Blurs what the frame has under `backdrop`, the frame's `index`th: `None` where none of it is in the window.
    pub(crate) fn blur(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        index: usize,
        backdrop: &Backdrop,
        size: Size<DevicePixels>,
    ) -> Option<Blurred> {
        let frame = self.frame.as_ref()?.view.clone();
        let viewport = [size.width.0 as f32, size.height.0 as f32];
        let [x, y, width, height] = rectangle(backdrop.bounds);
        let (left, top) = (x.max(0.).floor(), y.max(0.).floor());
        let right = (x + width).min(viewport[0]).ceil();
        let bottom = (y + height).min(viewport[1]).ceil();
        if right <= left || bottom <= top {
            return None;
        }
        let within = [left, top, right - left, bottom - top];

        let mut sigma = backdrop.blur_radius.as_f32();
        let mut source = within;
        let mut from = frame;
        let mut level = 0;
        // Halved once at least, so there is something of its own to blur.
        while level == 0 || sigma > WIDEST {
            let half = [(source[2] / 2.).ceil(), (source[3] / 2.).ceil()];
            let levels = self.levels.get_mut(index)?;
            let target = fitting(device, self.format, levels.halved.get(level), half);
            if let Some(target) = target {
                levels.halved.truncate(level);
                levels.halved.push(target);
            }
            let to = levels.halved.get(level)?.view.clone();
            let params = Params {
                source,
                size: half,
                ..Params::default()
            };
            let bound = self.bind(device, queue, params, &from);
            pass(encoder, &self.halve, &bound, &to, half);
            (from, source) = (to, [0., 0., half[0], half[1]]);
            sigma /= 2.;
            level += 1;
        }
        let size = [source[2], source[3]];
        let levels = self.levels.get_mut(index)?;
        levels.halved.truncate(level);
        if let Some(target) = fitting(device, self.format, levels.across.as_ref(), size) {
            levels.across = Some(target);
        }
        let across = levels.across.as_ref()?.view.clone();
        for (direction, from, to) in [([1., 0.], &from, &across), ([0., 1.], &across, &from)] {
            let params = Params {
                size,
                direction,
                sigma: sigma.max(0.1),
                ..Params::default()
            };
            let bound = self.bind(device, queue, params, from);
            pass(encoder, &self.blur, &bound, to, size);
        }
        // A half of an odd side covers half a pixel more than the side has.
        let covers = (1_u32 << level) as f32;
        let params = Params {
            source: [left, top, size[0] * covers, size[1] * covers],
            size,
            bounds: rectangle(backdrop.bounds),
            content_mask: rectangle(backdrop.content_mask.bounds),
            rounding: rectangle(backdrop.rounding.bounds),
            corner_radii: corners(backdrop.corner_radii),
            rounding_radii: corners(backdrop.rounding.corner_radii),
            viewport_size: viewport,
            saturation: backdrop.saturation,
            opacity: backdrop.opacity,
            ..Params::default()
        };
        Some(Blurred(self.bind(device, queue, params, &from)))
    }

    /// Lays a box's blur in it.
    pub(crate) fn draw(&self, blurred: &Blurred, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(0, &blurred.0, &[]);
        pass.draw(0..4, 0..1);
    }

    /// Copies the frame to the window.
    pub(crate) fn present(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        window: &wgpu::TextureView,
    ) {
        let Some(frame) = &self.frame else { return };
        let size = [frame.texture.width() as f32, frame.texture.height() as f32];
        let view = frame.view.clone();
        let bound = self.bind(device, queue, Params::default(), &view);
        pass(encoder, &self.present, &bound, window, size);
    }

    fn bind(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        params: Params,
        source: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if self.uniforms.len() <= self.taken {
            self.uniforms
                .push(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("backdrop_params"),
                    size: size_of::<Params>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        let uniform = &self.uniforms[self.taken];
        self.taken += 1;
        queue.write_buffer(uniform, 0, bytemuck::bytes_of(&params));
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop_bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

fn texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    label: &str,
    width: u32,
    height: u32,
) -> Target {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target { texture, view }
}

/// A texture for `size`, where `kept` isn't one that holds it without much to spare.
fn fitting(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    kept: Option<&Target>,
    size: [f32; 2],
) -> Option<Target> {
    let [width, height] = size.map(|side| (side as u32).max(1).next_multiple_of(GRAIN));
    let fits =
        kept.is_some_and(|kept| (kept.texture.width(), kept.texture.height()) == (width, height));
    (!fits).then(|| texture(device, format, "backdrop_level", width, height))
}

/// One pass over the first `size` pixels of `to`.
fn pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bound: &wgpu::BindGroup,
    to: &wgpu::TextureView,
    size: [f32; 2],
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("backdrop_pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: to,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bound, &[]);
    pass.set_viewport(0., 0., size[0], size[1], 0., 1.);
    pass.draw(0..4, 0..1);
}
