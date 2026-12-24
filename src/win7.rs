//! Stand-ins for the functions Windows 7 lacks, given to the delay-load helper when it finds none.
use std::{
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
};

type Ptr = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const c_char) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const c_char) -> Ptr;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(hwnd: Ptr) -> Ptr;
    fn ReleaseDC(hwnd: Ptr, dc: Ptr) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: Ptr, index: i32) -> i32;
}

/// `DelayLoadInfo` of delayimp.h.
#[repr(C)]
struct DelayLoadInfo {
    size: u32,
    descriptor: *const c_void,
    iat: *mut Ptr,
    dll: *const c_char,
    by_name: i32,
    name: *const c_char,
    module: Ptr,
    found: Ptr,
    error: u32,
}

const FAIL_LOAD_LIBRARY: u32 = 3;
const FAIL_GET_PROC: u32 = 4;
const REGDB_E_CLASSNOTREG: i32 = 0x80040154_u32 as i32;

#[unsafe(no_mangle)]
static __pfnDliFailureHook2: unsafe extern "system" fn(u32, *const DelayLoadInfo) -> Ptr = on_fail;

unsafe extern "system" fn on_fail(event: u32, info: *const DelayLoadInfo) -> Ptr {
    let info = unsafe { &*info };
    match event {
        // Any module will do: the function is then not found in it and comes from below.
        FAIL_LOAD_LIBRARY => unsafe { LoadLibraryA(c"ole32.dll".as_ptr()) },
        FAIL_GET_PROC if info.by_name != 0 => {
            let name = unsafe { CStr::from_ptr(info.name) };
            match name.to_bytes() {
                b"GetDpiForWindow" => dpi_for_window as Ptr,
                b"GetDpiForMonitor" => dpi_for_monitor as Ptr,
                b"GetSystemMetricsForDpi" => system_metrics_for_dpi as Ptr,
                b"RoGetActivationFactory" => activation_factory as Ptr,
                b"RoOriginateErrorW" => zero as Ptr,
                // They came with Windows 8; callers take a zero for a failure.
                b"RegisterSuspendResumeNotification"
                | b"UnregisterSuspendResumeNotification"
                | b"GetPointerType" => zero as Ptr,
                b"CoIncrementMTAUsage" => not_implemented as Ptr,
                _ => unsafe { GetProcAddress(LoadLibraryA(c"ole32.dll".as_ptr()), info.name) },
            }
        }
        _ => null_mut(),
    }
}

/// Windows 7 has one DPI for all monitors.
fn system_dpi() -> u32 {
    const LOGPIXELSX: i32 = 88;
    unsafe {
        let dc = GetDC(null_mut());
        let dpi = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(null_mut(), dc);
        dpi as u32
    }
}

unsafe extern "system" fn dpi_for_window(_: Ptr) -> u32 {
    system_dpi()
}

unsafe extern "system" fn dpi_for_monitor(_: Ptr, _: i32, x: *mut u32, y: *mut u32) -> i32 {
    unsafe {
        *x = system_dpi();
        *y = *x;
    }
    0
}

unsafe extern "system" fn system_metrics_for_dpi(index: i32, _: u32) -> i32 {
    unsafe { GetSystemMetrics(index) }
}

unsafe extern "system" fn activation_factory(_: Ptr, _: Ptr, factory: *mut *const c_void) -> i32 {
    unsafe { *factory = null() };
    REGDB_E_CLASSNOTREG
}

unsafe extern "system" fn not_implemented() -> i32 {
    0x80004001_u32 as i32
}

unsafe extern "system" fn zero() -> usize {
    0
}
