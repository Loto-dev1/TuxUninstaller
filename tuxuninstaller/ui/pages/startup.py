from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.autostart import (  # noqa: E402
    StartupEntry,
    delete_autostart,
    list_startup_entries,
    set_autostart_enabled,
    set_service_enabled,
)
from ...util import async_call, shorten  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    action_row_button,
    confirm,
    count_label,
    error_dialog,
    make_icon,
    status_page,
    toast,
)


class StartupPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "startup",
            "Autostart",
            "Programme und Dienste, die beim Anmelden starten",
            "system-run-symbolic",
        )
        self.app_window = window
        self._suppress: set[str] = set()

    def refresh(self) -> None:
        self.load_async(
            list_startup_entries,
            self.render,
            "Autostart-Einträge konnten nicht geladen werden",
        )

    def render(self, entries: list[StartupEntry]) -> None:
        if not entries:
            self.set_content(
                status_page(
                    "system-run-symbolic",
                    "Keine Autostart-Einträge",
                    "Es wurden keine Programme oder eigenen Benutzerdienste gefunden, "
                    "die automatisch beim Anmelden starten.",
                    retry=self.refresh,
                )
            )
            return

        autostarts = [entry for entry in entries if entry.kind == "autostart"]
        services = [entry for entry in entries if entry.kind == "service"]

        page = Adw.PreferencesPage()
        if autostarts:
            group = Adw.PreferencesGroup(
                title="Autostart-Programme",
                description="Beim Anmelden automatisch gestartete Anwendungen. "
                "Systemweite Einträge werden durch eine persönliche Überschreibung deaktiviert.",
            )
            if hasattr(group, "set_header_suffix"):
                group.set_header_suffix(count_label(str(len(autostarts))))
            for entry in autostarts:
                group.add(self._build_autostart_row(entry))
            page.add(group)

        if services:
            group = Adw.PreferencesGroup(
                title="Eigene Benutzerdienste",
                description="Von dir angelegte systemd-Dienste unter ~/.config/systemd/user. "
                "Diese Aktion betrifft nur dein Benutzerkonto.",
            )
            if hasattr(group, "set_header_suffix"):
                group.set_header_suffix(count_label(str(len(services))))
            for entry in services:
                group.add(self._build_service_row(entry))
            page.add(group)

        self.set_content(page)

    def _build_autostart_row(self, entry: StartupEntry) -> Adw.SwitchRow:
        subtitle = f"{entry.scope} · {entry.exec_line or entry.name}"
        if entry.note:
            subtitle += f" · {entry.note}"
        row = Adw.SwitchRow()
        row.set_use_markup(False)
        row.set_title(entry.name)
        row.set_subtitle(shorten(subtitle, 140))
        row.add_prefix(make_icon("system-run-symbolic", 22))
        row.set_active(entry.enabled)
        row.connect("notify::active", lambda widget, _pspec, item=entry: self._toggle_autostart(widget, item))
        if entry.can_delete:
            action_row_button(
                row,
                "user-trash-symbolic",
                "Autostart-Eintrag löschen",
                lambda item=entry: self._delete(entry),
            )
        row.set_tooltip_text(entry.path)
        return row

    def _build_service_row(self, entry: StartupEntry) -> Adw.SwitchRow:
        subtitle = f"Benutzerdienst · {entry.unit}"
        if entry.note:
            subtitle += f" · {entry.note}"
        row = Adw.SwitchRow()
        row.set_use_markup(False)
        row.set_title(entry.name)
        row.set_subtitle(subtitle)
        row.add_prefix(make_icon("system-run-symbolic", 22))
        row.set_active(entry.enabled)
        row.connect("notify::active", lambda widget, _pspec, item=entry: self._toggle_service(widget, item))
        row.set_tooltip_text(entry.path)
        return row

    # -- toggles -----------------------------------------------------------
    def _toggle_autostart(self, row: Adw.SwitchRow, entry: StartupEntry) -> None:
        if entry.key in self._suppress:
            return
        desired = row.get_active()
        if desired == entry.enabled:
            return
        row.set_sensitive(False)

        def done(result) -> None:
            ok, message = result
            row.set_sensitive(True)
            if ok:
                entry.enabled = desired
                history.add(
                    "startup",
                    entry.name,
                    f"{'aktiviert' if desired else 'deaktiviert'} · {entry.scope}",
                    True,
                )
                toast(self.app_window, f"„{entry.name}“ {'aktiviert' if desired else 'deaktiviert'}.")
            else:
                self._suppress.add(entry.key)
                row.set_active(entry.enabled)
                self._suppress.discard(entry.key)
                history.add("startup", entry.name, message, False)
                error_dialog(self.app_window, "Autostart konnte nicht geändert werden", message)

        async_call(lambda: set_autostart_enabled(entry, desired), done)

    def _toggle_service(self, row: Adw.SwitchRow, entry: StartupEntry) -> None:
        if entry.key in self._suppress:
            return
        desired = row.get_active()
        if desired == entry.enabled:
            return
        row.set_sensitive(False)

        def done(result) -> None:
            ok, message = result
            row.set_sensitive(True)
            if ok:
                entry.enabled = desired
                history.add(
                    "startup",
                    entry.name,
                    f"Dienst {'aktiviert' if desired else 'deaktiviert'} · {entry.unit}",
                    True,
                )
                toast(self.app_window, f"Dienst „{entry.unit}“ {'aktiviert' if desired else 'deaktiviert'}.")
            else:
                self._suppress.add(entry.key)
                row.set_active(entry.enabled)
                self._suppress.discard(entry.key)
                history.add("startup", entry.name, message, False)
                error_dialog(self.app_window, "Dienst konnte nicht geändert werden", message)

        async_call(lambda: set_service_enabled(entry, desired), done)

    def _delete(self, entry: StartupEntry) -> None:
        confirm(
            self.app_window,
            f"„{entry.name}“ löschen?",
            "Der Autostart-Eintrag wird in den Papierkorb verschoben. "
            "Die zugehörige Anwendung bleibt installiert.",
            "Löschen",
            lambda: self._do_delete(entry),
            destructive=True,
        )

    def _do_delete(self, entry: StartupEntry) -> None:
        def done(result) -> None:
            ok, message = result
            if ok:
                history.add("startup", entry.name, "Autostart-Eintrag gelöscht", True)
                toast(self.app_window, "Autostart-Eintrag gelöscht.")
                self.refresh()
            else:
                history.add("startup", entry.name, message, False)
                error_dialog(self.app_window, "Eintrag konnte nicht gelöscht werden", message)

        async_call(lambda: delete_autostart(entry), done)
