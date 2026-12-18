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

## Snippets from the command line

Agents can create, read, update and delete the user's snippets with the CLI. Each command
re-reads and writes `~/.config/texpander/snippets.json` at once, so it is safe while the manager
or the picker is open.

```sh
texpander list                                   # read: every snippet as JSON
texpander add [options] <keyword> <content> [name] [group]     # create
texpander update [options] <keyword> <content> [name] [group]  # update: replaces the snippet
texpander rm <keyword>                           # delete
```

Options for `add` and `update`: `--switch en|vi`, `--match strict|loose`,
`--case sensitive|insensitive`, `--html`. `update` replaces every field you can pass, so pass
all of them again, not only the one that changes. It keeps the creation time, use count and
the enabled state. `add` fails if the keyword exists, and `update` fails if it does not.
Quote the content in single quotes, so the shell does not touch `#{...}` variables. Ask
before deleting a snippet, because `rm` cannot be undone (`texpander backups` and `restore`
can bring an older file back).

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
