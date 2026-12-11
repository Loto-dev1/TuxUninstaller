"""Shared UI building blocks."""

from __future__ import annotations

import os
from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")

from gi.repository import Adw, Gdk, GLib, Gtk  # noqa: E402

from ..config import settings  # noqa: E402
from ..util import async_call, shorten  # noqa: E402

APP_ICON = "org.tuxuninstaller.TuxUninstaller"


def make_icon(name: str | None, size: int = 32) -> Gtk.Image:
    """Create an image from a themed icon name or an absolute icon path."""
    value = (name or "").strip()
    display = Gdk.Display.get_default()
    theme = Gtk.IconTheme.get_for_display(display) if display else None
    if value and os.path.isabs(value) and Path(value).is_file():
        image = Gtk.Image.new_from_file(value)
    elif value and theme is not None and theme.has_icon(value):
        image = Gtk.Image.new_from_icon_name(value)
    elif theme is not None and theme.has_icon("application-x-executable"):
        image = Gtk.Image.new_from_icon_name("application-x-executable")
    else:
        image = Gtk.Image.new_from_icon_name("application-x-executable-symbolic")
    image.set_pixel_size(size)
    return image


def esc(text: object) -> str:
    """Escape text that is rendered by widgets which parse Pango markup."""
    return GLib.markup_escape_text(str(text))


def make_loading() -> Gtk.Widget:
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    box.set_halign(Gtk.Align.CENTER)
    box.set_valign(Gtk.Align.CENTER)
    box.set_vexpand(True)
    box.set_hexpand(True)
    spinner = Adw.Spinner()
    spinner.set_size_request(36, 36)
    label = Gtk.Label(label="Wird geladen …")
    label.add_css_class("dim-label")
    box.append(spinner)
    box.append(label)
    return box


def status_page(icon: str, title: str, description: str, retry=None) -> Adw.StatusPage:
    page = Adw.StatusPage()
    page.set_icon_name(icon)
    page.set_title(esc(title))
    page.set_description(esc(description))
    if retry is not None:
        button = Gtk.Button(label="Erneut versuchen")
        button.set_halign(Gtk.Align.CENTER)
        button.add_css_class("pill")
        button.connect("clicked", lambda *_: retry())
        page.set_child(button)
    return page


def toast(window, message: str) -> None:
    overlay = getattr(window, "toast_overlay", None)
    if overlay is None:
        return
    item = Adw.Toast.new(message)
    item.set_timeout(3)
    overlay.add_toast(item)


def confirm(
    window,
    heading: str,
    body: str,
    confirm_label: str,
    on_confirm,
    destructive: bool = True,
) -> None:
    """Show a confirmation dialog, with a fallback for older libadwaita."""
    if destructive and not settings.get("confirm_deletions"):
        on_confirm()
        return
    if hasattr(Adw, "AlertDialog"):
        dialog = Adw.AlertDialog(heading=heading, body=body)
        dialog.set_property("heading-use-markup", False)
        dialog.set_property("body-use-markup", False)
        dialog.add_response("cancel", "Abbrechen")
        dialog.add_response("confirm", confirm_label)
        appearance = (
            Adw.ResponseAppearance.DESTRUCTIVE
            if destructive
            else Adw.ResponseAppearance.SUGGESTED
        )
        dialog.set_response_appearance("confirm", appearance)
        dialog.set_default_response("cancel")
        dialog.set_close_response("cancel")

        def response(_dialog, name: str) -> None:
            if name == "confirm":
                on_confirm()

        dialog.connect("response", response)
        dialog.present(window)
        return

    dialog = Adw.MessageDialog(transient_for=window, heading=heading, body=body)
    dialog.set_property("heading-use-markup", False)
    dialog.set_property("body-use-markup", False)
    dialog.add_response("cancel", "Abbrechen")
    dialog.add_response("confirm", confirm_label)
    dialog.set_response_appearance(
        "confirm",
        Adw.ResponseAppearance.DESTRUCTIVE if destructive else Adw.ResponseAppearance.SUGGESTED,
    )
    dialog.set_default_response("cancel")
    dialog.set_close_response("cancel")

    def response(_dialog, name: str) -> None:
        if name == "confirm":
            on_confirm()

    dialog.connect("response", response)
    dialog.present()


def info_dialog(window, heading: str, body: str, label: str = "Schließen") -> None:
    if hasattr(Adw, "AlertDialog"):
        dialog = Adw.AlertDialog(heading=heading, body=body)
        dialog.set_property("heading-use-markup", False)
        dialog.set_property("body-use-markup", False)
        dialog.add_response("close", label)
        dialog.set_close_response("close")
        dialog.present(window)
        return
    dialog = Adw.MessageDialog(transient_for=window, heading=heading, body=body)
    dialog.set_property("heading-use-markup", False)
    dialog.set_property("body-use-markup", False)
    dialog.add_response("close", label)
    dialog.set_close_response("close")
    dialog.present()


def error_dialog(window, heading: str, details: str) -> None:
    text = str(details or "Unbekannter Fehler.")
    if len(text) > 4000:
        text = text[:3990] + "\n… gekürzt"
    info_dialog(window, heading, text, "Schließen")


def action_row_button(row: Adw.ActionRow, icon: str, tooltip: str, callback) -> Gtk.Button:
    button = Gtk.Button(icon_name=icon)
    button.add_css_class("flat")
    button.set_valign(Gtk.Align.CENTER)
    button.set_tooltip_text(tooltip)
    button.connect("clicked", lambda *_: callback())
    row.add_suffix(button)
    return button


def count_label(text: str = "") -> Gtk.Label:
    label = Gtk.Label(label=text)
    label.add_css_class("dim-label")
    label.set_valign(Gtk.Align.CENTER)
    return label


def bottom_bar() -> tuple[Gtk.Box, Gtk.Box]:
    bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
    bar.add_css_class("bottom-bar")
    bar.set_margin_start(6)
    bar.set_margin_end(6)
    status = Gtk.Label(label="")
    status.set_xalign(0)
    status.set_hexpand(True)
    status.add_css_class("dim-label")
    status.set_ellipsize(3)
    bar.append(status)
    actions = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
    bar.append(actions)
    return bar, actions


class Page(Gtk.Box):
    """Base class for all pages; handles the loading/content stack."""

    def __init__(self, name: str, title: str, subtitle: str, icon: str) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL)
        self.page_name = name
        self.page_title = title
        self.page_subtitle = subtitle
        self.page_icon = icon
        self.loaded = False
        self.busy = False
        self._content: Gtk.Widget | None = None
        self.stack = Gtk.Stack()
        self.stack.set_vexpand(True)
        self.stack.set_hexpand(True)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack.set_transition_duration(140)
        self.stack.add_named(make_loading(), "loading")
        self.append(self.stack)

    @property
    def window(self):
        return self.get_root()

    def set_content(self, widget: Gtk.Widget) -> None:
        if self._content is not None:
            self.stack.remove(self._content)
        self._content = widget
        self.stack.add_named(widget, "content")
        self.stack.set_visible_child_name("content")

    def show_loading(self) -> None:
        if self._content is not None:
            self.stack.remove(self._content)
            self._content = None
        self.stack.set_visible_child_name("loading")

    def show_error(self, message: str, retry_title: str = "Daten konnten nicht geladen werden") -> None:
        self.set_content(
            status_page(
                "dialog-warning-symbolic",
                retry_title,
                shorten(message, 400),
                retry=self.refresh,
            )
        )

    def on_shown(self) -> None:
        if not self.loaded:
            self.refresh()

    def refresh(self) -> None:  # pragma: no cover - overridden
        pass

    def load_async(self, function, render, error_title: str = "Daten konnten nicht geladen werden") -> None:
        if self.busy:
            return
        self.busy = True
        self.show_loading()

        def success(result) -> None:
            self.busy = False
            self.loaded = True
            try:
                render(result)
            except Exception as exc:  # keep UI usable if a render bug occurs
                self.show_error(f"{type(exc).__name__}: {exc}", error_title)

        def failure(exc: Exception) -> None:
            self.busy = False
            self.show_error(str(exc), error_title)

        async_call(function, success, failure)
