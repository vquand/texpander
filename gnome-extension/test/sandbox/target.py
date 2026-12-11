#!/usr/bin/env python3
"""Sandbox target window: one text entry. Writes its text, cursor position and the key chords it
receives to the file given as argv[2], so run.sh can check what texpander inserted.
argv[1] is the application id, which becomes the window's wm_class."""
import json
import sys

import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

app_id, out = sys.argv[1], sys.argv[2]
chords = []


def dump(entry):
    with open(out, "w") as f:
        json.dump({"text": entry.get_text(), "cursor": entry.get_position(), "chords": chords}, f, ensure_ascii=False)


def on_key(_ctl, keyval, _code, state, entry):
    mods = [n for n, m in (("ctrl", Gdk.ModifierType.CONTROL_MASK), ("shift", Gdk.ModifierType.SHIFT_MASK)) if state & m]
    chords.append("+".join(mods + [Gdk.keyval_name(keyval)]))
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
