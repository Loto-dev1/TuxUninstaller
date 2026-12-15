//! Discover installed applications and remove only what is safe.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::detect::environment;
use crate::settings::Settings;
use crate::util::{
    cache_home, config_home, data_home, euid, has, home, human_size, is_executable, is_within,
    path_size, remove_user_path, run, run_privileged_with, run_strings, state_home,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    System,
    Flatpak,
    Snap,
    AppImage,
    Local,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Flatpak => "Flatpak",
            Self::Snap => "Snap",
            Self::AppImage => "AppImage",
            Self::Local => "Local",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppEntry {
    #[allow(dead_code)]
    pub key: String,
    pub name: String,
    pub description: String,
    #[allow(dead_code)]
    pub icon: String,
    pub exec_line: String,
    pub source: Source,
    pub package: Option<String>,
    pub version: String,
    pub installation: String,
    pub desktop_file: String,
    pub appimage_path: String,
    pub size_text: String,
    pub protected: bool,
    pub protected_reason: String,
    pub dependency: bool,
    pub legacy: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub apps: Vec<AppEntry>,
    pub hidden_protected: usize,
    pub warnings: Vec<String>,
}

const LEFTOVER_PACKAGING_SUFFIXES: &[&str] = &[
    "appimage", "desktop", "launcher", "binary", "bin", "git", "svn", "hg", "nightly", "stable",
    "beta", "alpha", "dev", "debug", "dbg", "x86", "amd64", "aarch64", "arm64", "noarch", "linux",
    "app",
];

/// Turn a package id or display name into a forgiving search term for folders
/// left behind in the user's home. Reverse-DNS ids keep only the application
/// component, packaging suffixes and trailing versions are removed, and
/// punctuation becomes a single hyphen.
fn normalize_leftover_term(raw: &str) -> String {
    let mut value = raw.trim().to_lowercase();
    if value.is_empty() {
        return String::new();
    }

    // Flatpak and reverse-DNS ids: com.example.App -> App. Version strings
    // such as `foo-1.2.3` also contain dots, so every component has to look
    // like a name (start with a letter) before the prefix is dropped.
    if looks_like_reverse_dns(&value) {
        if let Some(last) = value.rsplit('.').find(|part| !part.is_empty()) {
            value = last.to_string();
        }
    }

    let mut term = String::with_capacity(value.len());
    let mut last_was_separator = true;
    for ch in value.chars() {
        if ch.is_alphanumeric() {
            term.push(ch);
            last_was_separator = false;
        } else if !last_was_separator {
            term.push('-');
            last_was_separator = true;
        }
    }
    while term.ends_with('-') {
        term.pop();
    }
    if term.is_empty() {
        return term;
    }

    // Strip packaging suffixes repeatedly, but never the complete name.
    loop {
        let mut next = None;
        for suffix in LEFTOVER_PACKAGING_SUFFIXES {
            let needle = format!("-{suffix}");
            if term.ends_with(&needle) && term.len() > needle.len() {
                let candidate = term[..term.len() - needle.len()]
                    .trim_end_matches('-')
                    .to_string();
                if !candidate.is_empty() {
                    next = Some(candidate);
                    break;
                }
            }
        }
        match next {
            Some(candidate) if candidate != term => term = candidate,
            _ => break,
        }
    }

    // Drop trailing version components such as -1.2.3, -v2, -rc1 or -20260101.
    while let Some((head, tail)) = term.rsplit_once('-') {
        if head.is_empty() || !is_version_component(tail) {
            break;
        }
        term = head.to_string();
    }
    term
}

/// Reverse-DNS style ids have at least three dot-separated components and each
/// component begins with a letter. This keeps names like `foo-1.2.3` from being
/// mistaken for an id and reduced to `3`.
fn looks_like_reverse_dns(value: &str) -> bool {
    let mut components = 0;
    for part in value.split('.') {
        if part.is_empty() || !part.chars().next().is_some_and(|ch| ch.is_alphabetic()) {
            return false;
        }
        components += 1;
    }
    components >= 3
}

fn is_version_component(token: &str) -> bool {
    let token = token.strip_prefix('v').unwrap_or(token);
    if token.is_empty() {
        return false;
    }
    if token.chars().all(|ch| ch.is_ascii_digit()) {
        return true;
    }
    let prefix: String = token
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .collect();
    let digits: String = token.chars().skip(prefix.len()).collect();
    !digits.is_empty()
        && digits.chars().all(|ch| ch.is_ascii_digit())
        && matches!(
            prefix.as_str(),
            "rc" | "alpha" | "beta" | "pre" | "p" | "r" | "build" | "post" | "snapshot"
        )
}

fn is_generic_leftover_term(term: &str) -> bool {
    matches!(
        term,
        "client" | "desktop" | "launcher" | "runner" | "wrapper" | "application" | "electron"
    )
}

/// Best search term for the Leftovers tab after uninstalling `name`.
/// Prefer the package id because it usually matches folder names, but fall
/// back to the display name for generic Flatpak ids such as `com.foo.Client`.
pub fn leftover_search_query(package: Option<&str>, name: &str) -> String {
    let package_term = package.map(normalize_leftover_term).unwrap_or_default();
    let name_term = normalize_leftover_term(name);
    if package_term.is_empty() {
        name_term
    } else if name_term.is_empty() || !is_generic_leftover_term(&package_term) {
        package_term
    } else {
        name_term
    }
}

const CORE_PATTERNS: &[&str] = &[
    r"^linux($|-)",
    r"^linux-(image|headers|firmware|modules|api|libc)",
    r"^kernel",
    r"^systemd",
    r"^glibc",
    r"^libc6$",
    r"^musl",
    r"^pacman$",
    r"^apt$",
    r"^dpkg$",
    r"^rpm$",
    r"^dnf$",
    r"^zypper$",
    r"^apk-tools$",
    r"^xbps$",
    r"^portage$",
    r"^bash$",
    r"^coreutils$",
    r"^filesystem$",
    r"^dbus",
    r"^polkit",
    r"^sudo$",
    r"^shadow$",
    r"^util-linux$",
    r"^e2fsprogs$",
    r"^grub",
    r"^systemd-boot",
    r"^os-prober$",
    r"^networkmanager$",
    r"^mesa",
    r"^nvidia",
    r"^amdgpu",
    r"^xf86-video",
    r"^xorg-server",
    r"^wayland$",
    r"^bluez",
    r"^pipewire",
    r"^wireplumber",
    r"^pulseaudio$",
    r"^gnome-shell$",
    r"^gnome-session",
    r"^mutter$",
    r"^plasma-desktop$",
    r"^plasmashell$",
    r"^kwin",
    r"^xfce4-session$",
    r"^xfwm4$",
    r"^cinnamon$",
    r"^muffin$",
    r"^mate-session",
    r"^lxqt-session$",
    r"^sddm$",
    r"^gdm",
    r"^lightdm",
    r"^greetd$",
    r"^sway$",
    r"^hyprland$",
    r"^budgie-desktop$",
    r"^cosmic-session$",
    r"^snapd$",
    r"^flatpak$",
];

fn core_regex() -> &'static Regex {
    static CORE: OnceLock<Regex> = OnceLock::new();
    CORE.get_or_init(|| Regex::new(&CORE_PATTERNS.join("|")).expect("valid core regex"))
}

fn snap_protected(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "core"
        || lower == "bare"
        || lower == "snapd"
        || lower.starts_with("core")
        || lower.starts_with("gnome-")
        || lower.starts_with("kde-frameworks")
        || lower.starts_with("gtk-common-themes")
}

pub(crate) fn appimage_dirs() -> Vec<PathBuf> {
    vec![
        home().join("Applications"),
        home().join("AppImages"),
        home().join(".local/bin"),
    ]
}

fn locale_chain() -> Vec<String> {
    let raw = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let base = raw.split('.').next().unwrap_or("").to_string();
    if base.is_empty() || base == "C" || base == "POSIX" {
        return Vec::new();
    }
    let mut chain = vec![base.clone()];
    if let Some(language) = base.split('_').next() {
        if language != base {
            chain.push(language.to_string());
        }
    }
    chain
}

pub(crate) fn localized(entry: &HashMap<String, String>, key: &str) -> String {
    // TuxUninstaller is an English-only interface. Desktop entries almost
    // always provide an untranslated base value, so prefer it over a localized
    // variant that would otherwise mix languages inside the UI.
    if let Some(value) = entry.get(key) {
        if !value.is_empty() {
            return value.clone();
        }
    }
    for language in locale_chain() {
        if let Some(value) = entry.get(&format!("{}[{}]", key, language)) {
            if !value.is_empty() {
                return value.clone();
            }
        }
    }
    String::new()
}

fn desktop_bool(value: Option<&String>) -> bool {
    matches!(
        value.map(|value| value.trim().to_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    )
}

pub(crate) fn parse_desktop(path: &Path) -> Option<HashMap<String, String>> {
    let text = fs::read_to_string(path).ok()?;
    let mut entry = HashMap::new();
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        entry
            .entry(key.trim().to_string())
            .or_insert_with(|| value.trim().to_string());
    }
    (!entry.is_empty()).then_some(entry)
}

pub(crate) fn desktop_allowed(entry: &HashMap<String, String>) -> bool {
    let desktop = environment().desktop.to_uppercase();
    let tokens: HashSet<&str> = desktop
        .split([':', ';'])
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return true;
    }
    if let Some(only) = entry.get("OnlyShowIn") {
        let only: HashSet<String> = only
            .split(';')
            .filter(|value| !value.is_empty())
            .map(|value| value.to_uppercase())
            .collect();
        if !only.is_empty() && only.is_disjoint(&tokens.iter().map(|v| v.to_string()).collect()) {
            return false;
        }
    }
    if let Some(not_show) = entry.get("NotShowIn") {
        let not_show: HashSet<String> = not_show
            .split(';')
            .filter(|value| !value.is_empty())
            .map(|value| value.to_uppercase())
            .collect();
        if not_show
            .intersection(&tokens.iter().map(|v| v.to_string()).collect())
            .next()
            .is_some()
        {
            return false;
        }
    }
    true
}

fn exec_program(exec_line: &str) -> String {
    let mut cleaned = String::new();
    let mut skip_next = false;
    for part in exec_line.split_whitespace() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if part.starts_with('%') && part.len() == 2 {
            continue;
        }
        if part.starts_with('%') && part.len() == 1 {
            skip_next = true;
            continue;
        }
        if !cleaned.is_empty() {
            cleaned.push(' ');
        }
        cleaned.push_str(part);
    }
    let cleaned = cleaned.trim().trim_matches('"').trim_matches('\'');
    cleaned.split_whitespace().next().unwrap_or("").to_string()
}

fn desktop_dirs() -> Vec<(PathBuf, Source)> {
    let mut dirs = vec![(crate::util::data_home().join("applications"), Source::Local)];
    let mut seen: HashSet<String> = dirs
        .iter()
        .map(|(path, _)| path.display().to_string())
        .collect();
    let raw = std::env::var("XDG_DATA_DIRS")
        .unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for entry in raw.split(':') {
        if entry.is_empty() {
            continue;
        }
        if entry.contains("flatpak") || entry.contains("snapd") || entry.contains("/snap/") {
            continue;
        }
        let path = PathBuf::from(entry).join("applications");
        if seen.insert(path.display().to_string()) {
            dirs.push((path, Source::System));
        }
    }
    dirs.into_iter().filter(|(path, _)| path.is_dir()).collect()
}

fn scan_desktop_entries() -> Vec<AppEntry> {
    let mut apps: HashMap<String, AppEntry> = HashMap::new();
    let mut hidden: HashSet<String> = HashSet::new();
    for (directory, source) in desktop_dirs() {
        let Ok(files) = fs::read_dir(&directory) else {
            continue;
        };
        let mut files: Vec<PathBuf> = files
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .map(|ext| ext == "desktop")
                    .unwrap_or(false)
            })
            .collect();
        files.sort();
        for file in files {
            let Some(entry) = parse_desktop(&file) else {
                continue;
            };
            if entry
                .get("Type")
                .map(|value| value.as_str())
                .unwrap_or("Application")
                != "Application"
            {
                continue;
            }
            let key = format!(
                "desktop:{}",
                file.file_name().unwrap_or_default().to_string_lossy()
            );
            if desktop_bool(entry.get("Hidden")) {
                apps.remove(&key);
                hidden.insert(key);
                continue;
            }
            if desktop_bool(entry.get("NoDisplay")) || !desktop_allowed(&entry) {
                continue;
            }
            let exec_line = entry.get("Exec").cloned().unwrap_or_default();
            if exec_line.trim().is_empty() {
                continue;
            }
            if let Some(try_exec) = entry.get("TryExec") {
                let path = Path::new(try_exec);
                let found = (path.is_absolute() && path.exists())
                    || (!try_exec.is_empty() && crate::util::which(try_exec).is_some());
                if !found {
                    continue;
                }
            }
            if hidden.contains(&key) || apps.contains_key(&key) {
                continue;
            }
            let name = localized(&entry, "Name");
            apps.insert(
                key.clone(),
                AppEntry {
                    key,
                    name: if name.is_empty() {
                        file.file_stem()
                            .map(|value| value.to_string_lossy().to_string())
                            .unwrap_or_default()
                    } else {
                        name
                    },
                    description: localized(&entry, "Comment"),
                    icon: entry.get("Icon").cloned().unwrap_or_default(),
                    exec_line,
                    source,
                    package: None,
                    version: String::new(),
                    installation: String::new(),
                    desktop_file: file.display().to_string(),
                    appimage_path: String::new(),
                    size_text: String::new(),
                    protected: false,
                    protected_reason: String::new(),
                    dependency: false,
                    legacy: false,
                },
            );
        }
    }
    apps.into_values().collect()
}

fn explicit_packages(pm: Option<&str>) -> Option<HashSet<String>> {
    match pm {
        Some("pacman") => {
            let result = run(&["pacman", "-Qeq"]);
            result
                .ok()
                .then(|| result.out.split_whitespace().map(str::to_string).collect())
        }
        Some("apt") => {
            let result = run(&["apt-mark", "showmanual"]);
            result
                .ok()
                .then(|| result.out.split_whitespace().map(str::to_string).collect())
        }
        Some("dnf") => {
            let result = run(&["dnf", "-q", "history", "userinstalled"]);
            result
                .ok()
                .then(|| result.out.split_whitespace().map(str::to_string).collect())
        }
        Some("zypper") => {
            let result = run(&["rpm", "-qa", "--qf", "%{NAME}\\n"]);
            if !result.ok() {
                return None;
            }
            let installed: HashSet<String> = result
                .out
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            let auto_text = fs::read_to_string("/var/lib/zypp/AutoInstalled").ok()?;
            let mut automatic = HashSet::new();
            for line in auto_text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let name = line
                    .rsplit_once('-')
                    .and_then(|(left, _)| left.rsplit_once('-'))
                    .map(|(name, _)| name.to_string())
                    .unwrap_or_else(|| line.to_string());
                automatic.insert(name);
            }
            Some(installed.difference(&automatic).cloned().collect())
        }
        Some("apk") => {
            let text = fs::read_to_string("/etc/apk/world").ok()?;
            Some(
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(|line| line.split('=').next().unwrap_or(line).to_string())
                    .collect(),
            )
        }
        Some("xbps") => {
            let result = run(&["xbps-query", "-m"]);
            result
                .ok()
                .then(|| result.out.split_whitespace().map(str::to_string).collect())
        }
        Some("emerge") => {
            let text = fs::read_to_string("/var/lib/portage/world").ok()?;
            Some(
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(|line| {
                        line.rsplit('/')
                            .next()
                            .unwrap_or(line)
                            .split(':')
                            .next()
                            .unwrap_or(line)
                            .to_string()
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

fn essential_packages(pm: Option<&str>) -> HashSet<String> {
    let mut names = HashSet::new();
    match pm {
        Some("apt") => {
            let result = run(&[
                "dpkg-query",
                "-W",
                "-f=${Package}\\t${Essential}\\t${Priority}\\n",
            ]);
            if result.ok() {
                for line in result.out.lines() {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 3
                        && (parts[1] == "yes" || parts[2] == "required" || parts[2] == "important")
                    {
                        names.insert(parts[0].to_string());
                    }
                }
            }
        }
        Some("pacman") => {
            for group in ["base", "base-devel"] {
                let result = run(&["pacman", "-Qqg", group]);
                if result.ok() {
                    names.extend(result.out.split_whitespace().map(str::to_string));
                }
            }
        }
        _ => {}
    }
    names
}

fn owner_of(path: &str, pm: Option<&str>) -> Option<String> {
    match pm {
        Some("pacman") => {
            let result = run(&["pacman", "-Qo", "--", path]);
            if result.ok() {
                result
                    .out
                    .split("is owned by ")
                    .nth(1)
                    .map(|rest| rest.split_whitespace().next().unwrap_or(rest).to_string())
            } else {
                None
            }
        }
        Some("apt") => {
            let result = run(&["dpkg", "-S", path]);
            if result.ok() {
                result
                    .out
                    .split(':')
                    .next()
                    .map(|value| value.split(',').next().unwrap_or(value).trim().to_string())
            } else {
                None
            }
        }
        Some("dnf" | "zypper") => {
            let result = run(&["rpm", "-q", "--qf", "%{NAME}", "-f", path]);
            if result.ok() {
                result.out.lines().next().map(str::trim).map(str::to_string)
            } else {
                None
            }
        }
        Some("apk") => {
            let result = run(&["apk", "info", "--who-owns", path]);
            if result.ok() {
                result.out.split("owned by ").nth(1).map(|value| {
                    let mut value = value.trim().to_string();
                    if let Some(index) = value.find("-r") {
                        value.truncate(index);
                    }
                    value
                })
            } else {
                None
            }
        }
        Some("xbps") => {
            let result = run(&["xbps-query", "-o", path]);
            if result.ok() {
                result.out.split(':').nth(1).map(|value| {
                    value
                        .trim()
                        .rsplit_once('-')
                        .map(|(name, _)| name)
                        .unwrap_or(value)
                        .to_string()
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

fn resolve_owners(paths: &[String], pm: Option<&str>) -> HashMap<String, String> {
    let mut result = HashMap::new();
    match pm {
        Some("pacman") => {
            for chunk in paths.chunks(40) {
                let mut args = vec!["pacman".to_string(), "-Qo".to_string(), "--".to_string()];
                args.extend(chunk.iter().cloned());
                let result_cmd = run_strings(&args);
                for line in result_cmd.out.lines() {
                    if let Some((path, rest)) = line.split_once(" is owned by ") {
                        if let Some(package) = rest.split_whitespace().next() {
                            result.insert(path.to_string(), package.to_string());
                        }
                    }
                }
            }
        }
        Some("apt") => {
            for chunk in paths.chunks(30) {
                let mut args = vec!["dpkg".to_string(), "-S".to_string()];
                args.extend(chunk.iter().cloned());
                let result_cmd = run_strings(&args);
                for line in result_cmd.out.lines() {
                    if let Some((packages, path)) = line.split_once(':') {
                        if let Some(package) = packages.split(',').next() {
                            result.insert(path.trim().to_string(), package.trim().to_string());
                        }
                    }
                }
            }
        }
        _ => {}
    }
    for path in paths {
        if !result.contains_key(path) {
            if let Some(owner) = owner_of(path, pm) {
                result.insert(path.clone(), owner);
            }
        }
    }
    result
}

fn protected_reason(
    package: Option<&str>,
    pm: Option<&str>,
    explicit: Option<&HashSet<String>>,
    essential: &HashSet<String>,
) -> String {
    let Some(package) = package else {
        return String::new();
    };
    if Path::new("/run/ostree-booted").exists() {
        return "Immutable system (rpm-ostree)".to_string();
    }
    if pm == Some("emerge") {
        return "Portage packages are protected for safety".to_string();
    }
    if essential.contains(package) || core_regex().is_match(package) {
        return "System component".to_string();
    }
    match explicit {
        None => "Installation reason could not be determined".to_string(),
        Some(set) if !set.contains(package) => "Installed as a dependency".to_string(),
        _ => String::new(),
    }
}

fn flatpak_apps() -> Vec<AppEntry> {
    if !has("flatpak") {
        return Vec::new();
    }
    let result = run(&[
        "flatpak",
        "list",
        "--app",
        "--columns=application,name,version,size,origin,installation",
    ]);
    if !result.ok() {
        return Vec::new();
    }
    let export_dirs = [
        crate::util::data_home().join("flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    let mut apps = Vec::new();
    for line in result.out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 || parts[0].trim().is_empty() {
            continue;
        }
        let id = parts[0].trim();
        let name = if parts[1].trim().is_empty() {
            id
        } else {
            parts[1].trim()
        };
        let version = parts.get(2).map(|value| value.trim()).unwrap_or("");
        let size_text = parts.get(3).map(|value| value.trim()).unwrap_or("");
        let installation = parts.get(5).map(|value| value.trim()).unwrap_or("");
        let mut desktop_file = String::new();
        let mut icon = "application-x-executable".to_string();
        let mut description = String::new();
        for directory in &export_dirs {
            let candidate = directory.join(format!("{}.desktop", id));
            if candidate.is_file() {
                desktop_file = candidate.display().to_string();
                if let Some(entry) = parse_desktop(&candidate) {
                    icon = entry
                        .get("Icon")
                        .cloned()
                        .filter(|value| !value.is_empty())
                        .unwrap_or(icon);
                    description = localized(&entry, "Comment");
                }
                break;
            }
        }
        apps.push(AppEntry {
            key: format!("flatpak:{}", id),
            name: name.to_string(),
            description,
            icon,
            exec_line: String::new(),
            source: Source::Flatpak,
            package: Some(id.to_string()),
            version: version.to_string(),
            installation: installation.to_string(),
            desktop_file,
            appimage_path: String::new(),
            size_text: size_text.to_string(),
            protected: false,
            protected_reason: String::new(),
            dependency: false,
            legacy: false,
        });
    }
    apps
}

fn snap_apps() -> Vec<AppEntry> {
    if !has("snap") {
        return Vec::new();
    }
    let result = run(&["snap", "list"]);
    if !result.ok() {
        return Vec::new();
    }
    let desktop_dir = PathBuf::from("/var/lib/snapd/desktop/applications");
    let mut by_snap: HashMap<String, PathBuf> = HashMap::new();
    if let Ok(entries) = fs::read_dir(&desktop_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .map(|ext| ext == "desktop")
                .unwrap_or(false)
            {
                let file = entry.file_name().to_string_lossy().to_string();
                let snap_name = file.split('_').next().unwrap_or(&file).to_string();
                by_snap.entry(snap_name).or_insert(path);
            }
        }
    }
    let mut apps = Vec::new();
    for line in result.out.lines().skip(1) {
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let version = parts.next().unwrap_or("");
        let Some(desktop) = by_snap.get(name) else {
            continue;
        };
        let entry = parse_desktop(desktop).unwrap_or_default();
        let display_name = localized(&entry, "Name");
        let protected = snap_protected(name);
        apps.push(AppEntry {
            key: format!("snap:{}", name),
            name: if display_name.is_empty() {
                name.to_string()
            } else {
                display_name
            },
            description: localized(&entry, "Comment"),
            icon: entry
                .get("Icon")
                .cloned()
                .unwrap_or_else(|| "snap".to_string()),
            exec_line: entry.get("Exec").cloned().unwrap_or_default(),
            source: Source::Snap,
            package: Some(name.to_string()),
            version: version.to_string(),
            installation: "system".to_string(),
            desktop_file: desktop.display().to_string(),
            appimage_path: String::new(),
            size_text: String::new(),
            protected,
            protected_reason: if protected {
                "Snap base system".to_string()
            } else {
                String::new()
            },
            dependency: false,
            legacy: false,
        });
    }
    apps
}

fn appimage_apps(existing: &mut [AppEntry]) -> (Vec<AppEntry>, HashSet<String>) {
    let mut found = Vec::new();
    for directory in appimage_dirs() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_executable(&path) {
                continue;
            }
            let extension = path
                .extension()
                .map(|value| value.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if extension != "appimage" && extension != "app" {
                continue;
            }
            let absolute = path.display().to_string();
            let stem = path
                .file_stem()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_else(|| absolute.clone());
            let size_text = fs::metadata(&path)
                .map(|meta| human_size(meta.len()))
                .unwrap_or_default();
            found.push((path, absolute, stem, size_text));
        }
    }
    let mut matched = HashSet::new();
    let mut result = Vec::new();
    for (path, absolute, stem, size_text) in found {
        if let Some(app) = existing.iter_mut().find(|app| {
            !app.desktop_file.is_empty()
                && is_within(Path::new(&app.desktop_file), &home())
                && app.exec_line.contains(&absolute)
        }) {
            app.source = Source::AppImage;
            app.appimage_path = absolute;
            app.version.clear();
            app.size_text = size_text;
            matched.insert(app.desktop_file.clone());
            result.push(app.clone());
            continue;
        }
        result.push(AppEntry {
            key: format!("appimage:{}", absolute),
            name: stem,
            description: "AppImage file".to_string(),
            icon: "application-x-executable".to_string(),
            exec_line: absolute.clone(),
            source: Source::AppImage,
            package: None,
            version: String::new(),
            installation: String::new(),
            desktop_file: String::new(),
            appimage_path: absolute,
            size_text,
            protected: false,
            protected_reason: String::new(),
            dependency: false,
            legacy: false,
        });
        let _ = path;
    }
    (result, matched)
}

fn mark_local_entries(apps: &mut [AppEntry]) {
    for app in apps {
        if app.source != Source::Local || app.desktop_file.is_empty() {
            continue;
        }
        let program = exec_program(&app.exec_line);
        if program.is_empty() {
            continue;
        }
        let candidate = Path::new(&program);
        let missing = if candidate.is_absolute() {
            !candidate.exists()
        } else {
            crate::util::which(&program).is_none()
        };
        if missing {
            app.legacy = true;
            if app.description.is_empty() {
                app.description = "Program not found".to_string();
            } else {
                app.description.push_str(" · Program not found");
            }
        }
    }
}

pub fn scan_applications(settings: &Settings) -> ScanResult {
    let env = environment();
    let pm = env.primary_pm;
    let mut result = ScanResult::default();

    let mut desktop_apps = scan_desktop_entries();
    let mut flatpak = flatpak_apps();
    let mut snap = snap_apps();
    let (appimages, matched) =
        appimage_apps(&mut [desktop_apps.clone(), flatpak.clone(), snap.clone()].concat());
    desktop_apps.retain(|app| !matched.contains(&app.desktop_file));

    let paths: Vec<String> = desktop_apps
        .iter()
        .filter(|app| app.source == Source::System && !app.desktop_file.is_empty())
        .map(|app| app.desktop_file.clone())
        .collect();
    let owners = resolve_owners(&paths, pm);
    let explicit = explicit_packages(pm);
    let essential = essential_packages(pm);
    let allow_dependencies = settings.allow_dependencies;

    for app in desktop_apps
        .iter_mut()
        .filter(|app| app.source == Source::System)
    {
        if let Some(package) = owners.get(&app.desktop_file).cloned() {
            let reason = protected_reason(Some(&package), pm, explicit.as_ref(), &essential);
            if reason == "Installed as a dependency" && allow_dependencies {
                app.dependency = true;
                app.protected = false;
                app.protected_reason.clear();
            } else {
                app.protected = !reason.is_empty();
                app.protected_reason = reason.clone();
                app.dependency = reason == "Installed as a dependency";
            }
            app.package = Some(package);
        } else {
            app.protected = true;
            app.protected_reason = "Could not map to a package".to_string();
        }
    }

    let mut apps = Vec::new();
    apps.extend(desktop_apps);
    apps.append(&mut flatpak);
    apps.append(&mut snap);
    apps.extend(appimages);

    let mut unique: HashMap<String, AppEntry> = HashMap::new();
    for app in apps {
        unique.entry(app.key.clone()).or_insert(app);
    }
    let mut apps: Vec<AppEntry> = unique.into_values().collect();
    apps.sort_by_key(|left| left.name.to_lowercase());
    mark_local_entries(&mut apps);

    result.hidden_protected = apps.iter().filter(|app| app.protected).count();
    if pm.is_none() {
        result.warnings.push(
            "No supported package manager was found – applications are shown read-only."
                .to_string(),
        );
    }
    result.apps = apps;
    result
}

pub fn installed_package_names() -> HashSet<String> {
    let env = environment();
    let mut names = HashSet::new();
    let result = match env.primary_pm {
        Some("pacman") => run(&["pacman", "-Qq"]),
        Some("apt") => run(&["dpkg-query", "-W", "-f=${Package}\\n"]),
        Some("dnf" | "zypper") => run(&["rpm", "-qa", "--qf", "%{NAME}\\n"]),
        Some("apk") => run(&["apk", "info", "-e"]),
        Some("xbps") => {
            let result = run(&["xbps-query", "-l"]);
            if result.ok() {
                for line in result.out.lines() {
                    if let Some(second) = line.split_whitespace().nth(1) {
                        names.insert(
                            second
                                .rsplit_once('-')
                                .map(|(name, _)| name)
                                .unwrap_or(second)
                                .to_string(),
                        );
                    }
                }
            }
            return names;
        }
        _ => return names,
    };
    if result.ok() {
        names.extend(result.out.split_whitespace().map(str::to_string));
    }
    names
}

fn preview_command(command: &[String]) -> String {
    command
        .iter()
        .map(|part| {
            if part.contains(' ') {
                format!("\"{}\"", part.replace('"', "\\\""))
            } else {
                part.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn package_command(package: &str, pm: Option<&str>) -> Option<Vec<String>> {
    let mut command = match pm {
        Some("pacman") => vec!["pacman", "-Rns", "--noconfirm", package],
        Some("apt") => vec!["apt-get", "remove", "--purge", "-y", package],
        Some("dnf") => vec!["dnf", "remove", "-y", package],
        Some("zypper") => vec!["zypper", "--non-interactive", "remove", package],
        Some("apk") => vec!["apk", "del", package],
        Some("xbps") => vec!["xbps-remove", "-R", package],
        _ => return None,
    }
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<String>>();
    if euid() != 0 {
        command.insert(0, "pkexec".to_string());
    }
    Some(command)
}

/// User folders that are never treated as an application's own data, even if
/// the name happens to match. These are shared desktop, runtime or game
/// folders where deleting them could affect unrelated software or saves.
const CRITICAL_USER_DIRS: &[&str] = &[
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
    "pkgconfig",
    "mesa_shader_cache",
    "mesa_shader_cache_db",
    "steam",
    "wine",
    "proton",
    "umu",
    "umu-launcher",
    "dxvk",
    "vkd3d",
    "vkd3d-proton",
    "gamescope",
    "mangohud",
    "gamemode",
    "akonadi",
    "kaccounts",
    "knotifications5",
    "knotifications6",
    "kservices5",
    "kservices6",
    "kpackage",
    "ktexteditor",
    "kxmlgui6",
    "kis-mime",
    "baloo",
    "libreoffice",
    "git",
    "ssh",
    "gnupg",
    "keepassxc",
    "cargo",
    "rustup",
    "go",
    "npm",
    "node",
    "pip",
    "python",
    "pnpm",
    "yarn",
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

fn is_critical_user_dir(name: &str) -> bool {
    let folded = name.to_lowercase();
    let normalized = normalize_id(name);
    CRITICAL_USER_DIRS.contains(&folded.as_str())
        || CRITICAL_USER_DIRS.contains(&normalized.as_str())
}

fn normalize_id(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

fn add_identifier(ids: &mut HashSet<String>, value: &str, minimum: usize) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let normalized = normalize_id(value);
    if normalized.chars().count() < minimum {
        return;
    }
    if is_critical_user_dir(value) {
        return;
    }
    ids.insert(normalized);
}

fn app_identifiers(app: &AppEntry) -> HashSet<String> {
    let mut ids = HashSet::new();
    // The visible name is useful but weaker than a desktop-file stem, package
    // name or executable name, so it has to be a little longer.
    add_identifier(&mut ids, &app.name, 6);
    if let Some(package) = app.package.as_deref() {
        add_identifier(&mut ids, package, 4);
    }
    if !app.appimage_path.is_empty() {
        if let Some(stem) = Path::new(&app.appimage_path).file_stem() {
            add_identifier(&mut ids, &stem.to_string_lossy(), 4);
        }
    }
    if !app.desktop_file.is_empty() {
        let desktop = Path::new(&app.desktop_file);
        if let Some(stem) = desktop.file_stem() {
            add_identifier(&mut ids, &stem.to_string_lossy(), 4);
        }
    }
    let program = exec_program(&app.exec_line);
    if !program.is_empty() {
        if let Some(name) = Path::new(&program).file_name() {
            add_identifier(&mut ids, &name.to_string_lossy(), 4);
        }
    }
    ids
}

fn matches_identifier(name: &str, ids: &HashSet<String>) -> bool {
    if name.starts_with('.') || is_critical_user_dir(name) {
        return false;
    }
    let normalized = normalize_id(name);
    normalized.chars().count() >= 4 && ids.contains(&normalized)
}

fn user_home() -> Option<PathBuf> {
    let home = home();
    if home.as_os_str().is_empty() || home == Path::new("/") {
        None
    } else {
        Some(home)
    }
}

/// Personal folders that may belong to an application. Shared folders and
/// package-managed system locations are deliberately not part of this list.
fn cleanup_roots(app: &AppEntry) -> Vec<PathBuf> {
    let mut roots = vec![config_home(), data_home(), state_home(), cache_home()];
    // Flatpak and Snap keep their sandbox data in separate trees. Only look
    // there when the entry actually comes from that source, so removing a
    // system package never touches a sandboxed installation of the same app.
    if app.source == Source::Flatpak {
        roots.push(home().join(".var/app"));
    }
    if app.source == Source::Snap {
        roots.push(home().join("snap"));
    }
    roots
}

fn removal_roots(app: &AppEntry) -> Vec<PathBuf> {
    let mut roots = cleanup_roots(app);
    // The exact file paths collected by this module are already checked
    // individually; the home folder is only used as the outer boundary for
    // permanent deletion of those user-owned files.
    roots.push(home());
    roots
}

fn collect_data_folders(root: &Path, ids: &HashSet<String>, targets: &mut HashSet<PathBuf>) {
    if !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let root_resolved = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for entry in entries.flatten() {
        let path = entry.path();
        // Do not follow symlinks: a link could point somewhere unrelated.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
        else {
            continue;
        };
        if !matches_identifier(&name, ids) {
            continue;
        }
        let resolved = path.canonicalize().unwrap_or_else(|_| path.clone());
        if resolved == root_resolved || !resolved.starts_with(&root_resolved) {
            continue;
        }
        targets.insert(path);
    }
}

/// Single configuration files such as `~/.config/<app>rc` or
/// `~/.config/<app>.conf` belong to one application as well. Only exact
/// identifier matches are accepted; shared files keep their names.
fn collect_config_files(root: &Path, ids: &HashSet<String>, targets: &mut HashSet<PathBuf>) {
    if !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(file_name) = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
        else {
            continue;
        };
        let base = if let Some(stem) = file_name
            .strip_suffix(".conf")
            .or_else(|| file_name.strip_suffix(".json"))
            .or_else(|| file_name.strip_suffix(".ini"))
            .or_else(|| file_name.strip_suffix(".toml"))
            .or_else(|| file_name.strip_suffix(".cfg"))
        {
            stem
        } else if let Some(stem) = file_name.strip_suffix("rc") {
            stem
        } else {
            continue;
        };
        if matches_identifier(base, ids) {
            targets.insert(path);
        }
    }
}

const SHARED_ICON_NAMES: &[&str] = &[
    "application-x-executable",
    "application-default-icon",
    "utilities-terminal",
    "system-run",
    "folder",
    "text-x-generic",
];

fn icon_key(value: &str) -> String {
    Path::new(value.trim())
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| value.trim().to_string())
}

fn icon_referenced_elsewhere(icon: &str, own_desktop: &str) -> bool {
    let icon = icon_key(icon);
    let directories = [
        data_home().join("applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        data_home().join("flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
    ];
    for directory in directories {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for file in entries.flatten() {
            let path = file.path();
            if !path
                .extension()
                .map(|ext| ext == "desktop")
                .unwrap_or(false)
            {
                continue;
            }
            if path.display().to_string() == own_desktop {
                continue;
            }
            if let Some(entry) = parse_desktop(&path) {
                if entry.get("Icon").map(|value| icon_key(value)) == Some(icon.clone()) {
                    return true;
                }
            }
        }
    }
    false
}

fn collect_icon_files(root: &Path, icon: &str, depth: usize, targets: &mut HashSet<PathBuf>) {
    if depth > 6 || !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_icon_files(&path, icon, depth + 1, targets);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let matches_name = path.file_stem().map(|stem| stem == icon).unwrap_or(false);
        if !matches_name {
            continue;
        }
        let extension = path
            .extension()
            .map(|value| value.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if matches!(extension.as_str(), "png" | "svg" | "xpm") {
            targets.insert(path);
        }
    }
}

fn collect_icons(app: &AppEntry, targets: &mut HashSet<PathBuf>) {
    let icon = app.icon.trim();
    if icon.is_empty() {
        return;
    }
    let icon_path = Path::new(icon);
    if icon_path.is_absolute() {
        if is_within(icon_path, &home())
            && (icon_path.is_file() || icon_path.is_symlink())
            && !icon_referenced_elsewhere(icon, &app.desktop_file)
        {
            targets.insert(icon_path.to_path_buf());
        }
        return;
    }
    let stem = icon_path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| icon.to_string());
    if stem.chars().count() < 4 || SHARED_ICON_NAMES.contains(&stem.as_str()) {
        return;
    }
    if icon_referenced_elsewhere(&stem, &app.desktop_file) {
        return;
    }
    for root in [
        data_home().join("icons"),
        data_home().join("pixmaps"),
        home().join(".icons"),
    ] {
        collect_icon_files(&root, &stem, 0, targets);
    }
}

fn collect_entry_files(app: &AppEntry, ids: &HashSet<String>, targets: &mut HashSet<PathBuf>) {
    let directories = [
        data_home().join("applications"),
        config_home().join("autostart"),
    ];
    for directory in directories {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for file in entries.flatten() {
            let path = file.path();
            if !path
                .extension()
                .map(|ext| ext == "desktop")
                .unwrap_or(false)
            {
                continue;
            }
            if path.display().to_string() == app.desktop_file {
                continue;
            }
            let Some(stem) = path
                .file_stem()
                .map(|value| value.to_string_lossy().to_string())
            else {
                continue;
            };
            let entry = parse_desktop(&path).unwrap_or_default();
            let name = localized(&entry, "Name");
            let exec = entry.get("Exec").cloned().unwrap_or_default();
            let program = exec_program(&exec);
            let program_name = Path::new(&program)
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            let package_token = app
                .package
                .as_deref()
                .map(|package| {
                    !package.is_empty()
                        && exec
                            .split_whitespace()
                            .any(|token| token.trim_matches('"').trim_matches('\'') == package)
                })
                .unwrap_or(false);
            let refers_to_app = matches_identifier(&stem, ids)
                || matches_identifier(&name, ids)
                || (!program_name.is_empty() && matches_identifier(&program_name, ids))
                || (!app.appimage_path.is_empty() && exec.contains(&app.appimage_path))
                || package_token;
            if refers_to_app {
                targets.insert(path);
            }
        }
    }
}

fn local_program(app: &AppEntry, ids: &HashSet<String>) -> Option<PathBuf> {
    if app.source != Source::Local {
        return None;
    }
    let program = exec_program(&app.exec_line);
    if program.is_empty() {
        return None;
    }
    let path = if program.contains('/') {
        PathBuf::from(&program)
    } else {
        crate::util::which(&program)?
    };
    if !is_within(&path, &home()) || path == Path::new(&app.desktop_file) {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();
    if !matches_identifier(&name, ids) {
        return None;
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() && !meta.file_type().is_symlink() {
        return None;
    }
    Some(path)
}

/// User-owned files and folders that clearly belong to this application.
/// This never includes package-managed paths such as /usr, /etc or /var.
pub fn uninstall_cleanup_paths(app: &AppEntry) -> Vec<PathBuf> {
    if user_home().is_none() {
        return Vec::new();
    }
    let ids = app_identifiers(app);
    let mut targets = HashSet::new();
    for root in cleanup_roots(app) {
        collect_data_folders(&root, &ids, &mut targets);
    }
    for root in [config_home(), state_home()] {
        collect_config_files(&root, &ids, &mut targets);
    }
    collect_icons(app, &mut targets);
    collect_entry_files(app, &ids, &mut targets);
    if let Some(program) = local_program(app, &ids) {
        targets.insert(program);
    }
    // The launcher/AppImage itself is removed as the primary action.
    targets.remove(Path::new(&app.desktop_file));
    targets.remove(Path::new(&app.appimage_path));
    let mut paths: Vec<PathBuf> = targets.into_iter().collect();
    paths.sort();
    paths
}

fn remove_cleanup_paths(
    app: &AppEntry,
    paths: &[PathBuf],
    use_trash: bool,
) -> (usize, u64, Vec<String>) {
    if user_home().is_none() {
        return (0, 0, Vec::new());
    }
    let roots = removal_roots(app);
    let Some(user_home) = user_home() else {
        return (0, 0, Vec::new());
    };
    let mut removed = 0usize;
    let mut freed = 0u64;
    let mut errors = Vec::new();
    for path in paths {
        if !path.exists() && !path.is_symlink() {
            continue;
        }
        if !is_within(path, &user_home) {
            continue;
        }
        let size = path_size(path);
        match remove_user_path(path, use_trash, &roots) {
            Ok(()) => {
                removed += 1;
                freed += size;
            }
            Err(err) => errors.push(format!("{}: {}", path.display(), err)),
        }
    }
    (removed, freed, errors)
}

fn cleanup_summary(removed: usize, freed: u64, use_trash: bool, errors: &[String]) -> String {
    let mut text = String::new();
    if removed > 0 {
        text.push_str(&format!(
            "\n{} personal app data item(s) {} ({}).",
            removed,
            if use_trash {
                "moved to the trash"
            } else {
                "deleted permanently"
            },
            human_size(freed)
        ));
    }
    if !errors.is_empty() {
        text.push_str("\nSome personal files were left in place:");
        for error in errors.iter().take(6) {
            text.push_str(&format!("\n  {}", error));
        }
        if errors.len() > 6 {
            text.push_str(&format!("\n  ... and {} more", errors.len() - 6));
        }
    }
    text
}

pub fn uninstall_preview(app: &AppEntry) -> String {
    match app.source {
        Source::Flatpak => {
            let mut command = if app.installation == "system" && euid() != 0 {
                vec![
                    "pkexec".to_string(),
                    "flatpak".to_string(),
                    "uninstall".to_string(),
                ]
            } else {
                vec!["flatpak".to_string(), "uninstall".to_string()]
            };
            if app.installation == "system" {
                command.push("--system".to_string());
            }
            command.push("-y".to_string());
            command.push(app.package.clone().unwrap_or_default());
            preview_command(&command)
        }
        Source::Snap => {
            let mut command = vec!["snap".to_string(), "remove".to_string()];
            command.push(app.package.clone().unwrap_or_default());
            if euid() != 0 {
                command.insert(0, "pkexec".to_string());
            }
            preview_command(&command)
        }
        Source::AppImage => {
            let mut lines = Vec::new();
            if !app.appimage_path.is_empty() {
                lines.push(format!("Remove AppImage: {:?}", app.appimage_path));
            }
            if let Some(user_home) = user_home() {
                if !app.desktop_file.is_empty()
                    && is_within(Path::new(&app.desktop_file), &user_home)
                {
                    lines.push(format!("Remove launcher: {:?}", app.desktop_file));
                }
            }
            lines.join("\n")
        }
        Source::Local => {
            if app.desktop_file.is_empty() {
                "No command available".to_string()
            } else {
                format!("Remove launcher: {:?}", app.desktop_file)
            }
        }
        Source::System => match app
            .package
            .as_deref()
            .and_then(|pkg| package_command(pkg, environment().primary_pm))
        {
            Some(command) => preview_command(&command),
            None => "No command available".to_string(),
        },
    }
}

pub fn uninstall_application_with(
    app: &AppEntry,
    password: Option<&str>,
    use_trash: bool,
) -> Result<String, String> {
    if app.protected {
        return Err(format!("Protected: {}", app.protected_reason));
    }

    // Collect personal files before the launcher disappears: the desktop file
    // is one of the sources used to identify the application's own folders.
    let cleanup = uninstall_cleanup_paths(app);

    let result = match app.source {
        Source::AppImage => {
            let Some(user_home) = user_home() else {
                return Err("Your home folder could not be determined.".to_string());
            };
            if app.appimage_path.is_empty() {
                return Err("No AppImage file was found for this entry.".to_string());
            }
            let path = Path::new(&app.appimage_path);
            if !is_within(path, &user_home) {
                return Err("AppImage is outside your home folder.".to_string());
            }
            remove_user_path(path, use_trash, &removal_roots(app))?;
            if !app.desktop_file.is_empty() && is_within(Path::new(&app.desktop_file), &home()) {
                let _ =
                    remove_user_path(Path::new(&app.desktop_file), use_trash, &removal_roots(app));
            }
            Ok(if use_trash {
                "AppImage moved to the trash.".to_string()
            } else {
                "AppImage deleted.".to_string()
            })
        }
        Source::Local => {
            let Some(user_home) = user_home() else {
                return Err("Your home folder could not be determined.".to_string());
            };
            if app.desktop_file.is_empty() || !is_within(Path::new(&app.desktop_file), &user_home) {
                return Err("Local launcher is outside your home folder.".to_string());
            }
            remove_user_path(Path::new(&app.desktop_file), use_trash, &removal_roots(app))?;
            Ok(if use_trash {
                "Local launcher moved to the trash.".to_string()
            } else {
                "Local launcher deleted.".to_string()
            })
        }
        Source::Flatpak => {
            let mut command = if app.installation == "system" {
                vec![
                    "flatpak".to_string(),
                    "uninstall".to_string(),
                    "--system".to_string(),
                ]
            } else {
                vec!["flatpak".to_string(), "uninstall".to_string()]
            };
            command.push("-y".to_string());
            command.push(app.package.clone().unwrap_or_default());
            let result = if app.installation == "system" && euid() != 0 {
                run_privileged_with(&command, password)
            } else {
                run_strings(&command)
            };
            if result.ok() {
                Ok(result.combined())
            } else {
                Err(result.combined())
            }
        }
        Source::Snap => {
            let mut command = vec!["snap".to_string(), "remove".to_string()];
            command.push(app.package.clone().unwrap_or_default());
            let result = if euid() == 0 {
                run_strings(&command)
            } else {
                run_privileged_with(&command, password)
            };
            if result.ok() {
                Ok(result.combined())
            } else {
                Err(result.combined())
            }
        }
        Source::System => {
            let Some(package) = app.package.as_deref() else {
                return Err("No package name known.".to_string());
            };
            let Some(mut command) = package_command(package, environment().primary_pm) else {
                return Err("Removal is not implemented for this package manager.".to_string());
            };
            if euid() != 0 {
                command.remove(0); // run_privileged adds pkexec itself
            }
            let result = run_privileged_with(&command, password);
            if result.ok() {
                Ok(result.combined())
            } else {
                Err(result.combined())
            }
        }
    };

    match result {
        Ok(mut detail) => {
            if euid() != 0 {
                let (removed, freed, errors) = remove_cleanup_paths(app, &cleanup, use_trash);
                detail.push_str(&cleanup_summary(removed, freed, use_trash, &errors));
            }
            Ok(detail)
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    #[test]
    fn local_uninstall_removes_only_its_own_user_files() {
        let base = std::env::temp_dir().join(format!("tux-uninstall-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let config = home.join(".config");
        let data = home.join(".local/share");
        let cache = home.join(".cache");
        let state = home.join(".local/state");
        let bin = home.join(".local/bin");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&bin).unwrap();

        let old_home = std::env::var_os("HOME");
        let old_config = std::env::var_os("XDG_CONFIG_HOME");
        let old_data = std::env::var_os("XDG_DATA_HOME");
        let old_cache = std::env::var_os("XDG_CACHE_HOME");
        let old_state = std::env::var_os("XDG_STATE_HOME");
        let old_path = std::env::var_os("PATH");
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", &config);
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var("XDG_CACHE_HOME", &cache);
        std::env::set_var("XDG_STATE_HOME", &state);
        let mut path = OsString::from(bin.as_os_str());
        path.push(":");
        path.push(old_path.clone().unwrap_or_default());
        std::env::set_var("PATH", path);

        let desktop = data.join("applications/tux-test-app.desktop");
        write(
            &desktop,
            "[Desktop Entry]\nType=Application\nName=Tux Test App\nExec=tux-test-app\nIcon=tux-test-app\n",
        );
        let program = bin.join("tux-test-app");
        write(&program, "#!/bin/sh\n");

        for directory in [&config, &data, &cache, &state] {
            write(&directory.join("tux-test-app/owned.txt"), "owned");
            write(&directory.join("tux-test-app-keep/keep.txt"), "keep");
            write(&directory.join("other-app/keep.txt"), "keep");
        }
        let icon = data.join("icons/hicolor/256x256/apps/tux-test-app.png");
        write(&icon, "not-a-real-png");
        let config_file = config.join("tux-test-app.conf");
        write(&config_file, "setting=1\n");
        let config_rc = config.join("tux-test-apprc");
        write(&config_rc, "setting=1\n");
        let unrelated_config = config.join("tux-test-app-keep.conf");
        write(&unrelated_config, "keep\n");
        let shared_config = config.join("gtkrc");
        write(&shared_config, "shared\n");
        let legacy_icon = home.join(".icons/tux-test-app.png");
        write(&legacy_icon, "not-a-real-png");
        let autostart = config.join("autostart/tux-test-app.desktop");
        write(
            &autostart,
            "[Desktop Entry]\nType=Application\nName=Tux Test App\nExec=tux-test-app\n",
        );
        let other_autostart = config.join("autostart/other.desktop");
        write(
            &other_autostart,
            "[Desktop Entry]\nType=Application\nName=Other\nExec=other-app\n",
        );

        let app = AppEntry {
            key: "desktop:tux-test-app.desktop".to_string(),
            name: "Tux Test App".to_string(),
            description: String::new(),
            icon: "tux-test-app".to_string(),
            exec_line: "tux-test-app".to_string(),
            source: Source::Local,
            package: None,
            version: String::new(),
            installation: String::new(),
            desktop_file: desktop.display().to_string(),
            appimage_path: String::new(),
            size_text: String::new(),
            protected: false,
            protected_reason: String::new(),
            dependency: false,
            legacy: false,
        };

        let cleanup = uninstall_cleanup_paths(&app);
        assert!(cleanup.contains(&config.join("tux-test-app")));
        assert!(cleanup.contains(&data.join("tux-test-app")));
        assert!(cleanup.contains(&cache.join("tux-test-app")));
        assert!(cleanup.contains(&state.join("tux-test-app")));
        assert!(cleanup.contains(&icon));
        assert!(cleanup.contains(&legacy_icon));
        assert!(cleanup.contains(&config_file));
        assert!(cleanup.contains(&config_rc));
        assert!(!cleanup.contains(&unrelated_config));
        assert!(!cleanup.contains(&shared_config));
        assert!(cleanup.contains(&program));
        assert!(cleanup.contains(&autostart));
        assert!(!cleanup.contains(&other_autostart));
        assert!(!cleanup.contains(&config.join("tux-test-app-keep")));
        assert!(!cleanup.contains(&config.join("other-app")));

        let result = uninstall_application_with(&app, None, false).unwrap();
        assert!(result.contains("Local launcher deleted."));
        assert!(result.contains("personal app data item(s) deleted permanently"));
        assert!(!result.contains("failed"));

        assert!(!desktop.exists());
        assert!(!program.exists());
        assert!(!config.join("tux-test-app").exists());
        assert!(!data.join("tux-test-app").exists());
        assert!(!cache.join("tux-test-app").exists());
        assert!(!state.join("tux-test-app").exists());
        assert!(!icon.exists());
        assert!(!legacy_icon.exists());
        assert!(!config_file.exists());
        assert!(!config_rc.exists());
        assert!(unrelated_config.exists());
        assert!(shared_config.exists());
        assert!(!autostart.exists());
        assert!(other_autostart.exists());
        assert!(config.join("tux-test-app-keep/keep.txt").exists());
        assert!(config.join("other-app/keep.txt").exists());
        assert!(data.join("other-app/keep.txt").exists());

        // Shared desktop folders and other app families are never candidates.
        write(&config.join("gtk-3.0/settings.ini"), "shared");
        write(&config.join("autostart/other.desktop"), "shared");
        assert!(!uninstall_cleanup_paths(&app).contains(&config.join("gtk-3.0")));
        assert!(!uninstall_cleanup_paths(&app).contains(&config.join("autostart")));

        let steam_dir = data.join("Steam");
        write(&steam_dir.join("library.txt"), "game library");
        let steam = AppEntry {
            name: "Steam".to_string(),
            package: Some("steam".to_string()),
            source: Source::System,
            desktop_file: String::new(),
            exec_line: String::new(),
            icon: String::new(),
            ..app.clone()
        };
        assert!(!uninstall_cleanup_paths(&steam).contains(&steam_dir));

        // Flatpak data is only considered for Flatpak entries, Snap data only
        // for Snap entries, so a system package never touches sandbox data.
        let flatpak_data = home.join(".var/app/com.example.App");
        let snap_data = home.join("snap/example-app");
        write(&flatpak_data.join("data.txt"), "flatpak");
        write(&snap_data.join("data.txt"), "snap");
        write(&config.join("example-app/data.txt"), "config");
        let flatpak = AppEntry {
            name: "Example App".to_string(),
            package: Some("com.example.App".to_string()),
            source: Source::Flatpak,
            desktop_file: String::new(),
            exec_line: String::new(),
            icon: String::new(),
            ..app.clone()
        };
        let flatpak_paths = uninstall_cleanup_paths(&flatpak);
        assert!(flatpak_paths.contains(&flatpak_data));
        assert!(flatpak_paths.contains(&config.join("example-app")));
        assert!(!flatpak_paths.contains(&snap_data));
        let snap = AppEntry {
            name: "Example App".to_string(),
            package: Some("example-app".to_string()),
            source: Source::Snap,
            desktop_file: String::new(),
            exec_line: String::new(),
            icon: String::new(),
            ..app.clone()
        };
        let snap_paths = uninstall_cleanup_paths(&snap);
        assert!(snap_paths.contains(&snap_data));
        assert!(!snap_paths.contains(&flatpak_data));

        let _ = fs::remove_dir_all(&base);
        let restore = |key: &str, value: Option<OsString>| match value {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        };
        restore("HOME", old_home);
        restore("XDG_CONFIG_HOME", old_config);
        restore("XDG_DATA_HOME", old_data);
        restore("XDG_CACHE_HOME", old_cache);
        restore("XDG_STATE_HOME", old_state);
        restore("PATH", old_path);
    }

    #[test]
    fn leftover_search_terms_are_normalized() {
        assert_eq!(
            leftover_search_query(Some("com.example.App"), "Example App"),
            "app"
        );
        assert_eq!(
            leftover_search_query(Some("org.gnome.Nautilus"), "Files"),
            "nautilus"
        );
        assert_eq!(leftover_search_query(Some("foo-bin"), "Foo"), "foo");
        assert_eq!(leftover_search_query(Some("foo-git"), "Foo"), "foo");
        assert_eq!(leftover_search_query(Some("foo-1.2.3"), "Foo"), "foo");
        assert_eq!(leftover_search_query(Some("foo.1.2"), "Foo"), "foo");
        assert_eq!(leftover_search_query(Some("foo:amd64"), "Foo"), "foo");
        assert_eq!(leftover_search_query(Some("foo_2.0"), "Foo"), "foo");
        assert_eq!(
            leftover_search_query(Some("visual-studio-code-bin"), "Visual Studio Code"),
            "visual-studio-code"
        );
        assert_eq!(
            leftover_search_query(Some("com.spotify.Client"), "Spotify"),
            "spotify"
        );
        assert_eq!(leftover_search_query(None, "Foo Bar"), "foo-bar");
        assert_eq!(leftover_search_query(None, "Foo 1.2.3"), "foo");
        assert_eq!(leftover_search_query(None, "com.example.App"), "app");
    }
}
