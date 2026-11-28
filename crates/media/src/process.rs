use anyhow::{anyhow, bail, Context, Result};
use parking_lot::{Condvar, Mutex};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS,
};

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
}

impl Tools {
    pub fn locate(extra: &[PathBuf]) -> Result<Self> {
        let mut dirs: Vec<PathBuf> = extra.to_vec();
        if let Ok(v) = std::env::var("HINDSIGHT_FFMPEG_DIR") {
            dirs.insert(0, PathBuf::from(v));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(d) = exe.parent() {
                dirs.push(d.to_path_buf());
                dirs.push(d.join("ffmpeg"));
                dirs.push(d.join("resources").join("ffmpeg"));
            }
        }
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let packages = Path::new(&local).join(r"Microsoft\WinGet\Packages");
            if let Ok(entries) = std::fs::read_dir(packages) {
                for e in entries.flatten() {
                    if !e.file_name().to_string_lossy().contains("FFmpeg") {
                        continue;
                    }
                    if let Ok(inner) = std::fs::read_dir(e.path()) {
                        dirs.extend(inner.flatten().map(|i| i.path().join("bin")));
                    }
                }
            }
        }
        for d in dirs {
            let ffmpeg = d.join("ffmpeg.exe");
            if ffmpeg.is_file() {
                return Ok(Self { ffmpeg });
            }
        }
        bail!("FFmpeg was not found. Reinstall Hindsight, or install FFmpeg and add it to PATH.")
    }
}

#[derive(Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Relaxed)
    }
}

mod ntdll {
    use windows::Win32::Foundation::HANDLE;
    windows::core::link!("ntdll.dll" "system" fn NtSuspendProcess(process: HANDLE) -> i32);
    windows::core::link!("ntdll.dll" "system" fn NtResumeProcess(process: HANDLE) -> i32);
}

fn freeze(child: &Child, frozen: bool) {
    let h = HANDLE(child.as_raw_handle());
    unsafe {
        if frozen {
            ntdll::NtSuspendProcess(h);
        } else {
            ntdll::NtResumeProcess(h);
        }
    }
}

pub const CANCELLED: &str = "cancelled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Interactive,
    Background,
}

fn job() -> HANDLE {
    struct Handle(HANDLE);
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}
    static JOB: OnceLock<Handle> = OnceLock::new();
    JOB.get_or_init(|| unsafe {
        let Ok(h) = CreateJobObjectW(None, None) else {
            return Handle(HANDLE::default());
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            &info as *const _ as _,
            std::mem::size_of_val(&info) as u32,
        );
        Handle(h)
    })
    .0
}

pub fn spawn(program: &Path, args: &[String], priority: Priority) -> Result<Child> {
    let class = match priority {
        Priority::Interactive => BELOW_NORMAL_PRIORITY_CLASS,
        Priority::Background => IDLE_PRIORITY_CLASS,
    };
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW.0 | class.0)
        .spawn()
        .with_context(|| format!("Could not start {}", program.display()))?;
    let h = job();
    if !h.is_invalid() {
        unsafe {
            let _ = AssignProcessToJobObject(h, HANDLE(child.as_raw_handle()));
        }
    }
    Ok(child)
}

pub struct Slots {
    free: Mutex<usize>,
    signal: Condvar,
}

impl Slots {
    pub const fn new(count: usize) -> Self {
        Self {
            free: Mutex::new(count),
            signal: Condvar::new(),
        }
    }

    pub fn acquire(&self) -> SlotGuard<'_> {
        let mut n = self.free.lock();
        while *n == 0 {
            self.signal.wait(&mut n);
        }
        *n -= 1;
        SlotGuard(self)
    }
}

pub struct SlotGuard<'a>(&'a Slots);

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        *self.0.free.lock() += 1;
        self.0.signal.notify_one();
    }
}

static HELPERS: Slots = Slots::new(2);

pub fn run(program: &Path, args: &[String], priority: Priority) -> Result<Vec<u8>> {
    let _slot = HELPERS.acquire();
    let mut child = spawn(program, args, priority)?;
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let mut out = Vec::new();
    if let Some(o) = child.stdout.as_mut() {
        o.read_to_end(&mut out)?;
    }
    let status = child.wait()?;
    let err = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(anyhow!(explain(&err)));
    }
    Ok(out)
}

pub fn run_for_report(program: &Path, args: &[String], priority: Priority) -> Result<String> {
    let _slot = HELPERS.acquire();
    let mut child = spawn(program, args, priority)?;
    let mut err = String::new();
    if let Some(e) = child.stderr.as_mut() {
        let _ = e.read_to_string(&mut err);
    }
    if let Some(o) = child.stdout.as_mut() {
        let mut sink = Vec::new();
        let _ = o.read_to_end(&mut sink);
    }
    child.wait()?;
    Ok(err)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Progress {
    pub seconds: f64,
    pub fps: f64,
    pub speed: f64,
    pub bytes: u64,
}

pub fn run_with_progress(
    program: &Path,
    args: &[String],
    cancel: &CancelToken,
    mut on_progress: impl FnMut(Progress),
) -> Result<()> {
    let mut child = spawn(program, args, Priority::Interactive)?;
    let stdout = child.stdout.take().context("no stdout")?;
    let mut stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let child = Arc::new(Mutex::new(child));
    let finished = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (child, cancel, finished) = (child.clone(), cancel.clone(), finished.clone());
        std::thread::spawn(move || {
            let mut frozen = false;
            while !finished.load(Relaxed) {
                if cancel.is_cancelled() {
                    let _ = child.lock().kill();
                    return;
                }
                if cancel.is_paused() != frozen {
                    frozen = !frozen;
                    freeze(&child.lock(), frozen);
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        })
    };
    let mut p = Progress::default();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key {
            "out_time_us" => {
                if let Ok(us) = value.parse::<f64>() {
                    p.seconds = (us / 1e6).max(0.0);
                }
            }
            "fps" => p.fps = value.parse().unwrap_or(0.0),
            "speed" => p.speed = value.trim_end_matches('x').trim().parse().unwrap_or(0.0),
            "total_size" => p.bytes = value.parse().unwrap_or(0),
            "progress" => on_progress(p),
            _ => {}
        }
    }
    let status = child.lock().wait();
    finished.store(true, Relaxed);
    let _ = watcher.join();
    let err = errors.join().unwrap_or_default();
    if cancel.is_cancelled() {
        bail!(CANCELLED);
    }
    if !status?.success() {
        log::error!("ffmpeg failed: {err}");
        return Err(anyhow!(explain(&err)));
    }
    Ok(())
}

pub fn explain(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("no space left") {
        return "The disk is full.".into();
    }
    if lower.contains("permission denied") {
        return "Windows denied access to the file. Check that the folder is writable and the file is not open elsewhere.".into();
    }
    if lower.contains("moov atom not found") || lower.contains("invalid data found") {
        return "The file is damaged or is not a video format Hindsight can read.".into();
    }
    if lower.contains("no such file or directory") {
        return "A source file is missing. It may have been moved or deleted.".into();
    }
    if lower.contains("openencodesessionex failed") || lower.contains("no capable devices found") {
        return "The graphics card could not start another video encoder. Stop other recorders, or choose a different encoder.".into();
    }
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("Conversion failed"))
        .map(|l| format!("FFmpeg: {l}"))
        .unwrap_or_else(|| "FFmpeg stopped without an explanation.".into())
}

pub fn args<I, S>(items: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    items.into_iter().map(Into::into).collect()
}
