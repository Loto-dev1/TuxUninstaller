//! Read-only update checks and an explicit update-all action.

use std::collections::{HashMap, HashSet};

use regex::Regex;

use crate::detect::{environment, pm_label};
use crate::settings::timestamp;
use crate::util::{euid, run, run_privileged_with, run_strings};

#[derive(Debug, Clone)]
pub struct UpdateEntry {
    pub name: String,
    pub current: String,
    pub new_version: String,
    pub source: String,
    pub repo: String,
    pub installation: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateResult {
    pub entries: Vec<UpdateEntry>,
    pub errors: Vec<String>,
    pub checked_at: String,
}

fn tail(text: &str, limit: usize) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.len() <= limit {
        chars.into_iter().collect()
    } else {
        chars[chars.len() - limit..].iter().collect()
    }
}

fn system_updates() -> (Vec<UpdateEntry>, Vec<String>) {
    let env = environment();
    let Some(pm) = env.primary_pm else {
        return (Vec::new(), Vec::new());
    };
    let label = pm_label(pm).to_string();
    let mut entries = Vec::new();
    let mut errors = Vec::new();

    match pm {
        "pacman" => {
            let mut result = run(&["checkupdates"]);
            if !matches!(result.code, 0 | 2) {
                result = run(&["pacman", "-Qu"]);
            }
            if !matches!(result.code, 0 | 1 | 2) {
                errors.push(if result.combined().is_empty() {
                    "pacman -Qu failed".to_string()
                } else {
                    result.combined()
                });
            }
            let Ok(regex) = Regex::new(r"^(\S+)\s+(\S+)\s+->\s+(\S+)") else {
                return (entries, errors);
            };
            for line in result.out.lines() {
                if let Some(captures) = regex.captures(line.trim()) {
                    entries.push(UpdateEntry {
                        name: captures[1].to_string(),
                        current: captures[2].to_string(),
                        new_version: captures[3].to_string(),
                        source: label.clone(),
                        repo: String::new(),
                        installation: String::new(),
                    });
                }
            }
        }
        "apt" => {
            let result = run(&["apt", "list", "--upgradable"]);
            if !result.ok() {
                errors.push(if result.combined().is_empty() {
                    "apt list failed".to_string()
                } else {
                    result.combined()
                });
            }
            let Ok(regex) = Regex::new(r"upgradable from:\s*([^\]\s]+)") else {
                return (entries, errors);
            };
            for line in result.out.lines() {
                if !line.contains('/') || line.starts_with("Listing") {
                    continue;
                }
                let parts: Vec<&str> = line.split_whitespace().collect();
                let name = parts
                    .first()
                    .and_then(|value| value.split('/').next())
                    .unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let new_version = parts.get(1).copied().unwrap_or("").to_string();
                let current = regex
                    .captures(line)
                    .map(|captures| captures[1].to_string())
                    .unwrap_or_default();
                entries.push(UpdateEntry {
                    name: name.to_string(),
                    current,
                    new_version,
                    source: label.clone(),
                    repo: String::new(),
                    installation: String::new(),
                });
            }
        }
        "dnf" => {
            let result = run(&["dnf", "-q", "check-update"]);
            if !matches!(result.code, 0 | 100) {
                errors.push(if result.combined().is_empty() {
                    "dnf check-update failed".to_string()
                } else {
                    result.combined()
                });
            }
            for line in result.out.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3
                    && parts[0].contains('.')
                    && !line.starts_with("Last")
                    && !line.starts_with("Security")
                {
                    entries.push(UpdateEntry {
                        name: parts[0]
                            .rsplit_once('.')
                            .map(|(name, _)| name)
                            .unwrap_or(parts[0])
                            .to_string(),
                        current: String::new(),
                        new_version: parts[1].to_string(),
                        source: label.clone(),
                        repo: parts[2].to_string(),
                        installation: String::new(),
                    });
                }
            }
        }
        "zypper" => {
            let result = run(&[
                "zypper",
                "--non-interactive",
                "--no-refresh",
                "list-updates",
            ]);
            if !result.ok() {
                errors.push(if result.combined().is_empty() {
                    "zypper list-updates failed".to_string()
                } else {
                    result.combined()
                });
            }
            for line in result.out.lines() {
                if !line.contains('|') {
                    continue;
                }
                let parts: Vec<&str> = line.split('|').map(str::trim).collect();
                if parts.len() >= 6 && !parts[2].is_empty() && matches!(parts[0], "v" | "V") {
                    entries.push(UpdateEntry {
                        name: parts[2].to_string(),
                        current: parts[3].to_string(),
                        new_version: parts[4].to_string(),
                        source: label.clone(),
                        repo: parts[1].to_string(),
                        installation: String::new(),
                    });
                }
            }
        }
        "apk" => {
            let result = run(&["apk", "version", "-l", "<"]);
            if !result.ok() {
                errors.push(if result.combined().is_empty() {
                    "apk version failed".to_string()
                } else {
                    result.combined()
                });
            }
            for line in result.out.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3 && parts[1] == "<" {
                    entries.push(UpdateEntry {
                        name: parts[0].to_string(),
                        current: parts[0].to_string(),
                        new_version: parts[2].to_string(),
                        source: label.clone(),
                        repo: String::new(),
                        installation: String::new(),
                    });
                }
            }
        }
        "xbps" => {
            let result = run(&["xbps-install", "-un"]);
            if !result.ok() {
                errors.push(if result.combined().is_empty() {
                    "xbps-install -un failed".to_string()
                } else {
                    result.combined()
                });
            }
            for line in result.out.lines() {
                if let Some(name) = line.split_whitespace().next() {
                    entries.push(UpdateEntry {
                        name: name.to_string(),
                        current: name.to_string(),
                        new_version: String::new(),
                        source: label.clone(),
                        repo: String::new(),
                        installation: String::new(),
                    });
                }
            }
        }
        _ => {}
    }
    (entries, errors)
}

fn flatpak_versions() -> HashMap<String, String> {
    let result = run(&["flatpak", "list", "--columns=application,version"]);
    let mut versions = HashMap::new();
    if result.ok() {
        for line in result.out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if let Some(id) = parts.first().map(|value| value.trim()) {
                if !id.is_empty() {
                    versions.insert(
                        id.to_string(),
                        parts
                            .get(1)
                            .map(|value| value.trim())
                            .unwrap_or("")
                            .to_string(),
                    );
                }
            }
        }
    }
    versions
}

fn flatpak_installations() -> HashMap<String, String> {
    let result = run(&[
        "flatpak",
        "list",
        "--app",
        "--columns=application,installation",
    ]);
    let mut installations = HashMap::new();
    if !result.ok() {
        return installations;
    }
    for line in result.out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            let id = parts[0].trim();
            let installation = parts[1].trim();
            if id.is_empty() {
                continue;
            }
            if installation == "system" || !installations.contains_key(id) {
                installations.insert(id.to_string(), installation.to_string());
            }
        }
    }
    installations
}

fn flatpak_updates() -> (Vec<UpdateEntry>, Vec<String>) {
    if !environment().flatpak {
        return (Vec::new(), Vec::new());
    }
    let result = run(&[
        "flatpak",
        "remote-ls",
        "--updates",
        "--columns=application,name,version,branch",
    ]);
    if !result.ok() {
        return (
            Vec::new(),
            vec![if result.combined().is_empty() {
                "Flatpak update check failed".to_string()
            } else {
                result.combined()
            }],
        );
    }
    let versions = flatpak_versions();
    let installations = flatpak_installations();
    let mut entries = Vec::new();
    for line in result.out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let id = parts.first().map(|value| value.trim()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let friendly = parts.get(1).map(|value| value.trim()).unwrap_or("");
        entries.push(UpdateEntry {
            name: if friendly.is_empty() {
                id.to_string()
            } else {
                friendly.to_string()
            },
            current: versions.get(id).cloned().unwrap_or_default(),
            new_version: parts
                .get(2)
                .map(|value| value.trim())
                .unwrap_or("")
                .to_string(),
            source: "Flatpak".to_string(),
            repo: String::new(),
            installation: installations.get(id).cloned().unwrap_or_default(),
        });
    }
    (entries, Vec::new())
}

fn snap_updates() -> (Vec<UpdateEntry>, Vec<String>) {
    if !environment().snap {
        return (Vec::new(), Vec::new());
    }
    let result = run(&["snap", "refresh", "--list"]);
    if !result.ok() {
        return (
            Vec::new(),
            vec![if result.combined().is_empty() {
                "Snap update check failed".to_string()
            } else {
                result.combined()
            }],
        );
    }
    if result.out.to_lowercase().contains("all snaps up to date") {
        return (Vec::new(), Vec::new());
    }
    let installed_result = run(&["snap", "list"]);
    let mut installed = HashMap::new();
    if installed_result.ok() {
        for line in installed_result.out.lines().skip(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                installed.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
    }
    let mut entries = Vec::new();
    for line in result.out.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && !line.starts_with("Name") {
            entries.push(UpdateEntry {
                name: parts[0].to_string(),
                current: installed.get(parts[0]).cloned().unwrap_or_default(),
                new_version: parts[1].to_string(),
                source: "Snap".to_string(),
                repo: String::new(),
                installation: String::new(),
            });
        }
    }
    (entries, Vec::new())
}

pub fn check_updates() -> UpdateResult {
    let mut result = UpdateResult {
        checked_at: timestamp(),
        ..Default::default()
    };
    let (entries, errors) = system_updates();
    result.entries.extend(entries);
    result.errors.extend(errors);
    let (entries, errors) = flatpak_updates();
    result.entries.extend(entries);
    result.errors.extend(errors);
    let (entries, errors) = snap_updates();
    result.entries.extend(entries);
    result.errors.extend(errors);
    result.entries.sort_by(|left, right| {
        left.source
            .to_lowercase()
            .cmp(&right.source.to_lowercase())
            .then(left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    result
}

pub fn update_all(entries: &[UpdateEntry], password: Option<&str>) -> (bool, Vec<String>) {
    let sources: HashSet<String> = entries.iter().map(|entry| entry.source.clone()).collect();
    let env = environment();
    let mut messages = Vec::new();
    let mut all_ok = true;

    if let Some(pm) = env.primary_pm {
        if sources.contains(pm_label(pm)) {
            let commands: &[&[&str]] = match pm {
                "pacman" => &[&["pacman", "-Syu", "--noconfirm"]],
                "apt" => &[&["apt-get", "update"], &["apt-get", "-y", "upgrade"]],
                "dnf" => &[&["dnf", "-y", "upgrade"]],
                "zypper" => &[&["zypper", "--non-interactive", "update"]],
                "apk" => &[&["apk", "upgrade"]],
                "xbps" => &[&["xbps-install", "-Suy"]],
                _ => &[],
            };
            for command in commands {
                let owned: Vec<String> = command.iter().map(|part| part.to_string()).collect();
                let result = if euid() == 0 {
                    run_strings(&owned)
                } else {
                    run_privileged_with(&owned, password)
                };
                messages.push(tail(&result.combined(), 2000));
                if !result.ok() {
                    all_ok = false;
                    messages.push(format!(
                        "Error while running {} (code {}).",
                        command[0], result.code
                    ));
                    break;
                }
            }
        }
    }

    if sources.contains("Flatpak") {
        let flatpak_entries: Vec<&UpdateEntry> = entries
            .iter()
            .filter(|entry| entry.source == "Flatpak")
            .collect();
        let has_system = flatpak_entries
            .iter()
            .any(|entry| entry.installation == "system");
        let has_user = flatpak_entries
            .iter()
            .any(|entry| entry.installation != "system");
        let mut commands: Vec<Vec<String>> = Vec::new();
        if has_user || !has_system {
            commands.push(vec![
                "flatpak".to_string(),
                "update".to_string(),
                "-y".to_string(),
            ]);
        }
        if has_system {
            commands.push(vec![
                "flatpak".to_string(),
                "update".to_string(),
                "--system".to_string(),
                "-y".to_string(),
            ]);
        }
        for command in commands {
            let system = command.iter().any(|part| part == "--system");
            let result = if system && euid() != 0 {
                run_privileged_with(&command, password)
            } else {
                run_strings(&command)
            };
            messages.push(tail(&result.combined(), 2000));
            if !result.ok() {
                all_ok = false;
                messages.push("Flatpak update failed.".to_string());
                break;
            }
        }
    }

    if sources.contains("Snap") {
        let command = vec!["snap".to_string(), "refresh".to_string()];
        let result = if euid() == 0 {
            run_strings(&command)
        } else {
            run_privileged_with(&command, password)
        };
        messages.push(tail(&result.combined(), 2000));
        if !result.ok() {
            all_ok = false;
            messages.push("Snap update failed.".to_string());
        }
    }

    if sources.is_empty() {
        messages.push("No updates selected.".to_string());
    }
    (all_ok, messages)
}
