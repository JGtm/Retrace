//! RetraceMap: shows the track recorded by Retrace on the pause menu's map,
//! and replays it, on demand. A VISE extension (plugins\RetraceMap.asi).
//!
//! On the map, with Y (or the T key) held: show the track, then play it; after
//! the end, hide it. During the replay a short press pauses; held, the speed
//! goes up step by step, and stays when let go. X (or the G key) held, during
//! the replay only: the speed goes down.
//! The rest of the time a short press of Y is the game's, which takes one's
//! partner along with it on some missions.
//!
//! Settings in ReglagesMods.ini, also in the game's Settings, Mods tab:
//! - trajet_trace: 0 turns all this off;
//! - trajet_animation: 1 plays as soon as the track is shown;
//! - trajet_vitesse: how many times faster than in the game, 0 to fit the
//!   whole track in 45 seconds;
//! - trajet_epaisseur: times the usual width of the line, 0.5 to 2;
//! - trajet_periode: the part of the track shown: `tout`, `session` (since the
//!   game was started) or a number of hours of play, up to now;
//! - trajet_personnage_joue: 1 shows only the way of the character being
//!   played, 0 both, each in a colour.

// VISE shows the file's name: RetraceMap.asi.
#![allow(non_snake_case)]

pub mod affichage;
pub mod barre;
pub mod cadrage;
pub mod dessin;
pub mod histoire;
pub mod jeu;
pub mod lecteur;
pub mod lecture;
pub mod rangement;
pub mod retenue;
pub mod vehicules;
pub mod voile;
pub mod vulkan;
/// The file format, shared with the recorder. Not taken from the `retrace`
/// crate: that one brings a DllMain of its own, for ViceHook.
#[path = "../../enregistreur/src/track.rs"]
#[allow(dead_code)]
pub mod track;

use affichage::{Display, Tail};
use barre::{Atlas, Shown};
use affichage::Input;
use cadrage::Memory;
use commun::histoire::DECIDING;
use dessin::{Canvas, Colour};
use histoire::{Look, Stories};
use jeu::{Answer, Painter};
use rangement::Done;
use std::ffi::c_void;
use std::hash::{BuildHasher, RandomState};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Instant, SystemTime};
use track::Who;

const OK: i32 = 0;
const ERR_INVALID_ARG: i32 = 1;
const ERR_ABI_MISMATCH: i32 = 2;
const LOG_INFO: i32 = 2;
const LOG_ERROR: i32 = 4;

// Places in VISE's function table (sdk/include/vise.h, ABI 1.8 and later).
const OFF_LOG: usize = 16;
const OFF_REGISTER_TICK: usize = 24;
const OFF_UNREGISTER_TICK: usize = 32;
const OFF_INVOKE_NATIVE: usize = 64;
const OFF_REGISTER_HUD: usize = 152;
const OFF_UNREGISTER_HUD: usize = 160;

const GET_IS_LOADING_SCREEN_ACTIVE: u64 = 0x6F9A64F38E2B40A7;
const PLAYER_PED_ID: u64 = 0x6471F11FF69D8A77;
const GET_ENTITY_COORDS: u64 = 0x6C660BB25792A0F9;
const GET_PLAYER_CHARACTER_HASH: u64 = 0x6BB683FC651CCE47;
const GET_CURRENT_LANGUAGE: u64 = 0x397CA033246E825A;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D157829F6B52FE; // [corroborated] as in the recorder
const STAT_ID_GET_INT: u64 = 0x37FD10C1898043D5;
/// The game's counters of a mission (tries, times finished, best medal), and
/// the prologue. In every game seen so far the last one said 1.
const COUNTERS: [u32; 3] = [0x5A13_AC35, 0x6F7F_6305, 0x88B7_A27F];
const PROLOGUE: u32 = 0x6213_1F35;
/// Its answer when the game is in French (seen in game on 21/12/2026).
const LANGUAGE_FRENCH: u32 = 0xAA17_6149;
/// The game stood still for this long, in milliseconds: it was loading.
const STILL: u64 = 1_500;
/// The player's position is read this often, in seconds.
const READ_EVERY: f64 = 0.25;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct StrView {
    pub data: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Handle {
    pub id: u32,
    pub generation: u32,
}

#[repr(C)]
pub struct HostHeader {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub ctx: *mut c_void,
}

#[repr(C)]
pub struct PluginInfo {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub name: StrView,
    pub version: StrView,
    pub author: StrView,
}

#[repr(C)]
pub struct NativeCall {
    pub size: u32,
    pub arg_count: u32,
    pub return_count: u32,
    pub flags: u32,
    pub args: [u64; 32],
    pub returns: [u64; 4],
}

/// The start of VISE's drawing table: what is used here.
#[repr(C)]
pub struct DrawApi {
    pub size: u32,
    pub ctx: *mut c_void,
    pub width: f32,
    pub height: f32,
    pub rect: RectFn,
    pub rect_outline: OutlineFn,
    pub line: LineFn,
    /// draw_text and measure_text, not used.
    pub text_scaled: [usize; 2],
    pub text: TextFn,
    pub measure: MeasureFn,
}

pub type LogFn = unsafe extern "C" fn(*mut c_void, i32, StrView);
pub type TickFn = unsafe extern "C" fn(*mut c_void, f64);
pub type HudFn = unsafe extern "C" fn(*mut c_void, *const DrawApi);
pub type RegisterFn<F> = unsafe extern "C" fn(*mut c_void, F, *mut c_void, *mut Handle) -> i32;
pub type UnregisterFn = unsafe extern "C" fn(*mut c_void, Handle) -> i32;
pub type NativeFn = unsafe extern "C" fn(*mut c_void, u64, *mut NativeCall) -> i32;
pub type RectFn = unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32);
pub type OutlineFn = unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32);
pub type LineFn = unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32);
pub type TextFn = unsafe extern "C" fn(*mut c_void, f32, f32, StrView, f32, i32, f32, f32, f32, f32, i32);
pub type MeasureFn = unsafe extern "C" fn(*mut c_void, StrView, f32, i32, *mut f32, *mut f32);
type PadFn = unsafe extern "system" fn(u32, *mut [u16; 8]) -> u32;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn K32EnumProcessModules(process: *mut c_void, modules: *mut u64, len: u32, needed: *mut u32) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn ReadProcessMemory(process: *mut c_void, from: *const c_void, to: *mut c_void, len: usize, read: *mut usize) -> i32;
}

static HOST: AtomicUsize = AtomicUsize::new(0);
/// Set by an internal error: nothing runs any more, the game goes on.
static STOPPED: AtomicBool = AtomicBool::new(false);
static HANDLES: Mutex<(Option<Handle>, Option<Handle>)> = Mutex::new((None, None));
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static TAIL: LazyLock<Mutex<Tail>> = LazyLock::new(Mutex::default);
/// The language of the game, see `GET_CURRENT_LANGUAGE`.
static FRENCH: AtomicBool = AtomicBool::new(false);
static SINCE_READ: Mutex<f64> = Mutex::new(0.0);
/// The game's letters and buttons, once VISE has them.
static ATLAS: OnceLock<Box<Atlas>> = OnceLock::new();
/// How many more times to ask VISE for them.
static ATLAS_TRIES: AtomicU32 = AtomicU32::new(2400);
/// The font last drawn with, to log a change: 0 none yet, 1 VISE's, 2 the game's.
static FONT_DRAWN: AtomicU8 = AtomicU8::new(0);
/// The recorder was found, see `find_recorder`.
static RECORDER: AtomicBool = AtomicBool::new(false);
/// When VISE last called, in milliseconds since START.
static CALLED: AtomicU64 = AtomicU64::new(0);
static STORIES: LazyLock<Mutex<Stories>> = LazyLock::new(Mutex::default);
/// The answer to the recorder, see `retrace_story`.
static STORY: AtomicU64 = AtomicU64::new(DECIDING);
/// The recorder asked: it keeps a file per story. An older one does not.
static STORY_ASKED: AtomicBool = AtomicBool::new(false);
/// The tracks without a save are being put aside, see `rangement`. Apart from
/// the game, which never waits for the disk.
static TIDYING: Mutex<Option<JoinHandle<Done>>> = Mutex::new(None);
/// Once per game is enough, and a few failures too.
static TIDY_LEFT: AtomicU8 = AtomicU8::new(3);
/// When VISE last asked to draw, in milliseconds since START. 0: never.
static HUD_ASKED: AtomicU64 = AtomicU64::new(0);
/// When the game was first seen being played, in the same way.
static PLAYED: AtomicU64 = AtomicU64::new(0);
/// Drawing without VISE was tried, or is not wanted.
static VULKAN_TRIED: AtomicBool = AtomicBool::new(false);
/// Where the game is in memory was logged.
static PLACE_SAID: AtomicBool = AtomicBool::new(false);
/// The mods folder is beside the game's program, like VISE's plugins folder.
static DISPLAY: LazyLock<Mutex<Display>> = LazyLock::new(|| {
    let game = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("mods")));
    Mutex::new(Display::new(game.unwrap_or_else(|| "mods".into())))
});

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn view(s: &str) -> StrView {
    StrView { data: s.as_ptr(), len: s.len() }
}

/// A function of VISE's table with VISE's context. None when stopped, or when this VISE does not have it.
fn host_fn<T: Copy>(off: usize) -> Option<(T, *mut c_void)> {
    let host = HOST.load(Ordering::Acquire) as *const HostHeader;
    // SAFETY: `host` is null or the table VISE gave, valid until shutdown,
    // which clears HOST; its size says which places exist. T is the type
    // vise.h gives to the function at `off`.
    unsafe {
        if host.is_null() || ((*host).size as usize) < off + size_of::<usize>() {
            return None;
        }
        let place = host.cast::<u8>().add(off).cast::<usize>();
        (place.read_unaligned() != 0).then(|| (place.cast::<T>().read_unaligned(), (*host).ctx))
    }
}

fn log(level: i32, text: &str) {
    if let Some((f, ctx)) = host_fn::<LogFn>(OFF_LOG) {
        // SAFETY: VISE copies the text during the call.
        unsafe { f(ctx, level, view(&format!("[RetraceMap] {text}"))) };
    }
}

/// Runs `f`; an internal error stops this extension alone.
fn guarded(f: impl FnOnce()) {
    if STOPPED.load(Ordering::Relaxed) {
        return;
    }
    if let Err(error) = catch_unwind(AssertUnwindSafe(f)) {
        STOPPED.store(true, Ordering::Relaxed);
        let why = error.downcast_ref::<String>().map(String::as_str).or(error.downcast_ref::<&str>().copied());
        log(LOG_ERROR, &format!("arret apres une erreur : {}", why.unwrap_or("inconnue")));
    }
}

/// The game's own memory. Windows checks each read: a bad address gives
/// false, not a crash.
struct Own;

impl Memory for Own {
    fn read(&self, address: u64, out: &mut [u8]) -> bool {
        let mut read = 0;
        // SAFETY: Windows writes at most `out.len()` bytes in `out`, and refuses an unreadable source.
        let ok = unsafe {
            ReadProcessMemory(GetCurrentProcess(), address as *const c_void, out.as_mut_ptr().cast(), out.len(), &mut read)
        };
        ok != 0 && read == out.len()
    }

    fn modules(&self) -> Vec<u64> {
        let mut list = vec![0_u64; 1024];
        loop {
            let (len, mut needed) = ((list.len() * size_of::<u64>()) as u32, 0);
            // SAFETY: Windows writes at most `len` bytes in `list`.
            if unsafe { K32EnumProcessModules(GetCurrentProcess(), list.as_mut_ptr(), len, &mut needed) } == 0 {
                return Vec::new();
            }
            list.resize(needed as usize / size_of::<u64>(), 0);
            if needed <= len {
                return list;
            }
        }
    }
}

const KEY_T: i32 = 0x54;
const KEY_G: i32 = 0x47;
/// XInput's X and Y.
const PAD_X: u16 = 0x4000;
const PAD_Y: u16 = 0x8000;
/// Asking for a pad that is not there is slow: one try this often, in seconds.
const PAD_SEARCH: f64 = 1.0;

/// The pad that answered last, and when to look for one again.
static PAD: Mutex<(Option<u32>, f64)> = Mutex::new((None, 0.0));
static XINPUT: LazyLock<Option<PadFn>> = LazyLock::new(|| {
    let name: Vec<u16> = "xinput1_4.dll".encode_utf16().chain([0]).collect();
    // SAFETY: A system library, already loaded when the game reads a pad with
    // it; the type is that of XInputGetState, whose state is 16 bytes.
    unsafe {
        let module = LoadLibraryW(name.as_ptr());
        let f = if module.is_null() { module } else { GetProcAddress(module, c"XInputGetState".as_ptr().cast()) };
        (!f.is_null()).then(|| std::mem::transmute::<*mut c_void, PadFn>(f))
    }
});

/// The buttons down on the pad. None without a pad.
fn pad(now: f64) -> Option<u16> {
    let get = (*XINPUT)?;
    let ask = |slot: u32| {
        let mut state = [0_u16; 8]; // a counter (32 bits), the buttons, the sticks
        // SAFETY: `state` has the size of XINPUT_STATE. Its counter wants an
        // alignment of 4, which x64 does not need.
        (unsafe { get(slot, &mut state) } == 0).then_some(state[2])
    };
    let mut known = lock(&PAD);
    if let Some(buttons) = known.0.and_then(ask) {
        return Some(buttons);
    }
    known.0 = None;
    if now < known.1 {
        return None;
    }
    known.1 = now + PAD_SEARCH;
    known.0 = (0..4).find(|&slot| ask(slot).is_some());
    known.0.and_then(ask)
}

/// Y or T and X or G, down or not, and which of them to show. Never down when another window is in front.
fn buttons(now: f64) -> Input {
    let mut process = 0;
    // SAFETY: Plain questions to Windows; a null window is accepted.
    let (ours, key_t, key_g) = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        (process == std::process::id(), GetAsyncKeyState(KEY_T) < 0, GetAsyncKeyState(KEY_G) < 0)
    };
    let pad = pad(now);
    let on = |which: u16| pad.is_some_and(|buttons| buttons & which != 0);
    // An X the game sees too would place a marker: it is then left alone.
    let two = pad.is_none() || retenue::ready();
    Input {
        main: ours && (key_t || on(PAD_Y)),
        pad: on(PAD_Y) && retenue::ready(),
        second: ours && (key_g || (two && on(PAD_X))),
        two,
        shown: if pad.is_some() { Shown::Pad } else { Shown::Keys },
        away: !ours,
    }
}

/// `font` is there when the game's letters can be drawn.
struct Overlay<'a> {
    api: &'a DrawApi,
    font: Option<(&'static Atlas, Painter)>,
}

const SEMIBOLD: i32 = 1;

impl Canvas for Overlay<'_> {
    fn line(&mut self, a: [f32; 2], b: [f32; 2], [r, g, bl, al]: Colour, thickness: f32) {
        // SAFETY: The table is valid during VISE's drawing callback, the only place an Overlay is made.
        unsafe { (self.api.line)(self.api.ctx, a[0], a[1], b[0], b[1], r, g, bl, al, thickness) };
    }

    // VISE has no circle: a square with corners rounded all the way is one.
    fn disc(&mut self, c: [f32; 2], radius: f32, [r, g, b, a]: Colour) {
        let side = radius * 2.0;
        // SAFETY: As for line.
        unsafe { (self.api.rect)(self.api.ctx, c[0] - radius, c[1] - radius, side, side, r, g, b, a, radius) };
    }

    fn ring(&mut self, c: [f32; 2], radius: f32, [r, g, b, a]: Colour, thickness: f32) {
        let side = radius * 2.0;
        // SAFETY: As for line.
        unsafe {
            (self.api.rect_outline)(self.api.ctx, c[0] - radius, c[1] - radius, side, side, r, g, b, a, radius, thickness);
        }
    }

    fn rect(&mut self, [x, y, w, h]: [f32; 4], [r, g, b, a]: Colour, rounding: f32) {
        // SAFETY: As for line.
        unsafe { (self.api.rect)(self.api.ctx, x, y, w, h, r, g, b, a, rounding) };
    }

    fn text(&mut self, at: [f32; 2], text: &str, size: f32, [r, g, b, a]: Colour) {
        const LEFT: i32 = 0;
        // SAFETY: As for line; VISE reads the text during the call.
        unsafe { (self.api.text)(self.api.ctx, at[0], at[1], view(text), size, SEMIBOLD, r, g, b, a, LEFT) };
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        let (mut width, mut height) = (0.0, 0.0);
        // SAFETY: As for text; VISE writes both during the call.
        unsafe { (self.api.measure)(self.api.ctx, view(text), size, SEMIBOLD, &mut width, &mut height) };
        width
    }

    fn atlas(&self) -> Option<&'static Atlas> {
        self.font.as_ref().map(|f| f.0)
    }

    fn image(&mut self, atlas: &Atlas, place: [f32; 4], from: [f32; 4], colour: Colour) {
        if let Some((_, painter)) = &self.font {
            painter.draw(atlas, place, from, colour);
        }
    }
}

unsafe extern "C" fn on_hud(_user: *mut c_void, draw: *const DrawApi) {
    guarded(|| {
        // SAFETY: Null or VISE's table, valid during this call.
        let Some(api) = (unsafe { draw.as_ref() }) else { return };
        if (api.size as usize) < size_of::<DrawApi>() || !(api.width > 1.0 && api.height > 1.0) {
            return;
        }
        HUD_ASKED.store(milliseconds(), Ordering::Relaxed);
        // A dot nobody sees says whether VISE has the picture ready to draw.
        let font = ATLAS.get().map(|atlas| &**atlas).zip(Painter::new());
        let font = font.filter(|(atlas, painter)| painter.draw(atlas, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0; 4]));
        if ATLAS.get().is_some() && FONT_DRAWN.swap(1 + u8::from(font.is_some()), Ordering::Relaxed) != 1 + u8::from(font.is_some()) {
            let which = if font.is_some() { "celle du jeu" } else { "celle de VISE, qui refuse les lettres du jeu" };
            log(LOG_INFO, &format!("police dessinee : {which}"));
        }
        frame([api.width, api.height], &mut Overlay { api, font });
    });
}

/// Draws one frame, asked for by VISE or, without it, by `vulkan`.
fn frame(screen: [f32; 2], canvas: &mut dyn Canvas) {
    let before = Instant::now();
    let mut display = lock(&DISPLAY);
    display.french = FRENCH.load(Ordering::Relaxed);
    let now = START.elapsed().as_secs_f64();
    let line = display.frame(&Own, now, screen, canvas, &|| buttons(now), |f| f(&lock(&TAIL)));
    let place = display.game();
    // A pad only the game can read keeps its buttons: here they would do nothing.
    let ours = display.map_open() && lock(&PAD).0.is_some();
    if let Some(base) = place.filter(|_| ours) {
        retenue::prepare(&Own, base);
    }
    retenue::keep(display.keeps().map(|kept| kept && ours));
    if display.for_the_game() && ours {
        retenue::tap();
        log(LOG_INFO, "appui court sur Y : rendu au jeu");
    }
    display.took(before.elapsed().as_secs_f64());
    drop(display);
    if let Some(base) = place
        && !PLACE_SAID.swap(true, Ordering::Relaxed)
    {
        log(LOG_INFO, &format!("jeu trouve en {base:#x}"));
    }
    match retenue::news() {
        Some(Ok(())) => log(LOG_INFO, "touches : X reserve a la lecture quand elle tourne, Y maintenu reserve au trajet"),
        Some(Err(why)) => log(LOG_INFO, &format!("touches : laissees au jeu ({why:?}), Y seul")),
        None => {}
    }
    if let Some(line) = line {
        log(LOG_INFO, &line);
        if line.starts_with("carte fermee") {
            let (read, lifted) = retenue::counts();
            log(LOG_INFO, &format!("manette lue {read} fois par le jeu, dont {lifted} avec X ou Y cache"));
        }
    }
}

/// Since START, and never 0.
fn milliseconds() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

/// VISE has not asked to draw for this long, in milliseconds.
fn silent(since: u64, long: u64) -> bool {
    milliseconds().saturating_sub(since.max(HUD_ASKED.load(Ordering::Relaxed))) >= long
}

/// Once the game is played and VISE does not draw, on Linux: draws without it.
/// RETRACE_VULKAN=0 never does, RETRACE_VULKAN=1 does without waiting, on any system.
fn draw_without_vise() {
    const LONG: u64 = 10_000;
    if VULKAN_TRIED.load(Ordering::Relaxed) {
        return;
    }
    let since = match PLAYED.load(Ordering::Relaxed) {
        0 => {
            let now = milliseconds();
            PLAYED.store(now, Ordering::Relaxed);
            now
        }
        since => since,
    };
    let asked = std::env::var("RETRACE_VULKAN").unwrap_or_default();
    let (allowed, wait) = match asked.trim() {
        "0" => (false, 0),
        "1" => (true, 0),
        _ => (vulkan::on_linux(), LONG),
    };
    if !allowed {
        VULKAN_TRIED.store(true, Ordering::Relaxed);
    } else if silent(since, wait) {
        VULKAN_TRIED.store(true, Ordering::Relaxed);
        let owner = vulkan::Owner {
            // One second: VISE is back as soon as it asks again.
            wanted: || HOST.load(Ordering::Acquire) != 0 && !STOPPED.load(Ordering::Relaxed) && silent(0, 1_000),
            draw: frame,
            log: |text| log(LOG_INFO, text),
            guarded: |f| guarded(f),
        };
        log(LOG_INFO, &match vulkan::install(owner) {
            Ok(()) => "VISE ne dessine pas : le trajet est dessine avec Vulkan".to_owned(),
            Err(why) => format!("VISE ne dessine pas, et Vulkan non plus : {why}"),
        });
    }
}

/// Calls a function of the game. None when VISE refuses.
fn native(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    let (f, ctx) = host_fn::<NativeFn>(OFF_INVOKE_NATIVE)?;
    let mut call = NativeCall {
        size: size_of::<NativeCall>() as u32,
        arg_count: args.len() as u32,
        return_count: 0,
        flags: 0,
        args: [0; 32],
        returns: [0; 4],
    };
    call.args[..args.len()].copy_from_slice(args);
    // SAFETY: Called from VISE's tick, where the game's functions may be called.
    (unsafe { f(ctx, id, &mut call) } == OK).then_some(call.returns)
}

/// Where the player is, who is played, and whether they are in or on a vehicle.
fn player() -> Option<([f32; 3], Who, bool)> {
    if native(GET_IS_LOADING_SCREEN_ACTIVE, &[])?[0] & 0xFF != 0 {
        return None;
    }
    let ped = native(PLAYER_PED_ID, &[])?;
    if ped[..2] == [0, 0] {
        return None;
    }
    let at = native(GET_ENTITY_COORDS, &[ped[0], ped[1], 1])?;
    let at = commun::vec3_from_cells([at[0], at[1]]);
    let who = native(GET_PLAYER_CHARACTER_HASH, &[0]).map_or(Who::Unknown, |r| Who::from_hash(r[0] as u32));
    let riding = native(GET_VEHICLE_PED_IS_USING, &[ped[0], ped[1], 0]).is_some_and(|v| v[..2] != [0, 0]);
    (at != [0.0; 3]).then_some((at, who, riding))
}

/// Asks VISE for the game's letters, in play: the map may come any time.
fn ask_atlas() {
    if ATLAS.get().is_some() || ATLAS_TRIES.load(Ordering::Relaxed) == 0 {
        return;
    }
    let left = ATLAS_TRIES.fetch_sub(1, Ordering::Relaxed) - 1;
    match jeu::ask() {
        Answer::Ready(atlas) => {
            log(LOG_INFO, &format!("police et boutons du jeu : prets, {} images", atlas.icons.len()));
            let _ = ATLAS.set(atlas);
        }
        Answer::Wait if left > 0 => {}
        Answer::Wait => log(LOG_INFO, "police et boutons du jeu : absents, police de VISE"),
        Answer::Never(why) => {
            ATLAS_TRIES.store(0, Ordering::Relaxed);
            log(LOG_INFO, &format!("police et boutons du jeu : absents ({why}), police de VISE"));
        }
    }
}

/// The track is read beside the recorder: mods or plugins, as it was installed.
fn find_recorder() {
    if RECORDER.load(Ordering::Relaxed) {
        return;
    }
    if let Some(folder) = commun::folder_of("Retrace.asi")
        && lock(&DISPLAY).recorded_in(&folder)
    {
        RECORDER.store(true, Ordering::Relaxed);
        log(LOG_INFO, &format!("trajet lu dans le dossier {}", folder.file_name().unwrap_or_default().display()));
    }
}

/// The recorder asks for the story being played: its number, or `DECIDING`.
#[unsafe(no_mangle)]
pub extern "C" fn retrace_story() -> u64 {
    STORY_ASKED.store(true, Ordering::Relaxed);
    if STOPPED.load(Ordering::Relaxed) {
        // Nothing decides any more: what was being played last.
        return lock(&STORIES).last().into();
    }
    STORY.load(Ordering::Acquire)
}

/// A loading screen: another story may come after it.
fn not_playing() {
    lock(&STORIES).away();
    STORY.store(DECIDING, Ordering::Release);
}

/// Whether the prologue is over, from the game's own counters.
fn begun() -> bool {
    COUNTERS.iter().any(|&counter| {
        let key = [counter, 0, PROLOGUE];
        let mut value = [0_i32; 2];
        let answered = native(STAT_ID_GET_INT, &[&raw const key as u64, &raw mut value as u64]).is_some_and(|r| r[0] & 0xFF != 0);
        answered && std::hint::black_box(value)[0] > 0
    })
}

/// A story is played from now on: its track is back in its place, before
/// anything reads it or writes to it.
fn track_in_place(story: u32) {
    let Some(folder) = commun::folder_of("Retrace.asi") else { return };
    match rangement::bring_back(&folder, story) {
        Ok(false) => {}
        Ok(true) => log(LOG_INFO, &format!("trajet {} repris : son histoire est de nouveau jouee", commun::histoire::track_name(story))),
        Err(why) => log(LOG_ERROR, &format!("trajet de cote pas repris, {why}")),
    }
}

/// Puts aside the tracks that no save holds any more, without waiting.
fn start_tidying(story: u32) {
    let mut tidying = lock(&TIDYING);
    if tidying.is_some() || TIDY_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let Some(folder) = commun::folder_of("Retrace.asi") else { return };
    let work = move || rangement::tidy(&folder, &rangement::data_folders(), story, SystemTime::now());
    *tidying = std::thread::Builder::new().name("Retrace rangement".to_owned()).spawn(work).ok();
}

/// Says what was put aside, once it is done.
fn end_tidying() {
    let done = lock(&TIDYING).take_if(|work| work.is_finished());
    let Some(done) = done.map(|work| work.join().unwrap_or_default()) else { return };
    for line in &done.lines {
        log(LOG_INFO, line);
    }
    if done.finished {
        TIDY_LEFT.store(0, Ordering::Relaxed);
    } else if !done.lines.is_empty() {
        TIDY_LEFT.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Looks at which story is being played, and shows its track from then on.
fn follow_story() {
    if !STORY_ASKED.load(Ordering::Relaxed) {
        return;
    }
    let Some((generation, saved)) = jeu::saved() else {
        // This VISE keeps nothing in the saves: one track for all, as before.
        STORY.store(0, Ordering::Release);
        return;
    };
    let mut stories = lock(&STORIES);
    let look = Look { generation, saved, begun: begun() };
    let number = || (RandomState::new().hash_one(START.elapsed()) as u32).max(1);
    let step = stories.look(START.elapsed().as_secs_f64(), look, || lock(&DISPLAY).first_used(), number);
    if let Some(mark) = step.write
        && jeu::keep(generation, mark)
    {
        log(LOG_INFO, &format!("histoire {:08x} notee pour les prochaines sauvegardes", mark.story));
    }
    if let Some(line) = step.line {
        log(LOG_INFO, &format!("{line} (sauvegarde {generation}, {saved:?}, prologue fini : {})", look.begun));
    }
    if step.moved {
        // Where the player was in the other story is not on this track.
        lock(&TAIL).forget((stories.entered() * 1000.0) as u64);
    }
    let Some(story) = stories.story() else { return };
    let arrived = STORY.load(Ordering::Acquire) == DECIDING;
    if arrived {
        track_in_place(story);
    }
    // The display first: it counts the points there before the recorder adds some.
    if lock(&DISPLAY).story(story) {
        log(LOG_INFO, &format!("histoire {story:08x}, trajet {}", commun::histoire::track_name(story)));
    }
    STORY.store(story.into(), Ordering::Release);
    if arrived {
        start_tidying(story);
    }
}

unsafe extern "C" fn on_tick(_user: *mut c_void, dt: f64) {
    guarded(|| {
        let now = START.elapsed().as_millis() as u64;
        if now.saturating_sub(CALLED.swap(now, Ordering::Relaxed)) > STILL {
            not_playing();
        }
        let mut since = lock(&SINCE_READ);
        *since += dt;
        if *since < READ_EVERY {
            return;
        }
        *since = 0.0;
        if let Some((at, who, riding)) = player() {
            lock(&TAIL).push(at, START.elapsed().as_millis() as u64, who, riding);
            ask_atlas();
            find_recorder();
            follow_story();
            end_tidying();
            draw_without_vise();
            if let Some(answer) = native(GET_CURRENT_LANGUAGE, &[]) {
                FRENCH.store(answer[0] as u32 == LANGUAGE_FRENCH, Ordering::Relaxed);
            }
        } else {
            not_playing();
            // Asked before a save is loaded, VISE reads our mark along with it.
            let _ = jeu::saved();
        }
    });
}

/// Called by VISE when it loads the extension.
///
/// # Safety
/// `host` and `info` come from VISE; `host` stays valid until `vise_plugin_shutdown`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vise_plugin_init(host: *const HostHeader, info: *mut PluginInfo) -> i32 {
    if host.is_null() || info.is_null() {
        return ERR_INVALID_ARG;
    }
    // SAFETY: Both are valid, see above.
    unsafe {
        if (*host).abi_major != 1 || (*host).abi_minor < 8 {
            return ERR_ABI_MISMATCH;
        }
        *info = PluginInfo {
            size: size_of::<PluginInfo>() as u32,
            abi_major: 1,
            abi_minor: 8,
            name: view("RetraceMap"),
            version: view(env!("CARGO_PKG_VERSION")),
            author: view("JGtm"),
        };
    }
    HOST.store(host as usize, Ordering::Release);
    STOPPED.store(false, Ordering::Relaxed);
    LazyLock::force(&START);
    // Now, before the recorder writes: this is where the session starts.
    LazyLock::force(&DISPLAY);
    let (mut tick, mut hud) = (Handle::default(), Handle::default());
    let user = std::ptr::null_mut();
    // SAFETY: The callbacks live as long as the module; VISE writes the handles during the calls.
    let status = unsafe {
        match (host_fn::<RegisterFn<TickFn>>(OFF_REGISTER_TICK), host_fn::<RegisterFn<HudFn>>(OFF_REGISTER_HUD)) {
            (Some((add_tick, ctx)), Some((add_hud, _))) => match add_tick(ctx, on_tick, user, &mut tick) {
                OK => {
                    lock(&HANDLES).0 = Some(tick);
                    add_hud(ctx, on_hud, user, &mut hud)
                }
                refused => refused,
            },
            _ => ERR_ABI_MISMATCH,
        }
    };
    if status != OK {
        vise_plugin_shutdown();
        return status;
    }
    lock(&HANDLES).1 = Some(hud);
    log(LOG_INFO, concat!("version ", env!("CARGO_PKG_VERSION"), " demarree"));
    OK
}

/// Called by VISE before it unloads the extension.
#[unsafe(no_mangle)]
pub extern "C" fn vise_plugin_shutdown() {
    let (tick, hud) = std::mem::take(&mut *lock(&HANDLES));
    for (handle, off) in [(hud, OFF_UNREGISTER_HUD), (tick, OFF_UNREGISTER_TICK)] {
        if let (Some(handle), Some((remove, ctx))) = (handle, host_fn::<UnregisterFn>(off)) {
            // SAFETY: The handle VISE gave for this callback.
            unsafe { remove(ctx, handle) };
        }
    }
    retenue::stop(&Own);
    // Its code goes away with the extension.
    if let Some(work) = lock(&TIDYING).take() {
        let _ = work.join();
    }
    HOST.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_memory_is_read_and_a_bad_address_refused() {
        let source = [1_u8, 2, 3, 4];
        let mut out = [0; 4];
        assert!(Own.read(source.as_ptr() as u64, &mut out));
        assert_eq!(out, source);
        assert!(!Own.read(0x10, &mut out));
    }

    #[test]
    fn the_modules_of_this_program_are_listed() {
        let modules = Own.modules();
        // Each starts as a program does, and the system's own library is always there.
        let mut start = [0; 2];
        assert!(modules.len() > 2 && modules.iter().all(|&at| Own.read(at, &mut start) && start == *b"MZ"));
        assert!(commun::folder_of("kernel32.dll").is_some_and(|folder| folder.ends_with("System32") || folder.ends_with("SYSTEM32")));
        assert_eq!(commun::folder_of("absent-retrace.dll"), None);
    }

    #[test]
    fn the_tables_match_vise_h() {
        assert_eq!((size_of::<NativeCall>(), size_of::<PluginInfo>()), (304, 56));
        assert_eq!(std::mem::offset_of!(DrawApi, width), 16);
        assert_eq!(std::mem::offset_of!(DrawApi, rect), 24);
        assert_eq!(std::mem::offset_of!(DrawApi, line), 40);
        assert_eq!(std::mem::offset_of!(DrawApi, text), 64);
        assert_eq!(std::mem::offset_of!(DrawApi, measure), 72);
    }
}
