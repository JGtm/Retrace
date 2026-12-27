//! Draws with Vulkan when VISE does not draw. On Linux the game runs under
//! Proton, whose Direct3D 12 is made of Vulkan, and VISE sometimes leaves its
//! own drawing off there: no extension is then asked to draw any more.
//!
//! Mods come after the game has made its images. The functions that show and
//! make them are given a detour (`detour`), then the game is told once that its
//! images are no longer the best ones: it makes them again, as after a change
//! of size, and all there is to know about them is seen then.
//!
//! The programs of the graphics card are compiled by hand after a change:
//! glslangValidator -V --target-env vulkan1.0 -o formes.vert.spv formes.vert
//! and the same for formes.frag.

mod detour;
#[cfg(test)]
mod faux_jeu;
mod lettres;
mod rendu;
mod vk;

use crate::dessin::Canvas;
use detour::Detour;
use lettres::Letters;
use rendu::{Images, Painter, Shape, Sheet};
use std::cell::Cell;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use vk::{Extent, Functions, Handle, PresentInfo, SUBOPTIMAL, SUCCESS, SwapchainInfo};

/// How many times the game is asked to make its images again.
const ASKS: usize = 3;

/// What this module needs from the rest.
#[derive(Clone, Copy)]
pub struct Owner {
    /// Whether to draw now.
    pub wanted: fn() -> bool,
    /// Draws on a screen of this size.
    pub draw: fn([f32; 2], &mut dyn Canvas),
    pub log: fn(&str),
    /// Runs this, and stops everything after an internal error.
    pub guarded: fn(&mut dyn FnMut()),
}

struct Chain {
    images: Images,
    painter: Option<Painter>,
    /// Nothing can be drawn on these.
    refused: bool,
}

#[derive(Default)]
struct State {
    chains: Vec<Chain>,
    /// Those of another window: VISE's own menu.
    others: Vec<Handle>,
    asked: Vec<Handle>,
    shapes: Vec<Shape>,
}

static OWNER: OnceLock<Owner> = OnceLock::new();
static VULKAN: OnceLock<Functions> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The functions themselves: present, create and destroy a swapchain, destroy
/// a device, ask what a window accepts.
static ORIGINALS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
const NAMES: [&CStr; 5] = [
    c"vkQueuePresentKHR",
    c"vkCreateSwapchainKHR",
    c"vkDestroySwapchainKHR",
    c"vkDestroyDevice",
    c"vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
];

thread_local! {
    /// The card this thread last asked about: the game does it just before it makes its images.
    static CARD: Cell<Handle> = const { Cell::new(0) };
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut *mut c_void) -> i32;
    fn RtlCaptureStackBackTrace(skip: u32, count: u32, frames: *mut *const c_void, hash: *mut u32) -> u16;
}

fn module(name: &str) -> *mut c_void {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: A name with its end.
    unsafe { GetModuleHandleW(name.as_ptr()) }
}

/// The module that holds this address.
fn module_of(at: *const c_void) -> *mut c_void {
    let mut found = std::ptr::null_mut();
    // SAFETY: Any address is accepted; no reference is taken.
    unsafe { GetModuleHandleExW(4 | 2, at, &mut found) };
    found
}

/// The first module outside this one among those that called us.
fn caller() -> *mut c_void {
    let mut frames = [std::ptr::null(); 16];
    // SAFETY: Windows writes at most 16 addresses.
    let count = unsafe { RtlCaptureStackBackTrace(0, 16, frames.as_mut_ptr(), std::ptr::null_mut()) };
    let ours = module_of(present as *const c_void);
    frames[..usize::from(count)].iter().map(|at| module_of(*at)).find(|m| *m != ours).unwrap_or(std::ptr::null_mut())
}

/// The game draws with Direct3D 12, VISE's own window with Direct3D 11.
fn another_window() -> bool {
    let other = module("d3d11.dll");
    !other.is_null() && caller() == other
}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn log(text: &str) {
    if let Some(owner) = OWNER.get() {
        (owner.log)(&format!("Vulkan : {text}"));
    }
}

/// Whether this is Linux: Wine has this library, Windows does not.
pub fn on_linux() -> bool {
    !module("winevulkan.dll").is_null()
}

/// Puts the detours in place, for good. Err says why not.
pub fn install(owner: Owner) -> Result<(), &'static str> {
    const PIN_FROM_ADDRESS: u32 = 1 | 4;
    let vulkan = module("vulkan-1.dll");
    if vulkan.is_null() {
        return Err("absent de ce jeu");
    }
    if OWNER.set(owner).is_err() {
        return Ok(()); // already there
    }
    let functions = Functions::load(vulkan).ok_or("fonctions absentes")?;
    let _ = VULKAN.set(functions);
    let mut pinned = std::ptr::null_mut();
    // SAFETY: An address of this module, which must stay: the game will call it.
    if unsafe { GetModuleHandleExW(PIN_FROM_ADDRESS, present as *const c_void, &mut pinned) } == 0 {
        return Err("module non retenu");
    }
    let hooks = [present as *const () as usize, create as *const () as usize, destroy as *const () as usize, destroy_device as *const () as usize, capabilities as *const () as usize];
    let mut detours = Vec::new();
    for ((name, hook), original) in NAMES.into_iter().zip(hooks).zip(&ORIGINALS) {
        let target = vk::address(vulkan, name).ok_or("fonctions absentes")?;
        // SAFETY: The function of that name, and ours of the same type.
        let detour = unsafe { Detour::new(target, hook) }.ok_or("fonctions inattendues")?;
        original.store(detour.original(), Ordering::Release);
        detours.push(detour);
    }
    *state() = Some(State::default());
    if !detour::enable(&detours) {
        *state() = None;
        return Err("fonctions protegees");
    }
    Ok(())
}

/// To be used in an unsafe block.
macro_rules! original {
    ($n:literal, $kind:ty) => {
        // Set before the detour that leads here, from the function of this type.
        std::mem::transmute::<usize, $kind>(ORIGINALS[$n].load(Ordering::Acquire))
    };
}

fn guarded(mut f: impl FnMut()) {
    if let Some(owner) = OWNER.get() {
        (owner.guarded)(&mut f);
    }
}

unsafe extern "system" fn capabilities(card: Handle, surface: Handle, out: *mut c_void) -> i32 {
    CARD.set(card);
    // SAFETY: The caller's own arguments.
    unsafe { original!(4, vk::SurfaceCapabilities)(card, surface, out) }
}

unsafe extern "system" fn create(device: Handle, info: *const SwapchainInfo, allocator: *const c_void, out: *mut Handle) -> i32 {
    // SAFETY: The caller's own arguments.
    let result = unsafe { original!(1, vk::CreateSwapchain)(device, info, allocator, out) };
    if result == SUCCESS {
        // SAFETY: Vulkan has just read the one and written the other.
        let (info, swapchain) = unsafe { (*info, *out) };
        let other = another_window();
        guarded(|| {
            let mut state = state();
            let Some(state) = state.as_mut() else { return };
            if other {
                state.others.push(swapchain);
                return;
            }
            let images = Images {
                swapchain,
                device,
                card: CARD.get(),
                format: info.format,
                space: info.space,
                usage: info.usage,
                layers: info.layers,
                size: info.extent,
            };
            let Extent { w, h } = info.extent;
            log(&format!("images du jeu {w}x{h}, format {}, espace {}", info.format, info.space));
            state.chains.push(Chain { images, painter: None, refused: images.card == 0 });
        });
    }
    result
}

/// Takes back all that was made for some swapchains. Gives, for each, its
/// device and what is to be destroyed after it.
fn forget(gone: impl Fn(&Images) -> bool) -> Vec<(Handle, Vec<Handle>)> {
    let mut late = Vec::new();
    guarded(|| {
        let (mut state, Some(vk)) = (state(), VULKAN.get()) else { return };
        let Some(state) = state.as_mut() else { return };
        while let Some(i) = state.chains.iter().position(|c| gone(&c.images)) {
            let chain = state.chains.swap_remove(i);
            if let Some(painter) = chain.painter {
                late.push((chain.images.device, painter.free(vk)));
            }
        }
    });
    late
}

fn destroy_signals(late: Vec<(Handle, Vec<Handle>)>) {
    let Some(vk) = VULKAN.get() else { return };
    for (device, signals) in late {
        for signal in signals {
            // SAFETY: Made by `Painter`; nothing waits for them any more.
            unsafe { (vk.destroy_semaphore)(device, signal, std::ptr::null()) };
        }
    }
}

unsafe extern "system" fn destroy(device: Handle, swapchain: Handle, allocator: *const c_void) {
    let late = forget(|images| images.device == device && images.swapchain == swapchain);
    if let Some(state) = state().as_mut() {
        // The same number may be given to another one later.
        state.others.retain(|other| *other != swapchain);
        state.asked.retain(|asked| *asked != swapchain);
    }
    // SAFETY: The caller's own arguments.
    unsafe { original!(2, vk::DestroySwapchain)(device, swapchain, allocator) };
    destroy_signals(late);
}

unsafe extern "system" fn destroy_device(device: Handle, allocator: *const c_void) {
    destroy_signals(forget(|images| images.device == device));
    // SAFETY: The caller's own arguments.
    unsafe { original!(3, vk::DestroyDevice)(device, allocator) }
}

/// What becomes of an image about to be shown.
enum Next {
    AsItIs,
    /// To be shown after this signal.
    Drawn(Handle),
    /// Its swapchain is not known: the game is to make another.
    Again,
}

unsafe extern "system" fn present(queue: Handle, info: *const PresentInfo) -> i32 {
    let mut next = Next::AsItIs;
    if OWNER.get().is_some_and(|owner| (owner.wanted)()) {
        // SAFETY: The caller's table, valid during this call.
        guarded(|| next = unsafe { before(queue, &*info) });
    }
    // SAFETY: The caller's own arguments, but for what to wait for: our
    // drawing did wait for the rest.
    unsafe {
        let present = original!(0, vk::Present);
        match next {
            Next::AsItIs => present(queue, info),
            Next::Drawn(signal) => present(queue, &PresentInfo { waits: 1, wait_list: &signal, ..*info }),
            Next::Again => match present(queue, info) {
                SUCCESS => SUBOPTIMAL,
                other => other,
            },
        }
    }
}

unsafe fn before(queue: Handle, info: &PresentInfo) -> Next {
    let (mut state, Some(vk), Some(owner)) = (state(), VULKAN.get(), OWNER.get()) else { return Next::AsItIs };
    let Some(State { chains, others, asked, shapes }) = state.as_mut() else { return Next::AsItIs };
    if info.chains != 1 {
        return Next::AsItIs;
    }
    // SAFETY: One swapchain and one image, just checked, and `waits` signals.
    let (swapchain, index, waits) = unsafe {
        let waits = if info.waits == 0 { &[][..] } else { std::slice::from_raw_parts(info.wait_list, info.waits as usize) };
        (*info.chain_list, *info.indices, waits)
    };
    let Some(chain) = chains.iter_mut().find(|c| c.images.swapchain == swapchain) else {
        if others.contains(&swapchain) || asked.len() >= ASKS || asked.contains(&swapchain) {
            return Next::AsItIs;
        }
        if another_window() {
            others.push(swapchain);
            return Next::AsItIs;
        }
        asked.push(swapchain);
        return Next::Again;
    };
    if chain.refused {
        return Next::AsItIs;
    }
    let Extent { w, h } = chain.images.size;
    let screen = [w as f32, h as f32];
    shapes.clear();
    (owner.draw)(screen, &mut Sheet { shapes, screen });
    if shapes.is_empty() {
        return Next::AsItIs;
    }
    if chain.painter.is_none() {
        let new = match rendu::family(vk, &chain.images, queue) {
            Some(family) => Painter::new(vk, &chain.images, family, letters(screen)),
            None => Err("file sans dessin"),
        };
        match new {
            Ok(painter) => {
                log("pret a dessiner");
                chain.painter = Some(painter);
            }
            Err(why) => {
                log(&format!("dessin refuse, {why}"));
                chain.refused = true;
            }
        }
    }
    let Some(painter) = &mut chain.painter else { return Next::AsItIs };
    // SAFETY: The game shows this image with this queue, ours during the call.
    match unsafe { painter.draw(vk, queue, index, waits, shapes) } {
        Ok(Some(signal)) => Next::Drawn(signal),
        Ok(None) => Next::AsItIs,
        Err(why) => {
            log(&format!("dessin arrete, {why}"));
            chain.refused = true;
            Next::AsItIs
        }
    }
}

/// The letters for this screen, made once for each size.
fn letters(screen: [f32; 2]) -> Option<&'static Letters> {
    type Known = Vec<(u32, Option<&'static Letters>)>;
    static KNOWN: Mutex<Known> = Mutex::new(Vec::new());
    let u = crate::barre::unit(screen);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, letters)) = known.iter().find(|k| k.0 == u.to_bits()) {
        return *letters;
    }
    let new = lettres::make(u).map(|l| &*Box::leak(Box::new(l)));
    known.push((u.to_bits(), new));
    new
}
