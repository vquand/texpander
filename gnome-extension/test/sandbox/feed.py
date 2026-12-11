#!/usr/bin/env python3
"""Sandbox stand-in for a physical keyboard: writes Linux input events (struct input_event, as
/dev/input/eventN gives them) to stdout, for `texpander watch --device <fifo>`.

    feed.py text ';sig '          type text on a US layout (Shift held for capitals and symbols)
    feed.py keys Control_L+v Left  press chords, named like Clutter keys
    feed.py click                  press and release the left mouse button
"""
import struct
import sys

EV_SYN, EV_KEY = 0, 1
LEFTSHIFT = 42
ROWS = [
    (2, "1234567890-=", "!@#$%^&*()_+"),
    (16, "qwertyuiop[]", "QWERTYUIOP{}"),
    (30, "asdfghjkl;'`", 'ASDFGHJKL:"~'),
    (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
]
NAMED = {
    "Control_L": 29, "Shift_L": 42, "Alt_L": 56, "Super_L": 125, "Return": 28, "Tab": 15,
    "Escape": 1, "BackSpace": 14, "Left": 105, "Right": 106, "Up": 103, "Down": 108, "space": 57,
    "Home": 102, "End": 107, "Delete": 111,
}


def key_of(ch):
    if ch == " ":
        return 57, False
    for first, plain, shifted in ROWS:
        if ch in plain:
            return first + plain.index(ch), False
        if ch in shifted:
            return first + shifted.index(ch), True
    raise SystemExit(f"feed.py: no US key for {ch!r}")


def event(kind, code, value):
    return struct.pack("@llHHi", 0, 0, kind, code, value)


def press(codes):
    out = b""
    for c in codes:
        out += event(EV_KEY, c, 1) + event(EV_SYN, 0, 0)
    for c in reversed(codes):
        out += event(EV_KEY, c, 0) + event(EV_SYN, 0, 0)
    return out


def main():
    mode, args = sys.argv[1], sys.argv[2:]
    out = b""
    if mode == "text":
        for ch in "".join(args):
            code, shift = key_of(ch)
            out += press([LEFTSHIFT, code] if shift else [code])
    elif mode == "keys":
        for chord in args:
            out += press([NAMED[n] if n in NAMED else key_of(n)[0] for n in chord.split("+")])
    elif mode == "click":
        out += press([0x110])
    else:
        raise SystemExit(__doc__)
    sys.stdout.buffer.write(out)
    sys.stdout.buffer.flush()


main()
