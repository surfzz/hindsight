use crate::d3d::D3d;
use crate::error::{EngineError, Result, WinContext};
use serde::{Deserialize, Serialize};
use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Grade {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

impl Grade {
    pub fn is_neutral(&self) -> bool {
        let near = |v: f32| (v - 1.0).abs() < 0.005;
        near(self.brightness) && near(self.contrast) && near(self.saturation)
    }

    pub fn clamped(&self) -> Self {
        Self {
            brightness: self.brightness.clamp(0.0, 2.0),
            contrast: self.contrast.clamp(0.0, 2.0),
            saturation: self.saturation.clamp(0.0, 3.0),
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

const SHADER: &str = r#"
cbuffer G : register(b0) { float brightness; float contrast; float saturation; float pad; };
Texture2D<float4> src : register(t0);
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
float4 ps(float4 p : SV_Position) : SV_Target {
    float3 c = src.Load(int3(p.xy, 0)).rgb;
    c = saturate(c * brightness);
    c = saturate((c - 0.5) * contrast + 0.5);
    float luma = dot(c, float3(0.213, 0.715, 0.072));
    c = saturate(luma + (c - luma) * saturation);
    return float4(c, 1);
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

    pub fn apply(&mut self, source: &ID3D11Texture2D, size: (u32, u32), grade: Grade) -> Result<ID3D11Texture2D> {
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
        let ctx = &self.d3d.context;
        unsafe {
            if self.last != Some(g) {
                let data = [g.brightness, g.contrast, g.saturation, 0.0];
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
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(input)]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
            Ok(target.texture.clone())
        }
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

    #[test]
    fn brightness_and_contrast_follow_css() {
        let g = Grade { brightness: 1.5, contrast: 2.0, saturation: 1.0 };
        let [r, _, _] = g.apply([0.4, 0.4, 0.4]);
        assert!((r - 0.7).abs() < 1e-5, "{r}");
    }
}
