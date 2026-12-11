# Agent notes

## Plan

All work items are in [PLAN.md](PLAN.md), grouped by phase. Each one mirrors an item in the
OpenBoard project `TEX` (`openboard tasks TEX`). When you start, finish or change an item,
update both.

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
- Ibus-bamboo support comes in phases (see PLAN.md). Don't build later-phase features early.
