"""Safe cleanup targets: user caches, trash and package manager caches."""

from __future__ import annotations

import os
from dataclasses import dataclass, field
from pathlib import Path

from ..config import CACHE_HOME, DATA_HOME
from ..detect import environment
from ..util import delete_permanently, path_size, run, run_privileged


@dataclass
class CleanupTarget:
    key: str
    name: str
    description: str
    category: str
    size: int
    kind: str                  # user_dir | trash | command
    path: str = ""
    command: list[str] = field(default_factory=list)
    requires_root: bool = False
    note: str = ""


def _cache_targets() -> list[CleanupTarget]:
    targets: list[CleanupTarget] = []
    if not CACHE_HOME.is_dir():
        return targets
    try:
        children = list(CACHE_HOME.iterdir())
    except OSError:
        return targets
    for child in children:
        if child.is_symlink():
            continue
        try:
            size = path_size(child)
        except Exception:
            size = 0
        if size < 1024 * 1024:
            continue
        targets.append(
            CleanupTarget(
                key=f"cache:{child}",
                name=child.name,
                description="Benutzer-Cache – wird bei Bedarf automatisch neu erzeugt.",
                category="Benutzer-Caches",
                size=size,
                kind="user_dir",
                path=str(child),
            )
        )
    return sorted(targets, key=lambda item: item.size, reverse=True)


def _trash_target() -> CleanupTarget | None:
    trash_files = DATA_HOME / "Trash/files"
    size = path_size(trash_files) if trash_files.is_dir() else 0
    if size <= 0:
        return None
    return CleanupTarget(
        key="trash",
        name="Papierkorb",
        description="Gelöschte Dateien endgültig entfernen.",
        category="Benutzerdaten",
        size=size,
        kind="trash",
        path=str(trash_files),
    )


def _pm_cache_target() -> CleanupTarget | None:
    env = environment()
    pm = env.primary_pm
    specs = {
        "pacman": ("pacman", "/var/cache/pacman/pkg", ["pacman", "-Sc", "--noconfirm"]),
        "apt": ("APT-Paketarchiv", "/var/cache/apt/archives", ["apt-get", "clean"]),
        "dnf": ("DNF-Cache", "/var/cache/dnf", ["dnf", "clean", "all"]),
        "zypper": ("Zypper-Cache", "/var/cache/zypp", ["zypper", "clean", "--all"]),
        "apk": ("APK-Cache", "/var/cache/apk", ["apk", "cache", "clean"]),
    }
    if pm not in specs:
        return None
    label, directory, command = specs[pm]
    path = Path(directory)
    size = path_size(path) if path.is_dir() else 0
    return CleanupTarget(
        key=f"pmcache:{pm}",
        name=label,
        description="Zwischengespeicherte Paketdateien – installierte Programme bleiben unberührt.",
        category="System-Caches",
        size=size,
        kind="command",
        path=str(path),
        command=command,
        requires_root=True,
        note="Admin-Passwort erforderlich" if os.geteuid() != 0 else "",
    )


def list_cleanup_targets() -> list[CleanupTarget]:
    targets = _cache_targets()
    trash = _trash_target()
    if trash is not None:
        targets.append(trash)
    pm_cache = _pm_cache_target()
    if pm_cache is not None:
        targets.append(pm_cache)
    return targets


def cleanup_target_summary(target: CleanupTarget) -> str:
    bits = [target.description]
    if target.note:
        bits.append(target.note)
    return " · ".join(bits)


def run_cleanup(targets: list[CleanupTarget]) -> tuple[int, list[str], int]:
    ok_count = 0
    errors: list[str] = []
    freed = 0
    for target in targets:
        if target.kind == "user_dir":
            ok, message = delete_permanently(target.path, [CACHE_HOME])
            if ok:
                ok_count += 1
                freed += target.size
            else:
                errors.append(f"{target.name}: {message}")
        elif target.kind == "trash":
            rc, out, err = run(["gio", "trash", "--empty"], timeout=180)
            if rc == 0:
                ok_count += 1
                freed += target.size
            else:
                errors.append(f"{target.name}: {(err or out).strip()}")
        elif target.kind == "command":
            if target.requires_root and os.geteuid() != 0:
                rc, out, err = run_privileged(target.command, timeout=600)
            else:
                rc, out, err = run(target.command, timeout=600)
            if rc == 0:
                ok_count += 1
                freed += target.size
            else:
                errors.append(f"{target.name}: {(err or out).strip()[:300]}")
    return ok_count, errors, freed
