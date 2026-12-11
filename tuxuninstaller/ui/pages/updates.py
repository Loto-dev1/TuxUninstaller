from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.updates import (  # noqa: E402
    UpdateEntry,
    UpdateResult,
    check_updates,
    update_all,
)
from ...util import async_call, pretty_time, shorten  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    confirm,
    count_label,
    error_dialog,
    make_icon,
    status_page,
    toast,
)


class UpdatesPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "updates",
            "Updates",
            "Verfügbare Aktualisierungen prüfen und installieren",
            "software-update-available-symbolic",
        )
        self.app_window = window
        self._result: UpdateResult | None = None
        self._updating = False

    def refresh(self) -> None:
        self.load_async(
            check_updates,
            self.render,
            "Updateprüfung fehlgeschlagen",
        )

    def render(self, result: UpdateResult) -> None:
        self._result = result

        if not result.entries:
            description = "Dein System ist auf dem aktuellen Stand."
            if result.checked_at:
                description += f"\nZuletzt geprüft: {pretty_time(result.checked_at)}."
            if result.errors:
                description += "\n\nEinige Quellen konnten nicht geprüft werden:\n" + "\n".join(
                    shorten(error, 200) for error in result.errors[:4]
                )
            self.set_content(
                status_page(
                    "software-update-available-symbolic",
                    "Keine Updates verfügbar" if not result.errors else "Prüfung unvollständig",
                    description,
                    retry=self.refresh,
                )
            )
            return

        container = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)

        if result.errors and hasattr(Adw, "Banner"):
            banner = Adw.Banner()
            banner.set_use_markup(False)
            banner.set_title(
                "Manche Quellen konnten nicht geprüft werden: "
                + shorten("; ".join(result.errors), 180)
            )
            banner.set_revealed(True)
            container.append(banner)

        toolbar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        toolbar.add_css_class("page-toolbar")
        status = Gtk.Label(
            label=f"{len(result.entries)} Updates · geprüft {pretty_time(result.checked_at)}"
        )
        status.add_css_class("dim-label")
        status.set_xalign(0)
        status.set_hexpand(True)
        toolbar.append(status)

        search = Gtk.Button(label="Erneut suchen")
        search.add_css_class("flat")
        search.connect("clicked", lambda *_: self.refresh())
        toolbar.append(search)

        update_button = Gtk.Button(label="Alle aktualisieren")
        update_button.add_css_class("suggested-action")
        update_button.connect("clicked", lambda *_: self._ask_update(result.entries))
        toolbar.append(update_button)
        container.append(toolbar)

        page = Adw.PreferencesPage()
        grouped: dict[str, list[UpdateEntry]] = {}
        for entry in result.entries:
            grouped.setdefault(entry.source, []).append(entry)

        for source, items in grouped.items():
            group = Adw.PreferencesGroup(
                title=source,
                description="Nach der Aktualisierung kann ein Neustart erforderlich sein.",
            )
            if hasattr(group, "set_header_suffix"):
                group.set_header_suffix(count_label(str(len(items))))
            icon = (
                "package-x-generic-symbolic"
                if source.startswith(("pacman", "APT", "DNF", "Zypper", "apk", "XBPS"))
                else "application-x-executable-symbolic"
            )
            for entry in items:
                row = Adw.ActionRow()
                row.set_use_markup(False)
                row.set_title(entry.name)
                if entry.current and entry.new:
                    subtitle = f"{entry.current} → {entry.new}"
                elif entry.new:
                    subtitle = f"→ {entry.new}"
                else:
                    subtitle = "Aktualisierung verfügbar"
                if entry.repo:
                    subtitle += f" · {entry.repo}"
                row.set_subtitle(subtitle)
                row.add_prefix(make_icon(icon, 24))
                group.add(row)
            page.add(group)

        container.append(page)
        self.set_content(container)

    def _ask_update(self, entries: list[UpdateEntry]) -> None:
        if self._updating:
            return
        sources = sorted({entry.source for entry in entries})
        lines = [
            f"{len(entries)} Aktualisierungen aus: {', '.join(sources)}",
            "",
            "Es werden die offiziellen Aktualisierungsbefehle der erkannten "
            "Paketmanager ausgeführt. Je nach Umfang kann das einige Minuten dauern.",
        ]
        if any(source in ("Snap",) or source.startswith(("pacman", "APT", "DNF", "Zypper", "apk", "XBPS")) for source in sources):
            lines += ["", "Systemweite Aktualisierungen benötigen Administratorrechte."]
        confirm(
            self.app_window,
            "Alle Updates installieren?",
            "\n".join(lines),
            "Aktualisieren",
            lambda: self._do_update(entries),
            destructive=False,
        )

    def _do_update(self, entries: list[UpdateEntry]) -> None:
        if self._updating:
            return
        self._updating = True

        def done(result) -> None:
            self._updating = False
            ok, messages = result
            history.add(
                "update",
                f"{len(entries)} Aktualisierungen",
                " · ".join(messages[-2:])[:500],
                ok,
            )
            if ok:
                toast(self.app_window, "Aktualisierung abgeschlossen.")
            else:
                error_dialog(
                    self.app_window,
                    "Aktualisierung mit Fehlern beendet",
                    "\n\n".join(message for message in messages if message)[-4000:],
                )
            self.refresh()

        async_call(lambda: update_all(entries), done)
