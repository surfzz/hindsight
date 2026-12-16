use crate::encoders::{self, Codec, Encoder};
use crate::process::{args, run_with_progress, CancelToken, Progress, Tools};
use crate::project::{Background, Fit, ProjectDoc, TimelineClip, separate_tracks};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    H264,
    Hevc,
    Webm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    Medium,
    High,
    Custom,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettings {
    pub resolution: u32,
    pub fps: u32,
    pub format: Format,
    pub quality: Quality,
    #[serde(default)]
    pub bitrate_kbps: u32,
    #[serde(default = "yes")]
    pub hardware: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct RenderedText {
    pub id: String,
    pub image: PathBuf,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// An animated picture decoded once, at the export size and frame rate,
/// into a lossless file that the export can loop.
#[derive(Debug, Clone)]
pub struct LoopedPicture {
    pub id: String,
    pub file: PathBuf,
}

pub fn output_fps(doc: &ProjectDoc, s: &ExportSettings) -> f64 {
    if doc.motion_blur.enabled {
        return doc.motion_blur.fps.clamp(24, 60) as f64;
    }
    if s.fps > 0 {
        return s.fps as f64;
    }
    source_rate(doc.clips.iter().map(|c| c.fps).fold(0.0, f64::max))
}

/// The frame rate a clip was recorded at. Game recordings have a variable
/// frame rate, so their average (say 94 or 119.3) is rounded to the rate
/// they were set to record at.
pub fn source_rate(average: f64) -> f64 {
    if average < 1.0 {
        return 60.0;
    }
    if average > 61.0 {
        return 120.0;
    }
    [24.0, 25.0, 30.0, 50.0, 60.0]
        .into_iter()
        .min_by(|a: &f64, b: &f64| (a - average).abs().total_cmp(&(b - average).abs()))
        .unwrap_or(60.0)
}

pub fn video_kbps(doc: &ProjectDoc, s: &ExportSettings) -> u32 {
    if s.quality == Quality::Custom {
        return s.bitrate_kbps.clamp(500, 200_000);
    }
    let (w, h) = doc.frame_size(s.resolution);
    let load = (w as f64 * h as f64 * output_fps(doc, s)) / (1920.0 * 1080.0 * 60.0);
    let base = match s.quality {
        Quality::Low => 7_000.0,
        Quality::Medium => 15_000.0,
        _ => 30_000.0,
    };
    let codec = match s.format {
        Format::H264 => 1.0,
        Format::Hevc => 0.7,
        Format::Webm => 0.6,
    };
    ((base * load.powf(0.8) * codec / 100.0).round() as u32 * 100).clamp(500, 200_000)
}

pub const AUDIO_KBPS: u32 = 192;

const BLUR_SIZE: u32 = 90;
const BLUR_SIGMA: u32 = 5;

pub fn estimate_bytes(doc: &ProjectDoc, s: &ExportSettings) -> u64 {
    let kbps = video_kbps(doc, s) + AUDIO_KBPS;
    (kbps as f64 * 1000.0 / 8.0 * doc.duration()) as u64
}

pub fn choose_encoder(tools: &Tools, s: &ExportSettings) -> Encoder {
    match (s.format, s.hardware) {
        (Format::H264, true) => encoders::best(tools, Codec::H264),
        (Format::H264, false) => encoders::software(Codec::H264),
        (Format::Hevc, true) => encoders::best(tools, Codec::Hevc),
        (Format::Hevc, false) => encoders::software(Codec::Hevc),
        (Format::Webm, true) => encoders::best_webm(tools),
        (Format::Webm, false) => encoders::software(Codec::Vp9),
    }
}

pub fn extension(f: Format) -> &'static str {
    match f {
        Format::Webm => "webm",
        _ => "mp4",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

pub fn placement(c: &TimelineClip, fw: u32, fh: u32) -> Placement {
    let (fw, fh) = (fw as f64, fh as f64);
    let sw = (c.width * c.crop.w).max(1.0);
    let sh = (c.height * c.crop.h).max(1.0);
    let (kx, ky) = match c.fit {
        Fit::Fit => {
            let k = (fw / sw).min(fh / sh);
            (k, k)
        }
        Fit::Fill => {
            let k = (fw / sw).max(fh / sh);
            (k, k)
        }
        Fit::Stretch => (fw / sw, fh / sh),
    };
    let z = c.scale.clamp(0.05, 8.0);
    let even = |v: f64| ((v / 2.0).round() as i64 * 2).max(2);
    let (w, h) = (even(sw * kx * z), even(sh * ky * z));
    let x = ((fw - w as f64) / 2.0 + c.offset_x * fw).round() as i64;
    let y = ((fh - h as f64) / 2.0 + c.offset_y * fh).round() as i64;
    Placement { x, y, w, h }
}

/// Resize with a sharp filter. When the size already matches, ffmpeg passes
/// the picture through untouched.
fn scale_to(w: i64, h: i64) -> String {
    format!("scale={w}:{h}:flags=lanczos+accurate_rnd+full_chroma_int,setsar=1")
}

fn place_filter(c: &TimelineClip, fw: u32, fh: u32) -> String {
    let p = placement(c, fw, fh);
    let (fw, fh) = (fw as i64, fh as i64);
    let mut f = String::new();
    let cropped = c.crop.x > 0.0005
        || c.crop.y > 0.0005
        || c.crop.w < 0.9995
        || c.crop.h < 0.9995;
    if cropped {
        let _ = write!(
            f,
            "crop=w=iw*{:.5}:h=ih*{:.5}:x=iw*{:.5}:y=ih*{:.5}:exact=0,",
            c.crop.w, c.crop.h, c.crop.x, c.crop.y
        );
    }
    let _ = write!(f, "{}", scale_to(p.w, p.h));
    let left = p.x.max(0);
    let top = p.y.max(0);
    let right = (p.x + p.w).min(fw);
    let bottom = (p.y + p.h).min(fh);
    if right - left < 2 || bottom - top < 2 {
        let _ = write!(
            f,
            ",drawbox=color=black:t=fill,scale={fw}:{fh}:flags=neighbor,setsar=1"
        );
        return f;
    }
    let even = |v: i64| v / 2 * 2;
    let (vw, vh) = (even(right - left).max(2), even(bottom - top).max(2));
    if vw != p.w || vh != p.h {
        let _ = write!(f, ",crop={vw}:{vh}:{}:{}", (-p.x).max(0), (-p.y).max(0));
    }
    if vw != fw || vh != fh {
        let _ = write!(f, ",pad={fw}:{fh}:{}:{}:black", even(left), even(top));
    }
    f
}

pub struct Plan {
    pub args: Vec<String>,
    pub duration: f64,
    pub fps: f64,
}

fn num(v: f64) -> String {
    format!("{v:.5}")
}

fn blend_filter(doc: &ProjectDoc, c: &crate::project::TimelineClip, out_fps: f64) -> String {
    let mb = &doc.motion_blur;
    if !mb.enabled {
        return String::new();
    }
    let n = (mb.amount * c.fps * c.speed.max(0.05) / out_fps.max(1.0)).round().max(1.0) as usize;
    if n < 2 {
        return String::new();
    }
    match mb.weights(n) {
        Some(w) => format!(",tmix=frames={n}:weights='{w}'"),
        None => format!(",tmix=frames={n}"),
    }
}

/// A file path as an option value inside a `-filter_complex` graph: escaped once for the
/// option (`\ ' :`) and once more for the graph (`\ ' [ ] , ;`). Forward slashes avoid
/// most of it.
pub fn filter_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut once = String::with_capacity(path.len() + 8);
    for ch in path.chars() {
        if matches!(ch, '\\' | '\'' | ':') {
            once.push('\\');
        }
        once.push(ch);
    }
    let mut twice = String::with_capacity(once.len() + 8);
    for ch in once.chars() {
        if matches!(ch, '\\' | '\'' | '[' | ']' | ',' | ';') {
            twice.push('\\');
        }
        twice.push(ch);
    }
    twice
}

/// The clip's LUT, before the colour sliders like in the preview and the capture: in 16-bit
/// RGB so nothing is lost to rounding, then back to 8-bit YUV for the sliders.
fn look_filter(c: &TimelineClip) -> String {
    match (&c.lut_file, c.has_lut()) {
        (Some(file), true) => format!(
            ",format=gbrp16le,lut3d=file={}:interp=trilinear,format=yuv444p",
            filter_path(file)
        ),
        _ => String::new(),
    }
}

fn color_filter(c: &crate::project::ColorAdjust) -> String {
    if c.is_neutral() {
        return String::new();
    }
    let (b, k, s) = (c.brightness.max(0.0), c.contrast.max(0.0), c.saturation.max(0.0));
    let chroma = num(b * k * s);
    format!(
        ",lutyuv=y=125.5+(16+(val-16)*{}-125.5)*{}:u=128+(val-128)*{chroma}:v=128+(val-128)*{chroma}",
        num(b),
        num(k)
    )
}

pub fn plan(
    doc: &ProjectDoc,
    s: &ExportSettings,
    texts: &[RenderedText],
    pictures: &[LoopedPicture],
    encoder: &Encoder,
    out: &Path,
) -> Result<Plan> {
    if doc.clips.is_empty() {
        bail!("Add at least one clip to the timeline before exporting.");
    }
    let (fw, fh) = doc.frame_size(s.resolution);
    let fps = output_fps(doc, s);
    let rate = num(fps);
    let mut a = args(["-v", "error", "-y", "-nostats", "-progress", "pipe:1"]);
    let mut graph = String::new();
    let mut inputs = 0usize;

    for (i, c) in doc.clips.iter().enumerate() {
        let d = c.duration();
        if d < 0.02 {
            bail!("Clip {} is too short to export.", i + 1);
        }
        a.extend(args([
            "-ss",
            &num(c.start.max(0.0)),
            "-t",
            &num((c.end - c.start).max(0.02) + 0.1),
            "-i",
            &c.path,
        ]));
        let input = inputs;
        inputs += 1;

        let blur = doc.background == Background::Blur && !covers(c, fw, fh);
        let timing = format!(
            "setpts=(PTS-STARTPTS)/{}{},fps={rate}:start_time=0{}{}",
            num(c.speed.max(0.05)),
            blend_filter(doc, c, fps),
            look_filter(c),
            color_filter(&c.color)
        );
        let mut tail = format!(
            ",tpad=stop=-1:stop_mode=clone,trim=duration={},setpts=PTS-STARTPTS",
            num(d)
        );
        let fade_in = c.fade_in.min(d / 2.0);
        let fade_out = c.fade_out.min(d / 2.0);
        if fade_in > 0.01 {
            let _ = write!(tail, ",fade=t=in:st=0:d={}", num(fade_in));
        }
        if fade_out > 0.01 {
            let _ = write!(
                tail,
                ",fade=t=out:st={}:d={}",
                num(d - fade_out),
                num(fade_out)
            );
        }
        let _ = write!(tail, ",format=yuv420p,fps={rate}[v{i}];");
        if blur {
            let k = BLUR_SIZE as f64 / fw.min(fh) as f64;
            let small = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(2);
            let (bw, bh) = (small(fw), small(fh));
            let p = placement(c, fw, fh);
            let _ = write!(
                graph,
                "[{input}:v:0]{timing},split[bg{i}][fg{i}];\
                 [bg{i}]scale={bw}:{bh}:force_original_aspect_ratio=increase:flags=fast_bilinear,\
                 crop={bw}:{bh},gblur=sigma={BLUR_SIGMA},lutyuv=y=16+(val-16)*0.8:u=128+(val-128)*0.8:v=128+(val-128)*0.8,scale={fw}:{fh}:flags=bilinear,setsar=1[bb{i}];\
                 [fg{i}]{}{}[ff{i}];\
                 [bb{i}][ff{i}]overlay=x={}:y={}:shortest=0{tail}",
                crop_only(c),
                scale_to(p.w, p.h),
                p.x,
                p.y
            );
        } else {
            let _ = write!(
                graph,
                "[{input}:v:0]{timing},{}{tail}",
                place_filter(c, fw, fh)
            );
        }

        let silent = c.muted || c.audio_tracks == 0 || c.volume <= 0.001;
        if silent {
            let _ = write!(
                graph,
                "anullsrc=r=48000:cl=stereo,atrim=duration={}[a{i}];",
                num(d)
            );
        } else {
            let prep = "aresample=48000:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo";
            let rebalanced = (c.game_volume - 1.0).abs() > 0.005 || (c.mic_volume - 1.0).abs() > 0.005;
            let split = separate_tracks(c.audio_tracks).filter(|_| rebalanced || c.audio_tracks == 2);
            match split {
                Some((game, mic)) => {
                    let _ = write!(
                        graph,
                        "[{input}:a:{game}]{prep},volume={}[ga{i}];[{input}:a:{mic}]{prep},volume={}[ma{i}];\
                         [ga{i}][ma{i}]amix=inputs=2:normalize=0:duration=longest,",
                        num(c.game_volume),
                        num(c.mic_volume)
                    );
                }
                None => {
                    let _ = write!(graph, "[{input}:a:0]{prep},");
                }
            }
            let mut f = String::from("asetpts=PTS-STARTPTS");
            for t in tempo_chain(c.speed) {
                let _ = write!(f, ",atempo={}", num(t));
            }
            if (c.volume - 1.0).abs() > 0.005 {
                let _ = write!(f, ",volume={}", num(c.volume));
            }
            let _ = write!(f, ",apad,atrim=duration={},asetpts=PTS-STARTPTS", num(d));
            if fade_in > 0.01 {
                let _ = write!(f, ",afade=t=in:st=0:d={}", num(fade_in));
            }
            if fade_out > 0.01 {
                let _ = write!(
                    f,
                    ",afade=t=out:st={}:d={}",
                    num(d - fade_out),
                    num(fade_out)
                );
            }
            let _ = write!(graph, "{f}[a{i}];");
        }
    }

    // Empty time on the timeline: black picture and silence.
    let blank = |graph: &mut String, name: &str, d: f64| {
        let _ = write!(
            graph,
            "color=c=black:s={fw}x{fh}:r={rate}:d={},format=yuv420p,setsar=1[{name}v];\
             anullsrc=r=48000:cl=stereo,atrim=duration={},aformat=sample_fmts=fltp:channel_layouts=stereo[{name}a];",
            num(d),
            num(d)
        );
    };
    let min_gap = 0.5 / fps;
    let mut vlast = "v0".to_string();
    let mut alast = "a0".to_string();
    let mut elapsed = doc.clips[0].duration();
    let lead = doc.clips[0].gap();
    if lead > min_gap {
        blank(&mut graph, "g0", lead);
        let _ = write!(
            graph,
            "[g0v][v0]concat=n=2:v=1:a=0,fps={rate}[vg0];[g0a][a0]concat=n=2:v=0:a=1[ag0];"
        );
        vlast = "vg0".into();
        alast = "ag0".into();
        elapsed += lead;
    }
    for i in 1..doc.clips.len() {
        let gap = doc.clips[i].gap();
        if gap > min_gap {
            blank(&mut graph, &format!("g{i}"), gap);
            let _ = write!(
                graph,
                "[{vlast}][g{i}v]concat=n=2:v=1:a=0,fps={rate}[vg{i}];\
                 [{alast}][g{i}a]concat=n=2:v=0:a=1[ag{i}];"
            );
            vlast = format!("vg{i}");
            alast = format!("ag{i}");
            elapsed += gap;
        }
        let overlap = doc.overlap(i);
        let kind = doc.clips[i].transition.xfade();
        match kind {
            Some(kind) if overlap > 1.5 / fps => {
                let _ = write!(
                    graph,
                    "[{vlast}][v{i}]xfade=transition={kind}:duration={}:offset={},fps={rate}[vx{i}];\
                     [{alast}][a{i}]acrossfade=d={}:c1=tri:c2=tri[ax{i}];",
                    num(overlap),
                    num(elapsed - overlap),
                    num(overlap)
                );
                elapsed += doc.clips[i].duration() - overlap;
            }
            _ => {
                let _ = write!(
                    graph,
                    "[{vlast}][v{i}]concat=n=2:v=1:a=0,fps={rate}[vx{i}];\
                     [{alast}][a{i}]concat=n=2:v=0:a=1[ax{i}];"
                );
                elapsed += doc.clips[i].duration();
            }
        }
        vlast = format!("vx{i}");
        alast = format!("ax{i}");
    }
    // Music or text can run past the last clip: keep going in black.
    let total = doc.duration().max(elapsed);
    if total - elapsed > min_gap {
        blank(&mut graph, "gend", total - elapsed);
        let _ = write!(
            graph,
            "[{vlast}][gendv]concat=n=2:v=1:a=0,fps={rate}[vgend];\
             [{alast}][genda]concat=n=2:v=0:a=1[agend];"
        );
        vlast = "vgend".into();
        alast = "agend".into();
    }

    // Pictures sit on the video and under the text. An animated one comes
    // in already decoded at the export rate (see `run`) and loops for as
    // long as its timeline item lasts.
    for (n, o) in doc.images.iter().enumerate() {
        let start = o.start.max(0.0);
        let length = o.duration.min(total - start);
        if length <= 0.02 || o.opacity <= 0.001 {
            continue;
        }
        let (x, y, w, h) = o.rect(fw, fh);
        let looped = pictures.iter().find(|p| p.id == o.id);
        let mut f = match looped {
            Some(p) => {
                a.extend(args(["-stream_loop", "-1", "-i"]));
                a.push(p.file.to_string_lossy().into_owned());
                let input = inputs;
                inputs += 1;
                format!(
                    "[{input}:v:0]format=rgba,trim=start={}:duration={},setpts=PTS-STARTPTS",
                    num(o.offset.max(0.0)),
                    num(length)
                )
            }
            None => {
                a.extend(args(["-i", &o.path]));
                let input = inputs;
                inputs += 1;
                format!(
                    "[{input}:v:0]format=rgba,scale={w}:{h}:flags=bicubic,loop=loop=-1:size=1:start=0,\
                     setpts=N/({rate})/TB,fps={rate},trim=duration={}",
                    num(length)
                )
            }
        };
        if o.opacity < 0.999 {
            let _ = write!(f, ",colorchannelmixer=aa={}", num(o.opacity));
        }
        let fade = o.fade.min(length / 2.0);
        if fade > 0.01 {
            let _ = write!(
                f,
                ",fade=t=in:st=0:d={}:alpha=1,fade=t=out:st={}:d={}:alpha=1",
                num(fade),
                num(length - fade),
                num(fade)
            );
        }
        let _ = write!(
            f,
            ",setpts=PTS+{}/TB[p{n}];[{vlast}][p{n}]overlay=x={x}:y={y}:eof_action=pass:\
             enable='between(t,{},{})'[vp{n}];",
            num(start),
            num(start),
            num(start + length)
        );
        graph += &f;
        vlast = format!("vp{n}");
    }

    for (n, t) in texts.iter().enumerate() {
        let Some(o) = doc.texts.iter().find(|o| o.id == t.id) else {
            continue;
        };
        let start = o.start.max(0.0);
        let length = o.duration.min(total - start);
        if length <= 0.02 {
            continue;
        }
        a.push("-i".into());
        a.push(t.image.to_string_lossy().into_owned());
        let input = inputs;
        inputs += 1;
        let w = ((t.w * fw as f64).round() as i64).max(1);
        let h = ((t.h * fh as f64).round() as i64).max(1);
        let x = (t.x * fw as f64).round() as i64;
        let y = (t.y * fh as f64).round() as i64;
        let fade = o.fade.min(length / 2.0);
        let mut f = format!(
            "[{input}:v:0]format=rgba,scale={w}:{h}:flags=bicubic,loop=loop=-1:size=1:start=0,\
             setpts=N/({rate})/TB,fps={rate},trim=duration={}",
            num(length)
        );
        if fade > 0.01 {
            let _ = write!(
                f,
                ",fade=t=in:st=0:d={}:alpha=1,fade=t=out:st={}:d={}:alpha=1",
                num(fade),
                num(length - fade),
                num(fade)
            );
        }
        let _ = write!(
            f,
            ",setpts=PTS+{}/TB[t{n}];[{vlast}][t{n}]overlay=x={x}:y={y}:eof_action=pass:\
             enable='between(t,{},{})'[vt{n}];",
            num(start),
            num(start),
            num(start + length)
        );
        graph += &f;
        vlast = format!("vt{n}");
    }

    let mut mix = vec![alast.clone()];
    for (n, m) in doc.music.iter().enumerate() {
        let length = m.duration.min(total - m.start);
        if length <= 0.05 || m.volume <= 0.001 {
            continue;
        }
        if m.source_duration > 0.0 && m.offset + length > m.source_duration + 0.05 {
            a.extend(args(["-stream_loop", "-1"]));
        }
        a.extend(args([
            "-ss",
            &num(m.offset.max(0.0)),
            "-t",
            &num(length + 0.2),
            "-i",
            &m.path,
        ]));
        let input = inputs;
        inputs += 1;
        let fade_in = m.fade_in.min(length / 2.0);
        let fade_out = m.fade_out.min(length / 2.0);
        let delay = (m.start.max(0.0) * 1000.0).round() as i64;
        let mut f = format!(
            "[{input}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,\
             asetpts=PTS-STARTPTS,atrim=duration={},volume={}",
            num(length),
            num(m.volume)
        );
        if fade_in > 0.01 {
            let _ = write!(f, ",afade=t=in:st=0:d={}", num(fade_in));
        }
        if fade_out > 0.01 {
            let _ = write!(
                f,
                ",afade=t=out:st={}:d={}",
                num(length - fade_out),
                num(fade_out)
            );
        }
        let _ = write!(f, ",adelay={delay}:all=1[m{n}];");
        graph += &f;
        mix.push(format!("m{n}"));
    }
    if mix.len() > 1 {
        for l in &mix {
            let _ = write!(graph, "[{l}]");
        }
        let _ = write!(
            graph,
            "amix=inputs={}:normalize=0:duration=first,volume={},alimiter=limit=0.97:level=0[aout];",
            mix.len(),
            num(doc.master_volume)
        );
    } else {
        let _ = write!(
            graph,
            "[{alast}]volume={},alimiter=limit=0.97:level=0[aout];",
            num(doc.master_volume)
        );
    }
    let _ = write!(graph, "[{vlast}]format=yuv420p,setsar=1[vout]");

    a.extend(args(["-filter_complex", &graph]));
    a.extend(args(["-map", "[vout]", "-map", "[aout]"]));
    a.extend(args(["-t", &num(total), "-r", &rate]));
    a.extend(encoder.export_arguments(video_kbps(doc, s)));
    a.extend(args(["-g", &format!("{}", fps.round().max(1.0) as u32)]));
    a.extend(args([
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-colorspace",
        "bt709",
        "-color_range",
        "tv",
    ]));
    if s.format == Format::Webm {
        a.extend(args(["-c:a", "libopus", "-b:a", "160k", "-f", "webm"]));
    } else {
        a.extend(args([
            "-c:a",
            "aac",
            "-b:a",
            &format!("{AUDIO_KBPS}k"),
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ]));
    }
    a.push(out.to_string_lossy().into_owned());
    Ok(Plan {
        args: a,
        duration: total,
        fps,
    })
}

fn crop_only(c: &TimelineClip) -> String {
    if c.crop.w > 0.9995 && c.crop.h > 0.9995 {
        return String::new();
    }
    format!(
        "crop=w=iw*{:.5}:h=ih*{:.5}:x=iw*{:.5}:y=ih*{:.5}:exact=0,",
        c.crop.w, c.crop.h, c.crop.x, c.crop.y
    )
}

fn covers(c: &TimelineClip, fw: u32, fh: u32) -> bool {
    let p = placement(c, fw, fh);
    p.x <= 1 && p.y <= 1 && p.x + p.w >= fw as i64 - 1 && p.y + p.h >= fh as i64 - 1
}

fn tempo_chain(speed: f64) -> Vec<f64> {
    let mut s = speed.clamp(0.05, 16.0);
    let mut out = Vec::new();
    if (s - 1.0).abs() < 0.001 {
        return out;
    }
    while s > 2.0 {
        out.push(2.0);
        s /= 2.0;
    }
    while s < 0.5 {
        out.push(0.5);
        s /= 0.5;
    }
    out.push(s);
    out
}

pub fn run(
    tools: &Tools,
    doc: &ProjectDoc,
    s: &ExportSettings,
    texts: &[RenderedText],
    out: &Path,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f64, Progress),
) -> Result<Encoder> {
    let sources = doc.clips.iter().map(|c| &c.path);
    let sources = sources.chain(doc.music.iter().map(|m| &m.path));
    for path in sources.chain(doc.images.iter().map(|i| &i.path)) {
        if !Path::new(path).is_file() {
            bail!("A source file is missing: {path}");
        }
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let part = out.with_file_name(name);

    let pictures = loop_pictures(tools, doc, s, &part, cancel);
    let pictures = match pictures {
        Ok(p) => p,
        Err(e) => {
            remove_pictures(&part, doc.images.len());
            return Err(e);
        }
    };
    let result = encode(tools, doc, s, texts, &pictures, out, &part, cancel, &mut on_progress);
    remove_pictures(&part, doc.images.len());
    result
}

fn picture_file(part: &Path, n: usize) -> PathBuf {
    let mut name = part.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".pic{n}.mkv"));
    part.with_file_name(name)
}

fn remove_pictures(part: &Path, count: usize) {
    for n in 0..count {
        let _ = std::fs::remove_file(picture_file(part, n));
    }
}

/// Decodes each animated picture once, scaled to its size in the frame and
/// at the export frame rate, so the GIF's own frame delays are kept and the
/// export only has to loop a small lossless file.
fn loop_pictures(
    tools: &Tools,
    doc: &ProjectDoc,
    s: &ExportSettings,
    part: &Path,
    cancel: &CancelToken,
) -> Result<Vec<LoopedPicture>> {
    let (fw, fh) = doc.frame_size(s.resolution);
    let rate = num(output_fps(doc, s));
    let mut out = Vec::new();
    for (n, o) in doc.images.iter().enumerate() {
        if !o.animated || o.duration <= 0.02 || o.opacity <= 0.001 {
            continue;
        }
        let (_, _, w, h) = o.rect(fw, fh);
        let file = picture_file(part, n);
        let mut a = args(["-v", "error", "-y", "-nostats", "-progress", "pipe:1", "-i", &o.path]);
        a.extend(args([
            "-vf",
            &format!("format=rgba,scale={w}:{h}:flags=bicubic,fps={rate},format=bgra"),
            "-an",
            "-c:v",
            "ffv1",
            "-f",
            "matroska",
        ]));
        a.push(file.to_string_lossy().into_owned());
        if let Err(e) = run_with_progress(&tools.ffmpeg, &a, cancel, |_| {}) {
            if cancel.is_cancelled() {
                return Err(e);
            }
            bail!("Could not read the picture {}: {e}", o.path);
        }
        out.push(LoopedPicture {
            id: o.id.clone(),
            file,
        });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn encode(
    tools: &Tools,
    doc: &ProjectDoc,
    s: &ExportSettings,
    texts: &[RenderedText],
    pictures: &[LoopedPicture],
    out: &Path,
    part: &Path,
    cancel: &CancelToken,
    on_progress: &mut impl FnMut(f64, Progress),
) -> Result<Encoder> {
    let part = part.to_path_buf();
    let mut attempt = |encoder: Encoder| -> Result<()> {
        let plan = plan(doc, s, texts, pictures, &encoder, &part)?;
        log::info!("export {} with {}", out.display(), encoder.name);
        run_with_progress(&tools.ffmpeg, &plan.args, cancel, |p| {
            on_progress((p.seconds / plan.duration).clamp(0.0, 1.0), p)
        })
    };
    let mut encoder = choose_encoder(tools, s);
    let mut result = attempt(encoder);
    if result.is_err() && encoder.hardware && !cancel.is_cancelled() {
        log::warn!("{} failed, retrying in software", encoder.name);
        encoder = match s.format {
            Format::H264 => encoders::software(Codec::H264),
            Format::Hevc => encoders::software(Codec::Hevc),
            Format::Webm => encoders::software(Codec::Vp9),
        };
        result = attempt(encoder);
    }
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, out)?;
    Ok(encoder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Crop, Transition};

    fn clip(id: &str, len: f64) -> TimelineClip {
        TimelineClip {
            id: id.into(),
            path: "x.mp4".into(),
            width: 1920.0,
            height: 1080.0,
            fps: 60.0,
            audio_tracks: 1,
            start: 0.0,
            end: len,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            game_volume: 1.0,
            mic_volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            crop: Crop::default(),
            fit: Fit::Fit,
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            transition: Transition::default(),
            color: Default::default(),
            lut: String::new(),
            lut_strength: 1.0,
            lut_file: None,
            gap: 0.0,
        }
    }

    fn doc(clips: Vec<TimelineClip>) -> ProjectDoc {
        ProjectDoc {
            aspect: "16:9".into(),
            background: Background::Black,
            clips,
            texts: vec![],
            music: vec![],
            images: vec![],
            master_volume: 1.0,
            motion_blur: Default::default(),
        }
    }

    #[test]
    fn transitions_shorten_the_timeline() {
        let mut b = clip("b", 4.0);
        b.transition = Transition {
            kind: "crossfade".into(),
            duration: 1.0,
        };
        let d = doc(vec![clip("a", 4.0), b]);
        assert!((d.duration() - 7.0).abs() < 1e-9);
    }

    #[test]
    fn a_transition_never_eats_more_than_half_a_clip() {
        let mut b = clip("b", 1.0);
        b.transition = Transition {
            kind: "wipeLeft".into(),
            duration: 5.0,
        };
        let d = doc(vec![clip("a", 4.0), b]);
        assert_eq!(d.overlap(1), 0.5);
    }

    #[test]
    fn placement_matches_fit_and_fill() {
        let c = clip("a", 1.0);
        assert_eq!(
            placement(&c, 1080, 1920),
            Placement {
                x: 0,
                y: 656,
                w: 1080,
                h: 608
            }
        );
        let mut f = clip("a", 1.0);
        f.fit = Fit::Fill;
        let p = placement(&f, 1080, 1920);
        assert_eq!((p.h, p.y), (1920, 0));
        assert!(p.x < 0);
    }

    #[test]
    fn speed_is_split_into_gentle_steps() {
        assert!(tempo_chain(1.0).is_empty());
        assert_eq!(tempo_chain(4.0), vec![2.0, 2.0]);
        assert_eq!(tempo_chain(0.25), vec![0.5, 0.5]);
    }

    #[test]
    fn frame_sizes_name_the_short_side() {
        let mut d = doc(vec![clip("a", 1.0)]);
        assert_eq!(d.frame_size(1080), (1920, 1080));
        d.aspect = "9:16".into();
        assert_eq!(d.frame_size(1080), (1080, 1920));
        d.aspect = "1:1".into();
        assert_eq!(d.frame_size(720), (720, 720));
    }

    #[test]
    fn motion_blur_blends_what_falls_into_one_frame() {
        let mut fast = clip("a", 5.0);
        fast.fps = 120.0;
        let mut doc = doc(vec![fast]);
        let c = doc.clips[0].clone();
        assert_eq!(blend_filter(&doc, &c, 60.0), "");
        doc.motion_blur.enabled = true;
        assert_eq!(blend_filter(&doc, &c, 60.0), ",tmix=frames=2");
        assert_eq!(blend_filter(&doc, &c, 30.0), ",tmix=frames=4");
        doc.motion_blur.weighting = "smooth".into();
        let f = blend_filter(&doc, &c, 30.0);
        assert!(f.starts_with(",tmix=frames=4:weights='") && f.ends_with('\''), "{f}");
        let mut slow = c.clone();
        slow.fps = 60.0;
        assert_eq!(blend_filter(&doc, &slow, 60.0), "");
        assert_eq!(output_fps(&doc, &ExportSettings { resolution: 1080, fps: 0, format: Format::H264, quality: Quality::High, bitrate_kbps: 0, hardware: true }), 60.0);
        assert_eq!(doc.motion_blur.frames(120.0, 2.0), 4);
    }

    fn settings(resolution: u32, fps: u32) -> ExportSettings {
        ExportSettings {
            resolution,
            fps,
            format: Format::H264,
            quality: Quality::High,
            bitrate_kbps: 0,
            hardware: true,
        }
    }

    #[test]
    fn original_keeps_the_source_size_and_rate() {
        let mut c = clip("a", 2.0);
        (c.width, c.height, c.fps) = (2560.0, 1440.0, 94.3);
        let mut d = doc(vec![c.clone()]);
        assert_eq!(d.frame_size(0), (2560, 1440));
        assert_eq!(output_fps(&d, &settings(0, 0)), 120.0);
        // a maximized window recording keeps its pixels and gets bars
        c.height = 1370.0;
        d.clips = vec![c];
        assert_eq!(d.frame_size(0), (2560, 1440));
        d.aspect = "9:16".into();
        assert_eq!(d.frame_size(0), (770, 1368));
        assert_eq!(source_rate(59.7), 60.0);
        assert_eq!(source_rate(29.97), 30.0);
        assert_eq!(source_rate(0.0), 60.0);
        // the matching size gets at least what the recorder used
        let mut c = clip("a", 2.0);
        (c.width, c.height, c.fps) = (2560.0, 1440.0, 119.3);
        assert!(video_kbps(&doc(vec![c]), &settings(0, 0)) >= 64_500);
    }

    #[test]
    fn gaps_and_music_set_the_length() {
        let mut b = clip("b", 2.0);
        b.gap = 1.5;
        b.transition = Transition {
            kind: "crossfade".into(),
            duration: 1.0,
        };
        let mut d = doc(vec![clip("a", 2.0), b]);
        assert_eq!(d.overlap(1), 0.0);
        assert_eq!(d.starts(), vec![0.0, 3.5]);
        assert!((d.duration() - 5.5).abs() < 1e-9);
        d.music.push(crate::project::MusicClip {
            id: "m".into(),
            path: "m.mp3".into(),
            start: 0.0,
            offset: 0.0,
            duration: 9.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            source_duration: 9.0,
        });
        assert!((d.video_end() - 5.5).abs() < 1e-9);
        assert!((d.duration() - 9.0).abs() < 1e-9);
        let enc = encoders::software(Codec::H264);
        let p = plan(&d, &settings(720, 30), &[], &[], &enc, Path::new("o.mp4")).unwrap();
        assert!((p.duration - 9.0).abs() < 1e-9);
        let at = p.args.iter().position(|x| x == "-filter_complex").unwrap();
        let graph = &p.args[at + 1];
        assert!(graph.contains("color=c=black:s=1280x720:r=30.00000:d=1.50000"), "{graph}");
        assert!(graph.contains("d=3.50000"), "{graph}");
        assert!(graph.contains("[m0]amix"), "{graph}");
    }

    fn picture(id: &str, animated: bool) -> crate::project::ImageOverlay {
        serde_json::from_value(serde_json::json!({
            "id": id, "path": format!("{id}.gif"), "start": 1.0, "duration": 6.0,
            "in": 0.25, "animated": animated, "opacity": 0.5, "fade": 0.5
        }))
        .unwrap()
    }

    #[test]
    fn pictures_go_over_the_video_and_under_the_text() {
        let mut d = doc(vec![clip("a", 4.0)]);
        d.images.push(picture("still", false));
        d.images.push(picture("gif", true));
        d.texts.push(
            serde_json::from_value(serde_json::json!({
                "id": "t", "text": "hi", "start": 0.0, "duration": 2.0
            }))
            .unwrap(),
        );
        let texts = [RenderedText {
            id: "t".into(),
            image: "t.png".into(),
            x: 0.1,
            y: 0.1,
            w: 0.2,
            h: 0.1,
        }];
        let looped = [LoopedPicture {
            id: "gif".into(),
            file: "gif.mkv".into(),
        }];
        let enc = encoders::software(Codec::H264);
        let p = plan(&d, &settings(720, 30), &texts, &looped, &enc, Path::new("o.mp4")).unwrap();
        // The picture runs past the clip, so the export lasts until it ends.
        assert!((p.duration - 7.0).abs() < 1e-9);
        let loop_at = p.args.iter().position(|x| x == "-stream_loop").unwrap();
        assert_eq!(p.args[loop_at + 3], "gif.mkv");
        assert!(p.args.iter().any(|x| x == "still.gif"));
        let at = p.args.iter().position(|x| x == "-filter_complex").unwrap();
        let graph = &p.args[at + 1];
        // A still is held for its length; the animation starts at its in point.
        assert!(graph.contains("loop=loop=-1:size=1"), "{graph}");
        assert!(graph.contains("trim=start=0.25000:duration=6.00000"), "{graph}");
        assert!(graph.contains("colorchannelmixer=aa=0.50000"), "{graph}");
        assert!(graph.contains("enable='between(t,1.00000,7.00000)'[vp1]"), "{graph}");
        let pictures = graph.find("[vp1]").unwrap();
        let text = graph.find("[vt0]").unwrap();
        assert!(pictures < text, "{graph}");
    }

    #[test]
    fn colour_changes_only_when_asked() {
        let neutral = crate::project::ColorAdjust::default();
        assert_eq!(color_filter(&neutral), "");
        let mono = crate::project::ColorAdjust { saturation: 0.0, ..neutral };
        let f = color_filter(&mono);
        assert!(f.contains("u=128+(val-128)*0.00000:") && f.ends_with("v=128+(val-128)*0.00000"), "{f}");
    }

    #[test]
    fn a_look_is_used_only_once_it_is_baked_and_shows() {
        let mut c: TimelineClip =
            serde_json::from_str(r#"{"id":"a","path":"x.mp4","in":0,"out":2,"lut":"teal"}"#).unwrap();
        // Not baked into a file yet: nothing.
        assert_eq!(look_filter(&c), "");
        c.lut_file = Some(r"C:\x\lut0.cube".into());
        assert_eq!(look_filter(&c), ",format=gbrp16le,lut3d=file=C\\\\:/x/lut0.cube:interp=trilinear,format=yuv444p");
        c.lut_strength = 0.0;
        assert_eq!(look_filter(&c), "");
    }

    /// The whole export, end to end: a clip with an orange half and a teal half, exported to
    /// H.264 with no look, with a red/blue swap look, and with the swap at half strength.
    /// The exported frames are read back and compared with what the table says.
    #[test]
    fn an_exported_clip_shows_its_look() {
        let ffmpeg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\ffmpeg\ffmpeg.exe");
        if !ffmpeg.exists() {
            eprintln!("skipped: no bundled FFmpeg");
            return;
        }
        let tools = Tools { ffmpeg: ffmpeg.clone() };
        let dir = std::env::temp_dir().join(format!("hindsight-lut-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mkv");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0xC03020:s=160x180:r=30:d=1", "-f", "lavfi", "-i", "color=c=0x1E7890:s=160x180:r=30:d=1"])
            .args(["-filter_complex", "[0][1]hstack,format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-c:v", "ffv1"])
            .arg(&src)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let n = 17usize;
        let v = |x: usize| x as f64 / (n - 1) as f64;
        let mut swap = format!("LUT_3D_SIZE {n}\n");
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let _ = writeln!(swap, "{} {} {}", v(b), v(g), v(r));
                }
            }
        }
        let lut = dir.join("swap.cube");
        std::fs::write(&lut, swap).unwrap();
        let settings: ExportSettings =
            serde_json::from_str(r#"{"resolution":180,"fps":30,"format":"h264","quality":"high","hardware":false}"#).unwrap();
        let export = |name: &str, look: Option<&Path>| -> ([i32; 3], [i32; 3]) {
            let mut doc: ProjectDoc = serde_json::from_value(serde_json::json!({
                "aspect": "16:9",
                "clips": [{"id": "a", "path": src.to_string_lossy(), "width": 320, "height": 180, "fps": 30, "in": 0, "out": 1}]
            }))
            .unwrap();
            if let Some(file) = look {
                doc.clips[0].lut = "x".into();
                doc.clips[0].lut_file = Some(file.to_string_lossy().into_owned());
            }
            let out = dir.join(name);
            run(&tools, &doc, &settings, &[], &out, &CancelToken::default(), |_, _| {}).unwrap();
            let frame = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&out)
                .args(["-vf", "select=eq(n\\,15),format=rgb24", "-frames:v", "1", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            assert!(frame.status.success(), "{}", String::from_utf8_lossy(&frame.stderr));
            let (w, _h) = doc.frame_size(180);
            let at = |x: usize| {
                let p = &frame.stdout[(90 * w as usize + x) * 3..][..3];
                [p[0] as i32, p[1] as i32, p[2] as i32]
            };
            (at(w as usize / 2 - 80), at(w as usize / 2 + 80))
        };
        let plain = export("plain.mp4", None);
        let swapped = export("swap.mp4", Some(&lut));
        let half = {
            let mut t = String::from("LUT_3D_SIZE 17\n");
            for b in 0..n {
                for g in 0..n {
                    for r in 0..n {
                        let m = (v(r) + v(b)) / 2.0;
                        let _ = writeln!(t, "{m} {} {m}", v(g));
                    }
                }
            }
            std::fs::write(&lut, t).unwrap();
            export("half.mp4", Some(&lut))
        };
        let source = {
            let frame = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&src)
                .args(["-vf", "select=eq(n\\,15),format=rgb24", "-frames:v", "1", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            let at = |x: usize| {
                let p = &frame.stdout[(90 * 320 + x) * 3..][..3];
                [p[0] as i32, p[1] as i32, p[2] as i32]
            };
            (at(80), at(240))
        };
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("orange: plain {:?}, swapped {:?}, half {:?}", plain.0, swapped.0, half.0);
        eprintln!("teal:   plain {:?}, swapped {:?}, half {:?}", plain.1, swapped.1, half.1);
        let near = |a: [i32; 3], b: [i32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() <= 3);
        for (p, s, h) in [(plain.0, swapped.0, half.0), (plain.1, swapped.1, half.1)] {
            assert!(near(s, [p[2], p[1], p[0]]), "plain {p:?}, swapped {s:?}");
            let m = (p[0] + p[2]) / 2;
            assert!(near(h, [m, p[1], m]), "plain {p:?}, half {h:?}");
        }
        // And the plain export kept the source colours.
        assert!(near(plain.0, source.0) && near(plain.1, source.1), "{plain:?} {source:?}");
    }

    #[test]
    fn odd_paths_are_escaped_for_the_filter_graph() {
        assert_eq!(filter_path(r"C:\a b\it's[1],x;y.cube"), r"C\\:/a b/it\\\'s\[1\]\,x\;y.cube");
    }

    /// Real frames through the bundled FFmpeg: a red/blue swap LUT at full and half strength,
    /// from a path with a colon, quote, brackets, comma and semicolon in it, turns a known
    /// orange into the colours the table says, within 2 levels.
    #[test]
    fn a_lut_changes_exported_frames_as_the_table_says() {
        let ffmpeg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\ffmpeg\ffmpeg.exe");
        if !ffmpeg.exists() {
            eprintln!("skipped: no bundled FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("hindsight lut [it's], ok; {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = 17usize;
        let mut cube = format!("LUT_3D_SIZE {n}\n");
        let mut half = cube.clone();
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let v = |x: usize| x as f64 / (n - 1) as f64;
                    let _ = writeln!(cube, "{} {} {}", v(b), v(g), v(r));
                    let m = |a: usize, z: usize| (v(a) + v(z)) / 2.0;
                    let _ = writeln!(half, "{} {} {}", m(r, b), v(g), m(b, r));
                }
            }
        }
        let run = |table: &str, name: &str| -> [i32; 3] {
            let file = dir.join(name);
            std::fs::write(&file, table).unwrap();
            let mut clip: TimelineClip =
                serde_json::from_str(r#"{"id":"a","path":"x.mp4","in":0,"out":2,"lut":"x"}"#).unwrap();
            clip.lut_file = Some(file.to_string_lossy().into_owned());
            let graph = format!(
                "color=c=0xC03020:s=64x64:d=0.2,format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv{},format=rgb24[o]",
                look_filter(&clip)
            );
            let out = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-filter_complex", &graph, "-map", "[o]", "-frames:v", "1", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let p = &out.stdout[(32 * 64 + 32) * 3..][..3];
            [p[0] as i32, p[1] as i32, p[2] as i32]
        };
        let plain = {
            let graph = "color=c=0xC03020:s=64x64:d=0.2,format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv,format=rgb24[o]";
            let out = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-filter_complex", graph, "-map", "[o]", "-frames:v", "1", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            let p = &out.stdout[(32 * 64 + 32) * 3..][..3];
            [p[0] as i32, p[1] as i32, p[2] as i32]
        };
        let swapped = run(&cube, "swap.cube");
        let blended = run(&half, "half.cube");
        let _ = std::fs::remove_dir_all(&dir);
        let near = |a: [i32; 3], b: [i32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() <= 2);
        assert!(near(swapped, [plain[2], plain[1], plain[0]]), "plain {plain:?}, swapped {swapped:?}");
        let mid = (plain[0] + plain[2]) / 2;
        assert!(near(blended, [mid, plain[1], mid]), "plain {plain:?}, half {blended:?}");
    }
}
