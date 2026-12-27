//! Draws shapes on an image the game is about to show with Vulkan.

use super::lettres::{Letters, SIDE};
use super::vk::*;
use crate::barre::Atlas;
use crate::dessin::{Canvas, Colour};
use std::ffi::c_void;
use std::ptr::null;

/// More than `dessin` ever draws at once.
const MOST: usize = 40_000;
/// Images being drawn at the same time, at most.
const SLOTS: usize = 6;
const VERTEX: &[u8] = include_bytes!("formes.vert.spv");
const FRAGMENT: &[u8] = include_bytes!("formes.frag.spv");
const GRAPHICS: u32 = 0;
const COLOUR_ATTACHMENT: u32 = 2;
const PRESENTED: u32 = 1_000_001_002;
const COLOUR_OUTPUT: u32 = 0x400;
const BOTH_STAGES: u32 = 0x11;
const STORAGE_BUFFER: u32 = 7;
/// In nanoseconds: the graphics card is given this long to finish.
const PATIENCE: u64 = 1_000_000_000;

/// As in formes.vert.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    place: [f32; 4],
    from: [f32; 4],
    colour: [u8; 4],
    kind: u32,
    size: f32,
    spare: f32,
}

/// The shapes of one image, in the order they are drawn.
pub struct Sheet<'a> {
    pub shapes: &'a mut Vec<Shape>,
    pub screen: [f32; 2],
}

impl Sheet<'_> {
    fn add(&mut self, kind: u32, place: [f32; 4], from: [f32; 4], colour: Colour, size: f32) {
        if self.shapes.len() < MOST && colour[3] > 0.0 {
            let colour = colour.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            self.shapes.push(Shape { place, from, colour, kind, size, spare: 0.0 });
        }
    }
}

impl Canvas for Sheet<'_> {
    fn line(&mut self, a: [f32; 2], b: [f32; 2], colour: Colour, thickness: f32) {
        self.add(0, [a[0], a[1], b[0], b[1]], [0.0; 4], colour, thickness);
    }

    fn disc(&mut self, c: [f32; 2], radius: f32, colour: Colour) {
        self.add(1, [c[0], c[1], radius, radius], [0.0; 4], colour, 0.0);
    }

    fn ring(&mut self, c: [f32; 2], radius: f32, colour: Colour, thickness: f32) {
        self.add(2, [c[0], c[1], radius, radius], [0.0; 4], colour, thickness);
    }

    fn rect(&mut self, place: [f32; 4], colour: Colour, rounding: f32) {
        self.add(3, place, [0.0; 4], colour, rounding);
    }

    // Everything is written with the letters of `atlas`; without them, nothing is.
    fn text(&mut self, _: [f32; 2], _: &str, _: f32, _: Colour) {}

    fn text_width(&self, _: &str, _: f32) -> f32 {
        0.0
    }

    fn atlas(&self) -> Option<&'static Atlas> {
        super::letters(self.screen).map(|l| &l.atlas)
    }

    fn image(&mut self, _: &Atlas, place: [f32; 4], from: [f32; 4], colour: Colour) {
        self.add(4, place, from, colour, 0.0);
    }
}

/// What was asked for when the game's images were made.
#[derive(Clone, Copy, Debug, Default)]
pub struct Images {
    pub swapchain: Handle,
    pub device: Handle,
    pub card: Handle,
    pub format: i32,
    pub space: i32,
    pub usage: u32,
    pub layers: u32,
    pub size: Extent,
}

#[derive(Default)]
struct Memory {
    buffer: Handle,
    memory: Handle,
    at: usize,
}

#[derive(Default)]
struct Slot {
    commands: Handle,
    done: Handle,
    sets: Handle,
    shapes: Memory,
    sent: bool,
}

#[derive(Default)]
struct Target {
    view: Handle,
    framebuffer: Handle,
    drawn: Handle,
}

/// All that is needed to draw on the images of one swapchain.
#[derive(Default)]
pub struct Painter {
    device: Handle,
    size: Extent,
    mode: u32,
    set_layout: Handle,
    layout: Handle,
    pass: Handle,
    pipeline: Handle,
    set_pool: Handle,
    command_pool: Handle,
    letters: Memory,
    slots: Vec<Slot>,
    targets: Vec<Target>,
    next: usize,
}

/// How colours are written, see formes.frag: 0 as they are, 1 HDR10, 2 linear
/// with an extended range, 3 linear and coded again by the graphics card.
fn mode(format: i32, space: i32) -> Option<u32> {
    const PLAIN: i32 = 0;
    const LINEAR: i32 = 1_000_104_002;
    const HDR10: i32 = 1_000_104_008;
    match (format, space) {
        (37 | 44 | 51 | 58 | 64, PLAIN) => Some(0),
        (58 | 64, HDR10) => Some(1),
        (97, LINEAR) => Some(2),
        (43 | 50 | 57, PLAIN) => Some(3),
        _ => None,
    }
}

type Made<T> = Result<T, &'static str>;

/// Calls one of Vulkan's functions that makes something.
fn made(what: &'static str, f: impl FnOnce(*mut Handle) -> i32) -> Made<Handle> {
    let mut handle = 0;
    if f(&mut handle) == SUCCESS { Ok(handle) } else { Err(what) }
}

fn words(code: &[u8]) -> Vec<u32> {
    code.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// The family of a queue. Wine answers for the families the game did not ask
/// for: no queue.
pub fn family(vk: &Functions, images: &Images, queue: Handle) -> Option<u32> {
    const CAN_DRAW: u32 = 1;
    let mut count = 0;
    // SAFETY: Handles given by the game; Vulkan writes at most `count` entries.
    let list = unsafe {
        (vk.family_properties)(images.card, &mut count, std::ptr::null_mut());
        let mut list = vec![FamilyProperties::default(); count as usize];
        (vk.family_properties)(images.card, &mut count, list.as_mut_ptr());
        list
    };
    let is = |family: u32, index: u32| {
        let mut found = 0;
        // SAFETY: As above.
        unsafe { (vk.device_queue)(images.device, family, index, &mut found) };
        found == queue
    };
    let (n, found) = list.iter().enumerate().find(|(n, f)| (0..f.queues).any(|i| is(*n as u32, i)))?;
    (found.flags & CAN_DRAW != 0).then_some(n as u32)
}

impl Painter {
    pub fn new(vk: &Functions, images: &Images, family: u32, letters: Option<&Letters>) -> Made<Self> {
        let mut new = Self { device: images.device, size: images.size, ..Self::default() };
        // SAFETY: `images` are the game's own handles, alive during this call.
        match unsafe { new.make(vk, images, family, letters) } {
            Ok(()) => Ok(new),
            Err(why) => {
                for signal in new.free(vk) {
                    // SAFETY: Made just before, never used.
                    unsafe { (vk.destroy_semaphore)(images.device, signal, null()) };
                }
                Err(why)
            }
        }
    }

    unsafe fn make(&mut self, vk: &Functions, images: &Images, family: u32, letters: Option<&Letters>) -> Made<()> {
        let device = self.device;
        self.mode = mode(images.format, images.space).ok_or("couleurs inconnues")?;
        if images.usage & 0x10 == 0 || images.layers != 1 {
            return Err("image interdite au dessin");
        }
        // SAFETY: Each table points to values alive until the end of its
        // statement or of this function; handles come from the calls before.
        unsafe {
            let mut memory = MemoryProperties::default();
            (vk.memory_properties)(images.card, &mut memory);
            let letter_bytes = letters.map_or(&[0_u8; 4][..], |l| &l.pixels);
            self.letters = buffer(vk, device, &memory, letter_bytes.len())?;
            std::ptr::copy_nonoverlapping(letter_bytes.as_ptr(), self.letters.at as *mut u8, letter_bytes.len());

            self.make_pass(vk, images.format)?;
            self.make_pipeline(vk)?;

            let pool = CommandPoolInfo { kind: 39, flags: 2, family, ..Default::default() };
            self.command_pool = made("reserve de commandes", |h| (vk.create_command_pool)(device, &pool, null(), h))?;
            let size = PoolSize { kind: STORAGE_BUFFER, count: 2 * SLOTS as u32 };
            let pool = SetPoolInfo { kind: 33, sets: SLOTS as u32, sizes: 1, size_list: &size, ..Default::default() };
            self.set_pool = made("reserve de liens", |h| (vk.create_set_pool)(device, &pool, null(), h))?;
            for _ in 0..SLOTS {
                self.slots.push(Slot::default());
                let slot = self.slots.last_mut().unwrap();
                let info = CommandInfo { kind: 40, pool: self.command_pool, count: 1, ..Default::default() };
                slot.commands = made("commandes", |h| (vk.allocate_commands)(device, &info, h))?;
                slot.done = made("barriere", |h| (vk.create_fence)(device, &PlainInfo { kind: 8, ..Default::default() }, null(), h))?;
                let info = SetInfo { kind: 34, pool: self.set_pool, count: 1, layouts: &self.set_layout, ..Default::default() };
                slot.sets = made("liens", |h| (vk.allocate_sets)(device, &info, h))?;
                slot.shapes = buffer(vk, device, &memory, MOST * size_of::<Shape>())?;
                let both = [slot.shapes.buffer, self.letters.buffer].map(|buffer| BufferRef { buffer, offset: 0, range: WHOLE });
                let write = |binding: usize| WriteSet {
                    kind: 35,
                    set: slot.sets,
                    binding: binding as u32,
                    count: 1,
                    descriptor: STORAGE_BUFFER,
                    buffers: &both[binding],
                    ..Default::default()
                };
                (vk.update_sets)(device, 2, [write(0), write(1)].as_ptr(), 0, null());
            }

            let mut count = 0;
            if (vk.swapchain_images)(device, images.swapchain, &mut count, std::ptr::null_mut()) != SUCCESS {
                return Err("images du jeu");
            }
            let mut list = vec![0; count as usize];
            if (vk.swapchain_images)(device, images.swapchain, &mut count, list.as_mut_ptr()) != SUCCESS {
                return Err("images du jeu");
            }
            for image in list {
                self.targets.push(Target::default());
                let target = self.targets.last_mut().unwrap();
                let info =
                    ViewInfo { kind: 15, image, view: 1, format: images.format, aspect: 1, mips: 1, layers: 1, ..Default::default() };
                target.view = made("vue", |h| (vk.create_view)(device, &info, null(), h))?;
                let info = FramebufferInfo {
                    kind: 37,
                    pass: self.pass,
                    attachments: 1,
                    attachment_list: &target.view,
                    extent: self.size,
                    layers: 1,
                    ..Default::default()
                };
                target.framebuffer = made("cadre", |h| (vk.create_framebuffer)(device, &info, null(), h))?;
                let info = PlainInfo { kind: 9, ..Default::default() };
                target.drawn = made("signal", |h| (vk.create_semaphore)(device, &info, null(), h))?;
            }
        }
        Ok(())
    }

    /// Over what is already in the image, which stays ready to be shown.
    unsafe fn make_pass(&mut self, vk: &Functions, format: i32) -> Made<()> {
        const OUTSIDE: u32 = u32::MAX;
        let attachment = Attachment {
            format,
            samples: 1,
            stencil_load: 2,
            stencil_store: 1,
            before: PRESENTED,
            after: PRESENTED,
            ..Default::default()
        };
        let colour = AttachmentRef { attachment: 0, layout: COLOUR_ATTACHMENT };
        let subpass = Subpass { bind: GRAPHICS, colours: 1, colour_list: &colour, ..Default::default() };
        let dependencies = [
            Dependency { from: OUTSIDE, from_stage: COLOUR_OUTPUT, to_stage: COLOUR_OUTPUT, to_access: 0x180, ..Default::default() },
            Dependency { to: OUTSIDE, from_stage: COLOUR_OUTPUT, to_stage: 0x2000, from_access: 0x100, ..Default::default() },
        ];
        let info = PassInfo {
            kind: 38,
            attachments: 1,
            attachment_list: &attachment,
            subpasses: 1,
            subpass_list: &subpass,
            dependencies: 2,
            dependency_list: dependencies.as_ptr(),
            ..Default::default()
        };
        // SAFETY: Everything `info` points to is above.
        self.pass = made("passe", |h| unsafe { (vk.create_pass)(self.device, &info, null(), h) })?;
        Ok(())
    }

    unsafe fn make_pipeline(&mut self, vk: &Functions) -> Made<()> {
        let device = self.device;
        let binding = |binding: u32, stages: u32| Binding { binding, kind: STORAGE_BUFFER, count: 1, stages, ..Default::default() };
        let bindings = [binding(0, 1), binding(1, 0x10)];
        let sets = SetLayoutInfo { kind: 32, bindings: 2, binding_list: bindings.as_ptr(), ..Default::default() };
        let range = PushRange { stages: BOTH_STAGES, offset: 0, size: size_of::<Push>() as u32 };
        let vertex = VertexInput { kind: 19, ..Default::default() };
        let assembly = Assembly { kind: 20, topology: 3, ..Default::default() };
        let viewport = ViewportState { kind: 22, viewports: 1, scissors: 1, ..Default::default() };
        let raster = Raster { kind: 23, line: 1.0, ..Default::default() };
        let multisample = Multisample { kind: 24, samples: 1, ..Default::default() };
        // What the image holds besides colours is kept.
        let mix = BlendAttachment { on: 1, from_colour: 6, to_colour: 7, to_alpha: 1, mask: 15, ..Default::default() };
        let blend = Blend { kind: 26, attachments: 1, attachment_list: &mix, ..Default::default() };
        let states = [0_u32, 1]; // viewport, scissor
        let dynamic = Dynamic { kind: 27, states: 2, state_list: states.as_ptr(), ..Default::default() };
        // SAFETY: Everything these tables point to is above or in `self`.
        unsafe {
            self.set_layout = made("forme des liens", |h| (vk.create_set_layout)(device, &sets, null(), h))?;
            let info = LayoutInfo { kind: 30, sets: 1, set_list: &self.set_layout, ranges: 1, range_list: &range, ..Default::default() };
            self.layout = made("racine", |h| (vk.create_layout)(device, &info, null(), h))?;
            let shader = |code: &[u8]| {
                let code = words(code);
                let info = ShaderInfo { kind: 16, size: code.len() * 4, code: code.as_ptr(), ..Default::default() };
                made("programme", |h| (vk.create_shader)(device, &info, null(), h))
            };
            let (vertices, pixels) = (shader(VERTEX), shader(FRAGMENT));
            let pipeline = (|| {
                let stage = |stage: u32, module: Handle| Stage { kind: 18, stage, module, name: c"main".as_ptr(), ..Default::default() };
                let stages = [stage(1, vertices?), stage(0x10, pixels?)];
                let info = PipelineInfo {
                    kind: 28,
                    stages: 2,
                    stage_list: stages.as_ptr(),
                    vertex: &vertex,
                    assembly: &assembly,
                    viewport: &viewport,
                    raster: &raster,
                    multisample: &multisample,
                    blend: &blend,
                    dynamic: &dynamic,
                    layout: self.layout,
                    pass: self.pass,
                    ..Default::default()
                };
                made("dessin", |h| (vk.create_pipelines)(device, 0, 1, &info, null(), h))
            })();
            for module in [vertices, pixels].into_iter().flatten() {
                (vk.destroy_shader)(device, module, null());
            }
            self.pipeline = pipeline?;
        }
        Ok(())
    }

    /// Sends the drawing to the graphics card, after `waits`. Gives what the
    /// image must then wait for before it is shown. None when it is still busy
    /// with the last ones: this image goes without.
    ///
    /// # Safety
    /// `queue` is of the family given to `new` and nobody else uses it during
    /// the call; `index` is an image about to be shown.
    pub unsafe fn draw(&mut self, vk: &Functions, queue: Handle, index: u32, waits: &[Handle], shapes: &[Shape]) -> Made<Option<Handle>> {
        let (Some(target), slot) = (self.targets.get(index as usize), &mut self.slots[self.next]) else { return Ok(None) };
        // SAFETY: Handles made in `new`; the buffer is read by the card only
        // until `done`, and holds MOST shapes.
        unsafe {
            if slot.sent && (vk.fence_status)(self.device, slot.done) != SUCCESS {
                return Ok(None);
            }
            let count = shapes.len().min(MOST);
            std::ptr::copy_nonoverlapping(shapes.as_ptr(), slot.shapes.at as *mut Shape, count);
            let commands = slot.commands;
            if (vk.begin)(commands, &Begin { kind: 42, flags: 1, ..Default::default() }) != SUCCESS {
                return Err("commandes refusees");
            }
            let area = Area { x: 0, y: 0, extent: self.size };
            let pass = PassBegin { kind: 43, pass: self.pass, framebuffer: target.framebuffer, area, ..Default::default() };
            (vk.begin_pass)(commands, &pass, 0);
            (vk.bind_pipeline)(commands, GRAPHICS, self.pipeline);
            (vk.bind_sets)(commands, GRAPHICS, self.layout, 0, 1, &slot.sets, 0, null());
            let [w, h] = [self.size.w as f32, self.size.h as f32];
            let push = Push { screen: [w, h], mode: self.mode, wide: SIDE as u32 };
            (vk.push)(commands, self.layout, BOTH_STAGES, 0, size_of::<Push>() as u32, (&raw const push).cast());
            (vk.set_viewport)(commands, 0, 1, &Viewport { w, h, far: 1.0, ..Default::default() });
            (vk.set_scissor)(commands, 0, 1, &area);
            (vk.draw)(commands, 6, count as u32, 0, 0);
            (vk.end_pass)(commands);
            if (vk.end)(commands) != SUCCESS {
                return Err("commandes refusees");
            }
            if slot.sent && (vk.reset_fences)(self.device, 1, &slot.done) != SUCCESS {
                return Err("barriere refusee");
            }
            slot.sent = false;
            let stages = vec![COLOUR_OUTPUT; waits.len()];
            let submit = Submit {
                kind: 4,
                waits: waits.len() as u32,
                wait_list: waits.as_ptr(),
                wait_stages: stages.as_ptr(),
                commands: 1,
                command_list: &slot.commands,
                signals: 1,
                signal_list: &target.drawn,
                ..Default::default()
            };
            if (vk.submit)(queue, 1, &submit, slot.done) != SUCCESS {
                return Err("envoi refuse");
            }
            slot.sent = true;
        }
        self.next = (self.next + 1) % SLOTS;
        Ok(Some(target.drawn))
    }

    /// Gives everything back, but for what the last images may still wait for:
    /// to be destroyed once the swapchain is.
    pub fn free(self, vk: &Functions) -> Vec<Handle> {
        let device = self.device;
        // SAFETY: Handles made in `new`, or 0, which Vulkan accepts. Nothing
        // uses them any more once the fences are reached.
        unsafe {
            for slot in self.slots.iter().filter(|s| s.sent) {
                if (vk.wait_fences)(device, 1, &slot.done, 1, PATIENCE) != SUCCESS {
                    return Vec::new(); // the card still uses them: they are left there
                }
            }
            for slot in &self.slots {
                (vk.destroy_fence)(device, slot.done, null());
                slot.shapes.free(vk, device);
            }
            for target in &self.targets {
                (vk.destroy_framebuffer)(device, target.framebuffer, null());
                (vk.destroy_view)(device, target.view, null());
            }
            self.letters.free(vk, device);
            (vk.destroy_command_pool)(device, self.command_pool, null());
            (vk.destroy_set_pool)(device, self.set_pool, null());
            (vk.destroy_pipeline)(device, self.pipeline, null());
            (vk.destroy_pass)(device, self.pass, null());
            (vk.destroy_layout)(device, self.layout, null());
            (vk.destroy_set_layout)(device, self.set_layout, null());
        }
        self.targets.into_iter().map(|t| t.drawn).collect()
    }
}

/// As in the programs of the graphics card.
#[repr(C)]
struct Push {
    screen: [f32; 2],
    mode: u32,
    wide: u32,
}

impl Memory {
    unsafe fn free(&self, vk: &Functions, device: Handle) {
        // SAFETY: Made by `buffer`, or 0.
        unsafe {
            (vk.destroy_buffer)(device, self.buffer, null());
            (vk.free)(device, self.memory, null());
        }
    }
}

/// A buffer that both the processor and the graphics card reach.
unsafe fn buffer(vk: &Functions, device: Handle, memory: &MemoryProperties, size: usize) -> Made<Memory> {
    const VISIBLE_COHERENT: u32 = 6;
    let info = BufferInfo { kind: 12, size: size.next_multiple_of(4) as u64, usage: 0x20, ..Default::default() };
    // SAFETY: `device` is alive; what is made here is given back on failure.
    unsafe {
        let mut new = Memory { buffer: made("memoire", |h| (vk.create_buffer)(device, &info, null(), h))?, ..Default::default() };
        let mut needs = MemoryNeeds::default();
        (vk.buffer_needs)(device, new.buffer, &mut needs);
        let types = &memory.type_list[..(memory.types as usize).min(32)];
        for (n, one) in types.iter().enumerate() {
            if needs.types >> n & 1 == 0 || one.flags & VISIBLE_COHERENT != VISIBLE_COHERENT {
                continue;
            }
            let info = AllocateInfo { kind: 5, size: needs.size, memory_type: n as u32, ..Default::default() };
            let Ok(handle) = made("memoire", |h| (vk.allocate)(device, &info, null(), h)) else { continue };
            new.memory = handle;
            let mut at: *mut c_void = std::ptr::null_mut();
            if (vk.bind_buffer)(device, new.buffer, handle, 0) == SUCCESS
                && (vk.map)(device, handle, 0, WHOLE, 0, &mut at) == SUCCESS
                && !at.is_null()
            {
                new.at = at as usize;
                return Ok(new);
            }
            break;
        }
        new.free(vk, device);
    }
    Err("memoire")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_as_the_graphics_card_reads_them() {
        assert_eq!((size_of::<Shape>(), size_of::<Push>()), (48, 16));
        assert_eq!(std::mem::offset_of!(Shape, colour), 32);
        for code in [VERTEX, FRAGMENT] {
            assert_eq!((words(code)[0], code.len() % 4), (0x0723_0203, 0));
        }
    }

    #[test]
    fn nothing_is_kept_that_would_not_show_and_never_too_much() {
        let mut shapes = Vec::new();
        let mut sheet = Sheet { shapes: &mut shapes, screen: [1920.0, 1080.0] };
        sheet.disc([5.0, 5.0], 3.0, [1.0, 1.0, 1.0, 0.0]);
        sheet.line([0.0, 0.0], [9.0, 9.0], [1.0, 0.5, 0.0, 2.0], 3.0);
        assert_eq!(sheet.shapes.len(), 1);
        assert_eq!(sheet.shapes[0].colour, [255, 128, 0, 255]);
        for _ in 0..MOST {
            sheet.rect([0.0, 0.0, 1.0, 1.0], [1.0; 4], 0.0);
        }
        assert_eq!(shapes.len(), MOST);
    }

    #[test]
    fn only_known_colours_are_drawn_on() {
        assert_eq!([(44, 0), (64, 1_000_104_008), (97, 1_000_104_002), (50, 0)].map(|(f, s)| mode(f, s)), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!([(44, 1_000_104_008), (97, 0), (9, 0)].map(|(f, s)| mode(f, s)), [None; 3]);
    }
}
