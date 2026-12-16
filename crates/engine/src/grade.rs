use crate::d3d::D3d;
use crate::error::{EngineError, Result, WinContext};
use crate::lut::GpuLut;
use serde::{Deserialize, Serialize};
use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use std::sync::Arc;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11BlendState, ID3D11Buffer, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA,
    D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC, D3D11_TEXTURE2D_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE3D_DESC, D3D11_USAGE_IMMUTABLE, ID3D11Texture3D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_SAMPLE_DESC,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Grade {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// A LUT look, at its strength, applied before brightness, contrast and saturation.
    #[serde(skip)]
    pub lut: Option<Arc<GpuLut>>,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            lut: None,
        }
    }
}

impl Grade {
    pub fn is_neutral(&self) -> bool {
        let near = |v: f32| (v - 1.0).abs() < 0.005;
        near(self.brightness) && near(self.contrast) && near(self.saturation) && self.lut.is_none()
    }

    pub fn clamped(&self) -> Self {
        Self {
            brightness: self.brightness.clamp(0.0, 2.0),
            contrast: self.contrast.clamp(0.0, 2.0),
            saturation: self.saturation.clamp(0.0, 3.0),
            lut: self.lut.clone(),
        }
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let g = self.clamped();
        let c = rgb.map(|v| (v * g.brightness).clamp(0.0, 1.0));
        let c = c.map(|v| ((v - 0.5) * g.contrast + 0.5).clamp(0.0, 1.0));
        let luma = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
        c.map(|v| (luma + (v - luma) * g.saturation).clamp(0.0, 1.0))
    }
}

/// Premultiplied BGRA pixels, drawn on top of the captured frames.
pub struct OverlayImage {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub version: u64,
    /// Build smaller copies on the GPU once, so a large picture drawn small stays smooth.
    pub mips: bool,
}

#[derive(Clone)]
pub struct Overlay {
    pub image: Arc<OverlayImage>,
    pub x: f32,
    pub y: f32,
    pub anchor: (f32, f32),
    /// Share of the content's height, or of its width when `by_width` is set.
    pub height: f32,
    pub alpha: f32,
    pub by_width: bool,
    /// Room kept from the edges the anchor points to, as a share of the content's width.
    pub margin: f32,
}

pub type OverlayKey = (u64, [u32; 8]);

impl Overlay {
    pub fn key(&self) -> OverlayKey {
        let flag = if self.by_width { 1.0 } else { 0.0 };
        let v = [self.x, self.y, self.anchor.0, self.anchor.1, self.height, self.alpha, self.margin, flag];
        (self.image.version, v.map(f32::to_bits))
    }

    /// Where the image lands in content pixels: left, top, width, height.
    pub fn place(&self, content: RECT) -> [f32; 4] {
        let cw = (content.right - content.left).max(1) as f32;
        let ch = (content.bottom - content.top).max(1) as f32;
        let ratio = self.image.width as f32 / self.image.height.max(1) as f32;
        let (w, h) = if self.by_width {
            let w = self.height * cw;
            (w, w / ratio)
        } else {
            let h = self.height * ch;
            (h * ratio, h)
        };
        let m = self.margin * cw;
        let left = content.left as f32 + self.x * cw - self.anchor.0 * w + (1.0 - 2.0 * self.anchor.0) * m;
        let top = content.top as f32 + self.y * ch - self.anchor.1 * h + (1.0 - 2.0 * self.anchor.1) * m;
        [left, top, w, h]
    }

    pub fn rect(&self, frame: (u32, u32), content: RECT) -> [f32; 4] {
        let [left, top, w, h] = self.place(content);
        let (fw, fh) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
        [left / fw * 2.0 - 1.0, 1.0 - top / fh * 2.0, (left + w) / fw * 2.0 - 1.0, 1.0 - (top + h) / fh * 2.0]
    }
}

const SHADER: &str = r#"
cbuffer G : register(b0) { float brightness; float contrast; float saturation; float points; };
Texture2D<float4> src : register(t0);
Texture3D<float4> look : register(t2);
SamplerState blend : register(s1);
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
float3 adjust(float3 c) {
    c = saturate(c * brightness);
    c = saturate((c - 0.5) * contrast + 0.5);
    float luma = dot(c, float3(0.213, 0.715, 0.072));
    return saturate(luma + (c - luma) * saturation);
}
float4 ps(float4 p : SV_Position) : SV_Target {
    return float4(adjust(src.Load(int3(p.xy, 0)).rgb), 1);
}
// The LUT first, sampled between its points so each colour lands on the right one.
float4 psl(float4 p : SV_Position) : SV_Target {
    float3 c = src.Load(int3(p.xy, 0)).rgb;
    c = look.SampleLevel(blend, c * ((points - 1) / points) + 0.5 / points, 0).rgb;
    return float4(adjust(c), 1);
}
cbuffer Q : register(b1) { float4 rect; float alpha; float3 qpad; };
Texture2D<float4> img : register(t1);
SamplerState smp : register(s0);
struct QV { float4 p : SV_Position; float2 uv : TEXCOORD; };
QV qvs(uint id : SV_VertexID) {
    QV o;
    o.uv = float2(id & 1, id >> 1);
    o.p = float4(lerp(rect.x, rect.z, o.uv.x), lerp(rect.y, rect.w, o.uv.y), 0, 1);
    return o;
}
float4 qps(QV i) : SV_Target {
    return img.Sample(smp, i.uv) * alpha;
}
"#;

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    unsafe {
        let mut blob = None;
        let mut err = None;
        let r = D3DCompile(
            SHADER.as_ptr() as _,
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut blob,
            Some(&mut err),
        );
        if r.is_err() {
            let text = err
                .map(|e| {
                    String::from_utf8_lossy(std::slice::from_raw_parts(
                        e.GetBufferPointer() as *const u8,
                        e.GetBufferSize(),
                    ))
                    .into_owned()
                })
                .unwrap_or_default();
            return Err(EngineError::other(format!("Color shader: {text}")));
        }
        let b = blob.ok_or_else(|| EngineError::other("Color shader: no output"))?;
        Ok(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec())
    }
}

struct Target {
    size: (u32, u32),
    texture: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
}

struct Input {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

pub struct Grader {
    d3d: D3d,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    constants: ID3D11Buffer,
    target: Option<Target>,
    copy: Option<(ID3D11Texture2D, (u32, u32))>,
    inputs: Vec<Input>,
    last: Option<Grade>,
    stamp: Option<Stamp>,
    look: Option<Look>,
    look_warned: bool,
}

/// The LUT on the GPU: its shader, the sampler that blends between points, and the table.
struct Look {
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    table: Option<(u64, ID3D11ShaderResourceView)>,
}

struct Stamp {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    /// One uploaded image per overlay slot, so two overlays never take turns uploading.
    images: Vec<Option<StampImage>>,
}

struct StampImage {
    version: u64,
    dims: (u32, u32),
    mips: bool,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

unsafe impl Send for Grader {}

impl Grader {
    pub fn new(d3d: &D3d) -> Result<Self> {
        let vsb = compile(s!("vs"), s!("vs_4_0"))?;
        let psb = compile(s!("ps"), s!("ps_4_0"))?;
        unsafe {
            let mut vs = None;
            let mut ps = None;
            d3d.device
                .CreateVertexShader(&vsb, None, Some(&mut vs))
                .ctx("Create color shader")?;
            d3d.device
                .CreatePixelShader(&psb, None, Some(&mut ps))
                .ctx("Create color shader")?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: 16,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut constants = None;
            d3d.device
                .CreateBuffer(&desc, None, Some(&mut constants))
                .ctx("Create color constants")?;
            Ok(Self {
                d3d: d3d.clone(),
                vs: vs.ok_or_else(|| EngineError::other("no vertex shader"))?,
                ps: ps.ok_or_else(|| EngineError::other("no pixel shader"))?,
                constants: constants.ok_or_else(|| EngineError::other("no constant buffer"))?,
                target: None,
                copy: None,
                inputs: Vec::new(),
                last: None,
                stamp: None,
                look: None,
                look_warned: false,
            })
        }
    }

    fn texture(&self, size: (u32, u32), bind: u32) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind,
            ..Default::default()
        };
        let mut tex = None;
        unsafe { self.d3d.device.CreateTexture2D(&desc, None, Some(&mut tex)) }.ctx("Create color texture")?;
        tex.ok_or_else(|| EngineError::other("Direct3D returned no texture"))
    }

    fn input(&mut self, source: &ID3D11Texture2D) -> Result<Option<ID3D11ShaderResourceView>> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || desc.SampleDesc.Count != 1 {
            return Ok(None);
        }
        let readable = desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 != 0;
        let texture = if readable {
            source.clone()
        } else {
            if self.copy.as_ref().is_none_or(|(_, s)| *s != (desc.Width, desc.Height)) {
                let t = self.texture((desc.Width, desc.Height), D3D11_BIND_SHADER_RESOURCE.0 as u32)?;
                self.copy = Some((t, (desc.Width, desc.Height)));
            }
            let (copy, _) = self.copy.as_ref().ok_or_else(|| EngineError::other("no copy texture"))?;
            unsafe { self.d3d.context.CopyResource(copy, source) };
            copy.clone()
        };
        if let Some(i) = self.inputs.iter().find(|i| i.texture == texture) {
            return Ok(Some(i.view.clone()));
        }
        let mut view = None;
        unsafe { self.d3d.device.CreateShaderResourceView(&texture, None, Some(&mut view)) }
            .ctx("Create color input")?;
        let view = view.ok_or_else(|| EngineError::other("no shader view"))?;
        if self.inputs.len() >= 16 {
            self.inputs.remove(0);
        }
        self.inputs.push(Input { texture, view: view.clone() });
        Ok(Some(view))
    }

    pub fn forget_inputs(&mut self) {
        self.inputs.clear();
    }

    /// The LUT shader, compiled the first time a LUT is used, and `lut` uploaded when it is new.
    fn look(&mut self, lut: &GpuLut) -> Result<(ID3D11PixelShader, ID3D11SamplerState, ID3D11ShaderResourceView)> {
        let device = self.d3d.device.clone();
        if self.look.is_none() {
            let psb = compile(s!("psl"), s!("ps_4_0"))?;
            let (mut ps, mut sampler) = (None, None);
            unsafe {
                device.CreatePixelShader(&psb, None, Some(&mut ps)).ctx("Create LUT shader")?;
                let sd = D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                };
                device.CreateSamplerState(&sd, Some(&mut sampler)).ctx("Create LUT sampler")?;
            }
            let none = || EngineError::other("LUT setup failed");
            self.look = Some(Look { ps: ps.ok_or_else(none)?, sampler: sampler.ok_or_else(none)?, table: None });
        }
        let look = self.look.as_mut().ok_or_else(|| EngineError::other("no LUT setup"))?;
        let n = lut.size;
        if look.table.as_ref().is_none_or(|(v, _)| *v != lut.version) {
            if n < 2 || lut.texels.len() != (n * n * n * 4) as usize {
                return Err(EngineError::other("LUT: the table has the wrong size"));
            }
            let desc = D3D11_TEXTURE3D_DESC {
                Width: n,
                Height: n,
                Depth: n,
                MipLevels: 1,
                Format: DXGI_FORMAT_R16G16B16A16_UNORM,
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA {
                pSysMem: lut.texels.as_ptr() as _,
                SysMemPitch: n * 8,
                SysMemSlicePitch: n * n * 8,
            };
            let (mut tex, mut view) = (None, None);
            unsafe {
                device.CreateTexture3D(&desc, Some(&data), Some(&mut tex)).ctx("Create LUT texture")?;
                let tex: ID3D11Texture3D = tex.ok_or_else(|| EngineError::other("no LUT texture"))?;
                device.CreateShaderResourceView(&tex, None, Some(&mut view)).ctx("Create LUT view")?;
            }
            look.table = Some((lut.version, view.ok_or_else(|| EngineError::other("no LUT view"))?));
        }
        let view = look.table.as_ref().map(|(_, v)| v.clone()).ok_or_else(|| EngineError::other("no LUT view"))?;
        Ok((look.ps.clone(), look.sampler.clone(), view))
    }

    fn stamp(&mut self) -> Result<()> {
        if self.stamp.is_some() {
            return Ok(());
        }
        let vsb = compile(s!("qvs"), s!("vs_4_0"))?;
        let psb = compile(s!("qps"), s!("ps_4_0"))?;
        let device = &self.d3d.device;
        unsafe {
            let (mut vs, mut ps, mut constants, mut sampler, mut blend) = (None, None, None, None, None);
            device.CreateVertexShader(&vsb, None, Some(&mut vs)).ctx("Create overlay shader")?;
            device.CreatePixelShader(&psb, None, Some(&mut ps)).ctx("Create overlay shader")?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: 32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&desc, None, Some(&mut constants)).ctx("Create overlay constants")?;
            let sd = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            device.CreateSamplerState(&sd, Some(&mut sampler)).ctx("Create overlay sampler")?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            device.CreateBlendState(&bd, Some(&mut blend)).ctx("Create overlay blend")?;
            let none = || EngineError::other("overlay setup failed");
            self.stamp = Some(Stamp {
                vs: vs.ok_or_else(none)?,
                ps: ps.ok_or_else(none)?,
                constants: constants.ok_or_else(none)?,
                sampler: sampler.ok_or_else(none)?,
                blend: blend.ok_or_else(none)?,
                images: Vec::new(),
            });
        }
        Ok(())
    }

    fn draw_overlay(&mut self, size: (u32, u32), content: RECT, overlay: &Overlay, slot: usize) -> Result<()> {
        self.stamp()?;
        let image = &overlay.image;
        if image.width == 0 || image.height == 0 || image.pixels.len() < (image.width * image.height * 4) as usize {
            return Ok(());
        }
        let device = self.d3d.device.clone();
        let ctx = self.d3d.context.clone();
        let stamp = self.stamp.as_mut().ok_or_else(|| EngineError::other("no overlay setup"))?;
        if stamp.images.len() <= slot {
            stamp.images.resize_with(slot + 1, || None);
        }
        let dims = (image.width, image.height);
        let entry = &mut stamp.images[slot];
        if entry.as_ref().is_none_or(|e| e.version != image.version) {
            if entry.as_ref().is_none_or(|e| e.dims != dims || e.mips != image.mips) {
                *entry = None;
                let srv = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: image.width,
                    Height: image.height,
                    MipLevels: if image.mips { 0 } else { 1 },
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: if image.mips { srv | D3D11_BIND_RENDER_TARGET.0 as u32 } else { srv },
                    MiscFlags: if image.mips { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
                    ..Default::default()
                };
                let (mut tex, mut view) = (None, None);
                unsafe {
                    device.CreateTexture2D(&desc, None, Some(&mut tex)).ctx("Create overlay texture")?;
                    let texture = tex.ok_or_else(|| EngineError::other("no overlay texture"))?;
                    device.CreateShaderResourceView(&texture, None, Some(&mut view)).ctx("Create overlay view")?;
                    let view = view.ok_or_else(|| EngineError::other("no overlay view"))?;
                    *entry = Some(StampImage { version: 0, dims, mips: image.mips, texture, view });
                }
            }
            if let Some(e) = entry.as_mut() {
                unsafe {
                    ctx.UpdateSubresource(&e.texture, 0, None, image.pixels.as_ptr() as _, image.width * 4, 0);
                    if e.mips {
                        ctx.GenerateMips(&e.view);
                    }
                }
                e.version = image.version;
            }
        }
        let Some(view) = entry.as_ref().map(|e| e.view.clone()) else {
            return Ok(());
        };
        let r = overlay.rect(size, content);
        let data = [r[0], r[1], r[2], r[3], overlay.alpha.clamp(0.0, 1.0), 0.0, 0.0, 0.0];
        unsafe {
            ctx.UpdateSubresource(&stamp.constants, 0, None, data.as_ptr() as _, 0, 0);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&stamp.vs, None);
            ctx.PSSetShader(&stamp.ps, None);
            ctx.VSSetConstantBuffers(1, Some(&[Some(stamp.constants.clone())]));
            ctx.PSSetConstantBuffers(1, Some(&[Some(stamp.constants.clone())]));
            ctx.PSSetShaderResources(1, Some(&[Some(view)]));
            ctx.PSSetSamplers(0, Some(&[Some(stamp.sampler.clone())]));
            ctx.OMSetBlendState(&stamp.blend, None, 0xFFFF_FFFF);
            ctx.Draw(4, 0);
            ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            ctx.PSSetShaderResources(1, Some(&[None]));
        }
        Ok(())
    }

    pub fn apply(
        &mut self,
        source: &ID3D11Texture2D,
        size: (u32, u32),
        crop: Option<RECT>,
        grade: Grade,
        overlays: &[Option<&Overlay>],
    ) -> Result<ID3D11Texture2D> {
        let Some(input) = self.input(source)? else {
            return Ok(source.clone());
        };
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let texture = self.texture(size, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32)?;
            let mut view = None;
            unsafe { self.d3d.device.CreateRenderTargetView(&texture, None, Some(&mut view)) }
                .ctx("Create color target")?;
            let view = view.ok_or_else(|| EngineError::other("no render target view"))?;
            self.target = Some(Target { size, texture, view });
        }
        let g = grade.clamped();
        // A LUT that cannot be set up is left out; brightness, contrast and the overlays go on.
        let look = match g.lut.as_deref() {
            Some(lut) => match self.look(lut) {
                Ok(l) => Some(l),
                Err(e) => {
                    if !self.look_warned {
                        log::warn!("capture: the LUT look is left out: {e}");
                        self.look_warned = true;
                    }
                    None
                }
            },
            None => None,
        };
        let ctx = &self.d3d.context;
        unsafe {
            if self.last.as_ref() != Some(&g) {
                let points = g.lut.as_ref().map_or(0.0, |l| l.size as f32);
                let data = [g.brightness, g.contrast, g.saturation, points];
                ctx.UpdateSubresource(&self.constants, 0, None, data.as_ptr() as _, 0, 0);
                self.last = Some(g);
            }
            let target = self.target.as_ref().ok_or_else(|| EngineError::other("no color target"))?;
            ctx.OMSetRenderTargets(Some(&[Some(target.view.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: size.0 as f32,
                Height: size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(input)]));
            match &look {
                Some((ps, sampler, table)) => {
                    ctx.PSSetShader(ps, None);
                    ctx.PSSetShaderResources(2, Some(&[Some(table.clone())]));
                    ctx.PSSetSamplers(1, Some(&[Some(sampler.clone())]));
                }
                None => ctx.PSSetShader(&self.ps, None),
            }
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            if look.is_some() {
                ctx.PSSetShaderResources(2, Some(&[None]));
            }
        }
        let texture = self
            .target
            .as_ref()
            .map(|t| t.texture.clone())
            .ok_or_else(|| EngineError::other("no color target"))?;
        let content = crop.unwrap_or(RECT {
            left: 0,
            top: 0,
            right: size.0 as i32,
            bottom: size.1 as i32,
        });
        for (slot, o) in overlays.iter().enumerate() {
            if let Some(o) = o {
                if let Err(e) = self.draw_overlay(size, content, o, slot) {
                    log::warn!("overlay: {e}");
                }
            }
        }
        unsafe { self.d3d.context.OMSetRenderTargets(None, None) };
        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_changes_nothing() {
        let g = Grade::default();
        assert!(g.is_neutral());
        let out = g.apply([0.2, 0.5, 0.9]);
        for (a, b) in out.iter().zip([0.2, 0.5, 0.9]) {
            assert!((a - b).abs() < 1e-6, "{out:?}");
        }
    }

    #[test]
    fn saturation_zero_is_gray() {
        let g = Grade { saturation: 0.0, ..Grade::default() };
        let [r, gg, b] = g.apply([0.9, 0.2, 0.1]);
        assert!((r - gg).abs() < 1e-6 && (gg - b).abs() < 1e-6);
    }

    fn picture(w: u32, h: u32, x: f32, y: f32, anchor: (f32, f32)) -> Overlay {
        let image = Arc::new(OverlayImage { pixels: Vec::new(), width: w, height: h, version: 1, mips: true });
        Overlay { image, x, y, anchor, height: 0.1, alpha: 1.0, by_width: true, margin: 0.02 }
    }

    #[test]
    fn a_picture_sized_by_width_keeps_its_shape_and_margin_in_each_corner() {
        let content = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let [l, t, w, h] = picture(400, 200, 0.0, 0.0, (0.0, 0.0)).place(content);
        assert_eq!((w, h), (192.0, 96.0));
        assert!((l - 38.4).abs() < 1e-3 && (t - 38.4).abs() < 1e-3, "{l} {t}");
        let [l, t, w, h] = picture(400, 200, 1.0, 1.0, (1.0, 1.0)).place(content);
        assert!((l + w - (1920.0 - 38.4)).abs() < 1e-3 && (t + h - (1080.0 - 38.4)).abs() < 1e-3);
    }

    #[test]
    fn a_picture_follows_the_cropped_content_not_the_bars() {
        let content = RECT { left: 420, top: 0, right: 1500, bottom: 1080 };
        let [l, _, w, _] = picture(100, 100, 1.0, 0.0, (1.0, 0.0)).place(content);
        assert!((l + w - (1500.0 - 0.02 * 1080.0)).abs() < 1e-3);
        assert!((w - 108.0).abs() < 1e-3);
        let [l, _, w, _] = picture(100, 100, 0.5, 0.5, (0.5, 0.5)).place(content);
        assert!((l + w / 2.0 - 960.0).abs() < 1e-3, "centred, no margin");
    }

    #[test]
    fn keys_change_with_margin_and_sizing() {
        let a = picture(10, 10, 0.0, 0.0, (0.0, 0.0));
        let mut b = a.clone();
        b.margin = 0.05;
        assert_ne!(a.key(), b.key());
        let mut c = a.clone();
        c.by_width = false;
        assert_ne!(a.key(), c.key());
    }

    /// A device on the first graphics card, and a BGRA frame filled with `pixels` (w × h).
    fn gpu_frame(pixels: &[[u8; 4]], w: u32, h: u32) -> Option<(D3d, ID3D11Texture2D)> {
        use windows::Win32::Graphics::Direct3D11::D3D11_SUBRESOURCE_DATA;
        let (adapter, _) = crate::d3d::adapters().ok()?.into_iter().next()?;
        let d3d = D3d::new(&adapter, 0).ok()?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let mut tex = None;
        unsafe { d3d.device.CreateTexture2D(&desc, Some(&data), Some(&mut tex)) }.ok()?;
        Some((d3d, tex?))
    }

    fn read_back(d3d: &D3d, tex: &ID3D11Texture2D) -> Vec<[u8; 4]> {
        use windows::Win32::Graphics::Direct3D11::{D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_USAGE_STAGING};
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        unsafe { d3d.device.CreateTexture2D(&desc, None, Some(&mut staging)) }.unwrap();
        let staging = staging.unwrap();
        let mut out = Vec::new();
        unsafe {
            d3d.context.CopyResource(&staging, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            d3d.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            for y in 0..desc.Height as usize {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), desc.Width as usize * 4);
                out.extend(row.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]));
            }
            d3d.context.Unmap(&staging, 0);
        }
        out
    }

    /// Real frames through the real shader: a red/blue swap and a half-strength inversion come
    /// out as the table says, within one step of 8-bit rounding.
    #[test]
    fn a_lut_changes_captured_frames_on_the_gpu_as_the_table_says() {
        use crate::lut::{GpuLut, Table};
        // BGRA: orange, a skin tone, dark teal, mid grey.
        let rgb: [[u8; 3]; 4] = [[230, 120, 20], [224, 172, 150], [10, 70, 80], [128, 128, 128]];
        let pixels: Vec<[u8; 4]> = rgb.iter().map(|c| [c[2], c[1], c[0], 255]).collect();
        let Some((d3d, frame)) = gpu_frame(&pixels, 4, 1) else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let mut grader = Grader::new(&d3d).unwrap();
        let swap = Table { size: 17, data: Table::identity(17).data.iter().map(|c| [c[2], c[1], c[0]]).collect() };
        let invert = Table { size: 33, data: Table::identity(33).data.iter().map(|c| c.map(|v| 1.0 - v)).collect() };
        for (table, strength) in [(&swap, 1.0f32), (&invert, 0.5), (&invert, 1.0)] {
            let grade = Grade { lut: Some(Arc::new(GpuLut::new(table, strength))), ..Grade::default() };
            let out = grader.apply(&frame, (4, 1), None, grade, &[]).unwrap();
            let got = read_back(&d3d, &out);
            for (i, c) in rgb.iter().enumerate() {
                let want = table.mixed(strength).sample(c.map(|v| v as f32 / 255.0)).map(|v| (v * 255.0).round());
                let have = [got[i][2], got[i][1], got[i][0]].map(f32::from);
                assert!((0..3).all(|k| (want[k] - have[k]).abs() <= 1.0), "{c:?} at {strength}: want {want:?}, got {have:?}");
            }
        }
        // Without a LUT the same grader draws the plain shader again.
        let out = grader.apply(&frame, (4, 1), None, Grade::default(), &[]).unwrap();
        assert_eq!(read_back(&d3d, &out), pixels);
    }

    /// How long the colour pass takes on this graphics card at 1440p, with and without a LUT.
    /// Run with `cargo test -p hindsight-engine --release lut_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lut_cost_on_this_gpu() {
        use crate::lut::{GpuLut, Table};
        let (w, h) = (2560u32, 1440u32);
        let pixels: Vec<[u8; 4]> = (0..w * h).map(|i| [(i % 251) as u8, (i / w % 241) as u8, (i % 239) as u8, 255]).collect();
        let Some((d3d, frame)) = gpu_frame(&pixels, w, h) else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let mut grader = Grader::new(&d3d).unwrap();
        let table = Table { size: 33, data: Table::identity(33).data.iter().map(|c| [c[0].powf(0.9), c[1], c[2] * 0.95]).collect() };
        let lut = Arc::new(GpuLut::new(&table, 0.8));
        let plain = Grade { brightness: 1.05, contrast: 1.1, saturation: 1.2, lut: None };
        let with = Grade { lut: Some(lut), ..plain.clone() };
        let time = |grader: &mut Grader, g: &Grade| {
            let mut out = grader.apply(&frame, (w, h), None, g.clone(), &[]).unwrap();
            let _ = read_back(&d3d, &out);
            let runs = 600;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                out = grader.apply(&frame, (w, h), None, g.clone(), &[]).unwrap();
            }
            let _ = read_back(&d3d, &out);
            start.elapsed().as_secs_f64() * 1000.0 / runs as f64
        };
        let mut a = Vec::new();
        let mut b = Vec::new();
        for _ in 0..3 {
            a.push(time(&mut grader, &plain));
            b.push(time(&mut grader, &with));
        }
        let best = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
        println!("gpu: {}", d3d.info.name);
        println!("colour pass at {w}x{h}: {:.3} ms without LUT, {:.3} ms with LUT", best(&a), best(&b));
    }

    #[test]
    fn brightness_and_contrast_follow_css() {
        let g = Grade { brightness: 1.5, contrast: 2.0, saturation: 1.0, lut: None };
        let [r, _, _] = g.apply([0.4, 0.4, 0.4]);
        assert!((r - 0.7).abs() < 1e-5, "{r}");
    }
}
