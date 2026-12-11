#!/usr/bin/env python3
"""Sandbox stand-in for ibus-bamboo: a small Telex IBus engine for run.sh. Test only.

The real ibus-bamboo is not packaged for this machine, so this engine reproduces what texpander
relies on, following ibus-bamboo's source (engine_preedit.go, engine_backspace.go):

- Letters build a word. Telex keys change it: dd -> đ; aa, ee, oo -> â, ê, ô; aw, ow, uw -> ă, ơ, ư;
  s f r x j put a tone on the vowel, z takes it off.
- A space, punctuation or a digit ends the word: the word and that key are committed together.
  A word that is not Vietnamese (here: one whose last consonants can't end a Vietnamese word) goes
  back to the keys typed, as ibus-bamboo's "auto restore" does.
- A non-letter typed with no word open is not handled: the app gets the key itself.
- Any other key (Shift or Ctrl pressed alone, arrows, Tab...) ends the word without a mark.
- BackSpace with a word open removes its last letter.

Two engines, like ibus-bamboo's input modes:
- "Bamboo" (pre-edit mode, ibus-bamboo's default): the open word is shown as underlined pre-edit
  text and committed when it ends.
- "Bamboo::Bs" (ibus-bamboo's surrounding-text mode): every key is committed at once, and a change
  to letters already shown deletes them first (delete-surrounding-text) and commits the new ones.

    bamboo.py --ibus   run as the engine (ibus-daemon starts it from the component file)
    bamboo.py --xml    print the component file
"""
import sys
import unicodedata

VOWELS = "aeiouy"
FINALS = {"", "c", "ch", "m", "n", "ng", "nh", "p", "t"}
TONES = {"s": "́", "f": "̀", "r": "̉", "x": "̃", "j": "̣"}
MARK_KEYS = {"a": ("a", "̂"), "e": ("e", "̂"), "o": ("o", "̂")}
HORN = {"a": "̆", "o": "̛", "u": "̛"}


class Word:
    """One Telex word: letters with their marks, and the keys typed in order."""

    def __init__(self):
        self.letters = []  # [{'base': 'a', 'upper': False, 'mark': '', 'tone': '', 'keys': [i, ...]}]
        self.keys = []  # (char, letter index or None)
        self.changed = False  # a Telex key changed a letter

    def empty(self):
        return not self.letters

    def _vowels(self):
        return [i for i, l in enumerate(self.letters) if l["base"] in VOWELS]

    def _tone_target(self):
        vs = self._vowels()
        if not vs:
            return None
        marked = [i for i in vs if self.letters[i]["mark"]]
        if marked:
            return marked[-1]
        # two vowels at the end of the word: the first; else the last vowel
        if len(vs) >= 2 and vs[-1] == len(self.letters) - 1 and vs[-2] == vs[-1] - 1:
            return vs[-2]
        return vs[-1]

    def add(self, ch):
        low = ch.lower()
        last = self.letters[-1] if self.letters else None
        target = None
        if low == "d" and last and last["base"] == "d" and not last["mark"]:
            last["mark"] = "stroke"
            target = len(self.letters) - 1
        elif low in MARK_KEYS and last and last["base"] == low and not last["mark"]:
            last["mark"] = MARK_KEYS[low][1]
            target = len(self.letters) - 1
        elif low == "w":
            for i in reversed(self._vowels()):
                if self.letters[i]["base"] in HORN and not self.letters[i]["mark"]:
                    self.letters[i]["mark"] = HORN[self.letters[i]["base"]]
                    target = i
                    break
        elif low in TONES:
            i = self._tone_target()
            if i is not None:
                self.letters[i]["tone"] = TONES[low]
                target = i
        elif low == "z":
            i = self._tone_target()
            if i is not None and self.letters[i]["tone"]:
                self.letters[i]["tone"] = ""
                target = i
        if target is None:
            self.letters.append({"base": low, "upper": ch != low, "mark": "", "tone": "", "keys": []})
            target = len(self.letters) - 1
        else:
            self.changed = True
        self.letters[target]["keys"].append(len(self.keys))
        self.keys.append(ch)

    def remove_last(self):
        if not self.letters:
            return
        gone = set(self.letters.pop()["keys"])
        kept = [k for i, k in enumerate(self.keys) if i not in gone]
        letters = Word()
        for k in kept:
            letters.add(k)
        self.__dict__.update(letters.__dict__)

    def valid(self):
        """Whether the word can be Vietnamese: a vowel, and a final consonant group that exists."""
        vs = self._vowels()
        if not vs:
            return any(l["mark"] == "stroke" for l in self.letters)  # "đ" alone, ibus-bamboo's dd free style
        tail = "".join(l["base"] for l in self.letters[vs[-1] + 1:])
        return tail in FINALS

    def render(self):
        if self.changed and not self.valid():
            return "".join(self.keys)  # auto restore
        out = ""
        for l in self.letters:
            if l["mark"] == "stroke":
                c = "đ"
            else:
                c = l["base"] + l["mark"] + l["tone"]
            c = unicodedata.normalize("NFC", c)
            out += c.upper() if l["upper"] else c
        return out


def is_letter(ch):
    return len(ch) == 1 and "a" <= ch.lower() <= "z"


def is_break(ch):
    return len(ch) == 1 and ch.isprintable() and not is_letter(ch)


def xml(path):
    engine = """    <engine>
      <name>{name}</name><longname>{name} (sandbox)</longname><description>texpander test</description>
      <language>vi</language><license>GPL</license><author>texpander</author>
      <layout>us</layout><rank>0</rank>
    </engine>"""
    return f"""<?xml version="1.0" encoding="utf-8"?>
<component>
  <name>org.freedesktop.IBus.bamboo</name>
  <description>texpander sandbox Telex engine</description>
  <exec>{sys.executable} {path} --ibus</exec>
  <version>1</version><author>texpander</author><license>GPL</license><homepage>-</homepage>
  <textdomain>-</textdomain>
  <engines>
{engine.format(name="Bamboo")}
{engine.format(name="Bamboo::Bs")}
  </engines>
</component>
"""


def main():
    if sys.argv[1:] == ["--xml"]:
        print(xml(__file__))
        return

    import gi

    gi.require_version("IBus", "1.0")
    from gi.repository import GLib, GObject, IBus

    MODS = IBus.ModifierType.CONTROL_MASK | IBus.ModifierType.MOD1_MASK | IBus.ModifierType.SUPER_MASK

    class Base(IBus.Engine):
        def __init__(self):
            super().__init__()
            self.word = Word()

        def text(self, s):
            return IBus.Text.new_from_string(s)

        def do_reset(self):
            self.word = Word()
            self.done()

        def do_focus_out(self):
            self.do_reset()

        def done(self):
            pass

        def do_process_key_event(self, keyval, keycode, state):
            if state & IBus.ModifierType.RELEASE_MASK:
                return False
            ch = IBus.keyval_to_unicode(keyval)  # a str in PyGObject; "\0" for no character
            ch = "" if not ch or ch == "\0" else ch
            if keyval == IBus.KEY_BackSpace:
                if self.word.empty():
                    return False
                return self.backspace()
            if state & MODS or not ch or not ch.isprintable():
                # Shift, Caps Lock and Ctrl pressed alone end the word too, as in ibus-bamboo.
                if not self.word.empty():
                    self.end("")
                return False
            if is_letter(ch):
                self.letter(ch)
                return True
            if self.word.empty():
                return False  # the app types it
            self.end(ch)
            return True

    class Preedit(Base):
        __gtype_name__ = "TexpanderSandboxBambooPreedit"

        def show(self):
            s = self.word.render()
            if s:
                self.update_preedit_text_with_mode(self.text(s), len(s), True, IBus.PreeditFocusMode.COMMIT)
            else:
                self.hide_preedit_text()

        def done(self):
            self.hide_preedit_text()

        def letter(self, ch):
            self.word.add(ch)
            self.show()

        def backspace(self):
            self.word.remove_last()
            self.show()
            return True

        def end(self, key):
            s = self.word.render() + key
            self.hide_preedit_text()
            self.commit_text(self.text(s))
            self.word = Word()

    class Bs(Base):
        __gtype_name__ = "TexpanderSandboxBambooBs"

        def replace(self, old, new):
            same = 0
            while same < min(len(old), len(new)) and old[same] == new[same]:
                same += 1
            if len(old) > same:
                n = len(old) - same
                self.delete_surrounding_text(-n, n)
            if new[same:]:
                self.commit_text(self.text(new[same:]))

        def letter(self, ch):
            old = self.word.render()
            self.word.add(ch)
            self.replace(old, self.word.render())

        def backspace(self):
            self.word.remove_last()
            return False  # the app deletes the last character

        def end(self, key):
            self.replace(self.word.render(), self.word.render() + key)
            self.word = Word()

    IBus.init()
    bus = IBus.Bus()
    if not bus.is_connected():
        raise SystemExit("bamboo.py: no ibus")
    bus.connect("disconnected", lambda *_: loop.quit())
    factory = IBus.Factory.new(bus.get_connection())
    factory.add_engine("Bamboo", GObject.type_from_name("TexpanderSandboxBambooPreedit"))
    factory.add_engine("Bamboo::Bs", GObject.type_from_name("TexpanderSandboxBambooBs"))
    bus.request_name("org.freedesktop.IBus.bamboo", 0)
    loop = GLib.MainLoop()
    loop.run()


if __name__ == "__main__":
    main()
