use crate::{catalog::Picture, skin};
use gpui::{
    Bounds, Context, EventEmitter, FocusHandle, KeyDownEvent, PinchEvent, Pixels, Point,
    ScrollEvent, Size, Window, div, img, point, prelude::*, px, rgba, size,
};
use std::path::PathBuf;

/// Pictures over the whole window: ←/→ step through them, +/−, a pinch or Ctrl-scroll zoom, 1 is
/// 100%, 0 as opened, a scroll pans, Esc or a click closes.
pub struct Viewer {
    dir: PathBuf,
    list: Vec<Picture>,
    at: usize,
    /// None: 100% or less, to fit the window.
    scale: Option<f32>,
    pan: Point<Pixels>,
    pub focus: FocusHandle,
}

pub struct Closed;

impl EventEmitter<Closed> for Viewer {}

/// The bounds of a picture centered in the window but for the pan.
fn placed(window: Size<Pixels>, picture: Size<Pixels>, pan: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::centered_at(point(window.width / 2., window.height / 2.) + pan, picture)
}

impl Viewer {
    pub fn new(dir: PathBuf, list: Vec<Picture>, at: usize, cx: &mut Context<Self>) -> Self {
        Self {
            dir,
            list,
            at,
            scale: None,
            pan: Point::default(),
            focus: cx.focus_handle(),
        }
    }

    fn reset(&mut self) {
        self.scale = None;
        self.pan = Point::default();
    }

    fn step(&mut self, by: usize) {
        self.at = (self.at + by) % self.list.len();
        self.reset();
    }

    /// A picture's pixel at 100% is one of the screen's.
    fn natural(&self, window: &Window) -> Size<Pixels> {
        let (_, w, h) = self.list[self.at];
        size(px(w / window.scale_factor()), px(h / window.scale_factor()))
    }

    fn scale(&self, window: &Window) -> f32 {
        let (view, full) = (window.viewport_size(), self.natural(window));
        let fit = |view: Pixels, full: Pixels| (view - px(48.)) / full;
        let fits = fit(view.width, full.width)
            .min(fit(view.height, full.height))
            .min(1.);
        self.scale.unwrap_or(fits)
    }

    /// Zooms keeping the picture's point under `at` where it is.
    fn zoom(&mut self, by: f32, at: Option<Point<Pixels>>, window: &Window) {
        let old = self.scale(window);
        let next = (old * by).clamp(0.05, 20.);
        let view = window.viewport_size();
        let center = point(view.width / 2., view.height / 2.);
        let at = at.unwrap_or(center) - center;
        self.pan = at - (at - self.pan) * (next / old);
        self.scale = Some(next);
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "left" => self.step(self.list.len() - 1),
            "right" => self.step(1),
            "=" | "+" => self.zoom(1.25, None, window),
            "-" => self.zoom(0.8, None, window),
            "1" => self.zoom(1. / self.scale(window), None, window),
            "0" => self.reset(),
            "escape" => cx.emit(Closed),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = e.delta.pixel_delta(px(40.));
        if e.modifiers.secondary(cx) {
            self.zoom((f32::from(delta.y) / 200.).exp(), Some(e.position), window);
        } else {
            self.pan += delta;
        }
        cx.notify();
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale(window);
        let shown = self.natural(window).map(|side| side * scale);
        let at = placed(window.viewport_size(), shown, self.pan);
        let percent = (scale * 100.).round();
        let mut notes = vec![];
        if percent != 100. {
            notes.push(format!("{percent} %"));
        }
        if self.list.len() > 1 {
            notes.push(format!("{} / {}", self.at + 1, self.list.len()));
        }
        div()
            .id("viewer")
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .occlude()
            .bg(rgba(0x000000d8))
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll(cx.listener(Self::on_wheel))
            .on_pinch(cx.listener(|this, e: &PinchEvent, window, cx| {
                this.zoom(1. + e.delta, Some(e.position), window);
                cx.notify();
            }))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)))
            .child(
                img(self.dir.join(&self.list[self.at].0))
                    .absolute()
                    .left(at.left())
                    .top(at.top())
                    .w(shown.width)
                    .h(shown.height),
            )
            .child(
                div()
                    .absolute()
                    .top_3()
                    .right_4()
                    .text_color(skin::dim())
                    .child(notes.join("   ")),
            )
    }
}
