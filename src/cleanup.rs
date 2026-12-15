//! Safe cleanup targets: user caches, trash and package-manager caches.

use std::fs;
use std::path::{Path, PathBuf};

use crate::detect::environment;
use crate::util::{
    cache_home, data_home, delete_permanently, euid, path_size, run, run_privileged_with,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupKind {
    UserDir,
    Trash,
    Command,
}

#[derive(Debug, Clone)]
pub struct CleanupTarget {
    pub key: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub size: u64,
    pub kind: CleanupKind,
    pub path: String,
    pub command: Vec<String>,
    pub requires_root: bool,
    pub note: String,
}

fn display_name(raw: String) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) if first.is_alphabetic() => {
            first.to_uppercase().collect::<String>() + chars.as_str()
        }
        _ => raw,
    }
}

fn cache_targets() -> Vec<CleanupTarget> {
    let root = cache_home();
    if !root.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut targets = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        let size = path_size(&path);
        if size < 1024 * 1024 {
            continue;
        }
        targets.push(CleanupTarget {
            key: format!("cache:{}", path.display()),
            name: path
                .file_name()
                .map(|value| display_name(value.to_string_lossy().to_string()))
                .unwrap_or_else(|| "Cache".to_string()),
            description: "User cache - recreated automatically when needed.".to_string(),
            category: "User caches".to_string(),
            size,
            kind: CleanupKind::UserDir,
            path: path.display().to_string(),
            command: Vec::new(),
            requires_root: false,
            note: String::new(),
        });
    }
    targets.sort_by_key(|target| std::cmp::Reverse(target.size));
    targets
}

fn trash_target() -> Option<CleanupTarget> {
    let trash_files = data_home().join("Trash/files");
    let size = if trash_files.is_dir() {
        path_size(&trash_files)
    } else {
        0
    };
    if size == 0 {
        return None;
    }
    Some(CleanupTarget {
        key: "trash".to_string(),
        name: "Trash".to_string(),
        description: "Permanently delete files that are already in the trash.".to_string(),
        category: "User data".to_string(),
        size,
        kind: CleanupKind::Trash,
        path: trash_files.display().to_string(),
        command: Vec::new(),
        requires_root: false,
        note: String::new(),
    })
}

fn pm_cache_target() -> Option<CleanupTarget> {
    let pm = environment().primary_pm?;
    let (label, directory, command): (&str, &str, &[&str]) = match pm {
        "pacman" => (
            "pacman package cache",
            "/var/cache/pacman/pkg",
            &["pacman", "-Sc", "--noconfirm"],
        ),
        "apt" => (
            "APT package archive",
            "/var/cache/apt/archives",
            &["apt-get", "clean"],
        ),
        "dnf" => ("DNF cache", "/var/cache/dnf", &["dnf", "clean", "all"]),
        "zypper" => (
            "Zypper cache",
            "/var/cache/zypp",
            &["zypper", "clean", "--all"],
        ),
        "apk" => ("apk cache", "/var/cache/apk", &["apk", "cache", "clean"]),
        _ => return None,
    };
    let path = PathBuf::from(directory);
    let size = if path.is_dir() { path_size(&path) } else { 0 };
    Some(CleanupTarget {
        key: format!("pmcache:{}", pm),
        name: label.to_string(),
        description: "Cached package files - installed programs are not affected.".to_string(),
        category: "System caches".to_string(),
        size,
        kind: CleanupKind::Command,
        path: path.display().to_string(),
        command: command.iter().map(|part| part.to_string()).collect(),
        requires_root: true,
        note: if euid() != 0 {
            "Administrator password required".to_string()
        } else {
            String::new()
        },
    })
}

pub fn list_cleanup_targets() -> Vec<CleanupTarget> {
    let mut targets = cache_targets();
    if let Some(trash) = trash_target() {
        targets.push(trash);
    }
    if let Some(cache) = pm_cache_target() {
        targets.push(cache);
    }
    targets
}

pub fn cleanup_summary(target: &CleanupTarget) -> String {
    if target.note.is_empty() {
        target.description.clone()
    } else {
        format!("{} · {}", target.description, target.note)
    }
}

pub fn run_cleanup(targets: &[CleanupTarget], password: Option<&str>) -> (usize, Vec<String>, u64) {
    let mut ok_count = 0usize;
    let mut errors = Vec::new();
    let mut freed = 0u64;
    for target in targets {
        match target.kind {
            CleanupKind::UserDir => {
                match delete_permanently(Path::new(&target.path), &[cache_home()]) {
                    Ok(()) => {
                        ok_count += 1;
                        freed += target.size;
                    }
                    Err(err) => errors.push(format!("{}: {}", target.name, err)),
                }
            }
            CleanupKind::Trash => {
                let result = run(&["gio", "trash", "--empty"]);
                if result.ok() {
                    ok_count += 1;
                    freed += target.size;
                } else {
                    errors.push(format!("{}: {}", target.name, result.combined()));
                }
            }
            CleanupKind::Command => {
                let result = if target.requires_root && euid() != 0 {
                    run_privileged_with(&target.command, password)
                } else {
                    crate::util::run_strings(&target.command)
                };
                if result.ok() {
                    ok_count += 1;
                    freed += target.size;
                } else {
                    errors.push(format!(
                        "{}: {}",
                        target.name,
                        crate::util::shorten(&result.combined(), 300)
                    ));
                }
            }
        }
    }
    (ok_count, errors, freed)
}
