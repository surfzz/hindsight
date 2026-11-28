use windows::Win32::System::Memory::{
    GetProcessHeap, HeapOptimizeResources, HeapSetInformation, SetProcessWorkingSetSizeEx,
    SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetCurrentProcess;

pub fn trim() {
    unsafe {
        let info = [1u32, 0u32];
        let _ = HeapSetInformation(
            GetProcessHeap().ok(),
            HeapOptimizeResources,
            Some(info.as_ptr() as _),
            std::mem::size_of_val(&info),
        );
        let _ = SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

pub fn is_scarce() -> bool {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return false;
    }
    scarce(m.ullTotalPhys, m.ullAvailPhys)
}

fn scarce(total: u64, available: u64) -> bool {
    const GB: u64 = 1 << 30;
    total < 9 * GB || available < 5 * GB / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_or_full_computers_count_as_scarce() {
        const GB: u64 = 1 << 30;
        assert!(scarce(8 * GB, 5 * GB));
        assert!(scarce(16 * GB, 2 * GB));
        assert!(!scarce(16 * GB, 6 * GB));
        assert!(!scarce(32 * GB, 20 * GB));
    }
}
