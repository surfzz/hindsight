use crate::d3d::D3d;
use crate::error::{Result, WinContext};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_FLAG_DO_NOT_WAIT,
    D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};

const COLUMNS: u32 = 16;
const ROWS: u32 = 9;
const BLOCK: u32 = 4;
const BLACK: u8 = 2;

pub struct BlackProbe {
    d3d: D3d,
    staging: Vec<(ID3D11Texture2D, DXGI_FORMAT)>,
    waiting: Option<usize>,
    next: usize,
}

impl BlackProbe {
    pub fn new(d3d: &D3d) -> Self {
        Self {
            d3d: d3d.clone(),
            staging: Vec::new(),
            waiting: None,
            next: 0,
        }
    }

    fn staging_for(&mut self, format: DXGI_FORMAT) -> Result<usize> {
        if self.staging.len() < 2 || self.staging[self.next].1 != format {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: COLUMNS * BLOCK,
                Height: ROWS * BLOCK,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut tex = None;
            unsafe { self.d3d.device.CreateTexture2D(&desc, None, Some(&mut tex)) }
                .ctx("Create probe texture")?;
            let tex = tex.ok_or_else(|| crate::EngineError::other("Direct3D returned no texture"))?;
            if self.staging.len() < 2 {
                self.staging.push((tex, format));
                self.next = self.staging.len() - 1;
            } else {
                self.staging[self.next] = (tex, format);
            }
        }
        Ok(self.next)
    }

    pub fn sample(&mut self, texture: &ID3D11Texture2D, crop: Option<RECT>) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM && desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM_SRGB {
            return Ok(());
        }
        let area = crop.unwrap_or(RECT {
            left: 0,
            top: 0,
            right: desc.Width as i32,
            bottom: desc.Height as i32,
        });
        let (w, h) = ((area.right - area.left).max(0) as u32, (area.bottom - area.top).max(0) as u32);
        if w < COLUMNS * BLOCK || h < ROWS * BLOCK {
            return Ok(());
        }
        if self.waiting == Some(self.next) {
            return Ok(());
        }
        let slot = self.staging_for(desc.Format)?;
        let dest = &self.staging[slot].0;
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let x = area.left as u32 + w * (2 * column + 1) / (2 * COLUMNS) - BLOCK / 2;
                let y = area.top as u32 + h * (2 * row + 1) / (2 * ROWS) - BLOCK / 2;
                let block = D3D11_BOX {
                    left: x,
                    top: y,
                    front: 0,
                    right: x + BLOCK,
                    bottom: y + BLOCK,
                    back: 1,
                };
                unsafe {
                    self.d3d.context.CopySubresourceRegion(
                        dest,
                        0,
                        column * BLOCK,
                        row * BLOCK,
                        0,
                        texture,
                        0,
                        Some(&block),
                    );
                }
            }
        }
        self.waiting = Some(slot);
        self.next = (slot + 1) % 2;
        Ok(())
    }

    pub fn result(&mut self) -> Option<bool> {
        let slot = self.waiting?;
        let tex = &self.staging[slot].0;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let ok = unsafe {
            self.d3d.context.Map(
                tex,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut mapped),
            )
        };
        if ok.is_err() {
            return None;
        }
        self.waiting = None;
        let black = unsafe {
            let (w, h) = ((COLUMNS * BLOCK) as usize, (ROWS * BLOCK) as usize);
            (0..h).all(|y| {
                let row = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    w * 4,
                );
                is_black(row)
            })
        };
        unsafe { self.d3d.context.Unmap(tex, 0) };
        Some(black)
    }
}

fn is_black(pixels: &[u8]) -> bool {
    pixels.chunks_exact(4).all(|p| p[0] <= BLACK && p[1] <= BLACK && p[2] <= BLACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nothing_at_all_is_black() {
        assert!(is_black(&[0, 0, 0, 255, 1, 2, 0, 255]));
        assert!(!is_black(&[0, 0, 0, 255, 9, 6, 4, 255]));
        assert!(is_black(&[0, 0, 0, 0]));
    }
}
