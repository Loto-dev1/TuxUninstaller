//! XDG autostart entries and custom systemd user services.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::packages::{desktop_allowed, localized, parse_desktop};
use crate::util::{config_home, is_within, move_to_trash, run, which};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    User,
    System,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupKind {
    Autostart,
    Service,
}

#[derive(Debug, Clone)]
pub struct StartupEntry {
    #[allow(dead_code)]
    pub key: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub exec_line: String,
    pub scope: Scope,
    pub path: String,
    pub enabled: bool,
    pub can_delete: bool,
    pub kind: StartupKind,
    pub unit: String,
    pub note: String,
}

fn xdg_config_dirs() -> Vec<PathBuf> {
    let raw = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".to_string());
    raw.split(':')
        .filter(|entry| !entry.is_empty())
        .map(|entry| Path::new(entry).join("autostart"))
        .collect()
}

fn user_autostart_dir() -> PathBuf {
    config_home().join("autostart")
}

fn is_enabled(entry: &HashMap<String, String>) -> bool {
    let hidden = entry
        .get("Hidden")
        .map(|value| value.trim().to_lowercase())
        .unwrap_or_default();
    let gnome = entry
        .get("X-GNOME-Autostart-enabled")
        .map(|value| value.trim().to_lowercase())
        .unwrap_or_else(|| "true".to_string());
    !matches!(hidden.as_str(), "true" | "1" | "yes")
        && !matches!(gnome.as_str(), "false" | "0" | "no")
}

/// Set or remove a key in the `[Desktop Entry]` group, preserving everything
/// else in the file.
fn write_key(path: &Path, key: &str, value: Option<&str>) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
    let mut output: Vec<String> = Vec::new();
    let mut in_main = false;
    let mut done = false;
    for line in text.lines() {
        let stripped = line.trim();
        if stripped.starts_with('[') && stripped.ends_with(']') {
            if in_main && !done {
                if let Some(value) = value {
                    output.push(format!("{}={}", key, value));
                }
                done = true;
            }
            in_main = stripped == "[Desktop Entry]";
            output.push(line.to_string());
            continue;
        }
        if in_main {
            if let Some((name, _)) = stripped.split_once('=') {
                if name.trim() == key {
                    if let Some(value) = value {
                        output.push(format!("{}={}", key, value));
                    }
                    done = true;
                    continue;
                }
            }
        }
        output.push(line.to_string());
    }
    if in_main && !done {
        if let Some(value) = value {
            output.push(format!("{}={}", key, value));
        }
    }
    output.push(String::new());
    fs::write(path, output.join("\n")).map_err(|err| err.to_string())
}

pub fn set_autostart_enabled(entry: &StartupEntry, enabled: bool) -> Result<String, String> {
    if entry.kind != StartupKind::Autostart {
        return Err("This is not an autostart entry.".to_string());
    }
    let target = Path::new(&entry.path);
    let user_dir = user_autostart_dir();
    if is_within(target, &user_dir) {
        if enabled {
            write_key(target, "Hidden", None)?;
            write_key(target, "X-GNOME-Autostart-enabled", Some("true"))?;
        } else {
            write_key(target, "Hidden", Some("true"))?;
            write_key(target, "X-GNOME-Autostart-enabled", Some("false"))?;
        }
        return Ok("Autostart entry updated.".to_string());
    }

    // System entry: create or remove a user override with the same filename.
    fs::create_dir_all(&user_dir).map_err(|err| err.to_string())?;
    let override_path = user_dir.join(
        target
            .file_name()
            .map(|value| value.to_os_string())
            .unwrap_or_default(),
    );
    if enabled {
        match fs::remove_file(&override_path) {
            Ok(()) => Ok("System autostart entry enabled again.".to_string()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok("System autostart entry is already enabled.".to_string())
            }
            Err(err) => Err(err.to_string()),
        }
    } else {
        let text = fs::read_to_string(target).map_err(|err| err.to_string())?;
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| {
                let key = line
                    .split_once('=')
                    .map(|(key, _)| key.trim())
                    .unwrap_or("");
                !matches!(key, "Hidden" | "X-GNOME-Autostart-enabled")
            })
            .map(str::to_string)
            .collect();
        lines.push("Hidden=true".to_string());
        lines.push("X-GNOME-Autostart-enabled=false".to_string());
        lines.push(String::new());
        fs::write(&override_path, lines.join("\n")).map_err(|err| err.to_string())?;
        Ok("System autostart entry disabled for this user.".to_string())
    }
}

pub fn delete_autostart(entry: &StartupEntry) -> Result<String, String> {
    if entry.kind != StartupKind::Autostart {
        return Err("This is not an autostart entry.".to_string());
    }
    let path = Path::new(&entry.path);
    if !is_within(path, &user_autostart_dir()) {
        return Err("System-wide entries can only be disabled, not deleted.".to_string());
    }
    move_to_trash(path)?;
    Ok("Autostart entry moved to the trash.".to_string())
}

fn autostart_entries() -> Vec<StartupEntry> {
    let user_dir = user_autostart_dir();
    let mut system_files: HashMap<String, PathBuf> = HashMap::new();
    for directory in xdg_config_dirs() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for file in entries.flatten() {
            let path = file.path();
            if path
                .extension()
                .map(|ext| ext == "desktop")
                .unwrap_or(false)
            {
                system_files
                    .entry(file.file_name().to_string_lossy().to_string())
                    .or_insert(path);
            }
        }
    }
    let mut user_files: HashMap<String, PathBuf> = HashMap::new();
    if let Ok(entries) = fs::read_dir(&user_dir) {
        for file in entries.flatten() {
            let path = file.path();
            if path
                .extension()
                .map(|ext| ext == "desktop")
                .unwrap_or(false)
            {
                user_files.insert(file.file_name().to_string_lossy().to_string(), path);
            }
        }
    }

    let mut combined = system_files;
    combined.extend(user_files.clone());
    let mut result = Vec::new();
    for (filename, path) in combined {
        let Some(entry) = parse_desktop(&path) else {
            continue;
        };
        if entry
            .get("Type")
            .map(String::as_str)
            .unwrap_or("Application")
            != "Application"
        {
            continue;
        }
        if !desktop_allowed(&entry) {
            continue;
        }
        let is_user = user_files.contains_key(&filename);
        let display = localized(&entry, "Name");
        let description = localized(&entry, "Comment");
        result.push(StartupEntry {
            key: format!("autostart:{}", filename),
            name: if display.is_empty() {
                path.file_stem()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_else(|| filename.clone())
            } else {
                display
            },
            description: if description.is_empty() {
                entry.get("Exec").cloned().unwrap_or_default()
            } else {
                description
            },
            icon: entry.get("Icon").cloned().unwrap_or_default(),
            exec_line: entry.get("Exec").cloned().unwrap_or_default(),
            scope: if is_user { Scope::User } else { Scope::System },
            path: path.display().to_string(),
            enabled: is_enabled(&entry),
            can_delete: is_user,
            kind: StartupKind::Autostart,
            unit: String::new(),
            note: String::new(),
        });
    }
    result.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    result
}

fn user_service_entries() -> Vec<StartupEntry> {
    if !which("systemctl").is_some() {
        return Vec::new();
    }
    let unit_dir = config_home().join("systemd/user");
    if !unit_dir.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&unit_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .map(|ext| ext == "service")
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    let mut result = Vec::new();
    for file in files {
        let unit = file
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_default();
        let state = run(&["systemctl", "--user", "is-enabled", &unit]);
        let state = state
            .out
            .lines()
            .next()
            .unwrap_or("disabled")
            .trim()
            .to_string();
        let enabled = matches!(
            state.as_str(),
            "enabled" | "enabled-runtime" | "static" | "indirect"
        );
        let title = file
            .file_stem()
            .map(|value| value.to_string_lossy().replace(['-', '_'], " "))
            .unwrap_or_else(|| unit.clone());
        let title = title
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        result.push(StartupEntry {
            key: format!("service:{}", unit),
            name: title,
            description: "Custom systemd user service".to_string(),
            icon: "system-run".to_string(),
            exec_line: unit.clone(),
            scope: Scope::User,
            path: file.display().to_string(),
            enabled,
            can_delete: false,
            kind: StartupKind::Service,
            unit,
            note: if matches!(state.as_str(), "static" | "indirect") {
                "Service is not started automatically".to_string()
            } else {
                String::new()
            },
        });
    }
    result
}

pub fn list_startup_entries() -> Vec<StartupEntry> {
    let mut entries = autostart_entries();
    entries.extend(user_service_entries());
    entries
}

pub fn set_service_enabled(entry: &StartupEntry, enabled: bool) -> Result<String, String> {
    if entry.unit.is_empty() {
        return Err("No service unit specified.".to_string());
    }
    let action = if enabled { "enable" } else { "disable" };
    let result = run(&["systemctl", "--user", action, "--now", &entry.unit]);
    if result.ok() {
        Ok(if enabled {
            "Service enabled and started.".to_string()
        } else {
            "Service disabled and stopped.".to_string()
        })
    } else {
        Err(result.combined())
    }
}
