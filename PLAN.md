# Plan

Work items for texpander. Each one mirrors an item in the OpenBoard project `TEX`
(id in brackets); keep both in step when an item changes.

Texpander is triggered only two ways: typing a keyword by hand, or searching and picking in the picker.
Pasting (Ctrl+V) never triggers it.

## Decisions

- [ ] **Zalem module or standalone app** (TEX-1). Option A: texpander as a Zalem module, reusing the Rust daemon, island UI and D-Bus emit/show bus. Option B: standalone app that only adds a wheel slice to Zalem. *Status: leaning: standalone app; Zalem gets a wheel slice that runs `texpander pick`.*
- [ ] **Language / stack** (TEX-2). Rust (same as Zalem) or something else. Depends on the Zalem-vs-standalone decision. *Status: decided: Rust + GPUI (gpui-pre + gpui-component).*
- [ ] **Picker global shortcut** (TEX-3). Own global key, or only the Zalem wheel slice and Zalem toggle. *Status: assumed in PR #1: both. The extension owns `<Super>semicolon` (gsettings `pick-shortcut`) and a D-Bus `Pick` method the Zalem slice calls.*
- [ ] **Clipboard-based insertion OK?** (TEX-4). Insertion = put snippet on clipboard, send Ctrl+V via Clutter virtual input, restore user's clipboard. Fallback: simulated typing (breaks under Bamboo, English only). *Status: assumed yes in PR #1. Only clipboard text is restored; an image on the clipboard is lost.*

## Phase 1: Spotlight picker (Bamboo-safe, insert by clipboard paste)

- [x] **Snippet store** (TEX-5). Fields: keyword, name, content, group, enabled, created/modified/last-used, use count. JSON file in ~/.config/texpander/. *Status: done: `src/store.rs`.*
- [x] **Spotlight-style snippet picker** (TEX-6). Centred popup, fuzzy search over keyword/name/content, Enter inserts, Esc cancels, most-used ranks first. Trigger 2 of 2 (other is typed keyword). *Status: done: `src/picker.rs`, `src/search.rs`.*
- [ ] **Insert via clipboard paste** (TEX-7). Save clipboard, set snippet, close picker so focus returns, send Ctrl+V via shell-side Clutter virtual input (no uinput/root), restore clipboard. Pasting bypasses the IME so it is Bamboo-safe. User's own Ctrl+V never triggers texpander. *Status: built in `gnome-extension/`; passes the headless GNOME Shell test (`gnome-extension/test/sandbox/run.sh`); not yet tried on a real desktop.*
- [ ] **Terminal paste shortcut by wm_class** (TEX-8). Terminals need Ctrl+Shift+V. Read focused window wm_class from the shell extension and pick the paste chord. *Status: built (gsettings `terminal-wm-classes`); passes the headless test; not yet tried with real terminals.*
- [ ] **Zalem wheel slice** (TEX-9). modules/texpander.js with static meta {id, title, icon} + activate() opening the picker (pattern: modules/meowphone.js). One line in MODULES in extension.js; keep Rust FACTORIES in step. *Status: slice in `contrib/zalem/texpander.js`, tested in the headless shell; still to copy into the Zalem repo.*
- [x] **CLI: texpander pick / add / list** (TEX-10). Open picker from CLI or a GNOME custom shortcut; basic snippet management from terminal. *Status: done: `src/main.rs` (also `rm`, `manage`, `import beeftext`, `pick --json`).*
- [x] **Basic variables** (TEX-11). #{clipboard}, #{date}, #{time}, #{dateTime:fmt}, #{cursor}, #{input:prompt}, #{combo:kw}. *Status: done: `src/vars.rs`.*
- [x] **Snippet manager window** (TEX-12). Add, edit, delete, search, groups enable/disable. *Status: done: `src/manager.rs`, `texpander manage`.*
- [ ] **Import from Beeftext JSON** (TEX-13). Map Beeftext combos/groups to texpander store. *Status: built: `src/beeftext.rs`, `texpander import beeftext`; still to check against a real Beeftext export.*

## Phase 2: Bamboo awareness

- [ ] **Detect active input source (en / Bamboo)** (TEX-14). Via shell extension InputSourceManager. Show en/vi in the picker. *Status: built: the extension writes the source to `$XDG_RUNTIME_DIR/texpander/input-source`, the picker shows it beside the search box (`gnome-extension/texpander@vquand.github.io/inputsource.js`, `src/input_source.rs`). Passes the sandbox test with the `vn` xkb layout standing in for Bamboo; not yet tried with real ibus-bamboo.*
- [x] **Diacritic-insensitive search** (TEX-15). 'dia chi' finds 'địa chỉ'. *Status: done: `src/search.rs`, picker and manager. Marks you leave out are ignored, marks you type must match ('chó' does not find 'chỏ').*
- [ ] **Per-snippet input source switch after insert** (TEX-16). Optional: switch to Bamboo or back to en after inserting. *Status: built: `switch_to` on a snippet, set in the manager or with `add --switch en|vi`; the extension switches after the paste. Passes the sandbox test with the `vn` xkb layout; not yet tried with real ibus-bamboo.*

## Phase 3: Auto-expand on typed keywords (English input only)

- [ ] **Typed-keyword capture (evdev)** (TEX-17). Read physical keys from /dev/input. Opt-in, needs input group or udev rule. Trigger 1 of 2. *Status: built: `texpander watch` (`src/watch.rs`, `src/evdev.rs`), started by the extension when its `auto-expand` setting is on (off by default); typed keys stay in memory, at most 64 characters, never logged. US layout only. Passes the sandbox test, which feeds evdev events through a FIFO (`--device`) because the container has no /dev/input or uinput; not yet tried with a real keyboard.*
- [ ] **Ignore pasted / synthetic input** (TEX-18). Pasted text never expands. Skip texpander's own virtual device. Reset keyword buffer on Ctrl+V, click, focus change, arrows, Enter. *Status: built: virtual input devices (uinput, bus 0006) are never read, and texpander's own keys go through the shell's virtual keyboard, which is not an input device; Ctrl/Alt/Super chords, Shift+Insert, clicks and taps, focus moves, arrows, Enter, Tab and Esc reset. Unit tests plus the sandbox; not yet tried on a real desktop.*
- [x] **Strict / loose matching + case sensitivity** (TEX-19). Strict: expand after delimiter. Loose: expand immediately. Per combo or default. Case-sensitive flag per combo. *Status: done: `src/typed.rs`; per snippet in the manager or `add --match/--case`, defaults with `texpander defaults` (strict, case-sensitive); kept from Beeftext imports.*
- [ ] **Per-app exclusion list** (TEX-20). By wm_class from the shell extension. *Status: built: gsettings `auto-expand-excluded-wm-classes`, default KeePassXC, 1Password, Bitwarden. Passes the sandbox test; not yet tried on a real desktop.*
- [ ] **Pause auto-expand while Bamboo active** (TEX-21). Phase 3 works on en only. *Status: built: auto-expand runs only while the input source is English, and never in shell dialogs, the lock screen or the overview. Since phase 4 it also runs under ibus-bamboo when `auto-expand-vietnamese` is on (TEX-22); off by default, so the pause stays. Passes the sandbox test with the `vn` xkb layout and the `bamboo.py` stand-in; not yet tried with real ibus-bamboo.*

## Phase 4: Auto-expand while Bamboo is active

- [ ] **Auto-expand under Bamboo** (TEX-22). Pick after P3 real use: (a) match raw Telex keystrokes, (b) switch to xkb for delete+paste then back, (c) IBus engine wrapping Bamboo. Watch preedit state and backspace count. *Status: (a) chosen (Do, 2026-12-11): built: the watcher matches the raw keys and tells which of the keyword's keys went through Bamboo (`src/bamboo.rs`); the extension follows what Bamboo commits and pre-edits to count what to erase, ends an open word with a Shift tap, and leaves the keyword as typed when it can't match (`gnome-extension/texpander@vquand.github.io/bamboo.js`). Opt-in: gsettings `auto-expand-vietnamese`, off by default; off keeps the TEX-21 pause. Passes the sandbox test with `bamboo.py`, a Telex IBus engine standing in for ibus-bamboo (pre-edit and surrounding-text modes); not yet tried with real ibus-bamboo.*

## Later

- [ ] **Extra variables** (TEX-23). #{shell:cmd}, #{key:name}, #{shortcut:...}, #{delay:ms}, #{envVar:X}, upper/lower/trim.
- [ ] **Rich text snippets** (TEX-24). Offer text/html + text/plain on clipboard.
- [ ] **Emoji shortcodes** (TEX-25). :smile: -> emoji, with excluded apps list.
- [ ] **Auto-backup + export** (TEX-26). Periodic JSON backup, restore, export.
- [ ] **Usage stats** (TEX-27). Last used, use count, sort by usage.
- [ ] **Import from espanso** (TEX-28). YAML matches -> snippets.
