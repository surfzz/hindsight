#![windows_subsystem = "windows"]

mod progress;
mod sys;
mod ui;
mod work;

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use ui::{Mode, Options};

fn carries_payload() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(mut f) = std::fs::File::open(exe) else {
        return false;
    };
    let mut tail = [0u8; 8];
    f.seek(SeekFrom::End(-8)).is_ok() && f.read_exact(&mut tail).is_ok() && &tail == hindsight_setup::payload::END
}

fn main() {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    let silent = flag("/S");
    let chosen = args
        .iter()
        .find_map(|a| a.strip_prefix("/D=").or_else(|| a.strip_prefix("/d=")))
        .map(|d| PathBuf::from(d.trim_matches('"')))
        .filter(|p| p.is_absolute());
    let code = if !carries_payload() {
        if silent {
            silently(Mode::Uninstall, PathBuf::new(), false, false)
        } else {
            ui::run(Options { mode: Mode::Uninstall, dest: PathBuf::new(), desktop: false, launch: false })
        }
    } else {
        let previous = sys::installed_at();
        let fresh = previous.is_none();
        let dest = chosen.or(previous).unwrap_or_else(sys::default_dir);
        let update = flag("/UPDATE") || flag("/P");
        let relaunch = flag("/R");
        let desktop = fresh || sys::desktop().is_some_and(|d| d.join("Hindsight.lnk").exists());
        if silent {
            silently(if update { Mode::Update } else { Mode::Install }, dest, desktop && !update, relaunch)
        } else if update {
            ui::run(Options { mode: Mode::Update, dest, desktop: false, launch: relaunch })
        } else {
            ui::run(Options { mode: Mode::Install, dest, desktop, launch: true })
        }
    };
    std::process::exit(code);
}

fn silently(mode: Mode, dest: PathBuf, desktop: bool, launch: bool) -> i32 {
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let shared = progress::Shared::default();
    let result = if mode == Mode::Uninstall {
        work::uninstall(&shared)
    } else {
        let plan = work::Plan { dest, desktop, update: mode == Mode::Update };
        let r = work::install(&plan, &shared);
        if r.is_ok() && launch {
            work::launch(&plan.dest);
        }
        r
    };
    i32::from(result.is_err())
}
