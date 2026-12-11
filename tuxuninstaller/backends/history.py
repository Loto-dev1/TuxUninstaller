"""Append-only action history (JSON lines)."""

from __future__ import annotations

import json

from ..config import APP_STATE_DIR, HISTORY_FILE
from ..util import timestamp

MAX_ENTRIES = 1000


def add(action: str, target: str, detail: str = "", success: bool = True) -> None:
    entry = {
        "time": timestamp(),
        "action": action,
        "target": target,
        "detail": str(detail)[:2000],
        "success": success,
    }
    try:
        APP_STATE_DIR.mkdir(parents=True, exist_ok=True)
        with HISTORY_FILE.open("a", encoding="utf-8") as handle:
            handle.write(json.dumps(entry, ensure_ascii=False) + "\n")
    except OSError:
        pass


def load(limit: int = 500) -> list[dict]:
    entries: list[dict] = []
    try:
        with HISTORY_FILE.open("r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                line = line.strip()
                if not line:
                    continue
                try:
                    item = json.loads(line)
                except ValueError:
                    continue
                if isinstance(item, dict):
                    entries.append(item)
    except OSError:
        return []
    return list(reversed(entries[-limit:]))


def clear() -> bool:
    try:
        HISTORY_FILE.unlink(missing_ok=True)
        return True
    except OSError:
        return False
