use bytes::Bytes;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::PathBuf;
use std::sync::Arc;

pub type TrackIndex = usize;

#[derive(Clone)]
pub enum Payload {
    Memory(Bytes),
    Disk {
        segment: Arc<DiskSegment>,
        offset: u64,
        len: u32,
    },
}

impl Payload {
    pub fn len(&self) -> usize {
        match self {
            Payload::Memory(b) => b.len(),
            Payload::Disk { len, .. } => *len as usize,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn read<'a>(&'a self, scratch: &'a mut Vec<u8>) -> std::io::Result<&'a [u8]> {
        match self {
            Payload::Memory(b) => Ok(b),
            Payload::Disk {
                segment,
                offset,
                len,
            } => {
                scratch.resize(*len as usize, 0);
                let mut read = 0usize;
                while read < scratch.len() {
                    let n = segment
                        .file
                        .seek_read(&mut scratch[read..], offset + read as u64)?;
                    if n == 0 {
                        return Err(std::io::ErrorKind::UnexpectedEof.into());
                    }
                    read += n;
                }
                Ok(scratch)
            }
        }
    }
}

pub struct DiskSegment {
    pub file: File,
    pub path: PathBuf,
}

impl Drop for DiskSegment {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Clone)]
pub struct Packet {
    pub track: TrackIndex,
    pub pts: i64,
    pub duration: i64,
    pub keyframe: bool,
    pub data: Payload,
}

#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub codec: TrackCodec,
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum TrackCodec {
    H264 {
        width: u32,
        height: u32,
        fps: u32,
        sps: Vec<u8>,
        pps: Vec<u8>,
    },
    Hevc {
        width: u32,
        height: u32,
        fps: u32,
        vps: Vec<u8>,
        sps: Vec<u8>,
        pps: Vec<u8>,
    },
    Aac {
        sample_rate: u32,
        channels: u16,
        bitrate: u32,
        asc: Vec<u8>,
    },
}

impl TrackCodec {
    pub fn is_video(&self) -> bool {
        !matches!(self, TrackCodec::Aac { .. })
    }

    pub fn timescale(&self) -> u32 {
        match self {
            TrackCodec::Aac { sample_rate, .. } => *sample_rate,
            _ => 90_000,
        }
    }
}
