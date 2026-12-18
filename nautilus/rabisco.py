# rabisco for gnome files: "find similar pictures" on a picture, "search by
# sketch…" on a folder. rabisco writes this file, with the labels in your
# language, into ~/.local/share/nautilus-python/extensions. it only hands the
# file to the app.
#
# SPDX-License-Identifier: MIT

from __future__ import annotations

import contextlib
import os
from pathlib import Path

import gi

gi.require_version("Gdk", "4.0")
try:
    gi.require_version("Nautilus", "4.1")
except ValueError:
    gi.require_version("Nautilus", "4.0")
from gi.repository import Gdk, Gio, GLib, GObject, Nautilus

APP_ID = "@APP_ID@"
SIMILAR = "@SIMILAR@"
SKETCH = "@SKETCH@"

DOCUMENTS = "org.freedesktop.portal.Documents"
DOCUMENTS_PATH = "/org/freedesktop/portal/documents"
# AddFull flags: reuse existing, persistent, as needed by the app, directory
SHARE_FOLDER = 1 | 2 | 4 | 8

# tells rabisco that gnome files has loaded this extension
with contextlib.suppress(OSError):
    Path(__file__).with_suffix(".loaded").touch()


def rabisco() -> Gio.DesktopAppInfo | None:
    return Gio.DesktopAppInfo.new(APP_ID + ".desktop")


def folder_uri(folder: Gio.File, flatpak_id: str) -> str:
    # gio hands pictures to a flatpak'ed app through the document portal, but
    # not folders: share those read-only here.
    uri = folder.get_uri()
    try:
        fd = os.open(folder.get_path(), os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        fds = Gio.UnixFDList.new()
        try:
            handle = fds.append(fd)
        finally:
            os.close(fd)
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        mount = bus.call_sync(
            DOCUMENTS,
            DOCUMENTS_PATH,
            DOCUMENTS,
            "GetMountPoint",
            None,
            GLib.VariantType("(ay)"),
            Gio.DBusCallFlags.NONE,
            -1,
            None,
        ).unpack()[0]
        reply, _ = bus.call_with_unix_fd_list_sync(
            DOCUMENTS,
            DOCUMENTS_PATH,
            DOCUMENTS,
            "AddFull",
            GLib.Variant("(ahusas)", ([handle], SHARE_FOLDER, flatpak_id, ["read"])),
            GLib.VariantType("(asa{sv})"),
            Gio.DBusCallFlags.NONE,
            -1,
            fds,
            None,
        )
    except (OSError, TypeError, GLib.Error):
        return uri
    doc_id: str = reply.unpack()[0][0]
    if not doc_id:
        # the app can read the folder already
        return uri
    shared = Path(bytes(mount).rstrip(b"\0").decode()) / doc_id / folder.get_basename()
    return GLib.filename_to_uri(str(shared), None)


def launch(_item: Nautilus.MenuItem, file: Nautilus.FileInfo) -> None:
    app = rabisco()
    if app is None:
        return
    location = file.get_location()
    flatpak_id = app.get_string("X-Flatpak")
    if flatpak_id and file.is_directory():
        uri = folder_uri(location, flatpak_id)
    else:
        uri = location.get_uri()
    display = Gdk.Display.get_default()
    # the launch context carries the activation token, so rabisco comes to the front
    context = display.get_app_launch_context() if display else None
    try:
        app.launch_uris([uri], context)
    except GLib.Error as e:
        print(f"rabisco: {e.message}")


def item(name: str, label: str, file: Nautilus.FileInfo) -> Nautilus.MenuItem:
    menu_item = Nautilus.MenuItem(name=name, label=label)
    menu_item.connect("activate", launch, file)
    return menu_item


class RabiscoMenuProvider(GObject.GObject, Nautilus.MenuProvider):
    def get_file_items(self, files: list[Nautilus.FileInfo]) -> list[Nautilus.MenuItem]:
        if len(files) != 1 or not files[0].get_location().is_native():
            return []
        app = rabisco()
        if app is None:
            return []
        file = files[0]
        if file.is_directory():
            return [item("Rabisco::SketchIn", SKETCH, file)]
        # Match the formats declared by the installed version, including MIME aliases.
        mime = file.get_mime_type() or ""
        types = app.get_supported_types() or ()
        if mime.startswith("image/") and any(Gio.content_type_equals(mime, t) for t in types):
            return [item("Rabisco::Similar", SIMILAR, file)]
        return []

    def get_background_items(self, folder: Nautilus.FileInfo) -> list[Nautilus.MenuItem]:
        if rabisco() is None or not folder.get_location().is_native():
            return []
        return [item("Rabisco::SketchHere", SKETCH, folder)]
