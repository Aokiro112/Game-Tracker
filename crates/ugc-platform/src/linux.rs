use std::fs;
use std::path::Path;

use ugc_core::ProcessSnapshot;

use crate::{PlatformCapabilities, PlatformResult, ProcessInspector};

#[derive(Debug, Default)]
pub struct LinuxProcessInspector;

impl LinuxProcessInspector {
    pub fn new() -> Self {
        Self
    }
}

impl ProcessInspector for LinuxProcessInspector {
    fn enumerate_processes(&self) -> PlatformResult<Vec<ProcessSnapshot>> {
        let mut snapshots = Vec::with_capacity(256);
        let proc_dir = fs::read_dir("/proc")?;

        for entry in proc_dir.flatten() {
            let file_name = entry.file_name();
            let Some(pid_str) = file_name.to_str() else {
                continue;
            };
            let Ok(pid) = pid_str.parse::<u32>() else {
                continue;
            };

            if let Some(snapshot) = read_proc_entry(&entry.path(), pid) {
                snapshots.push(snapshot);
            }
        }

        Ok(snapshots)
    }

    fn capabilities(&self) -> PlatformCapabilities {
        let display_server = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "wayland".to_string()
        } else if std::env::var_os("DISPLAY").is_some() {
            "x11".to_string()
        } else {
            "headless".to_string()
        };

        PlatformCapabilities {
            os: "linux",
            display_server: display_server.clone(),
            process_inspection_ready: true,
            idle_detection_supported: display_server == "x11",
            notes: if display_server == "wayland" {
                Some("Wayland session detected; idle detection varies by compositor and is disabled unless explicitly enabled.".to_string())
            } else {
                None
            },
        }
    }
}

fn read_proc_entry(proc_path: &Path, pid: u32) -> Option<ProcessSnapshot> {
    let stat_raw = fs::read_to_string(proc_path.join("stat")).ok()?;
    let (comm, ppid, start_token) = parse_proc_stat(&stat_raw)?;

    let exe_path = fs::read_link(proc_path.join("exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    let executable_name = exe_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or(comm);

    let cmdline = fs::read(proc_path.join("cmdline"))
        .ok()
        .map(|bytes| parse_nul_delimited(&bytes))
        .unwrap_or_default();

    // /proc/<pid>/environ is only readable for processes owned by the same user.
    // Permission errors are expected for root/system processes and ignored gracefully.
    let (wine_prefix, steam_app_id) = fs::read(proc_path.join("environ"))
        .ok()
        .map(|bytes| extract_gaming_env(&bytes))
        .unwrap_or((None, None));

    Some(ProcessSnapshot {
        pid,
        ppid,
        start_token,
        executable_name,
        executable_path: exe_path,
        cmdline,
        wine_prefix,
        steam_app_id,
    })
}

/// Parses `/proc/<pid>/stat`, safely handling process names containing spaces or parentheses.
pub fn parse_proc_stat(stat: &str) -> Option<(String, Option<u32>, u64)> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    if close <= open {
        return None;
    }

    let comm = stat[open + 1..close].to_string();
    let rest = stat.get(close + 2..)?; // skip ") "
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // After `(comm)`:
    // fields[0] = state (idx 2 in proc(5))
    // fields[1] = ppid  (idx 3)
    // fields[19] = starttime (idx 21)
    let ppid = fields.get(1).and_then(|s| s.parse::<u32>().ok());
    let start_token = fields
        .get(19)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    Some((comm, ppid, start_token))
}

fn parse_nul_delimited(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect()
}

fn extract_gaming_env(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let mut wine_prefix = None;
    let mut steam_app_id = None;

    for entry in bytes.split(|&b| b == 0) {
        if let Some(val) = entry.strip_prefix(b"WINEPREFIX=") {
            wine_prefix = Some(String::from_utf8_lossy(val).into_owned());
        } else if wine_prefix.is_none() {
            if let Some(val) = entry.strip_prefix(b"STEAM_COMPAT_DATA_PATH=") {
                let compat = String::from_utf8_lossy(val);
                wine_prefix = Some(format!("{}/pfx", compat.trim_end_matches('/')));
            }
        }
        if let Some(val) = entry.strip_prefix(b"SteamAppId=") {
            let s = String::from_utf8_lossy(val).into_owned();
            if !s.is_empty() && s != "0" {
                steam_app_id = Some(s);
            }
        }
    }

    (wine_prefix, steam_app_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_with_parens_and_spaces() {
        let line = "4242 (Game (DX12) Worker) R 1000 4242 4242 0 -1 4194304 1 0 0 0 0 0 0 0 20 0 1 0 987654 12345 10";
        let (comm, ppid, start) = parse_proc_stat(line).unwrap();
        assert_eq!(comm, "Game (DX12) Worker");
        assert_eq!(ppid, Some(1000));
        assert_eq!(start, 987654);
    }

    #[test]
    fn enumerates_current_process_on_linux() {
        let inspector = LinuxProcessInspector::new();
        let procs = inspector.enumerate_processes().unwrap();
        let my_pid = std::process::id();
        let me = procs.iter().find(|p| p.pid == my_pid);
        assert!(me.is_some(), "current test process should be visible in /proc");
    }
}
