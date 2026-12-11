//! Spotlight-style picker: a search box over the snippets, Up/Down to move, Enter to pick,
//! Esc or clicking elsewhere to cancel.

use crate::{search, store::Store};
use gpui::{
    App, Bounds, Context, Entity, KeyBinding, Render, Window, WindowBounds, WindowKind,
    WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
};
use std::io::Write;
use std::process::{ExitCode, exit};

actions!(picker, [Up, Down, Pick, Cancel]);

const CONTEXT: &str = "Picker";
const ROWS: usize = 8;

struct Picker {
    store: Store,
    query: Entity<InputState>,
    /// Indices into `store.snippets`, best first.
    hits: Vec<usize>,
    selected: usize,
}

impl Picker {
    fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search snippets…"));
        cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                this.refresh(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.pick(),
            _ => {}
        })
        .detach();
        query.update(cx, |q, cx| q.focus(window, cx));
        let mut this = Self { store, query, hits: vec![], selected: 0 };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &App) {
        self.hits = search::rank(&self.query.read(cx).value(), &self.store.snippets);
        self.selected = 0;
    }

    fn pick(&mut self) {
        let Some(&i) = self.hits.get(self.selected) else { return };
        let content = self.store.snippets[i].content.clone();
        self.store.snippets[i].uses += 1;
        if let Err(e) = self.store.save() {
            eprintln!("texpander: could not save use count: {e}"); // the pick still goes through
        }
        let mut out = std::io::stdout();
        let _ = out.write_all(content.as_bytes()).and_then(|_| out.flush());
        exit(0);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if !self.hits.is_empty() {
            self.selected = (self.selected as isize + by).rem_euclid(self.hits.len() as isize) as usize;
            cx.notify();
        }
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                .on_click(cx.listener(move |this, _, _, _| {
                    this.selected = n;
                    this.pick();
                }))
        });

        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Pick, _, _| this.pick()))
            .on_action(|_: &Cancel, _, _| exit(1))
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(0x1a2029))
            .text_color(rgb(0xe2e8f0))
            .child(Input::new(&self.query))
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
        cx.open_window(options, |window, cx| {
            let picker = cx.new(|cx| {
                // Spotlight behaviour: losing focus cancels.
                cx.observe_window_activation(window, |_, window, _| {
                    if !window.is_window_active() {
                        exit(1);
                    }
                })
                .detach();
                Picker::new(store, window, cx)
            });
            cx.new(|cx| Root::new(picker, window, cx))
        })
        .detach();
        cx.activate(true);
    });
    ExitCode::FAILURE
}
