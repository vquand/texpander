//! Spotlight-style picker: a search box over the snippets, Up/Down to move, Enter to pick,
//! Esc or clicking elsewhere to cancel. A snippet with `#{input:…}` variables then asks for each
//! value in the same box before it is printed.

use crate::{
    input_source, search,
    settings::Settings,
    store::{self, Lang, Store},
    vars::{self, Expansion},
};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, KeyBinding, Render, Task, Window, WindowBounds, WindowKind,
    WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
};
use std::collections::HashMap;
use std::io::Write;
use std::process::{ExitCode, exit};
use std::time::Duration;

actions!(picker, [Up, Down, Pick, Cancel]);

const CONTEXT: &str = "Picker";
const ROWS: usize = 8;
/// How often the input source label is re-read while the picker is open.
const SOURCE_POLL: Duration = Duration::from_millis(250);

/// What `pick` prints on stdout.
#[derive(Clone, Copy)]
pub enum Output {
    /// The expanded text only.
    Text,
    /// `{"text": …, "cursor_back": n, "switch_to": "en" | "vi" | null}` for the shell side,
    /// which presses Left n times after pasting so the cursor lands on `#{cursor}`, then switches
    /// the input source if the snippet asks for it (TEX-16). A rich text snippet adds `"html"`
    /// (TEX-24); one with keys or delays adds `"steps"`, which the shell side follows in place of
    /// `text` (TEX-23; see `vars::Step`).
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
    /// The active input source's label, "en" or "vi" for the two that matter (TEX-14).
    source: Option<String>,
    /// The clipboard as the caller handed it over, for `#{clipboard}`.
    clipboard: Option<String>,
    _watch_source: Task<()>,
}

/// A typed keyword whose snippet has `#{input:…}` prompts (TEX-17): the picker opens on its
/// prompts instead of the search box.
pub struct Prompt {
    pub snippet: usize,
    pub clipboard: String,
}

impl Picker {
    fn new(store: Store, output: Output, prompt: Option<Prompt>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        // The user may switch the input source (Super+Space) while the picker is open.
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SOURCE_POLL).await;
                let now = input_source::read();
                let alive = this.update(cx, |p: &mut Self, cx| {
                    if p.source != now {
                        p.source = now;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            store,
            output,
            query,
            hits: vec![],
            selected: 0,
            prompting: None,
            source: input_source::read(),
            clipboard: None,
            _watch_source: watch,
        };
        this.refresh(cx);
        if let Some(p) = prompt {
            this.clipboard = Some(p.clipboard);
            this.ask(p.snippet, window, cx);
        }
        this
    }

    fn refresh(&mut self, cx: &App) {
        self.hits = search::rank(&self.query.read(cx).value(), &self.store);
        self.selected = 0;
    }

    /// Pick the selected snippet.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompting.is_some() {
            return;
        }
        if let Some(&i) = self.hits.get(self.selected) {
            self.ask(i, window, cx);
        }
    }

    /// Ask snippet `i`'s `#{input:…}` prompts, if it has any, then finish.
    fn ask(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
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
        let clipboard = self
            .clipboard
            .take()
            .or_else(|| std::env::var("TEXPANDER_CLIPBOARD").ok())
            .or_else(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .unwrap_or_default();
        deliver(&self.store, i, &answers, clipboard, self.output);
        exit(0);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.prompting.is_none() && !self.hits.is_empty() {
            self.selected = (self.selected as isize + by).rem_euclid(self.hits.len() as isize) as usize;
            cx.notify();
        }
    }
}

/// Expand snippet `i` of `store`, count the use and print it as `output` says.
pub fn deliver(store: &Store, i: usize, answers: &HashMap<String, String>, clipboard: String, output: Output) {
    let now = jiff::ZonedDateTime::now();
    let shell = Settings::for_store(&store::path()).shell;
    let s = &store.snippets[i];
    let e = vars::expand(&s.content, s.html, &vars::Context { store, now, clipboard, answers, shell });
    if let Err(e) = Store::record_use_in(&store::path(), &store.snippets[i].keyword) {
        eprintln!("texpander: could not save use count: {e}"); // the insert still goes through
    }
    let mut out = std::io::stdout();
    let printed = render(&e, store.snippets[i].switch_to, output);
    let _ = out.write_all(printed.as_bytes()).and_then(|_| out.flush());
}

fn render(e: &Expansion, switch_to: Option<Lang>, output: Output) -> String {
    match output {
        Output::Text => e.text.clone(),
        Output::Json => {
            let mut v = serde_json::json!({
                "text": e.text,
                "cursor_back": e.cursor_back,
                "switch_to": switch_to.map(Lang::as_str),
            });
            if e.has_actions() {
                v["steps"] = e.steps.iter().map(vars::Step::to_json).collect();
            } else if let Some(html) = e.html() {
                v["html"] = html.into();
            }
            v.to_string()
        }
    }
}

impl Picker {
    /// A text box with the input source label beside it, when the extension reports one.
    fn with_source(&self, input: Input) -> AnyElement {
        let row = div().flex().items_center().gap_2().child(div().flex_1().child(input));
        match &self.source {
            None => row.into_any_element(),
            Some(label) => {
                let vi = label == Lang::Vi.as_str();
                row.child(
                    div()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(if vi { 0x744210 } else { 0x2d3748 }))
                        .text_color(rgb(if vi { 0xfbd38d } else { 0xa0aec0 }))
                        .child(label.clone()),
                )
                .into_any_element()
            }
        }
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
                .child(div().text_color(rgb(0x90cdf4)).child(format!(
                    "{}  ({}/{})",
                    if s.name.is_empty() { &s.keyword } else { &s.name },
                    n + 1,
                    p.prompts.len()
                )))
                .child(div().child(p.prompts[n].clone()))
                .child(self.with_source(Input::new(&p.answer)));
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
                .child(div().flex_1().overflow_hidden().whitespace_nowrap().child(if s.name.is_empty() {
                    preview
                } else {
                    s.name.clone()
                }))
                .when_some(s.switch_to, |d, lang| {
                    d.child(div().flex_none().text_color(rgb(0x718096)).child(format!("then {}", lang.as_str())))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected = n;
                    this.pick(window, cx);
                }))
        });

        root.child(self.with_source(Input::new(&self.query))).child(div().flex().flex_col().children(rows)).when(
            self.hits.is_empty(),
            |d| {
                d.child(div().px_3().text_color(rgb(0x718096)).child(if self.store.snippets.is_empty() {
                    "No snippets yet: texpander add <keyword> <content>"
                } else {
                    "No match"
                }))
            },
        )
    }
}

/// Open the picker: on the search box, or on a snippet's prompts.
pub fn run(output: Output, prompt: Option<Prompt>) -> ExitCode {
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
                Picker::new(store, output, prompt, window, cx)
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
        let e = Expansion {
            text: "a\"b".into(),
            cursor_back: 2,
            steps: vec![vars::Step::Text { text: "a\"b".into(), html: None }],
        };
        assert_eq!(render(&e, Some(Lang::Vi), Output::Text), "a\"b");
        let v: serde_json::Value = serde_json::from_str(&render(&e, None, Output::Json)).unwrap();
        assert_eq!(v, serde_json::json!({ "text": "a\"b", "cursor_back": 2, "switch_to": null }));
        let v: serde_json::Value = serde_json::from_str(&render(&e, Some(Lang::Vi), Output::Json)).unwrap();
        assert_eq!(v["switch_to"], "vi");
    }

    #[test]
    fn json_output_carries_html_and_steps() {
        let text = |t: &str, h: Option<&str>| vars::Step::Text { text: t.into(), html: h.map(Into::into) };
        let rich = Expansion { text: "x".into(), cursor_back: 0, steps: vec![text("x", Some("<b>x</b>"))] };
        let v: serde_json::Value = serde_json::from_str(&render(&rich, None, Output::Json)).unwrap();
        assert_eq!((v["html"].as_str(), v.get("steps")), (Some("<b>x</b>"), None));
        let stepped = Expansion {
            text: "ab".into(),
            cursor_back: 0,
            steps: vec![
                text("a", None),
                vars::Step::Keys { keys: vec!["Tab".into()], times: 2 },
                vars::Step::Delay { ms: 5 },
                text("b", Some("<i>b</i>")),
            ],
        };
        let v: serde_json::Value = serde_json::from_str(&render(&stepped, None, Output::Json)).unwrap();
        assert_eq!(v.get("html"), None);
        assert_eq!(
            v["steps"],
            serde_json::json!([{"text": "a"}, {"keys": ["Tab"], "times": 2}, {"delay": 5}, {"text": "b", "html": "<i>b</i>"}])
        );
        assert_eq!(render(&stepped, None, Output::Text), "ab");
    }
}
