use crate::domain::{
    DetectionMethod, ExclusionMatchType, GameInstallation, GameLaunchTarget, ProcessExclusion,
    ProcessSnapshot,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchCandidate {
    pub game_id: String,
    pub installation_id: Option<String>,
    pub launch_target_id: String,
    pub detection_method: DetectionMethod,
    pub confidence: u8,
}

/// Normalize paths across Windows (`\`, case-insensitive) and Linux (`/`, preserving path separators).
pub fn normalize_path(path: &str) -> String {
    let trimmed = path.trim().replace('\\', "/");
    if is_windows_like_path(&trimmed) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed
    }
}

fn is_windows_like_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || path.to_ascii_lowercase().ends_with(".exe")
}

pub fn normalize_exe_name(name: &str) -> String {
    let replaced = name.trim().replace('\\', "/");
    replaced
        .rsplit('/')
        .next()
        .unwrap_or(&replaced)
        .to_ascii_lowercase()
}

pub fn is_process_excluded(process: &ProcessSnapshot, exclusions: &[ProcessExclusion]) -> bool {
    let exe_name = normalize_exe_name(&process.executable_name);
    let exe_path = process
        .executable_path
        .as_deref()
        .map(normalize_path)
        .unwrap_or_default();
    let cmdline_joined = process.cmdline.join(" ").to_ascii_lowercase();

    for rule in exclusions {
        let pattern = rule.pattern.trim().to_ascii_lowercase();
        if pattern.is_empty() {
            continue;
        }
        match rule.match_type {
            ExclusionMatchType::ExecutableName => {
                if exe_name == pattern {
                    return true;
                }
            }
            ExclusionMatchType::PathPrefix => {
                let norm_pat = normalize_path(&pattern);
                if !exe_path.is_empty() && exe_path.starts_with(&norm_pat) {
                    return true;
                }
            }
            ExclusionMatchType::CmdlineContains => {
                if cmdline_joined.contains(&pattern) {
                    return true;
                }
            }
        }
    }
    false
}

/// Evaluate a running OS process against registered launch targets and installations.
/// Launcher exclusions take precedence so launcher UIs are never counted as game sessions.
pub fn match_process<'a>(
    process: &ProcessSnapshot,
    targets: &'a [GameLaunchTarget],
    installations: &'a [GameInstallation],
    exclusions: &[ProcessExclusion],
) -> Option<MatchCandidate> {
    if is_process_excluded(process, exclusions) {
        return None;
    }

    let proc_path = process.executable_path.as_deref().map(normalize_path);
    let proc_name = normalize_exe_name(&process.executable_name);
    let cmdline_joined = process.cmdline.join(" ").to_ascii_lowercase();

    let mut best: Option<MatchCandidate> = None;

    for target in targets {
        if !target.is_enabled {
            continue;
        }

        let target_path = normalize_path(&target.executable_path);
        let target_name = normalize_exe_name(&target.executable_name);

        // If the target specifies a cmdline filter, verify it matches first.
        if let Some(arg_pattern) = &target.launch_args_pattern {
            let pat = arg_pattern.trim().to_ascii_lowercase();
            if !pat.is_empty() && !cmdline_joined.contains(&pat) {
                continue;
            }
        }

        let installation = target
            .installation_id
            .as_deref()
            .and_then(|id| installations.iter().find(|inst| inst.id == id));

        // 1. Exact executable path match (highest confidence).
        if let Some(ref p_path) = proc_path {
            if !target_path.is_empty() && p_path == &target_path {
                let candidate = MatchCandidate {
                    game_id: target.game_id.clone(),
                    installation_id: target.installation_id.clone(),
                    launch_target_id: target.id.clone(),
                    detection_method: DetectionMethod::ProcessPath,
                    confidence: 100,
                };
                return Some(candidate);
            }
        }

        // 2. Wine / Proton command-line match: Linux host exe is wine/proton, cmdline carries Windows .exe path or name.
        if !target_name.is_empty()
            && target_name.ends_with(".exe")
            && cmdline_joined.contains(&target_name)
        {
            let prefix_matches = match (
                process.wine_prefix.as_deref(),
                installation.and_then(|i| i.wine_prefix.as_deref()),
            ) {
                (Some(proc_prefix), Some(inst_prefix)) => {
                    normalize_path(proc_prefix) == normalize_path(inst_prefix)
                }
                _ => true,
            };

            if prefix_matches {
                let candidate = MatchCandidate {
                    game_id: target.game_id.clone(),
                    installation_id: target.installation_id.clone(),
                    launch_target_id: target.id.clone(),
                    detection_method: DetectionMethod::WineProton,
                    confidence: 85,
                };
                if best
                    .as_ref()
                    .map(|b| candidate.confidence > b.confidence)
                    .unwrap_or(true)
                {
                    best = Some(candidate);
                }
            }
        }

        // 3. Executable filename + install_dir prefix match (handles symlinked/relocated subpaths).
        if !target_name.is_empty() && proc_name == target_name {
            if let (Some(ref p_path), Some(inst)) = (&proc_path, installation) {
                let inst_dir = normalize_path(&inst.install_dir);
                if !inst_dir.is_empty() && p_path.starts_with(&inst_dir) {
                    let method = if target.launch_args_pattern.is_some() {
                        DetectionMethod::CmdlineMatch
                    } else {
                        DetectionMethod::ProcessNameDir
                    };
                    let candidate = MatchCandidate {
                        game_id: target.game_id.clone(),
                        installation_id: target.installation_id.clone(),
                        launch_target_id: target.id.clone(),
                        detection_method: method,
                        confidence: 90,
                    };
                    if best
                        .as_ref()
                        .map(|b| candidate.confidence > b.confidence)
                        .unwrap_or(true)
                    {
                        best = Some(candidate);
                    }
                }
            }
        }
    }

    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::InstallSource;
    use chrono::Utc;

    fn sample_target(game_id: &str, inst_id: &str, path: &str, name: &str) -> GameLaunchTarget {
        GameLaunchTarget {
            id: "tgt-1".to_string(),
            game_id: game_id.to_string(),
            installation_id: Some(inst_id.to_string()),
            label: "Main".to_string(),
            executable_path: path.to_string(),
            executable_name: name.to_string(),
            launch_args_pattern: None,
            parent_process_hint: None,
            priority: 10,
            is_primary: true,
            is_enabled: true,
            created_at_utc: Utc::now(),
        }
    }

    fn sample_install(inst_id: &str, game_id: &str, dir: &str) -> GameInstallation {
        GameInstallation {
            id: inst_id.to_string(),
            game_id: game_id.to_string(),
            source: InstallSource::Steam,
            external_id: Some("1091500".to_string()),
            install_dir: dir.to_string(),
            wine_prefix: None,
            compatibility_tool: None,
            is_present: true,
            discovered_at_utc: Utc::now(),
            last_verified_utc: None,
        }
    }

    #[test]
    fn excludes_launchers_before_matching() {
        let exclusions = vec![ProcessExclusion {
            id: 1,
            pattern: "steamwebhelper".to_string(),
            match_type: ExclusionMatchType::ExecutableName,
            reason: Some("Steam helper".to_string()),
            is_system_default: true,
        }];
        let proc = ProcessSnapshot {
            pid: 4200,
            ppid: Some(100),
            start_token: 99,
            executable_name: "steamwebhelper".to_string(),
            executable_path: Some("/home/user/.steam/steamwebhelper".to_string()),
            cmdline: vec![],
            wine_prefix: None,
            steam_app_id: None,
        };
        let target = sample_target(
            "g-1",
            "i-1",
            "/home/user/.steam/steamwebhelper",
            "steamwebhelper",
        );
        assert!(match_process(&proc, &[target], &[], &exclusions).is_none());
    }

    #[test]
    fn matches_exact_native_path() {
        let target = sample_target(
            "g-1",
            "i-1",
            "/games/HollowKnight/hollow_knight.x86_64",
            "hollow_knight.x86_64",
        );
        let install = sample_install("i-1", "g-1", "/games/HollowKnight");
        let proc = ProcessSnapshot {
            pid: 1234,
            ppid: Some(10),
            start_token: 55,
            executable_name: "hollow_knight.x86_64".to_string(),
            executable_path: Some("/games/HollowKnight/hollow_knight.x86_64".to_string()),
            cmdline: vec!["/games/HollowKnight/hollow_knight.x86_64".to_string()],
            wine_prefix: None,
            steam_app_id: None,
        };

        let m = match_process(&proc, &[target], &[install], &[]).expect("should match");
        assert_eq!(m.detection_method, DetectionMethod::ProcessPath);
        assert_eq!(m.confidence, 100);
    }

    #[test]
    fn matches_wine_proton_exe_via_cmdline_and_prefix() {
        let target = sample_target(
            "g-2",
            "i-2",
            "Z:\\games\\EldenRing\\Game\\eldenring.exe",
            "eldenring.exe",
        );
        let mut install = sample_install("i-2", "g-2", "/steam/steamapps/common/ELDEN RING");
        install.wine_prefix = Some("/steam/steamapps/compatdata/1245620/pfx".to_string());

        let proc = ProcessSnapshot {
            pid: 7777,
            ppid: Some(7700),
            start_token: 888,
            executable_name: "wine64-preloader".to_string(),
            executable_path: Some("/proton/bin/wine64-preloader".to_string()),
            cmdline: vec![
                "Z:\\steam\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe".to_string(),
            ],
            wine_prefix: Some("/steam/steamapps/compatdata/1245620/pfx".to_string()),
            steam_app_id: Some("1245620".to_string()),
        };

        let m = match_process(&proc, &[target], &[install], &[]).expect("should match proton");
        assert_eq!(m.detection_method, DetectionMethod::WineProton);
        assert_eq!(m.game_id, "g-2");
    }
}
