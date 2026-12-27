//! What the two mods agree on about the stories: each story (a New Game and
//! all its saves) has a track file of its own.
//!
//! The map (RetraceMap.asi) knows which story is being played, since VISE
//! lets it keep a mark in the saves. The recorder asks it, by an exported
//! function. A recorder without the map, or beside an older one, keeps a
//! single file as before; so does a map nobody asks.

use std::ffi::CStr;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

/// The function of the map, an [`AskFn`].
pub const EXPORT: &CStr = c"retrace_story";
/// Its answer: the number of the story, or [`DECIDING`].
pub type AskFn = unsafe extern "C" fn() -> u64;
/// A save was just loaded, or a story begun: which one is not known yet.
pub const DECIDING: u64 = u64::MAX;

/// Asks the map which story is being played. None without a map that knows.
pub fn ask() -> Option<u64> {
    let name: Vec<u16> = "RetraceMap.asi".encode_utf16().chain([0]).collect();
    // SAFETY: Plain questions to Windows. The map and the recorder run on the
    // game's thread: it is not unloaded between the question and the call,
    // and its function has this type.
    unsafe {
        let map = GetModuleHandleW(name.as_ptr());
        if map.is_null() {
            return None;
        }
        let ask = GetProcAddress(map, EXPORT.as_ptr().cast())?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, AskFn>(ask)())
    }
}

/// The file of a story. Story 0 has the one of the versions before, when
/// there was one file for all.
pub fn track_name(story: u32) -> String {
    if story == 0 { "Retrace.trk".to_owned() } else { format!("Retrace-{story:08x}.trk") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_story_keeps_the_file_there_was() {
        assert_eq!((track_name(0), track_name(0x2F), track_name(u32::MAX)), ("Retrace.trk".into(), "Retrace-0000002f.trk".into(), "Retrace-ffffffff.trk".into()));
    }
}
