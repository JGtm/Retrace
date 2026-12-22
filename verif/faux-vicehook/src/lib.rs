//! A stand-in for ViceHook.dll, for `verif-chargement` only: never put it in
//! the game's mods folder.
//!
//! It exports what the mods take from ViceHook 0.9.0 and runs each script on a
//! thread of its own. Each native answers with the value of the variable
//! `VERIF_NATIFS` (0 by default), except the loading screen, which says no, so
//! the mods see a player and run their real code. After `VERIF_IMAGES` frames
//! (300 by default) a script stops in `scriptWait` and is counted as done.
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

static REGISTERED: AtomicUsize = AtomicUsize::new(0);
static DONE: AtomicUsize = AtomicUsize::new(0);
static ENDED: AtomicUsize = AtomicUsize::new(0);
static ERRORS: AtomicUsize = AtomicUsize::new(0);
static CURRENT: AtomicU64 = AtomicU64::new(0);
static RESULT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

const GET_IS_LOADING_SCREEN_ACTIVE: u64 = 0x6F9A64F38E2B40A7;

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

thread_local! {
    static FRAMES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: The mods pass NUL-terminated strings.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Scripts registered, scripts that ran all their frames, scripts whose main
/// returned by itself (a mod that finds nothing to do may stop), and internal
/// errors the mods logged (a mod stopped by one still runs its frames).
#[unsafe(no_mangle)]
pub extern "C" fn verifCounts(registered: *mut usize, done: *mut usize, ended: *mut usize, errors: *mut usize) {
    // SAFETY: The test program passes four valid pointers.
    unsafe {
        *registered = REGISTERED.load(Ordering::Acquire);
        *done = DONE.load(Ordering::Acquire);
        *ended = ENDED.load(Ordering::Acquire);
        *errors = ERRORS.load(Ordering::Acquire);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn scriptRegister(_module: *mut c_void, main: extern "C" fn()) {
    REGISTERED.fetch_add(1, Ordering::AcqRel);
    // ViceHook runs a script as a fiber with the default 1 MiB stack.
    let _ = std::thread::Builder::new().stack_size(1 << 20).spawn(move || {
        main();
        ENDED.fetch_add(1, Ordering::AcqRel);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn scriptUnregister(_module: *mut c_void) {}

#[unsafe(no_mangle)]
pub extern "C" fn scriptWait(_ms: u32) {
    let frames = FRAMES.with(|f| {
        f.set(f.get() + 1);
        f.get()
    });
    if frames == setting("VERIF_IMAGES", 300) {
        DONE.fetch_add(1, Ordering::AcqRel);
    }
    if frames >= setting("VERIF_IMAGES", 300) {
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn nativeInit(id: u64) {
    CURRENT.store(id, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "C" fn nativePush64(_cell: u64) {}

#[unsafe(no_mangle)]
pub extern "C" fn nativeCall() -> *const u64 {
    let value = if CURRENT.load(Ordering::Acquire) == GET_IS_LOADING_SCREEN_ACTIVE { 0 } else { setting("VERIF_NATIFS", 0) };
    for cell in &RESULT {
        cell.store(value, Ordering::Release);
    }
    RESULT.as_ptr().cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn nativeExists(_id: u64) -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn logLine(line: *const c_char) {
    let line = text(line);
    // The words commun and Native Settings write once per internal error.
    if line.contains("erreur interne") {
        ERRORS.fetch_add(1, Ordering::AcqRel);
    }
    println!("  log : {line}");
}

#[unsafe(no_mangle)]
pub extern "C" fn showNotification(line: *const c_char) {
    println!("  notification : {}", text(line));
}

#[unsafe(no_mangle)]
pub extern "C" fn getGameVersion() -> u32 {
    0
}

/// ViceHook 0.9.0 (0xMMmmpp).
#[unsafe(no_mangle)]
pub extern "C" fn getHookVersion() -> u32 {
    0x900
}

#[unsafe(no_mangle)]
pub extern "C" fn getGameBase() -> *mut c_void {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn keyboardHandlerRegister(_handler: *const c_void) {}

#[unsafe(no_mangle)]
pub extern "C" fn blockGameInput(_what: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn drawRect(_x: f32, _y: f32, _w: f32, _h: f32, _colour: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn drawText(_text: *const c_char, _x: f32, _y: f32, _size: f32, _colour: u32, _align: i32) {}
