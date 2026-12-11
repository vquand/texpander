# texpander

A text expander for Linux (GNOME on Wayland), so you don't need to retype every common thing.

Inspired by [Beeftext](https://github.com/xmichelo/Beeftext), the open-source text expander for
Windows. Texpander brings the same idea to Linux.

## Status

Early. The snippet store, the CLI and a first picker window exist. Inserting into apps,
auto-expansion and Vietnamese (ibus-bamboo) support come in phases: see [PLAN.md](PLAN.md).

## How it works

Texpander is triggered only two ways:

1. **Typing a keyword** in any app, such as `;sig`, which expands to its snippet (planned, phase 3).
2. **The picker**: a Spotlight-style search box. Type to search, Enter to insert. It will open
   from a global shortcut or the [Zalem](https://github.com/vquand/gnome-zalem) wheel.

Pasting never triggers it.

## Build

Rust + [GPUI](https://gpui.rs) (the `gpui-pre` fork, which `gpui-component` needs).

```sh
cargo build --release
```

## Use

```sh
texpander add ";sig" "Best regards," "Signature"   # add a snippet
texpander list                                     # print the store as JSON
texpander pick                                     # open the picker (also the default)
```

Snippets live in `$XDG_CONFIG_HOME/texpander/snippets.json` (usually `~/.config/texpander/`).

`pick` prints the chosen snippet's content to stdout and exits 0. Esc or clicking away exits 1
with no output. Inserting the text into the focused app is the caller's job (the GNOME Shell
side), because a Wayland app loses its clipboard offer when it exits.

## License

See [LICENSE](LICENSE).
