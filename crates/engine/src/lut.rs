//! Colour looks from LUT files (3D lookup tables), the colour sets people share for games and
//! videos. A file is read once when the user imports it and turned into one plain table that
//! everything uses: the capture shader on the GPU, the editor's preview and FFmpeg's export.
//! Using the same table and the same (trilinear) blending everywhere keeps the three alike.
//!
//! `.cube` (3D and 1D) and `.3dl` are read here. The other kinds FFmpeg's `lut3d` reads (`.dat`,
//! `.m3d`, `.csp`) are read by running FFmpeg once over a grid of colours. Files are told apart by
//! what is in them, so a file named `.lut` works when its contents are one of these.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Files larger than this are not read. A 65-point `.cube` is about 7 MB.
pub const MAX_FILE_BYTES: u64 = 64 << 20;
/// Tables with more points than this on a side are refused.
pub const MAX_POINTS: usize = 256;
/// Tables with more points than this are made smaller when imported. 65 is the largest size in
/// common use and is 2 MB on the GPU.
pub const KEEP_POINTS: usize = 65;
/// Files FFmpeg reads for us, and 1D curves, are sampled at this many points.
pub const SAMPLED_POINTS: usize = 33;

/// A 3D table of colours. `data[r + g * size + b * size * size]`, red changing fastest as in a
/// `.cube` file. Inputs and outputs run from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub size: usize,
    pub data: Vec<[f32; 3]>,
}

/// What an imported file held.
#[derive(Clone, Debug)]
pub struct Imported {
    pub table: Table,
    /// The `TITLE` the file gives itself, if any.
    pub title: Option<String>,
    /// "cube", "3dl", "dat", "m3d" or "csp".
    pub format: &'static str,
    /// The number of points on a side in the file itself (for a 1D file, its length).
    pub points: usize,
}

impl Table {
    /// The table that changes nothing.
    pub fn identity(size: usize) -> Self {
        let size = size.max(2);
        let k = 1.0 / (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push([r as f32 * k, g as f32 * k, b as f32 * k]);
                }
            }
        }
        Self { size, data }
    }

    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[r + g * self.size + b * self.size * self.size]
    }

    /// The colour `rgb` (0 to 1) becomes, blended from the eight nearest points the way the GPU,
    /// the preview and the export all do it.
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let top = (n - 1) as f32;
        let mut lo = [0usize; 3];
        let mut f = [0f32; 3];
        for i in 0..3 {
            let x = rgb[i].clamp(0.0, 1.0) * top;
            let l = (x.floor() as usize).min(n - 2);
            lo[i] = l;
            f[i] = x - l as f32;
        }
        let mut out = [0f32; 3];
        for (corner, w) in (0..8).map(|c| {
            let pick = [c & 1, (c >> 1) & 1, (c >> 2) & 1];
            let w: f32 = (0..3).map(|i| if pick[i] == 1 { f[i] } else { 1.0 - f[i] }).product();
            (pick, w)
        }) {
            if w == 0.0 {
                continue;
            }
            let v = self.at(lo[0] + corner[0], lo[1] + corner[1], lo[2] + corner[2]);
            for i in 0..3 {
                out[i] += v[i] * w;
            }
        }
        out
    }

    /// The same look with `size` points on a side.
    pub fn resized(&self, size: usize) -> Self {
        if size == self.size {
            return self.clone();
        }
        let id = Self::identity(size);
        Self { size: id.size, data: id.data.iter().map(|&c| self.sample(c)).collect() }
    }

    /// The look at `strength` (0 to 1): an even blend between the original colour and the look.
    /// Blending the points is exact, because trilinear blending of the plain table gives back the
    /// colour it is given.
    pub fn mixed(&self, strength: f32) -> Self {
        let s = strength.clamp(0.0, 1.0);
        let id = Self::identity(self.size);
        let data = self
            .data
            .iter()
            .zip(&id.data)
            .map(|(l, o)| [o[0] + (l[0] - o[0]) * s, o[1] + (l[1] - o[1]) * s, o[2] + (l[2] - o[2]) * s])
            .collect();
        Self { size: self.size, data }
    }

    /// The table as a `.cube` file, which FFmpeg reads for the export.
    pub fn to_cube(&self, title: &str) -> String {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(self.data.len() * 27 + 64);
        let title: String = title.chars().filter(|c| *c != '"' && !c.is_control()).collect();
        let _ = writeln!(s, "TITLE \"{}\"", title.trim());
        let _ = writeln!(s, "LUT_3D_SIZE {}", self.size);
        for v in &self.data {
            let _ = writeln!(s, "{:.6} {:.6} {:.6}", v[0], v[1], v[2]);
        }
        s
    }

    fn clamped(mut self) -> Self {
        for v in &mut self.data {
            *v = v.map(|x| x.clamp(0.0, 1.0));
        }
        self
    }
}

/// The kinds of file there are, told apart by their contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cube,
    ThreeDl,
    /// Read by FFmpeg; the name is the file extension FFmpeg wants.
    Ffmpeg(&'static str),
}

/// Which kind of LUT `text` is, looking at what it holds first and its name only when the
/// contents could be more than one kind.
pub fn kind(text: &str, name: &str) -> Option<Kind> {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let first = lines().next().unwrap_or("");
    let has = |word: &str| lines().any(|l| l.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case(word)));
    if first.eq_ignore_ascii_case("CSPLUTV100") {
        return Some(Kind::Ffmpeg("csp"));
    }
    if has("LUT_3D_SIZE") || has("LUT_1D_SIZE") {
        return Some(Kind::Cube);
    }
    if has("3DLUTSIZE") {
        return Some(Kind::Ffmpeg("dat"));
    }
    if has("in") && has("out") {
        return Some(Kind::Ffmpeg("m3d"));
    }
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let word = |l: &str| l.starts_with(|c: char| c.is_ascii_alphabetic());
    let numeric = lines().take(64).filter(|l| !word(l)).count();
    let only_numbers = lines().take(64).all(|l| word(l) || l.split_whitespace().all(|w| w.parse::<f64>().is_ok()));
    if numeric >= 8 && only_numbers {
        // Rows of plain numbers with no keywords: a .3dl (Lustre and Flame write these).
        return Some(Kind::ThreeDl);
    }
    match ext.as_str() {
        "cube" => Some(Kind::Cube),
        "3dl" => Some(Kind::ThreeDl),
        "dat" => Some(Kind::Ffmpeg("dat")),
        "m3d" => Some(Kind::Ffmpeg("m3d")),
        "csp" => Some(Kind::Ffmpeg("csp")),
        _ => None,
    }
}

fn numbers(line: &str) -> Option<Vec<f64>> {
    line.split_whitespace().map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite())).collect()
}

/// Reads a `.cube` file: a 3D table, a 1D curve per channel, or a curve followed by a table, with
/// the optional input ranges Resolve and others write.
pub fn parse_cube(text: &str) -> Result<(Table, Option<String>, usize), String> {
    let mut title = None;
    let (mut size3, mut size1) = (0usize, 0usize);
    let (mut min3, mut max3) = ([0f64; 3], [1f64; 3]);
    let (mut min1, mut max1) = ([0f64; 3], [1f64; 3]);
    let mut rows: Vec<[f64; 3]> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let first_is_number = line.split_whitespace().next().is_some_and(|w| w.parse::<f64>().is_ok());
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) && !first_is_number {
            let mut words = line.split_whitespace();
            let key = words.next().unwrap_or("").to_ascii_uppercase();
            let rest: Vec<f64> = words.clone().filter_map(|w| w.parse().ok()).collect();
            let three = |v: &[f64]| -> Result<[f64; 3], String> {
                match v {
                    [a] => Ok([*a; 3]),
                    [a, b, c] => Ok([*a, *b, *c]),
                    _ => Err(format!("line {} ({key}) needs three numbers", i + 1)),
                }
            };
            match key.as_str() {
                "TITLE" => {
                    let t = line[5..].trim().trim_matches('"').trim();
                    if !t.is_empty() {
                        title = Some(t.chars().take(80).collect());
                    }
                }
                "LUT_3D_SIZE" => size3 = rest.first().map(|v| *v as usize).ok_or("LUT_3D_SIZE has no number")?,
                "LUT_1D_SIZE" => size1 = rest.first().map(|v| *v as usize).ok_or("LUT_1D_SIZE has no number")?,
                "DOMAIN_MIN" => {
                    min3 = three(&rest)?;
                    min1 = min3;
                }
                "DOMAIN_MAX" => {
                    max3 = three(&rest)?;
                    max1 = max3;
                }
                "LUT_3D_INPUT_RANGE" if rest.len() == 2 => {
                    min3 = [rest[0]; 3];
                    max3 = [rest[1]; 3];
                }
                "LUT_1D_INPUT_RANGE" if rest.len() == 2 => {
                    min1 = [rest[0]; 3];
                    max1 = [rest[1]; 3];
                }
                _ => {}
            }
            continue;
        }
        match numbers(line).as_deref() {
            Some([r, g, b]) => rows.push([*r, *g, *b]),
            _ => return Err(format!("line {} is not three numbers: \"{}\"", i + 1, short(line))),
        }
    }
    if size3 == 0 && size1 == 0 {
        return Err("it has no LUT_3D_SIZE or LUT_1D_SIZE line".into());
    }
    if size3 == 1 || size3 > MAX_POINTS {
        return Err(format!("its 3D size is {size3}; Hindsight reads 2 to {MAX_POINTS} points"));
    }
    if size1 == 1 || size1 > 65_536 {
        return Err(format!("its 1D size is {size1}; Hindsight reads 2 to 65536 points"));
    }
    let want = size1 + size3 * size3 * size3;
    if rows.len() != want {
        return Err(format!("it should have {want} colour rows but has {}", rows.len()));
    }
    for (lo, hi) in [(min3, max3), (min1, max1)] {
        if (0..3).any(|i| hi[i] - lo[i] <= 1e-9) {
            return Err("its input range is empty (DOMAIN_MAX is not above DOMAIN_MIN)".into());
        }
    }
    let (curve, cube) = rows.split_at(size1);
    let to = |x: f64, lo: f64, hi: f64| ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    let curve_at = |c: usize, x: f64| -> f64 {
        let t = to(x, min1[c], max1[c]) * (size1 - 1) as f64;
        let i = (t.floor() as usize).min(size1 - 2);
        let f = t - i as f64;
        curve[i][c] * (1.0 - f) + curve[i + 1][c] * f
    };
    let plain3 = min3 == [0.0; 3] && max3 == [1.0; 3];
    let table3 = (size3 > 0).then(|| Table {
        size: size3,
        data: cube.iter().map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]).collect(),
    });
    let table = match table3 {
        Some(t) if size1 == 0 && plain3 => t,
        t => {
            let n = t.as_ref().map_or(SAMPLED_POINTS, |t| t.size.clamp(SAMPLED_POINTS, KEEP_POINTS));
            let id = Table::identity(n);
            let data = id
                .data
                .iter()
                .map(|c| {
                    let mut v = [c[0] as f64, c[1] as f64, c[2] as f64];
                    if size1 > 0 {
                        v = [curve_at(0, v[0]), curve_at(1, v[1]), curve_at(2, v[2])];
                    }
                    match &t {
                        Some(t) => {
                            let at = [0, 1, 2].map(|i| to(v[i], min3[i], max3[i]) as f32);
                            t.sample(at)
                        }
                        None => v.map(|x| x as f32),
                    }
                })
                .collect();
            Table { size: n, data }
        }
    };
    Ok((table.clamped(), title, if size3 > 0 { size3 } else { size1 }))
}

/// Reads a `.3dl` file: rows of whole numbers with blue changing fastest, after an optional row
/// that lists the input points. The output depth (10, 12, 14 or 16 bit) is taken from the
/// largest number, as other tools do.
pub fn parse_3dl(text: &str) -> Result<(Table, usize), String> {
    let mut rows: Vec<[f64; 3]> = Vec::new();
    let mut ints = true;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let Some(v) = numbers(line) else {
            return Err(format!("line {} is not numbers: \"{}\"", i + 1, short(line)));
        };
        match v.as_slice() {
            [r, g, b] => {
                ints &= [r, g, b].iter().all(|x| x.fract() == 0.0);
                rows.push([*r, *g, *b]);
            }
            // The row of input points that comes before the table.
            v if v.len() > 3 && rows.is_empty() => {}
            _ => return Err(format!("line {} is not three numbers: \"{}\"", i + 1, short(line))),
        }
    }
    let whole = |k: usize| {
        let n = (k as f64).cbrt().round() as usize;
        (n * n * n == k).then_some(n)
    };
    if whole(rows.len()).is_none() && rows.len() > 1 && whole(rows.len() - 1).is_some() {
        // A row of three input points (a three-point mesh) came first.
        rows.remove(0);
    }
    let n = whole(rows.len()).unwrap_or(0);
    if rows.is_empty() || n == 0 {
        return Err(format!("it has {} colour rows, which is not a whole cube", rows.len()));
    }
    if !(2..=MAX_POINTS).contains(&n) {
        return Err(format!("its size is {n}; Hindsight reads 2 to {MAX_POINTS} points"));
    }
    let top = rows.iter().flatten().fold(0f64, |a, &b| a.max(b));
    let scale = if !ints && top <= 1.0 + 1e-6 {
        1.0
    } else {
        [1023.0, 4095.0, 16383.0, 65535.0].into_iter().find(|d| top <= *d).unwrap_or(top)
    };
    let mut data = vec![[0f32; 3]; rows.len()];
    for (i, v) in rows.iter().enumerate() {
        let (r, g, b) = (i / (n * n), (i / n) % n, i % n);
        data[r + g * n + b * n * n] = v.map(|x| (x / scale) as f32);
    }
    Ok((Table { size: n, data }.clamped(), n))
}

fn short(line: &str) -> String {
    let s: String = line.chars().take(40).collect();
    if s.len() < line.len() {
        format!("{s}…")
    } else {
        s
    }
}

/// Reads the LUT file at `path`. `ffmpeg` is used for `.dat`, `.m3d` and `.csp`. Every problem
/// comes back as a sentence the user can act on.
pub fn read(path: &Path, ffmpeg: Option<&Path>) -> Result<Imported, String> {
    let meta = std::fs::metadata(path).map_err(|e| io_reason(&e))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "The file is {} MB. Hindsight reads LUT files up to {} MB.",
            meta.len().div_ceil(1 << 20),
            MAX_FILE_BYTES >> 20
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| io_reason(&e))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    from_bytes(&bytes, name, ffmpeg)
}

/// Like [`read`], for a file already in memory. `name` is only used to break a tie.
pub fn from_bytes(bytes: &[u8], name: &str, ffmpeg: Option<&Path>) -> Result<Imported, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err("The file is empty.".into());
    }
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Err("This is not a LUT file Hindsight can read. It is not text; .cube, .3dl, .dat, .m3d and .csp files are.".into());
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let bad = |why: String| format!("This LUT file cannot be read: {why}.");
    let Some(kind) = kind(text, name) else {
        return Err("This is not a LUT file Hindsight can read. It reads .cube, .3dl, .dat, .m3d and .csp files (also when they are named .lut).".into());
    };
    let (table, title, format, points) = match kind {
        Kind::Cube => {
            let (t, title, n) = parse_cube(text).map_err(bad)?;
            (t, title, "cube", n)
        }
        Kind::ThreeDl => {
            let (t, n) = parse_3dl(text).map_err(bad)?;
            (t, None, "3dl", n)
        }
        Kind::Ffmpeg(ext) => {
            let ffmpeg = ffmpeg.ok_or("FFmpeg is needed to read this kind of LUT and it is missing. Reinstall Hindsight.")?;
            let t = sample_with_ffmpeg(ffmpeg, bytes, ext, SAMPLED_POINTS).map_err(bad)?;
            (t, None, ext, SAMPLED_POINTS)
        }
    };
    let table = if table.size > KEEP_POINTS { table.resized(KEEP_POINTS) } else { table };
    Ok(Imported { table, title, format, points })
}

fn io_reason(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "The file is not there any more.".into(),
        std::io::ErrorKind::PermissionDenied => "The file cannot be opened. Another app may be using it.".into(),
        _ => format!("The file cannot be read ({e})."),
    }
}

static SCRATCH: AtomicU64 = AtomicU64::new(0);

/// Runs FFmpeg's `lut3d` over every point of an `n`-point grid and reads back what it made.
pub fn sample_with_ffmpeg(ffmpeg: &Path, bytes: &[u8], ext: &str, n: usize) -> Result<Table, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dir = std::env::temp_dir().join(format!("hindsight-lut-{}-{}", std::process::id(), SCRATCH.fetch_add(1, Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| format!("a scratch folder could not be made ({e})"))?;
    let result = (|| {
        let (w, h) = (n * n, n);
        let k = 1.0 / (n - 1) as f32;
        // gbrpf32le keeps three planes: green, blue, red.
        let mut grid = Vec::with_capacity(w * h * 12);
        for plane in [1usize, 2, 0] {
            for b in 0..n {
                for x in 0..w {
                    let rgb = [x % n, x / n, b];
                    grid.extend_from_slice(&(rgb[plane] as f32 * k).to_le_bytes());
                }
            }
        }
        std::fs::write(dir.join("grid.raw"), &grid).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("look.{ext}")), bytes).map_err(|e| e.to_string())?;
        let size = format!("{w}x{h}");
        let filter = format!("lut3d=file=look.{ext}:interp=tetrahedral");
        let out = std::process::Command::new(ffmpeg)
            .current_dir(&dir)
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "gbrpf32le", "-s", &size])
            .args(["-i", "grid.raw", "-vf", &filter, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gbrpf32le", "-y", "out.raw"])
            .stdin(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("FFmpeg could not start ({e})"))?;
        let raw = std::fs::read(dir.join("out.raw")).unwrap_or_default();
        if !out.status.success() || raw.len() != grid.len() {
            let log = String::from_utf8_lossy(&out.stderr);
            let why = log
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| l.split_once("] ").map_or(l, |(_, m)| m))
                .find(|l| !l.starts_with("Error ") && !l.contains("filtergraph"))
                .unwrap_or("FFmpeg found no colours in it")
                .to_string();
            return Err(why);
        }
        let f = |i: usize| f32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]]);
        let plane = w * h;
        let mut data = vec![[0f32; 3]; plane];
        // Pixel i sits at x = r + g * n on row b, which is already the table's own order.
        for (i, v) in data.iter_mut().enumerate() {
            *v = [f(2 * plane + i), f(i), f(plane + i)];
        }
        if data.iter().flatten().any(|v| !v.is_finite()) {
            return Err("it gives colours that are not numbers".into());
        }
        Ok(Table { size: n, data }.clamped())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// A table made ready for the GPU at one strength: 16-bit red, green, blue and alpha for each
/// point. `version` tells the capture shader when to upload it again.
pub struct GpuLut {
    pub size: u32,
    pub texels: Vec<u16>,
    pub version: u64,
}

static VERSION: AtomicU64 = AtomicU64::new(1);

impl GpuLut {
    pub fn new(table: &Table, strength: f32) -> Self {
        let t = table.mixed(strength);
        let q = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
        let mut texels = Vec::with_capacity(t.data.len() * 4);
        for v in &t.data {
            texels.extend_from_slice(&[q(v[0]), q(v[1]), q(v[2]), 65535]);
        }
        Self { size: t.size as u32, texels, version: VERSION.fetch_add(1, Relaxed) }
    }
}

impl std::fmt::Debug for GpuLut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GpuLut({} points, v{})", self.size, self.version)
    }
}

impl PartialEq for GpuLut {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(n: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> String {
        let id = Table::identity(n);
        let mut s = format!("# made for a test\nTITLE \"Test look\"\nLUT_3D_SIZE {n}\n");
        for c in &id.data {
            let v = f(*c);
            s += &format!("{} {} {}\n", v[0], v[1], v[2]);
        }
        s
    }

    fn near(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
    }

    #[test]
    fn the_plain_table_changes_nothing_and_blends_exactly() {
        let t = Table::identity(17);
        for c in [[0.0, 0.0, 0.0], [0.123, 0.5, 0.987], [1.0, 1.0, 1.0], [0.31, 0.77, 0.05]] {
            assert!(near(t.sample(c), c, 1e-5), "{c:?} -> {:?}", t.sample(c));
        }
    }

    #[test]
    fn reads_a_cube_with_red_changing_fastest() {
        let text = cube(5, |c| [c[2], c[1], c[0]]);
        let got = from_bytes(text.as_bytes(), "swap.cube", None).unwrap();
        assert_eq!(got.format, "cube");
        assert_eq!(got.title.as_deref(), Some("Test look"));
        assert_eq!(got.table.size, 5);
        assert!(near(got.table.sample([0.8, 0.4, 0.1]), [0.1, 0.4, 0.8], 1e-5));
    }

    #[test]
    fn strength_blends_toward_the_original() {
        let t = parse_cube(&cube(9, |c| c.map(|v| 1.0 - v))).unwrap().0;
        let half = t.mixed(0.5);
        assert!(near(half.sample([0.2, 0.6, 1.0]), [0.5, 0.5, 0.5], 1e-5));
        assert!(near(t.mixed(0.0).sample([0.2, 0.6, 1.0]), [0.2, 0.6, 1.0], 1e-5));
        assert!(near(t.mixed(1.0).sample([0.2, 0.6, 1.0]), [0.8, 0.4, 0.0], 1e-5));
    }

    #[test]
    fn reads_1d_curves_and_input_ranges() {
        let mut s = String::from("LUT_1D_SIZE 3\n");
        // Red is halved, green inverted, blue left alone.
        s += "0 1 0\n0.25 0.5 0.5\n0.5 0 1\n";
        let t = parse_cube(&s).unwrap().0;
        assert_eq!(t.size, SAMPLED_POINTS);
        assert!(near(t.sample([1.0, 0.25, 0.5]), [0.5, 0.75, 0.5], 1e-4), "{:?}", t.sample([1.0, 0.25, 0.5]));
        // A 3D table that expects inputs from 0 to 2: a colour of 1 is the middle of the table.
        let mut s = String::from("DOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\nLUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    s += &format!("{} {} {}\n", r, g, b);
                }
            }
        }
        let t = parse_cube(&s).unwrap().0;
        assert!(near(t.sample([1.0, 0.5, 0.0]), [0.5, 0.25, 0.0], 1e-4), "{:?}", t.sample([1.0, 0.5, 0.0]));
    }

    #[test]
    fn reads_a_3dl_with_blue_changing_fastest() {
        let n = 3;
        let mut s = String::from("0 512 1023\n");
        for r in 0..n {
            for g in 0..n {
                for b in 0..n {
                    // Swap red and blue, 12-bit output.
                    let k = 4095 / (n - 1);
                    s += &format!("{} {} {}\n", b * k, g * k, r * k);
                }
            }
        }
        // The largest number is 4094 here, so the depth comes out as 12 bit.
        let got = from_bytes(s.as_bytes(), "look.lut", None).unwrap();
        assert_eq!((got.format, got.table.size), ("3dl", 3));
        assert!(near(got.table.sample([1.0, 0.5, 0.0]), [0.0, 0.5, 1.0], 1e-3), "{:?}", got.table.sample([1.0, 0.5, 0.0]));
    }

    #[test]
    fn bad_files_say_what_is_wrong() {
        let msg = |b: &[u8], name: &str| from_bytes(b, name, None).err().unwrap_or_default();
        assert!(msg(b"", "a.cube").contains("empty"));
        assert!(msg(b"\x89PNG\r\n\x1a\n\0\0\0", "a.cube").contains("not text"));
        assert!(msg(b"hello there\nthis is a note", "notes.lut").contains("not a LUT file"));
        let short = "LUT_3D_SIZE 4\n0 0 0\n1 1 1\n";
        assert!(msg(short.as_bytes(), "a.cube").contains("should have 64 colour rows but has 2"));
        assert!(msg(b"LUT_3D_SIZE 300\n", "a.cube").contains("2 to 256"));
        let words = "LUT_3D_SIZE 2\n0 0 0\n1 1 x\n";
        assert!(msg(words.as_bytes(), "a.cube").contains("line 3"));
        let nan = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\nNaN 1 1\n";
        assert!(msg(nan.as_bytes(), "a.cube").contains("line 9"));
        assert!(msg(b"0 0 0\n1 1 1\n2 2 2\n3 3 3\n4 4 4\n5 5 5\n6 6 6\n7 7 7\n8 8 8\n9 9 9\n", "a.3dl").contains("not a whole cube"));
        let dat = "3DLUTSIZE 2\n0 0 0\n";
        assert!(msg(dat.as_bytes(), "a.dat").contains("FFmpeg"));
    }

    #[test]
    fn large_tables_are_kept_at_65_points() {
        let text = cube(70, |c| [c[1], c[2], c[0]]);
        let got = from_bytes(text.as_bytes(), "big.cube", None).unwrap();
        assert_eq!((got.points, got.table.size), (70, KEEP_POINTS));
        assert!(near(got.table.sample([0.3, 0.6, 0.9]), [0.6, 0.9, 0.3], 1e-4));
    }

    #[test]
    fn writes_a_cube_that_reads_back_the_same() {
        let t = parse_cube(&cube(7, |c| [c[0] * 0.9, c[1].powf(0.8), 1.0 - c[2]])).unwrap().0;
        let back = parse_cube(&t.to_cube("My \"look\"")).unwrap();
        assert_eq!(back.1.as_deref(), Some("My look"));
        assert!(back.0.data.iter().zip(&t.data).all(|(a, b)| near(*a, *b, 1e-5)));
    }

    #[test]
    fn the_gpu_copy_is_16_bit_and_carries_the_strength() {
        let t = parse_cube(&cube(2, |c| c.map(|v| 1.0 - v))).unwrap().0;
        let g = GpuLut::new(&t, 0.25);
        assert_eq!((g.size, g.texels.len()), (2, 32));
        // The first point (black) becomes white at full strength; at a quarter it is 0.25.
        assert_eq!(&g.texels[0..4], &[16384, 16384, 16384, 65535]);
        assert_ne!(GpuLut::new(&t, 0.25), g, "every copy is new to the GPU");
    }

    /// Reads the other kinds with the FFmpeg that ships with the app, when it is there, and
    /// checks them against the same look written as a .cube and as a .3dl.
    #[test]
    fn ffmpeg_reads_dat_and_agrees_with_cube_and_3dl() {
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\ffmpeg\ffmpeg.exe");
        if !ffmpeg.is_file() {
            eprintln!("skipped: no bundled FFmpeg");
            return;
        }
        let look = |c: [f32; 3]| [c[2], c[0] * 0.5 + 0.25, 1.0 - c[1]];
        let n = 17;
        let id = Table::identity(n);
        // FFmpeg reads .dat rows with blue changing fastest.
        let mut dat = format!("3DLUTSIZE {n}\n");
        for c in &id.data {
            let v = look([c[2], c[1], c[0]]);
            dat += &format!("{:.6} {:.6} {:.6}\n", v[0], v[1], v[2]);
        }
        let from_dat = from_bytes(dat.as_bytes(), "x.lut", Some(&ffmpeg)).unwrap();
        assert_eq!(from_dat.format, "dat");
        let from_cube = from_bytes(cube(n, look).as_bytes(), "x.cube", None).unwrap();
        // The same 3dl, which FFmpeg reads too: blue fastest, 12 bit.
        let mut l3 = (0..n).map(|i| (i * 1023 / (n - 1)).to_string()).collect::<Vec<_>>().join(" ") + "\n";
        for r in 0..n {
            for g in 0..n {
                for b in 0..n {
                    let v = look([r, g, b].map(|x| x as f32 / (n - 1) as f32));
                    l3 += &format!("{} {} {}\n", (v[0] * 4095.0).round(), (v[1] * 4095.0).round(), (v[2] * 4095.0).round());
                }
            }
        }
        let mine = from_bytes(l3.as_bytes(), "x.3dl", None).unwrap();
        let theirs = sample_with_ffmpeg(&ffmpeg, l3.as_bytes(), "3dl", 17).unwrap();
        for c in [[0.1, 0.5, 0.9], [0.9, 0.2, 0.4], [0.0, 1.0, 0.33]] {
            let want = look(c);
            assert!(near(from_dat.table.sample(c), want, 2e-3), "dat {c:?}: {:?}", from_dat.table.sample(c));
            assert!(near(from_cube.table.sample(c), want, 1e-4), "cube {c:?}");
            assert!(near(mine.table.sample(c), want, 1e-3), "3dl {c:?}: {:?}", mine.table.sample(c));
            assert!(near(theirs.sample(c), mine.table.sample(c), 2e-3), "ffmpeg 3dl {c:?}: {:?}", theirs.sample(c));
        }
        let broken = from_bytes(b"3DLUTSIZE 17\n0 0 0\n", "x.dat", Some(&ffmpeg)).err().unwrap();
        assert!(broken.starts_with("This LUT file cannot be read"), "{broken}");
    }
}
