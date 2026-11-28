use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerfSample {
    pub cpu_core: f64,
    pub cpu_ui: f64,
    pub memory_core: u64,
    pub memory_ui: u64,
    pub gpu_3d: Option<f64>,
    pub gpu_encode: Option<f64>,
    pub processes: u32,
}

#[derive(Default)]
pub struct PerfMonitor(Mutex<Option<Sampler>>);

struct Sampler {
    cpu: HashMap<u32, u64>,
    at: Instant,
    gpu: Option<GpuQuery>,
    last: PerfSample,
}

struct GpuQuery {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

unsafe impl Send for GpuQuery {}

impl Drop for GpuQuery {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

impl PerfMonitor {
    pub fn sample(&self) -> PerfSample {
        let mut slot = self.0.lock();
        let s = slot.get_or_insert_with(|| Sampler {
            cpu: HashMap::new(),
            at: Instant::now() - Duration::from_secs(1),
            gpu: GpuQuery::open(),
            last: PerfSample::default(),
        });
        if s.at.elapsed() < Duration::from_millis(400) && !s.cpu.is_empty() {
            return s.last.clone();
        }
        s.collect()
    }

    pub fn stop(&self) {
        *self.0.lock() = None;
    }
}

impl Sampler {
    fn collect(&mut self) -> PerfSample {
        let own = std::process::id();
        let pids = family(own);
        let elapsed = self.at.elapsed().as_secs_f64().max(0.001);
        self.at = Instant::now();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(1.0);
        let mut out = PerfSample {
            processes: pids.len() as u32,
            ..Default::default()
        };
        let mut next = HashMap::new();
        for pid in &pids {
            let Some((cpu, mem)) = usage(*pid) else {
                continue;
            };
            let before = self.cpu.get(pid).copied();
            next.insert(*pid, cpu);
            let percent = match before {
                Some(b) => (cpu.saturating_sub(b)) as f64 / 1e7 / elapsed / cores * 100.0,
                None => 0.0,
            };
            if *pid == own {
                out.cpu_core += percent;
                out.memory_core += mem;
            } else {
                out.cpu_ui += percent;
                out.memory_ui += mem;
            }
        }
        self.cpu = next;
        if let Some(g) = &self.gpu {
            let (d3, encode) = g.read(&pids);
            out.gpu_3d = d3;
            out.gpu_encode = encode;
        }
        self.last = out.clone();
        out
    }
}

fn family(root: u32) -> Vec<u32> {
    let mut all = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return vec![root];
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                all.push((e.th32ProcessID, e.th32ParentProcessID));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let parent = out[i];
        for (pid, ppid) in &all {
            if *ppid == parent && !out.contains(pid) {
                out.push(*pid);
            }
        }
        i += 1;
    }
    out
}

fn usage(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut a, mut b, mut k, mut u) = Default::default();
        let times = GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u);
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        let ok = GetProcessMemoryInfo(
            h,
            &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            m.cb,
        );
        let memory = if ok.is_ok() && m.PrivateWorkingSetSize > 0 {
            m.PrivateWorkingSetSize as u64
        } else {
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            let _ = GetProcessMemoryInfo(
                h,
                &mut m,
                std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            );
            m.WorkingSetSize as u64
        };
        let _ = CloseHandle(h);
        times.ok()?;
        let f = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        Some((f(k) + f(u), memory))
    }
}

impl GpuQuery {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            let path = w!(r"\GPU Engine(*)\Utilization Percentage");
            if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn read(&self, pids: &[u32]) -> (Option<f64>, Option<f64>) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (None, None);
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                None,
            );
            if r != PDH_MORE_DATA || size == 0 {
                return (None, None);
            }
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            ) != 0
            {
                return (None, None);
            }
            let mut engines: HashMap<String, f64> = HashMap::new();
            for i in 0..count as usize {
                let item = &*items.add(i);
                let name = item.szName.to_string().unwrap_or_default();
                let Some(pid) = name
                    .strip_prefix("pid_")
                    .and_then(|s| s.split('_').next())
                    .and_then(|s| s.parse::<u32>().ok())
                else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                let kind = name.rsplit("engtype_").next().unwrap_or("").to_string();
                *engines.entry(kind).or_default() += item.FmtValue.Anonymous.doubleValue;
            }
            let sum = |keys: &[&str]| {
                engines
                    .iter()
                    .filter(|(k, _)| keys.iter().any(|x| k.starts_with(x)))
                    .map(|(_, v)| *v)
                    .fold(0.0, f64::max)
            };
            (
                Some(sum(&["3D", "Compute", "VideoProcessing", "Copy"])),
                Some(sum(&["VideoEncode", "Video Encode"])),
            )
        }
    }
}
