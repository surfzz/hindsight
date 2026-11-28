use hindsight_engine::audio::sessions::{self, Outputs};
use hindsight_engine::targets;
use hindsight_store::settings::AppRule;
use hindsight_store::Settings;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::Duration;

pub fn gain(volume: u32, muted: bool) -> f32 {
    if muted {
        0.0
    } else {
        volume.min(100) as f32 / 100.0
    }
}

pub fn recording_gains(s: &Settings) -> HashMap<String, f32> {
    s.audio
        .apps
        .iter()
        .filter(|r| !r.live && (r.muted || r.volume < 100))
        .map(|r| (r.exe.to_lowercase(), gain(r.volume, r.muted)))
        .collect()
}

pub fn prepare(previous: &Settings, next: &mut Settings) {
    for rule in next.audio.apps.iter_mut() {
        rule.exe = rule.exe.to_lowercase();
        let was_live = previous
            .audio
            .apps
            .iter()
            .any(|r| r.exe.eq_ignore_ascii_case(&rule.exe) && r.live);
        if rule.live && !was_live && rule.before.is_none() {
            rule.before = sessions::mixer(&rule.exe).map(|(level, muted)| (level_to_volume(level), muted));
        }
        if !rule.live {
            rule.before = None;
        }
    }
}

fn level(volume: u32) -> f32 {
    gain(volume, false)
}

fn level_to_volume(level: f32) -> u32 {
    (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

enum Message {
    Apply(Box<Settings>, Box<Settings>),
}

fn keeper() -> &'static Mutex<Option<Sender<Message>>> {
    static KEEPER: OnceLock<Mutex<Option<Sender<Message>>>> = OnceLock::new();
    KEEPER.get_or_init(|| Mutex::new(None))
}

pub fn start(settings: &Settings) {
    let (tx, rx) = channel::<Message>();
    *keeper().lock() = Some(tx);
    let mut rules: Vec<AppRule> = settings.audio.apps.iter().filter(|r| r.live).cloned().collect();
    let spawned = std::thread::Builder::new()
        .name("app-volume".into())
        .spawn(move || loop {
            for r in &rules {
                let n = sessions::set_mixer(&r.exe, level(r.volume), r.muted);
                if n > 0 {
                    log::info!("audio: set {} to {}%{} in the Windows mixer", r.exe, r.volume, if r.muted { ", muted" } else { "" });
                }
            }
            let wait = if rules.is_empty() { Duration::from_secs(3600) } else { Duration::from_secs(3) };
            let mut latest = match rx.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            while let Ok(m) = rx.try_recv() {
                latest = Some(m);
            }
            if let Some(Message::Apply(previous, next)) = latest {
                restore(&previous, &next);
                rules = next.audio.apps.iter().filter(|r| r.live).cloned().collect();
            }
        });
    if let Err(e) = spawned {
        log::warn!("app volumes: {e}");
    }
}

pub fn apply(previous: &Settings, next: &Settings) {
    if previous.audio.apps == next.audio.apps {
        return;
    }
    if let Some(tx) = keeper().lock().as_ref() {
        let _ = tx.send(Message::Apply(Box::new(previous.clone()), Box::new(next.clone())));
    }
}

fn restore(previous: &Settings, next: &Settings) {
    for old in previous.audio.apps.iter().filter(|r| r.live) {
        let still = next
            .audio
            .apps
            .iter()
            .any(|r| r.exe.eq_ignore_ascii_case(&old.exe) && r.live);
        if !still {
            let (volume, muted) = old.before.unwrap_or((100, false));
            sessions::set_mixer(&old.exe, level(volume), muted);
            log::info!("audio: gave {} its mixer volume back ({volume}%)", old.exe);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioApp {
    pub exe: String,
    pub name: String,
    pub icon: Option<String>,
    pub playing: bool,
    pub present: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioApps {
    pub apps: Vec<AudioApp>,
    pub per_app: bool,
}

pub fn list(s: &Settings) -> AudioApps {
    let own = std::process::id();
    let mut apps: Vec<AudioApp> = Vec::new();
    for session in sessions::list(&Outputs::All) {
        if session.pid == own || session.exe.is_empty() || session.exe == "audiodg.exe" {
            continue;
        }
        match apps.iter_mut().find(|a| a.exe == session.exe) {
            Some(a) => a.playing |= session.active,
            None => {
                let path = session.path.clone().unwrap_or_default();
                apps.push(AudioApp {
                    name: targets::app_name(&path),
                    icon: icon(&path),
                    exe: session.exe.clone(),
                    playing: session.active,
                    present: true,
                });
            }
        }
    }
    for rule in &s.audio.apps {
        if !apps.iter().any(|a| a.exe.eq_ignore_ascii_case(&rule.exe)) {
            apps.push(AudioApp {
                exe: rule.exe.clone(),
                name: rule.name.clone(),
                icon: icons().lock().get(&rule.exe).cloned().flatten(),
                playing: false,
                present: false,
            });
        }
    }
    apps.sort_by_key(|a| (!a.playing, !a.present, a.name.to_lowercase()));
    AudioApps {
        apps,
        per_app: sessions::per_app_supported(),
    }
}

fn icons() -> &'static Mutex<HashMap<String, Option<String>>> {
    static ICONS: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    ICONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn icon(path: &Path) -> Option<String> {
    let exe = path.file_name()?.to_string_lossy().to_lowercase();
    if let Some(known) = icons().lock().get(&exe) {
        return known.clone();
    }
    let made = extract_icon(path).map(|(rgba, w, h)| {
        format!("data:image/png;base64,{}", crate::imaging::base64(&crate::imaging::png(&rgba, w, h)))
    });
    icons().lock().insert(exe, made.clone());
    made
}

fn extract_icon(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut large = HICON::default();
        if ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut large), None, 1) == 0 || large.is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let got = GetIconInfo(large, &mut info).is_ok();
        let result = (|| {
            if !got || info.hbmColor.is_invalid() {
                return None;
            }
            let mut bm = BITMAP::default();
            GetObjectW(info.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
            let (w, h) = (bm.bmWidth.max(1) as u32, bm.bmHeight.max(1) as u32);
            let read = |bitmap| {
                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let dc = CreateCompatibleDC(None);
                let lines = GetDIBits(dc, bitmap, 0, h, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
                let _ = DeleteDC(dc);
                (lines > 0).then_some(buf)
            };
            let mut bgra = read(info.hbmColor)?;
            if bgra.chunks_exact(4).all(|p| p[3] == 0) {
                let mask = read(info.hbmMask);
                for (i, p) in bgra.chunks_exact_mut(4).enumerate() {
                    let clear = mask.as_ref().is_some_and(|m| m[i * 4] > 127);
                    p[3] = if clear { 0 } else { 255 };
                }
            }
            for p in bgra.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            Some((bgra, w, h))
        })();
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
        let _ = DestroyIcon(large);
        result
    }
}

#[allow(dead_code)]
fn path_of(exe: &str) -> Option<PathBuf> {
    sessions::list(&Outputs::All)
        .into_iter()
        .find(|s| s.exe == exe)
        .and_then(|s| s.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recording_rules_reach_the_recorder() {
        let mut s = Settings::default();
        s.audio.apps = vec![
            AppRule { exe: "Discord.exe".into(), volume: 50, ..Default::default() },
            AppRule { exe: "spotify.exe".into(), muted: true, ..Default::default() },
            AppRule { exe: "chrome.exe".into(), volume: 30, live: true, ..Default::default() },
            AppRule { exe: "game.exe".into(), ..Default::default() },
        ];
        let g = recording_gains(&s);
        assert_eq!(g.len(), 2);
        assert_eq!(g["discord.exe"], 0.5);
        assert_eq!(g["spotify.exe"], 0.0);
    }
}
