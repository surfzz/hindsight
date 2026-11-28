use thiserror::Error;

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("{context}: {source}")]
    Windows {
        context: &'static str,
        #[source]
        source: windows::core::Error,
    },
    #[error("This version of Windows does not support screen capture (Windows 10 1903 or newer is required).")]
    CaptureUnsupported,
    #[error("The capture target is no longer available. The window or monitor may have been closed.")]
    TargetGone,
    #[error("No working video encoder was found for {0}. Update your graphics driver or choose a different encoder.")]
    NoEncoder(String),
    #[error("The graphics device was reset. Recording will restart.")]
    DeviceLost,
    #[error("Nothing has been buffered yet. Wait a moment after capture starts.")]
    BufferEmpty,
    #[error("This moment is already in your last clip.")]
    AlreadySaved,
    #[error("Capture is not running.")]
    NotRunning,
    #[error("A recording is already in progress.")]
    AlreadyRecording,
    #[error("No recording is in progress.")]
    NotRecording,
    #[error("Could not write the video file: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl EngineError {
    pub fn other(msg: impl Into<String>) -> Self {
        EngineError::Other(msg.into())
    }

    pub fn is_device_lost(&self) -> bool {
        match self {
            EngineError::DeviceLost => true,
            EngineError::Windows { source, .. } => is_device_lost_code(source.code()),
            _ => false,
        }
    }
}

pub fn is_device_lost_code(code: windows::core::HRESULT) -> bool {
    matches!(
        code.0 as u32,
        0x887A_0005
            | 0x887A_0006
            | 0x887A_0007
            | 0x887A_0020
    )
}

pub trait WinContext<T> {
    fn ctx(self, context: &'static str) -> Result<T>;
}

impl<T> WinContext<T> for windows::core::Result<T> {
    fn ctx(self, context: &'static str) -> Result<T> {
        self.map_err(|source| EngineError::Windows { context, source })
    }
}
