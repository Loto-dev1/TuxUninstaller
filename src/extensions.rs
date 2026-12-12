//! GNOME Shell extensions and editor extensions (VS Code family).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::startup::Scope;
use crate::util::{data_home, home, is_within, move_to_trash, run, which};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionKind {
    Gnome,
    Editor,
}

#[derive(Debug, Clone)]
pub struct ExtensionEntry {
    #[allow(dead_code)]
    pub key: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub source: String,
    pub icon: String,
    pub path: String,
    pub scope: Scope,
    pub kind: ExtensionKind,
    pub enabled: bool,
    pub can_toggle: bool,
    pub can_remove: bool,
    pub uuid: String,
    pub note: String,
}

/// Extensions occasionally ship their own icon. If they do not, the caller
/// can fall back to the icon of the host application.
fn bundled_icon(directory: &Path) -> Option<String> {
    for relative in [
        "icon.svg",
        "icon.png",
        "images/icon.svg",
        "images/icon.png",
        "icons/icon.svg",
        "icons/icon.png",
    ] {
        let candidate = directory.join(relative);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    None
}

fn read_json(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or(Value::Null)
}

fn json_text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

/// Parse the subset of GVariant text that gsettings uses for string arrays.
fn parse_string_list(text: &str) -> Option<Vec<String>> {
    let trimmed = text.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return None;
    }
    let mut values = Vec::new();
    let mut chars = trimmed[1..trimmed.len() - 1].chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\'' {
            continue;
        }
        let mut value = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    if let Some(next) = chars.next() {
                        value.push(next);
                    }
                }
                '\'' => break,
                other => value.push(other),
            }
        }
        values.push(value);
    }
    Some(values)
}

fn gsettings_list(schema: &str, key: &str) -> Option<Vec<String>> {
    let result = run(&["gsettings", "get", schema, key]);
    if !result.ok() {
        return None;
    }
    parse_string_list(&result.out)
}

fn gsettings_set_list(schema: &str, key: &str, values: &[String]) -> bool {
    let mut text = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            text.push_str(", ");
        }
        text.push('\'');
        for ch in value.chars() {
            match ch {
                '\\' => text.push_str("\\\\"),
                '\'' => text.push_str("\\'"),
                other => text.push(other),
            }
        }
        text.push('\'');
    }
    text.push(']');
    run(&["gsettings", "set", schema, key, &text]).ok()
}

fn gnome_state() -> Option<(Vec<String>, Vec<String>)> {
    if !which("gsettings").is_some() {
        return None;
    }
    let enabled = gsettings_list("org.gnome.shell", "enabled-extensions");
    let disabled = gsettings_list("org.gnome.shell", "disabled-extensions");
    if enabled.is_none() && disabled.is_none() {
        return None;
    }
    Some((enabled.unwrap_or_default(), disabled.unwrap_or_default()))
}

fn gnome_extensions() -> Vec<ExtensionEntry> {
    let user_dir = data_home().join("gnome-shell/extensions");
    let system_dir = PathBuf::from("/usr/share/gnome-shell/extensions");
    let state = gnome_state();
    let mut entries = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for (directory, scope) in [(user_dir, Scope::User), (system_dir, Scope::System)] {
        if !directory.is_dir() {
            continue;
        }
        let Ok(children) = fs::read_dir(&directory) else {
            continue;
        };
        let mut children: Vec<PathBuf> = children
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        children.sort();
        for child in children {
            let metadata = read_json(&child.join("metadata.json"));
            if metadata.is_null() {
                continue;
            }
            let uuid = {
                let value = json_text(&metadata, "uuid");
                if value.is_empty() {
                    child
                        .file_name()
                        .map(|value| value.to_string_lossy().to_string())
                        .unwrap_or_default()
                } else {
                    value
                }
            };
            if seen.iter().any(|item| item == &uuid) {
                continue;
            }
            let enabled = match &state {
                Some((enabled, disabled)) => {
                    enabled.iter().any(|item| item == &uuid)
                        || (!disabled.iter().any(|item| item == &uuid)
                            && metadata
                                .get("enabled")
                                .and_then(Value::as_bool)
                                .unwrap_or(false))
                }
                None => false,
            };
            let display = json_text(&metadata, "name");
            seen.push(uuid.clone());
            entries.push(ExtensionEntry {
                key: format!("gnome:{}", uuid),
                name: if display.is_empty() {
                    uuid.clone()
                } else {
                    display
                },
                description: json_text(&metadata, "description"),
                version: json_text(&metadata, "version"),
                source: "GNOME Shell".to_string(),
                icon: bundled_icon(&child).unwrap_or_else(|| "gnome-shell".to_string()),
                path: child.display().to_string(),
                scope,
                kind: ExtensionKind::Gnome,
                enabled,
                can_toggle: true,
                can_remove: scope == Scope::User && is_within(&child, &home()),
                uuid,
                note: if state.is_none() {
                    "Status cannot be read outside a GNOME session".to_string()
                } else {
                    String::new()
                },
            });
        }
    }
    entries
}

fn editor_icon(label: &str) -> &'static str {
    match label {
        "VS Code" => "vscode",
        "VS Code Insiders" => "vscode-insiders",
        "VSCodium" => "vscodium",
        "Cursor" => "cursor",
        "Windsurf" => "windsurf",
        _ => "text-editor",
    }
}

fn editor_extensions() -> Vec<ExtensionEntry> {
    let directories = [
        (home().join(".vscode/extensions"), "VS Code"),
        (
            home().join(".vscode-insiders/extensions"),
            "VS Code Insiders",
        ),
        (home().join(".vscode-oss/extensions"), "VSCodium"),
        (home().join(".cursor/extensions"), "Cursor"),
        (home().join(".windsurf/extensions"), "Windsurf"),
    ];
    let mut entries = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (directory, label) in directories {
        if !directory.is_dir() {
            continue;
        }
        let Ok(children) = fs::read_dir(&directory) else {
            continue;
        };
        let mut children: Vec<PathBuf> = children
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        children.sort();
        for child in children {
            let name = child
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with('.') {
                continue;
            }
            let package = read_json(&child.join("package.json"));
            if package.is_null() {
                continue;
            }
            let package_name = json_text(&package, "name");
            let publisher = json_text(&package, "publisher");
            let identifier = if publisher.is_empty() {
                if package_name.is_empty() {
                    name.clone()
                } else {
                    package_name.clone()
                }
            } else {
                format!("{}.{}", publisher, package_name)
            };
            if seen.iter().any(|item| item == &identifier) {
                continue;
            }
            let display = json_text(&package, "displayName");
            seen.push(identifier.clone());
            entries.push(ExtensionEntry {
                key: format!("editor:{}:{}", label, identifier),
                name: if display.is_empty() {
                    identifier.clone()
                } else {
                    display
                },
                description: {
                    let text = json_text(&package, "description");
                    if text.is_empty() {
                        identifier.clone()
                    } else {
                        text
                    }
                },
                version: json_text(&package, "version"),
                source: label.to_string(),
                icon: {
                    let declared = json_text(&package, "icon");
                    if !declared.is_empty() {
                        let candidate = child.join(&declared);
                        if candidate.is_file() {
                            candidate.display().to_string()
                        } else {
                            editor_icon(label).to_string()
                        }
                    } else {
                        bundled_icon(&child).unwrap_or_else(|| editor_icon(label).to_string())
                    }
                },
                path: child.display().to_string(),
                scope: Scope::User,
                kind: ExtensionKind::Editor,
                enabled: true,
                can_toggle: false,
                can_remove: is_within(&child, &home()),
                uuid: identifier,
                note: String::new(),
            });
        }
    }
    entries
}

pub fn list_extensions() -> Vec<ExtensionEntry> {
    let mut entries = gnome_extensions();
    entries.extend(editor_extensions());
    entries
}

pub fn set_extension_enabled(entry: &ExtensionEntry, enabled: bool) -> Result<String, String> {
    if entry.kind != ExtensionKind::Gnome {
        return Err("This extension cannot be enabled or disabled.".to_string());
    }
    if which("gnome-extensions").is_some() {
        let action = if enabled { "enable" } else { "disable" };
        let result = run(&["gnome-extensions", action, &entry.uuid]);
        if result.ok() {
            return Ok("Extension updated.".to_string());
        }
    }
    let Some((enabled_list, disabled_list)) = gnome_state() else {
        return Err("GNOME settings are not available.".to_string());
    };
    let mut enabled_list = enabled_list;
    let mut disabled_list = disabled_list;
    if enabled {
        if !enabled_list.iter().any(|item| item == &entry.uuid) {
            enabled_list.push(entry.uuid.clone());
        }
        disabled_list.retain(|item| item != &entry.uuid);
    } else {
        enabled_list.retain(|item| item != &entry.uuid);
        if !disabled_list.iter().any(|item| item == &entry.uuid) {
            disabled_list.push(entry.uuid.clone());
        }
    }
    enabled_list.sort();
    disabled_list.sort();
    let ok_enabled = gsettings_set_list("org.gnome.shell", "enabled-extensions", &enabled_list);
    let ok_disabled = gsettings_set_list("org.gnome.shell", "disabled-extensions", &disabled_list);
    if ok_enabled && ok_disabled {
        Ok("Extension updated.".to_string())
    } else {
        Err("The extension settings could not be changed.".to_string())
    }
}

pub fn remove_extension(entry: &ExtensionEntry) -> Result<String, String> {
    let path = Path::new(&entry.path);
    if entry.scope != Scope::User || !is_within(path, &home()) {
        return Err("System-wide extensions cannot be removed here.".to_string());
    }
    if !entry.can_remove {
        return Err("This extension cannot be removed.".to_string());
    }
    move_to_trash(path)?;
    Ok("Extension moved to the trash.".to_string())
}
