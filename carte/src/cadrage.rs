//! Where a point of the world falls on the pause menu's map.
//!
//! The memory reads and the maths come from Leonida-Map-Tracker
//! (native-overlay/src/native_map_cam.cpp, MIT licence, LeonidaInteractiveMap
//! Contributors and Dimouch-Mod), rewritten here. The addresses are those of
//! game version 1.0.2.1: `find_game` checks it before anything is read.
//!
//! Two things were settled in the game on 21/12/2026: a point goes at its own
//! altitude (at the altitude of the map's centre it slides in the 3D view),
//! and the drawing uses the view of two game frames ago (`Delay`): the view
//! in memory is that of the frame being prepared, ahead of the one shown.

use std::collections::VecDeque;

/// Where the game asks to be in memory. VODKA 0.8 puts it there, 0.9 where
/// Windows wants: see `find_game`.
const USUAL_BASE: u64 = 0x1_4000_0000;
const RVA_MAP: u64 = 0x074F_C260;
/// Table of the game's channels; the map camera listens to channel 0x23.
const RVA_CHANNELS: u64 = 0x07F0_0518;
/// A function whose first bytes prove the version of the game.
const RVA_MARK: u64 = 0x022D_A8C0;
const MARK: [u8; 8] = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE];
const CHANNEL: u32 = 0x23;

const MAP_OPEN: u64 = 0x40D;
/// The camera starts this far before its link in the channel's list.
const CAMERA_FROM_LINK: u64 = 0x2B0;
const CAMERA_LEN: usize = 0x460;
const CAMERA_FLAGS: usize = 0x148;
const CAMERA_SHOWN: [usize; 2] = [0x153, 0x155];
const CAMERA_VIEW: usize = 0x1C0;
const CAMERA_CENTRE: u64 = 0x300;
const VIEW_SIZE: u64 = 0x19A44;
const VIEW_MATRICES: u64 = 0x1A4E0;
const VIEW_VALID: u64 = 0x1ABF4;
/// Four matrices of 64 bytes, at 0x000, 0x040, 0x080 and 0x200.
const MATRICES_LEN: usize = 0x240;

/// Image sizes the game may aim its projection at, besides the screen's.
const SIZES: [[f32; 2]; 5] = [[3840.0, 2160.0], [2560.0, 1440.0], [1920.0, 1080.0], [1664.0, 936.0], [1280.0, 720.0]];

/// Behind this, a point is at or behind the camera.
pub const NEAR: f32 = 1e-4;

/// Reads the game's memory. False when it is not readable.
pub trait Memory {
    fn read(&self, address: u64, out: &mut [u8]) -> bool;
    /// Where the programs and libraries loaded by Windows start.
    fn modules(&self) -> Vec<u64> {
        Vec::new()
    }
}

/// Columns one after the other, as in the game.
pub type Matrix = [f32; 16];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub m: Matrix,
    /// Size of the image the matrix aims at.
    pub size: [f32; 2],
    /// Centre of the map, in the world.
    pub centre: [f32; 3],
}

/// What the game shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Map {
    Closed,
    /// Open, but its view could not be read this time.
    Unread,
    Open(View),
}

/// A point before the division by its depth, already in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

impl Clip {
    pub fn pixel(self) -> Option<[f32; 2]> {
        let p = [self.x / self.w, self.y / self.w];
        (self.w > NEAR && p[0].is_finite() && p[1].is_finite()).then_some(p)
    }

    /// The point at `k` (0 to 1) on the way to `to`.
    pub fn towards(self, to: Self, k: f32) -> Self {
        Self { x: self.x + (to.x - self.x) * k, y: self.y + (to.y - self.y) * k, w: self.w + (to.w - self.w) * k }
    }
}

impl View {
    /// `screen` is the size of the screen in pixels.
    pub fn clip(&self, p: [f32; 3], screen: [f32; 2]) -> Clip {
        let m = &self.m;
        let row = |r: usize| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
        Clip { x: row(0) / self.size[0] * screen[0], y: row(1) / self.size[1] * screen[1], w: row(3) }
    }

    /// The map's centre falls in the middle of the image the matrix aims at.
    /// When that is not the size the game gives, the one that fits is taken.
    fn find_size(&self, screen: [f32; 2]) -> Option<[f32; 2]> {
        let c = Self { size: [1.0, 1.0], ..*self }.clip(self.centre, [1.0, 1.0]).pixel()?;
        let fits = |s: [f32; 2]| (2.0 * c[0] - s[0]).abs() <= 8.0 && (2.0 * c[1] - s[1]).abs() <= 8.0;
        std::iter::once(self.size).chain(std::iter::once(screen)).chain(SIZES).find(|&s| s[0] > 1.0 && fits(s))
    }
}

/// Keeps the size found while the screen and the size the game gives stay the
/// same: once the map moves, its centre may leave the middle of the image.
#[derive(Default)]
pub struct Size {
    given: Option<([f32; 2], [f32; 2])>,
    found: Option<[f32; 2]>,
}

impl Size {
    /// Puts the right size in the view. False when it is not known.
    pub fn apply(&mut self, view: &mut View, screen: [f32; 2]) -> bool {
        if self.given != Some((screen, view.size)) {
            *self = Self { given: Some((screen, view.size)), found: None };
        }
        if self.found.is_none() {
            self.found = view.find_size(screen);
        }
        if let Some(size) = self.found {
            view.size = size;
        }
        self.found.is_some()
    }
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at + 4)) << 32 | u64::from(u32_at(b, at))
}

fn bytes<const N: usize>(mem: &dyn Memory, address: u64) -> Option<[u8; N]> {
    let mut b = [0; N];
    mem.read(address, &mut b).then_some(b)
}

/// A pointer to somewhere a program can have memory.
fn pointer(value: u64) -> Option<u64> {
    (0x1_0000..0x7FFF_FFFF_FFFF).contains(&value).then_some(value)
}

fn pointer_at(mem: &dyn Memory, address: u64) -> Option<u64> {
    pointer(u64_at(&bytes::<8>(mem, address)?, 0))
}

/// Where the game is in memory. None when it is not the version known here.
pub fn find_game(mem: &dyn Memory) -> Option<u64> {
    let known = |&base: &u64| bytes::<8>(mem, base + RVA_MARK) == Some(MARK);
    Some(USUAL_BASE).filter(known).or_else(|| mem.modules().into_iter().find(known))
}

/// The map's camera, among those that listen to the channel: its address and its view.
fn camera(mem: &dyn Memory, base: u64) -> Option<(u64, u64)> {
    let table = pointer_at(mem, base + RVA_CHANNELS)?;
    let head = bytes::<12>(mem, table + 0x20)?;
    let (slots, count) = (pointer(u64_at(&head, 0))?, u32_at(&head, 8));
    if count == 0 || count > 65_536 {
        return None;
    }
    let mut entry = pointer_at(mem, slots + u64::from(CHANNEL % count) * 8);
    let mut link = None;
    for _ in 0..32 {
        let b = bytes::<0x30>(mem, entry?)?;
        if u32_at(&b, 0) == CHANNEL {
            link = pointer(u64_at(&b, 8));
            break;
        }
        entry = pointer(u64_at(&b, 0x28));
    }
    for _ in 0..16 {
        let at = link?;
        let address = at - CAMERA_FROM_LINK;
        if address.is_multiple_of(16)
            && let Some(cam) = bytes::<CAMERA_LEN>(mem, address)
            && pointer(u64_at(&cam, 0)).is_some()
            && u32_at(&cam, CAMERA_FLAGS) & 0x400 == 0
            && CAMERA_SHOWN.iter().all(|&o| cam[o] == 1)
            && let Some(view) = pointer(u64_at(&cam, CAMERA_VIEW))
        {
            return Some((address, view));
        }
        link = pointer_at(mem, at + 0x10);
    }
    None
}

fn read_view(mem: &dyn Memory, base: u64) -> Option<View> {
    let (cam, ctx) = camera(mem, base)?;
    if bytes::<1>(mem, ctx + VIEW_VALID)? != [1] {
        return None;
    }
    let size = bytes::<8>(mem, ctx + VIEW_SIZE)?;
    let size = [f32_at(&size, 0), f32_at(&size, 4)];
    if !size.iter().all(|s| (100.0..=16_384.0).contains(s)) {
        return None;
    }
    // The game may write these while they are read: only two equal readings are kept.
    let read = || Some((bytes::<MATRICES_LEN>(mem, ctx + VIEW_MATRICES)?, bytes::<12>(mem, cam + CAMERA_CENTRE)?));
    for _ in 0..8 {
        let (first, second) = (read()?, read()?);
        if first == second {
            let (b, c) = second;
            let at = |o: usize| -> Matrix { std::array::from_fn(|i| f32_at(&b, o + i * 4)) };
            let m = product(&at(0x200), &product(&product(&at(0x080), &at(0x040)), &at(0x000)));
            let centre = [f32_at(&c, 0), f32_at(&c, 4), f32_at(&c, 8)];
            let sane = m.iter().chain(&centre).all(|v| v.is_finite());
            return sane.then_some(View { m, size, centre });
        }
    }
    None
}

/// `base` comes from `find_game`.
pub fn read(mem: &dyn Memory, base: u64) -> Map {
    let open = pointer_at(mem, base + RVA_MAP).and_then(|map| bytes::<1>(mem, map + MAP_OPEN)) == Some([1]);
    if !open {
        return Map::Closed;
    }
    read_view(mem, base).map_or(Map::Unread, Map::Open)
}

/// The last views with their times, to draw with the one of a few game frames
/// ago (Leonida-Map-Tracker's CameraSyncBuffer).
pub struct Delay {
    views: VecDeque<(f64, View)>,
    /// How long a game frame lasts while the map moves, in seconds.
    frame: f64,
}

/// Game frames the drawing waits: settled in the game on 21/12/2026.
const FRAMES: f64 = 2.0;
const KEPT: usize = 96;
/// Beyond this the map was still, not moving slowly.
const FRAME_MIN: f64 = 0.004;
const FRAME_MAX: f64 = 0.065;

impl Default for Delay {
    fn default() -> Self {
        Self { views: VecDeque::new(), frame: 0.020 }
    }
}

impl Delay {
    pub fn clear(&mut self) {
        self.views.clear();
    }

    pub fn push(&mut self, t: f64, view: View) {
        if self.views.back().is_some_and(|(_, last)| last.size != view.size) {
            self.views.clear();
        }
        if let Some(&(before, last)) = self.views.back() {
            if last == view {
                return; // the same game frame, read again
            }
            let gap = t - before;
            if gap > FRAME_MAX {
                // The map was still: the movement starts one frame ago, it does not spread over the wait.
                let start = t - self.frame.clamp(0.010, 0.035);
                if start > before {
                    self.views.push_back((start, last));
                }
            } else if gap >= FRAME_MIN {
                self.frame = self.frame * 0.8 + gap * 0.2;
            }
        }
        self.views.push_back((t, view));
        while self.views.len() > KEPT {
            self.views.pop_front();
        }
    }

    /// The view to draw with at time `t`.
    pub fn view(&self, t: f64) -> Option<View> {
        let target = t - FRAMES * self.frame;
        let after = self.views.partition_point(|&(at, _)| at <= target);
        let Some(&(t1, b)) = self.views.get(after) else { return self.views.back().map(|v| v.1) };
        let Some(&(t0, a)) = after.checked_sub(1).and_then(|i| self.views.get(i)) else { return Some(b) };
        let k = ((target - t0) / (t1 - t0)) as f32;
        let mix = |a: f32, b: f32| a + (b - a) * k;
        Some(View {
            m: std::array::from_fn(|i| mix(a.m[i], b.m[i])),
            size: b.size,
            centre: std::array::from_fn(|i| mix(a.centre[i], b.centre[i])),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    pub const IDENTITY: Matrix = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
    const MANAGER: u64 = 0x2000_0000;
    const CAMERA: u64 = 0x2200_0000;
    const CONTEXT: u64 = 0x2300_0000;

    /// Memory made of blocks: a read outside of them fails, as in the game.
    #[derive(Default)]
    pub struct Fake {
        blocks: RefCell<Vec<(u64, Vec<u8>)>>,
        modules: Vec<u64>,
    }

    impl Memory for Fake {
        fn read(&self, address: u64, out: &mut [u8]) -> bool {
            self.blocks.borrow().iter().any(|(at, b)| {
                let Some(from) = address.checked_sub(*at).map(|o| o as usize) else { return false };
                let Some(found) = b.get(from..from + out.len()) else { return false };
                out.copy_from_slice(found);
                true
            })
        }

        fn modules(&self) -> Vec<u64> {
            self.modules.clone()
        }
    }

    impl Fake {
        fn block(&self, at: u64, len: usize) {
            self.blocks.borrow_mut().push((at, vec![0; len]));
        }

        pub fn set(&self, address: u64, value: &[u8]) {
            for (at, b) in self.blocks.borrow_mut().iter_mut() {
                if address >= *at && ((address - *at) as usize) < b.len() {
                    let from = (address - *at) as usize;
                    b[from..from + value.len()].copy_from_slice(value);
                    return;
                }
            }
            panic!("no block at {address:x}");
        }

        /// A game with the map open: `size` pixels, centred on `centre`, `scale` pixels per metre, north up.
        pub fn game(size: [f32; 2], centre: [f32; 3], scale: f32) -> Self {
            Self::game_at(USUAL_BASE, size, centre, scale)
        }

        /// The same, put elsewhere in memory, among other modules.
        pub fn game_at(base: u64, size: [f32; 2], centre: [f32; 3], scale: f32) -> Self {
            let g = Self { modules: vec![0x7FF6_0000_0000, base, 0x7FFD_0000_0000], ..Self::default() };
            for (at, len) in [
                (base + RVA_MARK, 8),
                (base + RVA_MAP, 8),
                (base + RVA_CHANNELS, 8),
                (MANAGER, 0x440),
                (0x2100_0000, 0x40),
                (0x2100_1000, 64 * 8),
                (0x2100_2000, 0x30),
                (CAMERA, CAMERA_LEN),
                (CONTEXT + VIEW_SIZE, 0x20),
                (CONTEXT + VIEW_VALID, 1),
                (CONTEXT + VIEW_MATRICES, MATRICES_LEN),
            ] {
                g.block(at, len);
            }
            let ptr = |at: u64, to: u64| g.set(at, &to.to_le_bytes());
            g.set(base + RVA_MARK, &MARK);
            ptr(base + RVA_MAP, MANAGER);
            ptr(base + RVA_CHANNELS, 0x2100_0000);
            ptr(0x2100_0020, 0x2100_1000);
            g.set(0x2100_0028, &64_u32.to_le_bytes());
            ptr(0x2100_1000 + 0x23 * 8, 0x2100_2000);
            g.set(0x2100_2000, &CHANNEL.to_le_bytes());
            ptr(0x2100_2008, CAMERA + CAMERA_FROM_LINK);
            ptr(CAMERA, base + 0x1000);
            g.set(CAMERA + 0x153, &[1]);
            g.set(CAMERA + 0x155, &[1]);
            ptr(CAMERA + CAMERA_VIEW as u64, CONTEXT);
            g.set(CONTEXT + VIEW_VALID, &[1]);
            g.set(CONTEXT + VIEW_SIZE, &size[0].to_le_bytes());
            g.set(CONTEXT + VIEW_SIZE + 4, &size[1].to_le_bytes());
            for at in [0x000, 0x040, 0x080] {
                g.matrix(at, &IDENTITY);
            }
            g.open(true);
            g.look(size, centre, scale);
            g
        }

        fn matrix(&self, at: u64, m: &Matrix) {
            for (i, v) in m.iter().enumerate() {
                self.set(CONTEXT + VIEW_MATRICES + at + i as u64 * 4, &v.to_le_bytes());
            }
        }

        pub fn open(&self, open: bool) {
            self.set(MANAGER + MAP_OPEN, &[u8::from(open)]);
        }

        /// The map stays open; its camera comes and goes.
        pub fn show(&self, shown: bool) {
            self.set(CAMERA + 0x153, &[u8::from(shown)]);
        }

        pub fn look(&self, size: [f32; 2], centre: [f32; 3], scale: f32) {
            self.matrix(0x200, &look(size, centre, scale));
            for (i, v) in centre.iter().enumerate() {
                self.set(CAMERA + CAMERA_CENTRE + i as u64 * 4, &v.to_le_bytes());
            }
        }
    }

    fn look(size: [f32; 2], c: [f32; 3], scale: f32) -> Matrix {
        let mut m = IDENTITY;
        (m[0], m[5]) = (scale, -scale);
        (m[12], m[13]) = (size[0] / 2.0 - scale * c[0], size[1] / 2.0 + scale * c[1]);
        m
    }

    pub fn flat(x: f32) -> View {
        View { m: look([1920.0, 1200.0], [x, 0.0, 0.0], 1.0), size: [1920.0, 1200.0], centre: [x, 0.0, 0.0] }
    }

    const SCREEN: [f32; 2] = [1920.0, 1200.0];

    #[test]
    fn the_centre_falls_in_the_middle_and_north_is_up() {
        let g = Fake::game(SCREEN, [-850.0, 420.0, 12.0], 2.0);
        assert_eq!(find_game(&g), Some(USUAL_BASE));
        let Map::Open(v) = read(&g, USUAL_BASE) else { panic!("not read") };
        assert_eq!(v.clip([-850.0, 420.0, 12.0], SCREEN).pixel(), Some([960.0, 600.0]));
        assert_eq!(v.clip([-650.0, 520.0, 12.0], SCREEN).pixel(), Some([1360.0, 400.0]));
    }

    #[test]
    fn the_game_is_found_wherever_windows_put_it() {
        let base = 0x7FFC_B64D_0000;
        let g = Fake::game_at(base, SCREEN, [-850.0, 420.0, 12.0], 2.0);
        assert_eq!(find_game(&g), Some(base));
        let Map::Open(v) = read(&g, base) else { panic!("not read") };
        assert_eq!(v.clip([-850.0, 420.0, 12.0], SCREEN).pixel(), Some([960.0, 600.0]));
        // Another version there: nothing is taken for the game.
        g.set(base + RVA_MARK, &[0; 8]);
        assert_eq!(find_game(&g), None);
    }

    #[test]
    fn the_four_matrices_apply_in_the_games_order() {
        let g = Fake::game(SCREEN, [0.0; 3], 1.0);
        let shift = |x: f32, y: f32| { let mut m = IDENTITY; (m[12], m[13]) = (x, y); m };
        let grow = |k: f32| { let mut m = IDENTITY; (m[0], m[5]) = (k, k); m };
        for (at, m) in [(0x000, shift(1.0, 0.0)), (0x040, grow(2.0)), (0x080, shift(0.0, 5.0)), (0x200, grow(3.0))] {
            g.matrix(at, &m);
        }
        let Map::Open(v) = read(&g, USUAL_BASE) else { panic!("not read") };
        // (1, 1), one to the right, doubled, five down, tripled.
        assert_eq!(v.clip([1.0, 1.0, 0.0], v.size).pixel(), Some([12.0, 21.0]));
    }

    #[test]
    fn a_wrong_size_is_corrected_and_the_right_one_kept_while_the_map_moves() {
        let mut size = Size::default();
        let mut v = View { size: [2400.0, 1500.0], ..flat(0.0) };
        assert!(size.apply(&mut v, SCREEN));
        assert_eq!(v.size, SCREEN);
        // The centre is no longer in the middle: the size found before still holds.
        let mut moved = View { size: [2400.0, 1500.0], centre: [700.0, 0.0, 0.0], ..flat(0.0) };
        assert_eq!(moved.find_size(SCREEN), None);
        assert!(size.apply(&mut moved, SCREEN));
        assert_eq!(moved.size, SCREEN);
        assert!(!size.apply(&mut moved, [1000.0, 700.0]), "another screen starts over");
        // The game aims at 4K and the screen is smaller: the drawing is scaled.
        let mut big = View { m: look([3840.0, 2160.0], [0.0; 3], 1.0), size: [3840.0, 2160.0], centre: [0.0; 3] };
        assert!(Size::default().apply(&mut big, SCREEN));
        assert_eq!(big.clip([0.0; 3], SCREEN).pixel(), Some([960.0, 600.0]));
    }

    #[test]
    fn a_closed_map_a_missing_camera_and_unreadable_memory_are_told_apart() {
        let g = Fake::game(SCREEN, [0.0; 3], 1.0);
        g.set(CAMERA + 0x153, &[0]);
        assert_eq!(read(&g, USUAL_BASE), Map::Unread);
        g.open(false);
        assert_eq!(read(&g, USUAL_BASE), Map::Closed);
        assert_eq!(read(&Fake::default(), USUAL_BASE), Map::Closed);
        assert_eq!(find_game(&Fake::default()), None);
    }

    /// The map slides by 10 per frame, a frame every 20 ms, from time 1.
    fn sliding(frames: usize) -> Delay {
        let mut d = Delay::default();
        for i in 0..=frames {
            d.push(1.0 + i as f64 * 0.020, flat(i as f32 * 10.0));
        }
        d
    }

    #[test]
    fn the_drawing_is_two_frames_behind_and_catches_up_when_the_map_stops() {
        let d = sliding(10);
        assert!((d.view(1.200).unwrap().centre[0] - 80.0).abs() < 0.01);
        // The matrix follows too, and moves smoothly between two frames.
        assert!((d.view(1.210).unwrap().m[12] - (960.0 - 85.0)).abs() < 0.01);
        assert_eq!(d.view(2.0).unwrap(), flat(100.0));
        assert_eq!(Delay::default().view(1.0), None);
        assert_eq!(sliding(500).views.len(), KEPT);
    }

    #[test]
    fn after_a_wait_the_movement_starts_from_the_old_place() {
        let mut d = Delay::default();
        d.push(1.0, flat(0.0));
        d.push(1.005, flat(0.0)); // the same frame, read again
        d.push(3.0, flat(10.0));
        assert_eq!(d.views.len(), 3);
        assert_eq!(d.view(3.0).unwrap().centre[0], 0.0);
        assert!((d.view(3.030).unwrap().centre[0] - 5.0).abs() < 0.01);
    }
}
