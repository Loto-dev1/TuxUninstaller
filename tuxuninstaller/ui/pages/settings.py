from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ... import APP_ID, __version__  # noqa: E402
from ...config import APP_CONFIG_DIR, APP_STATE_DIR, settings  # noqa: E402
from ...detect import PM_LABELS, environment  # noqa: E402
from ...util import open_path  # noqa: E402
from ..widgets import Page, confirm, toast  # noqa: E402

THEMES = ["system", "light", "dark"]
THEME_LABELS = ["System", "Hell", "Dunkel"]


def apply_theme(value: str) -> None:
    manager = Adw.StyleManager.get_default()
    scheme = {
        "system": Adw.ColorScheme.DEFAULT,
        "light": Adw.ColorScheme.FORCE_LIGHT,
        "dark": Adw.ColorScheme.FORCE_DARK,
    }.get(value, Adw.ColorScheme.DEFAULT)
    manager.set_color_scheme(scheme)


class SettingsPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "settings",
            "Einstellungen",
            "Darstellung, Sicherheit und Informationen",
            "preferences-system-symbolic",
        )
        self.app_window = window
        self.loaded = True
        self._syncing = False
        self.set_content(self._build())

    def refresh(self) -> None:
        self._sync_ui()

    def _build(self) -> Adw.PreferencesPage:
        page = Adw.PreferencesPage()
        env = environment()

        # -- appearance ----------------------------------------------------
        group = Adw.PreferencesGroup(title="Darstellung")
        self.theme_row = Adw.ComboRow(title="Farbschema")
        self.theme_row.set_subtitle("Das Erscheinungsbild von TuxUninstaller.")
        self.theme_row.set_model(Gtk.StringList.new(THEME_LABELS))
        self.theme_row.set_selected(self._theme_index())
        self.theme_row.connect("notify::selected", self._on_theme)
        group.add(self.theme_row)
        page.add(group)

        # -- safety --------------------------------------------------------
        group = Adw.PreferencesGroup(
            title="Sicherheit",
            description="TuxUninstaller führt nur Aktionen aus, die du ausdrücklich bestätigst.",
        )
        self.trash_row = Adw.SwitchRow(
            title="Benutzerdateien in den Papierkorb",
            subtitle="Restdateien und Erweiterungen werden verschiebbar gelöscht statt endgültig.",
        )
        self.trash_row.set_active(bool(settings.get("use_trash")))
        self.trash_row.connect("notify::active", self._on_trash)
        group.add(self.trash_row)

        self.confirm_row = Adw.SwitchRow(
            title="Vor dem Löschen bestätigen",
            subtitle="Zeigt vor jeder destruktiven Aktion einen Bestätigungsdialog.",
        )
        self.confirm_row.set_active(bool(settings.get("confirm_deletions")))
        self.confirm_row.connect("notify::active", self._on_confirm)
        group.add(self.confirm_row)

        self.protected_row = Adw.SwitchRow(
            title="Systemkomponenten anzeigen",
            subtitle="Blendet geschützte Systempakete in der Anwendungsliste ein. "
            "Sie können weiterhin nicht entfernt werden.",
        )
        self.protected_row.set_active(bool(settings.get("show_protected")))
        self.protected_row.connect("notify::active", self._on_protected)
        group.add(self.protected_row)

        self.dependency_row = Adw.SwitchRow(
            title="Abhängigkeiten entfernen erlauben",
            subtitle="Fortgeschritten: Auch Pakete anbieten, die als Abhängigkeit "
            "eines anderen Pakets installiert wurden. Der Paketmanager entscheidet, "
            "ob die Entfernung sicher möglich ist.",
        )
        self.dependency_row.set_active(bool(settings.get("allow_dependencies")))
        self.dependency_row.connect("notify::active", self._on_dependencies)
        group.add(self.dependency_row)
        page.add(group)

        # -- system --------------------------------------------------------
        group = Adw.PreferencesGroup(title="System")
        distro = Adw.ActionRow()
        distro.set_use_markup(False)
        distro.set_title("Distribution")
        distro.set_subtitle(env.pretty_name or env.distro_name)
        group.add(distro)
        pm_label = PM_LABELS.get(env.primary_pm or "", "Kein unterstützter Paketmanager erkannt")
        group.add(Adw.ActionRow(title="Paketmanager", subtitle=pm_label))
        extras = []
        if env.flatpak:
            extras.append("Flatpak")
        if env.snap:
            extras.append("Snap")
        group.add(
            Adw.ActionRow(
                title="Zusätzliche Quellen",
                subtitle=", ".join(extras) if extras else "Keine erkannt",
            )
        )
        group.add(
            Adw.ActionRow(
                title="Rechteerhöhung",
                subtitle="pkexec" if env.privileged == "pkexec" else ("sudo" if env.privileged else "Nicht verfügbar"),
            )
        )
        page.add(group)

        # -- maintenance ---------------------------------------------------
        group = Adw.PreferencesGroup(title="Wartung")
        config_row = Adw.ActionRow()
        config_row.set_use_markup(False)
        config_row.set_title("Konfigurationsordner")
        config_row.set_subtitle(str(APP_CONFIG_DIR))
        config_button = Gtk.Button(label="Öffnen")
        config_button.add_css_class("flat")
        config_button.set_valign(Gtk.Align.CENTER)
        config_button.connect("clicked", lambda *_: open_path(APP_CONFIG_DIR))
        config_row.add_suffix(config_button)
        config_row.set_activatable_widget(config_button)
        group.add(config_row)

        state_row = Adw.ActionRow()
        state_row.set_use_markup(False)
        state_row.set_title("Verlaufsordner")
        state_row.set_subtitle(str(APP_STATE_DIR))
        state_button = Gtk.Button(label="Öffnen")
        state_button.add_css_class("flat")
        state_button.set_valign(Gtk.Align.CENTER)
        state_button.connect("clicked", lambda *_: open_path(APP_STATE_DIR))
        state_row.add_suffix(state_button)
        state_row.set_activatable_widget(state_button)
        group.add(state_row)

        reset_row = Adw.ActionRow(
            title="Einstellungen zurücksetzen",
            subtitle="Setzt Darstellung und Sicherheitsoptionen auf die Standardwerte.",
        )
        reset_button = Gtk.Button(label="Zurücksetzen")
        reset_button.add_css_class("destructive-action")
        reset_button.set_valign(Gtk.Align.CENTER)
        reset_button.connect("clicked", lambda *_: self._ask_reset())
        reset_row.add_suffix(reset_button)
        group.add(reset_row)
        page.add(group)

        # -- about ---------------------------------------------------------
        group = Adw.PreferencesGroup(title="Über TuxUninstaller")
        about = Adw.ActionRow(
            title="TuxUninstaller",
            subtitle=f"Version {__version__} · Sichere Deinstallation für Linux",
        )
        about.add_prefix(Gtk.Image.new_from_icon_name(APP_ID))
        group.add(about)
        group.add(
            Adw.ActionRow(
                title="Sicherheitsprinzip",
                subtitle="Systemkritische Pakete, Abhängigkeiten und nicht eindeutig "
                "zugeordnete Einträge sind schreibgeschützt. Persönliche Dateien landen "
                "standardmäßig im Papierkorb.",
            )
        )
        page.add(group)

        return page

    # -- handlers ----------------------------------------------------------
    def _theme_index(self) -> int:
        try:
            return THEMES.index(str(settings.get("theme")))
        except ValueError:
            return 0

    def _on_theme(self, row: Adw.ComboRow, _pspec) -> None:
        if self._syncing:
            return
        index = row.get_selected()
        if 0 <= index < len(THEMES):
            value = THEMES[index]
            settings.set("theme", value)
            apply_theme(value)

    def _on_trash(self, row: Adw.SwitchRow, _pspec) -> None:
        if self._syncing:
            return
        settings.set("use_trash", bool(row.get_active()))
        refresh_page = getattr(self.app_window, "refresh_page", None)
        if refresh_page is not None:
            refresh_page("leftovers")

    def _on_confirm(self, row: Adw.SwitchRow, _pspec) -> None:
        if self._syncing:
            return
        settings.set("confirm_deletions", bool(row.get_active()))

    def _on_protected(self, row: Adw.SwitchRow, _pspec) -> None:
        if self._syncing:
            return
        settings.set("show_protected", bool(row.get_active()))
        refresh_page = getattr(self.app_window, "refresh_page", None)
        if refresh_page is not None:
            refresh_page("applications")

    def _on_dependencies(self, row: Adw.SwitchRow, _pspec) -> None:
        if self._syncing:
            return
        settings.set("allow_dependencies", bool(row.get_active()))
        refresh_page = getattr(self.app_window, "refresh_page", None)
        if refresh_page is not None:
            refresh_page("applications")

    def _sync_ui(self) -> None:
        self._syncing = True
        try:
            self.theme_row.set_selected(self._theme_index())
            self.trash_row.set_active(bool(settings.get("use_trash")))
            self.confirm_row.set_active(bool(settings.get("confirm_deletions")))
            self.protected_row.set_active(bool(settings.get("show_protected")))
            self.dependency_row.set_active(bool(settings.get("allow_dependencies")))
        finally:
            self._syncing = False
        apply_theme(str(settings.get("theme")))

    def _ask_reset(self) -> None:
        confirm(
            self.app_window,
            "Einstellungen zurücksetzen?",
            "Darstellung und Sicherheitsoptionen werden auf die Standardwerte gesetzt. "
            "Der Verlauf und deine Dateien bleiben unverändert.",
            "Zurücksetzen",
            self._do_reset,
            destructive=False,
        )

    def _do_reset(self) -> None:
        settings.reset()
        self._sync_ui()
        refresh_page = getattr(self.app_window, "refresh_page", None)
        if refresh_page is not None:
            refresh_page("applications")
            refresh_page("leftovers")
        toast(self.app_window, "Einstellungen zurückgesetzt.")
