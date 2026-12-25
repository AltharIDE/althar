//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred.
//!
//! A frame that has one is drawn into a texture of its own, as a window's can't be read, or in the one the last frame is
//! kept in, a stretch at a time: what is under the box, then the box from it, then the rest over it; then it is copied to the window. What is under a box is
//! halved until its blur is a few pixels wide, so the blur costs as little for a wide one as for a narrow one. All of it
//! is made when a box first shows, its textures are let go with the last, and the rest once none has shown for a while.

use std::cell::OnceCell;
#[cfg(not(target_family = "wasm"))]
use std::time::{Duration, Instant};

use gpui::{Backdrop, BackdropParams, BackdropPlan, BackdropStrip, DevicePixels, Size};

/// Written after either of the renderer's own shaders, whose functions it calls.
pub(crate) const SHADERS: &str = include_str!("shaders_backdrop.wgsl");

/// How long after the last box its passes are kept for the next: made, they are some 2 MB with a software driver, and
/// making them costs the frame that needs them.
#[cfg(not(target_family = "wasm"))]
pub(crate) const KEPT_FOR: Duration = Duration::from_secs(60);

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
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    /// Each step's, made as it is first taken: a group that fades as one takes but the last of them.
    pipelines: [OnceCell<wgpu::RenderPipeline>; 4],
    format: wgpu::TextureFormat,
    depth: wgpu::TextureFormat,
    frame: Option<Target>,
    levels: Vec<Levels>,
    /// The copies of what is under a group that fades as one, each as large as it.
    kept: Vec<Option<Target>>,
    uniforms: Vec<wgpu::Buffer>,
    /// How many of `uniforms` this frame has taken.
    taken: usize,
    /// When the last box went, where none shows.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) rests: Option<Instant>,
}

/// A box's blur as it was drawn, ready to be laid in it; or a copy of what was under a group, for each of its strips.
pub(crate) struct Blurred(Vec<wgpu::BindGroup>);

/// What its shaders do to a frame, a pipeline each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Halve,
    Blur,
    Present,
    Draw,
}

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
        Backdrops {
            module,
            pipeline_layout,
            pipelines: Default::default(),
            depth,
            layout,
            sampler,
            format,
            frame: None,
            levels: Vec::new(),
            kept: Vec::new(),
            uniforms: Vec::new(),
            taken: 0,
            #[cfg(not(target_family = "wasm"))]
            rests: None,
        }
    }

    fn pipeline(&self, device: &wgpu::Device, step: Step) -> &wgpu::RenderPipeline {
        self.pipelines[step as usize].get_or_init(|| {
            let (name, vertex, fragment) = match step {
                Step::Halve => ("backdrop_halve", "vs_backdrop_whole", "fs_backdrop_halve"),
                Step::Blur => ("backdrop_blur", "vs_backdrop_whole", "fs_backdrop_blur"),
                Step::Present => (
                    "backdrop_present",
                    "vs_backdrop_whole",
                    "fs_backdrop_present",
                ),
                Step::Draw => ("backdrop", "vs_backdrop", "fs_backdrop"),
            };
            let over = step == Step::Draw;
            // The one drawn among the frame's own is under all that its stretch draws, which it is drawn before.
            let depth_stencil = over.then_some(wgpu::DepthStencilState {
                format: self.depth,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            });
            let blend = over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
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
        })
    }

    /// Whether what it draws into is of this format still.
    pub(crate) fn draws(&self, format: wgpu::TextureFormat) -> bool {
        self.format == format
    }

    /// Lets go of the textures: no box shows. Whether none has for so long that the rest may go too.
    pub(crate) fn release(&mut self) -> bool {
        self.frame = None;
        self.levels.clear();
        self.kept.clear();
        self.uniforms.clear();
        #[cfg(not(target_family = "wasm"))]
        return self.rests.get_or_insert_with(Instant::now).elapsed() >= KEPT_FOR;
        #[cfg(target_family = "wasm")]
        false
    }

    /// Starts a frame `size` large with `count` boxes, and `kept` copies of what is under one: what it is drawn into,
    /// or `None` where it is drawn into the window's own texture, which can be copied from (`direct`).
    pub(crate) fn begin(
        &mut self,
        device: &wgpu::Device,
        size: Size<DevicePixels>,
        count: usize,
        kept: usize,
        direct: bool,
    ) -> Option<wgpu::TextureView> {
        self.taken = 0;
        #[cfg(not(target_family = "wasm"))]
        {
            self.rests = None;
        }
        self.levels.truncate(count);
        self.levels.resize_with(count, Levels::default);
        self.kept.truncate(kept);
        self.kept.resize_with(kept, || None);
        if direct {
            self.frame = None;
            return None;
        }
        let (width, height) = (size.width.0 as u32, size.height.0 as u32);
        let frame = self
            .frame
            .take()
            .filter(|frame| (frame.texture.width(), frame.texture.height()) == (width, height))
            .unwrap_or_else(|| texture(device, self.format, "backdrop_frame", width, height));
        Some(self.frame.insert(frame).view.clone())
    }

    /// Blurs what the frame, drawn into `window` where it has no texture of its own, has under `backdrop`, the frame's
    /// `index`th: `None` where none of it is in the window.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn blur(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        window: &wgpu::TextureView,
        index: usize,
        backdrop: &Backdrop,
        size: Size<DevicePixels>,
    ) -> Option<Blurred> {
        let plan = backdrop.plan(size)?;
        let mut from = (self.frame.as_ref())
            .map_or(window, |frame| &frame.view)
            .clone();
        for (level, half) in plan.halves.iter().enumerate() {
            let levels = self.levels.get_mut(index)?;
            if let Some(target) = fitting(device, self.format, levels.halved.get(level), *half) {
                levels.halved.truncate(level);
                levels.halved.push(target);
            }
            let to = levels.halved.get(level)?.view.clone();
            let bound = self.bind(device, queue, plan.halve(level, false), &from);
            pass(
                encoder,
                self.pipeline(device, Step::Halve),
                &bound,
                &to,
                *half,
            );
            from = to;
        }
        let size = plan.blurred();
        let levels = self.levels.get_mut(index)?;
        levels.halved.truncate(plan.halves.len());
        if let Some(target) = fitting(device, self.format, levels.across.as_ref(), size) {
            levels.across = Some(target);
        }
        let across = levels.across.as_ref()?.view.clone();
        for (down, from, to) in [(false, &from, &across), (true, &across, &from)] {
            let bound = self.bind(device, queue, plan.blur(down), from);
            pass(encoder, self.pipeline(device, Step::Blur), &bound, to, size);
        }
        Some(Blurred(vec![self.bind(device, queue, plan.draw(), &from)]))
    }

    /// Keeps a copy of what the frame, drawn into `window` where it has no texture of its own, has under `backdrop`,
    /// as `group`.
    pub(crate) fn keep(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        window: &wgpu::Texture,
        backdrop: &Backdrop,
        group: u32,
        size: Size<DevicePixels>,
    ) {
        let Some([x, y, width, height]) = backdrop.region(size) else {
            return;
        };
        let Some(kept) = self.kept.get_mut(group as usize) else {
            return;
        };
        if let Some(target) = fitting(device, self.format, kept.as_ref(), [width, height]) {
            *kept = Some(target);
        }
        let Some(kept) = kept else { return };
        let frame = self.frame.as_ref().map_or(window, |frame| &frame.texture);
        let mut from = frame.as_image_copy();
        from.origin = wgpu::Origin3d {
            x: x as u32,
            y: y as u32,
            z: 0,
        };
        encoder.copy_texture_to_texture(
            from,
            kept.texture.as_image_copy(),
            wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The copy `group` kept, to be laid back over what was drawn since: in `strips`.
    pub(crate) fn lay_back(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        backdrop: &Backdrop,
        group: u32,
        strips: &[BackdropStrip],
        size: Size<DevicePixels>,
    ) -> Option<Blurred> {
        let kept = self.kept.get(group as usize)?.as_ref()?.view.clone();
        let strips = strips.iter().filter_map(|strip| {
            let params = backdrop.lay_back(strip, size)?;
            Some(self.bind(device, queue, params, &kept))
        });
        Some(Blurred(strips.collect()))
    }

    /// Lays a box's blur in it, or a copy back.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        blurred: &Blurred,
        pass: &mut wgpu::RenderPass<'_>,
    ) {
        pass.set_pipeline(self.pipeline(device, Step::Draw));
        for bound in &blurred.0 {
            pass.set_bind_group(0, bound, &[]);
            pass.draw(0..4, 0..1);
        }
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
        let bound = self.bind(device, queue, BackdropParams::default(), &view);
        pass(
            encoder,
            self.pipeline(device, Step::Present),
            &bound,
            window,
            size,
        );
    }

    fn bind(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        params: BackdropParams,
        source: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if self.uniforms.len() <= self.taken {
            self.uniforms
                .push(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("backdrop_params"),
                    size: size_of::<BackdropParams>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        let uniform = &self.uniforms[self.taken];
        self.taken += 1;
        queue.write_buffer(uniform, 0, params.as_bytes());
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
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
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
    let (width, height) = BackdropPlan::texture_size(size);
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
