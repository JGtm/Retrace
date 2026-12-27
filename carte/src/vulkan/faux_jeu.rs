//! A game as Proton makes one: it draws with Vulkan, had made its images before
//! the mod came, and makes them again when told that they are not the best. What
//! it shows is read back. Its window is never shown.
//! With VK_ADD_LAYER_PATH set to a folder with Khronos' validation layer, each
//! wrong use of Vulkan makes the test fail.

use super::vk::*;
use super::*;
use crate::barre::{self, Held, Shown};
use crate::dessin::{BLUE, PEACH};
use std::ffi::c_char;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicU32};

type Ptr = *const c_void;

tables! {
    AppInfo { kind: u32, next: Ptr, name: Ptr, version: u32, engine: Ptr, engine_version: u32, api: u32 }
    InstanceInfo {
        kind: u32, next: Ptr, flags: u32, app: *const AppInfo, layers: u32, layer_list: *const *const c_char,
        extensions: u32, extension_list: *const *const c_char,
    }
    QueueInfo { kind: u32, next: Ptr, flags: u32, family: u32, count: u32, priorities: *const f32 }
    DeviceInfo {
        kind: u32, next: Ptr, flags: u32, queues: u32, queue_list: *const QueueInfo, layers: u32, layer_list: Ptr,
        extensions: u32, extension_list: *const *const c_char, features: Ptr,
    }
    WindowInfo { kind: u32, next: Ptr, flags: u32, program: usize, window: usize }
    MessengerInfo { kind: u32, next: Ptr, flags: u32, severity: u32, types: u32, callback: usize, user: usize }
    Message { kind: u32, next: Ptr, flags: u32, id: Ptr, number: i32, text: *const c_char }
    Barrier {
        kind: u32, next: Ptr, from_access: u32, to_access: u32, before: u32, after: u32, from: u32, to: u32,
        image: Handle, range: [u32; 5],
    }
    Copy { offset: u64, row: u32, rows: u32, layers: [u32; 4], at: [i32; 3], size: [u32; 3] }
}

functions! { Own {
    wait_idle c"vkDeviceWaitIdle" unsafe extern "system" fn(Handle) -> i32;
    create_instance c"vkCreateInstance" unsafe extern "system" fn(*const InstanceInfo, Ptr, *mut Handle) -> i32;
    destroy_instance c"vkDestroyInstance" unsafe extern "system" fn(Handle, Ptr);
    layers c"vkEnumerateInstanceLayerProperties" unsafe extern "system" fn(*mut u32, *mut [u8; 520]) -> i32;
    instance_address c"vkGetInstanceProcAddr" unsafe extern "system" fn(Handle, *const c_char) -> usize;
    cards c"vkEnumeratePhysicalDevices" unsafe extern "system" fn(Handle, *mut u32, *mut Handle) -> i32;
    create_surface c"vkCreateWin32SurfaceKHR" unsafe extern "system" fn(Handle, *const WindowInfo, Ptr, *mut Handle) -> i32;
    destroy_surface c"vkDestroySurfaceKHR" unsafe extern "system" fn(Handle, Handle, Ptr);
    capabilities c"vkGetPhysicalDeviceSurfaceCapabilitiesKHR" unsafe extern "system" fn(Handle, Handle, *mut [u32; 13]) -> i32;
    formats c"vkGetPhysicalDeviceSurfaceFormatsKHR" unsafe extern "system" fn(Handle, Handle, *mut u32, *mut [i32; 2]) -> i32;
    create_device c"vkCreateDevice" unsafe extern "system" fn(Handle, *const DeviceInfo, Ptr, *mut Handle) -> i32;
    destroy_device c"vkDestroyDevice" DestroyDevice;
    create_swapchain c"vkCreateSwapchainKHR" CreateSwapchain;
    destroy_swapchain c"vkDestroySwapchainKHR" DestroySwapchain;
    acquire c"vkAcquireNextImageKHR" unsafe extern "system" fn(Handle, Handle, u64, Handle, Handle, *mut u32) -> i32;
    present c"vkQueuePresentKHR" Present;
    barrier c"vkCmdPipelineBarrier" unsafe extern "system" fn(Handle, u32, u32, u32, u32, Ptr, u32, Ptr, u32, *const Barrier);
    clear c"vkCmdClearColorImage" unsafe extern "system" fn(Handle, Handle, u32, *const [f32; 4], u32, *const [u32; 5]);
    copy c"vkCmdCopyImageToBuffer" unsafe extern "system" fn(Handle, Handle, u32, Handle, u32, *const Copy);
} }

#[link(name = "user32")]
unsafe extern "system" {
    #[allow(clippy::too_many_arguments)]
    fn CreateWindowExW(
        ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: usize,
        menu: usize, program: usize, user: usize,
    ) -> usize;
    fn SetWindowPos(window: usize, after: usize, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn DestroyWindow(window: usize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
}

const TRANSFER_SOURCE: u32 = 6;
const TRANSFER_TARGET: u32 = 7;
const PRESENTED: u32 = 1_000_001_002;
const RANGE: [u32; 5] = [1, 0, 1, 0, 1];
const GREY: [f32; 4] = [0.2, 0.2, 0.2, 1.0];

static WANTED: AtomicBool = AtomicBool::new(true);
static DRAWN: AtomicU32 = AtomicU32::new(0);
static WRONG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "system" fn message(_: u32, _: u32, data: *const Message, _: Ptr) -> u32 {
    let text = unsafe { CStr::from_ptr((*data).text) }.to_string_lossy().into_owned();
    eprintln!("Vulkan: {text}");
    WRONG.lock().unwrap().push(text);
    0
}

/// A line, shapes, and all that the map writes.
fn scene(screen: [f32; 2], canvas: &mut dyn Canvas) {
    DRAWN.fetch_add(1, Ordering::Relaxed);
    canvas.rect([100.0, 100.0, 200.0, 100.0], [1.0, 0.0, 0.0, 1.0], 0.0);
    canvas.rect([350.0, 100.0, 200.0, 100.0], [0.0, 1.0, 0.0, 1.0], 40.0);
    canvas.disc([700.0, 150.0], 50.0, [0.0, 0.0, 1.0, 1.0]);
    canvas.ring([850.0, 150.0], 40.0, [1.0, 1.0, 1.0, 1.0], 10.0);
    canvas.rect([950.0, 100.0, 100.0, 100.0], [1.0, 1.0, 1.0, 0.5], 0.0);
    for i in 0..60 {
        let at = |i: i32| [100.0 + i as f32 * 12.0, 350.0 + 60.0 * (i as f32 / 6.0).sin()];
        let colour = if i < 30 { BLUE } else { PEACH };
        canvas.line(at(i), at(i + 1), colour, 6.0);
    }
    let player = crate::lecteur::tests::player(true);
    barre::bar(canvas, screen, &player, Shown::Pad, &Held { main: 0.6, second: 0.0, two: true, now: 0.0 }, &barre::FRENCH);
}

/// Two images on their way at most.
struct Turn {
    commands: Handle,
    done: Handle,
    taken: Handle,
}

struct Game {
    vk: Functions,
    own: Own,
    instance: Handle,
    messenger: Handle,
    window: usize,
    surface: Handle,
    card: Handle,
    device: Handle,
    queue: Handle,
    pool: Handle,
    turns: Vec<Turn>,
    turn: usize,
    swapchain: Handle,
    size: Extent,
    format: i32,
    /// Each image, and what says that it is drawn.
    images: Vec<(Handle, Handle)>,
    /// Those shown since the last picture: they come back in any order.
    shown: Vec<u32>,
    /// A buffer, its memory and where it is.
    back: (Handle, Handle, usize),
}

fn ok(result: i32) {
    assert!(result >= 0, "Vulkan answered {result}");
}

fn new(f: impl FnOnce(*mut Handle) -> i32) -> Handle {
    let mut handle = 0;
    ok(f(&mut handle));
    handle
}

impl Game {
    /// None on a computer without Vulkan.
    unsafe fn start(vulkan: *mut c_void) -> Option<Self> {
        let (vk, own) = (Functions::load(vulkan)?, Own::load(vulkan)?);
        unsafe {
            let mut count = 0;
            (own.layers)(&mut count, std::ptr::null_mut());
            let mut layers = vec![[0; 520]; count as usize];
            (own.layers)(&mut count, layers.as_mut_ptr());
            let checking = c"VK_LAYER_KHRONOS_validation";
            let checked = layers.iter().any(|l| l.starts_with(checking.to_bytes_with_nul()));
            println!("wrong uses of Vulkan are {}", if checked { "looked for" } else { "NOT looked for: no validation layer" });
            let extensions = [c"VK_KHR_surface", c"VK_KHR_win32_surface", c"VK_EXT_swapchain_colorspace", c"VK_EXT_debug_utils"].map(CStr::as_ptr);
            let app = AppInfo { api: 1 << 22 | 1 << 12, ..Default::default() };
            let layer = checking.as_ptr();
            let info = InstanceInfo {
                kind: 1,
                app: &app,
                layers: checked.into(),
                layer_list: &layer,
                extensions: if checked { 4 } else { 3 },
                extension_list: extensions.as_ptr(),
                ..Default::default()
            };
            let mut instance = 0;
            if (own.create_instance)(&info, null(), &mut instance) != SUCCESS {
                return None;
            }
            let mut messenger = 0;
            if checked {
                let make = (own.instance_address)(instance, c"vkCreateDebugUtilsMessengerEXT".as_ptr());
                let make: Create<MessengerInfo> = std::mem::transmute(make);
                let info = MessengerInfo { kind: 1_000_128_004, severity: 0x1100, types: 2, callback: message as *const () as usize, ..Default::default() };
                messenger = new(|h| make(instance, &info, null(), h));
            }
            let (mut count, mut card) = (1, 0);
            if (own.cards)(instance, &mut count, &mut card) < 0 || count == 0 {
                return None;
            }
            let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
            let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0x8000_0000, 0, 0, 1280, 720, 0, 0, 0, 0);
            assert_ne!(window, 0);
            let info = WindowInfo { kind: 1_000_009_000, window, ..Default::default() };
            let surface = new(|h| (own.create_surface)(instance, &info, null(), h));

            // Every queue, so that each family may be asked for its own, as Wine allows.
            let mut count = 16;
            let mut families = [FamilyProperties::default(); 16];
            (vk.family_properties)(card, &mut count, families.as_mut_ptr());
            let priorities = [1.0; 64];
            let queues: Vec<_> = families[..count as usize].iter().enumerate()
                .map(|(n, f)| QueueInfo { kind: 2, family: n as u32, count: f.queues, priorities: priorities.as_ptr(), ..Default::default() })
                .collect();
            let family = families.iter().position(|f| f.flags & 1 != 0)? as u32;
            let extension = c"VK_KHR_swapchain".as_ptr();
            let info = DeviceInfo { kind: 3, queues: count, queue_list: queues.as_ptr(), extensions: 1, extension_list: &extension, ..Default::default() };
            let device = new(|h| (own.create_device)(card, &info, null(), h));
            let mut queue = 0;
            (vk.device_queue)(device, family, 0, &mut queue);
            let info = CommandPoolInfo { kind: 39, flags: 2, family, ..Default::default() };
            let pool = new(|h| (vk.create_command_pool)(device, &info, null(), h));
            let turns = (0..2).map(|_| Turn {
                commands: new(|h| (vk.allocate_commands)(device, &CommandInfo { kind: 40, pool, count: 1, ..Default::default() }, h)),
                done: new(|h| (vk.create_fence)(device, &PlainInfo { kind: 8, flags: 1, ..Default::default() }, null(), h)),
                taken: new(|h| (vk.create_semaphore)(device, &PlainInfo { kind: 9, ..Default::default() }, null(), h)),
            }).collect();

            let info = BufferInfo { kind: 12, size: 2000 * 1200 * 8, usage: 2, ..Default::default() };
            let buffer = new(|h| (vk.create_buffer)(device, &info, null(), h));
            let (mut needs, mut memory) = (MemoryNeeds::default(), MemoryProperties::default());
            (vk.buffer_needs)(device, buffer, &mut needs);
            (vk.memory_properties)(card, &mut memory);
            let memory_type = (0..memory.types).find(|&n| needs.types >> n & 1 != 0 && memory.type_list[n as usize].flags & 14 == 14).unwrap();
            let info = AllocateInfo { kind: 5, size: needs.size, memory_type, ..Default::default() };
            let memory = new(|h| (vk.allocate)(device, &info, null(), h));
            let mut at = std::ptr::null_mut();
            ok((vk.bind_buffer)(device, buffer, memory, 0));
            ok((vk.map)(device, memory, 0, WHOLE, 0, &mut at));
            Some(Self {
                vk, own, instance, messenger, window, surface, card, device, queue, pool, turns, turn: 0, swapchain: 0,
                size: Extent::default(), format: 0, images: Vec::new(), shown: Vec::new(), back: (buffer, memory, at as usize),
            })
        }
    }

    /// Whether this window can show images of this kind.
    unsafe fn shows(&self, format: i32, space: i32) -> bool {
        let mut count = 64;
        let mut list = [[0; 2]; 64];
        ok(unsafe { (self.own.formats)(self.card, self.surface, &mut count, list.as_mut_ptr()) });
        list[..count as usize].contains(&[format, space])
    }

    /// Makes the images, or makes them again, as Proton does.
    unsafe fn make_images(&mut self, w: i32, h: i32, format: i32, space: i32) {
        unsafe {
            self.drop_images();
            SetWindowPos(self.window, 0, 0, 0, w, h, 0x16);
            let mut can = [0; 13];
            ok((self.own.capabilities)(self.card, self.surface, &mut can));
            self.size = Extent { w: can[2], h: can[3] };
            assert_eq!([can[2], can[3]], [w as u32, h as u32]);
            self.format = format;
            let info = SwapchainInfo {
                kind: 1_000_001_000, surface: self.surface, min_images: 3.max(can[0]), format, space, extent: self.size, layers: 1,
                usage: 0x13, transform: 1, alpha: 1, mode: 0, clipped: 1, ..Default::default()
            };
            self.swapchain = new(|h| (self.own.create_swapchain)(self.device, &info, null(), h));
            let mut count = 0;
            ok((self.vk.swapchain_images)(self.device, self.swapchain, &mut count, std::ptr::null_mut()));
            let mut list = vec![0; count as usize];
            ok((self.vk.swapchain_images)(self.device, self.swapchain, &mut count, list.as_mut_ptr()));
            let info = PlainInfo { kind: 9, ..Default::default() };
            self.images = list.into_iter().map(|i| (i, new(|h| (self.vk.create_semaphore)(self.device, &info, null(), h)))).collect();
        }
    }

    unsafe fn drop_images(&mut self) {
        unsafe {
            ok((self.own.wait_idle)(self.device));
            if self.swapchain != 0 {
                (self.own.destroy_swapchain)(self.device, self.swapchain, null());
            }
            self.shown.clear();
            for (_, drawn) in self.images.drain(..) {
                (self.vk.destroy_semaphore)(self.device, drawn, null());
            }
            self.swapchain = 0;
        }
    }

    unsafe fn barrier(&self, commands: Handle, image: Handle, before: u32, after: u32) {
        let one = Barrier { kind: 45, from_access: 0x1800, to_access: 0x1800, before, after, image, range: RANGE, ..Default::default() };
        unsafe { (self.own.barrier)(commands, 0x1000, 0x1000, 0, 0, null(), 0, null(), 1, &one) };
    }

    /// Shows a grey image. With `read`, first copies what the image it takes
    /// showed last, if it did. Gives Vulkan's answer, and whether it copied.
    unsafe fn show(&mut self, read: bool) -> (i32, bool) {
        let turn = &self.turns[self.turn % 2];
        self.turn += 1;
        unsafe {
            ok((self.vk.wait_fences)(self.device, 1, &turn.done, 1, 5_000_000_000));
            ok((self.vk.reset_fences)(self.device, 1, &turn.done));
            let mut index = 0;
            ok((self.own.acquire)(self.device, self.swapchain, 5_000_000_000, turn.taken, 0, &mut index));
            let (image, drawn) = self.images[index as usize];
            let read = read && self.shown.contains(&index);
            self.shown.push(index);
            let commands = turn.commands;
            ok((self.vk.begin)(commands, &Begin { kind: 42, flags: 1, ..Default::default() }));
            if read {
                self.barrier(commands, image, PRESENTED, TRANSFER_SOURCE);
                let copy = Copy { layers: [1, 0, 0, 1], size: [self.size.w, self.size.h, 1], ..Default::default() };
                (self.own.copy)(commands, image, TRANSFER_SOURCE, self.back.0, 1, &copy);
            }
            self.barrier(commands, image, if read { TRANSFER_SOURCE } else { 0 }, TRANSFER_TARGET);
            (self.own.clear)(commands, image, TRANSFER_TARGET, &GREY, 1, &RANGE);
            self.barrier(commands, image, TRANSFER_TARGET, PRESENTED);
            ok((self.vk.end)(commands));
            let submit = Submit {
                kind: 4, waits: 1, wait_list: &turn.taken, wait_stages: &0x1000, commands: 1, command_list: &commands, signals: 1,
                signal_list: &drawn, ..Default::default()
            };
            ok((self.vk.submit)(self.queue, 1, &submit, turn.done));
            let info = PresentInfo {
                kind: 1_000_001_001, waits: 1, wait_list: &drawn, chains: 1, chain_list: &self.swapchain, indices: &index, ..Default::default()
            };
            ((self.own.present)(self.queue, &info), read)
        }
    }

    /// Shows a few images, then gives what the window shows, in colours from 0 to 1.
    unsafe fn picture(&mut self) -> Picture {
        unsafe {
            self.shown.clear();
            let read = (0..100).any(|_| {
                let (result, read) = self.show(true);
                ok(result);
                ok((self.own.wait_idle)(self.device));
                read
            });
            assert!(read, "no image came back");
            let (w, h) = (self.size.w as usize, self.size.h as usize);
            let wide = if self.format == 97 { 8 } else { 4 };
            let bytes = std::slice::from_raw_parts(self.back.2 as *const u8, w * h * wide);
            let pixels = bytes.chunks_exact(wide).map(|b| {
                let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                match self.format {
                    97 => [0, 2, 4].map(|i| half(u16::from_le_bytes([b[i], b[i + 1]]))),
                    64 => [0, 10, 20].map(|s| (v >> s & 1023) as f32 / 1023.0),
                    _ => [2, 1, 0].map(|i| b[i] as f32 / 255.0),
                }
            }).collect();
            Picture { w, pixels }
        }
    }

    unsafe fn stop(mut self) {
        unsafe {
            self.drop_images();
            for turn in &self.turns {
                (self.vk.destroy_fence)(self.device, turn.done, null());
                (self.vk.destroy_semaphore)(self.device, turn.taken, null());
            }
            (self.vk.destroy_command_pool)(self.device, self.pool, null());
            (self.vk.destroy_buffer)(self.device, self.back.0, null());
            (self.vk.free)(self.device, self.back.1, null());
            (self.own.destroy_device)(self.device, null());
            (self.own.destroy_surface)(self.instance, self.surface, null());
            if self.messenger != 0 {
                let f = (self.own.instance_address)(self.instance, c"vkDestroyDebugUtilsMessengerEXT".as_ptr());
                std::mem::transmute::<usize, DestroySwapchain>(f)(self.instance, self.messenger, null());
            }
            (self.own.destroy_instance)(self.instance, null());
            DestroyWindow(self.window);
        }
    }
}

type Create<T> = unsafe extern "system" fn(Handle, *const T, Ptr, *mut Handle) -> i32;

/// A number of 16 bits, positive and not tiny.
fn half(v: u16) -> f32 {
    if v == 0 { 0.0 } else { f32::from_bits((u32::from(v & 0x7FFF) << 13) + (112 << 23)) }
}

struct Picture {
    w: usize,
    pixels: Vec<[f32; 3]>,
}

impl Picture {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        self.pixels[y * self.w + x]
    }

    fn save(&self, name: &str) {
        if let Ok(folder) = std::env::var("RETRACE_PICTURES") {
            let mut bytes = format!("P6 {} {} 255\n", self.w, self.pixels.len() / self.w).into_bytes();
            bytes.extend(self.pixels.iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            std::fs::write(format!("{folder}/{name}.ppm"), bytes).unwrap();
        }
    }
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02)
}

#[test]
fn a_game_that_draws_with_vulkan_shows_the_track() {
    let name: Vec<u16> = "vulkan-1.dll".encode_utf16().chain([0]).collect();
    unsafe {
        let vulkan = LoadLibraryW(name.as_ptr());
        if vulkan.is_null() {
            return println!("no Vulkan here: nothing was tested");
        }
        let Some(mut game) = Game::start(vulkan) else { return println!("no Vulkan here: nothing was tested") };
        // Closed in any case: a driver may wait forever for a program that ends without.
        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&mut game)));
        game.stop();
        if let Err(why) = checked {
            std::panic::resume_unwind(why);
        }
    }
    let logs = LOGS.lock().unwrap();
    println!("{logs:#?}");
    assert!(logs.iter().any(|l| l.contains("pret a dessiner")) && !logs.iter().any(|l| l.contains("refuse") || l.contains("arrete")));
    assert_eq!(*WRONG.lock().unwrap(), Vec::<String>::new());
}

unsafe fn check(game: &mut Game) {
    unsafe {
        game.make_images(1280, 720, 44, 0);
        let bare = game.picture();
        assert!(bare.pixels.iter().all(|p| near(*p, [0.2; 3])));

        let owner = Owner {
            wanted: || WANTED.load(Ordering::Relaxed),
            draw: scene,
            log: |text| LOGS.lock().unwrap().push(text.to_owned()),
            guarded: |f| f(),
        };
        WANTED.store(false, Ordering::Relaxed);
        install(owner).unwrap();
        assert_eq!((game.show(false).0, game.show(false).0), (SUCCESS, SUCCESS), "nothing is asked while VISE draws");
        WANTED.store(true, Ordering::Relaxed);
        assert_eq!(game.show(false).0, SUBOPTIMAL);
        assert_eq!(game.show(false).0, SUCCESS, "asked once only");
        assert_eq!(DRAWN.load(Ordering::Relaxed), 0);

        // The game makes its images again: they are drawn on.
        game.make_images(1280, 720, 44, 0);
        let p = game.picture();
        p.save("vulkan-1280");
        assert!(near(p.at(200, 150), [1.0, 0.0, 0.0]) && near(p.at(99, 150), [0.2; 3]) && near(p.at(100, 150), [1.0, 0.0, 0.0]));
        assert!(near(p.at(299, 199), [1.0, 0.0, 0.0]) && near(p.at(300, 200), [0.2; 3]));
        assert!(near(p.at(450, 150), [0.0, 1.0, 0.0]) && near(p.at(352, 102), [0.2; 3]), "rounded");
        assert!(near(p.at(700, 105), [0.0, 0.0, 1.0]) && near(p.at(700, 97), [0.2; 3]) && near(p.at(740, 190), [0.2; 3]));
        assert!(near(p.at(850, 150), [0.2; 3]) && near(p.at(890, 150), [1.0; 3]) && near(p.at(850, 110), [1.0; 3]));
        assert!(near(p.at(1000, 150), [0.6; 3]), "half see-through: {:?}", p.at(1000, 150));
        assert!(near(p.at(100, 350), [BLUE[0], BLUE[1], BLUE[2]]), "{:?}", p.at(100, 350));
        assert!(near(p.at(640, 600), [0.2; 3]));

        // VISE is back: nothing more is drawn, and nothing is asked.
        WANTED.store(false, Ordering::Relaxed);
        assert!(game.picture().pixels.iter().all(|p| near(*p, [0.2; 3])));
        WANTED.store(true, Ordering::Relaxed);

        // Another size, other colours, and images one after the other.
        for (w, h, format, space, name) in [(1920, 1080, 44, 0, "vulkan-1920"), (1600, 900, 50, 0, "srgb"), (1600, 900, 64, 0, "10-bits"), (1600, 900, 97, 1_000_104_002, "linear"), (1600, 900, 64, 1_000_104_008, "hdr10")] {
            if !game.shows(format, space) {
                println!("{name}: not shown by this screen, not tested");
                continue;
            }
            game.make_images(w, h, format, space);
            let p = game.picture();
            p.save(name);
            let red = match name {
                "linear" => [2.5, 0.0, 0.0],
                // 200 nits of BT.709 red, in BT.2020 and coded.
                "hdr10" => [0.531, 0.325, 0.220],
                _ => [1.0, 0.0, 0.0],
            };
            assert!(near(p.at(200, 150), red), "{name}: {:?}", p.at(200, 150));
            println!("{name}: drawn");
        }
        game.make_images(1920, 1080, 44, 0);
        let (before, start) = (DRAWN.load(Ordering::Relaxed), std::time::Instant::now());
        for _ in 0..300 {
            assert_eq!(game.show(false).0, SUCCESS);
        }
        println!("300 images in {:?}, drawn on {}", start.elapsed(), DRAWN.load(Ordering::Relaxed) - before);
    }
}
