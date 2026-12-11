from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...util import pretty_time, shorten  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    confirm,
    count_label,
    info_dialog,
    make_icon,
    status_page,
    toast,
)

ACTION_LABELS = {
    "uninstall": "Anwendung entfernt",
    "cleanup": "Bereinigung",
    "leftover": "Restdateien entfernt",
    "update": "Updates installiert",
    "startup": "Autostart geändert",
    "extension": "Erweiterung geändert",
}

ACTION_ICONS = {
    "uninstall": "package-x-generic-symbolic",
    "cleanup": "user-trash-symbolic",
    "leftover": "edit-delete-symbolic",
    "update": "software-update-available-symbolic",
    "startup": "system-run-symbolic",
    "extension": "application-x-addon-symbolic",
}


class HistoryPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "history",
            "Verlauf",
            "Was TuxUninstaller für dich geändert hat",
            "document-open-recent-symbolic",
        )
        self.app_window = window

    def refresh(self) -> None:
        self.loaded = True
        self.render(history.load())

    def render(self, entries: list[dict]) -> None:
        if not entries:
            self.set_content(
                status_page(
                    "document-open-recent-symbolic",
                    "Noch keine Aktivitäten",
                    "Entfernungen, Bereinigungen und Updates werden hier protokolliert.",
                    retry=self.refresh,
                )
            )
            return

        page = Adw.PreferencesPage()
        group = Adw.PreferencesGroup(
            title="Aktivitäten",
            description="Der Verlauf wird nur lokal unter ~/.local/state/tuxuninstaller gespeichert.",
        )
        if hasattr(group, "set_header_suffix"):
            box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            box.append(count_label(str(len(entries))))
            clear = Gtk.Button(label="Leeren")
            clear.add_css_class("flat")
            clear.connect("clicked", lambda *_: self._ask_clear())
            box.append(clear)
            group.set_header_suffix(box)

        for entry in entries:
            group.add(self._build_row(entry))
        page.add(group)
        self.set_content(page)

    def _build_row(self, entry: dict) -> Adw.ActionRow:
        action = str(entry.get("action", ""))
        target = str(entry.get("target", ""))
        success = bool(entry.get("success", True))
        row = Adw.ActionRow()
        row.set_use_markup(False)
        row.set_title(f"{ACTION_LABELS.get(action, action)} · {target}")
        detail = str(entry.get("detail", "")).strip()
        when = pretty_time(entry.get("time"))
        subtitle = when
        if detail:
            subtitle += f" · {shorten(detail, 130)}"
        if not success:
            subtitle = "Fehlgeschlagen · " + subtitle
        row.set_subtitle(subtitle)
        try:
            row.set_subtitle_lines(1)
        except (AttributeError, TypeError):
            pass
        row.add_prefix(make_icon(ACTION_ICONS.get(action, "text-x-generic-symbolic"), 24))
        status = Gtk.Image.new_from_icon_name(
            "object-select-symbolic" if success else "dialog-warning-symbolic"
        )
        status.add_css_class("success" if success else "error")
        status.set_valign(Gtk.Align.CENTER)
        status.set_tooltip_text("Erfolgreich" if success else "Fehlgeschlagen")
        row.add_suffix(status)
        row.set_activatable(True)
        row.connect("activated", lambda *_: self._show_details(entry))
        return row

    def _show_details(self, entry: dict) -> None:
        body = "\n".join(
            [
                f"Aktion: {ACTION_LABELS.get(str(entry.get('action')), entry.get('action'))}",
                f"Ziel: {entry.get('target', '–')}",
                f"Zeitpunkt: {pretty_time(entry.get('time'))}",
                f"Status: {'Erfolgreich' if entry.get('success', True) else 'Fehlgeschlagen'}",
                "",
                str(entry.get("detail", "")) or "Keine weiteren Details.",
            ]
        )
        info_dialog(self.app_window, "Details zum Eintrag", body)

    def _ask_clear(self) -> None:
        confirm(
            self.app_window,
            "Verlauf leeren?",
            "Alle protokollierten Aktivitäten werden entfernt. "
            "Deine installierten Anwendungen und Dateien bleiben unverändert.",
            "Verlauf leeren",
            self._do_clear,
            destructive=True,
        )

    def _do_clear(self) -> None:
        if history.clear():
            toast(self.app_window, "Verlauf geleert.")
        self.refresh()
