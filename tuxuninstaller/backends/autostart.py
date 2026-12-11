"""XDG autostart entries and custom systemd user services."""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

from ..config import CONFIG_HOME
from ..util import is_within, move_to_trash, run, which
from .packages import _desktop_allowed, _localized, _parse_desktop


@dataclass
class StartupEntry:
    key: str
    name: str
    description: str
    exec_line: str
    scope: str          # "Benutzer" | "System"
    path: str
    enabled: bool
    can_delete: bool
    kind: str = "autostart"   # autostart | service
    unit: str = ""
    note: str = ""


def _xdg_config_dirs() -> list[Path]:
    raw = os.environ.get("XDG_CONFIG_DIRS", "/etc/xdg")
    return [Path(item) / "autostart" for item in raw.split(":") if item]


def _user_autostart_dir() -> Path:
    return CONFIG_HOME / "autostart"


def _is_enabled(entry: dict[str, str]) -> bool:
    hidden = (entry.get("Hidden", "") or "").strip().lower() in ("true", "1", "yes")
    gnome = (entry.get("X-GNOME-Autostart-enabled", "true") or "").strip().lower()
    return not hidden and gnome not in ("false", "0", "no")


def _write_key(path: Path, key: str, value: str | None) -> None:
    """Set or remove a key in the [Desktop Entry] group, preserving the rest."""
    try:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return
    output: list[str] = []
    in_section = False
    inserted = False
    for line in lines:
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            if in_section and not inserted and value is not None:
                output.append(f"{key}={value}")
                inserted = True
            in_section = stripped == "[Desktop Entry]"
            output.append(line)
            continue
        if in_section and "=" in stripped and stripped.split("=", 1)[0].strip() == key:
            if value is not None:
                output.append(f"{key}={value}")
            inserted = True
            continue
        output.append(line)
    if in_section and not inserted and value is not None:
        output.append(f"{key}={value}")
    try:
        path.write_text("\n".join(output) + "\n", encoding="utf-8")
    except OSError:
        pass


def set_autostart_enabled(entry: StartupEntry, enabled: bool) -> tuple[bool, str]:
    user_dir = _user_autostart_dir()
    if entry.kind != "autostart":
        return False, "Kein Autostart-Eintrag."

    target = Path(entry.path)
    if is_within(target, user_dir):
        if enabled:
            _write_key(target, "Hidden", None)
            _write_key(target, "X-GNOME-Autostart-enabled", "true")
        else:
            _write_key(target, "Hidden", "true")
            _write_key(target, "X-GNOME-Autostart-enabled", "false")
        return True, "Autostart aktualisiert."

    # System entry: create or remove a user override.
    user_dir.mkdir(parents=True, exist_ok=True)
    override = user_dir / target.name
    if enabled:
        try:
            override.unlink(missing_ok=True)
            return True, "System-Autostart wieder aktiviert."
        except OSError as exc:
            return False, str(exc)
    try:
        text = target.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        return False, str(exc)
    lines = []
    for line in text.splitlines():
        key = line.split("=", 1)[0].strip() if "=" in line else ""
        if key in ("Hidden", "X-GNOME-Autostart-enabled"):
            continue
        lines.append(line)
    lines.extend(["Hidden=true", "X-GNOME-Autostart-enabled=false"])
    try:
        override.write_text("\n".join(lines) + "\n", encoding="utf-8")
        return True, "System-Autostart für dich deaktiviert."
    except OSError as exc:
        return False, str(exc)


def delete_autostart(entry: StartupEntry) -> tuple[bool, str]:
    if entry.kind != "autostart":
        return False, "Kein Autostart-Eintrag."
    path = Path(entry.path)
    if not is_within(path, _user_autostart_dir()):
        return False, "Systemweite Einträge können nur deaktiviert, nicht gelöscht werden."
    ok, message = move_to_trash(path)
    return ok, message or "Autostart-Eintrag in den Papierkorb verschoben."


def _autostart_entries() -> list[StartupEntry]:
    entries: dict[str, StartupEntry] = {}
    user_dir = _user_autostart_dir()

    system_files: dict[str, Path] = {}
    for directory in _xdg_config_dirs():
        try:
            for file in directory.glob("*.desktop"):
                system_files.setdefault(file.name, file)
        except OSError:
            continue

    user_files: dict[str, Path] = {}
    try:
        for file in user_dir.glob("*.desktop"):
            user_files[file.name] = file
    except OSError:
        pass

    for filename, path in {**system_files, **user_files}.items():
        entry = _parse_desktop(path)
        if entry is None or entry.get("Type", "Application") != "Application":
            continue
        if not _desktop_allowed(entry):
            continue
        is_user = filename in user_files
        entries[f"autostart:{filename}"] = StartupEntry(
            key=f"autostart:{filename}",
            name=_localized(entry, "Name") or path.stem,
            description=_localized(entry, "Comment") or entry.get("Exec", ""),
            exec_line=entry.get("Exec", ""),
            scope="Benutzer" if is_user else "System",
            path=str(path),
            enabled=_is_enabled(entry),
            can_delete=is_user,
        )

    # If the user has an override, the system entry is represented by the
    # override only (same filename), which is exactly what the dict above does.
    return sorted(entries.values(), key=lambda item: item.name.casefold())


def _user_service_entries() -> list[StartupEntry]:
    if not which("systemctl"):
        return []
    unit_dir = CONFIG_HOME / "systemd/user"
    if not unit_dir.is_dir():
        return []
    entries: list[StartupEntry] = []
    try:
        files = sorted(unit_dir.glob("*.service"))
    except OSError:
        return []
    for file in files:
        unit = file.name
        rc, out, _ = run(["systemctl", "--user", "is-enabled", unit], timeout=10)
        state = out.strip().splitlines()[0] if out.strip() else "disabled"
        enabled = state in ("enabled", "enabled-runtime", "static", "indirect")
        entries.append(
            StartupEntry(
                key=f"service:{unit}",
                name=file.stem.replace("-", " ").replace("_", " ").title(),
                description="Eigener systemd-Benutzerdienst",
                exec_line=unit,
                scope="Benutzer",
                path=str(file),
                enabled=enabled,
                can_delete=False,
                kind="service",
                unit=unit,
                note="" if state not in ("static", "indirect") else "Dienst wird nicht automatisch gestartet",
            )
        )
    return entries


def list_startup_entries() -> list[StartupEntry]:
    return _autostart_entries() + _user_service_entries()


def set_service_enabled(entry: StartupEntry, enabled: bool) -> tuple[bool, str]:
    if not entry.unit:
        return False, "Kein Dienst angegeben."
    action = "enable" if enabled else "disable"
    rc, out, err = run(
        ["systemctl", "--user", action, "--now", entry.unit], timeout=60
    )
    return rc == 0, (out + err).strip()
