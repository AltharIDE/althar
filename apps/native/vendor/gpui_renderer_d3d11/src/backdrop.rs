//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred, as `gpui_renderer_wgpu`'s `backdrop.rs` has
//! it. What the frame holds under the box is copied out of the render target, halved until its blur is a few pixels wide,
//! blurred across and down, and laid back in the box. Its textures are let go with the last box.

use std::slice;

use anyhow::{Context as _, Result};
use gpui::{Backdrop, Bounds, Corners, ScaledPixels};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
        D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BOX,
        D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_ALWAYS, D3D11_DEPTH_STENCIL_DESC,
        D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
        ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext,
        ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
        ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader,
    create_opaque_blend_state, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

/// The widest a blur is drawn, in the pixels it is drawn in: what is wider is drawn smaller.
const WIDEST: f32 = 4.;

/// Textures are made this many pixels larger than they need be at most, so a box that grows as it opens keeps them.
const GRAIN: u32 = 64;

/// As the `BackdropParams` buffer in shaders.hlsl.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Params {
    source: [f32; 4],
    size: [f32; 2],
    direction: [f32; 2],
    texture_size: [f32; 2],
    sigma: f32,
    saturation: f32,
    bounds: [f32; 4],
    content_mask: [f32; 4],
    rounding: [f32; 4],
    corner_radii: [f32; 4],
    rounding_radii: [f32; 4],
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

/// A texture that is drawn into, then read.
#[derive(Clone)]
struct Target {
    texture: ID3D11Texture2D,
    into: Option<ID3D11RenderTargetView>,
    from: Option<ID3D11ShaderResourceView>,
    width: u32,
    height: u32,
}

impl Target {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Target> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut into, mut from) = (None, None, None);
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }?;
        let texture = texture.context("a backdrop's texture")?;
        unsafe {
            device.CreateRenderTargetView(&texture, None, Some(&mut into))?;
            device.CreateShaderResourceView(&texture, None, Some(&mut from))?;
        }
        Ok(Target {
            texture,
            into,
            from,
            width,
            height,
        })
    }

    /// One for `size`: `kept`, where it holds it without much to spare.
    fn fitting(device: &ID3D11Device, kept: Option<&Target>, size: [f32; 2]) -> Result<Target> {
        let [width, height] = size.map(|side| (side as u32).max(1).next_multiple_of(GRAIN));
        match kept.filter(|kept| (kept.width, kept.height) == (width, height)) {
            Some(kept) => Ok(kept.clone()),
            None => Target::new(device, width, height),
        }
    }

    fn size(&self) -> [f32; 2] {
        [self.width as f32, self.height as f32]
    }
}

/// What a box's blur is drawn in: what is under it, that halved, once and again, and the last of them blurred one way.
#[derive(Default)]
struct Levels {
    under: Option<Target>,
    halved: Vec<Target>,
    across: Option<Target>,
}

struct Pass {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
}

impl Pass {
    fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Pass> {
        Ok(Pass {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
        })
    }
}

/// The passes, and the textures of the boxes that show now.
pub(crate) struct Backdrops {
    halve: Pass,
    blur: Pass,
    draw: Pass,
    params: Option<ID3D11Buffer>,
    /// A texture's pixels put in place of what was there.
    whole: ID3D11BlendState,
    /// Over what is there, premultiplied by its alpha as a frame holds it.
    over: ID3D11BlendState,
    /// Under all that its stretch draws, which it is drawn before: it neither reads nor writes how deep anything is.
    flat: ID3D11DepthStencilState,
    levels: Vec<Levels>,
}

impl Backdrops {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Backdrops> {
        let mut blend = D3D11_BLEND_DESC::default();
        blend.RenderTarget[0].BlendEnable = true.into();
        blend.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
        blend.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
        blend.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
        blend.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
        blend.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
        blend.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        blend.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
        let depth = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: false.into(),
            DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D11_COMPARISON_ALWAYS,
            StencilEnable: false.into(),
            ..Default::default()
        };
        let (mut over, mut flat) = (None, None);
        unsafe {
            device.CreateBlendState(&blend, Some(&mut over))?;
            device.CreateDepthStencilState(&depth, Some(&mut flat))?;
        }
        Ok(Backdrops {
            halve: Pass::new(device, ShaderModule::BackdropHalve)?,
            blur: Pass::new(device, ShaderModule::BackdropBlur)?,
            draw: Pass::new(device, ShaderModule::Backdrop)?,
            params: create_constant_buffer::<Params>(device)?,
            whole: create_opaque_blend_state(device)?,
            over: over.context("a backdrop's blend")?,
            flat: flat.context("a backdrop's depth")?,
            levels: Vec::new(),
        })
    }

    /// Starts a frame with `count` boxes.
    pub(crate) fn begin(&mut self, count: usize) {
        self.levels.truncate(count);
        self.levels.resize_with(count, Levels::default);
    }

    /// Lays what `frame` holds under `backdrop`, the frame's `index`th, in it, blurred. It leaves the textures it drew in
    /// bound as targets: the frame's own are its caller's to bind before `lay`, which is given what was blurred.
    pub(crate) fn blur(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        frame: &ID3D11Texture2D,
        index: usize,
        backdrop: &Backdrop,
        viewport: [f32; 2],
    ) -> Result<Option<Blurred>> {
        let [x, y, width, height] = rectangle(backdrop.bounds);
        let (left, top) = (x.max(0.).floor(), y.max(0.).floor());
        let right = (x + width).min(viewport[0]).ceil();
        let bottom = (y + height).min(viewport[1]).ceil();
        if right <= left || bottom <= top {
            return Ok(None);
        }
        let mut size = [right - left, bottom - top];
        let mut levels = std::mem::take(self.levels.get_mut(index).context("its levels")?);
        let under = Target::fitting(device, levels.under.as_ref(), size)?;
        let part = D3D11_BOX {
            left: left as u32,
            top: top as u32,
            front: 0,
            right: right as u32,
            bottom: bottom as u32,
            back: 1,
        };
        unsafe {
            context.CopySubresourceRegion(&under.texture, 0, 0, 0, 0, frame, 0, Some(&part));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
        }

        let mut sigma = backdrop.blur_radius.as_f32();
        let mut from = under.clone();
        levels.under = Some(under);
        let mut level = 0;
        // Halved once at least, so there is something of its own to blur.
        while level == 0 || sigma > WIDEST {
            let half = size.map(|side| (side / 2.).ceil());
            let to = Target::fitting(device, levels.halved.get(level), half)?;
            levels.halved.truncate(level);
            levels.halved.push(to.clone());
            let params = Params {
                source: [0., 0., size[0], size[1]],
                size: half,
                ..Params::default()
            };
            self.pass(context, &self.halve, params, &from, &to)?;
            (from, size) = (to, half);
            sigma /= 2.;
            level += 1;
        }
        let across = Target::fitting(device, levels.across.as_ref(), size)?;
        levels.across = Some(across.clone());
        for (direction, from, to) in [([1., 0.], &from, &across), ([0., 1.], &across, &from)] {
            let params = Params {
                size,
                direction,
                sigma: sigma.max(0.1),
                ..Params::default()
            };
            self.pass(context, &self.blur, params, from, to)?;
        }
        self.levels[index] = levels;
        // A half of an odd side covers half a pixel more than the side has.
        let covers = (1_u32 << level) as f32;
        let params = Params {
            source: [left, top, size[0] * covers, size[1] * covers],
            size,
            texture_size: from.size(),
            saturation: backdrop.saturation,
            bounds: rectangle(backdrop.bounds),
            content_mask: rectangle(backdrop.content_mask.bounds),
            rounding: rectangle(backdrop.rounding.bounds),
            corner_radii: corners(backdrop.corner_radii),
            rounding_radii: corners(backdrop.rounding.corner_radii),
            opacity: backdrop.opacity,
            ..Params::default()
        };
        Ok(Some(Blurred { params, from }))
    }

    /// Lays a box's blur in it, on the target bound, whose viewport is the window.
    pub(crate) fn lay(&self, context: &ID3D11DeviceContext, blurred: &Blurred) -> Result<()> {
        self.run(
            context,
            &self.draw,
            blurred.params,
            &blurred.from,
            &self.over,
        )
    }

    /// One pass over the first `params.size` pixels of `to`.
    fn pass(
        &self,
        context: &ID3D11DeviceContext,
        pass: &Pass,
        mut params: Params,
        from: &Target,
        to: &Target,
    ) -> Result<()> {
        params.texture_size = from.size();
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: params.size[0],
            Height: params.size[1],
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        unsafe {
            context.OMSetRenderTargets(Some(slice::from_ref(&to.into)), None);
            context.RSSetViewports(Some(slice::from_ref(&viewport)));
        }
        self.run(context, pass, params, from, &self.whole)
    }

    fn run(
        &self,
        context: &ID3D11DeviceContext,
        pass: &Pass,
        params: Params,
        from: &Target,
        blend: &ID3D11BlendState,
    ) -> Result<()> {
        let buffer = self.params.as_ref().context("a backdrop's parameters")?;
        update_buffer(context, buffer, &[params])?;
        unsafe {
            context.VSSetConstantBuffers(2, Some(slice::from_ref(&self.params)));
            context.PSSetConstantBuffers(2, Some(slice::from_ref(&self.params)));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&pass.vertex, None);
            context.PSSetShader(&pass.fragment, None);
            context.OMSetBlendState(blend, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(&self.flat, 0);
            context.PSSetShaderResources(0, Some(slice::from_ref(&from.from)));
            context.Draw(4, 0);
            // What is read next is drawn into the time after: never both at once.
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

/// A box's blur as it was drawn, ready to be laid in it.
pub(crate) struct Blurred {
    params: Params,
    from: Target,
}
