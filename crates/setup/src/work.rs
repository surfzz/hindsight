use crate::sys;
use hindsight_setup::payload::{self, Crc, Decompressor, Index};
use crate::progress::Shared;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP: &str = "hindsight.exe";
const UNINSTALLER: &str = "uninstall.exe";
const FRESH: &str = ".hsnew";
const KNOWN: &[&str] = &[
    "hindsight.exe",
    "WebView2Loader.dll",
    "LICENSE.txt",
    "ffmpeg/ffmpeg.exe",
    "ffmpeg/ffprobe.exe",
    "ffmpeg/LICENSE.txt",
    "licenses/distortion-waves.txt",
];

pub struct Plan {
    pub dest: PathBuf,
    pub desktop: bool,
    pub update: bool,
}

fn rel(dest: &Path, name: &str) -> PathBuf {
    name.split('/').fold(dest.to_path_buf(), |p, s| p.join(s))
}

fn writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|_| denied(dir))?;
    let probe = dir.join(format!(".hindsight-{}", std::process::id()));
    std::fs::write(&probe, b"").map_err(|_| denied(dir))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

fn denied(dir: &Path) -> String {
    format!("Can't write to {}. Choose another folder.", dir.display())
}

fn replace(from: &Path, to: &Path) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..40 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("Could not replace {}: {last}", to.display()))
}

fn remove_files(dir: &Path, names: &[String]) {
    for n in names {
        let p = rel(dir, n);
        if p.is_file() {
            let _ = std::fs::remove_file(&p);
        }
        let mut d = p.parent().map(Path::to_path_buf);
        while let Some(parent) = d {
            if parent == dir || std::fs::remove_dir(&parent).is_err() {
                break;
            }
            d = parent.parent().map(Path::to_path_buf);
        }
    }
}

fn known() -> Vec<String> {
    KNOWN.iter().map(|s| s.to_string()).collect()
}

fn remove_old_menu() {
    if let Some(programs) = sys::programs() {
        let old = programs.join("Hindsight");
        for name in ["Hindsight.lnk", "Uninstall Hindsight.lnk"] {
            let _ = std::fs::remove_file(old.join(name));
        }
        let _ = std::fs::remove_dir(old);
    }
}

fn remove_stale_uninstallers() {
    if let Ok(dir) = std::fs::read_dir(sys::temp()) {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("hindsight-uninstall-") && name.ends_with(".tmp") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub fn install(plan: &Plan, shared: &Shared) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = std::fs::read(&exe).map_err(|e| format!("The installer could not read itself: {e}"))?;
    let offset = payload::locate(&file).ok_or("The installer is damaged. Download it again.")?;
    let index = payload::read_index(&file[offset..]).ok_or("The installer is damaged. Download it again.")?;
    let previous = sys::installed_at();
    let previous_files = sys::installed_files().unwrap_or_else(known);
    let dest = &plan.dest;
    let patience = if plan.update { 15 } else { 4 };
    sys::close_running(dest, Duration::from_secs(patience));
    if let Some(old) = previous.as_ref().filter(|p| !same(p, dest)) {
        sys::close_running(old, Duration::from_secs(2));
    }
    writable(dest)?;
    shared.set(0.02);
    let written = unpack(&file[offset..], &index, dest, shared)?;
    let uninstaller = dest.join(format!("{UNINSTALLER}{FRESH}"));
    std::fs::write(&uninstaller, &file[..offset]).map_err(|e| format!("Could not write the uninstaller: {e}"))?;
    let mut commit: Vec<(PathBuf, PathBuf)> = written;
    commit.push((uninstaller, dest.join(UNINSTALLER)));
    for (from, to) in &commit {
        replace(from, to)?;
    }
    let names: Vec<String> = index.entries.iter().map(|e| e.path.clone()).collect();
    let stale: Vec<String> = previous_files.iter().filter(|n| !names.contains(n)).cloned().collect();
    remove_files(dest, &stale);
    if let Some(old) = previous.as_ref().filter(|p| !same(p, dest)) {
        let mut all = previous_files.clone();
        all.push(UNINSTALLER.into());
        remove_files(old, &all);
        let _ = std::fs::remove_dir(old);
    }
    shared.set(0.97);
    remove_old_menu();
    remove_stale_uninstallers();
    let app = dest.join(APP);
    if let Some(programs) = sys::programs() {
        let _ = sys::shortcut(&programs.join("Hindsight.lnk"), &app, dest);
    }
    if let Some(desktop) = sys::desktop() {
        let link = desktop.join("Hindsight.lnk");
        if plan.desktop || link.exists() {
            let _ = sys::shortcut(&link, &app, dest);
        }
    }
    register(dest, &names, index.total())?;
    Ok(())
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

fn unpack(data: &[u8], index: &Index, dest: &Path, shared: &Shared) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let damaged = || "The installer is damaged. Download it again.".to_string();
    let total = index.total().max(1) as f64;
    let d = Decompressor::new()?;
    let mut chunks = index.chunks.iter();
    let mut at = index.data;
    let mut buf: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    let mut done = 0u64;
    let mut out = Vec::new();
    for entry in &index.entries {
        let target = rel(dest, &entry.path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let fresh = PathBuf::from(format!("{}{FRESH}", target.display()));
        let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&fresh).map_err(|e| format!("{}: {e}", fresh.display()))?);
        let mut crc = Crc::default();
        let mut left = entry.size as usize;
        while left > 0 {
            if pos == buf.len() {
                let c = chunks.next().ok_or_else(damaged)?;
                let packed = data.get(at..at + c.packed as usize).ok_or_else(damaged)?;
                buf = d.run(packed, c.raw as usize).map_err(|_| damaged())?;
                at += c.packed as usize;
                pos = 0;
            }
            let n = left.min(buf.len() - pos);
            let piece = &buf[pos..pos + n];
            crc.update(piece);
            f.write_all(piece).map_err(|e| format!("{}: {e}", fresh.display()))?;
            pos += n;
            left -= n;
            done += n as u64;
            shared.set(0.02 + 0.93 * done as f64 / total);
        }
        f.flush().map_err(|e| format!("{}: {e}", fresh.display()))?;
        drop(f);
        if crc.finish() != entry.crc {
            let _ = std::fs::remove_file(&fresh);
            return Err(damaged());
        }
        out.push((fresh, target));
    }
    Ok(out)
}

fn register(dest: &Path, names: &[String], size: u64) -> Result<(), String> {
    let key = sys::Key::create(sys::UNINSTALL)?;
    let app = dest.join(APP);
    let uninstaller = dest.join(UNINSTALLER);
    key.string("DisplayName", "Hindsight")?;
    key.string("DisplayVersion", VERSION)?;
    key.string("Publisher", "Hindsight")?;
    key.string("DisplayIcon", &format!("\"{}\"", app.display()))?;
    key.string("InstallLocation", &dest.display().to_string())?;
    key.string("UninstallString", &format!("\"{}\"", uninstaller.display()))?;
    key.string("QuietUninstallString", &format!("\"{}\" /S", uninstaller.display()))?;
    key.string("InstallDate", &today())?;
    key.dword("NoModify", 1)?;
    key.dword("NoRepair", 1)?;
    key.dword("EstimatedSize", (size / 1024) as u32)?;
    key.multi("Files", names)?;
    drop(key);
    sys::forget_old_key();
    Ok(())
}

fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay)
}

#[cfg(not(feature = "e2e"))]
pub fn launch(dest: &Path) {
    let _ = std::process::Command::new(dest.join(APP)).current_dir(dest).spawn();
}

#[cfg(feature = "e2e")]
pub fn launch(dest: &Path) {
    let _ = std::fs::write(sys::test_home().join("launched.txt"), dest.join(APP).display().to_string());
}

pub fn uninstall(shared: &Shared) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dest = exe.parent().ok_or("unknown folder")?.to_path_buf();
    sys::close_running(&dest, Duration::from_secs(3));
    shared.set(0.2);
    let names = sys::installed_files().unwrap_or_else(known);
    remove_files(&dest, &names);
    shared.set(0.5);
    let _ = std::fs::remove_dir_all(sys::cache_dir());
    let _ = std::fs::remove_dir_all(sys::webview_dir());
    shared.set(0.8);
    remove_old_menu();
    if let Some(programs) = sys::programs() {
        let _ = std::fs::remove_file(programs.join("Hindsight.lnk"));
    }
    if let Some(desktop) = sys::desktop() {
        let _ = std::fs::remove_file(desktop.join("Hindsight.lnk"));
    }
    sys::forget_install();
    let _ = std::env::set_current_dir(sys::temp());
    let parked = sys::temp().join(format!("hindsight-uninstall-{}.tmp", std::process::id()));
    if std::fs::rename(&exe, &parked).is_ok() {
        let _ = std::fs::remove_dir(&dest);
        let _ = std::fs::remove_dir(sys::local_appdata().join("Hindsight"));
    }
    Ok(())
}
