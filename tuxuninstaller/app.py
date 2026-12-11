"""Application entry point and global setup."""

from __future__ import annotations

from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gdk, Gio, Gtk  # noqa: E402

from . import APP_ID, __version__  # noqa: E402
from .config import settings  # noqa: E402
from .ui.pages.settings import apply_theme  # noqa: E402
from .ui.window import MainWindow  # noqa: E402

DATA_DIR = Path(__file__).resolve().parent / "data"
STYLE_FILE = DATA_DIR / "style.css"


class TuxUninstallerApp(Adw.Application):
    def __init__(self) -> None:
        super().__init__(
            application_id=APP_ID,
            flags=Gio.ApplicationFlags.DEFAULT_FLAGS,
        )
        self.window: MainWindow | None = None

    def do_startup(self) -> None:
        Adw.Application.do_startup(self)
        self._setup_theme()
        self._setup_actions()

    def _setup_theme(self) -> None:
        display = Gdk.Display.get_default()
        if display is None:
            return
        theme = Gtk.IconTheme.get_for_display(display)
        icon_root = DATA_DIR / "icons"
        if icon_root.is_dir():
            theme.add_search_path(str(icon_root))
        try:
            Gtk.Window.set_default_icon_name(APP_ID)
        except (AttributeError, TypeError):
            pass
        if STYLE_FILE.is_file():
            provider = Gtk.CssProvider()
            provider.load_from_path(str(STYLE_FILE))
            Gtk.StyleContext.add_provider_for_display(
                display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
            )
        apply_theme(str(settings.get("theme")))

    def _setup_actions(self) -> None:
        actions = {
            "quit": self._action_quit,
            "settings": self._action_settings,
            "about": self._action_about,
            "refresh": self._action_refresh,
            "applications": self._action_applications,
            "help": self._action_help,
        }
        for name, callback in actions.items():
            action = Gio.SimpleAction.new(name, None)
            action.connect("activate", callback)
            self.add_action(action)

        self.set_accels_for_action("app.quit", ["<Control>q"])
        self.set_accels_for_action("app.settings", ["<Control>comma"])
        self.set_accels_for_action("app.refresh", ["<Control>r"])
        self.set_accels_for_action("app.applications", ["<Control>1"])
        self.set_accels_for_action("app.help", ["F1"])

    def do_activate(self) -> None:
        if self.window is None:
            self.window = MainWindow(self)
        self.window.present()

    # -- actions -----------------------------------------------------------
    def _action_quit(self, _action, _param) -> None:
        self.quit()

    def _action_settings(self, _action, _param) -> None:
        if self.window is not None:
            self.window.show_page("settings")

    def _action_about(self, _action, _param) -> None:
        if self.window is not None:
            self.window.show_about()

    def _action_refresh(self, _action, _param) -> None:
        if self.window is not None:
            self.window.refresh_active()

    def _action_applications(self, _action, _param) -> None:
        if self.window is not None:
            self.window.show_page("applications")

    def _action_help(self, _action, _param) -> None:
        if self.window is None:
            return
        from .ui.widgets import info_dialog

        info_dialog(
            self.window,
            "TuxUninstaller",
            f"Version {__version__}\n\n"
            "Tabs:\n"
            "• Anwendungen – installierte Programme sicher entfernen\n"
            "• Autostart – Programme und Benutzerdienste verwalten\n"
            "• Erweiterungen – GNOME- und Editor-Erweiterungen\n"
            "• Restdateien – verwaiste Konfiguration und App-Daten\n"
            "• Bereinigen – Caches, Papierkorb und Paket-Caches\n"
            "• Updates – verfügbare Aktualisierungen prüfen\n"
            "• Verlauf – alle Änderungen lokal protokolliert\n"
            "• Einstellungen – Darstellung und Sicherheit\n\n"
            "Systemkritische Pakete und Abhängigkeiten sind geschützt und "
            "können nicht über TuxUninstaller entfernt werden.",
        )


def main(argv: list[str] | None = None) -> int:
    app = TuxUninstallerApp()
    return app.run(argv)
