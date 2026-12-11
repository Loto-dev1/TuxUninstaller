from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.extensions import (  # noqa: E402
    ExtensionEntry,
    list_extensions,
    remove_extension,
    set_extension_enabled,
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


class ExtensionsPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "extensions",
            "Erweiterungen",
            "GNOME-Shell- und Editor-Erweiterungen verwalten",
            "application-x-addon-symbolic",
        )
        self.app_window = window
        self._suppress: set[str] = set()

    def refresh(self) -> None:
        self.load_async(
            list_extensions,
            self.render,
            "Erweiterungen konnten nicht geladen werden",
        )

    def render(self, entries: list[ExtensionEntry]) -> None:
        if not entries:
            self.set_content(
                status_page(
                    "application-x-addon-symbolic",
                    "Keine Erweiterungen gefunden",
                    "TuxUninstaller verwaltet GNOME-Shell-Erweiterungen sowie Erweiterungen "
                    "für VS Code, VSCodium und Cursor. In den üblichen Installationsordnern "
                    "wurde nichts gefunden.",
                    retry=self.refresh,
                )
            )
            return

        groups: dict[str, list[ExtensionEntry]] = {}
        for entry in entries:
            groups.setdefault(entry.source, []).append(entry)

        page = Adw.PreferencesPage()
        for source, items in groups.items():
            if source == "GNOME Shell":
                description = (
                    "Erweiterungen der GNOME Shell. Systemweite Erweiterungen lassen sich "
                    "nur deaktivieren; persönliche Erweiterungen können in den Papierkorb."
                )
            else:
                description = (
                    f"Installierte Erweiterungen für {source}. Das Entfernen verschiebt "
                    "den Erweiterungsordner in den Papierkorb."
                )
            group = Adw.PreferencesGroup(title=source, description=description)
            if hasattr(group, "set_header_suffix"):
                group.set_header_suffix(count_label(str(len(items))))
            for entry in items:
                group.add(self._build_row(entry))
            page.add(group)

        self.set_content(page)

    def _build_row(self, entry: ExtensionEntry) -> Adw.ActionRow:
        row = Adw.ActionRow()
        row.set_use_markup(False)
        row.set_title(entry.name)
        meta = [entry.scope]
        if entry.version:
            meta.append(f"v{entry.version}")
        if entry.uuid and entry.uuid != entry.name:
            meta.append(entry.uuid)
        subtitle = " · ".join(meta)
        if entry.description:
            subtitle = f"{entry.description} · {subtitle}"
        row.set_subtitle(shorten(subtitle, 150))
        try:
            row.set_subtitle_lines(1)
        except (AttributeError, TypeError):
            pass
        row.add_prefix(make_icon("application-x-addon-symbolic", 28))
        row.set_tooltip_text(entry.path)

        if entry.can_toggle:
            switch = Gtk.Switch()
            switch.set_active(bool(entry.enabled))
            switch.set_valign(Gtk.Align.CENTER)
            switch.set_tooltip_text("Erweiterung aktivieren oder deaktivieren")
            switch.connect(
                "notify::active",
                lambda widget, _pspec, item=entry: self._toggle(widget, item),
            )
            row.add_suffix(switch)

        if entry.can_remove:
            action_row_button(
                row,
                "user-trash-symbolic",
                "Erweiterung entfernen",
                lambda item=entry: self._ask_remove(item),
            )

        if not entry.can_toggle and not entry.can_remove:
            lock = Gtk.Image.new_from_icon_name("channel-secure-symbolic")
            lock.set_tooltip_text("Geschützte systemweite Erweiterung")
            lock.set_valign(Gtk.Align.CENTER)
            row.add_suffix(lock)
        return row

    def _toggle(self, switch: Gtk.Switch, entry: ExtensionEntry) -> None:
        if entry.key in self._suppress:
            return
        desired = switch.get_active()
        if desired == bool(entry.enabled):
            return
        switch.set_sensitive(False)

        def done(result) -> None:
            ok, message = result
            switch.set_sensitive(True)
            if ok:
                entry.enabled = desired
                history.add(
                    "extension",
                    entry.name,
                    f"{'aktiviert' if desired else 'deaktiviert'} · {entry.source}",
                    True,
                )
                toast(self.app_window, f"„{entry.name}“ {'aktiviert' if desired else 'deaktiviert'}.")
            else:
                self._suppress.add(entry.key)
                switch.set_active(bool(entry.enabled))
                self._suppress.discard(entry.key)
                history.add("extension", entry.name, message, False)
                error_dialog(self.app_window, "Erweiterung konnte nicht geändert werden", message)

        async_call(lambda: set_extension_enabled(entry, desired), done)

    def _ask_remove(self, entry: ExtensionEntry) -> None:
        confirm(
            self.app_window,
            f"„{entry.name}“ entfernen?",
            f"Der Ordner\n{entry.path}\nwird in den Papierkorb verschoben. "
            "Du kannst die Erweiterung später erneut installieren.",
            "Entfernen",
            lambda: self._do_remove(entry),
            destructive=True,
        )

    def _do_remove(self, entry: ExtensionEntry) -> None:
        def done(result) -> None:
            ok, message = result
            if ok:
                history.add("extension", entry.name, f"entfernt · {entry.source}", True)
                toast(self.app_window, "Erweiterung entfernt.")
                self.refresh()
            else:
                history.add("extension", entry.name, message, False)
                error_dialog(self.app_window, "Erweiterung konnte nicht entfernt werden", message)

        async_call(lambda: remove_extension(entry), done)
