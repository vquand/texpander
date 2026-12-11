#!/usr/bin/env python3
"""Sandbox target window: one text entry. Writes its text, cursor position, the key chords it
receives and, for each paste chord, the clipboard's types and HTML (TEX-24) to the file given as
argv[2], so run.sh can check what texpander inserted.
argv[1] is the application id, which becomes the window's wm_class."""
import json
import sys

import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

app_id, out = sys.argv[1], sys.argv[2]
chords = []
pastes = []


def dump(entry):
    with open(out, "w") as f:
        json.dump(
            {"text": entry.get_text(), "cursor": entry.get_position(), "chords": chords, "pastes": pastes},
            f,
            ensure_ascii=False,
        )


def record_paste(entry):
    """What the clipboard offers as the paste chord is pressed, and its HTML if it has some."""
    clip = entry.get_clipboard()
    paste = {"types": list(clip.get_formats().get_mime_types() or [])}
    pastes.append(paste)
    if "text/html" not in paste["types"]:
        return

    def got(c, res):
        try:
            stream, _mime = c.read_finish(res)
            paste["html"] = stream.read_bytes(1 << 20, None).get_data().decode()
        except GLib.Error as e:
            paste["html"] = f"error: {e.message}"
        dump(entry)

    # Read after the entry's own paste: two reads at once can hold each other up in GNOME's
    # Xwayland clipboard bridge.
    def read():
        clip.read_async(["text/html"], GLib.PRIORITY_DEFAULT, None, got)
        return GLib.SOURCE_REMOVE

    GLib.timeout_add(150, read)


def on_key(_ctl, keyval, _code, state, entry):
    mods = [n for n, m in (("ctrl", Gdk.ModifierType.CONTROL_MASK), ("shift", Gdk.ModifierType.SHIFT_MASK)) if state & m]
    chords.append("+".join(mods + [Gdk.keyval_name(keyval)]))
    if "ctrl" in mods and Gdk.keyval_name(keyval) in ("v", "V"):
        record_paste(entry)
    dump(entry)
    return False


def activate(app):
    win = Gtk.ApplicationWindow(application=app, title="texpander target")
    entry = Gtk.Entry()
    entry.connect("changed", dump)
    entry.connect("notify::cursor-position", lambda e, _p: dump(e))
    keys = Gtk.EventControllerKey()
    keys.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    keys.connect("key-pressed", on_key, entry)
    win.add_controller(keys)
    win.set_child(entry)
    win.present()
    dump(entry)


app = Gtk.Application(application_id=app_id)
app.connect("activate", activate)
app.run([])
