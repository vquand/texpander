# Agent notes

## Features

Features and their state are in the table under Features in [README.md](README.md). Each one
has an id in the OpenBoard project `TEX` (`openboard tasks TEX`). When you add, finish or change
a feature, update both.

## Build and test

```sh
cargo build
cargo test
```

Send build output to a file and read only the tail or the errors.

## Rules

- Texpander is triggered only two ways: typing a keyword by hand, or searching and picking in
  the picker. Pasting (Ctrl+V) never triggers it.
- Insert text with clipboard paste, never simulated typing: pasted text skips the input method,
  so ibus-bamboo (Vietnamese) cannot garble it.
- `texpander pick` prints the chosen snippet to stdout. The GNOME Shell side inserts it, because
  a Wayland app loses its clipboard offer when it exits.
- `gpui` is the `gpui-pre` fork pinned to the exact version `gpui-component` needs, with the
  matching `gpui-pre-platform`. Update all three together.
- `#{shell:...}` stays off by default, and its setting lives outside the snippet file, so no
  import or restore can switch it on.
