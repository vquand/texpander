//! Snippet manager window (TEX-12): search the snippets, add, edit and delete them, and switch
//! groups on and off. The list can be sorted by keyword, by use count or by last use (TEX-27).
//! Every change re-reads the store file first and writes it at once, so a use counted by the
//! picker in the meantime is never lost.

use crate::search;
use crate::store::{Lang, Matching, Snippet, Store};
use gpui::{
    App, Bounds, Context, Entity, Render, SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb,
    size,
};
use gpui_component::{
    Root,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    radio::{Radio, RadioGroup},
    switch::Switch,
};
use std::process::ExitCode;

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

struct Manager {
    store: Store,
    search: Entity<InputState>,
    hits: Vec<usize>,
    sort: Sort,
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
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            store,
            search,
            hits: vec![],
            sort: Sort::Keyword,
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

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let status = self.status.clone();
        self.open(None, window, cx);
        self.status = status;
    }

    fn set_group(&mut self, name: String, enabled: bool, cx: &mut Context<Self>) {
        self.change(cx, move |st| {
            st.set_group_enabled(&name, enabled);
            Ok(format!("Group {name} {}", if enabled { "on" } else { "off" }))
        });
    }
}

impl Render for Manager {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                .when(selected, |d| d.bg(rgb(0x2d3748)))
                .when(!active, |d| d.text_color(rgb(0x718096)))
                .child(div().w(px(100.)).flex_none().overflow_hidden().child(s.keyword.clone()))
                .when(self.sort != Sort::Keyword, |d| {
                    d.child(div().w(px(36.)).flex_none().text_color(rgb(0xa0aec0)).child(format!("{}×", s.uses)))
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
            .child(Input::new(&self.search))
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
            .child(div().id("list").flex_1().overflow_y_scroll().flex().flex_col().children(rows))
            .when(!self.store.groups.is_empty(), |d| {
                d.child(div().text_color(rgb(0x90cdf4)).child("Groups"))
                    .child(div().flex().flex_wrap().gap_3().children(groups))
            });

        let form = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_color(rgb(0x90cdf4)).child(match &self.editing {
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
                    .child(div().text_color(rgb(0xa0aec0)).child(usage)),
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
                    .child(
                        Button::new("save")
                            .primary()
                            .label("Save")
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        Button::new("new")
                            .label("New")
                            .on_click(cx.listener(|this, _, window, cx| this.open(None, window, cx))),
                    )
                    .when(self.editing.is_some(), |d| {
                        d.child(
                            Button::new("delete")
                                .danger()
                                .label(if self.delete_armed { "Really delete?" } else { "Delete" })
                                .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                        )
                    }),
            )
            .child(div().text_color(rgb(0xa0aec0)).child(self.status.clone()));

        div().size_full().flex().gap_4().p_3().bg(rgb(0x1a2029)).text_color(rgb(0xe2e8f0)).child(list).child(form)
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

pub fn run() -> ExitCode {
    let store = match Store::load() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("texpander: {}: {e}", crate::store::path().display());
            return ExitCode::FAILURE;
        }
    };
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(980.), px(620.)), cx))),
            app_id: Some("texpander".into()),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            window.set_window_title("Texpander snippets");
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
