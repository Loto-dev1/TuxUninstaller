"""GNOME Shell extensions and editor extensions (VS Code family)."""

from __future__ import annotations

import ast
import json
from dataclasses import dataclass
from pathlib import Path

from ..config import DATA_HOME, HOME
from ..util import is_within, move_to_trash, run, which

GNOME_USER_EXT = DATA_HOME / "gnome-shell/extensions"
GNOME_SYSTEM_EXT = Path("/usr/share/gnome-shell/extensions")

EDITOR_DIRS = [
    (HOME / ".vscode/extensions", "VS Code"),
    (HOME / ".vscode-insiders/extensions", "VS Code Insiders"),
    (HOME / ".vscode-oss/extensions", "VSCodium"),
    (HOME / ".cursor/extensions", "Cursor"),
    (HOME / ".windsurf/extensions", "Windsurf"),
]


@dataclass
class ExtensionEntry:
    key: str
    name: str
    description: str
    version: str
    source: str
    path: str
    scope: str            # Benutzer | System
    kind: str             # gnome | editor
    enabled: bool | None = True
    can_toggle: bool = False
    can_remove: bool = False
    uuid: str = ""
    note: str = ""


def _read_json(path: Path) -> dict:
    try:
        data = json.loads(path.read_text(encoding="utf-8", errors="replace"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def _gsettings_list(schema: str, key: str) -> list[str] | None:
    rc, out, _ = run(["gsettings", "get", schema, key], timeout=10)
    if rc != 0:
        return None
    try:
        value = ast.literal_eval(out.strip())
    except (ValueError, SyntaxError):
        return None
    return [str(item) for item in value] if isinstance(value, (list, tuple)) else None


def _gsettings_set_list(schema: str, key: str, values: list[str]) -> bool:
    text = "[" + ", ".join("'" + value.replace("'", "\\'") + "'" for value in values) + "]"
    rc, _, _ = run(["gsettings", "set", schema, key, text], timeout=10)
    return rc == 0


def _gnome_enabled() -> tuple[set[str], set[str]] | None:
    if not which("gsettings"):
        return None
    enabled = _gsettings_list("org.gnome.shell", "enabled-extensions")
    disabled = _gsettings_list("org.gnome.shell", "disabled-extensions")
    if enabled is None and disabled is None:
        return None
    return set(enabled or []), set(disabled or [])


def _gnome_extensions() -> list[ExtensionEntry]:
    entries: list[ExtensionEntry] = []
    state = _gnome_enabled()
    seen: dict[str, ExtensionEntry] = {}

    for directory, scope in ((GNOME_USER_EXT, "Benutzer"), (GNOME_SYSTEM_EXT, "System")):
        if not directory.is_dir():
            continue
        try:
            children = sorted(directory.iterdir())
        except OSError:
            continue
        for child in children:
            if not child.is_dir():
                continue
            metadata = _read_json(child / "metadata.json")
            if not metadata:
                continue
            uuid = str(metadata.get("uuid") or child.name)
            if uuid in seen:
                continue
            if state is not None:
                enabled_list, disabled_list = state
                enabled = uuid in enabled_list or (
                    uuid not in disabled_list and bool(metadata.get("enabled"))
                )
            else:
                enabled = False
            entry = ExtensionEntry(
                key=f"gnome:{uuid}",
                name=str(metadata.get("name") or uuid),
                description=str(metadata.get("description") or ""),
                version=str(metadata.get("version") or ""),
                source="GNOME Shell",
                path=str(child),
                scope=scope,
                kind="gnome",
                enabled=enabled,
                can_toggle=True,
                can_remove=scope == "Benutzer" and is_within(child, HOME),
                uuid=uuid,
                note="" if state is not None else "Status kann außerhalb einer GNOME-Sitzung nicht gelesen werden",
            )
            seen[uuid] = entry
    entries.extend(seen.values())
    return entries


def _editor_extensions() -> list[ExtensionEntry]:
    entries: list[ExtensionEntry] = []
    seen: set[str] = set()
    for directory, label in EDITOR_DIRS:
        if not directory.is_dir():
            continue
        try:
            children = sorted(directory.iterdir())
        except OSError:
            continue
        for child in children:
            if not child.is_dir() or child.name.startswith(".") or child.name == "extensions.json":
                continue
            package = _read_json(child / "package.json")
            if not package:
                continue
            publisher = str(package.get("publisher") or "")
            name = str(package.get("displayName") or package.get("name") or child.name)
            identifier = f"{publisher}.{package.get('name', '')}" if publisher else str(package.get("name", child.name))
            if identifier in seen:
                continue
            seen.add(identifier)
            entries.append(
                ExtensionEntry(
                    key=f"editor:{label}:{identifier}",
                    name=name,
                    description=str(package.get("description") or identifier),
                    version=str(package.get("version") or ""),
                    source=label,
                    path=str(child),
                    scope="Benutzer",
                    kind="editor",
                    enabled=True,
                    can_toggle=False,
                    can_remove=is_within(child, HOME),
                    uuid=identifier,
                )
            )
    return entries


def list_extensions() -> list[ExtensionEntry]:
    return _gnome_extensions() + _editor_extensions()


def set_extension_enabled(entry: ExtensionEntry, enabled: bool) -> tuple[bool, str]:
    if entry.kind != "gnome":
        return False, "Diese Erweiterung kann nicht ein-/ausgeschaltet werden."

    if which("gnome-extensions"):
        rc, out, err = run(
            ["gnome-extensions", "enable" if enabled else "disable", entry.uuid], timeout=20
        )
        if rc == 0:
            return True, "Erweiterung aktualisiert."
        # fall through to gsettings

    state = _gnome_enabled()
    if state is None:
        return False, "GNOME-Einstellungen sind nicht erreichbar."
    enabled_list, disabled_list = state
    if enabled:
        enabled_list.add(entry.uuid)
        disabled_list.discard(entry.uuid)
    else:
        enabled_list.discard(entry.uuid)
        disabled_list.add(entry.uuid)
    ok_enabled = _gsettings_set_list("org.gnome.shell", "enabled-extensions", sorted(enabled_list))
    ok_disabled = _gsettings_set_list("org.gnome.shell", "disabled-extensions", sorted(disabled_list))
    return ok_enabled and ok_disabled, "Erweiterung aktualisiert." if ok_enabled and ok_disabled else "Änderung fehlgeschlagen."


def remove_extension(entry: ExtensionEntry) -> tuple[bool, str]:
    path = Path(entry.path)
    if entry.scope != "Benutzer" or not is_within(path, HOME):
        return False, "Systemweite Erweiterungen können hier nicht gelöscht werden."
    if not entry.can_remove:
        return False, "Erweiterung kann nicht entfernt werden."
    ok, message = move_to_trash(path)
    return ok, message or "Erweiterung in den Papierkorb verschoben."
