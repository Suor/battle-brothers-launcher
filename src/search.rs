use crate::skin;
use gpui::{
    Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, KeyDownEvent, Pixels,
    Point, UTF16Selection, Window, canvas, div, prelude::*, px,
};
use std::ops::Range;

/// A one-line field typed into at its end.
pub struct Search {
    pub text: String,
    focus: FocusHandle,
}

impl Search {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            text: String::new(),
            focus: cx.focus_handle(),
        }
    }

    fn set(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        cx.notify();
    }

    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ctrl = e.keystroke.modifiers.secondary(cx);
        match e.keystroke.key.as_str() {
            "backspace" if ctrl => {
                let kept = self.text.trim_end().rfind(' ').map_or(0, |i| i + 1);
                self.set(self.text[..kept].to_string(), cx);
            }
            "backspace" => {
                self.text.pop();
                cx.notify();
            }
            "escape" => self.set(String::new(), cx),
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.set(self.text.clone() + &text.replace(['\n', '\r'], " "), cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn end(&self) -> usize {
        self.text.encode_utf16().count()
    }
}

impl EntityInputHandler for Search {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.text.encode_utf16().collect();
        Some(String::from_utf16_lossy(units.get(range)?))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.end()..self.end(),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set(self.text.clone() + text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let (focus, entity) = (self.focus.clone(), cx.entity());
        let input = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx)
            },
        );
        let state = if focused { "selected" } else { "default" };
        let caret = div()
            .w(px(1.))
            .h(px(18.))
            .flex_none()
            .when(focused, |d| d.bg(skin::title()));
        div()
            .id("search")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .h(px(40.))
            .flex_none()
            .cursor_text()
            .child(skin::frame(format!("text_input_300x40_{state}"), [12.; 4]))
            .child(input.absolute().size_full())
            .child(
                div()
                    .absolute()
                    .size_full()
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(div().whitespace_nowrap().child(self.text.clone()))
                    .child(caret)
                    .when(self.text.is_empty(), |d| {
                        d.child(
                            div()
                                .pl_1()
                                .text_color(skin::dim())
                                .child("Поиск по названию"),
                        )
                    }),
            )
            .on_click(cx.listener(|this, _, window, cx| this.focus.focus(window, cx)))
    }
}
