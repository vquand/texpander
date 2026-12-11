//! Spotlight-style picker: a search box over the snippets, Up/Down to move, Enter to pick,
//! Esc or clicking elsewhere to cancel. A snippet with `#{input:…}` variables then asks for each
//! value in the same box before it is printed.

use crate::{
    search,
    store::Store,
    vars::{self, Expansion},
};
use gpui::{
    App, Bounds, Context, Entity, KeyBinding, Render, Window, WindowBounds, WindowKind,
    WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
};
use std::collections::HashMap;
use std::io::Write;
use std::process::{ExitCode, exit};

actions!(picker, [Up, Down, Pick, Cancel]);

const CONTEXT: &str = "Picker";
const ROWS: usize = 8;

/// What `pick` prints on stdout.
#[derive(Clone, Copy)]
pub enum Output {
    /// The expanded text only.
    Text,
    /// `{"text": …, "cursor_back": n}` for the shell side, which presses Left n times after
    /// pasting so the cursor lands on `#{cursor}`.
    Json,
}

struct Prompting {
    /// The picked snippet, an index into `store.snippets`.
    snippet: usize,
    prompts: Vec<String>,
    answers: HashMap<String, String>,
    answer: Entity<InputState>,
}

struct Picker {
    store: Store,
    output: Output,
    query: Entity<InputState>,
    /// Indices into `store.snippets`, best first.
    hits: Vec<usize>,
    selected: usize,
    prompting: Option<Prompting>,
}

impl Picker {
    fn new(store: Store, output: Output, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search snippets…"));
        cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.refresh(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.pick(window, cx),
            _ => {}
        })
        .detach();
        query.update(cx, |q, cx| q.focus(window, cx));
        let mut this = Self { store, output, query, hits: vec![], selected: 0, prompting: None };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &App) {
        self.hits = search::rank(&self.query.read(cx).value(), &self.store);
        self.selected = 0;
    }

    /// Pick the selected snippet: ask its `#{input:…}` prompts first, if it has any.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompting.is_some() {
            return;
        }
        let Some(&i) = self.hits.get(self.selected) else { return };
        let prompts = vars::prompts(&self.store.snippets[i].content, &self.store);
        if prompts.is_empty() {
            self.finish(i, HashMap::new(), cx);
        }
        let answer = cx.new(|cx| InputState::new(window, cx).placeholder(prompts[0].clone()));
        cx.subscribe_in(&answer, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.answer(window, cx);
            }
        })
        .detach();
        answer.update(cx, |a, cx| a.focus(window, cx));
        self.prompting = Some(Prompting { snippet: i, prompts, answers: HashMap::new(), answer });
        cx.notify();
    }

    /// Enter in the answer box: keep the answer, then ask the next prompt or finish.
    fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.prompting.as_mut() else { return };
        let n = p.answers.len();
        let value = p.answer.read(cx).value().to_string();
        p.answers.insert(p.prompts[n].clone(), value);
        if let Some(next) = p.prompts.get(n + 1).cloned() {
            p.answer.update(cx, |a, cx| {
                a.set_value("", window, cx);
                a.set_placeholder(next, window, cx);
            });
            cx.notify();
        } else {
            let (i, answers) = (p.snippet, std::mem::take(&mut p.answers));
            self.finish(i, answers, cx);
        }
    }

    /// Expand snippet `i`, count the use, print it and exit 0.
    fn finish(&mut self, i: usize, answers: HashMap<String, String>, cx: &mut Context<Self>) -> ! {
        // The shell side hands over the clipboard it saved; reading it ourselves is the fallback.
        let clipboard = std::env::var("TEXPANDER_CLIPBOARD")
            .ok()
            .or_else(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .unwrap_or_default();
        let now = jiff::ZonedDateTime::now();
        let e = vars::expand(
            &self.store.snippets[i].content,
            &vars::Context { store: &self.store, now, clipboard, answers: &answers },
        );
        self.store.record_use(i);
        if let Err(e) = self.store.save() {
            eprintln!("texpander: could not save use count: {e}"); // the pick still goes through
        }
        let mut out = std::io::stdout();
        let _ = out.write_all(render(&e, self.output).as_bytes()).and_then(|_| out.flush());
        exit(0);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.prompting.is_none() && !self.hits.is_empty() {
            self.selected = (self.selected as isize + by).rem_euclid(self.hits.len() as isize) as usize;
            cx.notify();
        }
    }
}

fn render(e: &Expansion, output: Output) -> String {
    match output {
        Output::Text => e.text.clone(),
        Output::Json => serde_json::json!({ "text": e.text, "cursor_back": e.cursor_back }).to_string(),
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Pick, window, cx| this.pick(window, cx)))
            .on_action(|_: &Cancel, _, _| exit(1))
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(0x1a2029))
            .text_color(rgb(0xe2e8f0));

        if let Some(p) = &self.prompting {
            let s = &self.store.snippets[p.snippet];
            let n = p.answers.len();
            return root
                .child(
                    div()
                        .text_color(rgb(0x90cdf4))
                        .child(format!("{}  ({}/{})", if s.name.is_empty() { &s.keyword } else { &s.name }, n + 1, p.prompts.len())),
                )
                .child(div().child(p.prompts[n].clone()))
                .child(Input::new(&p.answer));
        }

        // Keep the selected row in the visible window of ROWS.
        let first = self.selected.saturating_sub(ROWS - 1);
        let rows = self.hits.iter().enumerate().skip(first).take(ROWS).map(|(n, &i)| {
            let s = &self.store.snippets[i];
            let preview: String = s.content.lines().next().unwrap_or("").chars().take(80).collect();
            div()
                .id(n)
                .flex()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_md()
                .when(n == self.selected, |d| d.bg(rgb(0x2d3748)))
                .child(div().w(px(110.)).flex_none().text_color(rgb(0x90cdf4)).child(s.keyword.clone()))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(if s.name.is_empty() { preview } else { s.name.clone() }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected = n;
                    this.pick(window, cx);
                }))
        });

        root.child(Input::new(&self.query))
            .child(div().flex().flex_col().children(rows))
            .when(self.hits.is_empty(), |d| {
                d.child(div().px_3().text_color(rgb(0x718096)).child(if self.store.snippets.is_empty() {
                    "No snippets yet: texpander add <keyword> <content>"
                } else {
                    "No match"
                }))
            })
    }
}

pub fn run(output: Output) -> ExitCode {
    let store = match Store::load() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("texpander: {}: {e}", crate::store::path().display());
            return ExitCode::FAILURE;
        }
    };
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        cx.bind_keys([
            KeyBinding::new("up", Up, Some(CONTEXT)),
            KeyBinding::new("down", Down, Some(CONTEXT)),
            KeyBinding::new("enter", Pick, Some(CONTEXT)),
            KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        ]);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(640.), px(380.)), cx))),
            titlebar: None,
            window_decorations: Some(gpui::WindowDecorations::Client),
            kind: WindowKind::PopUp,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("texpander".into()),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let picker = cx.new(|cx| {
                // Spotlight behaviour: losing focus cancels.
                cx.observe_window_activation(window, |_, window, _| {
                    if !window.is_window_active() {
                        exit(1);
                    }
                })
                .detach();
                Picker::new(store, output, window, cx)
            });
            cx.new(|cx| Root::new(picker, window, cx))
        })
        .detach();
        cx.activate(true);
    });
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_output_carries_cursor() {
        let e = Expansion { text: "a\"b".into(), cursor_back: 2 };
        assert_eq!(render(&e, Output::Text), "a\"b");
        let v: serde_json::Value = serde_json::from_str(&render(&e, Output::Json)).unwrap();
        assert_eq!(v, serde_json::json!({ "text": "a\"b", "cursor_back": 2 }));
    }
}
