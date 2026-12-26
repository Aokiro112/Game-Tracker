use std::path::PathBuf;

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let config_dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("~/.config"));
        let autostart_dir = config_dir.join("autostart");
        let desktop_file = autostart_dir.join("universal-gaming-companion.desktop");
        if enabled {
            std::fs::create_dir_all(&autostart_dir).map_err(|e| e.to_string())?;
            let exe = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "universal-gaming-companion".to_string());
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=Universal Gaming Companion\nExec=\"{}\" --minimized\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
                exe
            );
            std::fs::write(&desktop_file, content).map_err(|e| e.to_string())?;
        } else if desktop_file.exists() {
            std::fs::remove_file(&desktop_file).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        let _ = PathBuf::new();
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let status = if enabled {
            std::process::Command::new("reg")
                .args([
                    "add",
                    key,
                    "/v",
                    "UniversalGamingCompanion",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &format!("\"{}\" --minimized", exe),
                    "/f",
                ])
                .status()
        } else {
            std::process::Command::new("reg")
                .args(["delete", key, "/v", "UniversalGamingCompanion", "/f"])
                .status()
        };
        match status {
            Ok(s) if s.success() || !enabled => Ok(()),
            Ok(s) => Err(format!("reg exited with status {}", s)),
            Err(e) => Err(e.to_string()),
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (enabled, PathBuf::new());
        Err("Autostart is only supported on Windows and Linux".to_string())
    }
}
