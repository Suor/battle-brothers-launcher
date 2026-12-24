use crate::skin;
use gpui::{
    Bounds, Canvas, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, ScrollHandle, Styled, canvas, point, px, size,
};
use std::{cell::Cell, rc::Rc};

pub const WIDTH: f32 = 14.;

/// The scroll of an area and where its thumb is held.
#[derive(Clone, Default)]
pub struct Scroll {
    pub handle: ScrollHandle,
    held: Rc<Cell<Option<Pixels>>>,
}

impl Scroll {
    pub fn to_top(&self) {
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    /// The bar, to go after the area it scrolls: that one's sizes are known by then.
    pub fn bar(&self) -> Canvas<()> {
        let Scroll { handle, held } = self.clone();
        let paint =
            move |track: Bounds<Pixels>, _, window: &mut gpui::Window, cx: &mut gpui::App| {
                let range = handle.max_offset().y;
                if range <= px(0.) {
                    return;
                }
                let shown = track.size.height / (track.size.height + range);
                let length = (track.size.height * shown).max(px(40.));
                let room = track.size.height - length;
                let top = track.top() + room * (-handle.offset().y / range);
                let thumb = Bounds::new(point(track.left(), top), size(track.size.width, length));
                window.paint_quad(gpui::fill(track, gpui::black().opacity(0.35)));
                skin::paint("slider_button", [14., 9., 14., 9.], thumb, window, cx);

                let scroll_to = {
                    let handle = handle.clone();
                    move |thumb_top: Pixels, window: &mut gpui::Window| {
                        let part = ((thumb_top - track.top()) / room).clamp(0., 1.);
                        handle.set_offset(point(px(0.), -range * part));
                        window.refresh();
                    }
                };
                window.on_mouse_event({
                    let (held, scroll_to) = (held.clone(), scroll_to.clone());
                    move |e: &MouseDownEvent, phase, window, cx| {
                        let ours = e.button == MouseButton::Left && track.contains(&e.position);
                        if phase != DispatchPhase::Bubble || !ours {
                            return;
                        }
                        let on_thumb = thumb.contains(&e.position);
                        held.set(Some(if on_thumb {
                            e.position.y - top
                        } else {
                            length / 2.
                        }));
                        scroll_to(e.position.y - held.get().unwrap(), window);
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event({
                    let held = held.clone();
                    move |e: &MouseMoveEvent, _, window, _| match held.get() {
                        Some(grip) if e.dragging() => scroll_to(e.position.y - grip, window),
                        _ => held.set(None),
                    }
                });
                let held = held.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| held.set(None));
            };
        canvas(|_, _, _| (), paint)
            .w(px(WIDTH))
            .h_full()
            .flex_none()
    }
}
