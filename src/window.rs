//! The window's place on the screen, kept from run to run.
use crate::{Launcher, home::Place};
use slint::{
    ComponentHandle, PhysicalPosition, PhysicalSize, Weak,
    winit_030::{CustomApplicationHandler, EventResult, winit::event_loop::ActiveEventLoop},
};
use std::{cell::RefCell, rc::Rc};

/// x, y, width, height.
type Area = (i32, i32, u32, u32);

/// Left free around a new window, in points.
const FRAME: (f64, f64) = (16., 40.);
/// Where no one tells the size of the taskbar.
const TASKBAR: f64 = 44.;

/// Sets the window up before it appears: only then are the screens known.
#[derive(Clone, Default)]
pub struct Placer(pub Rc<RefCell<Option<(Weak<Launcher>, Option<Place>)>>>);

impl CustomApplicationHandler for Placer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) -> EventResult {
        let Some((ui, kept)) = self.0.take() else { return EventResult::Propagate };
        let area = |m: &slint::winit_030::winit::monitor::MonitorHandle| {
            (m.position().x, m.position().y, m.size().width, m.size().height)
        };
        let mut monitors = event_loop.available_monitors();
        let Some(main) = event_loop.primary_monitor().or_else(|| monitors.next()) else {
            return EventResult::Propagate;
        };
        let scale = main.scale_factor();
        let screens: Vec<_> = event_loop.available_monitors().map(|m| area(&m)).collect();
        let taskbar = (TASKBAR * scale) as u32;
        let (x, y, w, h) = area(&main);
        let work = work_area().unwrap_or((x, y, w, h.saturating_sub(taskbar)));
        let place = fit(kept, work, &screens, scale);
        let ui = ui.unwrap();
        ui.window().set_size(PhysicalSize::new(place.width, place.height));
        ui.window().set_position(PhysicalPosition::new(place.x, place.y));
        ui.window().set_maximized(place.maximized);
        EventResult::Propagate
    }
}

/// Of the main screen without the taskbar.
#[cfg(windows)]
fn work_area() -> Option<Area> {
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    (ok != 0).then(|| (r.left, r.top, (r.right - r.left) as u32, (r.bottom - r.top) as u32))
}

#[cfg(not(windows))]
fn work_area() -> Option<Area> {
    None
}

fn fit(kept: Option<Place>, work: Area, screens: &[Area], scale: f64) -> Place {
    let most = (
        (work.2 as f64 - FRAME.0 * scale).max(1.),
        (work.3 as f64 - FRAME.1 * scale).max(1.),
    );
    let (w, h) = match kept {
        Some(p) => (p.width as f64, p.height as f64),
        None => (
            (work.2 as f64 * 0.8).clamp(1024. * scale, 1600. * scale),
            (work.3 as f64 * 0.8).clamp(700. * scale, 1000. * scale),
        ),
    };
    // Its title must be where a mouse can take it.
    let seen = |p: &Place| {
        let (x, y) = (p.x + p.width as i32 / 2, p.y + 10);
        screens.iter().any(|s| {
            (s.0..s.0 + s.2 as i32).contains(&x) && (s.1..s.1 + s.3 as i32).contains(&y)
        })
    };
    if let Some(p) = kept.filter(seen) {
        return p;
    }
    let (w, h) = (w.min(most.0), h.min(most.1));
    Place {
        x: work.0 + ((most.0 - w) / 2.) as i32,
        y: work.1 + ((most.1 - h) / 2.) as i32,
        width: w as u32,
        height: h as u32,
        maximized: kept.is_some_and(|p| p.maximized),
    }
}

/// The place to keep: of a maximized window only that it is.
pub fn place(ui: &Launcher, before: Option<Place>) -> Option<Place> {
    let w = ui.window();
    if w.is_minimized() {
        return before;
    }
    let (at, size) = (w.position(), w.size());
    let now = Place { x: at.x, y: at.y, width: size.width, height: size.height, maximized: false };
    Some(match w.is_maximized() {
        true => Place { maximized: true, ..before.unwrap_or(now) },
        false => now,
    })
}

/// A video card without its own driver tells of 0 or 1 Hz, and Slint takes 1 as a second per frame.
#[cfg(windows)]
pub fn keep_pace(ui: &Launcher) -> slint::Timer {
    use slint::{Timer, TimerMode, winit_030::WinitWindowAccessor};
    let clock = Timer::default();
    let ui = ui.as_weak();
    let mut is_bare = false;
    clock.start(TimerMode::Repeated, std::time::Duration::from_millis(16), move || {
        ui.unwrap().window().with_winit_window(|w| {
            if !is_bare {
                is_bare = true;
                keep_bare(w);
            }
            let rate = w.current_monitor().and_then(|m| m.refresh_rate_millihertz());
            if rate.is_some_and(|r| (1..20_000).contains(&r)) {
                w.request_redraw();
            }
        });
    });
    clock
}

/// Without Aero Windows 7 draws its own title over ours whenever the focus comes or goes.
#[cfg(windows)]
fn keep_bare(window: &slint::winit_030::winit::window::Window) {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
    use windows_sys::Win32::{Foundation::*, Graphics::Dwm::*, UI::WindowsAndMessaging::*};
    static BEFORE: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn handle(w: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        unsafe {
            let mut has_aero = 1;
            DwmIsCompositionEnabled(&mut has_aero);
            if has_aero == 0 && message == WM_NCPAINT {
                return 0;
            }
            let before = std::mem::transmute::<isize, WNDPROC>(BEFORE.load(Relaxed));
            if has_aero != 0 || message != WM_NCACTIVATE {
                return CallWindowProcW(before, w, message, a, b);
            }
            // It draws whatever it is asked, but not on a window that isn't seen.
            let style = GetWindowLongPtrW(w, GWL_STYLE);
            SetWindowLongPtrW(w, GWL_STYLE, style & !(WS_VISIBLE as isize));
            let result = CallWindowProcW(before, w, message, a, b);
            SetWindowLongPtrW(w, GWL_STYLE, style);
            result
        }
    }

    let Ok(RawWindowHandle::Win32(h)) = window.window_handle().map(|h| h.as_raw()) else { return };
    let window = h.hwnd.get() as HWND;
    unsafe {
        BEFORE.store(GetWindowLongPtrW(window, GWLP_WNDPROC), Relaxed);
        SetWindowLongPtrW(window, GWLP_WNDPROC, handle as *const () as isize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32, width: u32, height: u32) -> Place {
        Place { x, y, width, height, maximized: false }
    }

    #[test]
    fn first_window() {
        let first = |w, h| fit(None, (0, 0, w, h - 40), &[(0, 0, w, h)], 1.);
        assert_eq!(first(1366, 768), place(128, 0, 1092, 688));
        assert_eq!(first(1920, 1080), place(184, 84, 1536, 832));
        assert_eq!(first(3840, 2160), place(1112, 540, 1600, 1000));
        let large = fit(None, (0, 0, 1920, 1040), &[(0, 0, 1920, 1080)], 1.5);
        assert_eq!(large, place(180, 0, 1536, 980));
    }

    #[test]
    fn kept_place_unless_its_screen_is_gone() {
        let screens = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
        let kept = place(2000, 100, 1200, 900);
        let fits = |screens| fit(Some(kept), (0, 0, 1920, 1040), screens, 1.);
        assert_eq!(fits(&screens), kept);
        assert_eq!(fits(&screens[..1]), place(352, 50, 1200, 900));
    }
}
