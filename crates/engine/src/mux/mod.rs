mod boxes;

use crate::clock::TICKS_PER_SEC;
use crate::error::{EngineError, Result};
use crate::packet::{Packet, TrackInfo};
use boxes::{bx, full, Edit, Put, SampleTable, MOVIE_TIMESCALE};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const CHUNK_TICKS: i64 = TICKS_PER_SEC / 2;

fn scale(ticks: i64, timescale: u32) -> i64 {
    let n = ticks as i128 * timescale as i128;
    let half = TICKS_PER_SEC as i128 / 2;
    (n + half).div_euclid(TICKS_PER_SEC as i128) as i64
}

#[derive(Debug, Clone, Copy)]
pub struct WrittenFile {
    pub duration_ms: u64,
    pub bytes: u64,
}

fn is_hevc(tracks: &[TrackInfo]) -> bool {
    matches!(
        tracks.first().map(|t| &t.codec),
        Some(crate::packet::TrackCodec::Hevc { .. })
    )
}

const AAC_FRAME: i64 = 1024;

fn sample_durations(packets: &[Packet], track: &TrackInfo, origin: i64) -> Vec<u32> {
    let timescale = track.codec.timescale();
    let audio = !track.codec.is_video();
    let mut out = Vec::with_capacity(packets.len());
    for (i, p) in packets.iter().enumerate() {
        let start = scale(p.pts - origin, timescale);
        let end = match packets.get(i + 1) {
            Some(n) => scale(n.pts - origin, timescale),
            None => scale(p.pts + p.duration - origin, timescale),
        };
        let mut d = (end - start).max(1);
        if audio && (d - AAC_FRAME).abs() <= 2 {
            d = AAC_FRAME;
        }
        out.push(d as u32);
    }
    out
}

pub fn write_clip(path: &Path, tracks: &[TrackInfo], packets: &[Vec<Packet>]) -> Result<WrittenFile> {
    let video = packets
        .first()
        .filter(|v| !v.is_empty())
        .ok_or(EngineError::BufferEmpty)?;
    let origin = video[0].pts;
    let end = video.last().map(|p| p.pts + p.duration).unwrap_or(origin);

    let lists: Vec<&[Packet]> = packets
        .iter()
        .enumerate()
        .map(|(i, list)| {
            if i == 0 {
                &list[..]
            } else {
                let from = list.partition_point(|p| p.pts + p.duration <= origin);
                let to = list.partition_point(|p| p.pts < end);
                &list[from..to.max(from)]
            }
        })
        .collect();

    let mut tables = vec![SampleTable::default(); tracks.len()];
    let mut edits = vec![Edit::default(); tracks.len()];
    for (i, info) in tracks.iter().enumerate() {
        let ts = info.codec.timescale();
        let durations = sample_durations(lists[i], info, origin);
        for (p, d) in lists[i].iter().zip(durations) {
            tables[i].push(p.data.len() as u32, d, info.codec.is_video() && p.keyframe);
        }
        if let Some(first) = lists[i].first() {
            let lead = first.pts - origin;
            edits[i] = Edit {
                empty: scale(lead.max(0), MOVIE_TIMESCALE) as u64,
                media_time: scale((-lead).max(0), ts),
                duration: scale(end - origin - lead.max(0), MOVIE_TIMESCALE).max(0) as u64,
            };
        }
    }

    let mut plan: Vec<(usize, usize, usize)> = Vec::new();
    let mut cursor = vec![0usize; lists.len()];
    let mut t = origin;
    while cursor.iter().zip(&lists).any(|(c, l)| *c < l.len()) {
        t += CHUNK_TICKS;
        for (i, list) in lists.iter().enumerate() {
            let from = cursor[i];
            let mut to = from;
            while to < list.len() && list[to].pts < t {
                to += 1;
            }
            if to > from {
                plan.push((i, from, to));
                cursor[i] = to;
            }
        }
    }

    let mut head = Vec::new();
    boxes::ftyp(&mut head, is_hevc(tracks));
    for (track, from, to) in &plan {
        tables[*track].chunks.push((0, (to - from) as u32));
    }
    let mut probe = Vec::new();
    boxes::moov(&mut probe, tracks, &tables, &edits, false);

    let payload: u64 = tables
        .iter()
        .flat_map(|t| t.sizes.iter())
        .map(|s| *s as u64)
        .sum();
    let mut offset = (head.len() + probe.len() + 16) as u64;
    let mut next_chunk = vec![0usize; lists.len()];
    for (track, from, to) in &plan {
        tables[*track].chunks[next_chunk[*track]].0 = offset;
        next_chunk[*track] += 1;
        offset += tables[*track].sizes[*from..*to]
            .iter()
            .map(|s| *s as u64)
            .sum::<u64>();
    }
    boxes::moov(&mut head, tracks, &tables, &edits, false);
    head.u32(1);
    head.bytes(b"mdat");
    head.u64(payload + 16);

    let partial = partial_path(path);
    let result = (|| -> std::io::Result<()> {
        let file = File::create(&partial)?;
        let mut out = BufWriter::with_capacity(1 << 20, file);
        out.write_all(&head)?;
        let mut scratch = Vec::new();
        for (track, from, to) in &plan {
            for p in &lists[*track][*from..*to] {
                out.write_all(p.data.read(&mut scratch)?)?;
            }
        }
        out.flush()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e.into());
    }
    std::fs::rename(&partial, path)?;
    Ok(WrittenFile {
        duration_ms: ((end - origin) / 10_000) as u64,
        bytes: payload + head.len() as u64,
    })
}

fn partial_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

pub struct RecordingWriter {
    file: File,
    path: PathBuf,
    tracks: Vec<TrackInfo>,
    tables: Vec<SampleTable>,
    next_time: Vec<u64>,
    first_pts: Vec<Option<i64>>,
    pending: Vec<Vec<Packet>>,
    origin: Option<i64>,
    position: u64,
    header_at: u64,
    sequence: u32,
    end_pts: i64,
}

impl RecordingWriter {
    pub fn create(path: &Path, tracks: &[TrackInfo]) -> Result<Self> {
        let mut file = File::create(path)?;
        let mut head = Vec::new();
        boxes::ftyp(&mut head, is_hevc(tracks));
        let header_at = head.len() as u64;
        head.u32(16);
        head.bytes(b"free");
        head.zeros(8);
        let empty = vec![SampleTable::default(); tracks.len()];
        let edits = vec![Edit::default(); tracks.len()];
        boxes::moov(&mut head, tracks, &empty, &edits, true);
        file.write_all(&head)?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            tracks: tracks.to_vec(),
            tables: empty,
            next_time: vec![0; tracks.len()],
            first_pts: vec![None; tracks.len()],
            pending: vec![Vec::new(); tracks.len()],
            origin: None,
            position: head.len() as u64,
            header_at,
            sequence: 0,
            end_pts: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bytes(&self) -> u64 {
        self.position
    }

    pub fn duration_ms(&self) -> u64 {
        match self.origin {
            Some(o) => ((self.end_pts - o).max(0) / 10_000) as u64,
            None => 0,
        }
    }

    pub fn push(&mut self, packet: Packet) -> Result<()> {
        let origin = match self.origin {
            Some(o) => o,
            None => {
                if packet.track != 0 || !packet.keyframe {
                    return Ok(());
                }
                self.origin = Some(packet.pts);
                packet.pts
            }
        };
        if packet.pts < origin {
            return Ok(());
        }
        if packet.track == 0 {
            let start = self.pending[0].first().map(|p| p.pts);
            if packet.keyframe && start.is_some_and(|s| packet.pts - s >= 2 * TICKS_PER_SEC) {
                self.flush_fragment()?;
            }
            self.end_pts = packet.pts + packet.duration;
        }
        self.pending[packet.track].push(packet);
        Ok(())
    }

    fn flush_fragment(&mut self) -> Result<()> {
        let origin = self.origin.unwrap_or(0);
        if self.pending.iter().all(|p| p.is_empty()) {
            return Ok(());
        }
        self.sequence += 1;
        let pending: Vec<Vec<Packet>> = self.pending.iter_mut().map(std::mem::take).collect();
        let durations: Vec<Vec<u32>> = pending
            .iter()
            .zip(&self.tracks)
            .map(|(list, t)| sample_durations(list, t, origin))
            .collect();

        let mut moof = Vec::new();
        let mut patches: Vec<(usize, usize)> = Vec::new();
        bx(&mut moof, b"moof", |b| {
            full(b, b"mfhd", 0, 0, |b| b.u32(self.sequence));
            for (i, list) in pending.iter().enumerate() {
                let Some(first) = list.first() else { continue };
                let ts = self.tracks[i].codec.timescale();
                if self.first_pts[i].is_none() {
                    self.first_pts[i] = Some(first.pts);
                }
                let offset = scale(self.first_pts[i].unwrap_or(first.pts) - origin, ts);
                let expected = offset + self.tables[i].total_duration as i64;
                let actual = scale(first.pts - origin, ts);
                if actual > expected + 2 {
                    self.tables[i].extend_last((actual - expected) as u32);
                }
                self.next_time[i] = actual.max(0) as u64;
                bx(b, b"traf", |b| {
                    full(b, b"tfhd", 0, 0x02_0000, |b| b.u32(i as u32 + 1));
                    full(b, b"tfdt", 1, 0, |b| b.u64(self.next_time[i]));
                    full(b, b"trun", 0, 0x701, |b| {
                        b.u32(list.len() as u32);
                        patches.push((i, b.len()));
                        b.i32(0);
                        for (p, d) in list.iter().zip(&durations[i]) {
                            b.u32(*d);
                            b.u32(p.data.len() as u32);
                            let sync = !self.tracks[i].codec.is_video() || p.keyframe;
                            b.u32(if sync { 0x0200_0000 } else { 0x0101_0000 });
                        }
                    });
                });
            }
        });

        let payload: usize = pending.iter().flatten().map(|p| p.data.len()).sum();
        let data_start = moof.len() + 16;
        let mut offset = data_start;
        for (i, at) in patches {
            moof[at..at + 4].copy_from_slice(&(offset as i32).to_be_bytes());
            let mut chunk_bytes = 0usize;
            for (p, d) in pending[i].iter().zip(&durations[i]) {
                let video = self.tracks[i].codec.is_video();
                self.tables[i].push(p.data.len() as u32, *d, video && p.keyframe);
                chunk_bytes += p.data.len();
            }
            self.tables[i]
                .chunks
                .push((self.position + offset as u64, pending[i].len() as u32));
            offset += chunk_bytes;
        }
        moof.u32(1);
        moof.bytes(b"mdat");
        moof.u64(payload as u64 + 16);

        let mut out = BufWriter::with_capacity(1 << 20, &mut self.file);
        out.write_all(&moof)?;
        let mut scratch = Vec::new();
        for list in &pending {
            for p in list {
                out.write_all(p.data.read(&mut scratch)?)?;
            }
        }
        out.flush()?;
        drop(out);
        self.position += (moof.len() + payload) as u64;
        Ok(())
    }

    pub fn finish(mut self) -> Result<WrittenFile> {
        self.flush_fragment()?;
        let Some(origin) = self.origin else {
            drop(self.file);
            let _ = std::fs::remove_file(&self.path);
            return Err(EngineError::other(
                "The recording was too short to contain any video.",
            ));
        };
        let total = scale(self.end_pts - origin, MOVIE_TIMESCALE) as u64;
        let edits: Vec<Edit> = self
            .first_pts
            .iter()
            .map(|first| match first {
                Some(f) => {
                    let empty = scale(f - origin, MOVIE_TIMESCALE).max(0) as u64;
                    Edit {
                        empty,
                        media_time: 0,
                        duration: total.saturating_sub(empty),
                    }
                }
                None => Edit::default(),
            })
            .collect();
        let mut tail = Vec::new();
        boxes::moov(&mut tail, &self.tracks, &self.tables, &edits, false);
        self.file.write_all(&tail)?;
        self.file.flush()?;
        let mut header = Vec::new();
        header.u32(1);
        header.bytes(b"mdat");
        header.u64(self.position - self.header_at);
        self.file.seek(SeekFrom::Start(self.header_at))?;
        self.file.write_all(&header)?;
        self.file.flush()?;
        Ok(WrittenFile {
            duration_ms: ((self.end_pts - origin) / 10_000) as u64,
            bytes: self.position + tail.len() as u64,
        })
    }
}
