//! What a box with a `backdrop-filter` shows: what is drawn under it, blurred.
//!
//! What a frame has under the box is copied out of it, halved until its blur is a few pixels wide ([`BackdropPlan`]),
//! blurred, and laid in the box, and the frame goes on from there. All of it is made when a box first shows, and its
//! textures are let go with the last.

use anyhow::{Context, Result};
use gpui::{Backdrop, BackdropParams, BackdropPlan, BackdropStrip, DevicePixels, Size};
use std::slice;
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
        D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BOX,
        D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_ALWAYS, D3D11_DEPTH_STENCIL_DESC,
        D3D11_DEPTH_STENCILOP_DESC, D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_STENCIL_OP_KEEP,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer,
        ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
        ID3D11VertexShader,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader,
    create_opaque_blend_state, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

struct Texture {
    texture: ID3D11Texture2D,
    size: (u32, u32),
    target: Option<ID3D11RenderTargetView>,
    source: Option<ID3D11ShaderResourceView>,
}

/// What a box's blur is drawn in: what is under it, copied; that halved, once and again; and the last of them blurred one
/// way.
#[derive(Default)]
struct Levels {
    copied: Option<Texture>,
    halved: Vec<Texture>,
    across: Option<Texture>,
}

struct Pass {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    blend: ID3D11BlendState,
}

/// The passes, and the textures of the boxes that show now.
pub(crate) struct Backdrops {
    halve: Pass,
    blur: Pass,
    draw: Pass,
    /// No test: the box is drawn before all its stretch draws.
    depth: ID3D11DepthStencilState,
    params: Option<ID3D11Buffer>,
    levels: Vec<Levels>,
    /// The copies of what is under a group that fades as one, each as large as it.
    kept: Vec<Option<Texture>>,
}

impl Backdrops {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Backdrops> {
        let pass = |module: ShaderModule, blend: ID3D11BlendState| -> Result<Pass> {
            Ok(Pass {
                vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
                fragment: create_fragment_shader(
                    device,
                    shader_bytes(module, ShaderStage::Fragment)?,
                )?,
                blend,
            })
        };
        let stencil = D3D11_DEPTH_STENCILOP_DESC {
            StencilFailOp: D3D11_STENCIL_OP_KEEP,
            StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
            StencilPassOp: D3D11_STENCIL_OP_KEEP,
            StencilFunc: D3D11_COMPARISON_ALWAYS,
        };
        let desc = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: false.into(),
            DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D11_COMPARISON_ALWAYS,
            StencilEnable: false.into(),
            StencilReadMask: 0,
            StencilWriteMask: 0,
            FrontFace: stencil,
            BackFace: stencil,
        };
        let depth = unsafe {
            let mut state = None;
            device.CreateDepthStencilState(&desc, Some(&mut state))?;
            state.context("creating the backdrop's depth state")?
        };
        Ok(Backdrops {
            halve: pass(
                ShaderModule::BackdropHalve,
                create_opaque_blend_state(device)?,
            )?,
            blur: pass(
                ShaderModule::BackdropBlur,
                create_opaque_blend_state(device)?,
            )?,
            draw: pass(ShaderModule::Backdrop, over(device)?)?,
            depth,
            params: create_constant_buffer::<BackdropParams>(device)?,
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

    /// Keeps a copy of what `frame` has under `backdrop`, as `group`, leaving nothing bound to draw in.
    pub(crate) fn keep(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &ID3D11Texture2D,
        backdrop: &Backdrop,
        group: u32,
        size: Size<DevicePixels>,
    ) -> Result<()> {
        let Some(region) = backdrop.region(size) else {
            return Ok(());
        };
        let kept = self
            .kept
            .get_mut(group as usize)
            .context("a copy past its frame's")?;
        copy(device, context, frame, region, kept)
    }

    /// Lays the copy `group` kept back over what was drawn since, in `strips`, leaving `target` bound without a depth
    /// buffer. The caller binds its own again.
    pub(crate) fn lay_back(
        &self,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        target: &Option<ID3D11RenderTargetView>,
        backdrop: &Backdrop,
        group: u32,
        strips: &[BackdropStrip],
        size: Size<DevicePixels>,
    ) -> Result<()> {
        let Some(kept) = self.kept.get(group as usize).and_then(Option::as_ref) else {
            return Ok(());
        };
        let window = [size.width.0 as f32, size.height.0 as f32];
        for strip in strips {
            if let Some(params) = backdrop.lay_back(strip, size) {
                self.run(context, sampler, &self.draw, &params, kept, target, window)?;
            }
        }
        unsafe { context.PSSetShaderResources(0, Some(&[None])) };
        Ok(())
    }

    /// One pass of `pass` over the first `to_size` pixels of `to`, reading `from`.
    fn run(
        &self,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        pass: &Pass,
        params: &BackdropParams,
        from: &Texture,
        to: &Option<ID3D11RenderTargetView>,
        to_size: [f32; 2],
    ) -> Result<()> {
        let buffer = self.params.as_ref().context("the backdrop's params")?;
        update_buffer(context, buffer, slice::from_ref(params))?;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: to_size[0],
            Height: to_size[1],
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        // The target first: a texture still bound to draw in can't be read.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(slice::from_ref(to)), None);
            context.RSSetViewports(Some(&[viewport]));
            context.VSSetConstantBuffers(2, Some(slice::from_ref(&self.params)));
            context.PSSetConstantBuffers(2, Some(slice::from_ref(&self.params)));
            context.PSSetShaderResources(0, Some(slice::from_ref(&from.source)));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&pass.vertex, None);
            context.PSSetShader(&pass.fragment, None);
            context.OMSetBlendState(&pass.blend, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(&self.depth, 0);
            context.Draw(4, 0);
        }
        Ok(())
    }

    /// Blurs what `frame` has under `backdrop`, the frame's `index`th, and lays it in the box, leaving `target` bound
    /// without a depth buffer. The caller binds its own again.
    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        frame: &ID3D11Texture2D,
        target: &Option<ID3D11RenderTargetView>,
        index: usize,
        backdrop: &Backdrop,
        size: Size<DevicePixels>,
    ) -> Result<()> {
        let Some(plan) = backdrop.plan(size) else {
            return Ok(());
        };
        let levels = self
            .levels
            .get_mut(index)
            .context("a backdrop past its frame's")?;
        copy(device, context, frame, plan.region, &mut levels.copied)?;

        levels.halved.truncate(plan.halves.len());
        let mut halved: Vec<Option<Texture>> = levels.halved.drain(..).map(Some).collect();
        halved.resize_with(plan.halves.len(), || None);
        for (texture, half) in halved.iter_mut().zip(&plan.halves) {
            fit(device, texture, *half)?;
        }
        levels.halved.extend(halved.into_iter().flatten());
        fit(device, &mut levels.across, plan.blurred())?;
        let levels = self.levels.get(index).context("a backdrop's levels")?;
        let copied = levels.copied.as_ref().context("a backdrop's copy")?;
        let across = levels.across.as_ref().context("a backdrop's blur")?;
        let last = levels.halved.last().context("a backdrop's last level")?;
        let run = |pass, params: &_, from, to, size| {
            self.run(context, sampler, pass, params, from, to, size)
        };
        let mut from = copied;
        for (level, (to, half)) in levels.halved.iter().zip(&plan.halves).enumerate() {
            run(
                &self.halve,
                &plan.halve(level, true),
                from,
                &to.target,
                *half,
            )?;
            from = to;
        }
        let blurred = plan.blurred();
        run(&self.blur, &plan.blur(false), last, &across.target, blurred)?;
        run(&self.blur, &plan.blur(true), across, &last.target, blurred)?;
        let window = [size.width.0 as f32, size.height.0 as f32];
        run(&self.draw, &plan.draw(), last, target, window)?;
        unsafe { context.PSSetShaderResources(0, Some(&[None])) };
        Ok(())
    }
}

/// Makes `to` a copy of `region` of `frame`, leaving nothing bound to draw in.
fn copy(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &ID3D11Texture2D,
    [left, top, width, height]: [f32; 4],
    to: &mut Option<Texture>,
) -> Result<()> {
    fit(device, to, [width, height])?;
    let to = to.as_ref().context("a backdrop's copy")?;
    let region = D3D11_BOX {
        left: left as u32,
        top: top as u32,
        front: 0,
        right: (left + width) as u32,
        bottom: (top + height) as u32,
        back: 1,
    };
    // What is drawn in can't be copied from while it is bound.
    unsafe {
        context.OMSetRenderTargets(None, None);
        context.CopySubresourceRegion(&to.texture, 0, 0, 0, 0, frame, 0, Some(&region));
    }
    Ok(())
}

/// Over what is there, already multiplied by its alpha.
fn over(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].BlendEnable = true.into();
    desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
    desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
    desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
    desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    unsafe {
        let mut state = None;
        device.CreateBlendState(&desc, Some(&mut state))?;
        state.context("creating the backdrop's blend state")
    }
}

/// Makes `kept` a texture for `size`, where it isn't one that holds it without much to spare.
fn fit(device: &ID3D11Device, kept: &mut Option<Texture>, size: [f32; 2]) -> Result<()> {
    let size = BackdropPlan::texture_size(size);
    if kept.as_ref().is_some_and(|kept| kept.size == size) {
        return Ok(());
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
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
    let (mut texture, mut target, mut source) = (None, None, None);
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }?;
    let texture: ID3D11Texture2D = texture.context("creating a backdrop's texture")?;
    unsafe {
        device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
        device.CreateShaderResourceView(&texture, None, Some(&mut source))?;
    }
    *kept = Some(Texture {
        texture,
        size,
        target,
        source,
    });
    Ok(())
}
