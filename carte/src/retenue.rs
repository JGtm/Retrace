//! Keeps two of the pad's buttons from the game. X while the replay runs: there
//! it slows the replay down, on the game's own map it places a marker. Y while
//! the map is open: held it is ours, and only once it is up is it known to have
//! been a short press. The game is then given one, see `tap`.
//!
//! The game reads the pad through GameInput. The one function that gives the
//! state of a pad is replaced by `state`, which calls it, then lifts them. Our
//! own reading goes through XInput and still sees them. Method from Kerosene
//! (src/pads.cpp) by way of More Saved Outfits, both MIT, rewritten here.
//!
//! Nothing is touched before the map is first open. What is not as expected
//! leaves the game alone: X then does nothing here, and the game sees every Y.

use crate::cadrage::Memory;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// GameInput's bits for the two buttons.
const X: u32 = 0x10;
const Y: u32 = 0x20;
/// The part of a reading asked for: the pad.
const KIND_PAD: u32 = 0x4_0000;
// Places in GameInput's tables of functions (GameInput.h, version 0).
const RELEASE: usize = 2;
const CURRENT_READING: usize = 4;
const PAD_STATE: usize = 22;
/// How long they stay kept after the last frame that asked for it, in
/// milliseconds: if drawing stops, the game has its buttons back.
const KEPT: u64 = 250;
/// How long the press given to the game lasts: a few of its frames.
const TAP: u64 = 100;
/// Without a pad there is nothing to replace yet: a new try this often.
const TRY_EVERY: u64 = 2_000;

type Create = unsafe extern "system" fn(*mut *mut c_void) -> i32;
type CurrentReading = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
type Release = unsafe extern "system" fn(*mut c_void) -> u32;
type PadState = unsafe extern "system" fn(*mut c_void, *mut u32) -> u8;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut *mut c_void) -> i32;
    fn VirtualProtect(at: *mut c_void, len: usize, protection: u32, old: *mut u32) -> i32;
    fn VirtualQuery(at: *const c_void, info: *mut Region, len: usize) -> usize;
}

/// MEMORY_BASIC_INFORMATION.
#[repr(C)]
#[derive(Default)]
struct Region {
    base: usize,
    allocation: usize,
    allocation_protection: u32,
    partition: u32,
    size: usize,
    state: u32,
    protection: u32,
    kind: u32,
}

/// Until when X, then Y, is kept from the game, on Windows' clock.
static UNTIL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// It was lifted and is still down: that press is never the game's, even once
/// the replay or the map is over.
static DOWN: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
/// Until when the game is told that Y is down.
static PRESSED: AtomicU64 = AtomicU64::new(0);
/// GameInput's own function, called by `state`.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Where it was in GameInput's table. 0: nothing is replaced.
static PLACE: AtomicUsize = AtomicUsize::new(0);
/// The object from which the game's readings come.
static INPUT: AtomicUsize = AtomicUsize::new(0);
/// How many times the game read a pad, and how many times without a button that was down.
static READ: AtomicU32 = AtomicU32::new(0);
static LIFTED: AtomicU32 = AtomicU32::new(0);

static WORKING: AtomicBool = AtomicBool::new(false);
static NEXT_TRY: AtomicU64 = AtomicU64::new(0);
/// What came of it, see `Answer`.
static ANSWER: AtomicU8 = AtomicU8::new(0);
static SAID: AtomicU8 = AtomicU8::new(0);

/// Why they are not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// The game does not have GameInput where it is looked for.
    NoInput = 2,
    /// No pad yet: to be tried again.
    NoPad = 3,
    /// Windows, or GameInput, is not as expected.
    Other = 4,
}

fn tick() -> u64 {
    // SAFETY: A plain question to Windows.
    unsafe { GetTickCount64() }
}

/// Called by the game in place of GameInput's function.
unsafe extern "system" fn state(reading: *mut c_void, out: *mut u32) -> u8 {
    let original = ORIGINAL.load(Ordering::Acquire);
    // SAFETY: Set before `state` can be called, from the same place of the
    // same table: its type. The arguments are the caller's.
    let found = unsafe { std::mem::transmute::<usize, PadState>(original)(reading, out) };
    if found != 0 && !out.is_null() {
        READ.fetch_add(1, Ordering::Relaxed);
        // SAFETY: GameInput just wrote the state there; the buttons come first.
        let buttons = unsafe { &mut *out };
        let (now, before) = (tick(), *buttons);
        for ((bit, until), down) in [X, Y].into_iter().zip(&UNTIL).zip(&DOWN) {
            let lift = before & bit != 0 && (down.load(Ordering::Relaxed) || now < until.load(Ordering::Relaxed));
            down.store(lift, Ordering::Relaxed);
            if lift {
                *buttons &= !bit;
            }
        }
        LIFTED.fetch_add(u32::from(*buttons != before), Ordering::Relaxed);
        // Never once the map is closed: Y does something else there.
        if now < PRESSED.load(Ordering::Relaxed) && now < UNTIL[1].load(Ordering::Relaxed) {
            *buttons |= Y;
        }
    }
    found
}

fn number<const N: usize>(mem: &dyn Memory, at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    mem.read(at, &mut bytes).then_some(bytes)
}

fn u32_at(mem: &dyn Memory, at: u64) -> Option<u32> {
    number(mem, at).map(u32::from_le_bytes)
}

fn usize_at(mem: &dyn Memory, at: usize) -> Option<usize> {
    number(mem, at as u64).map(usize::from_le_bytes)
}

/// The parts of a program that hold no code, as (place in it, length).
fn parts(mem: &dyn Memory, base: u64) -> Option<(u32, Vec<(u32, u32)>)> {
    const CODE: u32 = 0x2000_0000;
    const READABLE: u32 = 0x4000_0000;
    let nt = base + u64::from(u32_at(mem, base + 0x3C)?);
    if u32_at(mem, nt)? != 0x4550 {
        return None;
    }
    let size = u32_at(mem, nt + 0x50)?;
    let first = nt + 24 + u64::from(u16::from_le_bytes(number(mem, nt + 20)?));
    let count = u16::from_le_bytes(number(mem, nt + 6)?).min(96);
    let list = (0..u64::from(count)).filter_map(|i| {
        let head = first + 40 * i;
        let (len, at, flags) = (u32_at(mem, head + 8)?, u32_at(mem, head + 12)?, u32_at(mem, head + 36)?);
        (flags & CODE == 0 && flags & READABLE != 0 && at < size).then(|| (at, len.min(size - at)))
    });
    Some((size, list.collect()))
}

/// Where in the parts `wanted` accepts what starts there, every `every` bytes.
/// It is given 32 bytes, fewer at the end of a part.
fn search(mem: &dyn Memory, base: u64, parts: &[(u32, u32)], every: usize, mut wanted: impl FnMut(&[u8]) -> bool) -> Vec<u32> {
    const BLOCK: usize = 1 << 20;
    const SEEN: usize = 32;
    let mut found = Vec::new();
    let mut block = vec![0; BLOCK + SEEN];
    for &(at, len) in parts {
        for from in (0..len as usize).step_by(BLOCK) {
            let have = (len as usize - from).min(BLOCK + SEEN);
            if !mem.read(base + u64::from(at) + from as u64, &mut block[..have]) {
                continue;
            }
            let bytes = &block[..have];
            found.extend((0..have.min(BLOCK)).step_by(every).filter(|&i| wanted(&bytes[i..have.min(i + SEEN)])).map(|i| at + (from + i) as u32));
        }
    }
    found
}

/// The address the game calls to get GameInput. Its table of imports is found
/// by the name of the DLL: the program that starts the game leaves the usual
/// way to it empty, and puts there a GameInput of its own.
fn create_address(mem: &dyn Memory, base: u64) -> Option<usize> {
    const NAME: &[u8] = b"GameInput.dll\0";
    let (size, parts) = parts(mem, base)?;
    let names = search(mem, base, &parts, 1, |b| b[0] == b'G' && b.starts_with(NAME));
    if names.is_empty() {
        return None;
    }
    // An import: the place of the name, then that of the addresses.
    let links = search(mem, base, &parts, 4, |b| b.len() >= 8 && names.contains(&u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    let game = base as usize..(base + u64::from(size)) as usize;
    links.into_iter().find_map(|link| {
        let list = u32_at(mem, base + u64::from(link) + 4).filter(|&list| list != 0 && list < size)?;
        let f = usize_at(mem, game.start + list as usize)?;
        (f != 0 && f >> 63 == 0 && !game.contains(&f)).then_some(f)
    })
}

/// Whether there is code at this address.
fn code(at: usize) -> bool {
    const COMMITTED: u32 = 0x1000;
    const EXECUTABLE: u32 = 0xF0;
    let mut region = Region::default();
    // SAFETY: Windows writes at most the length given, and accepts any address.
    let answered = unsafe { VirtualQuery(at as *const c_void, &mut region, size_of::<Region>()) } != 0;
    answered && region.state == COMMITTED && region.protection & EXECUTABLE != 0 && region.protection & 0x100 == 0
}

/// The place of a function in an object's table, and the function.
fn method(mem: &dyn Memory, object: usize, index: usize) -> Option<(usize, usize)> {
    let place = usize_at(mem, object)?.checked_add(index * size_of::<usize>())?;
    let f = usize_at(mem, place)?;
    code(f).then_some((place, f))
}

/// Writes in a table of functions, which is read-only.
fn write(place: usize, f: usize) -> bool {
    const READ_WRITE: u32 = 4;
    let mut old = 0;
    // SAFETY: `place` was just read as an aligned place of a table; it is
    // written whole at once, so a call from another thread sees one or the other.
    unsafe {
        if !place.is_multiple_of(8) || VirtualProtect(place as *mut c_void, 8, READ_WRITE, &mut old) == 0 {
            return false;
        }
        (*(place as *const AtomicUsize)).store(f, Ordering::Release);
        VirtualProtect(place as *mut c_void, 8, old, &mut old);
    }
    true
}

/// This module stays loaded from now on: the game may be inside `state`.
fn stay() -> bool {
    const PIN: u32 = 1;
    const FROM_ADDRESS: u32 = 4;
    let mut module = std::ptr::null_mut();
    // SAFETY: An address of this module, and a place to write to.
    unsafe { GetModuleHandleExW(PIN | FROM_ADDRESS, state as *const c_void, &mut module) != 0 }
}

/// Puts `state` in place of GameInput's function.
fn replace(mem: &dyn Memory, base: u64) -> Result<(), Refused> {
    let mut input = INPUT.load(Ordering::Acquire);
    if input == 0 {
        let create = create_address(mem, base).filter(|&f| code(f)).ok_or(Refused::NoInput)?;
        let mut object = std::ptr::null_mut();
        // SAFETY: The function the game itself imports from GameInput.dll,
        // which has only this one; it is code.
        if unsafe { std::mem::transmute::<usize, Create>(create)(&mut object) } < 0 || object.is_null() {
            return Err(Refused::Other);
        }
        input = object as usize;
        INPUT.store(input, Ordering::Release);
    }
    let (_, current) = method(mem, input, CURRENT_READING).ok_or(Refused::Other)?;
    let mut reading = std::ptr::null_mut();
    // SAFETY: `input` is the object made above, never released; the types are GameInput.h's.
    let answer = unsafe { std::mem::transmute::<usize, CurrentReading>(current)(input as *mut c_void, KIND_PAD, std::ptr::null_mut(), &mut reading) };
    if answer < 0 || reading.is_null() {
        return Err(Refused::NoPad);
    }
    let found = method(mem, reading as usize, PAD_STATE);
    if let Some((_, release)) = method(mem, reading as usize, RELEASE) {
        // SAFETY: The reading was given to us; it is not used after this.
        unsafe { std::mem::transmute::<usize, Release>(release)(reading) };
    }
    let (place, original) = found.filter(|f| f.1 != state as *const () as usize).ok_or(Refused::Other)?;
    ORIGINAL.store(original, Ordering::Release);
    if !stay() || !write(place, state as *const () as usize) {
        return Err(Refused::Other);
    }
    PLACE.store(place, Ordering::Release);
    Ok(())
}

/// Whether they can be kept from the game.
pub fn ready() -> bool {
    PLACE.load(Ordering::Acquire) != 0
}

/// To be called while the map is open with a pad: makes it ready, on a thread of its
/// own since the game's memory is searched.
pub fn prepare(mem: &'static (dyn Memory + Sync), base: u64) {
    let now = tick();
    if ready() || now < NEXT_TRY.load(Ordering::Relaxed) || WORKING.swap(true, Ordering::AcqRel) {
        return;
    }
    if !stay() {
        ANSWER.store(Refused::Other as u8, Ordering::Release);
        return; // `WORKING` stays set: no other try
    }
    let work = move || {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| replace(mem, base))).unwrap_or(Err(Refused::Other));
        ANSWER.store(done.map_or_else(|why| why as u8, |()| 1), Ordering::Release);
        NEXT_TRY.store(tick() + TRY_EVERY, Ordering::Relaxed);
        // Only a missing pad may come later.
        WORKING.store(done.is_err() && done != Err(Refused::NoPad), Ordering::Release);
    };
    if std::thread::Builder::new().spawn(work).is_err() {
        WORKING.store(false, Ordering::Release);
    }
}

/// What came of `prepare`, for the journal: only what was not said yet.
pub fn news() -> Option<Result<(), Refused>> {
    let answer = ANSWER.load(Ordering::Acquire);
    if SAID.swap(answer, Ordering::Relaxed) == answer {
        return None;
    }
    match answer {
        0 => None,
        1 => Some(Ok(())),
        2 => Some(Err(Refused::NoInput)),
        3 => Some(Err(Refused::NoPad)),
        _ => Some(Err(Refused::Other)),
    }
}

/// Keeps X, then Y, from the game for now, or gives it back.
pub fn keep(both: [bool; 2]) {
    for (kept, until) in both.into_iter().zip(&UNTIL) {
        until.store(if kept { tick() + KEPT } else { 0 }, Ordering::Relaxed);
    }
}

/// Gives the game a short press of Y, while Y is kept.
pub fn tap() {
    PRESSED.store(tick() + TAP, Ordering::Relaxed);
}

/// How many times the game read a pad, and without a button that was down, since last asked.
pub fn counts() -> (u32, u32) {
    (READ.swap(0, Ordering::Relaxed), LIFTED.swap(0, Ordering::Relaxed))
}

/// Puts GameInput's function back.
pub fn stop(mem: &dyn Memory) {
    keep([false, false]);
    let place = PLACE.load(Ordering::Acquire);
    // Another mod may have put its own on top: ours then stays under it, and
    // only passes the calls on. The module stays loaded, see `stay`.
    if place != 0 && usize_at(mem, place) == Some(state as *const () as usize) && write(place, ORIGINAL.load(Ordering::Acquire)) {
        PLACE.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This program's own memory.
    struct Here;

    impl Memory for Here {
        fn read(&self, at: u64, out: &mut [u8]) -> bool {
            crate::Own.read(at, out)
        }
    }

    /// A made-up game in memory: headers, code, then data.
    fn game(import: usize, name: &[u8]) -> Vec<u8> {
        let mut g = vec![0_u8; 0x5000];
        let mut put = |at: usize, bytes: &[u8]| g[at..at + bytes.len()].copy_from_slice(bytes);
        put(0x3C, &0x80_u32.to_le_bytes());
        put(0x80, b"PE\0\0");
        put(0x86, &2_u16.to_le_bytes());
        put(0x94, &0xF0_u16.to_le_bytes());
        put(0xD0, &0x5000_u32.to_le_bytes());
        for (i, (len, at, flags)) in [(0x1000_u32, 0x1000_u32, 0x6000_0020_u32), (0x3000, 0x2000, 0x4000_0040)].into_iter().enumerate() {
            let head = 0x80 + 24 + 0xF0 + 40 * i;
            put(head + 8, &len.to_le_bytes());
            put(head + 12, &at.to_le_bytes());
            put(head + 36, &flags.to_le_bytes());
        }
        put(0x1500, b"GameInput.dll\0"); // in the code: not looked at
        put(0x4FF2, name); // at the very end
        put(0x3010, &0x4FF2_u32.to_le_bytes());
        put(0x3014, &0x3100_u32.to_le_bytes());
        put(0x3100, &import.to_le_bytes());
        g
    }

    #[test]
    fn the_games_way_to_gameinput_is_found_by_the_name_of_the_dll() {
        let at = |g: &Vec<u8>| create_address(&Here, g.as_ptr() as u64);
        assert_eq!(at(&game(0x7FFE_1234_5678, b"GameInput.dll\0")), Some(0x7FFE_1234_5678));
        assert_eq!(at(&game(0x7FFE_1234_5678, b"GameOutput.dl\0")), None);
        assert_eq!(at(&game(0, b"GameInput.dll\0")), None);
        assert_eq!(at(&vec![0; 0x5000]), None, "not a program");
        assert_eq!(create_address(&Here, 0x10), None);
        // Points into the game itself: not GameInput.
        let mut g = game(1, b"GameInput.dll\0");
        let inside = (g.as_ptr() as usize + 0x1000).to_le_bytes();
        g[0x3100..0x3108].copy_from_slice(&inside);
        assert_eq!(at(&g), None);
    }

    #[test]
    fn a_name_across_two_blocks_is_found_once() {
        let mut g = vec![0_u8; (1 << 20) + 100];
        let at = (1 << 20) - 5;
        g[at..at + 14].copy_from_slice(b"GameInput.dll\0");
        let found = search(&Here, g.as_ptr() as u64, &[(0, g.len() as u32)], 1, |b| b.starts_with(b"GameInput.dll\0"));
        assert_eq!(found, [at as u32]);
    }

    // A made-up GameInput: one object that gives itself as its reading.
    static PAD: AtomicU32 = AtomicU32::new(0);
    static PLUGGED: AtomicBool = AtomicBool::new(false);
    static OBJECT: AtomicUsize = AtomicUsize::new(0);
    static RELEASED: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn fake_create(out: *mut *mut c_void) -> i32 {
        unsafe { *out = OBJECT.load(Ordering::Relaxed) as *mut c_void };
        0
    }
    unsafe extern "system" fn fake_reading(this: *mut c_void, kind: u32, _: *mut c_void, out: *mut *mut c_void) -> i32 {
        assert_eq!(kind, 0x4_0000);
        if !PLUGGED.load(Ordering::Relaxed) {
            return -1;
        }
        unsafe { *out = this };
        0
    }
    unsafe extern "system" fn fake_release(_: *mut c_void) -> u32 {
        RELEASED.fetch_add(1, Ordering::Relaxed);
        1
    }
    unsafe extern "system" fn fake_state(_: *mut c_void, out: *mut u32) -> u8 {
        unsafe { *out = PAD.load(Ordering::Relaxed) };
        1
    }

    #[test]
    fn a_button_is_lifted_only_while_kept_and_everything_is_put_back() {
        let mut table = Box::new([0_usize; 24]);
        table[RELEASE] = fake_release as *const () as usize;
        table[CURRENT_READING] = fake_reading as *const () as usize;
        table[PAD_STATE] = fake_state as *const () as usize;
        let table = Box::leak(table);
        let object: &'static [usize; 1] = Box::leak(Box::new([table.as_ptr() as usize]));
        OBJECT.store(object.as_ptr() as usize, Ordering::Relaxed);
        let g = game(fake_create as *const () as usize, b"GameInput.dll\0");
        let base = g.as_ptr() as u64;
        let read = || {
            let mut out = [0_u32; 7];
            let f = usize_at(&Here, object[0] + PAD_STATE * 8).unwrap();
            assert_eq!(unsafe { std::mem::transmute::<usize, PadState>(f)(std::ptr::null_mut(), out.as_mut_ptr()) }, 1);
            out[0]
        };
        // No pad: nothing changes, and it can be tried again.
        assert_eq!(replace(&Here, base), Err(Refused::NoPad));
        assert!(!ready());
        PLUGGED.store(true, Ordering::Relaxed);
        assert_eq!(replace(&Here, base), Ok(()));
        assert!(ready() && RELEASED.load(Ordering::Relaxed) == 1);
        assert_eq!(replace(&Here, base), Err(Refused::Other), "never on top of itself");
        // Y and X down.
        PAD.store(0x30, Ordering::Relaxed);
        counts();
        assert_eq!(read(), 0x30);
        keep([true, false]);
        assert_eq!((read(), counts()), (0x20, (2, 1)));
        // The replay or the map is over: that press is still not the game's, the next one is.
        keep([false, false]);
        assert_eq!(read(), 0x20);
        PAD.store(0x20, Ordering::Relaxed);
        assert_eq!(read(), 0x20);
        PAD.store(0x30, Ordering::Relaxed);
        assert_eq!(read(), 0x30);
        // Drawing stopped without a word: the game gets X back by itself.
        keep([true, false]);
        std::thread::sleep(std::time::Duration::from_millis(KEPT + 40));
        assert_eq!(read(), 0x30);
        // Y too, by itself. A short press is given back, for a moment, and only while the map is open.
        PAD.store(0, Ordering::Relaxed);
        assert_eq!(read(), 0);
        PAD.store(0x34, Ordering::Relaxed);
        keep([false, true]);
        assert_eq!(read(), 0x14);
        PAD.store(0x04, Ordering::Relaxed);
        assert_eq!(read(), 0x04);
        tap();
        assert_eq!((read(), read()), (0x24, 0x24));
        keep([false, false]);
        assert_eq!(read(), 0x04);
        keep([false, true]);
        std::thread::sleep(std::time::Duration::from_millis(TAP + 40));
        assert_eq!(read(), 0x04);
        PAD.store(0x30, Ordering::Relaxed);
        keep([false, false]);
        // Another mod came on top: nothing is put back under it.
        let ours = usize_at(&Here, object[0] + PAD_STATE * 8).unwrap();
        assert!(write(object[0] + PAD_STATE * 8, fake_state as *const () as usize));
        stop(&Here);
        assert!(ready());
        assert!(write(object[0] + PAD_STATE * 8, ours));
        stop(&Here);
        assert!(!ready());
        assert_eq!(usize_at(&Here, object[0] + PAD_STATE * 8), Some(fake_state as *const () as usize));
    }

    #[test]
    fn an_address_that_is_not_code_is_never_called() {
        let data = [1_usize; 4];
        assert!(!code(data.as_ptr() as usize) && !code(0) && !code(0x10));
        assert!(code(fake_state as *const () as usize));
    }
}
