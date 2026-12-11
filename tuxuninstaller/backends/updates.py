"""Read-only update checks and an explicit update-all action."""

from __future__ import annotations

import os
import re
from dataclasses import dataclass, field

from ..detect import PM_LABELS, environment
from ..util import run, run_privileged, timestamp


@dataclass
class UpdateEntry:
    name: str
    current: str
    new: str
    source: str
    repo: str = ""
    installation: str = ""


@dataclass
class UpdateResult:
    entries: list[UpdateEntry] = field(default_factory=list)
    errors: list[str] = field(default_factory=list)
    checked_at: str = ""


def _system_updates() -> tuple[list[UpdateEntry], list[str]]:
    env = environment()
    pm = env.primary_pm
    entries: list[UpdateEntry] = []
    errors: list[str] = []

    if pm == "pacman":
        rc, out, err = run(["checkupdates"], timeout=180)
        if rc not in (0, 2):
            rc2, out, err = run(["pacman", "-Qu"], timeout=120)
            if rc2 not in (0, 1):
                errors.append((err or out).strip() or "pacman -Qu fehlgeschlagen")
                out = ""
        for line in out.splitlines():
            match = re.match(r"^(\S+)\s+(\S+)\s+->\s+(\S+)", line.strip())
            if match:
                entries.append(UpdateEntry(match.group(1), match.group(2), match.group(3), PM_LABELS[pm]))
    elif pm == "apt":
        rc, out, err = run(["apt", "list", "--upgradable"], timeout=180)
        if rc != 0:
            errors.append((err or out).strip() or "apt list fehlgeschlagen")
        for line in out.splitlines():
            if "/" not in line or line.startswith("Listing"):
                continue
            parts = line.split()
            name = parts[0].split("/", 1)[0]
            new = parts[1] if len(parts) > 1 else ""
            match = re.search(r"upgradable from:\s*([^\]\s]+)", line)
            current = match.group(1) if match else ""
            entries.append(UpdateEntry(name, current, new, PM_LABELS[pm]))
    elif pm == "dnf":
        rc, out, err = run(["dnf", "-q", "check-update"], timeout=300)
        if rc not in (0, 100):
            errors.append((err or out).strip() or "dnf check-update fehlgeschlagen")
        for line in out.splitlines():
            parts = line.split()
            if len(parts) >= 3 and "." in parts[0] and not line.startswith(("Last", "Security")):
                name = parts[0].rsplit(".", 1)[0]
                entries.append(UpdateEntry(name, "", parts[1], PM_LABELS[pm], parts[2]))
    elif pm == "zypper":
        rc, out, err = run(
            ["zypper", "--non-interactive", "--no-refresh", "list-updates"], timeout=300
        )
        if rc != 0:
            errors.append((err or out).strip() or "zypper list-updates fehlgeschlagen")
        for line in out.splitlines():
            if "|" not in line:
                continue
            parts = [part.strip() for part in line.split("|")]
            if len(parts) >= 6 and parts[2] and parts[0] in ("v", "V"):
                entries.append(
                    UpdateEntry(parts[2], parts[3], parts[4], PM_LABELS[pm], parts[1])
                )
    elif pm == "apk":
        rc, out, err = run(["apk", "version", "-l", "<"], timeout=180)
        if rc != 0:
            errors.append((err or out).strip() or "apk version fehlgeschlagen")
        for line in out.splitlines():
            parts = line.split()
            if len(parts) >= 3 and parts[1] == "<":
                entries.append(UpdateEntry(parts[0], parts[0], parts[2], PM_LABELS[pm]))
    elif pm == "xbps":
        rc, out, err = run(["xbps-install", "-un"], timeout=180)
        if rc != 0:
            errors.append((err or out).strip() or "xbps-install -un fehlgeschlagen")
        for line in out.splitlines():
            parts = line.split()
            if parts:
                entries.append(UpdateEntry(parts[0], parts[0], "", PM_LABELS[pm]))
    return entries, errors


def _flatpak_versions() -> dict[str, str]:
    rc, out, _ = run(["flatpak", "list", "--columns=application,version"], timeout=120)
    versions: dict[str, str] = {}
    if rc == 0:
        for line in out.splitlines():
            parts = line.split("\t")
            if parts and parts[0].strip():
                versions[parts[0].strip()] = parts[1].strip() if len(parts) > 1 else ""
    return versions


def _flatpak_installations() -> dict[str, str]:
    rc, out, _ = run(
        ["flatpak", "list", "--app", "--columns=application,installation"], timeout=120
    )
    result: dict[str, str] = {}
    if rc != 0:
        return result
    for line in out.splitlines():
        parts = line.split("\t")
        if len(parts) >= 2 and parts[0].strip():
            # Prefer "system" when the same app exists in both installations;
            # the system update path also covers the user command separately.
            if parts[1].strip() == "system" or parts[0].strip() not in result:
                result[parts[0].strip()] = parts[1].strip()
    return result


def _flatpak_updates() -> tuple[list[UpdateEntry], list[str]]:
    env = environment()
    if not env.flatpak:
        return [], []
    rc, out, err = run(
        ["flatpak", "remote-ls", "--updates", "--columns=application,version,branch"],
        timeout=300,
    )
    if rc != 0:
        return [], [(err or out).strip() or "Flatpak-Updateprüfung fehlgeschlagen"]
    versions = _flatpak_versions()
    installations = _flatpak_installations()
    entries: list[UpdateEntry] = []
    for line in out.splitlines():
        parts = line.split("\t")
        if not parts or not parts[0].strip():
            continue
        app_id = parts[0].strip()
        new = parts[1].strip() if len(parts) > 1 else ""
        entries.append(
            UpdateEntry(
                app_id,
                versions.get(app_id, ""),
                new,
                "Flatpak",
                installation=installations.get(app_id, ""),
            )
        )
    return entries, []


def _snap_updates() -> tuple[list[UpdateEntry], list[str]]:
    env = environment()
    if not env.snap:
        return [], []
    rc, out, err = run(["snap", "refresh", "--list"], timeout=180)
    if rc != 0:
        return [], [(err or out).strip() or "Snap-Updateprüfung fehlgeschlagen"]
    if "all snaps up to date" in out.casefold():
        return [], []
    rc, installed_out, _ = run(["snap", "list"], timeout=60)
    installed: dict[str, str] = {}
    if rc == 0:
        for line in installed_out.splitlines()[1:]:
            parts = line.split()
            if len(parts) >= 2:
                installed[parts[0]] = parts[1]
    entries: list[UpdateEntry] = []
    for line in out.splitlines()[1:]:
        parts = line.split()
        if len(parts) >= 2 and not line.startswith("Name"):
            entries.append(UpdateEntry(parts[0], installed.get(parts[0], ""), parts[1], "Snap"))
    return entries, []


def check_updates() -> UpdateResult:
    result = UpdateResult(checked_at=timestamp())
    for function in (_system_updates, _flatpak_updates, _snap_updates):
        try:
            entries, errors = function()
        except Exception as exc:  # one backend must not kill the page
            result.errors.append(str(exc))
            continue
        result.entries.extend(entries)
        result.errors.extend(errors)
    result.entries.sort(key=lambda entry: (entry.source.casefold(), entry.name.casefold()))
    return result


def update_all(entries: list[UpdateEntry]) -> tuple[bool, list[str]]:
    """Run the official upgrade command for every source that has updates."""
    sources = {entry.source for entry in entries}
    env = environment()
    messages: list[str] = []
    all_ok = True

    pm = env.primary_pm
    if pm and PM_LABELS.get(pm) in sources:
        commands: dict[str, list[list[str]]] = {
            "pacman": [["pacman", "-Syu", "--noconfirm"]],
            "apt": [["apt-get", "update"], ["apt-get", "-y", "upgrade"]],
            "dnf": [["dnf", "-y", "upgrade"]],
            "zypper": [["zypper", "--non-interactive", "update"]],
            "apk": [["apk", "upgrade"]],
            "xbps": [["xbps-install", "-Suy"]],
        }
        for command in commands.get(pm, []):
            if os.geteuid() != 0:
                rc, out, err = run_privileged(command, timeout=3600)
            else:
                rc, out, err = run(command, timeout=3600)
            messages.append((out + err).strip()[-2000:])
            if rc != 0:
                all_ok = False
                messages.append(f"Fehler bei {command[0]} (Code {rc}).")
                break

    if "Flatpak" in sources:
        flatpak_entries = [entry for entry in entries if entry.source == "Flatpak"]
        system_entries = [
            entry for entry in flatpak_entries if entry.installation == "system"
        ]
        user_entries = [
            entry for entry in flatpak_entries if entry.installation != "system"
        ]
        commands = []
        if user_entries or not system_entries:
            commands.append(["flatpak", "update", "-y"])
        if system_entries:
            commands.append(["flatpak", "update", "--system", "-y"])
        for command in commands:
            if "--system" in command and os.geteuid() != 0:
                rc, out, err = run_privileged(command, timeout=3600)
            else:
                rc, out, err = run(command, timeout=3600)
            messages.append((out + err).strip()[-2000:])
            if rc != 0:
                all_ok = False
                messages.append("Flatpak-Update fehlgeschlagen.")
                break

    if "Snap" in sources:
        rc, out, err = run_privileged(["snap", "refresh"], timeout=3600)
        messages.append((out + err).strip()[-2000:])
        if rc != 0:
            all_ok = False
            messages.append("Snap-Update fehlgeschlagen.")

    if not sources:
        messages.append("Keine Updates ausgewählt.")
    return all_ok, messages
