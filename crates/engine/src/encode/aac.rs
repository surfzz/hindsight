use crate::error::{EngineError, Result, WinContext};
use std::mem::ManuallyDrop;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub const FRAME: usize = 1024;
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;

pub struct AacEncoder {
    transform: IMFTransform,
    pcm: Vec<i16>,
    submitted: i64,
    pub asc: Vec<u8>,
    pub bitrate: u32,
}

unsafe impl Send for AacEncoder {}

impl AacEncoder {
    pub fn new(bitrate_kbps: u32) -> Result<Self> {
        let bytes_per_second = match bitrate_kbps {
            0..=112 => 12_000u32,
            113..=144 => 16_000,
            145..=176 => 20_000,
            _ => 24_000,
        };
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)
                    .ctx("Start AAC encoder")?;
            let input = MFCreateMediaType().ctx("AAC input type")?;
            let set = |t: &IMFMediaType| -> windows::core::Result<()> {
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)
            };
            set(&input).ctx("AAC input type")?;
            input
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                .ctx("AAC input type")?;
            let output = MFCreateMediaType().ctx("AAC output type")?;
            set(&output).ctx("AAC output type")?;
            output
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
                .ctx("AAC output type")?;
            output
                .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)
                .ctx("AAC output type")?;
            output
                .SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)
                .ctx("AAC output type")?;
            transform.SetInputType(0, &input, 0).ctx("AAC input type")?;
            transform
                .SetOutputType(0, &output, 0)
                .ctx("AAC output type")?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .ctx("Start AAC encoder")?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .ctx("Start AAC encoder")?;
            Ok(Self {
                transform,
                pcm: Vec::with_capacity(FRAME * CHANNELS as usize),
                submitted: 0,
                asc: vec![0x11, 0x90],
                bitrate: bytes_per_second * 8,
            })
        }
    }

    pub fn encode(&mut self, frames: &[[f32; 2]], out: &mut Vec<Vec<u8>>) -> Result<()> {
        debug_assert_eq!(frames.len(), FRAME);
        self.pcm.clear();
        for f in frames {
            for s in f {
                self.pcm.push((soft_clip(*s) * 32767.0) as i16);
            }
        }
        unsafe {
            let bytes = self.pcm.len() * 2;
            let buffer = MFCreateMemoryBuffer(bytes as u32).ctx("AAC buffer")?;
            let mut dst = std::ptr::null_mut();
            buffer.Lock(&mut dst, None, None).ctx("AAC buffer")?;
            std::ptr::copy_nonoverlapping(self.pcm.as_ptr() as *const u8, dst, bytes);
            let _ = buffer.Unlock();
            buffer.SetCurrentLength(bytes as u32).ctx("AAC buffer")?;
            let sample = MFCreateSample().ctx("AAC sample")?;
            sample.AddBuffer(&buffer).ctx("AAC sample")?;
            let ticks = |n: i64| n * 10_000_000 / SAMPLE_RATE as i64;
            let start = ticks(self.submitted);
            self.submitted += FRAME as i64;
            sample.SetSampleTime(start).ctx("AAC sample")?;
            sample
                .SetSampleDuration(ticks(self.submitted) - start)
                .ctx("AAC sample")?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .ctx("Encode audio")?;
            while let Some(frame) = self.pull()? {
                out.push(frame);
            }
        }
        Ok(())
    }

    unsafe fn pull(&mut self) -> Result<Option<Vec<u8>>> {
        let sample = MFCreateSample().ctx("AAC output")?;
        let buffer = MFCreateMemoryBuffer(8192).ctx("AAC output")?;
        sample.AddBuffer(&buffer).ctx("AAC output")?;
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(Some(sample)),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0u32;
        let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
        let [b] = buffers;
        let sample = ManuallyDrop::into_inner(b.pSample);
        drop(ManuallyDrop::into_inner(b.pEvents));
        match result {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) => return Err(e).ctx("Read encoded audio"),
        }
        let sample = sample.ok_or_else(|| EngineError::other("AAC encoder returned nothing"))?;
        let buffer = sample.ConvertToContiguousBuffer().ctx("AAC output")?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        buffer
            .Lock(&mut ptr, None, Some(&mut len))
            .ctx("AAC output")?;
        let data = std::slice::from_raw_parts(ptr, len as usize).to_vec();
        let _ = buffer.Unlock();
        Ok(Some(data))
    }
}

fn soft_clip(x: f32) -> f32 {
    const T: f32 = 0.89;
    let a = x.abs();
    if a <= T {
        return x;
    }
    let over = (a - T) / (1.0 - T);
    (T + (1.0 - T) * over.tanh()).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_bounded_and_transparent() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(4.0) <= 1.0);
        assert!(soft_clip(-4.0) >= -1.0);
        assert!(soft_clip(0.95) < 0.95);
    }
}
