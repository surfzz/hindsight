use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    MonitorFromWindow, DEVMODEW, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    GWL_EXSTYLE, GW_OWNER, MONITORINFOF_PRIMARY, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CaptureTarget {
    Monitor { device: Option<String> },
    Window { hwnd: isize },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub device: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub primary: bool,
    #[serde(skip)]
    pub handle: isize,
    #[serde(skip)]
    pub rect: (i32, i32, i32, i32),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub app: String,
    pub exe: String,
    pub pid: u32,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub minimized: bool,
    pub is_game: bool,
    pub certain: bool,
}

fn wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<HMONITOR>);
        out.push(m);
        TRUE
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut handles as *mut _ as isize),
        );
    }
    let mut out: Vec<MonitorInfo> = handles.into_iter().filter_map(monitor_info).collect();
    out.sort_by_key(|m| (!m.primary, m.device.clone()));
    out
}

fn monitor_info(handle: HMONITOR) -> Option<MonitorInfo> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe {
        GetMonitorInfoW(
            handle,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        )
    };
    if !ok.as_bool() {
        return None;
    }
    let device = wide(&info.szDevice);
    let wide_device = to_wide(&device);
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let mut refresh = 60;
    unsafe {
        let name = windows::core::PCWSTR(wide_device.as_ptr());
        if EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode).as_bool()
            && mode.dmDisplayFrequency > 1
        {
            refresh = mode.dmDisplayFrequency;
        }
    }
    let r = info.monitorInfo.rcMonitor;
    let mut name = String::new();
    unsafe {
        let mut dd = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let pw = windows::core::PCWSTR(wide_device.as_ptr());
        if EnumDisplayDevicesW(pw, 0, &mut dd, 0).as_bool() {
            name = wide(&dd.DeviceString);
        }
    }
    let number = device.trim_start_matches(|c: char| !c.is_ascii_digit());
    if name.is_empty() || name == "Generic PnP Monitor" {
        name = format!("Display {number}");
    }
    Some(MonitorInfo {
        device,
        name,
        width: (r.right - r.left) as u32,
        height: (r.bottom - r.top) as u32,
        refresh,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        handle: handle.0 as isize,
        rect: (r.left, r.top, r.right, r.bottom),
    })
}

pub fn window_monitor_size(hwnd: isize) -> Option<(u32, u32)> {
    let m = monitor_info(unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) })?;
    Some((m.width, m.height))
}

pub fn find_monitor(device: Option<&str>) -> Option<MonitorInfo> {
    let all = monitors();
    device
        .and_then(|d| all.iter().find(|m| m.device == d).cloned())
        .or_else(|| all.into_iter().next())
}

pub fn monitor_of_window(hwnd: isize) -> Option<MonitorInfo> {
    let m = unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) };
    monitor_info(m)
}

pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(HWND(hwnd as _)).as_bool() }
}

pub fn window_alive(hwnd: isize) -> bool {
    unsafe { IsWindow(Some(HWND(hwnd as _))).as_bool() }
}

pub fn windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<HWND>);
        out.push(h);
        TRUE
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut handles as *mut _ as isize));
    }
    let own = unsafe { GetCurrentProcessId() };
    let mut out: Vec<WindowInfo> = handles
        .into_iter()
        .filter(|h| is_capturable(*h))
        .filter_map(|h| window_info(h.0 as isize))
        .filter(|w| w.pid != own && w.width >= 120 && w.height >= 90)
        .collect();
    out.sort_by_key(|w| !w.is_game);
    out
}

fn is_capturable(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return false;
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
        if cloaked != 0 {
            return false;
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(h, &mut class);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        !matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow"
        )
    }
}

pub fn window_info(hwnd: isize) -> Option<WindowInfo> {
    let h = HWND(hwnd as _);
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return None;
        }
        let mut title = [0u16; 512];
        let n = GetWindowTextW(h, &mut title);
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
        if title.trim().is_empty() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let path = process_path(pid);
        let exe = path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let app = match &path {
            Some(p) => app_name(p),
            None => title.clone(),
        };
        let mut client = RECT::default();
        let _ = GetClientRect(h, &mut client);
        let fullscreen = covers_monitor(h);
        let game = path
            .as_deref()
            .map_or(GameMatch::No, |p| match_game(p, fullscreen));
        Some(WindowInfo {
            hwnd,
            title,
            app,
            exe,
            pid,
            width: (client.right - client.left).max(0) as u32,
            height: (client.bottom - client.top).max(0) as u32,
            fullscreen,
            minimized: IsIconic(h).as_bool(),
            is_game: game != GameMatch::No,
            certain: game == GameMatch::Certain,
        })
    }
}

pub fn foreground() -> Option<WindowInfo> {
    #[cfg(feature = "e2e")]
    if let Ok(title) = std::env::var("HINDSIGHT_FAKE_FOREGROUND") {
        return windows().into_iter().find(|w| w.title == title);
    }
    let h = unsafe { GetForegroundWindow() };
    if h.is_invalid() {
        return None;
    }
    window_info(h.0 as isize)
}

pub fn is_foreground(hwnd: isize) -> bool {
    #[cfg(feature = "e2e")]
    if std::env::var_os("HINDSIGHT_FAKE_FOREGROUND").is_some() {
        return foreground().is_some_and(|w| w.hwnd == hwnd);
    }
    unsafe { GetForegroundWindow() }.0 as isize == hwnd
}

fn covers_monitor(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let Some(m) = monitor_info(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) else {
            return false;
        };
        let (l, t, rr, b) = m.rect;
        r.left <= l && r.top <= t && r.right >= rr && r.bottom >= b
    }
}

pub fn client_crop(hwnd: isize) -> Option<RECT> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let h = HWND(hwnd as _);
    unsafe {
        let mut frame = RECT::default();
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
        let mut client = RECT::default();
        GetClientRect(h, &mut client).ok()?;
        let mut origin = POINT::default();
        if !ClientToScreen(h, &mut origin).as_bool() {
            return None;
        }
        let left = (origin.x - frame.left).max(0);
        let top = (origin.y - frame.top).max(0);
        let w = client.right - client.left;
        let hgt = client.bottom - client.top;
        if w <= 0 || hgt <= 0 {
            return None;
        }
        Some(RECT {
            left,
            top,
            right: left + w,
            bottom: top + hgt,
        })
    }
}

pub fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..len as usize],
        )))
    }
}

const KNOWN: &[(&str, &str)] = &[
    ("cs2.exe", "Counter-Strike 2"),
    ("csgo.exe", "CS:GO"),
    ("valorant-win64-shipping.exe", "VALORANT"),
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("rainbowsix.exe", "Rainbow Six Siege"),
    ("rainbowsix_vulkan.exe", "Rainbow Six Siege"),
    ("rainbowsix_dx11.exe", "Rainbow Six Siege"),
    ("robloxplayerbeta.exe", "Roblox"),
    ("javaw.exe", "Minecraft"),
    ("minecraft.windows.exe", "Minecraft"),
    ("gta5.exe", "Grand Theft Auto V"),
    ("gta5_enhanced.exe", "Grand Theft Auto V"),
    ("r5apex.exe", "Apex Legends"),
    ("r5apex_dx12.exe", "Apex Legends"),
    ("overwatch.exe", "Overwatch 2"),
    ("league of legends.exe", "League of Legends"),
    ("dota2.exe", "Dota 2"),
    ("rocketleague.exe", "Rocket League"),
    ("tslgame.exe", "PUBG"),
    ("cod.exe", "Call of Duty"),
    ("eldenring.exe", "Elden Ring"),
    ("isaac-ng.exe", "The Binding of Isaac"),
    ("marvel-win64-shipping.exe", "Marvel Rivals"),
    ("helldivers2.exe", "Helldivers 2"),
    ("destiny2.exe", "Destiny 2"),
    ("escapefromtarkov.exe", "Escape from Tarkov"),
    ("rustclient.exe", "Rust"),
    ("osu!.exe", "osu!"),
    ("wow.exe", "World of Warcraft"),
    ("genshinimpact.exe", "Genshin Impact"),
];

const GAME_ROOTS: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\riot games\",
    r"\xboxgames\",
    r"\ea games\",
    r"\origin games\",
    r"\gog games\",
    r"\gog galaxy\games\",
    r"\ubisoft game launcher\games\",
    r"\rockstar games\",
    r"\battle.net games\",
    r"\roblox\versions\",
    r"\windowsapps\robloxcorporation.roblox",
];

const NOT_GAMES: &[&str] = &[
    "explorer.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "openbot.exe",
    "steelseriesgg.exe",
    "steelseriesggclient.exe",
    "steelseriesengine.exe",
    "steelseriessonar.exe",
    "applemusic.exe",
    "msedgewebview2.exe",
    "wallpaperui.exe",
    "robloxplayerlauncher.exe",
    "bloxstrap.exe",
    "fishstrap.exe",
    "playnite.desktopapp.exe",
    "playnite.fullscreenapp.exe",
    "heroic.exe",
    "xboxpcapp.exe",
    "spotify.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "obs64.exe",
    "code.exe",
    "devenv.exe",
    "claude.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "riotclientux.exe",
    "riotclientservices.exe",
    "riot client.exe",
    "eadesktop.exe",
    "eabackgroundservice.exe",
    "ubisoftconnect.exe",
    "upc.exe",
    "uplaywebcore.exe",
    "battle.net.exe",
    "galaxyclient.exe",
    "socialclubhelper.exe",
    "crashreportclient.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "steamerrorreporter.exe",
    "gameoverlayui.exe",
    "easyanticheat_eos_setup.exe",
    "applicationframehost.exe",
    "systemsettings.exe",
    "lockapp.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "nvidia overlay.exe",
    "nvidia app.exe",
    "powerpnt.exe",
    "windowsterminal.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
    "ui32.exe",
    "launcher.exe",
    "steamvr.exe",
    "vrmonitor.exe",
    "mstsc.exe",
    "photos.exe",
    "video.ui.exe",
    "netflix.exe",
    "hindsight.exe",
    "snippingtool.exe",
    "screenclippinghost.exe",
    "screensketch.exe",
    "sharex.exe",
    "lightshot.exe",
    "greenshot.exe",
    "flameshot.exe",
    "gyazowin.exe",
    "gyazo.exe",
    "snagit32.exe",
    "snagiteditor.exe",
    "picpick.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
    "gamebarpresencewriter.exe",
    "nvcontainer.exe",
    "nvidia share.exe",
    "nvidia web helper.exe",
    "radeonsoftware.exe",
    "medal.exe",
    "medalencoder.exe",
    "outplayed.exe",
    "overwolf.exe",
    "action.exe",
    "bandicam.exe",
    "fraps.exe",
    "streamlabs desktop.exe",
    "obs32.exe",
    "xsplit.core.exe",
    "rtss.exe",
    "msiafterburner.exe",
    "taskmgr.exe",
    "logioverlay.exe",
    "lghub.exe",
    "photoshop.exe",
    "illustrator.exe",
    "afterfx.exe",
    "adobe premiere pro.exe",
    "lightroom.exe",
    "acrobat.exe",
    "figma.exe",
    "blender.exe",
    "resolve.exe",
    "vegas220.exe",
    "cinema 4d.exe",
    "robloxstudiobeta.exe",
    "unity.exe",
    "unrealeditor.exe",
    "winword.exe",
    "excel.exe",
    "teams.exe",
    "ms-teams.exe",
    "zoom.exe",
    "slack.exe",
    "telegram.exe",
    "whatsapp.exe",
    "notion.exe",
    "potplayermini64.exe",
    "mpv.exe",
    "kodi.exe",
    "plex.exe",
    "stremio.exe",
    "itunes.exe",
    "arc.exe",
    "zen.exe",
    "librewolf.exe",
    "waterfox.exe",
    "opera_gx.exe",
    "thorium.exe",
    "anydesk.exe",
    "teamviewer.exe",
    "parsecd.exe",
    "vmware.exe",
    "virtualboxvm.exe",
];

const NOT_GAME_ROOTS: &[&str] = &[
    r"c:\windows\",
    r"\windowsapps\microsoft.screensketch",
    r"\windowsapps\microsoft.windows",
    r"\windowsapps\microsoft.xboxgamingoverlay",
    r"\windowsapps\microsoft.zune",
    r"\windowsapps\microsoft.office",
    r"\windowsapps\claude",
    r"\microsoft office\",
    r"\nvidia corporation\",
    r"\adobe\",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMatch {
    No,
    Guess,
    Certain,
}

pub fn match_game(path: &Path, fullscreen: bool) -> GameMatch {
    let exe = path
        .file_name()
        .map(|f| f.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if NOT_GAMES.contains(&exe.as_str()) {
        return GameMatch::No;
    }
    if exe != "javaw.exe" && KNOWN.iter().any(|(k, _)| *k == exe) {
        return GameMatch::Certain;
    }
    let full = path.to_string_lossy().to_lowercase();
    if GAME_ROOTS.iter().any(|r| full.contains(r)) && !exe.contains("launcher") {
        return GameMatch::Certain;
    }
    if fullscreen && !NOT_GAME_ROOTS.iter().any(|r| full.contains(r)) {
        return GameMatch::Guess;
    }
    GameMatch::No
}

pub fn app_name(path: &Path) -> String {
    let exe = path
        .file_name()
        .map(|f| f.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some((_, name)) = KNOWN.iter().find(|(k, _)| *k == exe) {
        return (*name).to_string();
    }
    let full = path.to_string_lossy().to_string();
    let lower = full.to_lowercase();
    if lower.contains(r"\windowsapps\robloxcorporation.roblox") {
        return "Roblox".into();
    }
    for root in GAME_ROOTS.iter().filter(|r| !r.contains("roblox")) {
        if let Some(at) = lower.find(root) {
            let rest = &full[at + root.len()..];
            if let Some(folder) = rest.split('\\').next() {
                if !folder.is_empty() && !folder.to_lowercase().ends_with(".exe") {
                    return folder.to_string();
                }
            }
        }
    }
    file_description(path).unwrap_or_else(|| {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Unknown".into())
    })
}

fn file_description(path: &Path) -> Option<String> {
    let wpath = to_wide(&path.to_string_lossy());
    unsafe {
        let p = windows::core::PCWSTR(wpath.as_ptr());
        let size = GetFileVersionInfoSizeW(p, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(p, None, size, data.as_mut_ptr() as _).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        let key = to_wide(r"\VarFileInfo\Translation");
        let translation = VerQueryValueW(
            data.as_ptr() as _,
            windows::core::PCWSTR(key.as_ptr()),
            &mut ptr,
            &mut len,
        );
        let (lang, cp) = if translation.as_bool() && len >= 4 {
            let p = ptr as *const u16;
            (*p, *p.add(1))
        } else {
            (0x0409, 0x04B0)
        };
        for field in ["ProductName", "FileDescription"] {
            let key = to_wide(&format!(
                r"\StringFileInfo\{lang:04x}{cp:04x}\{field}"
            ));
            let ok = VerQueryValueW(
                data.as_ptr() as _,
                windows::core::PCWSTR(key.as_ptr()),
                &mut ptr,
                &mut len,
            );
            if ok.as_bool() && len > 1 {
                let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                let text = wide(s).trim().to_string();
                if !text.is_empty() && !text.starts_with("Microsoft® Windows") {
                    return Some(text);
                }
            }
        }
        None
    }
}

/// Big enough and on screen, so worth capturing when it is a game.
pub fn usable(w: &WindowInfo) -> bool {
    w.is_game && !w.minimized && w.width >= 320 && w.height >= 240
}

/// The game to follow when none is followed yet and the one in front is not a game, for example
/// when Hindsight starts while the game sits behind Discord. Only sure games count here (a known
/// game or one in a game library folder), never a guess. The game followed last wins, then one
/// that fills its screen, then the biggest.
pub fn running_game<'a>(all: &'a [WindowInfo], last_exe: Option<&str>) -> Option<&'a WindowInfo> {
    all.iter()
        .filter(|w| w.certain && usable(w))
        .max_by_key(|w| {
            let last = last_exe.is_some_and(|e| e.eq_ignore_ascii_case(&w.exe));
            (last, w.fullscreen, w.width as u64 * w.height as u64)
        })
}

pub struct ForegroundWatcher {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ForegroundWatcher {
    pub fn start(callback: impl Fn() + Send + Sync + 'static) -> crate::Result<Self> {
        use std::cell::RefCell;
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT,
        };

        thread_local! {
            static CALLBACK: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
        }
        unsafe extern "system" fn hook(
            _: HWINEVENTHOOK,
            _: u32,
            _: HWND,
            _: i32,
            _: i32,
            _: u32,
            _: u32,
        ) {
            CALLBACK.with(|c| {
                if let Some(f) = c.borrow().as_ref() {
                    f()
                }
            });
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("foreground-watch".into())
            .spawn(move || unsafe {
                CALLBACK.with(|c| *c.borrow_mut() = Some(Box::new(callback)));
                let h = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(hook),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                let _ = tx.send(GetCurrentThreadId());
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWinEvent(h);
            })?;
        let thread_id = rx
            .recv()
            .map_err(|_| crate::EngineError::other("Foreground watcher failed to start"))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }
}

impl Drop for ForegroundWatcher {
    fn drop(&mut self) {
        use windows::Win32::Foundation::WPARAM;
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_games_from_their_library_folder() {
        let p = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Rob Run\Game.exe");
        assert_eq!(app_name(p), "Rob Run");
        assert_eq!(match_game(p, false), GameMatch::Certain);
    }

    #[test]
    fn known_executables_win_over_folders() {
        let p = Path::new(r"D:\SteamLibrary\steamapps\common\Grand Theft Auto V\GTA5.exe");
        assert_eq!(app_name(p), "Grand Theft Auto V");
    }

    #[test]
    fn browsers_are_never_games() {
        let p = Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe");
        assert_eq!(match_game(p, true), GameMatch::No);
    }

    #[test]
    fn screenshot_tools_are_never_games() {
        let p = r"C:\Program Files\WindowsApps\Microsoft.ScreenSketch_11.2508.29.0_x64__8wekyb3d8bbwe\SnippingTool\SnippingTool.exe";
        assert_eq!(match_game(Path::new(p), true), GameMatch::No);
        assert_eq!(match_game(Path::new(r"D:\Tools\ShareX\ShareX.exe"), true), GameMatch::No);
    }

    #[test]
    fn the_watcher_hears_foreground_changes() {
        use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
        use std::sync::Arc;
        use windows::Win32::UI::Accessibility::NotifyWinEvent;
        use windows::Win32::UI::WindowsAndMessaging::{GetDesktopWindow, EVENT_SYSTEM_FOREGROUND};
        let heard = Arc::new(AtomicU32::new(0));
        let h = heard.clone();
        let watcher = ForegroundWatcher::start(move || {
            h.fetch_add(1, SeqCst);
        })
        .unwrap();
        for _ in 0..20 {
            unsafe { NotifyWinEvent(EVENT_SYSTEM_FOREGROUND, GetDesktopWindow(), 0, 0) };
            std::thread::sleep(std::time::Duration::from_millis(50));
            if heard.load(SeqCst) > 0 {
                break;
            }
        }
        drop(watcher);
        assert!(heard.load(SeqCst) > 0);
    }

    #[test]
    fn roblox_counts_from_every_place_it_installs_to() {
        for p in [
            r"C:\Users\a\AppData\Local\Roblox\Versions\version-70bb79661b974de9\RobloxPlayerBeta.exe",
            r"C:\Users\a\AppData\Local\Bloxstrap\Versions\version-1\RobloxPlayerBeta.exe",
            r"C:\Program Files\WindowsApps\ROBLOXCORPORATION.ROBLOX_2.650.0_x64__55nm5eh3cm0pr\Windows10Universal.exe",
        ] {
            assert_eq!(match_game(Path::new(p), false), GameMatch::Certain, "{p}");
            assert_eq!(app_name(Path::new(p)), "Roblox", "{p}");
        }
        let launcher = r"C:\Users\a\AppData\Local\Roblox\Versions\version-1\RobloxPlayerLauncher.exe";
        assert_eq!(match_game(Path::new(launcher), true), GameMatch::No);
    }

    #[test]
    fn chat_browsers_launchers_and_helpers_are_never_games() {
        for p in [
            r"C:\Users\a\AppData\Local\Discord\app-1.0.9\Discord.exe",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            r"C:\Users\a\AppData\Local\Programs\OpenBot\OpenBot.exe",
            r"C:\Program Files\SteelSeries\GG\SteelSeriesGGClient.exe",
            r"C:\Users\a\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe",
            r"D:\Steam\steamapps\common\wallpaper_engine\ui32\wallpaperui.exe",
        ] {
            assert_eq!(match_game(Path::new(p), true), GameMatch::No, "{p}");
        }
    }

    fn win(exe: &str, certain: bool, w: u32, h: u32, fullscreen: bool, minimized: bool) -> WindowInfo {
        WindowInfo {
            hwnd: exe.len() as isize,
            title: exe.into(),
            app: exe.into(),
            exe: exe.into(),
            pid: 1,
            width: w,
            height: h,
            fullscreen,
            minimized,
            is_game: certain || fullscreen,
            certain,
        }
    }

    #[test]
    fn a_running_game_is_found_without_being_in_front() {
        let all = [
            win("Discord.exe", false, 1600, 900, false, false),
            win("RobloxPlayerBeta.exe", true, 2560, 1370, false, false),
            win("thing.exe", false, 2560, 1440, true, false),
        ];
        assert_eq!(running_game(&all, None).unwrap().exe, "RobloxPlayerBeta.exe");
        let nothing = [win("Discord.exe", false, 1600, 900, false, false)];
        assert!(running_game(&nothing, None).is_none());
        let hidden = [win("RobloxPlayerBeta.exe", true, 2560, 1370, false, true)];
        assert!(running_game(&hidden, None).is_none());
    }

    #[test]
    fn the_game_followed_last_wins_over_a_bigger_one() {
        let all = [
            win("FortniteClient-Win64-Shipping.exe", true, 2560, 1440, true, false),
            win("RobloxPlayerBeta.exe", true, 1280, 720, false, false),
        ];
        assert_eq!(running_game(&all, None).unwrap().exe, "FortniteClient-Win64-Shipping.exe");
        let last = Some("robloxplayerbeta.exe");
        assert_eq!(running_game(&all, last).unwrap().exe, "RobloxPlayerBeta.exe");
    }

    #[test]
    fn unknown_fullscreen_apps_count_as_games() {
        let p = Path::new(r"D:\Indie\thing.exe");
        assert_eq!(match_game(p, true), GameMatch::Guess);
        assert_eq!(match_game(p, false), GameMatch::No);
    }
}
