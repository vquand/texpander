# texpander

A text expander for Linux (GNOME on Wayland), so you don't need to retype every common thing.

Inspired by [Beeftext](https://github.com/xmichelo/Beeftext), the open-source text expander for
Windows. Texpander brings the same idea to Linux.

## Status

Phases 1 to 4 of [PLAN.md](PLAN.md): a picker that inserts into any app, variables, a snippet
manager, a Beeftext importer, Vietnamese (ibus-bamboo) awareness (the picker shows whether you
type English or Vietnamese, finds `địa chỉ` when you type `dia chi`, and a snippet can switch the
input source after it is inserted), and typed keywords that expand while you type English
(opt-in), and also under ibus-bamboo (opt-in again, not yet tried with the real ibus-bamboo).

## How it works

Texpander is triggered only two ways:

1. **Typing a keyword** in any app, such as `;sig`, which expands to its snippet. Off until you
   switch it on (see [Typed keywords](#typed-keywords)).
2. **The picker**: a Spotlight-style search box. Type to search, Enter to insert. It opens from
   its own shortcut (default Super+;) or from the [Zalem](https://github.com/vquand/gnome-zalem)
   wheel.

Pasting never triggers it.

Text goes in by clipboard paste, never by simulated typing, so an input method such as
ibus-bamboo cannot garble it. The GNOME Shell extension saves your clipboard, puts the snippet on
it, presses Ctrl+V (Ctrl+Shift+V in terminals), and puts your clipboard text back. Only text is
put back: an image on the clipboard is lost when you insert a snippet.

## Vietnamese input

- **The picker shows your input source**: `en` or `vi` beside the search box, and it follows a
  switch made while the picker is open. The extension writes the active source to
  `$XDG_RUNTIME_DIR/texpander/input-source` and the picker reads it. A source counts as `vi`
  when it is ibus-bamboo, ibus-unikey, an m17n Vietnamese engine or the `vn` keyboard layout,
  and as `en` for the us, gb, au, nz, ie and za layouts. Any other source shows its short name.
- **Search ignores diacritics you leave out**: `dia chi` finds `địa chỉ`, and `d` finds `đ`.
  Marks you do type still count, so `chó` does not find `chỏ`.
- **Switch after inserting**: a snippet can switch to English or Vietnamese once it is pasted,
  for example to start typing Vietnamese after an English greeting. Set it in the snippet
  manager ("After inserting") or with `texpander add --switch vi ...`. The extension switches to
  the first matching source in your GNOME input sources; with none, it leaves the source alone.

## Typed keywords

Type a snippet's keyword, such as `;sig`, and texpander erases it and pastes the snippet. It is off
by default, because it has to read your keyboard.

- **Strict** (the default): the keyword expands when you type a space or a punctuation mark after
  it, and only as a whole word: `;sig ` expands, `x;sig ` does not. The space or mark stays after
  the snippet.
- **Loose**: the keyword expands as soon as its last character is typed, even inside a word.
- **Case**: by default a keyword must be typed in its own case; a snippet can match any case.

Set both per snippet in the manager ("Typed keyword", "Case") or with `texpander add --match
loose --case insensitive ...`; change the defaults with `texpander defaults --match loose` or
`--case insensitive`. A snippet with `#{input:…}` opens the picker to ask, and the keyword is
erased once you answer.

It works while your input source is English (a US keyboard layout), and under ibus-bamboo if you
switch that on (see [Under Bamboo](#under-bamboo)); it pauses while any other source is active.
It never runs in a shell dialog (such as a password
prompt), on the lock screen or in the overview, and never in windows listed in
`auto-expand-excluded-wm-classes` (password managers by default). Pasted text never expands, and a
paste, click, held-down key, arrow key, Enter, Tab, Esc or any Ctrl, Alt or Super shortcut in the
middle of a keyword stops it expanding. Keywords must be typeable on a US keyboard. Pause for a
moment after a keyword: a key typed while it is being erased (a few hundredths of a second) can be
erased in its place.

### Switching it on

The extension runs `texpander watch`, which reads key presses from the keyboards, mice and
touchpads in `/dev/input` (it does not grab them, so every key still reaches your apps). What you
type stays in its memory, the last 64 characters at most; it is never logged or saved. Programs
that inject keys (such as ydotool) are ignored; Bluetooth keyboards count.

Reading `/dev/input` needs permission, which texpander does not set up for you. Either way, every
program you run as yourself can then read your keyboard, which is what a typed-keyword expander
needs. Pick one:

- **The input group**: `sudo usermod -aG input "$USER"`.
- **A udev rule** that gives the logged-in user access to keyboards, mice and touchpads only.
  Put this in `/etc/udev/rules.d/70-texpander.rules` (the number must be below 73), then run
  `sudo udevadm control --reload && sudo udevadm trigger`:

  ```
  SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_KEYBOARD}=="1", TAG+="uaccess"
  SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_MOUSE}=="1", TAG+="uaccess"
  SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_TOUCHPAD}=="1", TAG+="uaccess"
  ```

Log out and back in, then switch it on:

```sh
gsettings --schemadir ~/.local/share/gnome-shell/extensions/texpander@vquand.github.io/schemas \
  set org.gnome.shell.extensions.texpander auto-expand true
```

If texpander can't read the keyboard, GNOME shows a notification. If mice and touchpads can't be
read, clicks can't stop a keyword from expanding.

### Under Bamboo

With `auto-expand-vietnamese` also on, typed keywords expand while ibus-bamboo is the input
source:

```sh
gsettings --schemadir ~/.local/share/gnome-shell/extensions/texpander@vquand.github.io/schemas \
  set org.gnome.shell.extensions.texpander auto-expand-vietnamese true
```

Keywords are matched on the keys you press, before Bamboo changes them, so type them with their
Telex spelling: `omw` matches even though Bamboo shows `ơm`, and a keyword written `;đ` never
matches (write `;dd`). The extension follows the text Bamboo sends to the app to know how much to
erase, and when a word is still being composed (underlined), it ends it with a Shift tap first.
It works without switching the input source. When it can't match Bamboo's text to the keyword it
leaves the keyword as typed and logs a warning (without what you typed). That happens when:

- a loose keyword starts inside a longer word (`tomw`: Bamboo composes `tơm` as one word);
- a keyword's word was fixed with Backspace after Bamboo had committed part of it, or Bamboo
  replaced text in a way the extension does not follow;
- you press another key before the keyword is erased (Bamboo can take up to half a second to
  catch up), so that key is never erased in the keyword's place.

Only ibus-bamboo is followed (Telex; other Vietnamese input methods still pause it). If you
switch input sources with a Shift-only shortcut, the Shift tap could switch it; GNOME's default is
Super+Space.

## Build

Rust + [GPUI](https://gpui.rs) (the `gpui-pre` fork, which `gpui-component` needs). The GPUI
crates need a recent stable Rust: 1.97 is too old, 1.100 works (`rustup update stable`).

On Debian or Ubuntu, GPUI also needs:

```sh
sudo apt install pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-xcb-dev libxcb1-dev libfontconfig1-dev libfreetype-dev libvulkan-dev
cargo build --release
```

## Install

```sh
install -Dm755 target/release/texpander ~/.local/bin/texpander
cp -r gnome-extension/texpander@vquand.github.io ~/.local/share/gnome-shell/extensions/
glib-compile-schemas ~/.local/share/gnome-shell/extensions/texpander@vquand.github.io/schemas
```

Log out and back in (Wayland can't reload GNOME Shell), then
`gnome-extensions enable texpander@vquand.github.io`. The extension needs GNOME Shell 45 or newer.
If the shortcut does nothing, GNOME Shell may not have `~/.local/bin` on its PATH: set
`texpander-path` to the full path of the binary.

Settings, with `gsettings --schemadir ~/.local/share/gnome-shell/extensions/texpander@vquand.github.io/schemas`:

| Key | Default | What it does |
| --- | --- | --- |
| `pick-shortcut` | `['<Super>semicolon']` | Opens the picker |
| `texpander-path` | `'texpander'` | The binary to run, a name on PATH or a full path |
| `terminal-wm-classes` | common terminals | Windows that paste with Ctrl+Shift+V |
| `paste-delay-ms` | `60` | Wait after focus comes back, before pasting |
| `cursor-delay-ms` | `150` | Wait after pasting, before moving to `#{cursor}` |
| `restore-delay-ms` | `400` | Wait before your clipboard is put back |
| `auto-expand` | `false` | Expand typed keywords (see [Typed keywords](#typed-keywords)) |
| `auto-expand-vietnamese` | `false` | Also expand typed keywords under ibus-bamboo (see [Under Bamboo](#under-bamboo)) |
| `auto-expand-excluded-wm-classes` | password managers | Windows where typed keywords never expand |

For the Zalem wheel, copy [contrib/zalem/texpander.js](contrib/zalem/texpander.js) into Zalem as
its header says.

## Use

```sh
texpander add ";sig" "Best regards," "Signature" Work   # keyword, content, name, group
texpander add --switch vi ";xc" "Xin chào " "Hello"     # switch to Vietnamese after inserting
texpander add --match loose --case insensitive "omw" "on my way"  # expands at once, any case
texpander defaults --match strict --case sensitive      # what snippets use when they don't say
texpander rm ";sig"
texpander list                                          # the store as JSON
texpander manage                                        # the snippet manager window
texpander import beeftext comboList.json                # Beeftext combos and groups
texpander pick                                          # the picker (also the default)
```

Snippets live in `$XDG_CONFIG_HOME/texpander/snippets.json` (usually `~/.config/texpander/`).

`pick` prints the expanded snippet to stdout and exits 0; `pick --json` prints
`{"text": ..., "cursor_back": n, "switch_to": "en" | "vi" | null}` for the extension. Esc or clicking away exits 1 with no output.
Inserting the text is the GNOME Shell side's job, because a Wayland app loses its clipboard offer
when it exits.

## Variables

| Variable | Gives |
| --- | --- |
| `#{clipboard}` | The clipboard text from before the pick |
| `#{date}`, `#{time}`, `#{dateTime}` | `2026-03-07`, `14:05:09`, `2026-03-07 14:05:09` |
| `#{dateTime:dd/MM/yyyy h:mm ap}` | A custom format, Qt style as in Beeftext |
| `#{cursor}` | Where the cursor ends up after inserting |
| `#{input:Who}` | Asks "Who" in the picker and inserts the answer |
| `#{combo:;sig}` | Another snippet's text |

An unknown variable is left as it is.

## Test

```sh
cargo test
node --test gnome-extension/test/*.test.mjs
gnome-extension/test/sandbox/run.sh    # end to end, in a GNOME Shell of its own
```

`run.sh` starts GNOME Shell on its own D-Bus session, home folder and Wayland display, so it never
touches your desktop: nested in a private Xvfb display when Xvfb is installed (some machines map no
windows in a headless shell), otherwise `gnome-shell --headless`. It needs gnome-shell 45+,
python3-gi with GTK 4, ibus, and a Vulkan driver (mesa-vulkan-drivers gives a software one).
ibus-bamboo is not packaged there, so `bamboo.py`, a small Telex IBus engine written after
ibus-bamboo's source, stands in for it (its pre-edit and surrounding-text modes), and the picker's
input source checks use the `vn` keyboard layout.
For typed keywords it does not read `/dev/input`: `texpander watch --device` reads a FIFO that
`feed.py` writes keyboard events to, while the same keys are typed into the app.

## License

See [LICENSE](LICENSE).
