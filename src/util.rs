//! Small, safe helpers shared by all backends.
//!
//! No command is ever passed to a shell.  Every operation that touches the
//! filesystem validates its path first.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct CmdResult {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl CmdResult {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn combined(&self) -> String {
        let mut text = self.out.trim().to_string();
        let err = self.err.trim();
        if !err.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(err);
        }
        text
    }
}

pub fn run(args: &[&str]) -> CmdResult {
    let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
    run_os(&owned)
}

pub fn run_strings(args: &[String]) -> CmdResult {
    let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
    run_os(&owned)
}

fn run_os(args: &[OsString]) -> CmdResult {
    if args.is_empty() {
        return CmdResult {
            code: 1,
            out: String::new(),
            err: "No command specified".to_string(),
        };
    }
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]);
    command.env("LC_ALL", "C.UTF-8");
    command.env("LANG", "C.UTF-8");
    command.stdin(Stdio::null());
    match command.output() {
        Ok(Output {
            status,
            stdout,
            stderr,
        }) => CmdResult {
            code: status.code().unwrap_or(1),
            out: String::from_utf8_lossy(&stdout).to_string(),
            err: String::from_utf8_lossy(&stderr).to_string(),
        },
        Err(err) => CmdResult {
            code: 127,
            out: String::new(),
            err: err.to_string(),
        },
    }
}

/// Like [`run_privileged`], but can supply an explicit sudo password when no
/// graphical polkit agent is available.
pub fn run_privileged_with(args: &[String], password: Option<&str>) -> CmdResult {
    if euid() == 0 {
        return run_strings(args);
    }
    if which("pkexec").is_some() {
        let mut full = vec!["pkexec".to_string()];
        full.extend(args.iter().cloned());
        return run_strings(&full);
    }
    if which("sudo").is_some() {
        if let Some(password) = password {
            if !password.is_empty() {
                return run_with_sudo_password(args, password);
            }
        }
        let mut full = vec!["sudo".to_string(), "-n".to_string(), "--".to_string()];
        full.extend(args.iter().cloned());
        let result = run_strings(&full);
        if result.code == 0 {
            return result;
        }
        return CmdResult {
            code: result.code,
            out: result.out,
            err: format!(
                "{}\n\nNo graphical authentication agent was found. Enter your password in TuxUninstaller or install polkit/pkexec.",
                result.err.trim()
            ),
        };
    }
    CmdResult {
        code: 1,
        out: String::new(),
        err: "No graphical privilege escalation tool found (pkexec/sudo).".to_string(),
    }
}

/// Fallback used by the password dialog when pkexec is unavailable.
pub fn run_with_sudo_password(args: &[String], password: &str) -> CmdResult {
    let mut command = Command::new("sudo");
    command.arg("-S").arg("-p").arg("").arg("--");
    command.args(args);
    command.env("LC_ALL", "C.UTF-8");
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    match command.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = writeln!(stdin, "{}", password);
            }
            match child.wait_with_output() {
                Ok(output) => CmdResult {
                    code: output.status.code().unwrap_or(1),
                    out: String::from_utf8_lossy(&output.stdout).to_string(),
                    err: String::from_utf8_lossy(&output.stderr).to_string(),
                },
                Err(err) => CmdResult {
                    code: 1,
                    out: String::new(),
                    err: err.to_string(),
                },
            }
        }
        Err(err) => CmdResult {
            code: 127,
            out: String::new(),
            err: err.to_string(),
        },
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let path = PathBuf::from(name);
        return path.is_file().then_some(path);
    }
    let path = std::env::var_os("PATH")?;
    for entry in std::env::split_paths(&path) {
        let candidate = entry.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn has(name: &str) -> bool {
    which(name).is_some()
}

pub fn euid() -> u32 {
    unsafe { libc::geteuid() }
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn valid_xdg(value: Option<OsString>, default: &str) -> PathBuf {
    let fallback = home().join(default);
    let Some(value) = value else {
        return fallback;
    };
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return fallback;
    }
    let resolved = path.canonicalize().unwrap_or_else(|_| path.clone());
    if resolved == Path::new("/") || resolved == home().canonicalize().unwrap_or_else(|_| home()) {
        return fallback;
    }
    path
}

pub fn config_home() -> PathBuf {
    valid_xdg(std::env::var_os("XDG_CONFIG_HOME"), ".config")
}

pub fn data_home() -> PathBuf {
    valid_xdg(std::env::var_os("XDG_DATA_HOME"), ".local/share")
}

pub fn cache_home() -> PathBuf {
    valid_xdg(std::env::var_os("XDG_CACHE_HOME"), ".cache")
}

pub fn state_home() -> PathBuf {
    valid_xdg(std::env::var_os("XDG_STATE_HOME"), ".local/state")
}

pub fn app_config_dir() -> PathBuf {
    config_home().join("tuxuninstaller")
}

pub fn app_state_dir() -> PathBuf {
    state_home().join("tuxuninstaller")
}

pub fn history_file() -> PathBuf {
    app_state_dir().join("history.jsonl")
}

pub fn human_size(num: u64) -> String {
    let mut value = num as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1024.0 || unit == "TB" {
            if unit == "B" {
                return format!("{} B", value as u64);
            }
            let text = format!("{:.1} {}", value, unit);
            return text.replace(".0 ", " ");
        }
        value /= 1024.0;
    }
    format!("{:.1} TB", value)
}

pub fn path_size(path: &Path) -> u64 {
    if path.is_symlink() {
        return 0;
    }
    if path.is_file() {
        return fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    }
    if which("du").is_some() {
        let result = run(&["du", "-sbx", "--", path.to_string_lossy().as_ref()]);
        if result.ok() {
            if let Some(first) = result.out.split_whitespace().next() {
                if let Ok(size) = first.parse::<u64>() {
                    return size;
                }
            }
        }
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut seen = 0usize;
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 300_000 {
                return total;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                total += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            }
        }
    }
    total
}

pub fn is_within(path: &Path, root: &Path) -> bool {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    resolved.starts_with(root)
}

fn unique_trash_name(files: &Path, name: &str) -> String {
    if !files.join(name).exists() {
        return name.to_string();
    }
    for index in 1..100_000 {
        let candidate = format!("{}.{}", name, index);
        if !files.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{}.{}", name, now_secs())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn manual_trash(path: &Path) -> Result<(), String> {
    let trash = data_home().join("Trash");
    let files = trash.join("files");
    let info = trash.join("info");
    fs::create_dir_all(&files).map_err(|err| err.to_string())?;
    fs::create_dir_all(&info).map_err(|err| err.to_string())?;
    let base = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".to_string());
    let name = unique_trash_name(&files, &base);
    let target = files.join(&name);
    let info_path = info.join(format!("{}.trashinfo", name));
    let deleted = format!("{}", now_secs());
    let escaped = path
        .to_string_lossy()
        .replace('%', "%25")
        .replace('\n', "%0A");
    let body = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", escaped, deleted);
    if fs::rename(path, &target).is_err() {
        if path.is_dir() {
            copy_dir(path, &target)?;
        } else {
            fs::copy(path, &target).map_err(|err| err.to_string())?;
        }
        fs::remove_dir_all(path)
            .or_else(|_| fs::remove_file(path))
            .map_err(|err| err.to_string())?;
    }
    fs::write(&info_path, body).map_err(|err| err.to_string())?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|err| err.to_string())?;
    for entry in fs::read_dir(from).map_err(|err| err.to_string())?.flatten() {
        let target = to.join(entry.file_name());
        let file_type = entry.file_type().map_err(|err| err.to_string())?;
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target).map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

pub fn move_to_trash(path: &Path) -> Result<(), String> {
    if !path.exists() && !path.is_symlink() {
        return Err("Path no longer exists.".to_string());
    }
    if which("gio").is_some() {
        let result = run(&["gio", "trash", "--", path.to_string_lossy().as_ref()]);
        if result.ok() {
            return Ok(());
        }
        // Fall through to the built-in implementation.
    }
    manual_trash(path)
}

pub fn delete_permanently(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if !roots.iter().any(|root| is_within(path, root)) {
        return Err("Path is outside the allowed user folders.".to_string());
    }
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let home_resolved = home().canonicalize().unwrap_or_else(|_| home());
    if resolved == Path::new("/") || resolved == home_resolved || resolved.parent().is_none() {
        return Err("This path must not be deleted.".to_string());
    }
    if path.is_symlink() || path.is_file() {
        fs::remove_file(path).map_err(|err| err.to_string())
    } else if path.is_dir() {
        fs::remove_dir_all(path).map_err(|err| err.to_string())
    } else {
        Err("Path no longer exists.".to_string())
    }
}

pub fn remove_user_path(path: &Path, use_trash: bool, roots: &[PathBuf]) -> Result<(), String> {
    if !roots.iter().any(|root| is_within(path, root)) {
        return Err("Path is outside the allowed user folders.".to_string());
    }
    if use_trash {
        move_to_trash(path)
    } else {
        delete_permanently(path, roots)
    }
}

pub fn age_days(path: &Path) -> u64 {
    let Ok(metadata) = fs::metadata(path) else {
        return 0;
    };
    let Ok(modified) = metadata.modified() else {
        return 0;
    };
    let Ok(elapsed) = SystemTime::now().duration_since(modified) else {
        return 0;
    };
    elapsed.as_secs() / 86_400
}

pub fn shorten(text: &str, length: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= length {
        normalized
    } else {
        let mut out: String = normalized.chars().take(length.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

pub fn ensure_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|err| err.to_string())
}

/// Open a folder in the user's file manager without invoking a shell.
pub fn open_path(path: &Path) -> Result<(), String> {
    if which("xdg-open").is_some() {
        let result = run(&["xdg-open", path.to_string_lossy().as_ref()]);
        if result.ok() {
            return Ok(());
        }
    }
    if which("gio").is_some() {
        let result = run(&["gio", "open", path.to_string_lossy().as_ref()]);
        if result.ok() {
            return Ok(());
        }
    }
    Err("No application for opening folders was found.".to_string())
}

/// Open a web link in the user's browser. The launcher is detached so a slow
/// browser start never blocks the interface.
pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened.".to_string());
    }
    if which("xdg-open").is_some() && spawn_opener("xdg-open", &[url]) {
        return Ok(());
    }
    if which("gio").is_some() && spawn_opener("gio", &["open", url]) {
        return Ok(());
    }
    Err("No application for opening links was found.".to_string())
}

fn spawn_opener(program: &str, args: &[&str]) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    // Reap the short-lived launcher off the UI thread once it exits.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

pub fn write_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, content).map_err(|err| err.to_string())?;
    fs::rename(&tmp, path).map_err(|err| err.to_string())
}
