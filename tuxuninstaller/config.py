"""Paths, defaults and small persistent settings store."""

from __future__ import annotations

import json
import os
import threading
from pathlib import Path


def _xdg(env: str, default: str) -> Path:
    value = os.environ.get(env)
    fallback = Path.home() / default
    if not value:
        return fallback
    path = Path(value).expanduser()
    if not path.is_absolute():
        return fallback
    try:
        resolved = path.resolve()
    except OSError:
        return fallback
    # Never let a bad XDG setting point the cleanup/leftover pages at the
    # home directory itself or at the filesystem root.
    if resolved in (Path("/"), Path.home().resolve()):
        return fallback
    return path


HOME = Path.home()
CONFIG_HOME = _xdg("XDG_CONFIG_HOME", ".config")
DATA_HOME = _xdg("XDG_DATA_HOME", ".local/share")
STATE_HOME = _xdg("XDG_STATE_HOME", ".local/state")
CACHE_HOME = _xdg("XDG_CACHE_HOME", ".cache")

APP_CONFIG_DIR = CONFIG_HOME / "tuxuninstaller"
APP_STATE_DIR = STATE_HOME / "tuxuninstaller"
HISTORY_FILE = APP_STATE_DIR / "history.jsonl"
SETTINGS_FILE = APP_CONFIG_DIR / "settings.json"

# Directories that may be touched by the "Remaining files" and "Cleanup" pages.
USER_SAFE_ROOTS = [CONFIG_HOME, DATA_HOME, CACHE_HOME, STATE_HOME]

DEFAULTS = {
    "theme": "system",              # system | light | dark
    "use_trash": True,              # move user files to the trash by default
    "confirm_deletions": True,      # ask before destructive actions
    "show_protected": False,        # show protected system components in app list
    "allow_dependencies": False,    # treat dependency packages as removable
    "last_page": "applications",
}


class Settings:
    """Tiny JSON backed settings store (thread safe enough for our use)."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._values = dict(DEFAULTS)
        self.load()

    def load(self) -> None:
        try:
            data = json.loads(SETTINGS_FILE.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                for key, value in data.items():
                    if key in DEFAULTS and isinstance(value, type(DEFAULTS[key])):
                        self._values[key] = value
        except (OSError, ValueError):
            pass

    def save(self) -> None:
        try:
            APP_CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            tmp = SETTINGS_FILE.with_suffix(".json.tmp")
            tmp.write_text(json.dumps(self._values, indent=2), encoding="utf-8")
            tmp.replace(SETTINGS_FILE)
        except OSError:
            pass

    def get(self, key: str):
        with self._lock:
            return self._values.get(key, DEFAULTS.get(key))

    def set(self, key: str, value) -> None:
        with self._lock:
            if key not in DEFAULTS:
                return
            if not isinstance(value, type(DEFAULTS[key])):
                return
            self._values[key] = value
        self.save()

    def reset(self) -> None:
        with self._lock:
            self._values = dict(DEFAULTS)
        self.save()


settings = Settings()
