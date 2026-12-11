from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.packages import (  # noqa: E402
    Application,
    AppResult,
    list_applications,
    uninstall_application,
    uninstall_preview,
)
from ...config import settings  # noqa: E402
from ...util import async_call, shorten  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    confirm,
    count_label,
    error_dialog,
    esc,
    info_dialog,
    make_icon,
    status_page,
    toast,
)


class ApplicationsPage(Page):
    SOURCES = ["Alle", "System", "Flatpak", "Snap", "AppImage", "Lokal"]

    def __init__(self, window) -> None:
        super().__init__(
            "applications",
            "Anwendungen",
            "Installierte Programme anzeigen und sicher entfernen",
            "application-x-executable-symbolic",
        )
        self.app_window = window
        self.search_text = ""
        self.source_filter = "Alle"
        self._filtered: list[tuple[Adw.ActionRow, str, Application, Adw.PreferencesGroup]] = []
        self._count_widget = count_label("")
        self._group: Adw.PreferencesGroup | None = None
        self._total_visible = 0

    def refresh(self) -> None:
        self.load_async(
            list_applications,
            self.render,
            "Anwendungsliste konnte nicht geladen werden",
        )

    def render(self, result: AppResult) -> None:
        show_protected = bool(settings.get("show_protected"))
        visible = [
            app for app in result.apps if not app.protected or show_protected
        ]

        if not visible:
            self.set_content(
                status_page(
                    "application-x-executable-symbolic",
                    "Keine Anwendungen gefunden",
                    "Es wurden keine installierten Anwendungen erkannt. "
                    "Systemkomponenten werden aus Sicherheitsgründen nicht angeboten.",
                    retry=self.refresh,
                )
            )
            return

        page = Adw.PreferencesPage()
        page.set_vexpand(True)

        description = (
            "Nur Anwendungen, die dir gehören und sicher entfernt werden können. "
            "Systemkritische Pakete und Abhängigkeiten sind geschützt."
        )
        if result.hidden_protected and not show_protected:
            description += (
                f" {result.hidden_protected} geschützte Einträge werden ausgeblendet. "
                "In den Einstellungen kannst du sie anzeigen lassen."
            )
        if result.warnings:
            description += " " + " ".join(result.warnings)

        group = Adw.PreferencesGroup(title="Installierte Anwendungen", description=esc(description))
        if hasattr(group, "set_header_suffix"):
            group.set_header_suffix(self._count_widget)
        page.add(group)
        self._group = group
        self._filtered = []

        for app in result.apps:
            if app.protected and not show_protected:
                continue
            row = self._build_row(app)
            group.add(row)
            haystack = " ".join(
                part for part in (app.name, app.description, app.package or "", app.source) if part
            ).casefold()
            self._filtered.append((row, haystack, app, group))

        self._total_visible = len(self._filtered)
        self._count_widget.set_text(f"{self._total_visible}")

        container = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        toolbar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        toolbar.add_css_class("page-toolbar")
        search = Gtk.SearchEntry()
        search.set_placeholder_text("Anwendungen durchsuchen …")
        search.set_hexpand(True)
        search.set_text(self.search_text)
        search.connect("search-changed", self._on_search)
        toolbar.append(search)

        dropdown = Gtk.DropDown.new_from_strings(self.SOURCES)
        dropdown.set_tooltip_text("Quelle filtern")
        try:
            dropdown.set_selected(self.SOURCES.index(self.source_filter))
        except ValueError:
            dropdown.set_selected(0)
        dropdown.connect("notify::selected", self._on_source)
        toolbar.append(dropdown)
        container.append(toolbar)

        container.append(page)

        self.set_content(container)
        self._apply_filters()

    def _build_row(self, app: Application) -> Adw.ActionRow:
        row = Adw.ActionRow()
        row.set_use_markup(False)
        row.set_title(app.name)

        meta = [app.source]
        if app.package:
            meta.append(app.package)
        if app.dependency:
            meta.append("als Abhängigkeit installiert")
        if app.version:
            meta.append(app.version)
        if app.size_text:
            meta.append(app.size_text)

        if app.protected:
            subtitle = f"Geschützt · {app.protected_reason}"
        else:
            subtitle = app.description
            if meta:
                subtitle = (subtitle + " · " if subtitle else "") + " · ".join(meta)
            if app.legacy:
                subtitle += " · Starter verweist auf ein fehlendes Programm"
        row.set_subtitle(shorten(subtitle, 150))
        try:
            row.set_subtitle_lines(1)
        except (AttributeError, TypeError):
            pass

        row.add_prefix(make_icon(app.icon, 32))

        if app.protected:
            lock = Gtk.Image.new_from_icon_name("channel-secure-symbolic")
            lock.set_tooltip_text(app.protected_reason or "Geschützte Systemkomponente")
            lock.set_valign(Gtk.Align.CENTER)
            row.add_suffix(lock)
        else:
            button = Gtk.Button(label="Entfernen")
            button.add_css_class("flat")
            button.set_valign(Gtk.Align.CENTER)
            button.set_tooltip_text(f"„{app.name}“ entfernen")
            button.connect("clicked", lambda *_: self._ask_uninstall(app))
            row.add_suffix(button)
            row.set_activatable(True)
            row.connect("activated", lambda *_: self._show_details(app))

        return row

    # -- filtering ---------------------------------------------------------
    def _on_search(self, entry: Gtk.SearchEntry) -> None:
        self.search_text = entry.get_text().strip().casefold()
        self._apply_filters()

    def _on_source(self, dropdown: Gtk.DropDown, _pspec) -> None:
        item = dropdown.get_selected_item()
        self.source_filter = item.get_string() if item is not None else "Alle"
        self._apply_filters()

    def _apply_filters(self) -> None:
        shown = 0
        groups: dict[Adw.PreferencesGroup, bool] = {}
        for row, haystack, app, group in self._filtered:
            match_text = not self.search_text or self.search_text in haystack
            match_source = self.source_filter == "Alle" or app.source == self.source_filter
            is_visible = match_text and match_source
            row.set_visible(is_visible)
            shown += int(is_visible)
            groups[group] = groups.get(group, False) or is_visible
        for group, has_visible in groups.items():
            group.set_visible(has_visible)
        if shown != self._total_visible:
            self._count_widget.set_text(f"{shown} von {self._total_visible}")
        else:
            self._count_widget.set_text(f"{self._total_visible}")

    # -- actions -----------------------------------------------------------
    def _show_details(self, app: Application) -> None:
        lines = [
            f"Quelle: {app.source}",
            f"Paket: {app.package or '–'}",
            f"Version: {app.version or '–'}",
            f"Starter: {app.desktop_file or app.appimage_path or '–'}",
            "",
            "Befehl zum Entfernen:",
            uninstall_preview(app),
        ]
        if app.description:
            lines.insert(0, app.description)
            lines.insert(1, "")
        info_dialog(self.app_window, app.name, "\n".join(lines))

    def _ask_uninstall(self, app: Application) -> None:
        preview = uninstall_preview(app)
        lines = [f"Quelle: {app.source}"]
        if app.package:
            lines.append(f"Paket: {app.package}")
        if app.protected:
            return
        lines += [
            "",
            "Es wird folgender Befehl ausgeführt:",
            preview,
            "",
            "Persönliche Einstellungen im Benutzerordner bleiben in der Regel erhalten "
            "und können anschließend unter „Restdateien“ aufgeräumt werden.",
        ]
        if app.source == "Flatpak":
            lines += [
                "",
                f"App-Daten unter ~/.var/app/{app.package} bleiben erhalten und können "
                "anschließend unter „Restdateien“ aufgeräumt werden.",
            ]
        if app.source == "Snap":
            lines += ["", "Snap und die zugehörigen Snap-Daten werden entfernt."]
        if app.source == "Lokal":
            lines += [
                "",
                "Es wird nur der persönliche Starter entfernt. Die Anwendung selbst "
                "bleibt installiert; ihre Dateien werden nicht angefasst.",
            ]
        if app.dependency:
            lines += [
                "",
                "Achtung: Dieses Paket wurde als Abhängigkeit eines anderen Pakets installiert. "
                "Der Paketmanager kann die Entfernung verweigern oder weitere, nicht mehr "
                "benötigte Pakete mit entfernen.",
            ]
        if app.source in ("System", "Snap") or app.installation == "system":
            lines.append("")
            lines.append("Dies ist eine systemweite Änderung und benötigt Administratorrechte.")

        confirm(
            self.app_window,
            f"„{app.name}“ entfernen?",
            "\n".join(lines),
            "Entfernen",
            lambda: self._do_uninstall(app),
            destructive=True,
        )

    def _do_uninstall(self, app: Application) -> None:
        toast(self.app_window, f"„{app.name}“ wird entfernt …")

        def success(result) -> None:
            ok, message = result
            if ok:
                history.add(
                    "uninstall",
                    app.name,
                    f"{app.source} · {app.package or app.appimage_path or 'lokal'}",
                    True,
                )
                toast(self.app_window, f"„{app.name}“ wurde entfernt.")
                self.refresh()
            else:
                history.add("uninstall", app.name, message, False)
                error_dialog(
                    self.app_window,
                    f"„{app.name}“ konnte nicht entfernt werden",
                    message or "Unbekannter Fehler.",
                )

        async_call(lambda: uninstall_application(app), success)
