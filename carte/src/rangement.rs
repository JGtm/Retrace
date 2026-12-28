//! Puts aside the tracks of the stories that no save holds any more.
//!
//! A story keeps its track for as long as one save has its mark. Once the last
//! one is erased or written over, the track goes to a folder beside, comes back
//! if such a save does, and is erased after 30 days there. Story 0, whose saves
//! may have no mark, and the story being played are never touched.
//!
//! The saves are read as VODKA writes them, in its data folder:
//! `<title>\saves\<..>\<..>\SARC<slot>\v<n>`, where `manifest` lists the names
//! of the blobs and each blob is a file, `0`, `1`... In doubt nothing moves: a
//! save that cannot be read, a folder of saves that is gone, or no save with
//! the mark of the story being played, which shows that this is the right
//! folder and that it is read as it should be.

use crate::histoire::Mark;
use commun::histoire::track_name;
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Where the tracks wait, in the folder of the recorder.
pub const ASIDE: &str = "Retrace-set-aside";
/// The data folders where a story was seen: the launcher can go from one to
/// another, and what is not in this one may be in the other.
const FOLDERS: &str = "saves-folders.txt";
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// The name of our mark in a save.
const MARK: &[u8] = b"Retrace";
/// What the game's story saves begin with; the others are its settings.
const SLOT: &str = "SARC";

/// Where VODKA keeps its data: the folder its launcher tells, beside the game,
/// or the user's own. The first one there is in use; the others may hold saves
/// from before.
pub fn data_folders() -> Vec<PathBuf> {
    let told = std::env::var_os("LARP_DATA_DIR").filter(|v| !v.is_empty()).and_then(|v| std::path::absolute(v).ok());
    let beside = std::env::current_exe().ok().map(|exe| exe.with_file_name("data")).filter(|f| f.is_dir());
    let own = std::env::var_os("LOCALAPPDATA").map(|f| PathBuf::from(f).join("larp").join("data")).filter(|f| f.is_dir());
    [told, beside, own].into_iter().flatten().collect()
}

/// An error that names the end of the path only: the rest may hold the name
/// of the Windows account, and the journal is often shared.
fn unreadable(path: &Path, why: impl std::fmt::Display) -> io::Error {
    let parts: Vec<_> = path.iter().collect();
    let end: PathBuf = parts[parts.len().saturating_sub(3)..].iter().collect();
    io::Error::other(format!("{} : {why}", end.display()))
}

fn folders_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(folder).map_err(|e| unreadable(folder, e))? {
        let path = entry.map_err(|e| unreadable(folder, e))?.path();
        if path.is_dir() {
            all.push(path);
        }
    }
    Ok(all)
}

/// The names in a manifest: each its length, then its letters.
fn names(mut bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let mut all = Vec::new();
    while !bytes.is_empty() {
        let (len, rest) = bytes.split_first_chunk::<4>()?;
        let (name, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        all.push(name);
        bytes = rest;
    }
    Some(all)
}

/// The story of a save. None: it has no mark.
fn story_of(save: &Path) -> io::Result<Option<u32>> {
    let manifest = save.join("manifest");
    let bytes = fs::read(&manifest).map_err(|e| unreadable(&manifest, e))?;
    // The save's own name, twice, then the blobs.
    let names = names(&bytes).filter(|n| n.len() > 2).ok_or_else(|| unreadable(&manifest, "forme inconnue"))?;
    let Some(at) = names[2..].iter().position(|name| *name == MARK) else { return Ok(None) };
    let blob = save.join(at.to_string());
    let bytes = fs::read(&blob).map_err(|e| unreadable(&blob, e))?;
    Mark::read(&bytes).map(|mark| Some(mark.story)).ok_or_else(|| unreadable(&blob, "marque inconnue"))
}

/// The stories marked in the saves of a data folder.
fn stories_in(data: &Path) -> io::Result<BTreeSet<u32>> {
    let mut stories = BTreeSet::new();
    for title in folders_in(data)? {
        let saves = title.join("saves");
        if !saves.is_dir() {
            continue;
        }
        for user in folders_in(&saves)?.iter().map(|f| folders_in(f)).collect::<io::Result<Vec<_>>>()?.concat() {
            for slot in folders_in(&user)? {
                if !slot.file_name().is_some_and(|n| n.to_string_lossy().starts_with(SLOT)) {
                    continue;
                }
                for save in folders_in(&slot)? {
                    stories.extend(story_of(&save)?);
                }
            }
        }
    }
    Ok(stories)
}

/// The stories, but the first, whose track is in this folder.
fn tracks_in(folder: &Path) -> io::Result<Vec<u32>> {
    let mut stories = Vec::new();
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(stories),
        entries => entries.map_err(|e| unreadable(folder, e))?,
    };
    for entry in entries {
        let name = entry.map_err(|e| unreadable(folder, e))?.file_name();
        let Some(name) = name.to_str() else { continue };
        let number = name.strip_prefix("Retrace-").and_then(|n| n.strip_suffix(".trk"));
        // Only a name this mod gives, to the letter.
        if let Some(story) = number.and_then(|n| u32::from_str_radix(n, 16).ok()).filter(|&s| s != 0 && track_name(s) == name) {
            stories.push(story);
        }
    }
    Ok(stories)
}

/// Moves a file where there is none: Windows would write over it.
fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    if to.try_exists()? {
        return Err(unreadable(to, "existe deja"));
    }
    fs::rename(from, to).map_err(|e| unreadable(from, e))
}

/// Puts the track of a story back in its place if it was aside. True when it was.
pub fn bring_back(folder: &Path, story: u32) -> io::Result<bool> {
    let (name, aside) = (track_name(story), folder.join(ASIDE));
    if story == 0 || !aside.join(&name).is_file() {
        return Ok(false);
    }
    move_to(&aside.join(&name), &folder.join(&name)).map(|()| true)
}

/// The data folders known, and this one if it is not yet.
fn known_folders(aside: &Path, data: &Path) -> io::Result<Vec<PathBuf>> {
    let file = aside.join(FOLDERS);
    let mut known: Vec<PathBuf> = match fs::read_to_string(&file) {
        Ok(text) => text.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect(),
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(unreadable(&file, e)),
    };
    if !known.iter().any(|k| k == data) {
        // A name that is no text cannot be kept in the file: nothing moves then.
        let name = data.to_str().ok_or_else(|| unreadable(data, "nom illisible"))?;
        known.push(data.to_owned());
        let lines: String = known[..known.len() - 1].iter().map(|k| format!("{}\n", k.display())).collect();
        fs::create_dir_all(aside)?;
        fs::write(&file, format!("{lines}{name}\n")).map_err(|e| unreadable(&file, e))?;
    }
    Ok(known)
}

/// What was done, for the journal.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    /// The saves were read, and what had to move did.
    pub finished: bool,
    pub lines: Vec<String>,
}

/// Goes through the tracks of `folder` while `playing` is played, with its
/// saves in the first of the `data` folders.
pub fn tidy(folder: &Path, data: &[PathBuf], playing: u32, now: SystemTime) -> Done {
    let mut lines = Vec::new();
    match sort(folder, data, playing, now, &mut lines) {
        Ok(finished) => Done { finished, lines },
        Err(why) => {
            lines.push(format!("rangement des trajets : rien de plus n'est touche, {why}"));
            Done { finished: false, lines }
        }
    }
}

fn sort(folder: &Path, data: &[PathBuf], playing: u32, now: SystemTime, lines: &mut Vec<String>) -> io::Result<bool> {
    let Some((data, others)) = data.split_first() else { return Ok(false) };
    let aside = folder.join(ASIDE);
    // Before the saves: a story begun meanwhile is not in this list.
    let (here, there) = (tracks_in(folder)?, tracks_in(&aside)?);
    let mut held = stories_in(data)?;
    // Kept even if nothing moves today: it counts once another one is in use.
    let mut known = others.to_vec();
    if held.iter().any(|&story| story != 0) || (!held.is_empty() && !(here.is_empty() && there.is_empty())) {
        known.extend(known_folders(&aside, data)?);
    }
    if !held.contains(&playing) {
        // Not saved yet since this version, or not the folder of the game.
        return Ok(false);
    }
    for other in known.iter().filter(|k| *k != data) {
        held.extend(stories_in(other)?);
    }
    let gone = |story: &u32| !held.contains(story);
    for story in there {
        let file = aside.join(track_name(story));
        if !gone(&story) {
            if !folder.join(track_name(story)).try_exists()? && bring_back(folder, story)? {
                lines.push(format!("trajet {} repris : une sauvegarde de cette histoire est revenue", track_name(story)));
            }
        } else if fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|since| now.duration_since(since).is_ok_and(|d| d > KEPT)) {
            fs::remove_file(&file).map_err(|e| unreadable(&file, e))?;
            lines.push(format!("trajet {} efface : de cote depuis plus de 30 jours", track_name(story)));
        }
    }
    for story in here.into_iter().filter(|&s| s != playing).filter(gone) {
        let (from, to) = (folder.join(track_name(story)), aside.join(track_name(story)));
        if to.try_exists()? {
            continue;
        }
        fs::create_dir_all(&aside)?;
        // The 30 days are counted from now.
        OpenOptions::new().write(true).open(&from).and_then(|f| f.set_modified(now)).map_err(|e| unreadable(&from, e))?;
        move_to(&from, &to)?;
        lines.push(format!("trajet {} mis de cote : plus aucune sauvegarde de cette histoire", track_name(story)));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 3600);

    /// A recorder's folder and a data folder, as on a disk.
    struct Disk(PathBuf);

    impl Disk {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("retrace-rangement-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("mods")).unwrap();
            fs::create_dir_all(dir.join("data")).unwrap();
            Self(dir)
        }

        fn mods(&self) -> PathBuf {
            self.0.join("mods")
        }

        fn slot(&self, data: &str, slot: u32) -> PathBuf {
            self.0.join(data).join(r"7952987A\saves\0009000000000001\00000000-0000").join(format!("SARC{slot:04}~f3a9b4e1a0576c96"))
        }

        /// Writes over a slot, as the game does: a new version, the old one gone.
        fn save(&self, data: &str, slot: u32, mark: Option<&str>) -> PathBuf {
            let slot_dir = self.slot(data, slot);
            let _ = fs::remove_dir_all(&slot_dir);
            let save = slot_dir.join("v3");
            fs::create_dir_all(&save).unwrap();
            let own = format!("SARC{slot:04}");
            let mut blobs = vec![("Pistes par SMS", "PSMS1"), ("Save Game Data", "..."), ("Save Game Header", "...")];
            if let Some(mark) = mark {
                blobs.insert(1, ("Retrace", mark));
            }
            let mut manifest = Vec::new();
            for name in [own.as_str(), &own].into_iter().chain(blobs.iter().map(|b| b.0)) {
                manifest.extend((name.len() as u32).to_le_bytes());
                manifest.extend(name.as_bytes());
            }
            fs::write(save.join("manifest"), manifest).unwrap();
            for (n, (_, content)) in blobs.iter().enumerate() {
                fs::write(save.join(n.to_string()), content).unwrap();
            }
            save
        }

        fn track(&self, story: u32) {
            fs::write(self.mods().join(track_name(story)), format!("trajet {story}")).unwrap();
        }

        fn tidy(&self, data: &str, playing: u32, days: u32) -> Done {
            tidy(&self.mods(), &[self.0.join(data)], playing, SystemTime::now() + DAY * days)
        }

        /// The stories here, then aside, each track with what it had.
        fn tracks(&self) -> (Vec<u32>, Vec<u32>) {
            let list = |folder: PathBuf| {
                let mut all = tracks_in(&folder).unwrap();
                all.sort_unstable();
                for &story in &all {
                    assert_eq!(fs::read_to_string(folder.join(track_name(story))).unwrap(), format!("trajet {story}"));
                }
                all
            };
            (list(self.mods()), list(self.mods().join(ASIDE)))
        }
    }

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_track_without_a_save_waits_30_days_then_goes() {
        let d = Disk::new("attente");
        d.save("data", 0, Some("RTR1 00000000 1"));
        d.save("data", 1, None);
        d.save("data", 2, Some("RTR1 00000007 1"));
        d.save("data", 15, Some("RTR1 00000008 0"));
        for story in [0, 7, 8, 9] {
            d.track(story);
        }
        assert!(d.tidy("data", 0, 0).finished);
        assert_eq!(d.tracks(), (vec![7, 8], vec![9]));
        // Written over by another story: nothing left of 7.
        d.save("data", 2, Some("RTR1 00000008 1"));
        d.tidy("data", 0, 10);
        assert_eq!(d.tracks(), (vec![8], vec![7, 9]));
        d.tidy("data", 0, 31);
        assert_eq!(d.tracks(), (vec![8], vec![7]), "each has its own 30 days");
        d.tidy("data", 0, 41);
        assert_eq!(d.tracks(), (vec![8], vec![]));
        assert!(d.mods().join("Retrace.trk").is_file(), "the first one stays");
    }

    #[test]
    fn a_track_comes_back_with_its_save() {
        let d = Disk::new("retour");
        d.save("data", 0, Some("RTR1 00000000 1"));
        d.track(7);
        d.tidy("data", 0, 0);
        assert_eq!(d.tracks(), (vec![], vec![7]));
        // Put back in the folder, long after, but not loaded.
        d.save("data", 1, Some("RTR1 00000007 1"));
        assert_eq!(d.tidy("data", 0, 90).lines.len(), 1);
        assert_eq!(d.tracks(), (vec![7], vec![]));
        // Loaded at once.
        fs::remove_dir_all(d.slot("data", 1)).unwrap();
        d.tidy("data", 0, 0);
        assert!(bring_back(&d.mods(), 7).unwrap());
        assert_eq!(d.tracks(), (vec![7], vec![]));
        assert!(!bring_back(&d.mods(), 7).unwrap() && !bring_back(&d.mods(), 0).unwrap());
    }

    #[test]
    fn nothing_is_written_over() {
        let d = Disk::new("deux");
        d.save("data", 0, Some("RTR1 00000000 1"));
        d.track(7);
        d.tidy("data", 0, 0);
        d.track(7);
        assert!(bring_back(&d.mods(), 7).is_err());
        assert!(d.tidy("data", 0, 0).finished);
        assert_eq!(d.tracks(), (vec![7], vec![7]));
        // With a save again, neither goes, even after the 30 days.
        d.save("data", 1, Some("RTR1 00000007 1"));
        assert!(d.tidy("data", 0, 90).finished);
        assert_eq!(d.tracks(), (vec![7], vec![7]));
    }

    #[test]
    fn in_doubt_nothing_moves() {
        let d = Disk::new("doute");
        d.track(9);
        let still = |d: &Disk, playing, why: &str| {
            assert!(!d.tidy("data", playing, 0).finished, "{why}");
            assert_eq!(d.tracks(), (vec![9], vec![]), "{why}");
        };
        still(&d, 0, "no save at all");
        d.save("data", 0, None);
        still(&d, 0, "no mark yet: the way they are read is not proved");
        d.save("data", 0, Some("RTR1 00000000 1"));
        still(&d, 5, "the story being played is not there: another folder");
        for (bad, why) in [("RTR2 00000001 1", "a later version"), ("", "empty")] {
            d.save("data", 1, Some(bad));
            still(&d, 0, why);
        }
        let save = d.save("data", 1, Some("RTR1 00000001 1"));
        fs::remove_file(save.join("1")).unwrap();
        still(&d, 0, "no blob");
        for manifest in [&b""[..], b"\x08\0\0\0SARC", b"\xFF\xFF\xFF\xFFSARC0001"] {
            fs::write(save.join("manifest"), manifest).unwrap();
            still(&d, 0, "a manifest cut short");
        }
        fs::remove_file(save.join("manifest")).unwrap();
        still(&d, 0, "no manifest");
        assert!(!tidy(&d.mods(), &[d.0.join("absent")], 0, SystemTime::now()).finished);
        assert!(!tidy(&d.mods(), &[], 0, SystemTime::now()).finished);
        fs::remove_dir_all(d.slot("data", 1)).unwrap();
        assert!(d.tidy("data", 0, 0).finished, "and it does once all is well");
        assert_eq!(d.tracks(), (vec![], vec![9]));
    }

    #[test]
    fn the_story_being_played_and_the_files_of_others_stay() {
        let d = Disk::new("autres");
        d.save("data", 0, Some("RTR1 00000007 1"));
        d.track(7);
        let others = ["Retrace.v2.trk", "Retrace-0000000A.trk", "Retrace-00000000.trk", "Retrace-1.trk", "Retrace-0000000a.v3.trk", "Autre.trk"];
        for name in others {
            fs::write(d.mods().join(name), "x").unwrap();
        }
        assert_eq!(d.tidy("data", 7, 0), Done { finished: true, lines: vec![] });
        assert!(others.iter().all(|name| d.mods().join(name).is_file()));
        assert_eq!(d.tracks().0, [7]);
    }

    #[test]
    fn the_saves_of_another_data_folder_count_too() {
        let d = Disk::new("dossiers");
        d.save("data", 0, Some("RTR1 00000007 1"));
        d.save("autre", 0, Some("RTR1 00000008 1"));
        d.track(7);
        d.track(8);
        d.tidy("autre", 8, 0);
        assert_eq!(d.tracks(), (vec![8], vec![7]), "the first folder was never seen");
        assert!(bring_back(&d.mods(), 7).unwrap());
        for (data, playing) in [("data", 7), ("autre", 8), ("data", 7)] {
            assert!(d.tidy(data, playing, 90).finished);
            assert_eq!(d.tracks(), (vec![7, 8], vec![]), "{data}");
        }
        // Gone, a disk taken out perhaps: nothing moves.
        fs::rename(d.0.join("autre"), d.0.join("ailleurs")).unwrap();
        assert!(!d.tidy("data", 7, 90).finished);
        assert_eq!(d.tracks(), (vec![7, 8], vec![]));
    }

    #[test]
    fn a_folder_counts_without_being_tidied_or_played_in() {
        // Seen once, while its story was not known to be saved yet.
        let d = Disk::new("vu");
        d.save("autre", 0, Some("RTR1 00000008 1"));
        d.save("data", 0, Some("RTR1 00000007 1"));
        d.track(8);
        assert!(!d.tidy("autre", 5, 0).finished);
        assert!(d.tidy("data", 7, 90).finished);
        assert_eq!(d.tracks(), (vec![8], vec![]));
        // Never seen, but one of those VODKA uses.
        let d = Disk::new("usuel");
        d.save("autre", 0, Some("RTR1 00000008 1"));
        d.save("data", 0, Some("RTR1 00000007 1"));
        d.track(8);
        assert!(tidy(&d.mods(), &[d.0.join("data"), d.0.join("autre")], 7, SystemTime::now()).finished);
        assert_eq!(d.tracks(), (vec![8], vec![]));
    }

    #[test]
    fn nothing_is_made_for_who_has_one_story() {
        let d = Disk::new("seule");
        d.save("data", 0, Some("RTR1 00000000 1"));
        d.track(0);
        assert_eq!(d.tidy("data", 0, 0), Done { finished: true, lines: vec![] });
        assert!(!d.mods().join(ASIDE).exists());
    }
}
