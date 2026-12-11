from __future__ import annotations

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gtk  # noqa: E402

from ...backends import history  # noqa: E402
from ...backends.cleanup import (  # noqa: E402
    CleanupTarget,
    cleanup_target_summary,
    list_cleanup_targets,
    run_cleanup,
)
from ...util import async_call, human_size, shorten  # noqa: E402
from ..widgets import (  # noqa: E402
    Page,
    bottom_bar,
    confirm,
    count_label,
    error_dialog,
    status_page,
    toast,
)

CATEGORY_ORDER = ["Benutzer-Caches", "Benutzerdaten", "System-Caches"]


class CleanupPage(Page):
    def __init__(self, window) -> None:
        super().__init__(
            "cleanup",
            "Bereinigen",
            "Caches und temporäre Dateien sicher löschen",
            "user-trash-symbolic",
        )
        self.app_window = window
        self._rows: list[tuple[CleanupTarget, Gtk.CheckButton, Adw.ActionRow]] = []
        self._footer_label: Gtk.Label | None = None
        self._button: Gtk.Button | None = None
        self._select_all: Gtk.Button | None = None

    def refresh(self) -> None:
        self.load_async(
            list_cleanup_targets,
            self.render,
            "Bereinigungsziele konnten nicht ermittelt werden",
        )

    def render(self, targets: list[CleanupTarget]) -> None:
        self._rows = []
        if not targets:
            self.set_content(
                status_page(
                    "user-trash-symbolic",
                    "Nichts zu bereinigen",
                    "Es wurden keine Cache- oder temporären Dateien gefunden, "
                    "die sicher gelöscht werden können.",
                    retry=self.refresh,
                )
            )
            return

        container = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        if hasattr(Adw, "Banner"):
            banner = Adw.Banner()
            banner.set_use_markup(False)
            banner.set_title(
                "Caches werden bei Bedarf neu erzeugt. Der Papierkorb wird dagegen "
                "endgültig geleert. Installierte Anwendungen bleiben unberührt."
            )
            banner.set_revealed(True)
            container.append(banner)

        page = Adw.PreferencesPage()
        grouped: dict[str, list[CleanupTarget]] = {}
        for target in targets:
            grouped.setdefault(target.category, []).append(target)

        for category in CATEGORY_ORDER + sorted(set(grouped) - set(CATEGORY_ORDER)):
            items = grouped.get(category)
            if not items:
                continue
            if category == "System-Caches":
                description = (
                    "Zwischengespeicherte Paketdateien. Die Bereinigung erfolgt über den "
                    "Paketmanager und benötigt Administratorrechte."
                )
            elif category == "Benutzerdaten":
                description = "Dauerhaft auf dem Datenträger belegter Speicher."
            else:
                description = (
                    "Persönliche Caches – sie werden von den Anwendungen bei Bedarf "
                    "automatisch neu aufgebaut."
                )
            group = Adw.PreferencesGroup(title=category, description=description)
            if hasattr(group, "set_header_suffix"):
                group.set_header_suffix(count_label(str(len(items))))
            for target in items:
                row, check = self._build_row(target)
                self._rows.append((target, check, row))
                group.add(row)
            page.add(group)

        container.append(page)

        bar, actions = bottom_bar()
        self._footer_label = bar.get_first_child()
        select_all = Gtk.Button(label="Alle auswählen")
        select_all.add_css_class("flat")
        select_all.connect("clicked", lambda *_: self._select_all_rows())
        actions.append(select_all)
        self._select_all = select_all

        button = Gtk.Button(label="Bereinigen")
        button.add_css_class("destructive-action")
        button.set_sensitive(False)
        button.connect("clicked", lambda *_: self._ask_clean())
        actions.append(button)
        self._button = button
        container.append(bar)

        self.set_content(container)
        self._update_footer()

    def _build_row(self, target: CleanupTarget) -> tuple[Adw.ActionRow, Gtk.CheckButton]:
        row = Adw.ActionRow()
        row.set_use_markup(False)
        row.set_title(target.name)
        row.set_subtitle(shorten(cleanup_target_summary(target), 160))
        try:
            row.set_subtitle_lines(1)
        except (AttributeError, TypeError):
            pass
        row.set_tooltip_text(target.path)

        check = Gtk.CheckButton()
        check.set_valign(Gtk.Align.CENTER)
        check.connect("toggled", lambda *_: self._update_footer())
        row.add_prefix(check)

        size = Gtk.Label(label=human_size(target.size) if target.size else "unbekannt")
        size.add_css_class("dim-label")
        size.set_valign(Gtk.Align.CENTER)
        row.add_suffix(size)
        return row, check

    def _select_all_rows(self) -> None:
        targets = [check for _target, check, _row in self._rows]
        if not targets:
            return
        if all(check.get_active() for check in targets):
            for check in targets:
                check.set_active(False)
        else:
            for check in targets:
                check.set_active(True)

    def _selected(self) -> list[CleanupTarget]:
        return [target for target, check, _row in self._rows if check.get_active()]

    def _update_footer(self) -> None:
        if self._footer_label is None or self._button is None:
            return
        selected = self._selected()
        total = sum(target.size for target in selected)
        self._footer_label.set_text(
            f"{len(selected)} Ziele ausgewählt · {human_size(total)}"
            if selected
            else "Keine Ziele ausgewählt"
        )
        self._button.set_sensitive(bool(selected))
        if self._select_all is not None and self._rows:
            all_active = all(check.get_active() for _target, check, _row in self._rows)
            self._select_all.set_label("Auswahl aufheben" if all_active else "Alle auswählen")

    def _ask_clean(self) -> None:
        selected = self._selected()
        if not selected:
            return
        total = sum(target.size for target in selected)
        lines = [f"{len(selected)} Ziele · geschätzt {human_size(total)}", ""]
        for target in selected[:10]:
            lines.append(f"• {target.name}")
        if len(selected) > 10:
            lines.append(f"… und {len(selected) - 10} weitere")
        root_targets = [target for target in selected if target.requires_root]
        if root_targets:
            lines += [
                "",
                "Für System-Caches ist eine Administrator-Authentifizierung erforderlich.",
            ]
        if any(target.kind == "trash" for target in selected):
            lines += [
                "",
                "Der Papierkorb wird endgültig geleert. Gelöschte Dateien können "
                "danach nicht wiederhergestellt werden.",
            ]
        confirm(
            self.app_window,
            "Ausgewählte Caches bereinigen?",
            "\n".join(lines),
            "Bereinigen",
            lambda: self._do_clean(selected),
            destructive=True,
        )

    def _do_clean(self, selected: list[CleanupTarget]) -> None:
        if self._button is not None:
            self._button.set_sensitive(False)
            self._button.set_label("Bereinige …")

        def done(result) -> None:
            ok_count, errors, freed = result
            if self._button is not None:
                self._button.set_label("Bereinigen")
            history.add(
                "cleanup",
                f"{ok_count} Ziele",
                f"{human_size(freed)} freigegeben",
                not errors,
            )
            if errors:
                error_dialog(
                    self.app_window,
                    f"{ok_count} Ziele bereinigt, {len(errors)} Fehler",
                    "\n".join(errors[:20]),
                )
            else:
                toast(self.app_window, f"Bereinigt · {human_size(freed)} freigegeben.")
            self.refresh()

        async_call(lambda: run_cleanup(selected), done)
