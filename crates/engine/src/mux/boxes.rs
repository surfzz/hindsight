use crate::encode::nal;
use crate::packet::{TrackCodec, TrackInfo};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MOVIE_TIMESCALE: u32 = 90_000;

pub fn bx(buf: &mut Vec<u8>, kind: &[u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let at = buf.len();
    buf.extend_from_slice(&[0; 4]);
    buf.extend_from_slice(kind);
    body(buf);
    let size = (buf.len() - at) as u32;
    buf[at..at + 4].copy_from_slice(&size.to_be_bytes());
}

pub fn full(
    buf: &mut Vec<u8>,
    kind: &[u8; 4],
    version: u8,
    flags: u32,
    body: impl FnOnce(&mut Vec<u8>),
) {
    bx(buf, kind, |b| {
        b.push(version);
        b.extend_from_slice(&flags.to_be_bytes()[1..]);
        body(b);
    });
}

pub trait Put {
    fn u8(&mut self, v: u8);
    fn u16(&mut self, v: u16);
    fn u32(&mut self, v: u32);
    fn i32(&mut self, v: i32);
    fn u64(&mut self, v: u64);
    fn i64(&mut self, v: i64);
    fn bytes(&mut self, v: &[u8]);
    fn zeros(&mut self, n: usize);
}

impl Put for Vec<u8> {
    fn u8(&mut self, v: u8) {
        self.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        self.extend_from_slice(v);
    }
    fn zeros(&mut self, n: usize) {
        self.resize(self.len() + n, 0);
    }
}

#[derive(Default, Clone)]
pub struct SampleTable {
    pub sizes: Vec<u32>,
    pub durations: Vec<(u32, u32)>,
    pub sync: Vec<u32>,
    pub chunks: Vec<(u64, u32)>,
    pub total_duration: u64,
}

impl SampleTable {
    pub fn push(&mut self, size: u32, duration: u32, sync: bool) {
        self.sizes.push(size);
        match self.durations.last_mut() {
            Some((count, d)) if *d == duration => *count += 1,
            _ => self.durations.push((1, duration)),
        }
        if sync {
            self.sync.push(self.sizes.len() as u32);
        }
        self.total_duration += duration as u64;
    }

    pub fn extend_last(&mut self, extra: u32) {
        let Some((count, d)) = self.durations.last_mut() else {
            return;
        };
        let stretched = *d + extra;
        if *count > 1 {
            *count -= 1;
            self.durations.push((1, stretched));
        } else {
            *d = stretched;
        }
        self.total_duration += extra as u64;
    }
}

#[derive(Clone, Copy, Default)]
pub struct Edit {
    pub empty: u64,
    pub media_time: i64,
    pub duration: u64,
}

pub fn ftyp(buf: &mut Vec<u8>, hevc: bool) {
    bx(buf, b"ftyp", |b| {
        b.bytes(b"isom");
        b.u32(512);
        b.bytes(b"isomiso2iso6");
        b.bytes(if hevc { b"hvc1" } else { b"avc1" });
        b.bytes(b"mp41");
    });
}

fn mac_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + 2_082_844_800
}

const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

pub fn moov(
    buf: &mut Vec<u8>,
    tracks: &[TrackInfo],
    tables: &[SampleTable],
    edits: &[Edit],
    fragmented: bool,
) {
    let created = mac_time();
    let duration = edits
        .iter()
        .map(|e| e.empty + e.duration)
        .max()
        .unwrap_or(0);
    bx(buf, b"moov", |b| {
        full(b, b"mvhd", 1, 0, |b| {
            b.u64(created);
            b.u64(created);
            b.u32(MOVIE_TIMESCALE);
            b.u64(duration);
            b.u32(0x10000);
            b.u16(0x100);
            b.zeros(10);
            for m in MATRIX {
                b.u32(m);
            }
            b.zeros(24);
            b.u32(tracks.len() as u32 + 1);
        });
        let mut first_audio = true;
        for (i, info) in tracks.iter().enumerate() {
            let enabled = if info.codec.is_video() {
                true
            } else {
                std::mem::replace(&mut first_audio, false)
            };
            trak(b, i as u32 + 1, info, &tables[i], edits[i], created, enabled);
        }
        if fragmented {
            bx(b, b"mvex", |b| {
                for i in 0..tracks.len() {
                    full(b, b"trex", 0, 0, |b| {
                        b.u32(i as u32 + 1);
                        b.u32(1);
                        b.u32(0);
                        b.u32(0);
                        b.u32(0);
                    });
                }
            });
        }
    });
}

fn trak(
    buf: &mut Vec<u8>,
    id: u32,
    info: &TrackInfo,
    table: &SampleTable,
    edit: Edit,
    created: u64,
    enabled: bool,
) {
    let (w, h) = match &info.codec {
        TrackCodec::H264 { width, height, .. } | TrackCodec::Hevc { width, height, .. } => {
            (*width, *height)
        }
        _ => (0, 0),
    };
    let audio = !info.codec.is_video();
    bx(buf, b"trak", |b| {
        full(b, b"tkhd", 1, if enabled { 3 } else { 2 }, |b| {
            b.u64(created);
            b.u64(created);
            b.u32(id);
            b.u32(0);
            b.u64(edit.empty + edit.duration);
            b.zeros(8);
            b.u16(0);
            b.u16(if audio { 1 } else { 0 });
            b.u16(if audio { 0x100 } else { 0 });
            b.u16(0);
            for m in MATRIX {
                b.u32(m);
            }
            b.u32(w << 16);
            b.u32(h << 16);
        });
        if edit.duration > 0 {
            bx(b, b"edts", |b| {
                full(b, b"elst", 1, 0, |b| {
                    b.u32(if edit.empty > 0 { 2 } else { 1 });
                    if edit.empty > 0 {
                        b.u64(edit.empty);
                        b.i64(-1);
                        b.u32(0x10000);
                    }
                    b.u64(edit.duration);
                    b.i64(edit.media_time);
                    b.u32(0x10000);
                });
            });
        }
        bx(b, b"mdia", |b| {
            full(b, b"mdhd", 1, 0, |b| {
                b.u64(created);
                b.u64(created);
                b.u32(info.codec.timescale());
                b.u64(table.total_duration);
                b.u16(0x55C4);
                b.u16(0);
            });
            full(b, b"hdlr", 0, 0, |b| {
                b.u32(0);
                b.bytes(if audio { b"soun" } else { b"vide" });
                b.zeros(12);
                b.bytes(info.name.as_bytes());
                b.u8(0);
            });
            bx(b, b"minf", |b| {
                if audio {
                    full(b, b"smhd", 0, 0, |b| b.zeros(4));
                } else {
                    full(b, b"vmhd", 0, 1, |b| b.zeros(8));
                }
                bx(b, b"dinf", |b| {
                    full(b, b"dref", 0, 0, |b| {
                        b.u32(1);
                        full(b, b"url ", 0, 1, |_| {});
                    });
                });
                bx(b, b"stbl", |b| {
                    full(b, b"stsd", 0, 0, |b| {
                        b.u32(1);
                        sample_entry(b, &info.codec);
                    });
                    sample_tables(b, table);
                });
            });
        });
    });
}

fn sample_tables(b: &mut Vec<u8>, table: &SampleTable) {
    full(b, b"stts", 0, 0, |b| {
        b.u32(table.durations.len() as u32);
        for (count, d) in &table.durations {
            b.u32(*count);
            b.u32(*d);
        }
    });
    if !table.sync.is_empty() && table.sync.len() != table.sizes.len() {
        full(b, b"stss", 0, 0, |b| {
            b.u32(table.sync.len() as u32);
            for s in &table.sync {
                b.u32(*s);
            }
        });
    }
    full(b, b"stsc", 0, 0, |b| {
        let count_at = b.len();
        b.u32(0);
        let mut entries = 0u32;
        let mut last = 0u32;
        for (i, (_, n)) in table.chunks.iter().enumerate() {
            if *n != last {
                b.u32(i as u32 + 1);
                b.u32(*n);
                b.u32(1);
                entries += 1;
                last = *n;
            }
        }
        b[count_at..count_at + 4].copy_from_slice(&entries.to_be_bytes());
    });
    full(b, b"stsz", 0, 0, |b| {
        b.u32(0);
        b.u32(table.sizes.len() as u32);
        for s in &table.sizes {
            b.u32(*s);
        }
    });
    full(b, b"co64", 0, 0, |b| {
        b.u32(table.chunks.len() as u32);
        for (offset, _) in &table.chunks {
            b.u64(*offset);
        }
    });
}

fn sample_entry(b: &mut Vec<u8>, codec: &TrackCodec) {
    match codec {
        TrackCodec::H264 {
            width,
            height,
            sps,
            pps,
            ..
        } => visual(b, b"avc1", *width, *height, |b| {
            bx(b, b"avcC", |b| b.bytes(&nal::avcc(sps, pps)));
        }),
        TrackCodec::Hevc {
            width,
            height,
            vps,
            sps,
            pps,
            ..
        } => visual(b, b"hvc1", *width, *height, |b| {
            bx(b, b"hvcC", |b| b.bytes(&nal::hvcc(vps, sps, pps)));
        }),
        TrackCodec::Aac {
            sample_rate,
            channels,
            bitrate,
            asc,
        } => bx(b, b"mp4a", |b| {
            b.zeros(6);
            b.u16(1);
            b.zeros(8);
            b.u16(*channels);
            b.u16(16);
            b.zeros(4);
            b.u32(sample_rate << 16);
            full(b, b"esds", 0, 0, |b| {
                let dsi = asc.len() as u8;
                b.u8(0x03);
                b.u8(3 + 2 + 13 + 2 + dsi + 3);
                b.u16(1);
                b.u8(0);
                b.u8(0x04);
                b.u8(13 + 2 + dsi);
                b.u8(0x40);
                b.u8(0x15);
                b.bytes(&[0, 0x18, 0]);
                b.u32(*bitrate);
                b.u32(*bitrate);
                b.u8(0x05);
                b.u8(dsi);
                b.bytes(asc);
                b.u8(0x06);
                b.u8(1);
                b.u8(2);
            });
        }),
    }
}

fn visual(
    b: &mut Vec<u8>,
    kind: &[u8; 4],
    width: u32,
    height: u32,
    config: impl FnOnce(&mut Vec<u8>),
) {
    bx(b, kind, |b| {
        b.zeros(6);
        b.u16(1);
        b.zeros(16);
        b.u16(width as u16);
        b.u16(height as u16);
        b.u32(0x0048_0000);
        b.u32(0x0048_0000);
        b.u32(0);
        b.u16(1);
        b.zeros(32);
        b.u16(0x18);
        b.u16(0xFFFF);
        config(b);
        bx(b, b"colr", |b| {
            b.bytes(b"nclx");
            b.u16(1);
            b.u16(1);
            b.u16(1);
            b.u8(0);
        });
        bx(b, b"pasp", |b| {
            b.u32(1);
            b.u32(1);
        });
    });
}
