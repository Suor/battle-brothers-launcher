//! Touchpads under Wayland give the bare way of the fingers: here it gets faster and coasts after
//! them, as in browsers. Slint alone moves by that very way and drops the beginning of each move.
use crate::Launcher;
use slint::{
    ComponentHandle, LogicalPosition, Timer, TimerMode, Window,
    platform::WindowEvent,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::event::{MouseScrollDelta, TouchPhase, WindowEvent as Event},
    },
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

/// How much further than the fingers it goes.
const FASTER: f32 = 5.;
/// Of what the speed at the end is counted.
const RECENT: Duration = Duration::from_millis(100);
const FRAME: Duration = Duration::from_millis(8);

#[derive(Default)]
struct Touchpad {
    at: LogicalPosition,
    moves: VecDeque<(Instant, f32)>,
    coasting: Timer,
}

/// The way in that many seconds and the speed after them, by the curve of Chromium's flings.
fn coast(speed: f32, seconds: f32) -> (f32, f32) {
    const SLOWING: f32 = 3.7;
    const DRAG: f32 = 172.;
    let left = ((speed.abs() + DRAG) * (-SLOWING * seconds).exp() - DRAG).max(0.);
    let left = left.copysign(speed);
    ((speed + left) / 2. * seconds, left)
}

/// Points a second, of the moves not older than `RECENT`.
fn speed(moves: &VecDeque<(Instant, f32)>, now: Instant) -> f32 {
    let recent = || moves.iter().filter(|(t, _)| now - *t < RECENT);
    let Some((first, _)) = recent().next() else { return 0. };
    let way: f32 = recent().skip(1).map(|(_, d)| d).sum();
    let last = recent().last().unwrap().0;
    if last > *first { way / (last - *first).as_secs_f32() } else { 0. }
}

fn scroll(window: &Window, position: LogicalPosition, delta_y: f32) {
    window.dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0., delta_y });
}

pub fn watch(ui: &Launcher) {
    let touchpad = Rc::new(RefCell::new(Touchpad::default()));
    let weak = ui.as_weak();
    ui.window().on_winit_window_event(move |window, event| {
        let scale = window.scale_factor();
        let mut t = touchpad.borrow_mut();
        match event {
            Event::CursorMoved { position, .. } => {
                t.at = LogicalPosition::new(position.x as f32 / scale, position.y as f32 / scale);
            }
            Event::MouseInput { .. } | Event::KeyboardInput { .. } => t.coasting.stop(),
            Event::MouseWheel { delta: MouseScrollDelta::PixelDelta(d), phase, .. } => {
                if weak.upgrade().is_none_or(|ui| ui.get_viewed() >= 0) {
                    return EventResult::Propagate;
                }
                let (now, at) = (Instant::now(), t.at);
                if *phase == TouchPhase::Ended {
                    // KWin ends each axis on its own.
                    if t.moves.is_empty() {
                        return EventResult::PreventDefault;
                    }
                    let mut speed = speed(&t.moves, now);
                    t.moves.clear();
                    let (weak, mut last) = (weak.clone(), now);
                    let stopping = touchpad.clone();
                    t.coasting.start(TimerMode::Repeated, FRAME, move || {
                        let now = Instant::now();
                        let (way, left) = coast(speed, (now - last).as_secs_f32());
                        (speed, last) = (left, now);
                        match weak.upgrade() {
                            Some(ui) if left != 0. => scroll(ui.window(), at, way),
                            _ => stopping.borrow().coasting.stop(),
                        }
                    });
                } else {
                    t.coasting.stop();
                    let way = d.y as f32 / scale * FASTER;
                    t.moves.push_back((now, way));
                    while t.moves.front().is_some_and(|(at, _)| now - *at > RECENT) {
                        t.moves.pop_front();
                    }
                    drop(t);
                    scroll(window, at, way);
                }
                return EventResult::PreventDefault;
            }
            Event::MouseWheel { .. } => t.coasting.stop(),
            _ => {}
        }
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coasts_till_it_stops() {
        let (mut speed, mut way, mut frames) = (-2000., 0., 0);
        while speed != 0. {
            let (step, left) = coast(speed, 0.01);
            (speed, way, frames) = (left, way + step, frames + 1);
        }
        assert_eq!((way.round(), frames), (-423., 69));
        assert_eq!(coast(0., 0.01), (0., 0.));
    }

    #[test]
    fn speed_of_the_recent_moves() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let moves = [(at(0), 90.), (at(200), 10.), (at(210), 10.), (at(220), 20.)].into();
        assert_eq!(speed(&moves, at(225)).round(), 1500.);
        assert_eq!(speed(&moves, at(500)), 0.);
        assert_eq!(speed(&VecDeque::new(), at(0)), 0.);
    }
}
