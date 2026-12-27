//! The game's own font and button pictures. VISE draws them from the game's
//! files into one picture; the core gives its map (`game_atlas`) and draws
//! parts of it (`draw_game_atlas`). Neither is in the table given to
//! extensions: they come from two functions of vise_core.dll
//! (core/include/vise/{game_ui,dx12_imgui_overlay}.hpp, VISE 0.9.5).

use crate::barre::{Atlas, Font, Glyph};
use crate::histoire::{Mark, Saved};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};

const ERR_OUT_OF_MEMORY: i32 = 5;
const ERR_NOT_FOUND: i32 = 6;
const ERR_UNAVAILABLE: i32 = 7;

#[repr(C)]
pub struct RawGlyph {
    pub code: u32,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub xoff: i16,
    pub advance: i16,
}

#[repr(C)]
pub struct RawFont {
    pub face: *const c_char,
    pub size: u32,
    pub line: i32,
    pub ascent: i32,
    pub descent: i32,
    pub pad: i32,
    pub cap_top: i32,
    pub cap: i32,
    pub glyph_count: u32,
    pub glyphs: *const RawGlyph,
}

#[repr(C)]
pub struct RawRect {
    pub name: *const c_char,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

#[repr(C)]
pub struct RawAtlas {
    pub key: u64,
    pub hash: u32,
    pub width: u32,
    pub height: u32,
    pub font_count: u32,
    pub fonts: *const RawFont,
    pub shape_count: u32,
    pub shapes: *const RawRect,
    pub icon_count: u32,
    pub icons: *const RawRect,
}

/// The start of `vise_gameui_api_v1`.
#[repr(C)]
struct GameUi {
    size: u32,
    version: u32,
    available: u32,
    reserved: u32,
    ctx: *mut c_void,
    others: [usize; 36],
    game_atlas: Option<AtlasFn>,
}

/// The start of `ViseUiDrawBridge`.
#[repr(C)]
struct Bridge {
    size: u32,
    ctx: *mut c_void,
    others: [usize; 28],
    draw_game_atlas: Option<DrawFn>,
}

/// The same table, up to the data kept in the saves.
#[repr(C)]
struct Saves {
    size: u32,
    version: u32,
    available: u32,
    reserved: u32,
    ctx: *mut c_void,
    others: [usize; 49],
    get: Option<SavedFn>,
    set: Option<KeepFn>,
}

type SavedFn = unsafe extern "C" fn(*mut c_void, *const c_char, *mut u64, *mut c_char, u32, *mut u32, *mut i32) -> i32;
type KeepFn = unsafe extern "C" fn(*mut c_void, *const c_char, u64, *const c_char, u32) -> i32;
type GetFn = unsafe extern "C" fn(*mut c_void, u32) -> i32;
type AtlasFn = unsafe extern "C" fn(*mut c_void, *mut *const RawAtlas, *mut *const c_char) -> i32;
type DrawFn =
    unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

/// One of the core's tables, copied. None when this core has not got it whole.
fn table<T>(name: &CStr) -> Option<T> {
    let core: Vec<u16> = "vise_core.dll".encode_utf16().chain([0]).collect();
    let mut out = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: Both functions have this type (core_runtime.h): they write at
    // most the size given and put what they wrote in the first 32 bits. T is a
    // table of plain values, valid when zero.
    unsafe {
        let module = GetModuleHandleW(core.as_ptr());
        if module.is_null() {
            return None;
        }
        let get = GetProcAddress(module, name.as_ptr().cast());
        if get.is_null() {
            return None;
        }
        let get = std::mem::transmute::<*mut c_void, GetFn>(get);
        let wrote = get(out.as_mut_ptr().cast(), size_of::<T>() as u32) != 0
            && out.as_ptr().cast::<u32>().read() as usize >= size_of::<T>();
        wrote.then(|| out.assume_init())
    }
}

/// The name of our mark in the saves.
const MARK: &CStr = c"Retrace";

/// Which load of a save this is, and the mark of that save. None when this
/// VISE cannot keep anything in the saves. In VISE's tick only: the first
/// time, it may read the save's file.
pub fn saved() -> Option<(u64, Saved)> {
    let saves = table::<Saves>(c"vise_core_get_gameui_api")?;
    let mut text = [0_u8; 256];
    let (mut generation, mut size, mut present) = (0, 0, 0);
    // SAFETY: The function and its context come from the same table; it
    // writes at most the length given.
    let status = unsafe {
        saves.get?(saves.ctx, MARK.as_ptr(), &mut generation, text.as_mut_ptr().cast(), text.len() as u32, &mut size, &mut present)
    };
    let saved = match (status, present) {
        (0, 0) => Saved::Nothing,
        (0, 1) => text.get(..size as usize).and_then(Mark::read).map_or(Saved::Unknown, Saved::Mark),
        (0, _) | (ERR_OUT_OF_MEMORY, 1) => Saved::Unknown,
        _ => return None,
    };
    Some((generation, saved))
}

/// Puts the mark in the saves to come. False when the game is reading a save, or has read another one.
pub fn keep(generation: u64, mark: Mark) -> bool {
    let text = mark.text();
    table::<Saves>(c"vise_core_get_gameui_api").is_some_and(|saves| {
        // SAFETY: As above; VISE copies the text.
        saves.set.is_some_and(|set| unsafe { set(saves.ctx, MARK.as_ptr(), generation, text.as_ptr().cast(), text.len() as u32) == 0 })
    })
}

pub enum Answer {
    Ready(Box<Atlas>),
    /// Ask again later.
    Wait,
    Never(String),
}

/// Asks VISE for the picture's map. On the game's thread only (VISE's tick).
pub fn ask() -> Answer {
    // Not there yet, or an older core: the caller stops asking in the end.
    let Some(ui) = table::<GameUi>(c"vise_core_get_gameui_api") else { return Answer::Wait };
    let Some(game_atlas) = ui.game_atlas else { return Answer::Never("absent de ce VISE".to_owned()) };
    let (mut atlas, mut why) = (std::ptr::null(), std::ptr::null());
    // SAFETY: The function and its context come from the same table.
    let status = unsafe { game_atlas(ui.ctx, &mut atlas, &mut why) };
    match status {
        // SAFETY: Null, or VISE's own, valid as long as the game runs.
        0 => match unsafe { atlas.as_ref() } {
            // SAFETY: As above.
            Some(raw) => match unsafe { copy(raw) } {
                Some(atlas) => Answer::Ready(Box::new(atlas)),
                None => Answer::Never("image inattendue".to_owned()),
            },
            None => Answer::Wait,
        },
        ERR_NOT_FOUND | ERR_UNAVAILABLE => Answer::Wait,
        // SAFETY: Null or a text of VISE's, valid until the next call.
        _ if !why.is_null() => Answer::Never(unsafe { CStr::from_ptr(why) }.to_string_lossy().into_owned()),
        _ => Answer::Never(format!("erreur {status}")),
    }
}

unsafe fn list<'a, T>(first: *const T, count: u32) -> &'a [T] {
    // SAFETY: The caller gives a list of VISE's with its length.
    if first.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(first, count as usize) } }
}

unsafe fn name<'a>(text: *const c_char) -> Option<&'a str> {
    // SAFETY: The caller gives null or a text of VISE's.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }).and_then(|t| t.to_str().ok())
}

/// None when it is not what is expected here.
///
/// # Safety
/// `raw` and all it points to are valid.
pub unsafe fn copy(raw: &RawAtlas) -> Option<Atlas> {
    if !(1..=16_384).contains(&raw.width) || !(1..=16_384).contains(&raw.height) || raw.font_count > 64 || raw.icon_count > 4096 {
        return None;
    }
    // SAFETY: See above.
    unsafe {
        let mut fonts = Vec::new();
        for f in list(raw.fonts, raw.font_count) {
            // The font of the button hints, in its sizes.
            if name(f.face) != Some("heavy") {
                continue;
            }
            if f.cap <= 0 || f.glyph_count > 65_536 {
                return None;
            }
            let glyphs = list(f.glyphs, f.glyph_count).iter().filter_map(|g| {
                let place = [g.x, g.y, g.w, g.h].map(f32::from);
                Some((char::from_u32(g.code)?, Glyph { place, offset: g.xoff.into(), advance: g.advance.into() }))
            });
            fonts.push(Font { cap_top: f.cap_top as f32, cap: f.cap as f32, glyphs: glyphs.collect() });
        }
        let icons: HashMap<_, _> = list(raw.icons, raw.icon_count)
            .iter()
            .filter_map(|r| Some((name(r.name)?.to_owned(), [r.x, r.y, r.w, r.h].map(f32::from))))
            .collect();
        (!fonts.is_empty()).then_some(Atlas { size: [raw.width as f32, raw.height as f32], fonts, icons })
    }
}

/// Draws parts of the picture. Made and used during VISE's drawing callback.
pub struct Painter {
    ctx: *mut c_void,
    draw: DrawFn,
}

impl Painter {
    pub fn new() -> Option<Self> {
        let bridge = table::<Bridge>(c"vise_core_get_ui_bridge")?;
        Some(Self { ctx: bridge.ctx, draw: bridge.draw_game_atlas? })
    }

    /// `place` on the screen, `from` in the picture. False when VISE has not got the picture ready.
    pub fn draw(&self, atlas: &Atlas, place: [f32; 4], from: [f32; 4], [r, g, b, a]: [f32; 4]) -> bool {
        let ([x, y, w, h], [width, height]) = (place, atlas.size);
        let (u0, v0) = (from[0] / width, from[1] / height);
        let (u1, v1) = ((from[0] + from[2]) / width, (from[1] + from[3]) / height);
        // SAFETY: The function and its context come from the same table.
        unsafe { (self.draw)(self.ctx, x, y, w, h, u0, v0, u1, v1, r, g, b, a) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_match_vises_headers() {
        assert_eq!(std::mem::offset_of!(GameUi, game_atlas), 312);
        assert_eq!(std::mem::offset_of!(Bridge, draw_game_atlas), 240);
        assert_eq!((size_of::<RawAtlas>(), size_of::<RawFont>(), size_of::<RawRect>(), size_of::<RawGlyph>()), (64, 48, 16, 16));
    }

    #[test]
    fn without_vise_it_waits_and_draws_nothing() {
        assert!(matches!(ask(), Answer::Wait) && Painter::new().is_none());
    }

    #[test]
    fn the_picture_is_copied_and_one_without_the_fonts_refused() {
        let glyph = [RawGlyph { code: 'A' as u32, x: 10, y: 20, w: 30, h: 40, xoff: -2, advance: 25 }];
        let font = |face: &'static CStr| RawFont {
            face: face.as_ptr(), size: 30, line: 0, ascent: 0, descent: 0, pad: 2, cap_top: 6, cap: 21, glyph_count: 1, glyphs: glyph.as_ptr(),
        };
        let fonts = [font(c"plain"), font(c"condensed"), font(c"heavy")];
        let icons = [RawRect { name: c"btn_y".as_ptr(), x: 1, y: 2, w: 40, h: 41 }];
        let mut raw = RawAtlas {
            key: 1, hash: 0, width: 2048, height: 1024, font_count: 3, fonts: fonts.as_ptr(),
            shape_count: 0, shapes: std::ptr::null(), icon_count: 1, icons: icons.as_ptr(),
        };
        // SAFETY: Everything above is valid.
        let atlas = unsafe { copy(&raw) }.unwrap();
        assert_eq!((atlas.fonts.len(), atlas.icons["btn_y"]), (1, [1.0, 2.0, 40.0, 41.0]));
        let g = atlas.fonts[0].glyphs[&'A'];
        assert_eq!((g.place, g.offset, g.advance), ([10.0, 20.0, 30.0, 40.0], -2.0, 25.0));
        raw.font_count = 2;
        // SAFETY: As above, one font fewer.
        assert!(unsafe { copy(&raw) }.is_none());
    }
}
