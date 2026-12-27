//! Loads the built RetraceMap.dll as VISE does and runs it with a fake VISE.
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use RetraceMap::*;

static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TICK: Mutex<Option<TickFn>> = Mutex::new(None);
static HUD: Mutex<Option<HudFn>> = Mutex::new(None);
static REMOVED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static COORDS_READ: AtomicU32 = AtomicU32::new(0);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

unsafe extern "C" fn log(_: *mut c_void, _: i32, t: StrView) {
    let bytes = unsafe { std::slice::from_raw_parts(t.data, t.len) };
    LOGS.lock().unwrap().push(String::from_utf8(bytes.to_vec()).unwrap());
}
unsafe extern "C" fn add_tick(_: *mut c_void, f: TickFn, _: *mut c_void, h: *mut Handle) -> i32 {
    *TICK.lock().unwrap() = Some(f);
    unsafe { *h = Handle { id: 7, generation: 1 } };
    0
}
unsafe extern "C" fn add_hud(_: *mut c_void, f: HudFn, _: *mut c_void, h: *mut Handle) -> i32 {
    *HUD.lock().unwrap() = Some(f);
    unsafe { *h = Handle { id: 9, generation: 1 } };
    0
}
unsafe extern "C" fn remove(_: *mut c_void, h: Handle) -> i32 {
    REMOVED.lock().unwrap().push(h.id);
    0
}
unsafe extern "C" fn native(_: *mut c_void, id: u64, call: *mut NativeCall) -> i32 {
    let call = unsafe { &mut *call };
    match id {
        0x6471F11FF69D8A77 => call.returns = [5, 6, 0, 0],
        0x6C660BB25792A0F9 => {
            assert_eq!((call.arg_count, &call.args[..3]), (3, &[5, 6, 1][..]));
            call.returns = [u64::from(1.0_f32.to_bits()), 0, 0, 0];
            COORDS_READ.fetch_add(1, Ordering::Relaxed);
        }
        _ => {}
    }
    0
}
unsafe extern "C" fn rect(_: *mut c_void, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
    panic!("nothing to draw here");
}
unsafe extern "C" fn outline(_: *mut c_void, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
    panic!("nothing to draw here");
}
unsafe extern "C" fn text(_: *mut c_void, _: f32, _: f32, _: StrView, _: f32, _: i32, _: f32, _: f32, _: f32, _: f32, _: i32) {
    panic!("nothing to draw here");
}
unsafe extern "C" fn measure(_: *mut c_void, _: StrView, _: f32, _: i32, _: *mut f32, _: *mut f32) {
    panic!("nothing to measure here");
}

#[test]
fn vise_loads_it_runs_it_and_unloads_it() {
    let folder: PathBuf = std::env::current_exe().unwrap().parent().unwrap().into();
    let dll = folder.join("RetraceMap.dll");
    let wide: Vec<u16> = dll.to_str().unwrap().encode_utf16().chain([0]).collect();
    let mut table = [0_usize; 24];
    table[0] = size_of_val(&table) | 1 << 32 | 10 << 48;
    table[2] = log as *const () as usize;
    table[3] = add_tick as *const () as usize;
    table[4] = remove as *const () as usize;
    table[8] = native as *const () as usize;
    table[19] = add_hud as *const () as usize;
    table[20] = remove as *const () as usize;
    let table = std::hint::black_box(table);
    // As in the game, where it is there before the mods.
    let vulkan = std::env::var("RETRACE_TEST_VULKAN_LOADED").is_ok_and(|v| v == "1")
        && !unsafe { LoadLibraryW("vulkan-1.dll\0".encode_utf16().collect::<Vec<_>>().as_ptr()) }.is_null();
    unsafe {
        let module = LoadLibraryW(wide.as_ptr());
        assert!(!module.is_null(), "not loaded: {}", dll.display());
        let init = GetProcAddress(module, c"vise_plugin_init".as_ptr().cast());
        let stop = GetProcAddress(module, c"vise_plugin_shutdown".as_ptr().cast());
        assert!(!init.is_null() && !stop.is_null());
        let init: unsafe extern "C" fn(*const HostHeader, *mut PluginInfo) -> i32 = std::mem::transmute(init);
        let stop: unsafe extern "C" fn(*const HostHeader) = std::mem::transmute(stop);
        let host = table.as_ptr().cast::<HostHeader>();
        let mut info: PluginInfo = std::mem::zeroed();
        assert_eq!(init(host, &mut info), 0);
        let name = std::slice::from_raw_parts(info.name.data, info.name.len);
        assert_eq!((name, info.size), (&b"RetraceMap"[..], 56));

        let tick = TICK.lock().unwrap().unwrap();
        for _ in 0..60 {
            tick(std::ptr::null_mut(), 1.0 / 60.0);
        }
        assert!((3..=4).contains(&COORDS_READ.load(Ordering::Relaxed)), "read four times a second");

        // This program is not the game: nothing is drawn, and it is said once.
        let api = DrawApi {
            size: size_of::<DrawApi>() as u32,
            ctx: std::ptr::null_mut(),
            width: 1920.0,
            height: 1200.0,
            rect,
            rect_outline: outline,
            line: rect,
            text_scaled: [0; 2],
            text,
            measure,
        };
        let hud = HUD.lock().unwrap().unwrap();
        for _ in 0..10 {
            hud(std::ptr::null_mut(), &api);
        }
        stop(host);
        hud(std::ptr::null_mut(), &api); // a late call does no harm
    }
    assert_eq!(*REMOVED.lock().unwrap(), [9, 7]);
    let logs = LOGS.lock().unwrap();
    let mut expected = vec!["demarree", "version du jeu inconnue"];
    if std::env::var("RETRACE_VULKAN").is_ok_and(|v| v == "1") {
        expected.insert(1, if vulkan { "VISE ne dessine pas : le trajet est dessine avec Vulkan" } else { "Vulkan non plus : absent" });
    }
    assert_eq!(logs.len(), expected.len(), "{logs:?}");
    assert!(logs.iter().zip(expected).all(|(line, part)| line.contains(part)), "{logs:?}");
}

/// The same, asked to draw without VISE: on Windows it does so only then.
#[test]
fn asked_to_it_takes_over_with_vulkan() {
    for (value, loaded) in [("1", "1"), ("1", "0"), ("0", "1")] {
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "vise_loads_it_runs_it_and_unloads_it"])
            .env("RETRACE_VULKAN", value)
            .env("RETRACE_TEST_VULKAN_LOADED", loaded)
            .output()
            .unwrap();
        assert!(done.status.success(), "{value} {loaded}: {}", String::from_utf8_lossy(&done.stdout));
    }
}
