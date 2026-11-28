use crate::clock::TICKS_PER_SEC;
use crate::error::Result;
use crate::packet::{DiskSegment, Packet, Payload};
use bytes::Bytes;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SEGMENT_BYTES: u64 = 16 * 1024 * 1024;
const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
const FILE_ATTRIBUTE_NOT_CONTENT_INDEXED: u32 = 0x2000;
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
const PACKET_OVERHEAD: usize = 96;

#[derive(Default)]
struct TrackRing {
    base: u64,
    packets: VecDeque<Packet>,
    spool_next: u64,
}

struct Inner {
    tracks: Vec<TrackRing>,
    gops: VecDeque<(u64, i64)>,
    bytes: usize,
    memory_bytes: usize,
    max_ticks: i64,
    max_bytes: usize,
}

pub struct ReplayRing {
    inner: Mutex<Inner>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RingInfo {
    pub seconds: f64,
    pub bytes: usize,
    pub memory_bytes: usize,
}

impl ReplayRing {
    pub fn new(track_count: usize, max_seconds: u32, max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                tracks: (0..track_count).map(|_| TrackRing::default()).collect(),
                gops: VecDeque::new(),
                bytes: 0,
                memory_bytes: 0,
                max_ticks: max_seconds as i64 * TICKS_PER_SEC,
                max_bytes: max_bytes.max(8 * 1024 * 1024),
            }),
        }
    }

    pub fn set_limits(&self, max_seconds: u32, max_bytes: usize) {
        let mut g = self.inner.lock();
        g.max_ticks = max_seconds as i64 * TICKS_PER_SEC;
        g.max_bytes = max_bytes.max(8 * 1024 * 1024);
        g.evict();
    }

    pub fn push(&self, packet: Packet) {
        let mut g = self.inner.lock();
        let track = packet.track;
        if track >= g.tracks.len() {
            return;
        }
        if track == 0 {
            if packet.keyframe {
                let seq = g.tracks[0].base + g.tracks[0].packets.len() as u64;
                g.gops.push_back((seq, packet.pts));
            } else if g.gops.is_empty() {
                return;
            }
        }
        let len = packet.data.len();
        g.bytes += len;
        g.memory_bytes += len + PACKET_OVERHEAD;
        g.tracks[track].packets.push_back(packet);
        if track == 0 {
            g.evict();
        }
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock();
        for t in &mut g.tracks {
            t.base += t.packets.len() as u64;
            t.spool_next = t.base;
            t.packets.clear();
        }
        g.gops.clear();
        g.bytes = 0;
        g.memory_bytes = 0;
    }

    pub fn info(&self) -> RingInfo {
        let g = self.inner.lock();
        let seconds = match (g.tracks[0].packets.front(), g.tracks[0].packets.back()) {
            (Some(a), Some(b)) => (b.pts + b.duration - a.pts) as f64 / TICKS_PER_SEC as f64,
            _ => 0.0,
        };
        RingInfo {
            seconds,
            bytes: g.bytes,
            memory_bytes: g.memory_bytes,
        }
    }

    pub fn snapshot(&self, seconds: u32, after: Option<i64>) -> Option<Vec<Vec<Packet>>> {
        let g = self.inner.lock();
        let video = &g.tracks[0];
        let end = g.end()?;
        let want = end - seconds as i64 * TICKS_PER_SEC;
        let (seq, start_pts) = match after.filter(|a| *a > want) {
            Some(after) if after >= end => return None,
            Some(after) => g.keyframe_after(after)?,
            None => g.keyframe_before(want)?,
        };
        let skip = (seq - video.base) as usize;
        let mut out = Vec::with_capacity(g.tracks.len());
        out.push(video.packets.iter().skip(skip).cloned().collect());
        for t in &g.tracks[1..] {
            out.push(
                t.packets
                    .iter()
                    .filter(|p| p.pts + p.duration > start_pts)
                    .cloned()
                    .collect(),
            );
        }
        Some(out)
    }

    pub fn seconds_since(&self, after: Option<i64>) -> f64 {
        let g = self.inner.lock();
        let (Some(end), Some(first)) = (g.end(), g.tracks[0].packets.front()) else {
            return 0.0;
        };
        let start = after.map_or(first.pts, |a| a.max(first.pts));
        (end - start).max(0) as f64 / TICKS_PER_SEC as f64
    }

    pub fn forget_before(&self, after: i64) {
        let mut g = self.inner.lock();
        let Some((start, _)) = g.keyframe_after(after) else {
            return;
        };
        while g.gops.len() >= 2 && g.gops[1].0 <= start {
            g.drop_oldest();
        }
        g.drop_early_audio();
    }

    fn take_spool_batch(&self, keep_ticks: i64) -> Vec<(usize, u64, Bytes)> {
        let mut g = self.inner.lock();
        let Some(newest) = g.tracks[0].packets.back().map(|p| p.pts) else {
            return Vec::new();
        };
        let mut batch = Vec::new();
        for (index, t) in g.tracks.iter_mut().enumerate() {
            let start = t.spool_next.max(t.base);
            let mut seq = start;
            for p in t.packets.iter().skip((start - t.base) as usize) {
                if p.pts > newest - keep_ticks {
                    break;
                }
                if let Payload::Memory(b) = &p.data {
                    batch.push((index, seq, b.clone()));
                }
                seq += 1;
            }
            t.spool_next = seq;
        }
        batch
    }

    fn replace_payload(&self, track: usize, seq: u64, payload: Payload) {
        let mut g = self.inner.lock();
        let t = &mut g.tracks[track];
        if seq < t.base {
            return;
        }
        let index = (seq - t.base) as usize;
        if let Some(p) = t.packets.get_mut(index) {
            let len = p.data.len();
            p.data = payload;
            g.memory_bytes = g.memory_bytes.saturating_sub(len);
        }
    }
}

const KEYFRAME_SLACK: i64 = TICKS_PER_SEC * 3 / 20;

impl Inner {
    fn end(&self) -> Option<i64> {
        self.tracks[0].packets.back().map(|p| p.pts + p.duration)
    }

    fn keyframe_before(&self, pts: i64) -> Option<(u64, i64)> {
        self.gops
            .iter()
            .rev()
            .find(|(_, p)| *p <= pts)
            .or_else(|| self.gops.front())
            .copied()
    }

    fn keyframe_after(&self, pts: i64) -> Option<(u64, i64)> {
        self.gops
            .iter()
            .find(|(_, p)| *p >= pts && *p - pts <= KEYFRAME_SLACK)
            .copied()
            .or_else(|| self.keyframe_before(pts))
    }

    fn evict(&mut self) {
        let Some(newest_end) = self.end() else {
            return;
        };
        while self.gops.len() >= 2 {
            let still_covered = self.gops[1].1 <= newest_end - self.max_ticks;
            if !still_covered && self.bytes <= self.max_bytes {
                break;
            }
            self.drop_oldest();
        }
        self.drop_early_audio();
    }

    fn drop_oldest(&mut self) {
        self.gops.pop_front();
        let next = self.gops[0].0;
        while self.tracks[0].base < next {
            self.pop(0);
        }
    }

    fn drop_early_audio(&mut self) {
        let Some(start) = self.tracks[0].packets.front().map(|p| p.pts) else {
            return;
        };
        for index in 1..self.tracks.len() {
            while self.tracks[index]
                .packets
                .front()
                .is_some_and(|p| p.pts + p.duration <= start)
            {
                self.pop(index);
            }
        }
    }

    fn pop(&mut self, index: usize) {
        if let Some(p) = self.tracks[index].packets.pop_front() {
            self.tracks[index].base += 1;
            let len = p.data.len();
            self.bytes = self.bytes.saturating_sub(len);
            let mem = match p.data {
                Payload::Memory(_) => len + PACKET_OVERHEAD,
                Payload::Disk { .. } => PACKET_OVERHEAD,
            };
            self.memory_bytes = self.memory_bytes.saturating_sub(mem);
        }
    }
}

const SPOOL_EVERY: Duration = Duration::from_millis(500);
const SPOOL_KEEP: i64 = TICKS_PER_SEC / 2;

pub struct Spooler {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Spooler {
    pub fn start(ring: Arc<ReplayRing>, dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        remove_stale_segments(dir);
        let dir = dir.to_path_buf();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("replay-spooler".into())
            .spawn(move || {
                let mut writer = SegmentWriter::new(dir);
                while !flag.load(Ordering::Relaxed) {
                    std::thread::park_timeout(SPOOL_EVERY);
                    if flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let batch = ring.take_spool_batch(SPOOL_KEEP);
                    if batch.is_empty() {
                        continue;
                    }
                    if let Err(e) = writer.write(&ring, &batch) {
                        log::warn!("replay spool failed, keeping packets in memory: {e}");
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Spooler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

struct SegmentWriter {
    dir: PathBuf,
    current: Option<(Arc<DiskSegment>, u64)>,
    counter: u64,
    scratch: Vec<u8>,
}

impl SegmentWriter {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            current: None,
            counter: 0,
            scratch: Vec::new(),
        }
    }

    fn write(&mut self, ring: &ReplayRing, batch: &[(usize, u64, Bytes)]) -> std::io::Result<()> {
        if self.current.as_ref().map_or(true, |(_, n)| *n >= SEGMENT_BYTES) {
            let path = self
                .dir
                .join(format!("seg-{}-{:06}.hsb", std::process::id(), self.counter));
            self.counter += 1;
            let file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .read(true)
                .write(true)
                .attributes(FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(&path)?;
            self.current = Some((Arc::new(DiskSegment { file, path }), 0));
        }
        let Some((segment, length)) = self.current.as_mut() else {
            return Ok(());
        };
        self.scratch.clear();
        for (_, _, bytes) in batch {
            self.scratch.extend_from_slice(bytes);
        }
        let mut written = 0usize;
        while written < self.scratch.len() {
            written += segment
                .file
                .seek_write(&self.scratch[written..], *length + written as u64)?;
        }
        let mut offset = *length;
        for (track, seq, bytes) in batch {
            ring.replace_payload(
                *track,
                *seq,
                Payload::Disk {
                    segment: segment.clone(),
                    offset,
                    len: bytes.len() as u32,
                },
            );
            offset += bytes.len() as u64;
        }
        *length = offset;
        Ok(())
    }
}

pub fn remove_stale_segments(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let own = format!("seg-{}-", std::process::id());
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = entry.file_name().to_string_lossy().starts_with(&own);
        if !ours && path.extension().is_some_and(|e| e == "hsb") {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: i64 = TICKS_PER_SEC / 60;

    fn video(n: i64) -> Packet {
        Packet {
            track: 0,
            pts: n * FRAME,
            duration: FRAME,
            keyframe: n % 60 == 0,
            data: Payload::Memory(Bytes::from(vec![n as u8; 1000])),
        }
    }

    fn audio(n: i64) -> Packet {
        let d = 1024 * TICKS_PER_SEC / 48_000;
        Packet {
            track: 1,
            pts: n * d,
            duration: d,
            keyframe: true,
            data: Payload::Memory(Bytes::from(vec![7; 300])),
        }
    }

    fn fill(ring: &ReplayRing, seconds: i64) {
        let mut a = 0;
        for n in 0..seconds * 60 {
            ring.push(video(n));
            while a * 1024 * 60 < n * 48_000 {
                ring.push(audio(a));
                a += 1;
            }
        }
    }

    #[test]
    fn keeps_only_the_configured_duration() {
        let ring = ReplayRing::new(2, 15, usize::MAX);
        fill(&ring, 120);
        let info = ring.info();
        assert!(info.seconds >= 15.0 && info.seconds <= 16.1, "{info:?}");
    }

    #[test]
    fn respects_the_byte_cap() {
        let ring = ReplayRing::new(2, 1000, 8 * 1024 * 1024);
        fill(&ring, 600);
        let info = ring.info();
        assert!(info.bytes <= 8 * 1024 * 1024 + 60 * 1000 + 20_000, "{info:?}");
    }

    #[test]
    fn snapshot_starts_on_a_keyframe_and_covers_the_request() {
        let ring = ReplayRing::new(2, 60, usize::MAX);
        fill(&ring, 90);
        let snap = ring.snapshot(30, None).unwrap();
        assert!(snap[0][0].keyframe);
        let first = snap[0][0].pts;
        let last = snap[0].last().unwrap();
        let secs = (last.pts + last.duration - first) as f64 / TICKS_PER_SEC as f64;
        assert!((30.0..=31.1).contains(&secs), "{secs}");
        assert!(snap[1][0].pts + snap[1][0].duration > first);
    }

    #[test]
    fn short_buffer_returns_everything_it_has() {
        let ring = ReplayRing::new(2, 60, usize::MAX);
        fill(&ring, 5);
        let snap = ring.snapshot(60, None).unwrap();
        assert_eq!(snap[0].len(), 300);
    }

    fn fill_with_key(ring: &ReplayRing, seconds: i64, key: i64) {
        for n in 0..seconds * 60 {
            let mut p = video(n);
            p.keyframe |= n == key;
            ring.push(p);
        }
    }

    #[test]
    fn a_snapshot_can_start_where_the_last_one_ended() {
        let ring = ReplayRing::new(1, 60, usize::MAX);
        fill_with_key(&ring, 26, 1235);
        let after = 1234 * FRAME + 1000;
        let snap = ring.snapshot(30, Some(after)).unwrap();
        assert_eq!(snap[0][0].pts, 1235 * FRAME);
        assert!((ring.seconds_since(Some(after)) - (26.0 * 60.0 - 1234.0) / 60.0).abs() < 0.02);
        let snap = ring.snapshot(3, Some(after)).unwrap();
        assert!(snap[0][0].pts > 1235 * FRAME);
        assert!(ring.snapshot(30, Some(26 * TICKS_PER_SEC + 1)).is_none());
        assert_eq!(ring.seconds_since(Some(27 * TICKS_PER_SEC)), 0.0);
    }

    #[test]
    fn footage_is_repeated_rather_than_lost_when_the_keyframe_never_came() {
        let ring = ReplayRing::new(1, 60, usize::MAX);
        fill_with_key(&ring, 26, -1);
        let after = 1234 * FRAME;
        let snap = ring.snapshot(30, Some(after)).unwrap();
        assert_eq!(snap[0][0].pts, 1200 * FRAME);
    }

    #[test]
    fn saved_footage_is_let_go() {
        let ring = ReplayRing::new(2, 60, usize::MAX);
        fill(&ring, 40);
        let before = ring.info().bytes;
        ring.forget_before(30 * TICKS_PER_SEC + FRAME / 2);
        let info = ring.info();
        assert!(info.bytes * 3 < before && info.seconds < 10.1, "{info:?}");
        let snap = ring.snapshot(60, Some(30 * TICKS_PER_SEC + FRAME / 2)).unwrap();
        assert_eq!(snap[0][0].pts, 1800 * FRAME);
        assert!(snap[1][0].pts + snap[1][0].duration > snap[0][0].pts);
        ring.forget_before(i64::MAX / 2);
        assert!(ring.info().seconds > 0.9);
    }

    #[test]
    fn drops_frames_before_the_first_keyframe() {
        let ring = ReplayRing::new(1, 60, usize::MAX);
        ring.push(video(5));
        assert!(ring.snapshot(10, None).is_none());
    }

    #[test]
    fn spooled_packets_read_back_and_files_are_removed() {
        let dir = std::env::temp_dir().join(format!("hindsight-ring-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ring = ReplayRing::new(2, 15, usize::MAX);
        fill(&ring, 20);
        let mut writer = SegmentWriter::new(dir.clone());
        let batch = ring.take_spool_batch(2 * TICKS_PER_SEC);
        writer.write(&ring, &batch).unwrap();
        assert!(ring.info().memory_bytes < ring.info().bytes);
        let snap = ring.snapshot(10, None).unwrap();
        let mut scratch = Vec::new();
        for p in &snap[0] {
            let n = p.pts / FRAME;
            assert_eq!(p.data.read(&mut scratch).unwrap(), &vec![n as u8; 1000][..]);
        }
        drop(snap);
        drop(writer);
        ring.clear();
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
