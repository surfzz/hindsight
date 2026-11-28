use super::devices;
use crate::error::{EngineError, Result, WinContext};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{
    eRender, IAudioClient, IAudioRenderClient, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

pub struct Wav<'a> {
    pub channels: u16,
    pub rate: u32,
    pub data: &'a [u8],
}

impl<'a> Wav<'a> {
    pub fn parse(file: &'a [u8]) -> Option<Self> {
        if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut at, mut format) = (12usize, None);
        loop {
            let size = u32::from_le_bytes(file.get(at + 4..at + 8)?.try_into().ok()?) as usize;
            let body = file.get(at + 8..at.checked_add(8 + size)?.min(file.len()))?;
            let u16_at = |i: usize| Some(u16::from_le_bytes(body.get(i..i + 2)?.try_into().ok()?));
            match file.get(at..at + 4)? {
                b"fmt " => {
                    let rate = u32::from_le_bytes(body.get(4..8)?.try_into().ok()?);
                    if u16_at(0)? != 1 || u16_at(14)? != 16 {
                        return None;
                    }
                    format = Some((u16_at(2)?, rate));
                }
                b"data" => {
                    let (channels, rate) = format?;
                    return Some(Self {
                        channels,
                        rate,
                        data: body,
                    });
                }
                _ => {}
            }
            at += 8 + size + (size & 1);
        }
    }
}

pub fn play(wav: &Wav, device: &str) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let device = devices::find(eRender, Some(device))?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ctx("Open output")?;
        let align = wav.channels * 2;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: wav.channels,
            nSamplesPerSec: wav.rate,
            nAvgBytesPerSec: wav.rate * align as u32,
            nBlockAlign: align,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)
            .ctx("Start output")?;
        let capacity = client.GetBufferSize().ctx("Start output")? as usize;
        let render: IAudioRenderClient = client.GetService().ctx("Start output")?;
        let align = align as usize;
        let mut rest = &wav.data[..wav.data.len() / align * align];
        let length = Duration::from_secs_f64(rest.len() as f64 / align as f64 / wav.rate as f64);
        let deadline = Instant::now() + length + Duration::from_secs(2);
        let mut started = false;
        loop {
            let queued = client.GetCurrentPadding().ctx("Play sound")? as usize;
            let frames = capacity.saturating_sub(queued).min(rest.len() / align);
            if frames > 0 {
                let dst = render.GetBuffer(frames as u32).ctx("Play sound")?;
                std::ptr::copy_nonoverlapping(rest.as_ptr(), dst, frames * align);
                render.ReleaseBuffer(frames as u32, 0).ctx("Play sound")?;
                rest = &rest[frames * align..];
            }
            if !started {
                client.Start().ctx("Play sound")?;
                started = true;
            }
            if rest.is_empty() && client.GetCurrentPadding().ctx("Play sound")? == 0 {
                break;
            }
            if Instant::now() > deadline {
                return Err(EngineError::other("The output device stopped."));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        std::thread::sleep(Duration::from_millis(60));
        let _ = client.Stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wav_files_with_extra_chunks() {
        let mut f = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0".to_vec();
        f.extend(b"LIST\x03\0\0\0abc\0data\x08\0\0\0\x01\x02\x03\x04\x05\x06\x07\x08");
        let w = Wav::parse(&f).unwrap();
        assert_eq!((w.channels, w.rate, w.data), (2, 44_100, &[1, 2, 3, 4, 5, 6, 7, 8][..]));
        assert!(Wav::parse(b"RIFF").is_none());
        assert!(Wav::parse(&f[..40]).is_none());
    }
}
