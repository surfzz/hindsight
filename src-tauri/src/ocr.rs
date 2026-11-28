use crate::imaging;
use anyhow::{anyhow, bail, Context, Result};
use hindsight_media::process::{self, Priority, Tools};
use serde::Serialize;
use std::path::Path;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRead {
    pub text: String,
    pub lines: usize,
    pub confidence: u32,
    pub thumbnail: String,
    pub language: String,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn read(tools: &Tools, video: &Path, size: (u32, u32), seconds: f64, area: Area) -> Result<TextRead> {
    let (fw, fh) = (size.0.max(1) as f64, size.1.max(1) as f64);
    let x = (area.x.clamp(0.0, 1.0) * fw).floor() as u32;
    let y = (area.y.clamp(0.0, 1.0) * fh).floor() as u32;
    let w = ((area.w.clamp(0.0, 1.0) * fw).ceil() as u32).min(size.0.saturating_sub(x)).max(1);
    let h = ((area.h.clamp(0.0, 1.0) * fh).ceil() as u32).min(size.1.saturating_sub(y)).max(1);
    if w < 4 || h < 4 {
        bail!("Select a bigger area.");
    }
    let args = process::args([
        "-hide_banner".to_string(),
        "-nostdin".into(),
        "-ss".into(),
        format!("{:.3}", seconds.max(0.0)),
        "-i".into(),
        video.to_string_lossy().into_owned(),
        "-frames:v".into(),
        "1".into(),
        "-an".into(),
        "-vf".into(),
        format!("crop={w}:{h}:{x}:{y},format=rgb24"),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ]);
    let rgb = process::run(&tools.ffmpeg, &args, Priority::Interactive)?;
    if rgb.len() < (w * h * 3) as usize {
        bail!("That frame could not be read.");
    }
    let rgb = &rgb[..(w * h * 3) as usize];
    let thumbnail = thumbnail(rgb, w, h);
    let gray = luma(rgb);

    let engine = engine()?;
    let language = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|t| t.to_string())
        .unwrap_or_default();
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);
    let k = (3.0f64).min(max as f64 / w.max(h) as f64).max(1.0);
    let (bw, bh) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
    let big = enlarge(&gray, w, h, bw, bh);
    let clean = dark_on_light(&stretch(&big));
    let variants = [clean.clone(), threshold(&clean), invert(&clean)];
    let mut reads = Vec::new();
    for v in &variants {
        reads.push(recognize(&engine, v, bw, bh)?);
    }
    let (text, confidence) = consensus(&reads);
    Ok(TextRead {
        lines: text.lines().filter(|l| !l.trim().is_empty()).count(),
        text,
        confidence,
        thumbnail,
        language,
    })
}

fn engine() -> Result<OcrEngine> {
    if let Ok(e) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(e);
    }
    let english = Language::CreateLanguage(&HSTRING::from("en-US"))?;
    OcrEngine::TryCreateFromLanguage(&english).map_err(|_| {
        anyhow!(
            "Windows has no text recognition for your languages. Add English in Settings, Time & language, Language & region, then try again."
        )
    })
}

fn recognize(engine: &OcrEngine, gray: &[u8], w: u32, h: u32) -> Result<String> {
    let mut bgra = Vec::with_capacity(gray.len() * 4);
    for &g in gray {
        bgra.extend_from_slice(&[g, g, g, 255]);
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bgra)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
        BitmapAlphaMode::Ignore,
    )?;
    let result = engine
        .RecognizeAsync(&bitmap)?
        .join()
        .context("Windows could not read the text")?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(line.Text()?.to_string());
    }
    Ok(lines.join("\n"))
}

fn consensus(reads: &[String]) -> (String, u32) {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut best = (0usize, -1.0f64);
    for (i, a) in reads.iter().enumerate() {
        if a.trim().is_empty() {
            continue;
        }
        let others: Vec<f64> = reads
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, b)| similarity(&norm(a), &norm(b)))
            .collect();
        let score = others.iter().sum::<f64>() / others.len().max(1) as f64;
        if score > best.1 + 1e-9 {
            best = (i, score);
        }
    }
    if best.1 < 0.0 {
        return (String::new(), 0);
    }
    (reads[best.0].clone(), (best.1 * 100.0).round() as u32)
}

fn similarity(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let next = (row[j] + 1).min(row[j - 1] + 1).min(prev + cost);
            prev = row[j];
            row[j] = next;
        }
    }
    1.0 - row[b.len()] as f64 / a.len().max(b.len()) as f64
}

fn luma(rgb: &[u8]) -> Vec<u8> {
    rgb.chunks_exact(3)
        .map(|p| ((p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8) as u8)
        .collect()
}

fn enlarge(src: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let cubic = |p: [f64; 4], t: f64| {
        p[1] + 0.5
            * t
            * (p[2] - p[0] + t * (2.0 * p[0] - 5.0 * p[1] + 4.0 * p[2] - p[3] + t * (3.0 * (p[1] - p[2]) + p[3] - p[0])))
    };
    let at = |x: i64, y: i64| {
        let x = x.clamp(0, w as i64 - 1) as usize;
        let y = y.clamp(0, h as i64 - 1) as usize;
        src[y * w as usize + x] as f64
    };
    let mut wide = vec![0f64; (nw * h) as usize];
    for y in 0..h as i64 {
        for x in 0..nw {
            let fx = (x as f64 + 0.5) * w as f64 / nw as f64 - 0.5;
            let ix = fx.floor() as i64;
            let p = [at(ix - 1, y), at(ix, y), at(ix + 1, y), at(ix + 2, y)];
            wide[(y as u32 * nw + x) as usize] = cubic(p, fx - ix as f64);
        }
    }
    let wat = |x: u32, y: i64| wide[(y.clamp(0, h as i64 - 1) as u32 * nw + x) as usize];
    let mut out = vec![0u8; (nw * nh) as usize];
    for y in 0..nh {
        let fy = (y as f64 + 0.5) * h as f64 / nh as f64 - 0.5;
        let iy = fy.floor() as i64;
        for x in 0..nw {
            let p = [wat(x, iy - 1), wat(x, iy), wat(x, iy + 1), wat(x, iy + 2)];
            out[(y * nw + x) as usize] = cubic(p, fy - iy as f64).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn stretch(g: &[u8]) -> Vec<u8> {
    let mut hist = [0usize; 256];
    for &v in g {
        hist[v as usize] += 1;
    }
    let cut = g.len() / 50;
    let (mut lo, mut hi, mut seen) = (0usize, 255usize, 0usize);
    for (v, &n) in hist.iter().enumerate() {
        seen += n;
        if seen > cut {
            lo = v;
            break;
        }
    }
    seen = 0;
    for v in (0..256).rev() {
        seen += hist[v];
        if seen > cut {
            hi = v;
            break;
        }
    }
    if hi <= lo + 8 {
        return g.to_vec();
    }
    g.iter()
        .map(|&v| (((v as f64 - lo as f64) / (hi - lo) as f64) * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

fn dark_on_light(g: &[u8]) -> Vec<u8> {
    let mean = g.iter().map(|&v| v as u64).sum::<u64>() / g.len().max(1) as u64;
    if mean < 128 {
        invert(g)
    } else {
        g.to_vec()
    }
}

fn invert(g: &[u8]) -> Vec<u8> {
    g.iter().map(|&v| 255 - v).collect()
}

fn threshold(g: &[u8]) -> Vec<u8> {
    let mut hist = [0f64; 256];
    for &v in g {
        hist[v as usize] += 1.0;
    }
    let total = g.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, n)| i as f64 * n).sum();
    let (mut wb, mut sb, mut best, mut level) = (0.0, 0.0, 0.0, 127u8);
    for (t, &n) in hist.iter().enumerate() {
        wb += n;
        if wb == 0.0 || wb == total {
            continue;
        }
        sb += t as f64 * n;
        let (mb, mf) = (sb / wb, (sum - sb) / (total - wb));
        let between = wb * (total - wb) * (mb - mf).powi(2);
        if between > best {
            best = between;
            level = t as u8;
        }
    }
    g.iter().map(|&v| if v > level { 255 } else { 0 }).collect()
}

fn thumbnail(rgb: &[u8], w: u32, h: u32) -> String {
    let k = (360.0 / w as f64).min(240.0 / h as f64).min(1.0);
    let (tw, th) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
    let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        for x in 0..tw {
            let sx = ((x as f64 + 0.5) / k) as u32;
            let sy = ((y as f64 + 0.5) / k) as u32;
            let i = ((sy.min(h - 1) * w + sx.min(w - 1)) * 3) as usize;
            rgba.extend_from_slice(&[rgb[i], rgb[i + 1], rgb[i + 2], 255]);
        }
    }
    format!("data:image/png;base64,{}", imaging::base64(&imaging::png(&rgba, tw, th)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agreeing_reads_are_confident() {
        let same = ["Player_123".to_string(), "Player_123".into(), "Player_123".into()];
        assert_eq!(consensus(&same), ("Player_123".into(), 100));
        let (text, c) = consensus(&["Player_l23".into(), "Player_123".into(), "Player_123".into()]);
        assert_eq!(text, "Player_123");
        assert!((90..100).contains(&c), "{c}");
        assert_eq!(consensus(&["".into(), "".into(), "".into()]), (String::new(), 0));
        assert_eq!(similarity("abc", "xyz"), 0.0);
    }

    #[test]
    fn light_text_on_dark_is_turned_around() {
        let dark = vec![10u8; 100];
        assert_eq!(dark_on_light(&dark)[0], 245);
        let t = threshold(&[0, 0, 0, 200, 210, 220]);
        assert_eq!(t, vec![0, 0, 0, 255, 255, 255]);
        let big = enlarge(&[0, 255, 0, 255], 2, 2, 6, 6);
        assert_eq!(big.len(), 36);
    }
}
