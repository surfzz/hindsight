use windows::Win32::Storage::Compression::{
    CloseCompressor, CloseDecompressor, Compress, CreateCompressor, CreateDecompressor, Decompress,
    COMPRESSOR_HANDLE, COMPRESS_ALGORITHM_LZMS, DECOMPRESSOR_HANDLE,
};

pub const MAGIC: &[u8; 8] = b"HSPACK01";
pub const END: &[u8; 8] = b"HSPKEND1";
pub const CHUNK: usize = 8 << 20;

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub crc: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Chunk {
    pub packed: u32,
    pub raw: u32,
}

#[derive(Debug, Clone)]
pub struct Index {
    pub entries: Vec<Entry>,
    pub chunks: Vec<Chunk>,
    pub data: usize,
}

impl Index {
    pub fn total(&self) -> u64 {
        self.entries.iter().map(|e| e.size).sum()
    }
}

pub struct Crc(u32);

impl Default for Crc {
    fn default() -> Self {
        Self(0xFFFF_FFFF)
    }
}

impl Crc {
    pub fn update(&mut self, bytes: &[u8]) {
        let table = table();
        let mut c = self.0;
        for b in bytes {
            c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        self.0 = c;
    }

    pub fn finish(&self) -> u32 {
        self.0 ^ 0xFFFF_FFFF
    }
}

fn table() -> &'static [u32; 256] {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        t
    })
}

pub fn compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut h = COMPRESSOR_HANDLE::default();
        CreateCompressor(COMPRESS_ALGORITHM_LZMS, None, &mut h).map_err(|e| e.to_string())?;
        let mut out = vec![0u8; raw.len() + raw.len() / 8 + (1 << 16)];
        let mut size = 0usize;
        let r = Compress(
            h,
            Some(raw.as_ptr() as _),
            raw.len(),
            Some(out.as_mut_ptr() as _),
            out.len(),
            &mut size,
        );
        let _ = CloseCompressor(h);
        r.map_err(|e| e.to_string())?;
        out.truncate(size);
        Ok(out)
    }
}

pub struct Decompressor(DECOMPRESSOR_HANDLE);

impl Decompressor {
    pub fn new() -> Result<Self, String> {
        let mut h = DECOMPRESSOR_HANDLE::default();
        unsafe { CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut h) }.map_err(|e| e.to_string())?;
        Ok(Self(h))
    }

    pub fn run(&self, packed: &[u8], raw_len: usize) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; raw_len];
        let mut size = 0usize;
        unsafe {
            Decompress(
                self.0,
                Some(packed.as_ptr() as _),
                packed.len(),
                Some(out.as_mut_ptr() as _),
                out.len(),
                Some(&mut size),
            )
        }
        .map_err(|e| e.to_string())?;
        if size != raw_len {
            return Err("size mismatch".into());
        }
        Ok(out)
    }
}

impl Drop for Decompressor {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseDecompressor(self.0);
        }
    }
}

pub fn write_header(entries: &[Entry], chunks: &[Chunk]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        out.extend_from_slice(&(e.path.len() as u16).to_le_bytes());
        out.extend_from_slice(e.path.as_bytes());
        out.extend_from_slice(&e.size.to_le_bytes());
        out.extend_from_slice(&e.crc.to_le_bytes());
    }
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for c in chunks {
        out.extend_from_slice(&c.packed.to_le_bytes());
        out.extend_from_slice(&c.raw.to_le_bytes());
    }
    out
}

pub fn trailer(offset: u64) -> Vec<u8> {
    let mut out = offset.to_le_bytes().to_vec();
    out.extend_from_slice(END);
    out
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

pub fn locate(file: &[u8]) -> Option<usize> {
    let n = file.len();
    if n < 16 || &file[n - 8..] != END {
        return None;
    }
    let offset = u64::from_le_bytes(file[n - 16..n - 8].try_into().ok()?) as usize;
    (offset < n - 16).then_some(offset)
}

pub fn read_index(payload: &[u8]) -> Option<Index> {
    let mut r = Reader { bytes: payload, at: 0 };
    if r.take(8)? != MAGIC {
        return None;
    }
    let count = r.u32()? as usize;
    let mut entries = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let len = r.u16()? as usize;
        let path = std::str::from_utf8(r.take(len)?).ok()?.to_string();
        let size = r.u64()?;
        let crc = r.u32()?;
        if !safe_path(&path) {
            return None;
        }
        entries.push(Entry { path, size, crc });
    }
    let count = r.u32()? as usize;
    let mut chunks = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let packed = r.u32()?;
        let raw = r.u32()?;
        chunks.push(Chunk { packed, raw });
    }
    let raw: u64 = chunks.iter().map(|c| c.raw as u64).sum();
    let packed: usize = chunks.iter().map(|c| c.packed as usize).sum();
    let total: u64 = entries.iter().map(|e| e.size).sum();
    if raw != total || r.at.checked_add(packed)? > payload.len() {
        return None;
    }
    Some(Index {
        entries,
        chunks,
        data: r.at,
    })
}

pub fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(':')
        && path.split(['/', '\\']).all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_standard() {
        let mut c = Crc::default();
        c.update(b"123456789");
        assert_eq!(c.finish(), 0xCBF4_3926);
    }

    #[test]
    fn compression_round_trips() {
        let raw: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8 ^ (i / 7000) as u8).collect();
        let packed = compress(&raw).unwrap();
        assert!(packed.len() < raw.len());
        assert_eq!(Decompressor::new().unwrap().run(&packed, raw.len()).unwrap(), raw);
    }

    #[test]
    fn headers_round_trip_and_reject_escapes() {
        let entries = vec![
            Entry { path: "a.exe".into(), size: 3, crc: 1 },
            Entry { path: "ffmpeg/b.txt".into(), size: 2, crc: 2 },
        ];
        let chunks = vec![Chunk { packed: 4, raw: 5 }];
        let mut bytes = write_header(&entries, &chunks);
        bytes.extend_from_slice(&[0; 4]);
        let index = read_index(&bytes).unwrap();
        assert_eq!(index.entries.len(), 2);
        assert_eq!(index.total(), 5);
        for bad in ["../x", "/x", "C:x", "a//b", "a/./b", ""] {
            assert!(!safe_path(bad), "{bad}");
        }
        let evil = write_header(&[Entry { path: "../x".into(), size: 1, crc: 0 }], &[Chunk { packed: 0, raw: 1 }]);
        assert!(read_index(&evil).is_none());
    }

    #[test]
    fn the_trailer_points_at_the_payload() {
        let mut file = vec![7u8; 100];
        file.extend_from_slice(b"payload");
        file.extend_from_slice(&trailer(100));
        assert_eq!(locate(&file), Some(100));
        assert_eq!(locate(&file[..file.len() - 1]), None);
    }
}
