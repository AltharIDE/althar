//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred.
//!
//! A frame that has one is drawn a stretch at a time: what is under the box, then the box from it, then the rest over it.
//! What is under a box is read from the drawable itself, and halved until its blur is a few pixels wide, so the blur costs
//! as little for a wide one as for a narrow one. All of it is made when a box first shows, and its textures are let go
//! with the last.

use anyhow::{Context as _, Result};
use gpui::{Backdrop, BackdropParams, BackdropPlan, BackdropStrip, DevicePixels, Size};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLLibrary, MTLLoadAction,
    MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSize, MTLStorageMode, MTLStoreAction,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage, MTLViewport,
};
use std::ptr::NonNull;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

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
    /// The copies of what is under a group that fades as one, each as large as it.
    kept: Vec<Option<Texture>>,
}

/// A box's blur as it was drawn, ready to be laid in it; or a copy of what was under a group, for each of its strips.
pub(crate) struct Blurred {
    texture: Texture,
    params: Vec<BackdropParams>,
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
            kept: Vec::new(),
        })
    }

    /// Starts a frame with `count` boxes, and `kept` copies of what is under one, letting go of the textures of any there
    /// were past them.
    pub(crate) fn begin(&mut self, count: usize, kept: usize) {
        self.levels.truncate(count);
        self.levels.resize_with(count, Levels::default);
        self.kept.truncate(kept);
        self.kept.resize_with(kept, || None);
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
        let Some(plan) = backdrop.plan(size) else {
            return Ok(None);
        };
        let levels = self
            .levels
            .get_mut(index)
            .context("a backdrop past its frame's")?;
        let mut from: Option<Texture> = None;
        for (level, half) in plan.halves.iter().enumerate() {
            if let Some(texture) = fitting(&self.device, levels.halved.get(level), *half)? {
                levels.halved.truncate(level);
                levels.halved.push(texture);
            }
            let to = levels
                .halved
                .get(level)
                .context("a backdrop's level")?
                .clone();
            pass(
                command_buffer,
                &self.halve,
                &plan.halve(level, false),
                from.as_deref().unwrap_or(frame),
                &to,
            )?;
            from = Some(to);
        }
        let texture = from.context("a backdrop's last level")?;
        levels.halved.truncate(plan.halves.len());
        if let Some(across) = fitting(&self.device, levels.across.as_ref(), plan.blurred())? {
            levels.across = Some(across);
        }
        let across = levels.across.as_ref().context("a backdrop's blur")?;
        for (down, from, to) in [(false, &texture, across), (true, across, &texture)] {
            pass(command_buffer, &self.blur, &plan.blur(down), from, to)?;
        }
        Ok(Some(Blurred {
            texture,
            params: vec![plan.draw()],
        }))
    }

    /// Keeps a copy of what `frame` has under `backdrop`, as `group`.
    pub(crate) fn keep(
        &mut self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        frame: &ProtocolObject<dyn MTLTexture>,
        backdrop: &Backdrop,
        group: u32,
        size: Size<DevicePixels>,
    ) -> Result<()> {
        let Some([x, y, width, height]) = backdrop.region(size) else {
            return Ok(());
        };
        let kept = self
            .kept
            .get_mut(group as usize)
            .context("a copy past its frame's")?;
        if let Some(texture) = fitting(&self.device, kept.as_ref(), [width, height])? {
            *kept = Some(texture);
        }
        let kept = kept.as_ref().context("a group's copy")?;
        let encoder = command_buffer
            .blitCommandEncoder()
            .context("creating the copy's encoder")?;
        // SAFETY: The region is inside the frame, and the copy's texture is at least as large as it.
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                frame,
                0,
                0,
                MTLOrigin { x: x as usize, y: y as usize, z: 0 },
                MTLSize { width: width as usize, height: height as usize, depth: 1 },
                kept,
                0,
                0,
                MTLOrigin { x: 0, y: 0, z: 0 },
            );
        }
        encoder.endEncoding();
        Ok(())
    }

    /// The copy `group` kept, to be laid back over what was drawn since: in `strips`.
    pub(crate) fn lay_back(
        &self,
        backdrop: &Backdrop,
        group: u32,
        strips: &[BackdropStrip],
        size: Size<DevicePixels>,
    ) -> Option<Blurred> {
        Some(Blurred {
            texture: self.kept.get(group as usize)?.clone()?,
            params: (strips.iter())
                .filter_map(|strip| backdrop.lay_back(strip, size))
                .collect(),
        })
    }

    /// Lays a box's blur in it, or a copy back.
    pub(crate) fn draw(
        &self,
        blurred: &Blurred,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        encoder.setDepthStencilState(Some(&self.depth));
        for params in &blurred.params {
            encode(encoder, &self.draw, params, &blurred.texture);
        }
    }
}

/// A texture for `size`, where `kept` isn't one that holds it without much to spare.
fn fitting(
    device: &ProtocolObject<dyn MTLDevice>,
    kept: Option<&Texture>,
    size: [f32; 2],
) -> Result<Option<Texture>> {
    let (width, height) = BackdropPlan::texture_size(size);
    let (width, height) = (width as usize, height as usize);
    if kept.is_some_and(|kept| (kept.width(), kept.height()) == (width, height)) {
        return Ok(None);
    }
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: The size is positive, and at most a render target's and a little more, which the device supports.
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
    params: &BackdropParams,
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
    params: &BackdropParams,
    from: &ProtocolObject<dyn MTLTexture>,
) {
    encoder.setRenderPipelineState(pipeline);
    // SAFETY: Metal copies the params, which match the shader's `BackdropParams` at both stages' slot, and retains the
    // texture. The four vertices are made from their indices.
    unsafe {
        encoder.setVertexBytes_length_atIndex(
            NonNull::from(params).cast(),
            size_of::<BackdropParams>(),
            0,
        );
        encoder.setFragmentBytes_length_atIndex(
            NonNull::from(params).cast(),
            size_of::<BackdropParams>(),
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
