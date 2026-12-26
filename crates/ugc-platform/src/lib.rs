use std::time::Duration;

use thiserror::Error;
use ugc_core::ProcessSnapshot;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("platform capability unavailable: {0}")]
    Unsupported(String),

    #[error("os api error: {0}")]
    OsApi(String),
}

pub type PlatformResult<T> = Result<T, PlatformError>;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub os: &'static str,
    pub display_server: String,
    pub process_inspection_ready: bool,
    pub idle_detection_supported: bool,
    pub notes: Option<String>,
}

/// Cross-platform interface implemented by OS-specific adapters (`LinuxProcessInspector`, `WindowsProcessInspector`).
pub trait ProcessInspector: Send + Sync {
    fn enumerate_processes(&self) -> PlatformResult<Vec<ProcessSnapshot>>;
    fn capabilities(&self) -> PlatformCapabilities;

    /// Optional idle duration query; returns `None` when unsupported on the current desktop environment.
    fn user_idle_duration(&self) -> Option<Duration> {
        None
    }
}

pub fn create_process_inspector() -> Box<dyn ProcessInspector> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxProcessInspector::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsProcessInspector::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Box::new(UnsupportedInspector)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
struct UnsupportedInspector;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
impl ProcessInspector for UnsupportedInspector {
    fn enumerate_processes(&self) -> PlatformResult<Vec<ProcessSnapshot>> {
        Err(PlatformError::Unsupported(
            "only Windows and Linux are supported".to_string(),
        ))
    }

    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities {
            os: std::env::consts::OS,
            display_server: "unknown".to_string(),
            process_inspection_ready: false,
            idle_detection_supported: false,
            notes: Some("Unsupported platform".to_string()),
        }
    }
}
