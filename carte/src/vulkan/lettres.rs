//! Letters for the Vulkan drawing, where the picture of the game's font cannot
//! be reached: drawn once by Windows (or Wine) in the sizes the map needs.

use crate::barre::{Atlas, CAPS, Font, Glyph};
use std::collections::HashMap;
use std::ffi::c_void;

/// All that is ever written on the map.
const CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789É×,. ";
pub const SIDE: usize = 1024;
/// Empty pixels around each letter: some go past their own width.
const PAD: usize = 3;
/// Bigger screens have these letters enlarged: more would not fit.
const BIGGEST: f32 = 2.5;

pub struct Letters {
    pub atlas: Atlas,
    /// One byte for each pixel, `SIDE` by `SIDE`.
    pub pixels: Vec<u8>,
}

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    others: [u32; 7],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: usize) -> usize;
    fn DeleteDC(dc: usize) -> i32;
    fn CreateDIBSection(dc: usize, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: usize, offset: u32) -> usize;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32,
        charset: u32, precision: u32, clip: u32, quality: u32, family: u32, face: *const u16,
    ) -> usize;
    fn SelectObject(dc: usize, object: usize) -> usize;
    fn DeleteObject(object: usize) -> i32;
    fn SetTextColor(dc: usize, colour: u32) -> u32;
    fn SetBkMode(dc: usize, mode: i32) -> i32;
    fn TextOutW(dc: usize, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    fn GetTextExtentPoint32W(dc: usize, text: *const u16, len: i32, size: *mut [i32; 2]) -> i32;
    fn GdiFlush() -> i32;
}

/// A black picture of `SIDE` by `SIDE` that Windows writes on.
struct Paper {
    dc: usize,
    bitmap: usize,
    first: usize,
    bits: *mut u32,
}

impl Paper {
    fn new() -> Option<Self> {
        let info = BitmapInfo { size: 40, width: SIDE as i32, height: -(SIDE as i32), planes: 1, bits: 32, others: [0; 7] };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` is a BITMAPINFOHEADER and one unused colour.
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return None;
            }
            let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let first = SelectObject(dc, bitmap);
            SetTextColor(dc, 0x00FF_FFFF);
            SetBkMode(dc, 1);
            Some(Self { dc, bitmap, first, bits: bits.cast() })
        }
    }

    fn pixels(&self) -> &[u32] {
        // SAFETY: The size asked for in `new`; GDI is done after the flush.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, SIDE * SIDE)
        }
    }

    /// Runs `f` with a font `height` pixels high.
    fn with_font<T>(&self, height: i32, f: impl FnOnce() -> T) -> Option<T> {
        const SEMIBOLD: i32 = 600;
        const SMOOTH: u32 = 4;
        // Wine has a font for this name whatever the system.
        let face: Vec<u16> = "Arial".encode_utf16().chain([0]).collect();
        // SAFETY: Handles made here, put back and deleted after use.
        unsafe {
            let font = CreateFontW(-height, 0, 0, 0, SEMIBOLD, 0, 0, 0, 1, 0, 0, SMOOTH, 0, face.as_ptr());
            if font == 0 {
                return None;
            }
            let before = SelectObject(self.dc, font);
            let done = f();
            SelectObject(self.dc, before);
            DeleteObject(font);
            Some(done)
        }
    }

    /// Width and line height.
    fn size(&self, c: char) -> [usize; 2] {
        let mut size = [0; 2];
        // SAFETY: One letter, all are in one unit.
        unsafe { GetTextExtentPoint32W(self.dc, &(c as u16), 1, &mut size) };
        size.map(|v| v.max(0) as usize)
    }

    fn write(&self, c: char, at: [usize; 2]) {
        // SAFETY: As above.
        unsafe { TextOutW(self.dc, at[0] as i32, at[1] as i32, &(c as u16), 1) };
    }

    /// The first row with something in it, and how many have, in a part of the picture.
    fn rows(&self, [x, y, w, h]: [usize; 4]) -> Option<[usize; 2]> {
        let pixels = self.pixels();
        let inked = |row: &usize| pixels[row * SIDE + x..row * SIDE + x + w].iter().any(|p| p & 0xFF > 0x60);
        let (first, last) = ((y..y + h).find(&inked)?, (y..y + h).rev().find(&inked)?);
        Some([first - y, last + 1 - first])
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        // SAFETY: Made in `new`.
        unsafe {
            SelectObject(self.dc, self.first);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// The letters for a screen of `u` pixels per unit of the bar. None when
/// there is no font: the line is then drawn alone.
pub fn make(u: f32) -> Option<Letters> {
    let u = u.clamp(0.4, BIGGEST);
    // How high a capital is, for a font of this height.
    const PROBE: i32 = 200;
    let probe = Paper::new()?;
    let cap = probe.with_font(PROBE, || {
        probe.write('H', [0, 0]);
        let [w, h] = probe.size('H');
        probe.rows([0, 0, w.min(SIDE), h.min(SIDE)])
    })??[1] as f32
        / PROBE as f32;
    drop(probe);
    let paper = Paper::new()?;
    let (mut x, mut y) = (0, 0);
    let mut fonts = Vec::new();
    for want in CAPS {
        let made = paper.with_font((want * u / cap).round() as i32, || {
            let high = paper.size('H')[1] + 2 * PAD;
            let mut glyphs = HashMap::new();
            for c in CHARS.chars() {
                let advance = paper.size(c)[0];
                let wide = advance + 2 * PAD;
                if x + wide > SIDE {
                    (x, y) = (0, y + high);
                }
                if y + high > SIDE {
                    return None;
                }
                paper.write(c, [x + PAD, y + PAD]);
                let place = [x, y, wide, high].map(|v| v as f32);
                glyphs.insert(c, Glyph { place, offset: -(PAD as f32), advance: advance as f32 });
                x += wide;
            }
            let [left, top, w, h] = glyphs[&'H'].place.map(|v| v as usize);
            let [cap_top, cap] = paper.rows([left, top, w, h])?.map(|v| v as f32);
            (x, y) = (0, y + high);
            Some(Font { cap_top, cap, glyphs })
        })??;
        fonts.push(made);
    }
    let pixels = paper.pixels().iter().map(|p| *p as u8).collect();
    Some(Letters { atlas: Atlas { size: [SIDE as f32; 2], fonts, icons: HashMap::new() }, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_drawn_in_the_sizes_of_the_bar_on_any_screen() {
        for u in [0.5, 1.0, 4.0 / 3.0, 2.0, 6.0] {
            let letters = make(u).unwrap();
            assert_eq!(letters.atlas.fonts.len(), CAPS.len());
            for (font, cap) in letters.atlas.fonts.iter().zip(CAPS) {
                assert!((font.cap - cap * u.min(BIGGEST)).abs() <= 1.0, "{} for {cap} at {u}", font.cap);
                assert_eq!(font.glyphs.len(), CHARS.chars().count());
                for (c, glyph) in &font.glyphs {
                    let [x, y, w, h] = glyph.place.map(|v| v as usize);
                    let ink = (y..y + h).any(|row| letters.pixels[row * SIDE + x..row * SIDE + x + w].iter().any(|p| *p > 100));
                    assert_eq!(ink, *c != ' ', "{c} at {u}");
                }
            }
        }
    }

    #[test]
    fn every_word_of_the_map_can_be_written() {
        let words = [&crate::barre::ENGLISH, &crate::barre::FRENCH].map(|w| format!("{w:?}").to_uppercase());
        assert!(words.iter().flat_map(|w| w.split('"').skip(1).step_by(2)).all(|w| w.chars().all(|c| CHARS.contains(c))), "{words:?}");
        assert!("YXTG×8,25".chars().all(|c| CHARS.contains(c)));
    }
}
