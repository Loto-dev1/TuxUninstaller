"""Distribution and package manager detection."""

from __future__ import annotations

import os
import platform
from dataclasses import dataclass, field
from functools import lru_cache
from pathlib import Path

from .util import which

PM_PRIORITY = ["pacman", "apt", "dnf", "zypper", "apk", "xbps", "emerge"]

PM_LABELS = {
    "pacman": "pacman (Arch)",
    "apt": "APT (Debian/Ubuntu)",
    "dnf": "DNF (Fedora)",
    "zypper": "Zypper (openSUSE)",
    "apk": "apk (Alpine)",
    "xbps": "XBPS (Void)",
    "emerge": "Portage (Gentoo)",
    "flatpak": "Flatpak",
    "snap": "Snap",
}

PM_BINARIES = {
    "pacman": "pacman",
    "apt": "apt-get",
    "dnf": "dnf",
    "zypper": "zypper",
    "apk": "apk",
    "xbps": "xbps-install",
    "emerge": "emerge",
}


@dataclass
class Environment:
    distro_name: str
    distro_id: str
    distro_like: list[str]
    pretty_name: str
    kernel: str
    desktop: str
    managers: list[str] = field(default_factory=list)
    flatpak: bool = False
    snap: bool = False
    primary_pm: str | None = None
    privileged: str | None = None

    @property
    def summary(self) -> str:
        bits = [self.pretty_name or self.distro_name]
        if self.primary_pm:
            bits.append(PM_LABELS.get(self.primary_pm, self.primary_pm))
        return " · ".join(bits)


def _parse_os_release() -> dict[str, str]:
    data: dict[str, str] = {}
    for candidate in (Path("/etc/os-release"), Path("/usr/lib/os-release")):
        try:
            text = candidate.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, value = line.split("=", 1)
            data[key.strip()] = value.strip().strip('"').strip("'")
        break
    return data


@lru_cache(maxsize=1)
def environment() -> Environment:
    osr = _parse_os_release()
    managers = [pm for pm in PM_PRIORITY if which(PM_BINARIES[pm])]
    flatpak = bool(which("flatpak"))
    snap = bool(which("snap"))
    return Environment(
        distro_name=osr.get("NAME", platform.system()),
        distro_id=osr.get("ID", ""),
        distro_like=[x for x in osr.get("ID_LIKE", "").split() if x],
        pretty_name=osr.get("PRETTY_NAME", osr.get("NAME", "Linux")),
        kernel=platform.release(),
        desktop=os.environ.get("XDG_CURRENT_DESKTOP", "") or os.environ.get("DESKTOP_SESSION", ""),
        managers=managers,
        flatpak=flatpak,
        snap=snap,
        primary_pm=managers[0] if managers else None,
        privileged="pkexec" if which("pkexec") else ("sudo" if which("sudo") else None),
    )


def is_gnome() -> bool:
    desktop = environment().desktop.lower()
    return "gnome" in desktop or "unity" in desktop or bool(which("gnome-shell"))


def has_graphical_auth() -> bool:
    return bool(which("pkexec") or which("sudo"))
