from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.leftovers import (  # noqa: E402
    Leftover,
    delete_leftovers,
    scan_leftovers,
)
from ...config import settings  # noqa: E402
from ...util import async_call, human_size  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    bottom_bar,
    confirm,
    count_label,
    error_dialog,
    status_page,
    toast,
)


class LeftoversPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "leftovers",
            "Restdateien",
            "Konfiguration und Daten nicht mehr installierter Anwendungen",
            "edit-delete-symbolic",
        )
        self.app_window = window
        self.items: list[Leftover] = []
        self._rows: list[tuple[Leftover, Adw.ActionRow, Gtk.CheckButton]] = []
        self._show_only_orphans = True
        self._group: Adw.PreferencesGroup | None = None
        self._empty_row: Adw.ActionRow | None = None
        self._footer_label: Gtk.Label | None = None
        self._footer_button: Gtk.Button | None = None
        self._select_all_button: Gtk.Button | None = None

    def refresh(self) -> None:
        self.load_async(
            scan_leftovers,
            self.render,
            "Restdateien konnten nicht durchsucht werden",
        )

    def render(self, items: list[Leftover]) -> None:
        self.items = items
        self._rows = []
        if not items:
            self.set_content(
                status_page(
                    "edit-delete-symbolic",
                    "Keine Restdateien gefunden",
                    "In deinen Benutzerordnern wurden keine Konfigurations- oder Datenordner "
                    "gefunden, die keinem installierten Programm zugeordnet werden können.",
                    retry=self.refresh,
                )
            )
            return

        container = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        if hasattr(Adw, "Banner"):
            banner = Adw.Banner(
                title="Bitte prüfen: Diese Liste basiert auf einer Heuristik. "
                "Lösche nur Ordner, die du sicher keinem Programm mehr zuordnest."
            )
            banner.set_revealed(True)
            container.append(banner)

        toolbar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        toolbar.add_css_class("page-toolbar")
        caption = Gtk.Label(label="Nur mögliche Reste")
        caption.add_css_class("dim-label")
        caption.set_hexpand(True)
        caption.set_xalign(0)
        toolbar.append(caption)
        switch = Gtk.Switch()
        switch.set_active(self._show_only_orphans)
        switch.set_valign(Gtk.Align.CENTER)
        switch.connect("notify::active", self._on_filter)
        toolbar.append(switch)
        container.append(toolbar)

        page = Adw.PreferencesPage()
        group = Adw.PreferencesGroup(
            title="Konfiguration und App-Daten",
            description="Ordner unter ~/.config, ~/.local/share, ~/.var/app und ~/snap, "
            "die keinem erkannten installierten Programm zugeordnet werden können.",
        )
        if hasattr(group, "set_header_suffix"):
            group.set_header_suffix(count_label(str(len(items))))
        self._group = group
        page.add(group)

        for item in items:
            row, check = self._build_row(item)
            group.add(row)
            self._rows.append((item, row, check))

        empty = Adw.ActionRow(
            title="Keine verdächtigen Einträge",
            subtitle="Blende den Filter aus, um alle erkannten Ordner zu sehen.",
        )
        empty.set_sensitive(False)
        group.add(empty)
        self._empty_row = empty
        container.append(page)

        bar, actions = bottom_bar()
        self._footer_label = bar.get_first_child()
        select_all = Gtk.Button(label="Alle auswählen")
        select_all.add_css_class("flat")
        select_all.connect("clicked", lambda *_: self._select_all())
        actions.append(select_all)
        self._select_all_button = select_all

        delete_button = Gtk.Button(label="In den Papierkorb")
        delete_button.add_css_class("destructive-action")
        delete_button.set_sensitive(False)
        delete_button.connect("clicked", lambda *_: self._ask_delete())
        actions.append(delete_button)
        self._footer_button = delete_button
        container.append(bar)

        self.set_content(container)
        self._apply_filter()
        self._update_footer()

    def _build_row(self, item: Leftover) -> tuple[Adw.ActionRow, Gtk.CheckButton]:
        row = Adw.ActionRow()
        row.set_use_markup(False)
        row.set_title(item.name)
        age = f"seit {item.age} Tagen unberührt" if item.age else "heute genutzt"
        if item.likely_orphan:
            subtitle = f"{item.kind} · {human_size(item.size)} · {age} · {item.path}"
        else:
            note = item.match_note or "vermutlich in Benutzung"
            subtitle = f"{human_size(item.size)} · {note} · {item.path}"
        row.set_subtitle(subtitle)
        try:
            row.set_subtitle_lines(1)
        except (AttributeError, TypeError):
            pass
        row.set_tooltip_text(item.path)

        check = Gtk.CheckButton()
        check.set_valign(Gtk.Align.CENTER)
        check.set_sensitive(item.likely_orphan)
        check.connect("toggled", lambda *_: self._update_footer())
        row.add_prefix(check)
        if item.likely_orphan:
            row.set_activatable(True)
            row.connect("activated", lambda *_: check.set_active(not check.get_active()))
        else:
            badge = Gtk.Label(label="in Benutzung")
            badge.add_css_class("dim-label")
            badge.set_valign(Gtk.Align.CENTER)
            row.add_suffix(badge)
        return row, check

    def _on_filter(self, switch: Gtk.Switch, _pspec) -> None:
        self._show_only_orphans = switch.get_active()
        self._apply_filter()
        self._update_footer()

    def _apply_filter(self) -> None:
        visible_orphans = 0
        for item, row, _check in self._rows:
            visible = item.likely_orphan or not self._show_only_orphans
            row.set_visible(visible)
            if item.likely_orphan and visible:
                visible_orphans += 1
        if self._empty_row is not None:
            self._empty_row.set_visible(visible_orphans == 0)
        if self._select_all_button is not None:
            self._select_all_button.set_sensitive(visible_orphans > 0)

    def _select_all(self) -> None:
        visible = [
            check
            for item, row, check in self._rows
            if item.likely_orphan and row.get_visible()
        ]
        if not visible:
            return
        target = not all(check.get_active() for check in visible)
        for check in visible:
            check.set_active(target)

    def _selected(self) -> list[Leftover]:
        return [
            item
            for item, row, check in self._rows
            if check.get_active() and item.likely_orphan and row.get_visible()
        ]

    def _update_footer(self) -> None:
        if self._footer_label is None or self._footer_button is None:
            return
        selected = self._selected()
        total = sum(item.size for item in selected)
        self._footer_label.set_text(
            f"{len(selected)} Einträge ausgewählt · {human_size(total)}"
            if selected
            else "Keine Einträge ausgewählt"
        )
        self._footer_button.set_sensitive(bool(selected))
        trash = bool(settings.get("use_trash"))
        self._footer_button.set_label("In den Papierkorb" if trash else "Endgültig löschen")
        self._footer_button.remove_css_class("destructive-action")
        if not trash:
            self._footer_button.add_css_class("destructive-action")
        if self._select_all_button is not None:
            visible = [
                check
                for item, row, check in self._rows
                if item.likely_orphan and row.get_visible()
            ]
            all_selected = bool(visible) and all(check.get_active() for check in visible)
            self._select_all_button.set_label(
                "Auswahl aufheben" if all_selected else "Alle auswählen"
            )

    def _ask_delete(self) -> None:
        selected = self._selected()
        if not selected:
            return
        total = sum(item.size for item in selected)
        trash = bool(settings.get("use_trash"))
        names = "\n".join(f"• {item.name}" for item in selected[:12])
        if len(selected) > 12:
            names += f"\n… und {len(selected) - 12} weitere"
        action = "in den Papierkorb verschoben" if trash else "endgültig gelöscht"
        body = (
            f"{len(selected)} Einträge mit insgesamt {human_size(total)} werden {action}.\n\n"
            f"{names}\n\n"
            "Diese Liste ist eine Heuristik. Enthaltene Einstellungen gehen verloren, "
            "wenn der Ordner zu einer noch benötigten Anwendung gehört."
        )
        confirm(
            self.app_window,
            f"{len(selected)} Einträge entfernen?",
            body,
            "In den Papierkorb" if trash else "Endgültig löschen",
            lambda: self._do_delete(selected, trash),
            destructive=True,
        )

    def _do_delete(self, selected: list[Leftover], trash: bool) -> None:
        def done(result) -> None:
            removed, errors, freed = result
            detail = ", ".join(item.name for item in selected[:8])
            history.add(
                "leftover",
                f"{removed} Einträge",
                f"{human_size(freed)} freigegeben · {detail}",
                not errors,
            )
            if errors:
                error_dialog(
                    self.app_window,
                    f"{removed} Einträge entfernt, {len(errors)} Fehler",
                    "\n".join(errors[:20]),
                )
            else:
                toast(self.app_window, f"{removed} Einträge entfernt · {human_size(freed)} freigegeben.")
            self.refresh()

        async_call(lambda: delete_leftovers(selected, trash), done)
