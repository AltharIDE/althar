//! The last frame, kept: the next is drawn over it, but for what it shows as it was ([`gpui::Squares`]), and copied to the
//! window. A software renderer pays for each pixel, so a word that comes costs it that word, and not the window. A
//! graphics card pays little for them, and the copy and the texture are its own cost: it draws every frame whole.

use gpui::{DevicePixels, Moved, Scene, Size, Squares};

pub(crate) struct KeptFrame {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) squares: Squares,
    /// What of a scene is drawn again, kept for its room.
    pub(crate) part: Scene,
    empties: Empties,
    /// What a part that moves goes through, as a texture can't be copied over itself: as large as a list or a thread that
    /// scrolls, and let go of once frames have come for a while in which none does.
    through: Option<wgpu::Texture>,
    /// How many frames have moved nothing since the last that did.
    still: u8,
}

/// After how many frames in a row that move nothing what a part goes through is let go of: past those between two notches of
/// a wheel, and fewer than a scrollbar takes to fade once a list is left.
const STILL: u8 = 8;

/// Sets what is in the scissor to one colour, whatever was there, as clearing a target does all of it.
struct Empties(wgpu::RenderPipeline);

const EMPTIES: &str = "
@vertex
fn vs_empty(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_empty() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}
";

impl KeptFrame {
    pub(crate) fn new(
        device: &wgpu::Device,
        size: Size<DevicePixels>,
        format: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kept_frame"),
            size: wgpu::Extent3d {
                width: size.width.0 as u32,
                height: size.height.0 as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        KeptFrame {
            texture,
            view,
            squares: Squares::default(),
            part: Scene::default(),
            empties: Empties::new(device, format, depth),
            through: None,
            still: 0,
        }
    }

    pub(crate) fn fits(&self, size: Size<DevicePixels>, format: wgpu::TextureFormat) -> bool {
        self.texture.width() == size.width.0 as u32
            && self.texture.height() == size.height.0 as u32
            && self.texture.format() == format
    }

    /// Hears of each frame, and whether it moves a part.
    pub(crate) fn drawn(&mut self, moves: bool) {
        self.still = if moves { 0 } else { self.still.saturating_add(1) };
        if self.still >= STILL {
            self.through = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn has_way(&self) -> bool {
        self.through.is_some()
    }

    /// Has what a part this large goes through.
    pub(crate) fn make_way(&mut self, device: &wgpu::Device, moved: &Moved) {
        let [width, height] = moved.size;
        let through = self
            .through
            .take()
            .filter(|through| through.width() >= width && through.height() >= height)
            .unwrap_or_else(|| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("kept_frame_through"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.texture.format(),
                    usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            });
        self.through = Some(through);
    }

    /// Moves a part of it, which has its way made.
    pub(crate) fn moves(&self, moved: Moved, encoder: &mut wgpu::CommandEncoder) {
        let Some(through) = &self.through else { return };
        let [width, height] = moved.size;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let part = |[x, y]: [u32; 2]| wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..self.texture.as_image_copy()
        };
        encoder.copy_texture_to_texture(part(moved.from), through.as_image_copy(), size);
        encoder.copy_texture_to_texture(through.as_image_copy(), part(moved.to), size);
    }

    /// Copies it to the window's own.
    pub(crate) fn copy_to(&self, window: &wgpu::Texture, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_texture(
            self.texture.as_image_copy(),
            window.as_image_copy(),
            window.size(),
        );
    }

    pub(crate) fn emptying(&self) -> &wgpu::RenderPipeline {
        &self.empties.0
    }
}

impl Empties {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, depth: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kept_frame_shaders"),
            source: wgpu::ShaderSource::Wgsl(EMPTIES.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kept_frame_layout"),
            ..Default::default()
        });
        // The colour is the pass' blend constant, and nothing of what was there.
        let of_the_constant = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::Zero,
            operation: wgpu::BlendOperation::Add,
        };
        Empties(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("kept_frame_empties"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_empty"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_empty"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: of_the_constant,
                            alpha: of_the_constant,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            }),
        )
    }
}

/// Whether frames are kept on `adapter`: where the processor draws them. `GPUI_KEEP_FRAME` says otherwise, `1` or `0`.
pub(crate) fn keeps(adapter: &wgpu::AdapterInfo) -> bool {
    match std::env::var("GPUI_KEEP_FRAME").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => adapter.device_type == wgpu::DeviceType::Cpu,
    }
}

/// How frames go to the screen: as the window asks, or one after another as it takes them. Where the processor draws, not
/// even so where the system can do without: a frame given to it would be waited for on the thread that lays out the next,
/// until the screen's own beat, so one that is late by a little is late by all of it.
pub(crate) fn present_mode(
    adapter: &wgpu::Adapter,
    surface: &wgpu::SurfaceCapabilities,
    asked: Option<wgpu::PresentMode>,
) -> wgpu::PresentMode {
    let drawn_by_the_processor = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
    mode(drawn_by_the_processor, &surface.present_modes, asked)
}

fn mode(
    drawn_by_the_processor: bool,
    has: &[wgpu::PresentMode],
    asked: Option<wgpu::PresentMode>,
) -> wgpu::PresentMode {
    // Neither waits. At once, a window takes three pictures of its size; `Mailbox` takes one or two more.
    let without_waiting = [wgpu::PresentMode::Immediate, wgpu::PresentMode::Mailbox];
    (asked.into_iter())
        .chain((without_waiting.into_iter()).filter(|_| drawn_by_the_processor))
        .find(|mode| has.contains(mode))
        .unwrap_or(wgpu::PresentMode::Fifo)
}

#[cfg(test)]
mod tests {
    use super::mode;
    use wgpu::PresentMode::{Fifo, Immediate, Mailbox};

    /// The processor's frames wait for no beat, by the way that takes the least memory; a card's go as the window asks.
    #[test]
    fn a_frame_the_processor_draws_waits_for_no_beat() {
        let x11 = [Fifo, Mailbox, Immediate];
        let wayland = [Fifo, Mailbox];
        assert_eq!(mode(true, &x11, None), Immediate);
        assert_eq!(mode(true, &wayland, None), Mailbox);
        assert_eq!(mode(true, &[Fifo], None), Fifo);
        assert_eq!(mode(false, &x11, None), Fifo);
        assert_eq!(mode(false, &x11, Some(Mailbox)), Mailbox);
        assert_eq!(mode(false, &[Fifo], Some(Mailbox)), Fifo);
    }
}
