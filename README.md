# texpander

A text expander for Linux (GNOME on Wayland), so you don't need to retype every common thing.

Inspired by [Beeftext](https://github.com/xmichelo/Beeftext), the open-source text expander for
Windows. Texpander brings the same idea to Linux.

## Status

Phase 1 of [PLAN.md](PLAN.md): a picker that inserts into any app, variables, a snippet manager
and a Beeftext importer. Auto-expansion of typed keywords and Vietnamese (ibus-bamboo) awareness
come in later phases.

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
texpander rm ";sig"
texpander list                                          # the store as JSON
texpander manage                                        # the snippet manager window
texpander import beeftext comboList.json                # Beeftext combos and groups
texpander pick                                          # the picker (also the default)
```

Snippets live in `$XDG_CONFIG_HOME/texpander/snippets.json` (usually `~/.config/texpander/`).

`pick` prints the expanded snippet to stdout and exits 0; `pick --json` prints
`{"text": ..., "cursor_back": n}` for the extension. Esc or clicking away exits 1 with no output.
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
gnome-extension/test/sandbox/run.sh    # end to end, in a headless GNOME Shell
```

`run.sh` starts `gnome-shell --headless` on its own D-Bus session, home folder and Wayland display,
so it never touches your desktop. It needs gnome-shell 45+, python3-gi with GTK 4, and a Vulkan
driver (mesa-vulkan-drivers gives a software one).

## License

See [LICENSE](LICENSE).
