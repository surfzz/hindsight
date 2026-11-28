use anyhow::{anyhow, bail, Context, Result};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::core::{implement, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SIGDN_FILESYSPATH,
};

const RECYCLED: u32 = 0x80;

#[derive(Debug, Clone)]
pub struct Trashed {
    pub original: PathBuf,
    bin: Option<PathBuf>,
}

#[derive(Default)]
struct Outcome {
    refused: bool,
    failed: Option<HRESULT>,
    bin: Option<PathBuf>,
}

#[implement(IFileOperationProgressSink)]
struct Sink(Rc<RefCell<Outcome>>);

type R = windows::core::Result<()>;

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> R {
        if flags & RECYCLED == 0 {
            self.0.borrow_mut().refused = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        result: HRESULT,
        created: Ref<IShellItem>,
    ) -> R {
        let mut out = self.0.borrow_mut();
        if result.is_err() {
            out.failed = Some(result);
        }
        if let Some(item) = created.as_ref() {
            unsafe {
                if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    out.bin = name.to_string().ok().map(PathBuf::from);
                    CoTaskMemFree(Some(name.0 as _));
                }
            }
        }
        Ok(())
    }

    fn StartOperations(&self) -> R {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> R {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> R {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> R {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> R {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> R {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> R {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> R {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> R {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> R {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> R {
        Ok(())
    }
    fn ResetTimer(&self) -> R {
        Ok(())
    }
    fn PauseTimer(&self) -> R {
        Ok(())
    }
    fn ResumeTimer(&self) -> R {
        Ok(())
    }
}

pub fn recycle(path: &Path) -> Result<Trashed> {
    let path = path.to_path_buf();
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            .ok()
            .context("The Windows shell is not available.")?;
        let result = recycle_here(&path);
        CoUninitialize();
        result
    })
    .join()
    .map_err(|_| anyhow!("Windows could not delete the file."))?
}

unsafe fn recycle_here(path: &Path) -> Result<Trashed> {
    const BUSY: &str = "Windows could not delete the file. It may be open in another program.";
    let wide: Vec<u16> = path
        .to_string_lossy()
        .replace('/', "\\")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let item: IShellItem =
        SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).context("The file is gone.")?;
    let op: IFileOperation =
        CoCreateInstance(&FileOperation, None, CLSCTX_ALL).context("The shell is not available.")?;
    op.SetOperationFlags(
        FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE,
    )
    .context(BUSY)?;
    let outcome = Rc::new(RefCell::new(Outcome::default()));
    let sink: IFileOperationProgressSink = Sink(outcome.clone()).into();
    op.DeleteItem(&item, &sink).context(BUSY)?;
    let performed = op.PerformOperations();
    let outcome = outcome.borrow();
    if outcome.refused {
        bail!("This drive cannot keep the file in the Recycle Bin, so it was not deleted.");
    }
    performed.context(BUSY)?;
    if outcome.failed.is_some() || path.exists() {
        bail!(BUSY);
    }
    Ok(Trashed {
        original: path.to_path_buf(),
        bin: outcome.bin.clone(),
    })
}

impl Trashed {
    pub fn restore(&self) -> Result<()> {
        const GONE: &str = "The file is no longer in the Recycle Bin.";
        let bin = self.bin.as_ref().context(GONE)?;
        if !bin.exists() {
            bail!(GONE);
        }
        if self.original.exists() {
            bail!("There is another file at {} now.", self.original.display());
        }
        if let Some(dir) = self.original.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::rename(bin, &self.original).context("The file could not be restored.")?;
        let name = bin.file_name().map(|n| n.to_string_lossy().into_owned());
        if let Some(rest) = name.as_deref().and_then(|n| n.strip_prefix("$R")) {
            let _ = std::fs::remove_file(bin.with_file_name(format!("$I{rest}")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recycled_file_can_be_put_back() {
        let dir = std::env::temp_dir().join(format!("hindsight trash {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Clip with ümlaut.mp4");
        std::fs::write(&file, b"not really a video").unwrap();
        let mixed = PathBuf::from(file.to_string_lossy().replace('\\', "/"));
        let trashed = recycle(&mixed).unwrap();
        assert!(!file.exists());
        trashed.restore().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"not really a video");
        assert!(trashed.restore().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_in_use_is_kept() {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::env::temp_dir().join(format!("hindsight busy {}.mp4", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert!(recycle(&file).is_err());
        assert!(file.exists());
        drop(open);
        std::fs::remove_file(file).unwrap();
    }
}
