//! Puts a function of ours in front of one of Vulkan's: the game took its
//! address long before the mods were loaded, so its first bytes are what is left
//! to change. They are moved to a page nearby, from which the rest is reached.

use iced_x86::{BlockEncoder, BlockEncoderOptions, Code, Decoder, DecoderOptions, Instruction, InstructionBlock, Mnemonic};
use std::ffi::c_void;

/// `jmp` to 32 bits away.
const JUMP: usize = 5;
/// `jmp [rip]`, then the address.
const FAR_JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
/// Where the moved instructions are in the page.
const MOVED: usize = 16;
const PAGE: usize = 4096;
/// Windows gives memory by blocks of this size.
const GRAIN: usize = 0x1_0000;
/// How far to look for a free one, under what 32 bits reach.
const REACH: usize = 0x7000_0000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualAlloc(at: *const c_void, len: usize, kind: u32, protection: u32) -> *mut c_void;
    fn VirtualFree(at: *mut c_void, len: usize, kind: u32) -> i32;
    fn VirtualProtect(at: *mut c_void, len: usize, protection: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, at: *const c_void, len: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn CreateToolhelp32Snapshot(what: u32, process: u32) -> *mut c_void;
    fn Thread32First(all: *mut c_void, entry: *mut u32) -> i32;
    fn Thread32Next(all: *mut c_void, entry: *mut u32) -> i32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> *mut c_void;
    fn SuspendThread(thread: *mut c_void) -> u32;
    fn ResumeThread(thread: *mut c_void) -> u32;
    fn GetThreadContext(thread: *mut c_void, registers: *mut Registers) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// Ready, and not in place until `enable`.
#[derive(Debug)]
pub struct Detour {
    target: usize,
    page: usize,
}

/// A free page close enough to `target` for a short jump.
fn page_near(target: usize) -> Option<usize> {
    const RESERVE_COMMIT: u32 = 0x3000;
    const READ_WRITE: u32 = 4;
    let from = target & !(GRAIN - 1);
    (1..REACH / GRAIN).flat_map(|i| [from.checked_sub(i * GRAIN), from.checked_add(i * GRAIN)]).flatten().find_map(|at| {
        // SAFETY: Windows gives a new page there, or nothing.
        let page = unsafe { VirtualAlloc(at as *const c_void, PAGE, RESERVE_COMMIT, READ_WRITE) } as usize;
        (page != 0).then_some(page)
    })
}

/// The first instructions of `code`, those the jump will cover.
fn first(code: &[u8], target: usize) -> Option<Vec<Instruction>> {
    let mut decoder = Decoder::with_ip(64, code, target as u64, DecoderOptions::NONE);
    let mut list = Vec::new();
    while decoder.position() < JUMP {
        let one = decoder.decode();
        // What follows these is not the rest of the function.
        let ends = matches!(one.mnemonic(), Mnemonic::Ret | Mnemonic::Int3 | Mnemonic::Ud2)
            || one.mnemonic() == Mnemonic::Jmp && decoder.position() < JUMP;
        if one.is_invalid() || ends {
            return None; // too short a function, or not one
        }
        list.push(one);
    }
    Some(list)
}

impl Detour {
    /// # Safety
    /// `target` is the start of a function, `hook` one of the same type.
    pub unsafe fn new(target: usize, hook: usize) -> Option<Self> {
        const EXECUTE_READ: u32 = 0x20;
        const RELEASE: u32 = 0x8000;
        // SAFETY: A function has at least that much readable memory from its
        // start: sections are filled up to whole pages.
        let code = unsafe { std::slice::from_raw_parts(target as *const u8, (PAGE - target % PAGE).min(32)) };
        let mut list = first(code, target)?;
        let next = list.last()?.next_ip();
        list.push(Instruction::with_branch(Code::Jmp_rel32_64, next).ok()?);
        let page = page_near(target)?;
        let moved = BlockEncoder::encode(64, InstructionBlock::new(&list, (page + MOVED) as u64), BlockEncoderOptions::NONE);
        let written = moved.ok().filter(|m| m.code_buffer.len() <= PAGE - MOVED).is_some_and(|moved| {
            let mut bytes = [0_u8; MOVED];
            bytes[..6].copy_from_slice(&FAR_JUMP);
            bytes[6..14].copy_from_slice(&hook.to_le_bytes());
            let mut old = 0;
            // SAFETY: The page is ours and big enough, see the filter.
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), page as *mut u8, MOVED);
                std::ptr::copy_nonoverlapping(moved.code_buffer.as_ptr(), (page + MOVED) as *mut u8, moved.code_buffer.len());
                VirtualProtect(page as *mut c_void, PAGE, EXECUTE_READ, &mut old) != 0
            }
        });
        if !written {
            // SAFETY: Nobody has the address of this page yet.
            unsafe { VirtualFree(page as *mut c_void, 0, RELEASE) };
            return None;
        }
        Some(Self { target, page })
    }

    /// What to call to reach the function itself.
    pub fn original(&self) -> usize {
        self.page + MOVED
    }

    /// The jump to the page.
    fn jump(&self) -> [u8; JUMP] {
        let mut bytes = [0xE9, 0, 0, 0, 0];
        bytes[1..].copy_from_slice(&((self.page as i64 - (self.target + JUMP) as i64) as i32).to_le_bytes());
        bytes
    }
}

/// Every other thread of the game, to be stopped for a moment.
struct Others(Vec<*mut c_void>);

/// What Windows says of a thread's registers. Only two fields are of use here.
#[repr(C, align(16))]
struct Registers {
    before: [u8; 0x30],
    asked: u32,
    between: [u8; 0xF8 - 0x34],
    next: u64,
    after: [u8; 0x4D0 - 0x100],
}

impl Others {
    fn list() -> Self {
        const THREADS: u32 = 4;
        const SUSPEND_AND_READ: u32 = 2 | 8;
        let mut list = Vec::new();
        // SAFETY: `entry` is as Windows describes it: seven numbers, its size first.
        unsafe {
            let all = CreateToolhelp32Snapshot(THREADS, 0);
            let mut entry = [28_u32, 0, 0, 0, 0, 0, 0];
            let mut more = Thread32First(all, entry.as_mut_ptr());
            while more != 0 {
                let [_, _, id, process, ..] = entry;
                if process == GetCurrentProcessId() && id != GetCurrentThreadId() {
                    let thread = OpenThread(SUSPEND_AND_READ, 0, id);
                    if !thread.is_null() {
                        list.push(thread);
                    }
                }
                more = Thread32Next(all, entry.as_mut_ptr());
            }
            CloseHandle(all);
        }
        Self(list)
    }

    /// Runs `f` while they are stopped, unless one of them is `inside`.
    /// `f` must not wait for anything, not even memory: they may hold it.
    fn stopped(&mut self, inside: impl Fn(usize) -> bool, f: impl FnOnce()) -> bool {
        const FAILED: u32 = u32::MAX;
        const CONTROL: u32 = 0x10_0001;
        let mut registers = Registers { before: [0; 0x30], asked: CONTROL, between: [0; 0xF8 - 0x34], next: 0, after: [0; 0x4D0 - 0x100] };
        // SAFETY: Threads opened by `list`. Each one stopped here is let go here.
        unsafe {
            for thread in &mut self.0 {
                if SuspendThread(*thread) == FAILED {
                    CloseHandle(*thread); // it has ended
                    *thread = std::ptr::null_mut();
                }
            }
            let free = self.0.iter().filter(|t| !t.is_null()).all(|t| {
                registers.asked = CONTROL;
                GetThreadContext(*t, &mut registers) != 0 && !inside(registers.next as usize)
            });
            if free {
                f();
            }
            for thread in self.0.iter().filter(|t| !t.is_null()) {
                ResumeThread(*thread);
            }
            free
        }
    }
}

impl Drop for Others {
    fn drop(&mut self) {
        for thread in self.0.iter().filter(|t| !t.is_null()) {
            // SAFETY: Opened by `list`, closed once.
            unsafe { CloseHandle(*thread) };
        }
    }
}

/// From now on the hooks are called, for as long as the game runs. False if
/// nothing was changed.
pub fn enable(detours: &[Detour]) -> bool {
    const EXECUTE_READ_WRITE: u32 = 0x40;
    const TRIES: usize = 50;
    let mut old = Vec::new();
    for detour in detours {
        let mut before = 0;
        // SAFETY: The start of a function: its bytes may still be run.
        if unsafe { VirtualProtect(detour.target as *mut c_void, JUMP, EXECUTE_READ_WRITE, &mut before) } == 0 {
            break;
        }
        old.push(before);
    }
    // A thread stopped after the first instruction and before the end of the
    // jump would go on in the middle of it.
    let inside = |at: usize| detours.iter().any(|d| at > d.target && at < d.target + JUMP);
    let write = || {
        for detour in detours {
            // SAFETY: These bytes are the start of the function, moved by `new`,
            // and no other thread runs.
            unsafe { std::ptr::copy_nonoverlapping(detour.jump().as_ptr(), detour.target as *mut u8, JUMP) };
        }
    };
    let done = old.len() == detours.len()
        && (0..TRIES).any(|n| {
            if n > 0 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Others::list().stopped(inside, write)
        });
    // The last one first: two may be in the same page.
    for (detour, old) in detours[..old.len()].iter().zip(&old).rev() {
        // SAFETY: As it was.
        unsafe {
            VirtualProtect(detour.target as *mut c_void, JUMP, *old, &mut 0);
            FlushInstructionCache(GetCurrentProcess(), detour.target as *const c_void, JUMP);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type Two = unsafe extern "system" fn(u64, u64) -> u64;
    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn hook(a: u64, b: u64) -> u64 {
        // SAFETY: Set below, before the hook is in place.
        1000 + unsafe { std::mem::transmute::<usize, Two>(ORIGINAL.load(Ordering::Relaxed))(a, b) }
    }

    /// A function made of these bytes, at `shift` in its page.
    fn function(bytes: &[u8], shift: usize) -> usize {
        // SAFETY: A page of ours, bigger than what is written.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), PAGE, 0x3000, 0x40) as usize;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (page + shift) as *mut u8, bytes.len());
            page + shift
        }
    }

    #[test]
    fn the_hook_is_called_and_reaches_the_function() {
        // As in winevulkan.dll: sub rsp,38h / mov [rsp+20h],rcx / lea rax,[rcx+rdx] / add rsp,38h / ret
        let stack: &[u8] = &[0x48, 0x83, 0xEC, 0x38, 0x48, 0x89, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x38, 0xC3];
        // mov rax,[rip+6] / add rax,rcx / add rax,rdx (a value read beside the code) / ret, then 7
        let beside: &[u8] = &[0x48, 0x8B, 0x05, 7, 0, 0, 0, 0x48, 0x01, 0xC8, 0x48, 0x01, 0xD0, 0xC3, 7, 0, 0, 0, 0, 0, 0, 0];
        for (bytes, shift, adds) in [(stack, 0, 0), (stack, 6, 0), (beside, 16, 7)] {
            let target = function(bytes, shift);
            // SAFETY: Both take two numbers and give one.
            unsafe {
                let call = std::mem::transmute::<usize, Two>(target);
                assert_eq!(call(30, 4), 34 + adds);
                let detour = Detour::new(target, hook as *const () as usize).unwrap();
                ORIGINAL.store(detour.original(), Ordering::Relaxed);
                assert_eq!(call(30, 4), 34 + adds, "not in place yet");
                assert!(enable(&[detour]));
                assert_eq!(call(30, 4), 1034 + adds);
            }
        }
    }

    #[test]
    fn a_thread_in_the_first_instructions_is_waited_for() {
        assert_eq!((size_of::<Registers>(), std::mem::offset_of!(Registers, next)), (0x4D0, 0xF8));
        // nop / again: cmp byte [rcx],0 / je again / lea rax,[rcx+rdx] / ret
        let target = function(&[0x90, 0x80, 0x39, 0, 0x74, 0xFB, 0x48, 0x8D, 0x04, 0x11, 0xC3], 0);
        let go = Box::leak(Box::new(std::sync::atomic::AtomicU8::new(0)));
        let at = go.as_ptr() as u64;
        // SAFETY: Takes an address, alive for ever, and a number.
        let call = unsafe { std::mem::transmute::<usize, Two>(target) };
        let thread = std::thread::spawn(move || unsafe { call(at, 1) });
        std::thread::sleep(std::time::Duration::from_millis(50));
        // SAFETY: Both take two numbers and give one.
        let detour = [unsafe { Detour::new(target, hook as *const () as usize) }.unwrap()];
        assert!(!enable(&detour), "the thread is there");
        go.store(1, Ordering::Relaxed);
        assert_eq!(thread.join().unwrap(), at + 1);
        assert!(enable(&detour));
        // SAFETY: A function of ours; the jump is there.
        assert_eq!(unsafe { *(target as *const u8) }, 0xE9);
    }

    #[test]
    fn a_function_too_short_for_the_jump_is_left_alone() {
        let target = function(&[0x31, 0xC0, 0xC3, 0xCC, 0xCC, 0xCC], 0);
        // SAFETY: A function, and one of the same type.
        assert!(unsafe { Detour::new(target, hook as *const () as usize) }.is_none());
    }
}
