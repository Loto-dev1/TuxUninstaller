"""CLI entry point: python3 -m tuxuninstaller"""

from __future__ import annotations

import argparse
import sys


def _diagnose() -> int:
    try:
        from .detect import environment
        from .backends.packages import list_applications
    except Exception as exc:  # pragma: no cover - dependency problems
        print(f"Fehler beim Laden: {exc}")
        return 1

    env = environment()
    print("TuxUninstaller – Systemdiagnose")
    print(f"Distribution: {env.pretty_name}")
    print(f"Kernel:       {env.kernel}")
    print(f"Desktop:      {env.desktop or 'unbekannt'}")
    print(f"Paketmanager: {', '.join(env.managers) or 'keiner erkannt'}")
    print(f"Flatpak:      {'ja' if env.flatpak else 'nein'}")
    print(f"Snap:         {'ja' if env.snap else 'nein'}")
    print(f"Rechte:       {env.privileged or 'keine grafische Rechteerhöhung'}")
    result = list_applications()
    print(f"Anwendungen:  {len(result.apps)} gefunden, {result.hidden_protected} geschützt")
    for warning in result.warnings:
        print(f"Hinweis:      {warning}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="tuxuninstaller",
        description="Moderner, sicherer Uninstaller für Linux.",
    )
    parser.add_argument("--version", action="store_true", help="Version anzeigen")
    parser.add_argument(
        "--diagnose",
        action="store_true",
        help="Erkannte Distribution, Paketmanager und Anwendungen auflisten",
    )
    args, _unknown = parser.parse_known_args()

    if args.version:
        from . import __version__

        print(f"TuxUninstaller {__version__}")
        return 0

    if args.diagnose:
        return _diagnose()

    try:
        import gi

        gi.require_version("Gtk", "4.0")
        gi.require_version("Adw", "1")
    except (ImportError, ValueError) as exc:
        print(
            "GTK4 und libadwaita werden benötigt.\n"
            "Installation:\n"
            "  Arch:      sudo pacman -S python-gobject gtk4 libadwaita\n"
            "  Debian:    sudo apt install python3-gi gir1.2-gtk-4.0 gir1.2-adw-1\n"
            "  Fedora:    sudo dnf install python3-gobject gtk4 libadwaita\n"
            "  openSUSE:  sudo zypper install python3-gobject gtk4 libadwaita\n"
            f"\nDetails: {exc}"
        )
        return 1

    from .app import main as gui_main

    return gui_main([sys.argv[0]])


if __name__ == "__main__":
    raise SystemExit(main())
