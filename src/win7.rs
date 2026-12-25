//! Stand-ins for what Windows 7 lacks, given to the delay-load helper when it finds none.
use std::ffi::{CStr, c_char, c_void};

type Ptr = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const c_char) -> Ptr;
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

#[unsafe(no_mangle)]
static __pfnDliFailureHook2: unsafe extern "system" fn(u32, *const DelayLoadInfo) -> Ptr = on_fail;

unsafe extern "system" fn on_fail(event: u32, info: *const DelayLoadInfo) -> Ptr {
    let info = unsafe { &*info };
    match event {
        // What is in combase.dll since Windows 8 was in ole32.dll.
        FAIL_LOAD_LIBRARY => unsafe { LoadLibraryA(c"ole32.dll".as_ptr()) },
        FAIL_GET_PROC if info.by_name != 0 => {
            let name = unsafe { CStr::from_ptr(info.name) };
            match name.to_bytes() {
                b"RoOriginateErrorW" => no as Ptr,
                _ => std::ptr::null_mut(),
            }
        }
        _ => std::ptr::null_mut(),
    }
}

unsafe extern "system" fn no() -> i32 {
    0
}
