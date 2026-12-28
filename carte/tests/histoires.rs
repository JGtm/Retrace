//! The built RetraceMap.dll under its real name, beside a stand-in vise_core.dll
//! that keeps the mark in a save: the recorder's question gets the right answer,
//! and the tracks without a save are put aside.
use RetraceMap::*;
use commun::histoire::{DECIDING, ask};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TICK: Mutex<Option<TickFn>> = Mutex::new(None);
static SCREEN: AtomicBool = AtomicBool::new(false);
static BEGUN: AtomicBool = AtomicBool::new(true);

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
unsafe extern "C" fn add_hud(_: *mut c_void, _: HudFn, _: *mut c_void, _: *mut Handle) -> i32 {
    0
}
unsafe extern "C" fn remove(_: *mut c_void, _: Handle) -> i32 {
    0
}
unsafe extern "C" fn native(_: *mut c_void, id: u64, call: *mut NativeCall) -> i32 {
    let call = unsafe { &mut *call };
    match id {
        0x6F9A64F38E2B40A7 => call.returns[0] = SCREEN.load(Ordering::Relaxed).into(),
        0x6471F11FF69D8A77 => call.returns = [5, 6, 0, 0],
        0x6C660BB25792A0F9 => call.returns = [u64::from(1.0_f32.to_bits()), 0, 0, 0],
        // The counters: as in the game, only the medal of the prologue answers.
        0x37FD10C1898043D5 => {
            let (key, value) = (call.args[0] as *const [u32; 3], call.args[1] as *mut i32);
            if unsafe { *key } == [0x88B7A27F, 0, 0x62131F35] && BEGUN.load(Ordering::Relaxed) {
                unsafe { *value = 1 };
                call.returns[0] = 1;
            }
        }
        _ => {}
    }
    0
}

/// Plays for this long: the map counts real time.
fn play(seconds: f32) {
    let tick = TICK.lock().unwrap().unwrap();
    for _ in 0..(seconds * 20.0) as u32 {
        unsafe { tick(std::ptr::null_mut(), 0.05) };
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn load(path: &std::path::Path) -> *mut c_void {
    let wide: Vec<u16> = path.to_str().unwrap().encode_utf16().chain([0]).collect();
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    assert!(!module.is_null(), "not loaded: {}", path.display());
    module
}

/// A save on the disk, as VODKA writes it, with this mark.
fn save(data: &std::path::Path, mark: &str) {
    let save = data.join(r"7952987A\saves\0009000000000001\00000000-0000\SARC0000~f3a9b4e1a0576c96\v5");
    std::fs::create_dir_all(&save).unwrap();
    let names = ["SARC0000", "SARC0000", "Retrace", "Save Game Data", "Save Game Header"];
    let manifest: Vec<u8> = names.iter().flat_map(|n| [&(n.len() as u32).to_le_bytes(), n.as_bytes()].concat()).collect();
    std::fs::write(save.join("manifest"), manifest).unwrap();
    std::fs::write(save.join("0"), mark).unwrap();
}

#[test]
fn the_recorder_is_told_the_story_of_the_save() {
    let built: PathBuf = std::env::current_exe().unwrap().parent().unwrap().into();
    let core = load(&built.join("vise_core.dll"));
    let dir = std::env::temp_dir().join(format!("retrace-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(built.join("RetraceMap.dll"), dir.join("RetraceMap.asi")).unwrap();
    // Any library does for the recorder: only its place counts.
    std::fs::copy(built.join("vise_core.dll"), dir.join("Retrace.asi")).unwrap();
    load(&dir.join("Retrace.asi"));
    let (data, aside) = (dir.join("data"), dir.join("Retrace-set-aside"));
    save(&data, "RTR1 0000002f 1");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("Retrace-0000002f.trk"), "2f").unwrap();
    std::fs::write(dir.join("Retrace-00000099.trk"), "99").unwrap();
    // SAFETY: The only test of this program; the map is not there yet.
    unsafe { std::env::set_var("LARP_DATA_DIR", &data) };
    assert_eq!(ask(), None, "no map yet");
    let map = load(&dir.join("RetraceMap.asi"));

    let mut table = [0_usize; 24];
    table[0] = size_of_val(&table) | 1 << 32 | 10 << 48;
    table[2] = log as *const () as usize;
    table[3] = add_tick as *const () as usize;
    table[4] = remove as *const () as usize;
    table[8] = native as *const () as usize;
    table[19] = add_hud as *const () as usize;
    table[20] = remove as *const () as usize;
    let table: &'static [usize; 24] = Box::leak(Box::new(table));
    let game_loads: unsafe extern "C" fn(*const u8, usize);
    let payload: unsafe extern "C" fn(*mut u8) -> usize;
    unsafe {
        game_loads = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const u8, usize)>(GetProcAddress(core, c"test_load".as_ptr().cast()));
        payload = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u8) -> usize>(GetProcAddress(core, c"test_payload".as_ptr().cast()));
        let init: unsafe extern "C" fn(*const HostHeader, *mut PluginInfo) -> i32 =
            std::mem::transmute(GetProcAddress(map, c"vise_plugin_init".as_ptr().cast()));
        let mut info: PluginInfo = std::mem::zeroed();
        assert_eq!(init(table.as_ptr().cast(), &mut info), 0);
    }
    let next_save = || {
        let mut out = [0_u8; 64];
        let len = unsafe { payload(out.as_mut_ptr()) };
        String::from_utf8(out[..len].to_vec()).unwrap()
    };

    // An older recorder does not ask: nothing is put in the saves.
    unsafe { game_loads(std::ptr::null(), 0) };
    play(1.0);
    assert_eq!(next_save(), "");
    // This one does. The save has no mark: it is story 0.
    assert_eq!(ask(), Some(DECIDING));
    play(1.0);
    assert_eq!((ask(), next_save().as_str()), (Some(0), ""), "known at once, not written while the game may read again");
    play(5.0);
    assert_eq!(next_save(), "RTR1 00000000 1");
    assert!(dir.join("Retrace-00000099.trk").is_file(), "story 0 is not in the saves yet: nothing moves");
    // A save of another story is loaded.
    unsafe { game_loads(b"RTR1 0000002f 1".as_ptr(), 15) };
    SCREEN.store(true, Ordering::Relaxed);
    play(0.5);
    assert_eq!(ask(), Some(DECIDING));
    SCREEN.store(false, Ordering::Relaxed);
    play(0.5);
    assert_eq!(ask(), Some(0x2F));
    assert_eq!(std::fs::read(dir.join("Retrace-0000002f.trk")).unwrap(), b"2f", "back with its save");
    play(1.0);
    assert_eq!(std::fs::read(aside.join("Retrace-00000099.trk")).unwrap(), b"99", "no save has it");
    assert!(!dir.join("Retrace-00000099.trk").exists());
    // New Game: no save is read, and the prologue is not over.
    BEGUN.store(false, Ordering::Relaxed);
    SCREEN.store(true, Ordering::Relaxed);
    play(0.5);
    SCREEN.store(false, Ordering::Relaxed);
    play(13.0);
    assert_eq!(ask(), Some(DECIDING));
    play(3.0);
    let new = ask().unwrap();
    assert!(new != DECIDING && new != 0 && new != 0x2F, "{new:x}");
    assert_eq!(next_save(), format!("RTR1 {new:08x} 0"));
    let logs = LOGS.lock().unwrap();
    assert!(logs.iter().any(|l| l.contains("nouvelle histoire")) && !logs.iter().any(|l| l.contains("arret apres une erreur")), "{logs:#?}");
    assert!(["Retrace-0000002f.trk repris", "Retrace-00000099.trk mis de cote"].iter().all(|what| logs.iter().any(|l| l.contains(what))), "{logs:#?}");
    let _ = std::fs::remove_dir_all(&dir);
}
