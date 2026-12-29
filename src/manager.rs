//! Snippet manager window (TEX-12): search the snippets, add, edit and delete them, and switch
//! groups on and off. The list can be sorted by keyword, by use count or by last use (TEX-27).
//! Every change re-reads the store file first and writes it at once, so a use counted by the
//! picker in the meantime is never lost.

use crate::search;
use crate::settings::{self, Settings};
use crate::store::{Lang, Matching, Snippet, Store};
use crate::{gsettings, store};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, KeyBinding, Render, SharedString, Window, WindowBounds, WindowOptions,
    actions, div, prelude::*, px, size,
};
use gpui_component::{
    ActiveTheme, Icon, IconName, Root, Theme, TitleBar,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    radio::{Radio, RadioGroup},
    switch::Switch,
};
use std::process::ExitCode;

actions!(manager, [Close]);
const CONTEXT: &str = "Manager";

/// How the list is sorted (TEX-27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Keyword,
    /// Most used first.
    Uses,
    /// Most recently used first.
    Last,
}

const SORT_CHOICES: [Sort; 3] = [Sort::Keyword, Sort::Uses, Sort::Last];

/// Indices of the snippets whose keyword, name, group or content contains every query word, case
/// and diacritics folded as in the picker, sorted by `sort`. Disabled snippets are listed too:
/// this is where they are switched back on.
pub fn filter(query: &str, store: &Store, sort: Sort) -> Vec<usize> {
    let words: Vec<Vec<char>> = query.split_whitespace().map(search::prepare).collect();
    let mut hits: Vec<usize> = (0..store.snippets.len())
        .filter(|&i| {
            let s = &store.snippets[i];
            let hay = search::prepare(&format!("{}\n{}\n{}\n{}", s.keyword, s.name, s.group, s.content));
            words.iter().all(|w| search::contains(&hay, w))
        })
        .collect();
    let by_keyword = |a: &Snippet, b: &Snippet| a.keyword.to_lowercase().cmp(&b.keyword.to_lowercase());
    hits.sort_by(|&a, &b| {
        let (a, b) = (&store.snippets[a], &store.snippets[b]);
        match sort {
            Sort::Keyword => by_keyword(a, b),
            Sort::Uses => b.uses.cmp(&a.uses).then(b.last_used.cmp(&a.last_used)).then(by_keyword(a, b)),
            Sort::Last => b.last_used.cmp(&a.last_used).then(b.uses.cmp(&a.uses)).then(by_keyword(a, b)),
        }
    });
    hits
}

/// The "After inserting" choices, in the order the form shows them.
const SWITCH_CHOICES: [Option<Lang>; 3] = [None, Some(Lang::En), Some(Lang::Vi)];
/// The "Typed keyword" choices (TEX-19): the default, strict, loose.
const MATCH_CHOICES: [Option<Matching>; 3] = [None, Some(Matching::Strict), Some(Matching::Loose)];
/// The "Case" choices: the default, must match, any case.
const CASE_CHOICES: [Option<bool>; 3] = [None, Some(true), Some(false)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    /// Nothing picked yet, or after Cancel or Delete.
    Empty,
    /// The snippet form, after New or a click on a snippet.
    Form,
    Settings,
}

/// The settings pane: the GNOME extension's keys, `settings.json` and the snippet defaults.
struct Prefs {
    /// The extension's settings could be read; without them its rows are hidden.
    gnome: bool,
    auto_expand: bool,
    expand_vi: bool,
    emoji: bool,
    shortcut: Entity<InputState>,
    binary: Entity<InputState>,
    terminals: Entity<InputState>,
    no_expand: Entity<InputState>,
    no_emoji: Entity<InputState>,
    paste_ms: Entity<InputState>,
    cursor_ms: Entity<InputState>,
    restore_ms: Entity<InputState>,
    shell: bool,
    backup_hours: Entity<InputState>,
    backup_keep: Entity<InputState>,
    matching: Matching,
    case_sensitive: bool,
}

/// The extension's string and string-list keys, with the field that shows each one.
fn text_keys(p: &Prefs) -> [(&'static str, &Entity<InputState>); 5] {
    [
        ("pick-shortcut", &p.shortcut),
        ("texpander-path", &p.binary),
        ("terminal-wm-classes", &p.terminals),
        ("auto-expand-excluded-wm-classes", &p.no_expand),
        ("emoji-excluded-wm-classes", &p.no_emoji),
    ]
}

fn int_keys(p: &Prefs) -> [(&'static str, &Entity<InputState>); 3] {
    [("paste-delay-ms", &p.paste_ms), ("cursor-delay-ms", &p.cursor_ms), ("restore-delay-ms", &p.restore_ms)]
}

struct Manager {
    store: Store,
    search: Entity<InputState>,
    hits: Vec<usize>,
    sort: Sort,
    /// What the right side shows.
    pane: Pane,
    prefs: Prefs,
    /// Keyword of the snippet in the form, as it is in the store; `None` for a new snippet.
    editing: Option<String>,
    keyword: Entity<InputState>,
    name: Entity<InputState>,
    group: Entity<InputState>,
    content: Entity<TextareaState>,
    enabled: bool,
    /// The content is HTML, inserted as rich text (TEX-24).
    html: bool,
    /// Input source to switch to after inserting (TEX-16).
    switch_to: Option<Lang>,
    /// How the typed keyword expands, and whether case counts (TEX-19); `None`: the default.
    matching: Option<Matching>,
    case_sensitive: Option<bool>,
    status: SharedString,
    /// Delete was clicked once; the next click deletes. Any other action disarms it.
    delete_armed: bool,
}

impl Manager {
    fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search…"));
        cx.subscribe_in(&search, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                this.refresh(cx);
            }
        })
        .detach();
        let keyword = cx.new(|cx| InputState::new(window, cx).placeholder("Keyword, e.g. ;sig"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name (optional)"));
        let group = cx.new(|cx| InputState::new(window, cx).placeholder("Group (optional)"));
        let content = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Snippet text. Variables: #{date} #{clipboard} #{cursor} #{input:Prompt} …")
        });
        let mut field = |hint: &str| {
            let hint = hint.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(hint))
        };
        let prefs = Prefs {
            gnome: false,
            auto_expand: false,
            expand_vi: false,
            emoji: false,
            shortcut: field("<Super>semicolon"),
            binary: field("texpander"),
            terminals: field("Window classes, comma separated"),
            no_expand: field("Window classes, comma separated"),
            no_emoji: field("Window classes, comma separated"),
            paste_ms: field("60"),
            cursor_ms: field("150"),
            restore_ms: field("400"),
            shell: false,
            backup_hours: field("24"),
            backup_keep: field("10"),
            matching: Matching::Strict,
            case_sensitive: true,
        };
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            store,
            search,
            hits: vec![],
            sort: Sort::Keyword,
            pane: Pane::Empty,
            prefs,
            editing: None,
            keyword,
            name,
            group,
            content,
            enabled: true,
            html: false,
            switch_to: None,
            matching: None,
            case_sensitive: None,
            status: "".into(),
            delete_armed: false,
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.hits = filter(&self.search.read(cx).value(), &self.store, self.sort);
        cx.notify();
    }

    /// Re-read the store, apply `change` to it, and write it back.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Store) -> std::io::Result<String>) {
        self.delete_armed = false;
        let result = Store::load().and_then(|mut st| {
            let msg = change(&mut st)?;
            st.save()?;
            self.store = st;
            Ok(msg)
        });
        self.status = match result {
            Ok(msg) => msg.into(),
            Err(e) => format!("Not saved: {e}").into(),
        };
        self.refresh(cx);
    }

    fn open(&mut self, i: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let s = i.map(|i| self.store.snippets[i].clone()).unwrap_or_default();
        self.pane = Pane::Form;
        self.editing = i.map(|_| s.keyword.clone());
        self.enabled = s.enabled;
        self.html = s.html;
        self.switch_to = s.switch_to;
        self.matching = s.matching;
        self.case_sensitive = s.case_sensitive;
        self.keyword.update(cx, |f, cx| f.set_value(s.keyword, window, cx));
        self.name.update(cx, |f, cx| f.set_value(s.name, window, cx));
        self.group.update(cx, |f, cx| f.set_value(s.group, window, cx));
        self.content.update(cx, |f, cx| f.set_value(s.content, window, cx));
        self.keyword.update(cx, |f, cx| f.focus(window, cx));
        self.status = "".into();
        self.delete_armed = false;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let snippet = Snippet {
            keyword: self.keyword.read(cx).value().trim().to_string(),
            name: self.name.read(cx).value().trim().to_string(),
            group: self.group.read(cx).value().trim().to_string(),
            content: self.content.read(cx).value().to_string(),
            enabled: self.enabled,
            html: self.html,
            switch_to: self.switch_to,
            matching: self.matching,
            case_sensitive: self.case_sensitive,
            ..Default::default()
        };
        let keyword = snippet.keyword.clone();
        let editing = self.editing.clone();
        let saved = keyword.clone();
        self.change(cx, move |st| {
            match editing.as_deref() {
                Some(old) => {
                    let i =
                        st.find(old).ok_or_else(|| std::io::Error::other(format!("{old:?} was removed elsewhere")))?;
                    st.update(i, snippet)?;
                }
                None => {
                    st.add(snippet)?;
                }
            }
            Ok(format!("Saved {saved}"))
        });
        if !self.status.starts_with("Not saved") {
            self.editing = Some(keyword);
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.editing.clone() else { return };
        if !self.delete_armed {
            // A delete can't be undone, so the first click only asks.
            self.delete_armed = true;
            self.status = format!("Click Delete again to remove {old} for good").into();
            cx.notify();
            return;
        }
        self.change(cx, move |st| {
            st.remove(&old).ok_or_else(|| std::io::Error::other(format!("{old:?} was removed elsewhere")))?;
            Ok(format!("Deleted {old}"))
        });
        self.close(cx);
    }

    /// Show the settings pane, read fresh from the extension and the files.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pane = Pane::Settings;
        self.editing = None;
        self.delete_armed = false;
        self.status = "".into();
        let p = &mut self.prefs;
        let read = |key| gsettings::get(key);
        let gnome = (|| -> Result<_, String> {
            let flags = (
                read("auto-expand")? == "true",
                read("auto-expand-vietnamese")? == "true",
                read("emoji-shortcodes")? == "true",
            );
            let mut texts = vec![];
            for (key, _) in text_keys(p) {
                texts.push(gsettings::parse_strings(&read(key)?).join(", "));
            }
            let mut ints = vec![];
            for (key, _) in int_keys(p) {
                ints.push(read(key)?.trim_start_matches("int32 ").to_string());
            }
            Ok((flags, texts, ints))
        })();
        match gnome {
            Ok(((a, v, e), texts, ints)) => {
                (p.gnome, p.auto_expand, p.expand_vi, p.emoji) = (true, a, v, e);
                for ((_, f), t) in text_keys(p).into_iter().zip(texts) {
                    f.update(cx, |f, cx| f.set_value(t, window, cx));
                }
                for ((_, f), t) in int_keys(p).into_iter().zip(ints) {
                    f.update(cx, |f, cx| f.set_value(t, window, cx));
                }
            }
            Err(e) => {
                p.gnome = false;
                self.status =
                    format!("GNOME extension settings not found ({e}); only Texpander's own are shown").into();
            }
        }
        let p = &mut self.prefs;
        let own = Settings::load_from(&settings::path_for(&store::path())).unwrap_or_else(|e| {
            self.status = format!("settings.json can't be read: {e}").into();
            Settings::default()
        });
        p.shell = own.shell;
        p.backup_hours.update(cx, |f, cx| f.set_value(own.backup_every_hours.to_string(), window, cx));
        p.backup_keep.update(cx, |f, cx| f.set_value(own.backup_keep.to_string(), window, cx));
        (p.matching, p.case_sensitive) = (self.store.defaults.matching, self.store.defaults.case_sensitive);
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let p = &self.prefs;
        let text = |f: &Entity<InputState>| f.read(cx).value().trim().to_string();
        let number = |name: &str, f: &Entity<InputState>| {
            text(f).parse::<u32>().map_err(|_| format!("{name} takes a whole number, not {:?}", text(f)))
        };
        let result = (|| -> Result<(), String> {
            let hours = number("Back up every", &p.backup_hours)?;
            let keep = number("Backups kept", &p.backup_keep)?.max(1);
            let mut gnome = vec![];
            if p.gnome {
                for (key, f) in int_keys(p) {
                    gnome.push((key, number(key, f)?.min(i32::MAX as u32).to_string()));
                }
                for (key, f) in text_keys(p) {
                    let value = if key == "texpander-path" {
                        gsettings::quote(&text(f))
                    } else {
                        let items: Vec<String> =
                            text(f).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                        gsettings::strv(&items)
                    };
                    gnome.push((key, value));
                }
                for (key, on) in [
                    ("auto-expand", p.auto_expand),
                    ("auto-expand-vietnamese", p.expand_vi),
                    ("emoji-shortcodes", p.emoji),
                ] {
                    gnome.push((key, on.to_string()));
                }
            }
            // Read strictly: a broken settings.json is reported, never overwritten.
            let path = settings::path_for(&store::path());
            let mut own = Settings::load_from(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            (own.shell, own.backup_every_hours, own.backup_keep) = (p.shell, hours, keep);
            own.save_to(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            for (key, value) in gnome {
                gsettings::set(key, &value)?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.status = format!("Not saved: {e}").into();
            cx.notify();
            return;
        }
        let defaults = store::Defaults { matching: p.matching, case_sensitive: p.case_sensitive };
        self.change(cx, move |st| {
            st.defaults = defaults;
            Ok("Settings saved".into())
        });
    }

    /// Hide the form without saving; the status line stays.
    fn close(&mut self, cx: &mut Context<Self>) {
        self.pane = Pane::Empty;
        self.editing = None;
        self.delete_armed = false;
        cx.notify();
    }

    fn set_group(&mut self, name: String, enabled: bool, cx: &mut Context<Self>) {
        self.change(cx, move |st| {
            st.set_group_enabled(&name, enabled);
            Ok(format!("Group {name} {}", if enabled { "on" } else { "off" }))
        });
    }
}

impl Manager {
    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().colors;
        let p = &self.prefs;
        let heading = |t: &'static str| div().pt_2().text_color(theme.link).child(t);
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().w(px(190.)).flex_none().child(label))
                .child(div().flex_1().child(control))
        };
        let input = |f: &Entity<InputState>| Input::new(f).into_any_element();
        let switch = |id: &'static str, on: bool, label: &'static str, set: fn(&mut Prefs, bool)| {
            Switch::new(id)
                .checked(on)
                .label(label)
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    set(&mut this.prefs, *on);
                    cx.notify();
                }))
                .into_any_element()
        };
        let body = div()
            .id("settings")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_color(theme.link).child("Settings"))
            .when(p.gnome, |d| {
                d.child(heading("Expansion"))
                    .child(switch("auto-expand", p.auto_expand, "Expand typed keywords", |p, on| p.auto_expand = on))
                    .child(switch("expand-vi", p.expand_vi, "Also under ibus-bamboo (Vietnamese)", |p, on| {
                        p.expand_vi = on
                    }))
                    .child(switch("emoji", p.emoji, "Turn typed :name: into emoji", |p, on| p.emoji = on))
                    .child(row("Never expand in", input(&p.no_expand)))
                    .child(row("No emoji in", input(&p.no_emoji)))
                    .child(heading("Picker and pasting"))
                    .child(row("Picker shortcut", input(&p.shortcut)))
                    .child(row("Terminals (Ctrl+Shift+V)", input(&p.terminals)))
                    .child(row("Paste delay (ms)", input(&p.paste_ms)))
                    .child(row("Cursor delay (ms)", input(&p.cursor_ms)))
                    .child(row("Clipboard restore (ms)", input(&p.restore_ms)))
                    .child(row("Texpander binary", input(&p.binary)))
            })
            .child(heading("Snippet defaults"))
            .child(row(
                "Typed keyword",
                RadioGroup::horizontal("default-matching")
                    .child(Radio::new("strict").label("strict: after a space or punctuation"))
                    .child(Radio::new("loose").label("loose: at once"))
                    .selected_index(Some(if p.matching == Matching::Loose { 1 } else { 0 }))
                    .on_click(cx.listener(|this, i: &usize, _, cx| {
                        this.prefs.matching = if *i == 1 { Matching::Loose } else { Matching::Strict };
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(row(
                "Case",
                RadioGroup::horizontal("default-case")
                    .child(Radio::new("sensitive").label("must match"))
                    .child(Radio::new("insensitive").label("any case"))
                    .selected_index(Some(if p.case_sensitive { 0 } else { 1 }))
                    .on_click(cx.listener(|this, i: &usize, _, cx| {
                        this.prefs.case_sensitive = *i == 0;
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(heading("Backups"))
            .child(row("Back up every (hours, 0 off)", input(&p.backup_hours)))
            .child(row("Backups kept", input(&p.backup_keep)))
            .child(heading("Shell commands"))
            .child(switch("shell", p.shell, "Run #{shell:…} commands in snippets", |p, on| p.shell = on))
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child("Only switch this on if you trust every snippet: it runs any command they hold."),
            );
        div().flex_1().flex().flex_col().gap_2().child(body).child(
            div()
                .flex()
                .gap_2()
                .child(div().flex_1().text_color(theme.muted_foreground).child(self.status.clone()))
                .child(Button::new("settings-cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.status = "".into();
                    this.close(cx);
                })))
                .child(
                    Button::new("settings-save")
                        .primary()
                        .label("Save")
                        .on_click(cx.listener(|this, _, _, cx| this.save_settings(cx))),
                ),
        )
    }
}

/// A title bar in the GNOME style: taller, the title centered and bold, a round close button.
fn header_bar(cx: &mut Context<Manager>) -> impl IntoElement {
    let theme = cx.theme().colors;
    let close = div()
        .id("close")
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.secondary)
        .hover(|d| d.bg(theme.secondary_hover))
        // Keep the press from starting a window move.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(|_, _, cx| cx.quit())
        .child(Icon::new(IconName::WindowClose).size(px(12.)));
    // shortcut: only a close button, as GNOME's default button layout has; add minimize and
    // maximize if someone turns them on in GNOME.
    TitleBar::new().window_controls(false).h(px(46.)).pl(px(12.)).pr(px(11.)).child(
        div()
            .flex_1()
            .flex()
            .items_center()
            .child(div().w(px(24.)))
            .child(
                div().flex_1().flex().justify_center().font_weight(gpui::FontWeight::BOLD).child("Texpander snippets"),
            )
            .child(close),
    )
}

impl Render for Manager {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().colors;
        let editing = self.editing.clone();
        let defaults = self.store.defaults;
        let usage = editing
            .as_deref()
            .and_then(|k| self.store.find(k))
            .map(|i| usage_line(&self.store.snippets[i]))
            .unwrap_or_default();
        let rows = self.hits.iter().map(|&i| {
            let s = &self.store.snippets[i];
            let active = self.store.is_active(s);
            let selected = editing.as_deref() == Some(s.keyword.as_str());
            div()
                .id(("snippet", i))
                .flex()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .when(selected, |d| d.bg(theme.list_active))
                .when(!active, |d| d.text_color(theme.muted_foreground))
                .child(div().w(px(100.)).flex_none().overflow_hidden().child(s.keyword.clone()))
                .when(self.sort != Sort::Keyword, |d| {
                    d.child(
                        div().w(px(36.)).flex_none().text_color(theme.muted_foreground).child(format!("{}×", s.uses)),
                    )
                })
                .child(div().flex_1().overflow_hidden().whitespace_nowrap().child(if s.name.is_empty() {
                    s.content.lines().next().unwrap_or("").chars().take(60).collect::<String>()
                } else {
                    s.name.clone()
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.open(Some(i), window, cx)))
        });

        let groups = self.store.groups.iter().map(|g| {
            let name = g.name.clone();
            div().child(
                Switch::new(SharedString::from(format!("group-{}", g.name)))
                    .checked(g.enabled)
                    .label(g.name.clone())
                    .on_click(cx.listener(move |this, on: &bool, _, cx| this.set_group(name.clone(), *on, cx))),
            )
        });

        let list = div()
            .w(px(340.))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.search)))
                    .child(
                        Button::new("new")
                            .primary()
                            .icon(IconName::Plus)
                            .label("New")
                            .on_click(cx.listener(|this, _, window, cx| this.open(None, window, cx))),
                    )
                    .child(
                        Button::new("settings")
                            .icon(IconName::Settings)
                            .label("Settings")
                            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
                    ),
            )
            .child(
                div().flex().gap_2().child("Sort:").child(
                    RadioGroup::horizontal("sort")
                        .child(Radio::new("keyword").label("keyword"))
                        .child(Radio::new("uses").label("most used"))
                        .child(Radio::new("last").label("last used"))
                        .selected_index(Some(SORT_CHOICES.iter().position(|&c| c == self.sort).unwrap_or(0)))
                        .on_click(cx.listener(|this, i: &usize, _, cx| {
                            this.sort = SORT_CHOICES[*i];
                            this.refresh(cx);
                        })),
                ),
            )
            .child(if self.hits.is_empty() {
                div()
                    .id("list")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_color(theme.muted_foreground)
                    .child(Icon::new(IconName::Inbox).size(px(40.)))
                    .child(if self.store.snippets.is_empty() { "No snippets yet" } else { "No matches" })
            } else {
                div().id("list").flex_1().overflow_y_scroll().flex().flex_col().children(rows)
            })
            .when(!self.store.groups.is_empty(), |d| {
                d.child(div().text_color(theme.link).child("Groups"))
                    .child(div().flex().flex_wrap().gap_3().children(groups))
            });

        let form = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_color(theme.link).child(match &self.editing {
                Some(k) => format!("Edit {k}"),
                None => "New snippet".into(),
            }))
            .child(Input::new(&self.keyword))
            .child(Input::new(&self.name))
            .child(Input::new(&self.group))
            .child(div().flex_1().child(Textarea::new(&self.content).h_full()))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(Switch::new("enabled").checked(self.enabled).label("Enabled").on_click(cx.listener(
                        |this, on: &bool, _, cx| {
                            this.enabled = *on;
                            cx.notify();
                        },
                    )))
                    .child(Switch::new("html").checked(self.html).label("Rich text (the text is HTML)").on_click(
                        cx.listener(|this, on: &bool, _, cx| {
                            this.html = *on;
                            cx.notify();
                        }),
                    ))
                    .child(div().text_color(theme.muted_foreground).child(usage)),
            )
            .child(
                div().flex().gap_3().child("After inserting:").child(
                    RadioGroup::horizontal("switch-to")
                        .child(Radio::new("keep").label("keep input"))
                        .child(Radio::new("en").label("switch to en"))
                        .child(Radio::new("vi").label("switch to vi"))
                        .selected_index(Some(SWITCH_CHOICES.iter().position(|&c| c == self.switch_to).unwrap_or(0)))
                        .on_click(cx.listener(|this, i: &usize, _, cx| {
                            this.switch_to = SWITCH_CHOICES[*i];
                            cx.notify();
                        })),
                ),
            )
            .child(
                div().flex().gap_3().child("Typed keyword:").child(
                    RadioGroup::horizontal("matching")
                        .child(Radio::new("default").label(format!("default ({})", defaults.matching.as_str())))
                        .child(Radio::new("strict").label("strict: after a space or punctuation"))
                        .child(Radio::new("loose").label("loose: at once"))
                        .selected_index(Some(MATCH_CHOICES.iter().position(|&c| c == self.matching).unwrap_or(0)))
                        .on_click(cx.listener(|this, i: &usize, _, cx| {
                            this.matching = MATCH_CHOICES[*i];
                            cx.notify();
                        })),
                ),
            )
            .child(
                div().flex().gap_3().child("Case:").child(
                    RadioGroup::horizontal("case")
                        .child(Radio::new("default").label(format!(
                            "default ({})",
                            if defaults.case_sensitive { "must match" } else { "any case" }
                        )))
                        .child(Radio::new("sensitive").label("must match"))
                        .child(Radio::new("insensitive").label("any case"))
                        .selected_index(Some(CASE_CHOICES.iter().position(|&c| c == self.case_sensitive).unwrap_or(0)))
                        .on_click(cx.listener(|this, i: &usize, _, cx| {
                            this.case_sensitive = CASE_CHOICES[*i];
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(self.editing.is_some(), |d| {
                        d.child(
                            Button::new("delete")
                                .danger()
                                .label(if self.delete_armed { "Really delete?" } else { "Delete" })
                                .on_click(cx.listener(|this, _, _, cx| this.delete(cx))),
                        )
                    })
                    .child(div().flex_1())
                    .child(Button::new("cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.status = "".into();
                        this.close(cx);
                    })))
                    .child(
                        Button::new("save")
                            .primary()
                            .label(if self.editing.is_some() { "Save" } else { "Create" })
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
            .child(div().text_color(theme.muted_foreground).child(self.status.clone()));

        // With no form open, the right side says how to get one.
        let placeholder = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_color(theme.muted_foreground)
            .child(Icon::new(IconName::FileText).size(px(40.)))
            .child("Pick a snippet on the left, or click New")
            .when(!self.status.is_empty(), |d| d.child(self.status.clone()));

        div()
            .key_context(CONTEXT)
            .on_action(|_: &Close, _, cx| cx.quit())
            .size_full()
            .flex()
            .flex_col()
            .child(header_bar(cx))
            .child(div().flex_1().min_h_0().flex().gap_4().p_3().child(list).child(match self.pane {
                Pane::Form => form.into_any_element(),
                Pane::Settings => self.render_settings(cx).into_any_element(),
                Pane::Empty => placeholder.into_any_element(),
            }))
    }
}

/// "Used 3 times, last 2026-12-11 14:05" for the form.
fn usage_line(s: &Snippet) -> String {
    let times = if s.uses == 1 { "once".to_string() } else { format!("{} times", s.uses) };
    match s.last_used {
        None => "Never used".into(),
        Some(t) => format!(
            "Used {times}, last {}",
            t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M")
        ),
    }
}

/// Take the system's light or dark style, with GNOME's rounded window corners.
fn follow_system(window: &mut Window, cx: &mut App) {
    Theme::sync_system_appearance(Some(window), cx);
    Theme::update(cx, |t| t.window_radius = px(12.));
}

pub fn run() -> ExitCode {
    let store = match Store::load() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("texpander: {}: {e}", crate::store::path().display());
            return ExitCode::FAILURE;
        }
    };
    // The bundled icons draw the title bar buttons and the empty list.
    gpui_platform::application().with_assets(gpui_kit_assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        cx.bind_keys([KeyBinding::new("escape", Close, Some(CONTEXT))]);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(980.), px(620.)), cx))),
            app_id: Some("texpander".into()),
            // See-through, so the rounded corners and the shadow show.
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            window_decorations: Some(gpui::WindowDecorations::Client),
            ..TitleBar::window_options()
        };
        cx.open_window(options, |window, cx| {
            window.set_window_title("Texpander snippets");
            // Follow the system's light or dark style, now and when it changes.
            follow_system(window, cx);
            window.observe_window_appearance(follow_system).detach();
            let manager = cx.new(|cx| Manager::new(store, window, cx));
            cx.new(|cx| Root::new(manager, window, cx))
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_all_words_and_sorts_by_keyword() {
        let s = |k: &str, n: &str, g: &str| Snippet {
            keyword: k.into(),
            name: n.into(),
            group: g.into(),
            enabled: false,
            ..Default::default()
        };
        let st = Store {
            snippets: vec![s(";zz", "Home", "Personal"), s(";aa", "Work home", ""), s(";mm", "Địa chỉ", "")],
            ..Default::default()
        };
        let k = Sort::Keyword;
        assert_eq!(filter("", &st, k), vec![1, 2, 0]);
        assert_eq!(filter("home", &st, k), vec![1, 0]); // disabled snippets still listed
        assert_eq!(filter("home personal", &st, k), vec![0]);
        assert_eq!(filter("dia chi", &st, k), vec![2]); // diacritics folded, as in the picker
    }

    #[test]
    fn filter_sorts_by_use() {
        let s = |k: &str, uses: u32, last: Option<&str>| Snippet {
            keyword: k.into(),
            uses,
            last_used: last.map(|t| t.parse().unwrap()),
            ..Default::default()
        };
        let st = Store {
            snippets: vec![
                s(";a", 1, Some("2026-12-10T00:00:00Z")),
                s(";b", 5, Some("2026-12-01T00:00:00Z")),
                s(";c", 0, None),
                s(";d", 5, Some("2026-12-05T00:00:00Z")),
            ],
            ..Default::default()
        };
        assert_eq!(filter("", &st, Sort::Uses), vec![3, 1, 0, 2]);
        assert_eq!(filter("", &st, Sort::Last), vec![0, 3, 1, 2]);
        assert_eq!(usage_line(&st.snippets[2]), "Never used");
        assert!(usage_line(&st.snippets[1]).starts_with("Used 5 times, last 2026-1"));
    }
}
