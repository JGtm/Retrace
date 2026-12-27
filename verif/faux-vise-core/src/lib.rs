//! Stands in for vise_core.dll in the tests: the data kept in the saves
//! only, with the rules of VISE's save_blob.cpp. The rest of its table is null.
use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;

/// One save slot is enough: what a test puts there is what the game loads.
struct State {
    generation: u64,
    payload: Option<Vec<u8>>,
}

static STATE: Mutex<State> = Mutex::new(State { generation: 0, payload: None });
const NOT_FOUND: i32 = 6;

#[repr(C)]
struct Table {
    head: [u32; 4],
    ctx: usize,
    others: [usize; 49],
    get: usize,
    set: usize,
}

unsafe extern "C" fn get(ctx: *mut c_void, name: *const c_char, generation: *mut u64, out: *mut c_char, room: u32, size: *mut u32, present: *mut i32) -> i32 {
    let state = STATE.lock().unwrap();
    // SAFETY: As VISE: the caller's pointers, and at most `room` bytes.
    unsafe {
        assert_eq!((ctx as usize, CStr::from_ptr(name)), (0x55, c"Retrace"));
        let bytes = state.payload.as_deref().unwrap_or_default();
        (*generation, *size, *present) = (state.generation, bytes.len() as u32, i32::from(state.payload.is_some()));
        assert!(bytes.len() <= room as usize);
        out.cast::<u8>().copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    }
    0
}

unsafe extern "C" fn set(_: *mut c_void, _: *const c_char, generation: u64, data: *const c_char, size: u32) -> i32 {
    let mut state = STATE.lock().unwrap();
    if generation != state.generation {
        return NOT_FOUND;
    }
    // SAFETY: The caller gives `size` bytes.
    state.payload = Some(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) }.to_vec());
    0
}

/// # Safety
/// `out` has `size` bytes, as for VISE's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vise_core_get_gameui_api(out: *mut c_void, size: u32) -> i32 {
    let whole = size_of::<Table>();
    let table = Table { head: [whole as u32, 1, 1, 0], ctx: 0x55, others: [0; 49], get: get as *const () as usize, set: set as *const () as usize };
    // SAFETY: At most `size` bytes, as VISE does.
    unsafe { out.cast::<u8>().copy_from_nonoverlapping((&raw const table).cast(), whole.min(size as usize)) };
    1
}

/// The game reads a save that holds this.
///
/// # Safety
/// `data` has `size` bytes; null: the save has no mark.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn test_load(data: *const u8, size: usize) {
    let mut state = STATE.lock().unwrap();
    state.generation += 1;
    // SAFETY: As said above.
    state.payload = (!data.is_null()).then(|| unsafe { std::slice::from_raw_parts(data, size) }.to_vec());
}

/// What the next save would hold: its length, and its bytes in `out` (64 at most).
///
/// # Safety
/// `out` has 64 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn test_payload(out: *mut u8) -> usize {
    let state = STATE.lock().unwrap();
    let bytes = state.payload.as_deref().unwrap_or_default();
    // SAFETY: As said above.
    unsafe { out.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len().min(64)) };
    bytes.len()
}
