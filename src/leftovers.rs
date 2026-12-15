//! Conservative heuristic detection of user data folders without an app.
//!
//! Anything that *might* still belong to an installed application is marked
//! as "in use" and hidden by default.  Only top-level folders inside the
//! user's config/data directories are considered, and deletions go to the
//! trash by default.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::packages::{appimage_dirs, installed_package_names, localized, parse_desktop};
use crate::util::{
    age_days, config_home, data_home, home, human_size, path_size, remove_user_path, run, which,
};

/// Folders that are shared infrastructure, not per-app data.
const ALWAYS_KEEP: &[&str] = &[
    "applications",
    "autostart",
    "dconf",
    "glib-2.0",
    "gtk-2.0",
    "gtk-3.0",
    "gtk-4.0",
    "fontconfig",
    "fonts",
    "icons",
    "mime",
    "mimeapps.list",
    "systemd",
    "pulse",
    "pipewire",
    "wireplumber",
    "gvfs",
    "gvfs-metadata",
    "flatpak",
    "snap",
    "gnome-shell",
    "gnome-session",
    "nautilus",
    "ibus",
    "fcitx5",
    "fcitx",
    "qt5ct",
    "qt6ct",
    "kde",
    "kde4",
    "kdedefaults",
    "kded5",
    "kded6",
    "kactivitymanagerd",
    "kglobalaccel",
    "klipper",
    "krunner",
    "kscreen",
    "kwin",
    "kxmlgui5",
    "kio",
    "kio_http",
    "kwalletd",
    "plasma",
    "plasmashell",
    "plasmarc",
    "kdeglobals",
    "trolltech.conf",
    "user-dirs.dirs",
    "user-dirs.locale",
    "recently-used.xbel",
    "trash",
    "tuxuninstaller",
    "session",
    "dbus-1",
    "enchant",
    "hunspell",
    "aspell",
    "pkgconfig",
    "mesa_shader_cache",
    "mesa_shader_cache_db",
    "nv",
    "amdgpu",
    "libreoffice",
    "python",
    "pip",
    "node",
    "npm",
    "yarn",
    "pnpm",
    "cargo",
    "rustup",
    "go",
    "gopls",
    "nvim",
    "vim",
    "git",
    "ssh",
    "gnupg",
    "keepassxc",
    "umu",
    "umu-launcher",
    "dxvk",
    "vkd3d",
    "vkd3d-proton",
    "gamescope",
    "mangohud",
    "gamemode",
    "proton",
    "wine",
    "winetricks",
    "doc",
    "menus",
    "kde.org",
    "libkunitconversion",
    "icc",
    "color",
    "home",
    "root",
    "bin",
    "sbin",
    "opt",
    "etc",
    "var",
    "usr",
    "lib",
    "lib64",
    "boot",
    "dev",
    "proc",
    "run",
    "sys",
    "tmp",
    "media",
    "mnt",
    "srv",
    "desktop",
    "documents",
    "downloads",
    "music",
    "pictures",
    "videos",
    "public",
    "templates",
    "lost+found",
];

#[derive(Debug, Clone)]
pub struct Leftover {
    pub key: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub age: u64,
    pub likely_orphan: bool,
    pub match_note: String,
}

fn split_regex() -> &'static Regex {
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    SPLIT.get_or_init(|| Regex::new(r"[-_.\s]+").expect("valid split regex"))
}

fn norm(value: &str) -> String {
    let lower = value.to_lowercase();
    let normalized: String = lower
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { ' ' })
        .collect();
    normalized.split_whitespace().collect::<Vec<_>>().join("")
}

fn add_token(exact: &mut HashSet<String>, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    exact.insert(value.to_lowercase());
    let normalized = norm(value);
    if !normalized.is_empty() {
        exact.insert(normalized);
    }
}

fn collect_tokens() -> (HashSet<String>, HashSet<String>) {
    let mut exact: HashSet<String> = HashSet::new();

    for name in installed_package_names() {
        if name.is_empty() {
            continue;
        }
        add_token(&mut exact, &name);
        for part in split_regex().split(&name.to_lowercase()) {
            if part.chars().count() >= 4 {
                add_token(&mut exact, part);
            }
        }
    }

    let desktop_dirs = [
        data_home().join("applications"),
        home().join(".local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    for directory in desktop_dirs {
        let Ok(files) = fs::read_dir(&directory) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            let Some(stem) = path.file_stem() else {
                continue;
            };
            let stem = stem.to_string_lossy().to_string();
            add_token(&mut exact, &stem);
            if let Some(entry) = parse_desktop(&path) {
                let name = localized(&entry, "Name");
                if !name.is_empty() {
                    add_token(&mut exact, &name);
                }
            }
        }
    }

    if which("flatpak").is_some() {
        let result = run(&["flatpak", "list", "--app", "--columns=application,name"]);
        if result.ok() {
            for line in result.out.lines() {
                for value in line.split('\t') {
                    add_token(&mut exact, value);
                    if let Some(last) = value.trim().split('.').next_back() {
                        add_token(&mut exact, last);
                    }
                }
            }
        }
    }

    if which("snap").is_some() {
        let result = run(&["snap", "list"]);
        if result.ok() {
            for line in result.out.lines().skip(1) {
                if let Some(name) = line.split_whitespace().next() {
                    add_token(&mut exact, name);
                }
            }
        }
    }

    for directory in appimage_dirs() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let extension = path
                .extension()
                .map(|value| value.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if extension == "appimage" || extension == "app" {
                if let Some(stem) = path.file_stem() {
                    add_token(&mut exact, &stem.to_string_lossy());
                }
            }
        }
    }

    for vendor in [
        "brave",
        "chrome",
        "chromium",
        "edge",
        "firefox",
        "thunderbird",
        "libreoffice",
        "onlyoffice",
        "steam",
        "lutris",
        "heroic",
        "bottles",
        "discord",
        "slack",
        "zoom",
        "teams",
        "spotify",
        "obs",
        "gimp",
        "inkscape",
        "krita",
        "blender",
        "code",
        "vscode",
        "cursor",
        "telegram",
        "signal",
        "element",
        "minecraft",
    ] {
        exact.insert(vendor.to_string());
    }

    // Add word pieces and short combinations, so that folders such as
    // "com.epicgames.eglv2" match "epic_games_launcher" and vice versa.
    let initial: Vec<String> = exact.iter().cloned().collect();
    for value in initial {
        let pieces: Vec<String> = split_regex()
            .split(&value.to_lowercase())
            .filter(|piece| piece.chars().count() >= 3)
            .map(str::to_string)
            .collect();
        for piece in &pieces {
            add_token(&mut exact, piece);
        }
        for pair in pieces.windows(2) {
            let combined = norm(&format!("{}{}", pair[0], pair[1]));
            if !combined.is_empty() {
                exact.insert(combined);
            }
        }
    }

    let parts: HashSet<String> = exact
        .iter()
        .filter(|token| token.chars().count() >= 4 && token.chars().all(char::is_alphabetic))
        .cloned()
        .collect();
    (exact, parts)
}

fn looks_used(name: &str, exact: &HashSet<String>, parts: &HashSet<String>) -> (bool, String) {
    let folded = name.to_lowercase();
    let normalized = norm(name);
    if ALWAYS_KEEP.contains(&folded.as_str()) || ALWAYS_KEEP.contains(&normalized.as_str()) {
        return (true, "System folder".to_string());
    }
    if exact.contains(&folded) || exact.contains(&normalized) {
        return (true, "Matching package found".to_string());
    }
    for token in parts {
        if token == &normalized {
            return (true, "Matching package found".to_string());
        }
        if normalized.chars().count() >= 4
            && (normalized.starts_with(token) || token.starts_with(&normalized))
        {
            return (true, format!("Similar to \"{}\"", token));
        }
        if token.chars().count() >= 5 && normalized.contains(token) {
            return (true, format!("Similar to \"{}\"", token));
        }
    }
    (false, String::new())
}

fn build_leftover(
    path: &Path,
    kind: &str,
    exact: &HashSet<String>,
    parts: &HashSet<String>,
) -> Option<Leftover> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let (used, note) = looks_used(&name, exact, parts);
    let size = path_size(path);
    if size == 0 {
        return None;
    }
    Some(Leftover {
        key: format!("{}:{}", kind, path.display()),
        name,
        path: path.display().to_string(),
        kind: kind.to_string(),
        size,
        age: age_days(path),
        likely_orphan: !used,
        match_note: note,
    })
}

fn scan_location(
    root: &Path,
    kind: &str,
    exact: &HashSet<String>,
    parts: &HashSet<String>,
) -> Vec<Leftover> {
    if !root.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let children: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && !path.is_symlink()
                && !path
                    .file_name()
                    .map(|name| name.to_string_lossy().starts_with('.'))
                    .unwrap_or(true)
        })
        .collect();
    if children.is_empty() {
        return Vec::new();
    }

    let mut items = Vec::new();
    let chunk_size = children.len().div_ceil(6).max(1);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in children.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .filter_map(|path| build_leftover(path, kind, exact, parts))
                    .collect::<Vec<_>>()
            }));
        }
        for handle in handles {
            if let Ok(mut part) = handle.join() {
                items.append(&mut part);
            }
        }
    });
    items
}

pub fn scan_leftovers() -> Vec<Leftover> {
    let (exact, parts) = collect_tokens();
    let mut items = scan_location(&config_home(), "Configuration", &exact, &parts);
    items.extend(scan_location(
        &data_home(),
        "Application data",
        &exact,
        &parts,
    ));
    items.extend(scan_location(
        &home().join(".var/app"),
        "Flatpak data",
        &exact,
        &parts,
    ));
    items.extend(scan_location(
        &home().join("snap"),
        "Snap data",
        &exact,
        &parts,
    ));
    items.sort_by_key(|item| std::cmp::Reverse(item.size));
    items
}

pub fn leftover_summary(item: &Leftover) -> String {
    let age = if item.age == 0 {
        "used today".to_string()
    } else if item.age == 1 {
        "untouched for 1 day".to_string()
    } else {
        format!("untouched for {} days", item.age)
    };
    format!("{} · {} · {}", item.kind, human_size(item.size), age)
}

pub fn delete_leftovers(items: &[Leftover], use_trash: bool) -> (usize, Vec<String>, u64) {
    let mut removed = 0usize;
    let mut errors = Vec::new();
    let mut freed = 0u64;
    let mut roots = vec![config_home(), data_home()];
    for extra in [home().join(".var/app"), home().join("snap")] {
        if extra.is_dir() {
            roots.push(extra);
        }
    }
    for item in items {
        match remove_user_path(Path::new(&item.path), use_trash, &roots) {
            Ok(()) => {
                removed += 1;
                freed += item.size;
            }
            Err(err) => errors.push(format!("{}: {}", item.name, err)),
        }
    }
    (removed, errors, freed)
}
