# texpander

A text expander for Linux (GNOME on Wayland), so you don't need to retype every common thing.

Inspired by [Beeftext](https://github.com/xmichelo/Beeftext), the open-source text expander for
Windows. Texpander brings the same idea to Linux.

## Status

Every planned feature is built: a picker that inserts into any app, variables (including keys,
delays and shell commands), rich text snippets, a snippet manager, Beeftext and espanso
importers, Vietnamese (ibus-bamboo) awareness, typed keywords that expand while you type English
or under ibus-bamboo (both opt-in), emoji shortcodes, backups and usage stats. Much of it has
only been tested in a GNOME Shell sandbox so far; see [Not yet tried on a real
desktop](#not-yet-tried-on-a-real-desktop).

## Features

Each feature has an id in the OpenBoard project `TEX` (`openboard tasks TEX`), which tracks the
same items. Done means built and tested on a real desktop or fully covered by tests; built means
it passes the tests and the GNOME Shell sandbox but has not been tried on a real desktop yet.

| Id | Feature | State |
| --- | --- | --- |
| TEX-5 | Snippet store: keyword, name, content, group, enabled, created, modified, last used, use count, in `~/.config/texpander/` | Done |
| TEX-6 | Spotlight-style picker: fuzzy search over keyword, name and content, most used first | Done |
| TEX-7 | Insert by clipboard paste through the GNOME Shell extension, clipboard put back after | Built |
| TEX-8 | Terminals paste with Ctrl+Shift+V, chosen by window class | Built |
| TEX-9 | Zalem wheel slice ([contrib/zalem/texpander.js](contrib/zalem/texpander.js)) | Built, still to copy into Zalem |
| TEX-10 | CLI: `pick`, `add`, `update`, `rm`, `list`, `manage`, `import`, `pick --json` | Done |
| TEX-11 | Variables: clipboard, date and time, cursor, input, combo | Done |
| TEX-12 | Snippet manager window | Done |
| TEX-13 | Beeftext import | Built, still to check with a real Beeftext export |
| TEX-14 | The picker shows the input source (`en` or `vi`) | Built |
| TEX-15 | Search that ignores the diacritics you leave out | Done |
| TEX-16 | Switch input source after inserting, per snippet | Built |
| TEX-17 | Typed keywords read from `/dev/input` (opt-in) | Built |
| TEX-18 | Pasted and injected input never expands; clicks, arrows and shortcuts reset a keyword | Built |
| TEX-19 | Strict or loose matching and case sensitivity, per snippet | Done |
| TEX-20 | Apps where typed keywords never expand | Built |
| TEX-21 | Typed keywords pause under a Vietnamese input source | Built |
| TEX-22 | Typed keywords under ibus-bamboo (opt-in) | Built |
| TEX-23 | More variables: shell, envVar, key, shortcut, delay, upper, lower, trim | Built |
| TEX-24 | Rich text snippets (HTML and plain text on the clipboard) | Built |
| TEX-25 | Emoji shortcodes such as `:smile:` (opt-in), with apps excluded | Built |
| TEX-26 | Automatic backups, backup, restore and export | Done |
| TEX-27 | Usage stats: last used, use count, sort by use | Done |
| TEX-28 | espanso import | Built, still to check with real espanso files |
| TEX-29 | Desktop launcher and icon: "Texpander" in the app search opens the manager | Built |
| TEX-30 | Manager window: title bar, system light or dark, Esc closes, New and Settings buttons, a settings pane for every setting | Built |

### Not yet tried on a real desktop

These pass the unit tests and the GNOME Shell sandbox (see [Test](#test)), which can't show
everything a real desktop does:

- **TEX-7, TEX-8**: pasting into real apps and terminals, and the clipboard coming back.
- **TEX-9**: the Zalem slice is tested in the sandbox shell, not yet inside Zalem.
- **TEX-13**: tested with a file written from Beeftext's format, not a real export.
- **TEX-14, TEX-16, TEX-21, TEX-22**: tested with the `vn` keyboard layout and `bamboo.py`, a
  Telex engine standing in for ibus-bamboo, not the real ibus-bamboo.
- **TEX-17, TEX-18, TEX-20**: the sandbox feeds key events through a FIFO, since it has no
  `/dev/input`; not yet tried with a real keyboard, mouse and touchpad.
- **TEX-23**: keys, shortcuts and delays tested in a GTK window in the sandbox only.
- **TEX-24**: tested with a GTK window that reads the HTML; real apps (LibreOffice, a browser,
  a mail client) not yet tried.
- **TEX-25**: tested in the sandbox with the FIFO keyboard.
- **TEX-28**: tested with small espanso files written for the tests.

### Design notes

Decisions made before and while building it:

- **Standalone app, not a Zalem module** (TEX-1). Texpander is its own program and GNOME Shell
  extension; Zalem only gets a wheel slice that asks the extension to open the picker.
- **Rust and GPUI** (TEX-2), with `gpui-pre` and `gpui-component`, as in Zalem.
- **Picker shortcut** (TEX-3): both its own key and the Zalem slice. The extension owns
  `<Super>semicolon` (gsettings `pick-shortcut`) and a D-Bus `Pick` method that the slice calls.
  This was an assumption made in PR #1 and kept since.
- **Insert by clipboard paste** (TEX-4): put the snippet on the clipboard, press Ctrl+V through
  GNOME Shell's virtual keyboard, put your clipboard back. Simulated typing was the fallback and
  is not used, because ibus-bamboo garbles typed text. Also assumed in PR #1: only clipboard text
  is put back, so an image on the clipboard is lost.
- **Typed keywords under ibus-bamboo** (TEX-22): option (a), matching the raw Telex keys, chosen
  over switching to an xkb layout for each expansion or wrapping Bamboo in an IBus engine.

## How it works

Texpander is triggered only two ways:

1. **Typing a keyword** in any app, such as `;sig`, which expands to its snippet. Off until you
   switch it on (see [Typed keywords](#typed-keywords)).
2. **The picker**: a Spotlight-style search box. Type to search, Enter to insert. It opens from
   its own shortcut (default Super+;) or from the [Zalem](https://github.com/vquand/gnome-zalem)
   wheel.

Pasting never triggers it. (Emoji shortcodes, when switched on, are typed too: see
[Emoji](#emoji).)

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

## Emoji

With `emoji-shortcodes` on (and typed keywords on, since it reads the same keyboard), a shortcode
such as `:smile:` becomes 😄 as soon as you type its closing colon. The names are
[GitHub's](https://github.com/github/gemoji) (`:+1:`, `:tada:`, `:heart:`, about 1,900 of them,
English names only). The opening colon must start a word, so `12:30:` and `http://x:` are left
alone, and an unknown name is left as typed.

```sh
gsettings --schemadir ~/.local/share/gnome-shell/extensions/texpander@vquand.github.io/schemas \
  set org.gnome.shell.extensions.texpander emoji-shortcodes true
```

It works while you type English, not under ibus-bamboo, and never in windows listed in
`emoji-excluded-wm-classes` (Slack, Discord and Element by default, which turn shortcodes into
emoji themselves) or in `auto-expand-excluded-wm-classes`.

## Rich text

Mark a snippet as HTML (the "Rich text" switch in the manager, or `texpander add --html`) and it
is inserted as formatted text where the app takes it (word processors, mail, browsers), and as
plain text elsewhere, such as a terminal:

```sh
texpander add --html ";thx" '<p>Thanks, <b>#{input:Name}</b>!</p>'
```

The clipboard then offers `text/html` and `text/plain` (the HTML with its tags taken out).
Variables give text, and their values are escaped in the HTML, so a clipboard holding `<b>`
inserts `<b>`, not bold.

GNOME Shell's extension API can't offer more than one type on the clipboard, so for a rich
snippet the extension runs `texpander clip-serve`, a small helper that holds the clipboard as an
X11 program through Xwayland, and GNOME passes it on to Wayland apps. It needs Xwayland (GNOME
starts it when an X11 app needs it, so it is usually there); without it, or if the helper doesn't
answer within 1.5 seconds, the snippet is pasted as plain text. The helper keeps at most 200 KiB
of each type and exits when your clipboard is put back, or after a minute at most.

## Backups and export

Before texpander saves the snippets, it copies the file as it was into
`~/.config/texpander/backups/` if the newest copy there is more than a day old, and keeps the
newest 10. Change both with `texpander settings backup-hours <n>` (0 turns automatic backups off)
and `backup-keep <n>`.

```sh
texpander backup                # back up now
texpander backups               # list them, oldest first
texpander restore <file>        # put a backup or an export back (the current file is backed up first)
texpander export snippets.json  # all snippets to a file; '-' for stdout
```

An export is the same JSON as the store, so `restore` takes either.

## Usage stats

Each insert counts a use and sets "last used". The picker ranks the most used first; the manager
can sort by keyword, by use count or by last use, and shows both for the selected snippet.

```sh
texpander stats                  # most used first
texpander stats --sort last      # most recently used first; also --sort keyword
```

## Importing

```sh
texpander import beeftext comboList.json
texpander import espanso ~/.config/espanso/match    # a file or a folder of .yml files
```

From espanso, each file's matches go into a group named after the file. Kept: `trigger` and
`triggers`, `replace`, `html` (as a rich snippet), `markdown` (as plain text), `form` (each
`[[field]]` becomes `#{input:field}`), `word: true` (strict, otherwise loose), `propagate_case`
(any case), `label` (the name), `$|$` (the cursor), and the variables `clipboard`, `date` (its
format turned into Qt style), `echo`, `match` (as `#{combo:…}`), `form` fields and `shell` (as
`#{shell:…}`, which runs only once you switch shell commands on). Regex triggers and image
matches are skipped, other variables are left as written, and the import lists both.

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
install -Dm644 contrib/texpander.desktop ~/.local/share/applications/texpander.desktop
install -Dm644 contrib/texpander.png ~/.local/share/icons/hicolor/256x256/apps/texpander.png
```

The desktop entry puts "Texpander" in the app search; it opens the snippet manager.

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
| `emoji-shortcodes` | `false` | Turn typed `:name:` into emoji (see [Emoji](#emoji)) |
| `emoji-excluded-wm-classes` | Slack, Discord, Element | Windows where shortcodes are left alone |

Texpander's own settings are in `~/.config/texpander/settings.json`, set with
`texpander settings`: `shell` (off), `backup-hours` (24) and `backup-keep` (10). They are kept
apart from the snippets, so an import or a restore can never change them.

For the Zalem wheel, copy [contrib/zalem/texpander.js](contrib/zalem/texpander.js) into Zalem as
its header says.

## Use

```sh
texpander add ";sig" "Best regards," "Signature" Work   # keyword, content, name, group
texpander add --switch vi ";xc" "Xin chào " "Hello"     # switch to Vietnamese after inserting
texpander add --match loose --case insensitive "omw" "on my way"  # expands at once, any case
texpander defaults --match strict --case sensitive      # what snippets use when they don't say
texpander update ";sig" "Kind regards," "Signature" Work  # replace it, keeping its use count
texpander rm ";sig"
texpander list                                          # the store as JSON
texpander manage                                        # the snippet manager window
texpander add --html ";thx" "<b>Thanks!</b>"           # rich text
texpander import beeftext comboList.json                # Beeftext combos and groups
texpander import espanso ~/.config/espanso/match        # espanso matches
texpander stats                                         # most used first
texpander settings shell on                             # let #{shell:...} run (see below)
texpander export snippets.json                          # see Backups and export
texpander pick                                          # the picker (also the default)
```

Snippets live in `$XDG_CONFIG_HOME/texpander/snippets.json` (usually `~/.config/texpander/`).

`pick` prints the expanded snippet to stdout and exits 0; `pick --json` prints
`{"text": ..., "cursor_back": n, "switch_to": "en" | "vi" | null}` for the extension, with
`"html"` for a rich snippet and `"steps"` when the snippet presses keys or waits. Esc or clicking away exits 1 with no output.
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
| `#{envVar:HOME}` | An environment variable (GNOME Shell's), empty when not set |
| `#{shell:git config user.name}` | What a command prints; off by default, see below |
| `#{key:Enter}`, `#{key:Tab:3}` | Presses a key, once or n times (at most 100) |
| `#{shortcut:Ctrl+Shift+k}` | Presses a key with Ctrl, Shift, Alt or Super |
| `#{delay:500}` | Waits that many milliseconds (at most 10 seconds each) |
| `#{upper:clipboard}`, `#{lower:…}`, `#{trim:…}` | Another variable's text in upper or lower case, or without surrounding spaces |

Key names: Enter, Tab, Esc, Space, Backspace, Delete, Insert, Home, End, PageUp, PageDown, Up,
Down, Left, Right, F1 to F24, and single letters and digits. `upper`, `lower` and `trim` take the
variable without its braces, as in `#{upper:envVar:USER}` or `#{trim:input:Name}`. A variable ends
at the first `}`, so variables don't nest.

With keys or delays, the snippet is inserted in steps: each run of text is pasted, then the keys
are pressed, in order. A snippet has at most 200 steps and 30 seconds of delays in all.
Inserting stops if you move to another window. `#{cursor}` is ignored when a key or delay comes
after it, since the keys may already have moved the cursor. `texpander pick` on its own (without
the extension) prints only the text.

An unknown variable is left as it is.

### Shell commands

`#{shell:cmd}` runs `cmd` with `sh -c` as you, every time the snippet is inserted, and inserts
what it prints. **It is off until you run `texpander settings shell on`**, and while off the
variable is left as written. The risk: any snippet with `#{shell:...}` can run any command on
your account. A snippet you import (from Beeftext, espanso or a backup someone sent you) can carry
one, and once shell commands are on it runs the next time you type or pick it. Read imported
snippets before you switch it on, and keep it off if you don't use it. The setting lives outside
the snippet file, so no import or restore turns it on. A command is stopped after 5 seconds, and
at most 1 MiB of its output is used.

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
`feed.py` writes keyboard events to, while the same keys are typed into the app. With Xwayland
installed it also checks that a rich snippet offers its HTML; without it, that check is skipped.

## License

See [LICENSE](LICENSE).
