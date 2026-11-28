use std::collections::VecDeque;

pub const RATE: i64 = 48_000;
const JITTER: i64 = RATE / 40;
const EXACT_JITTER: i64 = RATE / 500;
const MAX_BUFFERED: usize = RATE as usize * 4;

#[derive(Default)]
pub struct AudioTimeline {
    samples: VecDeque<[f32; 2]>,
    start: i64,
    primed: bool,
    exact: bool,
    pub repaired: u64,
}

impl AudioTimeline {
    pub fn set_exact(&mut self, exact: bool) {
        self.exact = exact;
    }

    fn end(&self) -> i64 {
        self.start + self.samples.len() as i64
    }

    pub fn write(&mut self, at: Option<i64>, frames: impl ExactSizeIterator<Item = [f32; 2]>) {
        let count = frames.len();
        if count == 0 {
            return;
        }
        let mut skip = 0usize;
        match at {
            Some(at) if !self.primed => {
                self.samples.clear();
                self.start = at.max(self.start);
                skip = (self.start - at).clamp(0, count as i64) as usize;
                self.primed = true;
            }
            Some(at) => {
                let gap = at - self.end();
                let jitter = if self.exact { EXACT_JITTER } else { JITTER };
                if gap > jitter {
                    self.repaired += gap as u64;
                    let fill = (gap as usize).min(MAX_BUFFERED);
                    self.samples.extend(std::iter::repeat_n([0.0; 2], fill));
                    if fill < gap as usize {
                        self.start += gap - fill as i64;
                    }
                } else if gap < -jitter {
                    skip = ((-gap) as usize).min(count);
                    self.repaired += skip as u64;
                }
            }
            None => {}
        }
        self.samples.extend(frames.skip(skip));
        if self.samples.len() > MAX_BUFFERED {
            let extra = self.samples.len() - MAX_BUFFERED;
            self.samples.drain(..extra);
            self.start += extra as i64;
        }
    }

    pub fn mix_into(&mut self, at: i64, gain: f32, out: &mut [[f32; 2]]) -> f32 {
        let mut peak = 0f32;
        if at >= self.start {
            let drop = ((at - self.start) as usize).min(self.samples.len());
            self.samples.drain(..drop);
            self.start += drop as i64;
        }
        if self.samples.is_empty() {
            self.start = self.start.max(at);
        }
        let lead = (self.start - at).max(0) as usize;
        if lead < out.len() {
            let n = (out.len() - lead).min(self.samples.len());
            for (dst, src) in out[lead..lead + n].iter_mut().zip(self.samples.drain(..n)) {
                let (l, r) = (src[0] * gain, src[1] * gain);
                dst[0] += l;
                dst[1] += r;
                peak = peak.max(l.abs()).max(r.abs());
            }
            self.start += n as i64;
        }
        if self.samples.is_empty() {
            self.start = self.start.max(at + out.len() as i64);
        }
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(from: i64, n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| [(from + i as i64) as f32; 2]).collect()
    }

    #[test]
    fn contiguous_packets_ignore_timestamp_jitter() {
        let mut t = AudioTimeline::default();
        t.write(Some(0), ramp(0, 480).into_iter());
        t.write(Some(483), ramp(480, 480).into_iter());
        let mut out = vec![[0.0; 2]; 960];
        t.mix_into(0, 1.0, &mut out);
        for (i, s) in out.iter().enumerate() {
            assert_eq!(s[0], i as f32);
        }
    }

    #[test]
    fn a_lost_packet_of_an_exact_stream_leaves_its_place_empty() {
        let mut t = AudioTimeline::default();
        t.set_exact(true);
        t.write(Some(0), ramp(1, 480).into_iter());
        t.write(Some(960), ramp(961, 480).into_iter());
        let mut out = vec![[0.0; 2]; 1440];
        t.mix_into(0, 1.0, &mut out);
        assert_eq!((out[479][0], out[480][0], out[959][0], out[960][0]), (480.0, 0.0, 0.0, 961.0));
        assert_eq!(t.repaired, 480);
    }

    #[test]
    fn silence_fills_real_gaps() {
        let mut t = AudioTimeline::default();
        t.write(Some(0), ramp(1, 480).into_iter());
        t.write(Some(9600), ramp(1, 480).into_iter());
        let mut out = vec![[0.0; 2]; 10_080];
        t.mix_into(0, 1.0, &mut out);
        assert_eq!(out[479][0], 480.0);
        assert_eq!(out[480][0], 0.0);
        assert_eq!(out[9599][0], 0.0);
        assert_eq!(out[9600][0], 1.0);
    }

    #[test]
    fn reading_past_the_end_yields_silence_and_late_data_is_skipped() {
        let mut t = AudioTimeline::default();
        t.write(Some(0), ramp(0, 480).into_iter());
        let mut out = vec![[0.0; 2]; 4800];
        t.mix_into(0, 1.0, &mut out);
        assert_eq!(out[480][0], 0.0);
        t.write(Some(2400), ramp(2400, 4000).into_iter());
        let mut out = vec![[0.0; 2]; 1024];
        t.mix_into(4800, 1.0, &mut out);
        assert_eq!(out[0][0], 4800.0);
    }

    #[test]
    fn first_packet_in_the_future_lands_at_its_own_time() {
        let mut t = AudioTimeline::default();
        t.write(Some(1000), ramp(1000, 1000).into_iter());
        let mut out = vec![[0.0; 2]; 1024];
        t.mix_into(0, 1.0, &mut out);
        assert_eq!(out[999][0], 0.0);
        assert_eq!(out[1000][0], 1000.0);
    }
}
