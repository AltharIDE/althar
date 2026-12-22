//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred.
//!
//! A frame that has one is drawn a stretch at a time: what is under the box, then the box from it, then the rest over it.
//! What is under a box is read from the drawable itself, and halved until its blur is a few pixels wide, so the blur costs
//! as little for a wide one as for a narrow one. All of it is made when a box first shows, and its textures are let go
//! with the last.

use anyhow::{Context as _, Result};
use gpui::{Backdrop, Bounds, Corners, DevicePixels, ScaledPixels, Size};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLLibrary, MTLLoadAction,
    MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLStorageMode, MTLStoreAction,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage, MTLViewport,
};
use std::ptr::NonNull;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

/// The widest a blur is drawn, in the pixels it is drawn in: what is wider is drawn smaller.
const WIDEST: f32 = 4.;

/// Textures are made this many pixels larger than they need be at most, so a box that grows as it opens keeps them.
const GRAIN: usize = 64;

/// As `BackdropParams` in shaders.metal.
#[repr(C)]
#[derive(Clone, Copy, Default)]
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
    pad: [f32; 3],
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

/// What a box's blur is drawn in: what is under it halved, once and again, and the last of them blurred one way.
#[derive(Default)]
struct Levels {
    halved: Vec<Texture>,
    across: Option<Texture>,
}

/// The passes, and the textures of the boxes that show now.
pub(crate) struct Backdrops {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    halve: Pipeline,
    blur: Pipeline,
    draw: Pipeline,
    /// The box is drawn before all its stretch draws, whatever its depth.
    depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
    levels: Vec<Levels>,
}

/// A box's blur as it was drawn, ready to be laid in it.
pub(crate) struct Blurred {
    texture: Texture,
    params: Params,
}

impl Backdrops {
    pub(crate) fn new(
        device: &Retained<ProtocolObject<dyn MTLDevice>>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Backdrops> {
        let descriptor = MTLDepthStencilDescriptor::new();
        descriptor.setDepthCompareFunction(MTLCompareFunction::Always);
        descriptor.setDepthWriteEnabled(false);
        let depth = device
            .newDepthStencilStateWithDescriptor(&descriptor)
            .context("creating backdrop depth state")?;
        Ok(Backdrops {
            halve: pipeline(
                device,
                library,
                "backdrop_whole_vertex",
                "backdrop_halve_fragment",
                false,
            )?,
            blur: pipeline(
                device,
                library,
                "backdrop_whole_vertex",
                "backdrop_blur_fragment",
                false,
            )?,
            draw: pipeline(
                device,
                library,
                "backdrop_vertex",
                "backdrop_fragment",
                true,
            )?,
            depth,
            device: device.clone(),
            levels: Vec::new(),
        })
    }

    /// Starts a frame with `count` boxes, letting go of the textures of any there were past them.
    pub(crate) fn begin(&mut self, count: usize) {
        self.levels.truncate(count);
        self.levels.resize_with(count, Levels::default);
    }

    /// Blurs what `frame` has under `backdrop`, the frame's `index`th: `None` where none of it is in the window.
    pub(crate) fn blur(
        &mut self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        frame: &ProtocolObject<dyn MTLTexture>,
        index: usize,
        backdrop: &Backdrop,
        size: Size<DevicePixels>,
    ) -> Result<Option<Blurred>> {
        let viewport = [size.width.0 as f32, size.height.0 as f32];
        let [x, y, width, height] = rectangle(backdrop.bounds);
        let (left, top) = (x.max(0.).floor(), y.max(0.).floor());
        let right = (x + width).min(viewport[0]).ceil();
        let bottom = (y + height).min(viewport[1]).ceil();
        if right <= left || bottom <= top {
            return Ok(None);
        }

        let levels = self
            .levels
            .get_mut(index)
            .context("a backdrop past its frame's")?;
        let mut sigma = backdrop.blur_radius.as_f32();
        let mut source = [left, top, right - left, bottom - top];
        let mut from: Option<Texture> = None;
        let mut level = 0;
        // Halved once at least, so there is something of its own to blur.
        while level == 0 || sigma > WIDEST {
            let half = [(source[2] / 2.).ceil(), (source[3] / 2.).ceil()];
            if let Some(texture) = fitting(&self.device, levels.halved.get(level), half)? {
                levels.halved.truncate(level);
                levels.halved.push(texture);
            }
            let to = levels
                .halved
                .get(level)
                .context("a backdrop's level")?
                .clone();
            let params = Params {
                source,
                size: half,
                ..Params::default()
            };
            pass(
                command_buffer,
                &self.halve,
                &params,
                from.as_deref().unwrap_or(frame),
                &to,
            )?;
            (from, source) = (Some(to), [0., 0., half[0], half[1]]);
            sigma /= 2.;
            level += 1;
        }
        let texture = from.context("a backdrop's last level")?;
        let size = [source[2], source[3]];
        levels.halved.truncate(level);
        if let Some(across) = fitting(&self.device, levels.across.as_ref(), size)? {
            levels.across = Some(across);
        }
        let across = levels.across.as_ref().context("a backdrop's blur")?;
        for (direction, from, to) in [([1., 0.], &texture, across), ([0., 1.], across, &texture)] {
            let params = Params {
                size,
                direction,
                sigma: sigma.max(0.1),
                ..Params::default()
            };
            pass(command_buffer, &self.blur, &params, from, to)?;
        }
        // A half of an odd side covers half a pixel more than the side has.
        let covers = (1_u32 << level) as f32;
        Ok(Some(Blurred {
            texture,
            params: Params {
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
            },
        }))
    }

    /// Lays a box's blur in it.
    pub(crate) fn draw(
        &self,
        blurred: &Blurred,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        encoder.setDepthStencilState(Some(&self.depth));
        encode(encoder, &self.draw, &blurred.params, &blurred.texture);
    }
}

/// A texture for `size`, where `kept` isn't one that holds it without much to spare.
fn fitting(
    device: &ProtocolObject<dyn MTLDevice>,
    kept: Option<&Texture>,
    size: [f32; 2],
) -> Result<Option<Texture>> {
    let [width, height] = size.map(|side| (side as usize).max(1).next_multiple_of(GRAIN));
    if kept.is_some_and(|kept| (kept.width(), kept.height()) == (width, height)) {
        return Ok(None);
    }
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: The size is positive, and at most half a render target's and `GRAIN` more, which the device supports.
    unsafe {
        descriptor.setWidth(width);
        descriptor.setHeight(height);
    }
    descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating backdrop texture")
        .map(Some)
}

/// One pass over the first `params.size` pixels of `to`.
fn pass(
    command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    params: &Params,
    from: &ProtocolObject<dyn MTLTexture>,
    to: &ProtocolObject<dyn MTLTexture>,
) -> Result<()> {
    let descriptor = MTLRenderPassDescriptor::new();
    // SAFETY: Index zero is within the render pass's color attachment array.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setTexture(Some(to));
    color.setLoadAction(MTLLoadAction::DontCare);
    color.setStoreAction(MTLStoreAction::Store);
    let encoder = command_buffer
        .renderCommandEncoderWithDescriptor(&descriptor)
        .context("creating backdrop encoder")?;
    encoder.setViewport(MTLViewport {
        originX: 0.,
        originY: 0.,
        width: f64::from(params.size[0]),
        height: f64::from(params.size[1]),
        znear: 0.,
        zfar: 1.,
    });
    encode(&encoder, pipeline, params, from);
    encoder.endEncoding();
    Ok(())
}

fn encode(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    params: &Params,
    from: &ProtocolObject<dyn MTLTexture>,
) {
    encoder.setRenderPipelineState(pipeline);
    // SAFETY: Metal copies the params, which match the shader's `BackdropParams` at both stages' slot, and retains the
    // texture. The four vertices are made from their indices.
    unsafe {
        encoder.setVertexBytes_length_atIndex(NonNull::from(params).cast(), size_of::<Params>(), 0);
        encoder.setFragmentBytes_length_atIndex(
            NonNull::from(params).cast(),
            size_of::<Params>(),
            0,
        );
        encoder.setFragmentTexture_atIndex(Some(from), 0);
        encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
    }
}

/// `over`: drawn among the frame's own, over what is there, already multiplied by its alpha.
fn pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    vertex: &str,
    fragment: &str,
    over: bool,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating function {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment)));
    let (vertex, drawn) = (function(vertex)?, function(fragment)?);
    descriptor.setVertexFunction(Some(vertex.as_ref()));
    descriptor.setFragmentFunction(Some(drawn.as_ref()));
    // SAFETY: Index zero is within the pipeline's color attachment array.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    if over {
        color.setBlendingEnabled(true);
        color.setSourceRGBBlendFactor(MTLBlendFactor::One);
        color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
        color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating {fragment} pipeline"))
}
