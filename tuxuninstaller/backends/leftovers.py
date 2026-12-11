"""Heuristic detection of user config/data directories without an app.

This is deliberately conservative: anything that *might* still belong to an
installed application is classified as "in use" and hidden by default.  The
page only ever touches top-level folders below the user's config/data
directories, and moves them to the trash by default.
"""

from __future__ import annotations

import re
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

from ..config import CONFIG_HOME, DATA_HOME, HOME
from ..util import age_days, human_size, path_size, remove_user_path, run, which
from .packages import (  # reuse the battle-tested desktop parser
    APPIMAGE_DIRS,
    _localized,
    _parse_desktop,
    installed_package_names,
)

# Folders that are shared infrastructure, not per-app data.
ALWAYS_KEEP = {
    "applications", "autostart", "dconf", "glib-2.0", "gtk-2.0", "gtk-3.0",
    "gtk-4.0", "fontconfig", "fonts", "icons", "mime", "mimeapps.list",
    "systemd", "pulse", "pipewire", "wireplumber", "gvfs", "gvfs-metadata",
    "flatpak", "snap", "gnome-shell", "gnome-session", "nautilus", "ibus",
    "fcitx5", "fcitx", "qt5ct", "qt6ct", "kde", "kde4", "kdedefaults",
    "kded5", "kded6", "kactivitymanagerd", "kglobalaccel", "klipper",
    "krunner", "kscreen", "kwin", "kxmlgui5", "kio", "kio_http", "kwalletd",
    "plasma", "plasmashell", "plasmarc", "kdeglobals", "trolltech.conf",
    "user-dirs.dirs", "user-dirs.locale", "recently-used.xbel", "trash",
    "tuxuninstaller", "session", "dbus-1", "enchant", "hunspell", "aspell",
    "pkgconfig", "mesa_shader_cache", "mesa_shader_cache_db", "nv", "amdgpu",
    "libreoffice", "python", "pip", "node", "npm", "yarn", "pnpm", "cargo",
    "rustup", "go", "gopls", "nvim", "vim", "git", "ssh", "gnupg", "keepassxc",
    # Shared gaming/runtime data: used by many launchers, not one app.
    "umu", "umu-launcher", "dxvk", "vkd3d", "vkd3d-proton", "gamescope",
    "mangohud", "gamemode", "proton", "wine", "winetricks",
    # Generic desktop infrastructure.
    "doc", "menus", "kde.org", "libkunitconversion", "icc", "color",
}


@dataclass
class Leftover:
    key: str
    name: str
    path: str
    kind: str            # Konfiguration | App-Daten
    size: int
    age: int
    likely_orphan: bool
    match_note: str = ""


def _norm(value: str) -> str:
    return re.sub(r"[^a-z0-9]+", "", value.casefold())


def _tokens() -> tuple[set[str], set[str]]:
    exact: set[str] = set()
    for name in installed_package_names():
        if name:
            exact.add(name.casefold())
            exact.add(_norm(name))
            for part in re.split(r"[-_.]+", name):
                if len(part) >= 4:
                    exact.add(part.casefold())
                    exact.add(_norm(part))

    # Desktop entries (names + file stems) for apps installed outside a PM.
    desktop_dirs = [
        DATA_HOME / "applications",
        CONFIG_HOME.parent / "local/share/applications",
        Path("/usr/share/applications"),
        Path("/usr/local/share/applications"),
    ]
    for directory in desktop_dirs:
        try:
            files = list(directory.glob("*.desktop"))
        except OSError:
            continue
        for file in files:
            exact.add(file.stem.casefold())
            exact.add(_norm(file.stem))
            entry = _parse_desktop(file) or {}
            name = _localized(entry, "Name")
            if name:
                exact.add(name.casefold())
                exact.add(_norm(name))

    if which("flatpak"):
        rc, out, _ = run(["flatpak", "list", "--app", "--columns=application,name"], timeout=30)
        if rc == 0:
            for line in out.splitlines():
                for value in line.split("\t"):
                    if not value.strip():
                        continue
                    exact.add(value.strip().casefold())
                    exact.add(_norm(value.strip()))
                    last = value.strip().split(".")[-1]
                    if last:
                        exact.add(last.casefold())
                        exact.add(_norm(last))

    if which("snap"):
        rc, out, _ = run(["snap", "list"], timeout=30)
        if rc == 0:
            for line in out.splitlines()[1:]:
                parts = line.split()
                if parts:
                    exact.add(parts[0].casefold())
                    exact.add(_norm(parts[0]))

    for directory in APPIMAGE_DIRS:
        try:
            for item in directory.iterdir():
                if item.suffix.lower() in (".appimage", ".app"):
                    exact.add(item.stem.casefold())
                    exact.add(_norm(item.stem))
        except OSError:
            continue

    # Common vendor names that differ from the package name.
    exact.update(
        {
            "brave", "chrome", "chromium", "edge", "firefox", "thunderbird",
            "libreoffice", "onlyoffice", "steam", "lutris", "heroic", "bottles",
            "discord", "slack", "zoom", "teams", "spotify", "obs", "gimp",
            "inkscape", "krita", "blender", "code", "vscode", "cursor",
            "telegram", "signal", "element", "thunderbird", "minecraft",
        }
    )

    # Add word pieces and short combinations, so that folders such as
    # "com.epicgames.eglv2" match "epic_games_launcher" and vice versa.
    for value in list(exact):
        pieces = [piece for piece in re.split(r"[-_.\s]+", value) if len(piece) >= 3]
        for piece in pieces:
            exact.add(piece.casefold())
            exact.add(_norm(piece))
        for left, right in zip(pieces, pieces[1:]):
            exact.add(_norm(left + right))
    return exact, {token for token in exact if len(token) >= 4 and token.isalpha()}


def _looks_used(name: str, exact: set[str], parts: set[str]) -> tuple[bool, str]:
    folded = name.casefold()
    normalized = _norm(name)
    if folded in ALWAYS_KEEP or normalized in ALWAYS_KEEP:
        return True, "Systemordner"
    if folded in exact or normalized in exact:
        return True, "Passendes Paket gefunden"
    for token in parts:
        if token == normalized:
            return True, "Passendes Paket gefunden"
        if len(normalized) >= 4 and (normalized.startswith(token) or token.startswith(normalized)):
            return True, f"Ähnlich zu „{token}“"
        if len(token) >= 5 and token in normalized:
            return True, f"Ähnlich zu „{token}“"
    return False, ""


def _scan_location(root: Path, kind: str, exact: set[str], parts: set[str]) -> list[Leftover]:
    if not root.is_dir():
        return []
    try:
        children = [p for p in root.iterdir() if p.is_dir() and not p.is_symlink()]
    except OSError:
        return []
    children = [p for p in children if not p.name.startswith(".")]

    def build(path: Path) -> Leftover | None:
        used, note = _looks_used(path.name, exact, parts)
        try:
            size = path_size(path)
        except Exception:
            size = 0
        if size == 0:
            return None
        return Leftover(
            key=f"{kind}:{path}",
            name=path.name,
            path=str(path),
            kind=kind,
            size=size,
            age=age_days(path),
            likely_orphan=not used,
            match_note=note,
        )

    with ThreadPoolExecutor(max_workers=6) as pool:
        items = [item for item in pool.map(build, children) if item is not None]
    return sorted(items, key=lambda item: item.size, reverse=True)


def scan_leftovers() -> list[Leftover]:
    exact, parts = _tokens()
    items = _scan_location(CONFIG_HOME, "Konfiguration", exact, parts)
    items += _scan_location(DATA_HOME, "App-Daten", exact, parts)

    # Flatpak and Snap keep application data outside the XDG directories.
    # Both roots contain one folder per application ID/name, which makes the
    # same orphan heuristic work there.
    flatpak_root = HOME / ".var/app"
    if flatpak_root.is_dir():
        items += _scan_location(flatpak_root, "Flatpak-Daten", exact, parts)
    snap_root = HOME / "snap"
    if snap_root.is_dir():
        items += _scan_location(snap_root, "Snap-Daten", exact, parts)

    return sorted(items, key=lambda item: item.size, reverse=True)


def leftover_summary(item: Leftover) -> str:
    location = item.kind
    age = f"seit {item.age} Tagen unberührt" if item.age else "heute genutzt"
    return f"{location} · {human_size(item.size)} · {age}"


def delete_leftovers(items: list[Leftover], use_trash: bool) -> tuple[int, list[str], int]:
    removed = 0
    errors: list[str] = []
    freed = 0
    roots = [CONFIG_HOME, DATA_HOME]
    for extra in (HOME / ".var/app", HOME / "snap"):
        if extra.is_dir():
            roots.append(extra)
    for item in items:
        ok, message = remove_user_path(item.path, use_trash, roots)
        if ok:
            removed += 1
            freed += item.size
        else:
            errors.append(f"{item.name}: {message}")
    return removed, errors, freed
