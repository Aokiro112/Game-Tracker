use std::mem::size_of;
use std::path::Path;
use std::time::Duration;

use ugc_core::ProcessSnapshot;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

use crate::{PlatformCapabilities, PlatformError, PlatformResult, ProcessInspector};

#[derive(Debug, Default)]
pub struct WindowsProcessInspector;

impl WindowsProcessInspector {
    pub fn new() -> Self {
        Self
    }
}

impl ProcessInspector for WindowsProcessInspector {
    fn enumerate_processes(&self) -> PlatformResult<Vec<ProcessSnapshot>> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(PlatformError::OsApi(
                "CreateToolhelp32Snapshot failed".to_string(),
            ));
        }

        let mut result = Vec::with_capacity(256);
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

        let has_first = unsafe { Process32FirstW(snapshot, &mut entry) };
        if has_first != 0 {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 {
                    let exe_name = utf16_slice_to_string(&entry.szExeFile);
                    let (exe_path, start_token) = query_process_metadata(pid);
                    let normalized_name = exe_path
                        .as_deref()
                        .and_then(|p| Path::new(p).file_name())
                        .and_then(|n| n.to_str())
                        .map(ToOwned::to_owned)
                        .unwrap_or(exe_name);

                    result.push(ProcessSnapshot {
                        pid,
                        ppid: Some(entry.th32ParentProcessID),
                        start_token,
                        executable_name: normalized_name,
                        executable_path: exe_path,
                        cmdline: Vec::new(),
                        wine_prefix: None,
                        steam_app_id: None,
                    });
                }

                if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                    break;
                }
            }
        }

        unsafe {
            CloseHandle(snapshot);
        }
        Ok(result)
    }

    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities {
            os: "windows",
            display_server: "win32".to_string(),
            process_inspection_ready: true,
            idle_detection_supported: true,
            notes: None,
        }
    }

    fn user_idle_duration(&self) -> Option<Duration> {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let ok = unsafe { GetLastInputInfo(&mut info) };
        if ok == 0 {
            return None;
        }
        let now_ticks = unsafe { GetTickCount64() } as u32;
        let elapsed_ms = now_ticks.wrapping_sub(info.dwTime);
        Some(Duration::from_millis(u64::from(elapsed_ms)))
    }
}

fn query_process_metadata(pid: u32) -> (Option<String>, u64) {
    // PROCESS_QUERY_LIMITED_INFORMATION avoids admin elevation and avoids anti-cheat triggers.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return (None, 0);
    }

    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    let exe_path = if unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) }
        != 0
    {
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    } else {
        None
    };

    let mut creation: FILETIME = unsafe { std::mem::zeroed() };
    let mut exit: FILETIME = unsafe { std::mem::zeroed() };
    let mut kernel: FILETIME = unsafe { std::mem::zeroed() };
    let mut user: FILETIME = unsafe { std::mem::zeroed() };
    let start_token =
        if unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) } != 0
        {
            ((u64::from(creation.dwHighDateTime)) << 32) | u64::from(creation.dwLowDateTime)
        } else {
            0
        };

    unsafe {
        CloseHandle(handle);
    }
    (exe_path, start_token)
}

fn utf16_slice_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}
