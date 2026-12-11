from __future__ import annotations

from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gio, GObject, Gtk  # noqa: E402

from .. import APP_ID, __version__  # noqa: E402
from ..config import settings  # noqa: E402
from ..detect import environment  # noqa: E402
from .pages.applications import ApplicationsPage  # noqa: E402
from .pages.cleanup import CleanupPage  # noqa: E402
from .pages.extensions import ExtensionsPage  # noqa: E402
from .pages.history import HistoryPage  # noqa: E402
from .pages.leftovers import LeftoversPage  # noqa: E402
from .pages.settings import SettingsPage  # noqa: E402
from .pages.startup import StartupPage  # noqa: E402
from .pages.updates import UpdatesPage  # noqa: E402

DATA_DIR = Path(__file__).resolve().parent.parent / "data"
ICON_FILE = DATA_DIR / "icons/hicolor/scalable/apps" / f"{APP_ID}.svg"


class MainWindow(Adw.ApplicationWindow):
    def __init__(self, application) -> None:
        super().__init__(application=application)
        self.set_title("TuxUninstaller")
        self.set_default_size(1180, 800)
        self.set_size_request(720, 520)

        self.toast_overlay = Adw.ToastOverlay()
        self.set_content(self.toast_overlay)
        if hasattr(Adw, "ToolbarView"):
            self.toolbar = Adw.ToolbarView()
        else:  # libadwaita < 1.4
            self.toolbar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.toast_overlay.set_child(self.toolbar)

        header = Adw.HeaderBar()
        self.title_widget = Adw.WindowTitle(title="TuxUninstaller", subtitle="")
        header.set_title_widget(self.title_widget)

        self.sidebar_button = Gtk.ToggleButton()
        self.sidebar_button.set_icon_name("sidebar-show-symbolic")
        self.sidebar_button.set_tooltip_text("Seitenleiste ein-/ausblenden")
        self.sidebar_button.set_active(True)
        self.sidebar_button.add_css_class("flat")
        header.pack_start(self.sidebar_button)

        self.refresh_button = Gtk.Button()
        self.refresh_button.set_icon_name("view-refresh-symbolic")
        self.refresh_button.set_tooltip_text("Aktualisieren (Strg+R)")
        self.refresh_button.add_css_class("flat")
        self.refresh_button.connect("clicked", lambda *_: self.refresh_active())
        header.pack_end(self.refresh_button)

        menu = Gio.Menu()
        menu.append("Einstellungen", "app.settings")
        menu.append("Über TuxUninstaller", "app.about")
        menu.append("Beenden", "app.quit")
        menu_button = Gtk.MenuButton()
        menu_button.set_icon_name("open-menu-symbolic")
        menu_button.set_menu_model(menu)
        menu_button.set_tooltip_text("Hauptmenü")
        menu_button.add_css_class("flat")
        header.pack_end(menu_button)

        if hasattr(self.toolbar, "add_top_bar"):
            self.toolbar.add_top_bar(header)
        else:
            self.toolbar.append(header)

        self.pages: dict[str, object] = {}
        self.view_stack = Gtk.Stack()
        self.view_stack.set_transition_type(Gtk.StackTransitionType.SLIDE_LEFT_RIGHT)
        self.view_stack.set_transition_duration(180)
        self.view_stack.set_vexpand(True)
        self.view_stack.set_hexpand(True)

        for page_class in (
            ApplicationsPage,
            StartupPage,
            ExtensionsPage,
            LeftoversPage,
            CleanupPage,
            UpdatesPage,
            HistoryPage,
            SettingsPage,
        ):
            page = page_class(self)
            self.pages[page.page_name] = page
            self.view_stack.add_named(page, page.page_name)

        sidebar = self._build_sidebar()
        self._overlay_sidebar = hasattr(Adw, "OverlaySplitView")
        if self._overlay_sidebar:
            self.split_view = Adw.OverlaySplitView()
            self.split_view.set_min_sidebar_width(218)
            self.split_view.set_max_sidebar_width(252)
            self.split_view.set_sidebar_width_fraction(0.21)
            self.split_view.set_sidebar(sidebar)
            self.split_view.set_content(self.view_stack)
            self.sidebar_button.bind_property(
                "active",
                self.split_view,
                "show-sidebar",
                GObject.BindingFlags.BIDIRECTIONAL | GObject.BindingFlags.SYNC_CREATE,
            )
        else:  # libadwaita < 1.4: keep a fixed, toggleable sidebar
            sidebar.set_size_request(232, -1)
            sidebar.set_vexpand(True)
            self.split_view = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
            self.split_view.set_vexpand(True)
            self.split_view.set_hexpand(True)
            self.split_view.append(sidebar)
            self.split_view.append(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL))
            self.split_view.append(self.view_stack)
            self.sidebar_button.bind_property(
                "active",
                sidebar,
                "visible",
                GObject.BindingFlags.BIDIRECTIONAL | GObject.BindingFlags.SYNC_CREATE,
            )
        if hasattr(self.toolbar, "set_content"):
            self.toolbar.set_content(self.split_view)
        else:
            self.toolbar.append(self.split_view)

        saved = str(settings.get("last_page"))
        row = self._rows.get(saved) or next(iter(self._rows.values()), None)
        if row is not None:
            self.listbox.select_row(row)
        else:
            self._select_page(next(iter(self.pages)), update_row=False)

    def _build_sidebar(self) -> Gtk.Widget:
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.add_css_class("sidebar")

        brand = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        brand.add_css_class("sidebar-brand")
        if ICON_FILE.is_file():
            icon = Gtk.Image.new_from_file(str(ICON_FILE))
            icon.set_pixel_size(46)
        else:
            icon = Gtk.Image.new_from_icon_name(APP_ID)
            icon.set_pixel_size(46)
        brand.append(icon)

        texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=1)
        texts.set_valign(Gtk.Align.CENTER)
        title = Gtk.Label(label="TuxUninstaller")
        title.set_xalign(0)
        title.add_css_class("sidebar-title")
        env = environment()
        subtitle = Gtk.Label(label=env.summary)
        subtitle.set_xalign(0)
        subtitle.add_css_class("dim-label")
        subtitle.set_ellipsize(3)
        subtitle.set_max_width_chars(26)
        subtitle.set_tooltip_text(env.summary)
        texts.append(title)
        texts.append(subtitle)
        brand.append(texts)
        box.append(brand)

        self.listbox = Gtk.ListBox()
        self.listbox.add_css_class("navigation-sidebar")
        self.listbox.set_selection_mode(Gtk.SelectionMode.SINGLE)
        self.listbox.connect("row-selected", self._on_row_selected)
        self._rows: dict[str, Gtk.ListBoxRow] = {}

        for name, page in self.pages.items():
            row = Gtk.ListBoxRow()
            row.page_name = name
            content = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
            content.set_margin_top(8)
            content.set_margin_bottom(8)
            content.set_margin_start(12)
            content.set_margin_end(12)
            image = Gtk.Image.new_from_icon_name(page.page_icon)
            image.set_pixel_size(16)
            label = Gtk.Label(label=page.page_title)
            label.set_xalign(0)
            label.set_hexpand(True)
            content.append(image)
            content.append(label)
            row.set_child(content)
            self.listbox.append(row)
            self._rows[name] = row

        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroller.set_vexpand(True)
        scroller.set_child(self.listbox)
        box.append(scroller)

        footer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        footer.add_css_class("sidebar-footer")
        safe = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        shield = Gtk.Image.new_from_icon_name("channel-secure-symbolic")
        shield.set_pixel_size(14)
        safe.append(shield)
        safe_label = Gtk.Label(label="Nur sichere Aktionen")
        safe_label.add_css_class("dim-label")
        safe_label.set_xalign(0)
        safe.append(safe_label)
        footer.append(safe)
        version = Gtk.Label(label=f"Version {__version__}")
        version.add_css_class("dim-label")
        version.set_xalign(0)
        footer.append(version)
        box.append(footer)

        return box

    # -- navigation --------------------------------------------------------
    def _on_row_selected(self, _listbox: Gtk.ListBox, row: Gtk.ListBoxRow | None) -> None:
        if row is None:
            return
        self._select_page(row.page_name, update_row=False)

    def _select_page(self, name: str, update_row: bool = True) -> None:
        page = self.pages.get(name)
        if page is None:
            return
        self.view_stack.set_visible_child_name(name)
        self.title_widget.set_title(page.page_title)
        self.title_widget.set_subtitle(page.page_subtitle)
        self.refresh_button.set_visible(name != "settings")
        settings.set("last_page", name)
        if update_row:
            row = self._rows.get(name)
            if row is not None and self.listbox.get_selected_row() is not row:
                self.listbox.select_row(row)
        if self._overlay_sidebar and self.split_view.get_collapsed():
            self.split_view.set_show_sidebar(False)
        page.on_shown()

    def show_page(self, name: str) -> None:
        self._select_page(name)

    def refresh_active(self) -> None:
        name = self.view_stack.get_visible_child_name()
        page = self.pages.get(name or "")
        if page is not None:
            page.refresh()

    def refresh_page(self, name: str) -> None:
        page = self.pages.get(name)
        if page is not None and page.loaded:
            page.refresh()

    # -- about -------------------------------------------------------------
    def show_about(self) -> None:
        comments = (
            "Ein moderner, vorsichtiger Uninstaller für Linux. "
            "Entfernt Anwendungen, Autostart-Einträge, Erweiterungen und Restdateien – "
            "nur nach deiner ausdrücklichen Bestätigung."
        )
        if hasattr(Adw, "AboutDialog"):
            dialog = Adw.AboutDialog(
                application_name="TuxUninstaller",
                application_icon=APP_ID,
                version=__version__,
                comments=comments,
                developer_name="TuxUninstaller",
                license_type=Gtk.License.MIT_X11,
            )
            dialog.set_developers(["TuxUninstaller"])
            dialog.present(self)
            return
        dialog = Adw.AboutWindow(
            transient_for=self,
            application_name="TuxUninstaller",
            application_icon=APP_ID,
            version=__version__,
            comments=comments,
            developer_name="TuxUninstaller",
            license_type=Gtk.License.MIT_X11,
        )
        dialog.present()
