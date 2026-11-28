use bytes::{BufMut, BytesMut};
use memchr::memmem::Finder;
use std::sync::LazyLock;

pub fn annexb_units(data: &[u8]) -> AnnexB<'_> {
    let start = find_start_code(data, 0).map(|(_, end)| end);
    AnnexB { data, pos: start }
}

pub struct AnnexB<'a> {
    data: &'a [u8],
    pos: Option<usize>,
}

impl<'a> Iterator for AnnexB<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let start = self.pos?;
        let (end, next) = match find_start_code(self.data, start) {
            Some((code_start, code_end)) => (code_start, Some(code_end)),
            None => (self.data.len(), None),
        };
        self.pos = next;
        let mut unit = &self.data[start..end];
        while unit.last() == Some(&0) {
            unit = &unit[..unit.len() - 1];
        }
        Some(unit)
    }
}

fn find_start_code(data: &[u8], from: usize) -> Option<(usize, usize)> {
    static CODE: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(&[0, 0, 1]));
    let i = from + CODE.find(&data[from..])?;
    let begin = if i > from && data[i - 1] == 0 { i - 1 } else { i };
    Some((begin, i + 3))
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ParameterSets {
    pub vps: Vec<u8>,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NalCodec {
    H264,
    Hevc,
}

impl NalCodec {
    fn classify(self, nal: &[u8]) -> Kind {
        let Some(&b) = nal.first() else {
            return Kind::Skip;
        };
        match self {
            NalCodec::H264 => match b & 0x1F {
                5 => Kind::Key,
                7 => Kind::Sps,
                8 => Kind::Pps,
                9 | 12 => Kind::Skip,
                _ => Kind::Keep,
            },
            NalCodec::Hevc => match (b >> 1) & 0x3F {
                16..=21 => Kind::Key,
                32 => Kind::Vps,
                33 => Kind::Sps,
                34 => Kind::Pps,
                35 | 38 => Kind::Skip,
                _ => Kind::Keep,
            },
        }
    }
}

enum Kind {
    Key,
    Keep,
    Vps,
    Sps,
    Pps,
    Skip,
}

pub fn to_length_prefixed(
    codec: NalCodec,
    annexb: &[u8],
    out: &mut BytesMut,
    sets: &mut ParameterSets,
) -> bool {
    let mut key = false;
    out.reserve(annexb.len() + 16);
    for nal in annexb_units(annexb) {
        match codec.classify(nal) {
            Kind::Skip => continue,
            Kind::Vps => {
                set(&mut sets.vps, nal);
                continue;
            }
            Kind::Sps => {
                set(&mut sets.sps, nal);
                continue;
            }
            Kind::Pps => {
                set(&mut sets.pps, nal);
                continue;
            }
            Kind::Key => key = true,
            Kind::Keep => {}
        }
        out.put_u32(nal.len() as u32);
        out.extend_from_slice(nal);
    }
    key
}

fn set(dst: &mut Vec<u8>, nal: &[u8]) {
    if dst.as_slice() != nal {
        dst.clear();
        dst.extend_from_slice(nal);
    }
}

pub fn avcc(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let profile = sps.get(1).copied().unwrap_or(100);
    let mut v = vec![
        1,
        profile,
        sps.get(2).copied().unwrap_or(0),
        sps.get(3).copied().unwrap_or(40),
        0xFF,
        0xE1,
    ];
    v.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    v.extend_from_slice(sps);
    v.push(1);
    v.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    v.extend_from_slice(pps);
    if matches!(profile, 100 | 110 | 122 | 144) {
        v.extend_from_slice(&[0xFC | 1, 0xF8, 0xF8, 0]);
    }
    v
}

pub fn hvcc(vps: &[u8], sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let rbsp = unescape(sps);
    let mut ptl = [0u8; 12];
    if rbsp.len() >= 15 {
        ptl.copy_from_slice(&rbsp[3..15]);
    }
    let mut v = vec![1];
    v.extend_from_slice(&ptl[..12]);
    v.extend_from_slice(&[0xF0, 0x00]);
    v.push(0xFC);
    v.push(0xFC | 1);
    v.push(0xF8);
    v.push(0xF8);
    v.extend_from_slice(&[0, 0]);
    v.push((1 << 3) | (1 << 2) | 3);
    v.push(3);
    for (kind, nal) in [(32u8, vps), (33, sps), (34, pps)] {
        v.push(0x80 | kind);
        v.extend_from_slice(&1u16.to_be_bytes());
        v.extend_from_slice(&(nal.len() as u16).to_be_bytes());
        v.extend_from_slice(nal);
    }
    v
}

fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_codes_are_found_wherever_they_are() {
        let units = |d: &'static [u8]| annexb_units(d).map(<[u8]>::to_vec).collect::<Vec<_>>();
        assert_eq!(units(&[0, 0, 0, 1, 7, 8, 0, 0, 1, 9]), [vec![7, 8], vec![9]]);
        assert_eq!(units(&[0, 0, 1, 5, 0, 0, 3, 1, 0, 0, 0, 1, 6, 0, 0]), [vec![5, 0, 0, 3, 1], vec![6]]);
        assert!(units(&[1, 2, 3]).is_empty());
        assert!(units(&[0, 0]).is_empty());
    }

    #[test]
    fn splits_three_and_four_byte_start_codes() {
        let data = [
            0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9, 9, 9,
        ];
        let units: Vec<_> = annexb_units(&data).collect();
        assert_eq!(units, vec![&[0x67, 1, 2][..], &[0x68, 3], &[0x65, 9, 9, 9]]);
    }

    #[test]
    fn converts_and_collects_parameter_sets() {
        let data = [
            0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 100, 0, 40, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65,
            9, 8,
        ];
        let mut out = BytesMut::new();
        let mut sets = ParameterSets::default();
        assert!(to_length_prefixed(
            NalCodec::H264,
            &data,
            &mut out,
            &mut sets
        ));
        assert_eq!(out, vec![0, 0, 0, 3, 0x65, 9, 8]);
        assert_eq!(sets.sps, vec![0x67, 100, 0, 40]);
        assert_eq!(sets.pps, vec![0x68, 3]);
    }

    #[test]
    fn does_not_split_inside_payload() {
        let data = [0, 0, 1, 0x41, 5, 0, 0, 3, 1, 7, 0, 0, 1, 0x41, 6];
        let units: Vec<_> = annexb_units(&data).collect();
        assert_eq!(units, vec![&[0x41, 5, 0, 0, 3, 1, 7][..], &[0x41, 6]]);
    }
}
