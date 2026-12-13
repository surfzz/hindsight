use crate::d3d::D3d;
use crate::error::{EngineError, Result, WinContext};
use std::mem::ManuallyDrop;
use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoContext1, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET, D3D11_BIND_VIDEO_ENCODER,
    D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_QUALITY, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};

pub struct Converter {
    d3d: D3d,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    out_width: u32,
    out_height: u32,
    fps: u32,
    stage: Option<Stage>,
}

struct Stage {
    in_width: u32,
    in_height: u32,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    crop: RECT,
    inputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorInputView)>,
    outputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
}

unsafe impl Send for Converter {}

impl Converter {
    pub fn new(d3d: &D3d, out_width: u32, out_height: u32, fps: u32) -> Result<Self> {
        Ok(Self {
            video_device: d3d.device.cast().ctx("Query video device")?,
            video_context: d3d.context.cast().ctx("Query video context")?,
            d3d: d3d.clone(),
            out_width,
            out_height,
            fps,
            stage: None,
        })
    }

    pub fn create_output(&self) -> Result<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: self.out_width,
            Height: self.out_height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        let first = unsafe {
            self.d3d
                .device
                .CreateTexture2D(&desc, None, Some(&mut tex))
        };
        if first.is_err() {
            desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
            unsafe {
                self.d3d
                    .device
                    .CreateTexture2D(&desc, None, Some(&mut tex))
            }
            .ctx("Create NV12 texture")?;
        }
        tex.ok_or_else(|| EngineError::other("Direct3D returned no texture"))
    }

    pub fn convert(
        &mut self,
        source: &ID3D11Texture2D,
        size: (u32, u32),
        crop: Option<RECT>,
        dest: &ID3D11Texture2D,
    ) -> Result<()> {
        let (w, h) = size;
        let crop = clamp_crop(crop, w, h);
        let rebuild = match &self.stage {
            Some(s) => s.in_width != w || s.in_height != h,
            None => true,
        };
        if rebuild {
            self.stage = Some(self.build(w, h, crop)?);
        }
        if self.stage.as_ref().is_some_and(|s| s.crop != crop) {
            self.apply_rects(crop);
        }
        let input = self.input_view(source)?;
        let output = self.output_view(dest)?;
        let Some(stage) = self.stage.as_ref() else {
            return Err(EngineError::other("Video processor is not ready"));
        };
        let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(Some(input)),
            ..Default::default()
        }];
        let result = unsafe {
            self.video_context
                .VideoProcessorBlt(&stage.processor, &output, 0, &streams)
        };
        for s in streams {
            drop(ManuallyDrop::into_inner(s.pInputSurface));
        }
        result.ctx("Convert frame")
    }

    pub fn forget_inputs(&mut self) {
        if let Some(s) = self.stage.as_mut() {
            s.inputs.clear();
        }
    }

    fn build(&self, w: u32, h: u32, crop: RECT) -> Result<Stage> {
        let rate = DXGI_RATIONAL {
            Numerator: self.fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: w,
            InputHeight: h,
            OutputFrameRate: rate,
            OutputWidth: self.out_width,
            OutputHeight: self.out_height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        unsafe {
            let enumerator = self
                .video_device
                .CreateVideoProcessorEnumerator(&content)
                .ctx("Create video processor")?;
            let processor = self
                .video_device
                .CreateVideoProcessor(&enumerator, 0)
                .ctx("Create video processor")?;
            let vc = &self.video_context;
            if let Ok(vc1) = vc.cast::<ID3D11VideoContext1>() {
                vc1.VideoProcessorSetStreamColorSpace1(
                    &processor,
                    0,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                );
                vc1.VideoProcessorSetOutputColorSpace1(
                    &processor,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                );
            }
            vc.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            vc.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            let mut stage = Stage {
                in_width: w,
                in_height: h,
                enumerator,
                processor,
                crop,
                inputs: Vec::new(),
                outputs: Vec::new(),
            };
            set_rects(vc, &mut stage, crop, self.out_width, self.out_height);
            Ok(stage)
        }
    }

    fn apply_rects(&mut self, crop: RECT) {
        let (ow, oh) = (self.out_width, self.out_height);
        let vc = self.video_context.clone();
        if let Some(stage) = self.stage.as_mut() {
            set_rects(&vc, stage, crop, ow, oh);
        }
    }

    fn input_view(&mut self, tex: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorInputView> {
        let device = self.video_device.clone();
        let Some(stage) = self.stage.as_mut() else {
            return Err(EngineError::other("Video processor is not ready"));
        };
        if let Some((_, v)) = stage.inputs.iter().find(|(t, _)| t == tex) {
            return Ok(v.clone());
        }
        let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let mut view = None;
        unsafe {
            device.CreateVideoProcessorInputView(tex, &stage.enumerator, &desc, Some(&mut view))
        }
        .ctx("Create input view")?;
        let view = view.ok_or_else(|| EngineError::other("Direct3D returned no input view"))?;
        if stage.inputs.len() >= 8 {
            stage.inputs.remove(0);
        }
        stage.inputs.push((tex.clone(), view.clone()));
        Ok(view)
    }

    fn output_view(&mut self, tex: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorOutputView> {
        let device = self.video_device.clone();
        let Some(stage) = self.stage.as_mut() else {
            return Err(EngineError::other("Video processor is not ready"));
        };
        if let Some((_, v)) = stage.outputs.iter().find(|(t, _)| t == tex) {
            return Ok(v.clone());
        }
        let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut view = None;
        unsafe {
            device.CreateVideoProcessorOutputView(tex, &stage.enumerator, &desc, Some(&mut view))
        }
        .ctx("Create output view")?;
        let view = view.ok_or_else(|| EngineError::other("Direct3D returned no output view"))?;
        stage.outputs.push((tex.clone(), view.clone()));
        Ok(view)
    }
}

fn set_rects(vc: &ID3D11VideoContext, stage: &mut Stage, crop: RECT, ow: u32, oh: u32) {
    let dest = fit_rect(
        (crop.right - crop.left) as u32,
        (crop.bottom - crop.top) as u32,
        ow,
        oh,
    );
    let full = RECT {
        left: 0,
        top: 0,
        right: ow as i32,
        bottom: oh as i32,
    };
    unsafe {
        vc.VideoProcessorSetStreamSourceRect(&stage.processor, 0, true, Some(&crop));
        vc.VideoProcessorSetStreamDestRect(&stage.processor, 0, true, Some(&dest));
        vc.VideoProcessorSetOutputTargetRect(&stage.processor, true, Some(&full));
    }
    stage.crop = crop;
}

fn clamp_crop(crop: Option<RECT>, w: u32, h: u32) -> RECT {
    let full = RECT {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    };
    let Some(c) = crop else { return full };
    let r = RECT {
        left: c.left.clamp(0, w as i32),
        top: c.top.clamp(0, h as i32),
        right: c.right.clamp(0, w as i32),
        bottom: c.bottom.clamp(0, h as i32),
    };
    if r.right - r.left < 16 || r.bottom - r.top < 16 {
        full
    } else {
        r
    }
}

pub fn fit_rect(sw: u32, sh: u32, ow: u32, oh: u32) -> RECT {
    let (sw, sh, ow, oh) = (sw.max(1) as f64, sh.max(1) as f64, ow as f64, oh as f64);
    let k = (ow / sw).min(oh / sh);
    let mut w = (sw * k).round();
    let mut h = (sh * k).round();
    if ow - w <= 2.0 {
        w = ow;
    }
    if oh - h <= 2.0 {
        h = oh;
    }
    let even = |v: f64| ((v / 2.0).floor() * 2.0) as i32;
    let left = even((ow - w) / 2.0);
    let top = even((oh - h) / 2.0);
    RECT {
        left,
        top,
        right: left + w as i32,
        bottom: top + h as i32,
    }
}

/// Size to record a window at. A window that fills most of its screen
/// (fullscreen, borderless or maximized) records at the screen size, so the
/// clip has the same size as a desktop recording and does not change when
/// the game switches between windowed and fullscreen. Smaller windows keep
/// their own size.
pub fn window_base_size(client: (u32, u32), monitor: Option<(u32, u32)>) -> (u32, u32) {
    match monitor {
        Some((mw, mh))
            if mw >= 16
                && mh >= 16
                && (client.0 as f64 >= mw as f64 * 0.9 || client.1 as f64 >= mh as f64 * 0.9) =>
        {
            (mw, mh)
        }
        _ => client,
    }
}

pub fn output_size(sw: u32, sh: u32, max_height: Option<u32>) -> (u32, u32) {
    let (sw, sh) = (sw.max(16), sh.max(16));
    let even = |v: f64| (((v / 2.0).round() * 2.0) as u32).max(16);
    match max_height {
        Some(mh) if sh > mh => {
            let k = mh as f64 / sh as f64;
            (even(sw as f64 * k), even(mh as f64))
        }
        _ => (even(sw as f64), even(sh as f64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_size_scales_down_but_never_up() {
        assert_eq!(output_size(2560, 1440, Some(1080)), (1920, 1080));
        assert_eq!(output_size(1280, 720, Some(1080)), (1280, 720));
        assert_eq!(output_size(1281, 721, None), (1282, 722));
        assert_eq!(output_size(3440, 1440, Some(1080)), (2580, 1080));
    }

    #[test]
    fn big_windows_record_at_screen_size() {
        let screen = Some((2560, 1440));
        assert_eq!(window_base_size((2560, 1370), screen), (2560, 1440));
        assert_eq!(window_base_size((2560, 1440), screen), (2560, 1440));
        assert_eq!(window_base_size((2436, 1370), screen), (2560, 1440));
        assert_eq!(window_base_size((1280, 720), screen), (1280, 720));
        assert_eq!(window_base_size((1920, 1080), None), (1920, 1080));
        // a maximized window is placed pixel for pixel, not stretched
        let r = fit_rect(2560, 1370, 2560, 1440);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 34, 2560, 1404));
    }

    #[test]
    fn letterboxes_mismatched_shapes() {
        let r = fit_rect(1440, 1440, 1920, 1080);
        assert_eq!((r.left, r.top, r.right, r.bottom), (420, 0, 1500, 1080));
        let r = fit_rect(1920, 1080, 1920, 1080);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 1920, 1080));
    }
}
