use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::domain::InstallSource;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredLauncherGame {
    pub title: String,
    pub source: InstallSource,
    pub external_id: Option<String>,
    pub install_dir: PathBuf,
    pub executable_path: Option<PathBuf>,
    pub wine_prefix: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct HeroicLegendaryEntry {
    app_name: Option<String>,
    title: Option<String>,
    install_path: Option<String>,
    executable: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HeroicGogRoot {
    installed: Option<Vec<HeroicGogEntry>>,
}

#[derive(Debug, Deserialize)]
struct HeroicGogEntry {
    #[serde(rename = "appName")]
    app_name: Option<String>,
    #[serde(rename = "install_path")]
    install_path: Option<String>,
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EpicItemManifest {
    #[serde(rename = "DisplayName")]
    display_name: Option<String>,
    #[serde(rename = "InstallLocation")]
    install_location: Option<String>,
    #[serde(rename = "LaunchExecutable")]
    launch_executable: Option<String>,
    #[serde(rename = "AppName")]
    app_name: Option<String>,
    #[serde(rename = "bIsIncompleteInstall")]
    is_incomplete: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct GogGameInfo {
    name: Option<String>,
    #[serde(rename = "gameId")]
    game_id: Option<String>,
}

/// Parse Heroic Legendary (`legendary/installed.json`) map format.
pub fn parse_heroic_legendary_installed(json: &str) -> Vec<DiscoveredLauncherGame> {
    let Ok(map) = serde_json::from_str::<HashMap<String, HeroicLegendaryEntry>>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, entry) in map {
        let Some(install_path) = entry.install_path.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let title = entry
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| key.clone());
        let install_dir = PathBuf::from(&install_path);
        let executable_path = entry
            .executable
            .filter(|s| !s.trim().is_empty())
            .map(|e| install_dir.join(e));
        out.push(DiscoveredLauncherGame {
            title,
            source: InstallSource::Heroic,
            external_id: entry.app_name.or(Some(key)),
            install_dir,
            executable_path,
            wine_prefix: None,
        });
    }
    out
}

/// Parse Heroic GOG (`gog_store/installed.json`) format.
pub fn parse_heroic_gog_installed(json: &str) -> Vec<DiscoveredLauncherGame> {
    let Ok(root) = serde_json::from_str::<HeroicGogRoot>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in root.installed.unwrap_or_default() {
        let Some(install_path) = entry.install_path.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let install_dir = PathBuf::from(&install_path);
        let fallback_title = install_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("GOG Game")
            .to_string();
        let title = entry
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_title);
        out.push(DiscoveredLauncherGame {
            title,
            source: InstallSource::Heroic,
            external_id: entry.app_name,
            install_dir,
            executable_path: None,
            wine_prefix: None,
        });
    }
    out
}

/// Parse Epic Games Launcher `.item` manifest JSON.
pub fn parse_epic_item_manifest(json: &str) -> Option<DiscoveredLauncherGame> {
    let item: EpicItemManifest = serde_json::from_str(json).ok()?;
    if item.is_incomplete.unwrap_or(false) {
        return None;
    }
    let title = item.display_name?.trim().to_string();
    let install_loc = item.install_location?.trim().to_string();
    if title.is_empty() || install_loc.is_empty() {
        return None;
    }
    let install_dir = PathBuf::from(&install_loc);
    let executable_path = item
        .launch_executable
        .filter(|s| !s.trim().is_empty())
        .map(|exe| install_dir.join(exe));
    Some(DiscoveredLauncherGame {
        title,
        source: InstallSource::Epic,
        external_id: item.app_name,
        install_dir,
        executable_path,
        wine_prefix: None,
    })
}

/// Parse GOG `goggame-<id>.info` JSON file inside a GOG installation folder.
pub fn parse_gog_info(json: &str, install_dir: &Path) -> Option<DiscoveredLauncherGame> {
    let info: GogGameInfo = serde_json::from_str(json).ok()?;
    let title = info.name?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    Some(DiscoveredLauncherGame {
        title,
        source: InstallSource::Gog,
        external_id: info.game_id,
        install_dir: install_dir.to_path_buf(),
        executable_path: None,
        wine_prefix: None,
    })
}

/// Parse a Lutris game YAML config (`~/.local/share/lutris/games/<slug>.yml`) without full YAML bloat.
pub fn parse_lutris_game_yml(content: &str, slug_hint: &str) -> Option<DiscoveredLauncherGame> {
    let mut name: Option<String> = None;
    let mut exe: Option<String> = None;
    let mut working_dir: Option<String> = None;
    let mut prefix: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim().trim_matches('\'').trim_matches('"').to_string();
            if val.is_empty() || val == "{}" || val == "null" {
                continue;
            }
            match key {
                "name" if name.is_none() => name = Some(val),
                "exe" if exe.is_none() => exe = Some(val),
                "working_dir" if working_dir.is_none() => working_dir = Some(val),
                "prefix" if prefix.is_none() => prefix = Some(val),
                _ => {}
            }
        }
    }

    let exe_path = exe.map(PathBuf::from);
    let install_dir = working_dir
        .map(PathBuf::from)
        .or_else(|| exe_path.as_deref().and_then(|p| p.parent().map(Path::to_path_buf)))?;

    let title = name.unwrap_or_else(|| slug_hint.replace('-', " "));
    if title.trim().is_empty() {
        return None;
    }

    Some(DiscoveredLauncherGame {
        title,
        source: InstallSource::Lutris,
        external_id: Some(slug_hint.to_string()),
        install_dir,
        executable_path: exe_path,
        wine_prefix: prefix.map(PathBuf::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_heroic_epic_gog_and_lutris_manifests() {
        let heroic_json = r#"{
            "Sugar": {
                "app_name": "Sugar",
                "title": "Rocket League",
                "install_path": "/games/RocketLeague",
                "executable": "Binaries/Win64/RocketLeague.exe"
            }
        }"#;
        let heroic = parse_heroic_legendary_installed(heroic_json);
        assert_eq!(heroic.len(), 1);
        assert_eq!(heroic[0].title, "Rocket League");
        assert_eq!(heroic[0].source, InstallSource::Heroic);

        let epic_json = r#"{
            "DisplayName": "Alan Wake 2",
            "InstallLocation": "C:\\Games\\AlanWake2",
            "LaunchExecutable": "AlanWake2.exe",
            "AppName": "aw2",
            "bIsIncompleteInstall": false
        }"#;
        let epic = parse_epic_item_manifest(epic_json).unwrap();
        assert_eq!(epic.title, "Alan Wake 2");
        assert_eq!(epic.source, InstallSource::Epic);

        let lutris_yml = "name: Cyberpunk 2077\ngame:\n  exe: /games/cp77/bin/x64/Cyberpunk2077.exe\n  prefix: /prefixes/cp77\n";
        let lutris = parse_lutris_game_yml(lutris_yml, "cyberpunk-2077").unwrap();
        assert_eq!(lutris.title, "Cyberpunk 2077");
        assert_eq!(lutris.source, InstallSource::Lutris);
        assert_eq!(lutris.wine_prefix, Some(PathBuf::from("/prefixes/cp77")));
    }
}
