# Plan

Work items for texpander. Each one mirrors an item in the OpenBoard project `TEX`
(id in brackets); keep both in step when an item changes.

Texpander is triggered only two ways: typing a keyword by hand, or searching and picking in the picker.
Pasting (Ctrl+V) never triggers it.

## Decisions

- [ ] **Zalem module or standalone app** (TEX-1). Option A: texpander as a Zalem module, reusing the Rust daemon, island UI and D-Bus emit/show bus. Option B: standalone app that only adds a wheel slice to Zalem. *Status: leaning: standalone app; Zalem gets a wheel slice that runs `texpander pick`.*
- [ ] **Language / stack** (TEX-2). Rust (same as Zalem) or something else. Depends on the Zalem-vs-standalone decision. *Status: decided: Rust + GPUI (gpui-pre + gpui-component).*
- [ ] **Picker global shortcut** (TEX-3). Own global key, or only the Zalem wheel slice and Zalem toggle.
- [ ] **Clipboard-based insertion OK?** (TEX-4). Insertion = put snippet on clipboard, send Ctrl+V via Clutter virtual input, restore user's clipboard. Fallback: simulated typing (breaks under Bamboo, English only).

## Phase 1: Spotlight picker (Bamboo-safe, insert by clipboard paste)

- [ ] **Snippet store** (TEX-5). Fields: keyword, name, content, group, enabled, created/modified/last-used, use count. JSON file in ~/.config/texpander/. *Status: base in place: `src/store.rs`.*
- [ ] **Spotlight-style snippet picker** (TEX-6). Centred popup, fuzzy search over keyword/name/content, Enter inserts, Esc cancels, most-used ranks first. Trigger 2 of 2 (other is typed keyword). *Status: base in place: `src/picker.rs`.*
- [ ] **Insert via clipboard paste** (TEX-7). Save clipboard, set snippet, close picker so focus returns, send Ctrl+V via shell-side Clutter virtual input (no uinput/root), restore clipboard. Pasting bypasses the IME so it is Bamboo-safe. User's own Ctrl+V never triggers texpander.
- [ ] **Terminal paste shortcut by wm_class** (TEX-8). Terminals need Ctrl+Shift+V. Read focused window wm_class from the shell extension and pick the paste chord.
- [ ] **Zalem wheel slice** (TEX-9). modules/texpander.js with static meta {id, title, icon} + activate() opening the picker (pattern: modules/meowphone.js). One line in MODULES in extension.js; keep Rust FACTORIES in step.
- [ ] **CLI: texpander pick / add / list** (TEX-10). Open picker from CLI or a GNOME custom shortcut; basic snippet management from terminal. *Status: base in place: `src/main.rs`.*
- [ ] **Basic variables** (TEX-11). #{clipboard}, #{date}, #{time}, #{dateTime:fmt}, #{cursor}, #{input:prompt}, #{combo:kw}.
- [ ] **Snippet manager window** (TEX-12). Add, edit, delete, search, groups enable/disable.
- [ ] **Import from Beeftext JSON** (TEX-13). Map Beeftext combos/groups to texpander store.

## Phase 2: Bamboo awareness

- [ ] **Detect active input source (en / Bamboo)** (TEX-14). Via shell extension InputSourceManager. Show en/vi in the picker.
- [ ] **Diacritic-insensitive search** (TEX-15). 'dia chi' finds 'địa chỉ'.
- [ ] **Per-snippet input source switch after insert** (TEX-16). Optional: switch to Bamboo or back to en after inserting.

## Phase 3: Auto-expand on typed keywords (English input only)

- [ ] **Typed-keyword capture (evdev)** (TEX-17). Read physical keys from /dev/input. Opt-in, needs input group or udev rule. Trigger 1 of 2.
- [ ] **Ignore pasted / synthetic input** (TEX-18). Pasted text never expands. Skip texpander's own virtual device. Reset keyword buffer on Ctrl+V, click, focus change, arrows, Enter.
- [ ] **Strict / loose matching + case sensitivity** (TEX-19). Strict: expand after delimiter. Loose: expand immediately. Per combo or default. Case-sensitive flag per combo.
- [ ] **Per-app exclusion list** (TEX-20). By wm_class from the shell extension.
- [ ] **Pause auto-expand while Bamboo active** (TEX-21). Phase 3 works on en only.

## Phase 4: Auto-expand while Bamboo is active

- [ ] **Auto-expand under Bamboo** (TEX-22). Pick after P3 real use: (a) match raw Telex keystrokes, (b) switch to xkb for delete+paste then back, (c) IBus engine wrapping Bamboo. Watch preedit state and backspace count.

## Later

- [ ] **Extra variables** (TEX-23). #{shell:cmd}, #{key:name}, #{shortcut:...}, #{delay:ms}, #{envVar:X}, upper/lower/trim.
- [ ] **Rich text snippets** (TEX-24). Offer text/html + text/plain on clipboard.
- [ ] **Emoji shortcodes** (TEX-25). :smile: -> emoji, with excluded apps list.
- [ ] **Auto-backup + export** (TEX-26). Periodic JSON backup, restore, export.
- [ ] **Usage stats** (TEX-27). Last used, use count, sort by usage.
- [ ] **Import from espanso** (TEX-28). YAML matches -> snippets.
