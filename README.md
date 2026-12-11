# texpander

A text expander for Linux (GNOME on Wayland), so you don't need to retype every common thing.

Inspired by [Beeftext](https://github.com/xmichelo/Beeftext), the open-source text expander for
Windows. Texpander brings the same idea to Linux.

## Status

Phases 1 and 2 of [PLAN.md](PLAN.md): a picker that inserts into any app, variables, a snippet
manager, a Beeftext importer, and Vietnamese (ibus-bamboo) awareness: the picker shows whether you
type English or Vietnamese, finds `địa chỉ` when you type `dia chi`, and a snippet can switch the
input source after it is inserted. Auto-expansion of typed keywords comes in later phases.

## How it works

Texpander is triggered only two ways:

1. **Typing a keyword** in any app, such as `;sig`, which expands to its snippet (planned, phase 3).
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
- **Search ignores diacritics you leave out**: `dia chi` finds `địa chỉ`, and `đ` matches `d`.
  Marks you do type still count, so `chó` does not find `chỏ`.
- **Switch after inserting**: a snippet can switch to English or Vietnamese once it is pasted,
  for example to start typing Vietnamese after an English greeting. Set it in the snippet
  manager ("After inserting") or with `texpander add --switch vi ...`. The extension switches to
  the first matching source in your GNOME input sources; with none, it leaves the source alone.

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

For the Zalem wheel, copy [contrib/zalem/texpander.js](contrib/zalem/texpander.js) into Zalem as
its header says.

## Use

```sh
texpander add ";sig" "Best regards," "Signature" Work   # keyword, content, name, group
texpander add --switch vi ";xc" "Xin chào " "Hello"     # switch to Vietnamese after inserting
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
python3-gi with GTK 4, and a Vulkan driver (mesa-vulkan-drivers gives a software one). The input
source checks use the `vn` keyboard layout in place of ibus-bamboo, which the test cannot run.

## License

See [LICENSE](LICENSE).
