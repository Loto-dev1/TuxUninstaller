"""Discover installed applications and uninstall them safely.

The module intentionally only *offers* removal for things that can be
identified as user-facing applications.  Core system packages, dependencies
and anything that cannot be mapped clearly are marked protected and the UI
refuses to touch them.
"""

from __future__ import annotations

import os
import re
import shlex
from dataclasses import dataclass, field
from pathlib import Path

from ..config import DATA_HOME, HOME, settings
from ..detect import environment
from ..util import human_size, is_within, move_to_trash, run, which

# --- protection rules -------------------------------------------------------
CORE_PATTERNS = [
    r"^linux($|-)", r"^linux-(image|headers|firmware|modules|api|libc)",
    r"^kernel", r"^systemd", r"^glibc", r"^libc6$", r"^musl", r"^pacman$",
    r"^apt$", r"^dpkg$", r"^rpm$", r"^dnf$", r"^zypper$", r"^apk-tools$",
    r"^xbps$", r"^portage$", r"^bash$", r"^coreutils$", r"^filesystem$",
    r"^dbus", r"^polkit", r"^sudo$", r"^shadow$", r"^util-linux$",
    r"^e2fsprogs$", r"^grub", r"^systemd-boot", r"^os-prober$",
    r"^networkmanager$", r"^mesa", r"^nvidia", r"^amdgpu", r"^xf86-video",
    r"^xorg-server", r"^wayland$", r"^bluez", r"^pipewire", r"^wireplumber",
    r"^pulseaudio$", r"^gnome-shell$", r"^gnome-session", r"^mutter$",
    r"^plasma-desktop$", r"^plasmashell$", r"^kwin", r"^xfce4-session$",
    r"^xfwm4$", r"^cinnamon$", r"^muffin$", r"^mate-session", r"^lxqt-session$",
    r"^sddm$", r"^gdm", r"^lightdm", r"^greetd$", r"^sway$", r"^hyprland$",
    r"^budgie-desktop$", r"^cosmic-session$", r"^snapd$", r"^flatpak$",
]
CORE_RE = re.compile("|".join(f"(?:{p})" for p in CORE_PATTERNS), re.IGNORECASE)

# Snaps that are runtimes/bases, never user applications.
SNAP_PROTECTED = re.compile(r"^(core|core\d+|bare|snapd|gnome-\d|kde-frameworks|gtk-common-themes)", re.I)

APPIMAGE_DIRS = [HOME / "Applications", HOME / "AppImages", HOME / ".local/bin"]

_SYSTEM_DESKTOP_DIRS = [
    Path("/usr/local/share/applications"),
    Path("/usr/share/applications"),
]
for _dir in os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":"):
    if not _dir:
        continue
    # Flatpak and Snap exports are queried through their own backends.
    if "flatpak" in _dir or "snapd" in _dir or "/snap/" in _dir:
        continue
    _SYSTEM_DESKTOP_DIRS.append(Path(_dir) / "applications")

_owner_cache: dict[str, str] = {}


@dataclass
class Application:
    key: str
    name: str
    description: str = ""
    icon: str = ""
    exec_line: str = ""
    source: str = "System"
    package: str | None = None
    version: str = ""
    installation: str = ""
    desktop_file: str = ""
    appimage_path: str = ""
    size_text: str = ""
    protected: bool = False
    protected_reason: str = ""
    dependency: bool = False
    legacy: bool = False


@dataclass
class AppResult:
    apps: list[Application] = field(default_factory=list)
    hidden_protected: int = 0
    warnings: list[str] = field(default_factory=list)


# --- desktop entries --------------------------------------------------------
def _locale_chain() -> list[str]:
    raw = (
        os.environ.get("LC_ALL")
        or os.environ.get("LC_MESSAGES")
        or os.environ.get("LANG")
        or ""
    )
    base = raw.split(".")[0]
    chain: list[str] = []
    if base and base not in ("C", "POSIX"):
        chain.append(base)
        if "_" in base:
            chain.append(base.split("_")[0])
    return chain


def _localized(entry: dict[str, str], key: str) -> str:
    for lang in _locale_chain():
        value = entry.get(f"{key}[{lang}]")
        if value:
            return value
    return entry.get(key, "")


def _desktop_bool(value: str | None) -> bool:
    return (value or "").strip().lower() in ("1", "true", "yes")


def _parse_desktop(path: Path) -> dict[str, str] | None:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    entry: dict[str, str] = {}
    in_section = False
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        if stripped.startswith("[") and stripped.endswith("]"):
            in_section = stripped == "[Desktop Entry]"
            continue
        if not in_section or "=" not in stripped:
            continue
        key, value = stripped.split("=", 1)
        key = key.strip()
        if key and key not in entry:
            entry[key] = value.strip()
    return entry or None


def _desktop_tokens() -> set[str]:
    desktop = environment().desktop.upper()
    tokens = {part for part in re.split(r"[:;]", desktop) if part}
    return tokens


def _desktop_allowed(entry: dict[str, str]) -> bool:
    tokens = _desktop_tokens()
    if not tokens:
        return True
    only = {x for x in entry.get("OnlyShowIn", "").split(";") if x}
    not_show = {x for x in entry.get("NotShowIn", "").split(";") if x}
    upper = {x.upper() for x in tokens}
    if only and not (only & upper):
        return False
    if not_show and (not_show & upper):
        return False
    return True


def _exec_program(exec_line: str) -> str:
    cleaned = re.sub(r"\s+%[a-zA-Z]", "", exec_line or "").strip()
    try:
        parts = shlex.split(cleaned)
    except ValueError:
        return cleaned
    return parts[0] if parts else ""


def _desktop_dirs() -> list[tuple[Path, str]]:
    # Flatpak and Snap exports are handled by their own backends so that we
    # always know the application id and installation scope.
    dirs: list[tuple[Path, str]] = [
        (DATA_HOME / "applications", "Lokal"),
    ]
    seen = {str(path) for path, _ in dirs}
    for path in _SYSTEM_DESKTOP_DIRS:
        if str(path) not in seen:
            dirs.append((path, "System"))
            seen.add(str(path))
    return [(path, source) for path, source in dirs if path.is_dir()]


def _scan_desktop_entries() -> list[Application]:
    apps: dict[str, Application] = {}
    hidden_keys: set[str] = set()
    for directory, source in _desktop_dirs():
        try:
            files = sorted(directory.glob("*.desktop"))
        except OSError:
            continue
        for file in files:
            entry = _parse_desktop(file)
            if entry is None:
                continue
            if entry.get("Type", "Application") != "Application":
                continue
            desktop_id = file.name
            key = f"desktop:{desktop_id}"
            if _desktop_bool(entry.get("Hidden")):
                # A local override hides the system entry with the same name.
                apps.pop(key, None)
                hidden_keys.add(key)
                continue
            if _desktop_bool(entry.get("NoDisplay")):
                continue
            if not _desktop_allowed(entry):
                continue
            exec_line = entry.get("Exec", "").strip()
            if not exec_line:
                continue
            tryexec = entry.get("TryExec", "").strip()
            if tryexec and not (Path(tryexec).is_absolute() and Path(tryexec).exists()) and not which(tryexec):
                continue

            if key in hidden_keys or key in apps:
                continue
            apps[key] = Application(
                key=key,
                name=_localized(entry, "Name") or file.stem,
                description=_localized(entry, "Comment"),
                icon=entry.get("Icon", ""),
                exec_line=exec_line,
                source=source,
                desktop_file=str(file),
            )
    return list(apps.values())


# --- package ownership ------------------------------------------------------
def _explicit_packages(pm: str | None) -> set[str] | None:
    """Packages the user installed explicitly.

    ``None`` means the installation reason could not be determined; callers
    must then protect every non-core package instead of guessing.
    """
    if pm == "pacman":
        rc, out, _ = run(["pacman", "-Qeq"], timeout=30)
        return set(out.split()) if rc == 0 else None
    if pm == "apt":
        rc, out, _ = run(["apt-mark", "showmanual"], timeout=30)
        return set(out.split()) if rc == 0 else None
    if pm == "dnf":
        rc, out, _ = run(["dnf", "-q", "history", "userinstalled"], timeout=45)
        return set(out.split()) if rc == 0 else None
    if pm == "apk":
        try:
            return {
                line.strip().split("=")[0]
                for line in Path("/etc/apk/world").read_text(encoding="utf-8").splitlines()
                if line.strip()
            }
        except OSError:
            return None
    if pm == "xbps":
        rc, out, _ = run(["xbps-query", "-m"], timeout=30)
        return set(out.split()) if rc == 0 else None
    if pm == "zypper":
        # zypper has no "show manual" query; rpm-ostree-style systems aside,
        # the auto-installed set is recorded by libzypp.
        rc, out, _ = run(["rpm", "-qa", "--qf", "%{NAME}\n"], timeout=60)
        if rc != 0:
            return None
        installed = {line.strip() for line in out.splitlines() if line.strip()}
        try:
            auto_lines = Path("/var/lib/zypp/AutoInstalled").read_text(
                encoding="utf-8", errors="replace"
            ).splitlines()
        except OSError:
            return None
        auto: set[str] = set()
        for line in auto_lines:
            value = line.strip()
            if not value or value.startswith("#"):
                continue
            match = re.match(r"^(.*?)-\d[^-]*-[^-]*\.\w+$", value)
            auto.add(match.group(1) if match else value)
        return installed - auto
    if pm == "emerge":
        try:
            names = set()
            for line in Path("/var/lib/portage/world").read_text(encoding="utf-8").splitlines():
                line = line.strip()
                if line and not line.startswith("#"):
                    names.add(line.split("/")[-1].split(":")[0])
            return names
        except OSError:
            return None
    return None


def _essential_packages(pm: str | None) -> set[str]:
    names: set[str] = set()
    if pm == "apt":
        rc, out, _ = run(
            ["dpkg-query", "-W", "-f=${Package}\t${Essential}\t${Priority}\n"], timeout=30
        )
        if rc == 0:
            for line in out.splitlines():
                parts = line.split("\t")
                if len(parts) >= 3 and (parts[1] == "yes" or parts[2] in ("required", "important")):
                    names.add(parts[0])
    if pm == "pacman":
        for group in ("base", "base-devel"):
            rc, out, _ = run(["pacman", "-Qqg", group], timeout=15)
            if rc == 0:
                names.update(out.split())
    return names


def _owner_of(path: str, pm: str | None) -> str | None:
    if path in _owner_cache:
        return _owner_cache[path] or None
    owner: str | None = None
    if pm == "pacman":
        rc, out, _ = run(["pacman", "-Qo", "--", path], timeout=20)
        if rc == 0:
            match = re.search(r"is owned by (\S+)", out)
            if match:
                owner = match.group(1)
    elif pm == "apt":
        rc, out, _ = run(["dpkg", "-S", path], timeout=20)
        if rc == 0 and ":" in out:
            owner = out.split(":", 1)[0].split(",")[0].strip()
    elif pm in ("dnf", "zypper"):
        rc, out, _ = run(["rpm", "-q", "--qf", "%{NAME}", "-f", path], timeout=20)
        if rc == 0 and out.strip():
            owner = out.strip().splitlines()[0].strip()
    elif pm == "apk":
        rc, out, _ = run(["apk", "info", "--who-owns", path], timeout=20)
        if rc == 0:
            match = re.search(r"owned by (\S+)", out)
            if match:
                owner = re.sub(r"-\d.*$", "", match.group(1))
    elif pm == "xbps":
        rc, out, _ = run(["xbps-query", "-o", path], timeout=20)
        if rc == 0 and ":" in out:
            owner = re.sub(r"-\d.*$", "", out.split(":", 1)[1].strip())
    _owner_cache[path] = owner or ""
    return owner


def _resolve_owners(paths: list[str], pm: str | None) -> dict[str, str]:
    """Best effort bulk owner lookup; falls back to per-file queries."""
    result: dict[str, str] = {}
    unowned: list[str] = []
    if pm == "pacman":
        for start in range(0, len(paths), 40):
            chunk = paths[start : start + 40]
            _rc, out, _ = run(["pacman", "-Qo", "--", *chunk], timeout=45)
            # pacman exits non-zero when at least one path is unowned but
            # still prints the owners of the remaining paths.
            for line in out.splitlines():
                match = re.match(r"(.+) is owned by (\S+)", line)
                if match:
                    result[match.group(1)] = match.group(2)
            unowned.extend(p for p in chunk if p not in result)
    elif pm == "apt":
        for start in range(0, len(paths), 30):
            chunk = paths[start : start + 30]
            _rc, out, _ = run(["dpkg", "-S", *chunk], timeout=45)
            for line in out.splitlines():
                if ":" not in line:
                    continue
                packages, file_path = line.split(":", 1)
                result[file_path.strip()] = packages.split(",")[0].strip()
            unowned.extend(p for p in chunk if p not in result)
    else:
        unowned = list(paths)
    for path in unowned:
        owner = _owner_of(path, pm)
        if owner:
            result[path] = owner
    return result


def _protected_reason(
    package: str | None,
    pm: str | None,
    explicit: set[str] | None,
    essential: set[str],
) -> str:
    if not package:
        return ""
    if Path("/run/ostree-booted").exists():
        return "Unveränderliches System (rpm-ostree)"
    if pm == "emerge":
        return "Portage-Pakete werden aus Sicherheitsgründen nicht automatisch entfernt"
    if package in essential or CORE_RE.search(package):
        return "Systemkomponente"
    if explicit is None:
        return "Installationsgrund nicht sicher ermittelbar"
    if package not in explicit:
        return "Wird als Abhängigkeit benötigt"
    return ""


# --- Flatpak / Snap / AppImage ---------------------------------------------
def _flatpak_apps() -> list[Application]:
    if not which("flatpak"):
        return []
    rc, out, _ = run(
        [
            "flatpak", "list", "--app",
            "--columns=application,name,version,size,origin,installation",
        ],
        timeout=60,
    )
    if rc != 0:
        return []
    export_dirs = [
        DATA_HOME / "flatpak/exports/share/applications",
        Path("/var/lib/flatpak/exports/share/applications"),
    ]
    apps: list[Application] = []
    for line in out.splitlines():
        parts = line.split("\t")
        if len(parts) < 3 or not parts[0].strip():
            continue
        app_id, name = parts[0].strip(), parts[1].strip() or parts[0].strip()
        version = parts[2].strip() if len(parts) > 2 else ""
        size_text = parts[3].strip() if len(parts) > 3 else ""
        origin = parts[4].strip() if len(parts) > 4 else ""
        installation = parts[5].strip() if len(parts) > 5 else ""
        desktop = ""
        icon = "application-x-executable"
        comment = ""
        for directory in export_dirs:
            candidate = directory / f"{app_id}.desktop"
            if candidate.is_file():
                desktop = str(candidate)
                entry = _parse_desktop(candidate) or {}
                icon = entry.get("Icon", icon) or icon
                comment = _localized(entry, "Comment")
                break
        apps.append(
            Application(
                key=f"flatpak:{app_id}",
                name=name,
                description=comment,
                icon=icon,
                source="Flatpak",
                package=app_id,
                version=version,
                installation=installation,
                desktop_file=desktop,
                size_text=size_text,
                protected=False,
            )
        )
    return apps


def _snap_apps() -> list[Application]:
    if not which("snap"):
        return []
    rc, out, _ = run(["snap", "list"], timeout=60)
    if rc != 0:
        return []
    desktop_dir = Path("/var/lib/snapd/desktop/applications")
    desktop_files = list(desktop_dir.glob("*.desktop")) if desktop_dir.is_dir() else []
    by_snap: dict[str, list[Path]] = {}
    for file in desktop_files:
        snap_name = file.name.split("_", 1)[0]
        by_snap.setdefault(snap_name, []).append(file)

    apps: list[Application] = []
    for line in out.splitlines()[1:]:
        parts = line.split()
        if len(parts) < 2:
            continue
        name = parts[0]
        version = parts[1]
        files = by_snap.get(name)
        if not files:
            continue  # base/runtime or CLI-only snap
        entry = _parse_desktop(files[0]) or {}
        icon = entry.get("Icon", "") or "snap"
        apps.append(
            Application(
                key=f"snap:{name}",
                name=_localized(entry, "Name") or name,
                description=_localized(entry, "Comment"),
                icon=icon,
                source="Snap",
                package=name,
                version=version,
                desktop_file=str(files[0]),
                protected=bool(SNAP_PROTECTED.search(name)),
                protected_reason="Snap-Basissystem" if SNAP_PROTECTED.search(name) else "",
            )
        )
    return apps


def _appimage_apps(existing: list[Application]) -> tuple[list[Application], set[str]]:
    found: list[tuple[Path, str]] = []
    for directory in APPIMAGE_DIRS:
        try:
            for item in directory.iterdir():
                if not item.is_file() or not os.access(item, os.X_OK):
                    continue
                if item.suffix.lower() not in (".appimage", ".app"):
                    continue
                found.append((item, item.stem))
        except OSError:
            continue

    matched_desktop: set[str] = set()
    result: list[Application] = []
    for path, stem in found:
        absolute = str(path.absolute())
        match = next(
            (
                app
                for app in existing
                if app.desktop_file
                and is_within(app.desktop_file, HOME)
                and absolute in app.exec_line
            ),
            None,
        )
        if match is not None:
            match.source = "AppImage"
            match.appimage_path = absolute
            match.version = ""
            try:
                match.size_text = human_size(path.stat().st_size)
            except OSError:
                match.size_text = ""
            matched_desktop.add(match.desktop_file)
            result.append(match)
            continue
        try:
            size_text = human_size(path.stat().st_size)
        except OSError:
            size_text = ""
        result.append(
            Application(
                key=f"appimage:{absolute}",
                name=stem,
                description="AppImage-Datei",
                icon="application-x-executable",
                exec_line=absolute,
                source="AppImage",
                appimage_path=absolute,
                size_text=size_text,
            )
        )
    return result, matched_desktop


def _mark_local_entries(apps: list[Application]) -> None:
    for app in apps:
        if app.source != "Lokal" or not app.desktop_file:
            continue
        program = _exec_program(app.exec_line)
        if not program:
            continue
        candidate = Path(program)
        if candidate.is_absolute() and not candidate.exists():
            app.legacy = True
            app.description = (app.description + " · Programm nicht gefunden").strip(" ·")
        elif not candidate.is_absolute() and not which(program):
            app.legacy = True
            app.description = (app.description + " · Programm nicht gefunden").strip(" ·")


# --- public API -------------------------------------------------------------
def list_applications() -> AppResult:
    env = environment()
    pm = env.primary_pm
    result = AppResult()

    desktop_apps = _scan_desktop_entries()
    flatpak_apps = _flatpak_apps()
    snap_apps = _snap_apps()

    appimages, matched = _appimage_apps(desktop_apps + flatpak_apps + snap_apps)
    desktop_apps = [a for a in desktop_apps if a.desktop_file not in matched]

    system_apps = [a for a in desktop_apps if a.source == "System"]
    paths = [a.desktop_file for a in system_apps if a.desktop_file]
    owners = _resolve_owners(paths, pm)
    explicit = _explicit_packages(pm)
    essential = _essential_packages(pm)

    allow_dependencies = bool(settings.get("allow_dependencies"))
    for app in system_apps:
        app.package = owners.get(app.desktop_file)
        if app.package:
            reason = _protected_reason(app.package, pm, explicit, essential)
            if reason == "Wird als Abhängigkeit benötigt" and allow_dependencies:
                app.dependency = True
                app.protected = False
                app.protected_reason = ""
            else:
                app.protected = bool(reason)
                app.protected_reason = reason
                app.dependency = reason == "Wird als Abhängigkeit benötigt"
        else:
            app.protected = True
            app.protected_reason = "Nicht eindeutig einem Paket zugeordnet"

    apps = desktop_apps + flatpak_apps + snap_apps + appimages
    # Deduplicate keys, prefer non-protected/richer entries.
    unique: dict[str, Application] = {}
    for app in apps:
        unique.setdefault(app.key, app)
    apps = sorted(unique.values(), key=lambda a: a.name.casefold())

    result.apps = apps
    result.hidden_protected = sum(1 for a in apps if a.protected)
    _mark_local_entries(result.apps)
    if env.primary_pm is None:
        result.warnings.append("Kein unterstützter Paketmanager gefunden – Anwendungen werden nur angezeigt.")
    return result


def installed_package_names() -> set[str]:
    """Names for leftover heuristics, independent of GUI entries."""
    env = environment()
    pm = env.primary_pm
    names: set[str] = set()
    if pm == "pacman":
        rc, out, _ = run(["pacman", "-Qq"], timeout=60)
    elif pm == "apt":
        rc, out, _ = run(["dpkg-query", "-W", "-f=${Package}\n"], timeout=60)
    elif pm in ("dnf", "zypper"):
        rc, out, _ = run(["rpm", "-qa", "--qf", "%{NAME}\n"], timeout=60)
    elif pm == "apk":
        rc, out, _ = run(["apk", "info", "-e"], timeout=60)
    elif pm == "xbps":
        rc, out, _ = run(["xbps-query", "-l"], timeout=60)
        if rc == 0:
            names.update(
                re.sub(r"-\d[^-]*$", "", line.split()[1])
                for line in out.splitlines()
                if len(line.split()) >= 2
            )
    else:
        rc, out = 1, ""
    if rc == 0:
        names.update(line.strip() for line in out.splitlines() if line.strip())
    return names


def uninstall_preview(app: Application) -> str:
    if app.source == "Flatpak":
        cmd = ["flatpak", "uninstall"]
        if app.installation == "system":
            cmd = ["pkexec", "flatpak", "uninstall", "--system"]
        cmd += ["-y", app.package or ""]
        return shlex.join(cmd)
    if app.source == "Snap":
        command = ["snap", "remove", app.package or ""]
        if os.geteuid() != 0:
            command = ["pkexec", *command]
        return shlex.join(command)
    if app.source == "AppImage" and app.appimage_path:
        lines = [f"gio trash -- {shlex.quote(app.appimage_path)}"]
        if app.desktop_file and is_within(app.desktop_file, HOME):
            lines.append(f"gio trash -- {shlex.quote(app.desktop_file)}")
        return "\n".join(lines)
    if app.source == "Lokal" and app.desktop_file:
        return f"gio trash -- {shlex.quote(app.desktop_file)}"
    if not app.package:
        return "Kein Befehl verfügbar"
    env = environment()
    pm = env.primary_pm
    commands = {
        "pacman": ["pacman", "-Rns", "--noconfirm", app.package],
        "apt": ["apt-get", "remove", "--purge", "-y", app.package],
        "dnf": ["dnf", "remove", "-y", app.package],
        "zypper": ["zypper", "--non-interactive", "remove", app.package],
        "apk": ["apk", "del", app.package],
        "xbps": ["xbps-remove", "-R", app.package],
    }
    command = commands.get(pm or "", ["<nicht unterstützt>"])
    if os.geteuid() != 0:
        command = ["pkexec", *command]
    return shlex.join(command)


def uninstall_application(app: Application) -> tuple[bool, str]:
    if app.protected:
        return False, f"Geschützt: {app.protected_reason}"

    if app.source == "AppImage" and app.appimage_path:
        if not is_within(app.appimage_path, HOME):
            return False, "AppImage liegt außerhalb des Benutzerordners."
        ok, message = move_to_trash(app.appimage_path)
        if ok and app.desktop_file and is_within(app.desktop_file, HOME):
            move_to_trash(app.desktop_file)
        return ok, message or "AppImage in den Papierkorb verschoben."

    if app.source == "Lokal":
        if app.desktop_file and is_within(app.desktop_file, HOME):
            ok, message = move_to_trash(app.desktop_file)
            return ok, message or "Lokalen Starter entfernt."
        return False, "Lokaler Starter liegt außerhalb des Benutzerordners."

    if app.source == "Flatpak":
        command = ["flatpak", "uninstall", "-y", app.package or ""]
        if app.installation == "system":
            command = ["pkexec", "flatpak", "uninstall", "--system", "-y", app.package or ""]
        rc, out, err = run(command, timeout=300)
        return rc == 0, (out + err).strip()

    if app.source == "Snap":
        command = ["snap", "remove", app.package or ""]
        if os.geteuid() != 0:
            command = ["pkexec", *command]
        rc, out, err = run(command, timeout=300)
        return rc == 0, (out + err).strip()

    if not app.package:
        return False, "Kein Paketname bekannt."

    env = environment()
    pm = env.primary_pm
    commands = {
        "pacman": ["pacman", "-Rns", "--noconfirm", app.package],
        "apt": ["apt-get", "remove", "--purge", "-y", app.package],
        "dnf": ["dnf", "remove", "-y", app.package],
        "zypper": ["zypper", "--non-interactive", "remove", app.package],
        "apk": ["apk", "del", app.package],
        "xbps": ["xbps-remove", "-R", app.package],
    }
    command = commands.get(pm or "")
    if not command:
        return False, "Für diesen Paketmanager ist das Entfernen nicht implementiert."
    if os.geteuid() != 0:
        command = ["pkexec", *command]
    rc, out, err = run(command, timeout=600)
    output = (out + "\n" + err).strip()
    if rc == 0:
        _owner_cache.clear()
    return rc == 0, output
