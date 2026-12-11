"""Small helpers shared by backends and UI."""

from __future__ import annotations

import os
import shlex
import shutil
import subprocess
import threading
import time
from datetime import datetime
from pathlib import Path
from typing import Callable, Iterable, Sequence

from gi.repository import GLib

_WHICH_CACHE: dict[str, str | None] = {}


def which(name: str) -> str | None:
    if name not in _WHICH_CACHE:
        _WHICH_CACHE[name] = shutil.which(name)
    return _WHICH_CACHE[name]


def run(
    args: Sequence[str],
    timeout: int = 120,
    env: dict | None = None,
    check: bool = False,
) -> tuple[int, str, str]:
    """Run a command without a shell. Returns (returncode, stdout, stderr)."""
    merged_env = os.environ.copy()
    merged_env.setdefault("LC_ALL", "C.UTF-8")
    merged_env.setdefault("LANG", "C.UTF-8")
    if env:
        merged_env.update(env)
    try:
        proc = subprocess.run(
            [str(a) for a in args],
            capture_output=True,
            text=True,
            errors="replace",
            timeout=timeout,
            env=merged_env,
        )
        if check and proc.returncode != 0:
            raise RuntimeError(proc.stderr.strip() or f"exit code {proc.returncode}")
        return proc.returncode, proc.stdout, proc.stderr
    except FileNotFoundError:
        return 127, "", f"Command not found: {args[0]}"
    except subprocess.TimeoutExpired:
        return 124, "", f"Command timed out after {timeout}s: {shlex.join(args)}"
    except OSError as exc:
        return 1, "", str(exc)


def run_privileged(args: Sequence[str], timeout: int = 300) -> tuple[int, str, str]:
    """Run a command through pkexec. Never uses a shell."""
    if which("pkexec"):
        return run(["pkexec", *args], timeout=timeout)
    if which("sudo"):
        # -n only succeeds if sudo is cached/passwordless; otherwise it fails
        # cleanly instead of blocking a GUI process forever.
        return run(["sudo", "-n", *args], timeout=timeout)
    return 1, "", "Keine grafische Rechteerhöhung gefunden (pkexec/sudo)."


def human_size(num: float | int | None) -> str:
    if num is None:
        return "–"
    value = float(num)
    if value < 0:
        return "–"
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if value < 1024 or unit == "TB":
            if unit == "B":
                return f"{int(value)} B"
            return f"{value:.1f} {unit}".replace(".0 ", " ")
        value /= 1024
    return f"{value:.1f} TB"


def path_size(path: os.PathLike | str) -> int:
    """Disk usage in bytes. Uses du for speed, falls back to a bounded walk."""
    p = Path(path)
    try:
        if p.is_symlink():
            return 0
        if p.is_file():
            return p.stat(follow_symlinks=False).st_size
    except OSError:
        return 0

    if which("du"):
        rc, out, _ = run(["du", "-sbx", "--", str(p)], timeout=45)
        if rc == 0 and out.strip():
            try:
                return int(out.split("\t", 1)[0].strip())
            except ValueError:
                pass

    total = 0
    seen = 0
    stack = [str(p)]
    while stack and seen < 300_000:
        current = stack.pop()
        try:
            with os.scandir(current) as iterator:
                for entry in iterator:
                    seen += 1
                    try:
                        if entry.is_symlink():
                            continue
                        if entry.is_dir(follow_symlinks=False):
                            stack.append(entry.path)
                        elif entry.is_file(follow_symlinks=False):
                            total += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        continue
        except OSError:
            continue
    return total


def is_within(path: os.PathLike | str, root: os.PathLike | str) -> bool:
    try:
        Path(path).resolve().relative_to(Path(root).resolve())
        return True
    except (ValueError, OSError):
        return False


def delete_permanently(path: os.PathLike | str, allowed_roots: Iterable[Path]) -> tuple[bool, str]:
    """Delete a file/directory tree after strict path safety checks."""
    target = Path(path)
    try:
        resolved = target.resolve()
    except OSError as exc:
        return False, str(exc)
    if not any(is_within(resolved, root) for root in allowed_roots):
        return False, "Pfad liegt außerhalb der erlaubten Benutzerordner."
    if resolved == Path.home().resolve() or resolved == Path("/") or resolved.parent == resolved:
        return False, "Dieser Pfad darf nicht gelöscht werden."
    try:
        if target.is_symlink() or target.is_file():
            target.unlink()
        elif target.is_dir():
            shutil.rmtree(target)
        else:
            return False, "Pfad existiert nicht mehr."
        return True, ""
    except OSError as exc:
        return False, str(exc)


def move_to_trash(path: os.PathLike | str) -> tuple[bool, str]:
    target = Path(path)
    if which("gio"):
        rc, out, err = run(["gio", "trash", "--", str(target)], timeout=60)
        if rc == 0:
            return True, ""
        return False, (err or out).strip()
    try:
        from gi.repository import Gio

        ok = Gio.File.new_for_path(str(target)).trash(None)
        return (True, "") if ok else (False, "Konnte nicht in den Papierkorb verschoben werden.")
    except Exception as exc:  # pragma: no cover - very old systems
        return False, str(exc)


def remove_user_path(path: os.PathLike | str, use_trash: bool, allowed_roots: Iterable[Path]) -> tuple[bool, str]:
    """Remove a user path either via trash or permanently (guarded)."""
    if not any(is_within(path, root) for root in allowed_roots):
        return False, "Pfad außerhalb der erlaubten Benutzerordner."
    if use_trash:
        return move_to_trash(path)
    return delete_permanently(path, allowed_roots)


def open_path(path: os.PathLike | str) -> None:
    try:
        from gi.repository import Gio

        Gio.AppInfo.launch_default_for_uri(Path(path).absolute().as_uri(), None)
    except Exception:
        pass


def async_call(
    func: Callable[[], object],
    on_success: Callable[[object], None],
    on_error: Callable[[Exception], None] | None = None,
) -> threading.Thread:
    """Run blocking work in a daemon thread and deliver the result on the GTK loop."""

    def worker() -> None:
        try:
            result = func()
        except Exception as exc:  # keep the UI alive
            if on_error is not None:
                GLib.idle_add(lambda: (on_error(exc), False)[1])
            else:
                GLib.idle_add(lambda: (print(f"[TuxUninstaller] {exc}"), False)[1])
            return
        GLib.idle_add(lambda: (on_success(result), False)[1])

    thread = threading.Thread(target=worker, daemon=True)
    thread.start()
    return thread


def timestamp() -> str:
    return datetime.now().astimezone().isoformat(timespec="seconds")


def pretty_time(iso: str | None) -> str:
    if not iso:
        return "–"
    try:
        moment = datetime.fromisoformat(iso)
    except ValueError:
        return iso
    now = datetime.now().astimezone()
    if moment.date() == now.date():
        return f"Heute, {moment.strftime('%H:%M')}"
    if (now.date() - moment.date()).days == 1:
        return f"Gestern, {moment.strftime('%H:%M')}"
    return moment.strftime("%d.%m.%Y, %H:%M")


def age_days(path: os.PathLike | str) -> int:
    try:
        return max(0, int((time.time() - Path(path).stat().st_mtime) / 86400))
    except OSError:
        return 0


def shorten(text: str, length: int = 90) -> str:
    text = " ".join((text or "").split())
    if len(text) <= length:
        return text
    return text[: length - 1].rstrip() + "…"
