//! Code shared with the other ViceHook mods of the author (GTA VI story mode, build 1.0.2.1).
//!
//! - the ViceHook exports (sdk/inc/main.h of ViceHook 0.9.0), found at load,
//! - native calls,
//! - the shared settings file, ReglagesMods.ini beside the .asi files.
//!
//! Each mod is its own .asi and declares itself with [`plugin!`]. Its script
//! runs through [`run`]: an internal error stops that mod alone, after it puts
//! back what it changed, and the game carries on.

pub mod histoire;
pub mod reglages;

use std::any::Any;
use std::ffi::{CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress};

pub use windows_sys::Win32::Foundation::TRUE;
pub use windows_sys::Win32::System::SystemServices::{DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH};
pub use windows_sys::Win32::Foundation::HMODULE as Module;

/// Name of the settings file every mod reads, beside the .asi files.
pub const SETTINGS_FILE: &str = "ReglagesMods.ini";

struct Hook {
    script_register: unsafe extern "C" fn(HMODULE, extern "C" fn()),
    script_unregister: unsafe extern "C" fn(HMODULE),
    script_wait: unsafe extern "C" fn(u32),
    native_init: unsafe extern "C" fn(u64),
    native_push64: unsafe extern "C" fn(u64),
    native_call: unsafe extern "C" fn() -> *const u64,
    log_line: unsafe extern "C" fn(*const c_char),
    show_notification: unsafe extern "C" fn(*const c_char),
}

static HOOK: OnceLock<Hook> = OnceLock::new();
static NAME: OnceLock<&'static str> = OnceLock::new();
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

fn bind() -> Option<Hook> {
    let name: Vec<u16> = "ViceHook.dll\0".encode_utf16().collect();
    // SAFETY: A NUL-terminated wide string.
    let module = unsafe { GetModuleHandleW(name.as_ptr()) };
    if module.is_null() {
        return None;
    }
    macro_rules! get {
        ($name:literal) => {{
            // SAFETY: A NUL-terminated export name of a loaded module.
            let f = unsafe { GetProcAddress(module, concat!($name, "\0").as_ptr()) }?;
            // SAFETY: The export has the signature main.h gives it.
            #[allow(clippy::missing_transmute_annotations)]
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f) }
        }};
    }
    Some(Hook {
        script_register: get!("scriptRegister"),
        script_unregister: get!("scriptUnregister"),
        script_wait: get!("scriptWait"),
        native_init: get!("nativeInit"),
        native_push64: get!("nativePush64"),
        native_call: get!("nativeCall"),
        log_line: get!("logLine"),
        show_notification: get!("showNotification"),
    })
}

fn hook() -> &'static Hook {
    HOOK.get().expect("bound in DllMain before the script starts")
}

/// Writes a line to ViceHook.log, starting with the mod's name in brackets.
pub fn log(message: &str) {
    let name = NAME.get().copied().unwrap_or("?");
    if let (Some(h), Ok(text)) = (HOOK.get(), CString::new(format!("[{name}] {message}"))) {
        // SAFETY: ViceHook's logger takes a UTF-8 C string for the duration of the call.
        unsafe { (h.log_line)(text.as_ptr()) };
    }
}

/// Shows a notification in the game.
pub fn notify(message: &str) {
    if let (Some(h), Ok(text)) = (HOOK.get(), CString::new(message)) {
        // SAFETY: As for log.
        unsafe { (h.show_notification)(text.as_ptr()) };
    }
}

/// Gives the frame back to the game. Call it only from the mod's script.
pub fn wait(ms: u32) {
    // SAFETY: Called from our script fiber.
    unsafe { (hook().script_wait)(ms) };
}

/// The settings file of the mods folder.
pub fn settings_path() -> Option<PathBuf> {
    FOLDER.get().map(|dir| dir.join(SETTINGS_FILE))
}

/// The mods folder, where the .asi files are.
pub fn folder() -> Option<&'static Path> {
    FOLDER.get().map(PathBuf::as_path)
}

// ---- Natives: cells of 8 bytes, an entity is two cells (README of ViceHook) ----

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Entity(pub u64, pub u64);

impl Entity {
    pub fn valid(self) -> bool {
        self.0 != 0 || self.1 != 0
    }
}

pub enum Arg {
    Int(i32),
    Bool(bool),
    Float(f32),
    Entity(Entity),
    /// A position: x and y share a cell, z has the next (types.h of ViceHook).
    Vec3([f32; 3]),
    /// One cell as it is: a 32-bit hash, or a pointer.
    Raw(u64),
}

/// The two cells of a Vector3.
pub fn vec3_cells(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

/// A Vector3 from the two cells a native returned.
pub fn vec3_from_cells(cells: [u64; 2]) -> [f32; 3] {
    [f32::from_bits(cells[0] as u32), f32::from_bits((cells[0] >> 32) as u32), f32::from_bits(cells[1] as u32)]
}

/// Calls a native by its id. A missing or faulting native returns zeros.
pub fn call(id: u64, args: &[Arg]) -> [u64; 2] {
    let h = hook();
    // SAFETY: Called from our script fiber, as nativeCall requires. ViceHook
    // guards each call.
    unsafe {
        (h.native_init)(id);
        for arg in args {
            match *arg {
                Arg::Int(v) => (h.native_push64)(v as i64 as u64),
                Arg::Bool(v) => (h.native_push64)(v as u64),
                Arg::Float(v) => (h.native_push64)(v.to_bits() as u64),
                Arg::Entity(e) => {
                    (h.native_push64)(e.0);
                    (h.native_push64)(e.1);
                }
                Arg::Vec3(v) => {
                    let [a, b] = vec3_cells(v);
                    (h.native_push64)(a);
                    (h.native_push64)(b);
                }
                Arg::Raw(v) => (h.native_push64)(v),
            }
        }
        let ret = (h.native_call)();
        if ret.is_null() { [0, 0] } else { [ret.read(), ret.add(1).read()] }
    }
}

pub fn call_int(id: u64, args: &[Arg]) -> i32 {
    call(id, args)[0] as i32
}

pub fn call_bool(id: u64, args: &[Arg]) -> bool {
    call(id, args)[0] & 0xFF != 0
}

pub fn call_float(id: u64, args: &[Arg]) -> f32 {
    f32::from_bits(call(id, args)[0] as u32)
}

pub fn call_entity(id: u64, args: &[Arg]) -> Entity {
    let [a, b] = call(id, args);
    Entity(a, b)
}

pub fn call_vec3(id: u64, args: &[Arg]) -> [f32; 3] {
    vec3_from_cells(call(id, args))
}

// Ids from ViceHook's sdk/inc/natives.h.
const PLAYER_PED_ID: u64 = 0x6471F11FF69D8A77; // [verified-medium]
const DOES_ENTITY_EXIST: u64 = 0xD1F0E9882BD42914;
const GET_IS_LOADING_SCREEN_ACTIVE: u64 = 0x6F9A64F38E2B40A7;

/// The player's ped, or None during a loading screen or before the ped exists.
pub fn player_ped() -> Option<Entity> {
    if call_bool(GET_IS_LOADING_SCREEN_ACTIVE, &[]) {
        return None;
    }
    let [a, b] = call(PLAYER_PED_ID, &[]);
    let ped = Entity(a, b);
    (ped.valid() && call_bool(DOES_ENTITY_EXIST, &[Arg::Entity(ped)])).then_some(ped)
}

// ---- Loading ----

fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut wide = [0_u16; 1024];
    // SAFETY: Windows writes within the buffer.
    let n = unsafe { GetModuleFileNameW(module, wide.as_mut_ptr(), wide.len() as u32) } as usize;
    (n > 0 && n < wide.len()).then(|| PathBuf::from(String::from_utf16_lossy(&wide[..n])))
}

/// The folder of a module already loaded, by its file name. None when it is not loaded.
pub fn folder_of(name: &str) -> Option<PathBuf> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: A plain question to Windows; the name ends with a zero.
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    (!module.is_null()).then(|| module_path(module)).flatten()?.parent().map(PathBuf::from)
}

// ---- The mod's script ----

/// A mod's script, run by [`run`].
pub trait Script {
    /// One frame. `now` counts milliseconds from the script's start.
    fn tick(&mut self, now: u64);
    /// Puts back what the mod changed in the game, after an internal error.
    /// Returns true when all is back (or there was nothing to put back), false
    /// to be called again a second later (no player yet, for instance).
    fn stop(&mut self) -> bool;
}

/// How long a stopped mod keeps trying to put things back: once a second.
const STOP_TRIES: u32 = 300;

/// The text of a panic, for the log.
fn panic_text(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("erreur sans message")
}

/// Logs an internal error and tells the player the mod stopped.
fn report(error: &(dyn Any + Send)) {
    log(&format!("erreur interne : {}. Le mod s'arrete, le jeu continue.", panic_text(error)));
    let name = NAME.get().copied().unwrap_or("Mod");
    notify(&format!("{name} arrete apres une erreur (voir ViceHook.log)"));
}

/// One frame of `script`. On an internal error: logs it and returns false.
/// The error never reaches the game.
pub fn guarded_tick(script: &mut dyn Script, now: u64) -> bool {
    match catch_unwind(AssertUnwindSafe(|| script.tick(now))) {
        Ok(()) => true,
        Err(error) => {
            report(&*error);
            false
        }
    }
}

/// One try of `script.stop()`. True when there is nothing more to try: all is
/// back, or `stop` failed itself (logged).
pub fn guarded_stop(script: &mut dyn Script) -> bool {
    match catch_unwind(AssertUnwindSafe(|| script.stop())) {
        Ok(true) => {
            log("reglages du jeu remis comme avant le mod");
            true
        }
        Ok(false) => false,
        Err(e) => {
            log(&format!("erreur en remettant les reglages du jeu : {}", panic_text(&*e)));
            true
        }
    }
}

/// Runs a mod for the whole game: call it from the mod's `script_main`, with
/// what builds the mod's state (its start is protected too). After an internal
/// error the mod stays stopped; it tries to put things back once a second.
pub fn run<S: Script>(make: impl FnOnce() -> S) -> ! {
    let start = Instant::now();
    let mut script = match catch_unwind(AssertUnwindSafe(make)) {
        Ok(script) => Some(script),
        Err(error) => {
            report(&*error);
            None
        }
    };
    let mut alive = script.is_some();
    let mut tries = 0;
    loop {
        if let Some(s) = script.as_mut() {
            if alive {
                alive = guarded_tick(s, start.elapsed().as_millis() as u64);
            }
            if !alive {
                tries += 1;
                if guarded_stop(s) {
                    script = None;
                } else if tries >= STOP_TRIES {
                    log("reglages du jeu pas remis : pas de joueur pendant 5 minutes");
                    script = None;
                }
            }
        }
        wait(if alive { 0 } else { 1000 });
    }
}

/// Body of DllMain, for [`plugin!`]. Returns 0 to refuse loading without ViceHook.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn dll_main(module: HMODULE, reason: u32, name: &'static str, main: extern "C" fn()) -> i32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            let _ = NAME.set(name);
            // A panic's message and place go to ViceHook.log, not to a console.
            std::panic::set_hook(Box::new(|info| log(&format!("panique : {info}").replace('\n', " ; "))));
            // ViceHook gives a plugin its path in the mods folder, not its temp copy.
            if let Some(dir) = module_path(module).and_then(|p| p.parent().map(PathBuf::from)) {
                let _ = FOLDER.set(dir);
            }
            let Some(h) = bind() else { return 0 };
            let h = HOOK.get_or_init(|| h);
            // SAFETY: ViceHook's documented way to start a plugin script.
            unsafe { (h.script_register)(module, main) };
        }
        DLL_PROCESS_DETACH => {
            if let Some(h) = HOOK.get() {
                // SAFETY: Stops our script before the module goes away (hot reload).
                unsafe { (h.script_unregister)(module) };
            }
        }
        _ => {}
    }
    TRUE
}

/// Declares the mod's DllMain: `commun::plugin!("Horloge", script_main);`
#[macro_export]
macro_rules! plugin {
    ($name:literal, $main:path) => {
        #[unsafe(no_mangle)]
        #[allow(non_snake_case, clippy::not_unsafe_ptr_arg_deref)]
        pub extern "system" fn DllMain(module: $crate::Module, reason: u32, _reserved: *mut ::core::ffi::c_void) -> i32 {
            $crate::dll_main(module, reason, $name, $main)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vector_packs_x_and_y_in_one_cell() {
        let cells = vec3_cells([1.5, -2.0, 30.25]);
        assert_eq!(cells[0] as u32, 1.5_f32.to_bits());
        assert_eq!((cells[0] >> 32) as u32, (-2.0_f32).to_bits());
        assert_eq!(vec3_from_cells(cells), [1.5, -2.0, 30.25]);
    }

    struct Fails {
        ticks: u32,
        stopped: u32,
        fail_at: u32,
    }

    impl Script for Fails {
        fn tick(&mut self, _now: u64) {
            self.ticks += 1;
            assert!(self.ticks != self.fail_at, "erreur de test");
        }
        fn stop(&mut self) -> bool {
            self.stopped += 1;
            self.stopped >= 2 // no player at the first try
        }
    }

    #[test]
    fn an_internal_error_stops_the_mod_then_it_puts_things_back() {
        let mut s = Fails { ticks: 0, stopped: 0, fail_at: 3 };
        assert!(guarded_tick(&mut s, 0));
        assert!(guarded_tick(&mut s, 1));
        assert!(!guarded_tick(&mut s, 2));
        assert!(!guarded_stop(&mut s));
        assert!(guarded_stop(&mut s));
        assert_eq!((s.ticks, s.stopped), (3, 2));
    }

    #[test]
    fn an_error_while_putting_things_back_is_contained_too() {
        struct Both;
        impl Script for Both {
            fn tick(&mut self, _now: u64) {
                panic!("tick");
            }
            fn stop(&mut self) -> bool {
                panic!("stop");
            }
        }
        assert!(!guarded_tick(&mut Both, 0));
        assert!(guarded_stop(&mut Both));
    }

    #[test]
    fn panic_text_reads_both_kinds_of_message() {
        let a: Box<dyn Any + Send> = Box::new("fixe");
        let b: Box<dyn Any + Send> = Box::new(String::from("formate"));
        let c: Box<dyn Any + Send> = Box::new(3_u8);
        assert_eq!((panic_text(&*a), panic_text(&*b), panic_text(&*c)), ("fixe", "formate", "erreur sans message"));
    }
}
