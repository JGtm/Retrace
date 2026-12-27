//! Which story is being played: a New Game and all its saves are one story,
//! with a track of its own.
//!
//! VISE keeps a few bytes of ours in each save of the story mode: the number
//! of the story, and whether its prologue is over. Loading a save gives them
//! back. The game does not say when a new story begins: it is seen by the
//! prologue, which was over and is not any more after a loading screen.
//!
//! A save made before this has no mark. It belongs to story 0, the one of the
//! file there was. In doubt the story stays the same: the track then goes on
//! in the same file, and nothing is lost.

/// In play for this long without the prologue being over: it is not. The
/// game's counters answer well before that once a save is loaded.
const DOUBT: f64 = 15.0;
/// The game reads a save, then shows a loading screen. Without one after this
/// long, in seconds, the save was only looked at.
const PATIENCE: f64 = 30.0;
/// The game reads a save twice when it loads it: nothing is put in it before
/// this long in play, or VISE would take the second time for another load.
const CALM: f64 = 5.0;
/// A new story whose prologue is over this soon is no new story: the
/// counters were late.
const TOO_SOON: f64 = 120.0;

/// What is kept in a save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub story: u32,
    /// The prologue is over.
    pub begun: bool,
}

const MAGIC: &str = "RTR1";

impl Mark {
    pub fn text(self) -> String {
        format!("{MAGIC} {:08x} {}", self.story, u8::from(self.begun))
    }

    /// None for what this version did not write.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut words = std::str::from_utf8(bytes).ok()?.split(' ');
        let (magic, story, begun) = (words.next()?, words.next()?, words.next()?);
        let story = u32::from_str_radix(story, 16).ok()?;
        (magic == MAGIC && matches!(begun, "0" | "1")).then_some(Self { story, begun: begun == "1" })
    }
}

/// What VISE has for the save that is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    /// No mark: made before this version, or no save at all.
    Nothing,
    Mark(Mark),
    /// It could not be read, or a later version wrote it: left alone.
    Unknown,
}

/// What is seen while the player is in the game.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Goes up each time the game reads a save. 0: none was read.
    pub generation: u64,
    pub saved: Saved,
    /// The game says that the prologue is over.
    pub begun: bool,
}

/// What to do after a look.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// To put in the next saves.
    pub write: Option<Mark>,
    /// Another story than before.
    pub moved: bool,
    /// For the journal.
    pub line: Option<String>,
}

pub struct Stories {
    mark: Mark,
    /// The load `mark` is about.
    generation: Option<u64>,
    /// When the player came in the game, after the last loading screen.
    entered: Option<f64>,
    /// When a load without a loading screen was seen.
    read: Option<f64>,
    /// The save's mark is unknown: nothing is written in its place.
    unknown: bool,
    settled: bool,
    /// No story was settled since the game was started.
    first: bool,
    /// The story before a new one, and until when it may come back.
    before: Option<(Mark, f64)>,
}

impl Default for Stories {
    fn default() -> Self {
        Self {
            mark: Mark::default(),
            generation: None,
            entered: None,
            read: None,
            unknown: false,
            settled: false,
            first: true,
            before: None,
        }
    }
}

impl Stories {
    /// The story being played. None: not known yet.
    pub fn story(&self) -> Option<u32> {
        self.settled.then_some(self.mark.story)
    }

    /// The same, or the one before while it is not known.
    pub fn last(&self) -> u32 {
        self.mark.story
    }

    /// When the player came in the game, in seconds.
    pub fn entered(&self) -> f64 {
        self.entered.unwrap_or(0.0)
    }

    /// A loading screen: what comes next may be another story.
    pub fn away(&mut self) {
        (self.entered, self.read, self.settled) = (None, None, false);
    }

    /// The player is in the game. `used`: story 0 has a track already.
    /// `number` gives a number for a new story.
    pub fn look(&mut self, now: f64, look: Look, used: impl Fn() -> bool, number: impl Fn() -> u32) -> Step {
        // The first look after a loading screen: a save read since the last
        // one was loaded by it. Read later, it is not in the game yet.
        let arrived = self.entered.is_none();
        let entered = *self.entered.get_or_insert(now);
        let mut waiting = false;
        let was = self.mark.story;
        let mut line = None;
        if self.generation != Some(look.generation) {
            if arrived {
                match look.saved {
                    Saved::Mark(mark) => self.mark = mark,
                    // Made before this version: of the first story.
                    Saved::Nothing if look.generation != 0 => self.mark = Mark::default(),
                    _ => {}
                }
                self.before = None;
            } else {
                // The world is still the one before, and so is the story.
                waiting = now - *self.read.get_or_insert(now) < PATIENCE;
                if !waiting {
                    line = Some("sauvegarde lue sans etre chargee".to_owned());
                }
            }
            if !waiting {
                self.generation = Some(look.generation);
                self.unknown = look.saved == Saved::Unknown;
            }
        }
        if !waiting {
            self.read = None;
        }
        if self.settled {
            if look.begun && !self.mark.begun {
                if let Some((mark, _)) = self.before.take().filter(|b| now < b.1) {
                    self.mark = mark;
                    line = Some("ce n'etait pas une nouvelle histoire".to_owned());
                }
                self.mark.begun = true;
            }
        } else if look.begun {
            self.mark.begun = true;
            self.settle();
        } else if now - entered >= DOUBT {
            // Without a save read, what is played was just begun.
            let begun_now = look.generation == 0 && self.first && used();
            if !self.unknown && (self.mark.begun || begun_now) {
                self.before = Some((self.mark, now + TOO_SOON));
                self.mark = Mark { story: number(), begun: false };
                line = Some("nouvelle histoire".to_owned());
            }
            self.settle();
        }
        let write = self.settled && !waiting && !self.unknown && now - entered >= CALM && look.saved != Saved::Mark(self.mark);
        Step { write: write.then_some(self.mark), moved: self.mark.story != was, line }
    }

    fn settle(&mut self) {
        (self.settled, self.first) = (true, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// The game and VISE, as far as the saves go.
    struct World {
        stories: Stories,
        now: f64,
        generation: u64,
        payload: Saved,
        begun: bool,
        slots: BTreeMap<&'static str, (Saved, bool)>,
        used: bool,
        next: u32,
        lines: Vec<String>,
        moves: u32,
        writes: u32,
    }

    impl World {
        fn new() -> Self {
            Self {
                stories: Stories::default(),
                now: 0.0,
                generation: 0,
                payload: Saved::Nothing,
                begun: false,
                slots: BTreeMap::new(),
                used: true,
                next: 100,
                lines: Vec::new(),
                moves: 0,
                writes: 0,
            }
        }

        fn with(mut self, slot: &'static str, saved: Saved, begun: bool) -> Self {
            self.slots.insert(slot, (saved, begun));
            self
        }

        /// The game is started again: only the saves stay.
        fn restart(self) -> Self {
            Self { slots: self.slots, next: self.next, ..Self::new() }
        }

        fn play(&mut self, seconds: f64) -> Option<u32> {
            for _ in 0..(seconds * 4.0) as u32 {
                self.now += 0.25;
                let look = Look { generation: self.generation, saved: self.payload, begun: self.begun };
                let (used, next) = (self.used, self.next);
                let step = self.stories.look(self.now, look, || used, || next);
                if let Some(mark) = step.write {
                    self.payload = Saved::Mark(mark);
                    self.writes += 1;
                }
                self.moves += u32::from(step.moved);
                self.lines.extend(step.line);
                if self.stories.mark.story == next {
                    self.next += 1;
                }
            }
            self.stories.story()
        }

        fn screen(&mut self) {
            self.now += 5.0;
            self.stories.away();
        }

        fn read(&mut self, slot: &str) {
            self.generation += 1;
            self.payload = self.slots[slot].0;
        }

        fn load(&mut self, slot: &str) {
            self.read(slot);
            self.begun = self.slots[slot].1;
            self.screen();
        }

        fn save(&mut self, slot: &'static str) {
            self.slots.insert(slot, (self.payload, self.begun));
        }

        /// New Game in the pause menu: no save is read.
        fn new_game(&mut self) {
            self.begun = false;
            self.screen();
        }
    }

    const fn mark(story: u32, begun: bool) -> Saved {
        Saved::Mark(Mark { story, begun })
    }

    #[test]
    fn a_mark_comes_back_as_written_and_nothing_else_is_one() {
        for m in [Mark { story: 0, begun: false }, Mark { story: 0xFFFF_FFFF, begun: true }] {
            assert_eq!(Mark::read(m.text().as_bytes()), Some(m));
        }
        assert_eq!(Mark { story: 0x2F, begun: true }.text(), "RTR1 0000002f 1");
        // A later version may add words.
        assert_eq!(Mark::read(b"RTR1 0000002f 0 more"), Some(Mark { story: 0x2F, begun: false }));
        for bad in [&b""[..], b"RTR1", b"RTR1 zz 1", b"RTR1 0000002f 2", b"RTR2 0000002f 1", b"\xFF\xFE 1 1"] {
            assert_eq!(Mark::read(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_save_from_before_keeps_the_track_there_was_and_gets_a_mark() {
        let mut w = World::new().with("auto", Saved::Nothing, true);
        w.load("auto");
        assert_eq!(w.play(0.25), Some(0), "at once: nothing waits in a story well begun");
        w.play(4.0);
        assert_eq!(w.writes, 0, "not while the game may read it again");
        w.play(60.0);
        assert_eq!((w.payload, w.writes, w.moves), (mark(0, true), 1, 0));
    }

    #[test]
    fn a_new_story_has_its_own_track_and_each_save_finds_its_own() {
        let mut w = World::new().with("auto", Saved::Nothing, true).with("old", Saved::Nothing, true);
        w.load("auto");
        w.play(60.0);
        w.save("auto");
        w.new_game();
        assert_eq!(w.play(10.0), None, "not known yet");
        assert_eq!(w.play(10.0), Some(100));
        w.play(300.0);
        w.begun = true; // the prologue ends
        assert_eq!(w.play(10.0), Some(100));
        assert_eq!(w.payload, mark(100, true));
        w.save("new");
        for (slot, story) in [("auto", 0), ("new", 100), ("old", 0), ("new", 100)] {
            w.load(slot);
            assert_eq!(w.play(20.0), Some(story), "{slot}");
        }
        let mut w = w.restart();
        w.load("new");
        assert_eq!(w.play(20.0), Some(100));
        assert_eq!(w.moves, 1);
    }

    #[test]
    fn a_new_story_from_the_first_menu_is_seen_too() {
        // The game read the last save when it started, as it always does.
        let mut w = World::new().with("auto", mark(7, true), true);
        w.read("auto");
        w.new_game();
        assert_eq!(w.play(20.0), Some(100));
        // Without any save, and a track that is there already.
        let mut w = World::new();
        w.new_game();
        assert_eq!(w.play(20.0), Some(100));
        w.screen();
        assert_eq!(w.play(20.0), Some(100), "a loading screen in the prologue is no other story");
        // The very first story of a player takes the first file, and keeps it.
        let mut w = World::new();
        w.used = false;
        w.new_game();
        assert_eq!(w.play(20.0), Some(0));
        w.used = true;
        w.screen();
        assert_eq!(w.play(20.0), Some(0));
    }

    #[test]
    fn a_save_of_the_prologue_is_not_a_new_story() {
        let mut w = World::new().with("a", mark(7, false), false).with("b", Saved::Nothing, false);
        w.load("a");
        assert_eq!(w.play(20.0), Some(7));
        let mut w = w.restart();
        w.load("b");
        assert_eq!((w.play(20.0), w.lines.len()), (Some(0), 0));
        // Without starting the game again, from a story well begun or not.
        for before in ["done", "a"] {
            let mut w = World::new().with("done", mark(9, true), true).with("a", mark(7, false), false).with("b", Saved::Nothing, false);
            w.load(before);
            w.play(60.0);
            w.load("b");
            assert_eq!((w.play(20.0), w.lines.len()), (Some(0), 0), "from {before}");
        }
    }

    #[test]
    fn deaths_and_travels_change_nothing_and_make_nothing_wait() {
        let mut w = World::new().with("auto", mark(7, true), true);
        w.load("auto");
        w.play(20.0);
        for _ in 0..5 {
            w.screen();
            assert_eq!(w.stories.story(), None);
            assert_eq!(w.play(0.25), Some(7));
            w.play(10.0);
        }
        assert_eq!((w.writes, w.lines.len()), (0, 0));
    }

    #[test]
    fn a_save_read_but_not_loaded_does_not_change_the_story() {
        let mut w = World::new().with("auto", mark(7, true), true).with("other", mark(9, true), true);
        w.load("auto");
        w.play(60.0);
        w.read("other");
        assert_eq!(w.play(20.0), Some(7));
        assert_eq!(w.payload, mark(9, true), "it may still be loaded");
        assert_eq!(w.play(20.0), Some(7));
        assert_eq!(w.payload, mark(7, true), "the next save is of the story being played");
        // Loaded for good, after a while.
        w.read("other");
        w.play(10.0);
        assert_eq!(w.stories.story(), Some(7));
        w.screen();
        assert_eq!(w.play(0.25), Some(9));
    }

    #[test]
    fn a_mark_that_cannot_be_read_is_left_alone() {
        let mut w = World::new().with("auto", mark(7, true), true).with("bad", Saved::Unknown, true).with("early", Saved::Unknown, false);
        w.load("auto");
        w.play(60.0);
        for slot in ["bad", "early"] {
            w.load(slot);
            assert_eq!((w.play(60.0), w.payload, w.writes), (Some(7), Saved::Unknown, 0), "{slot}");
        }
    }

    #[test]
    fn counters_that_come_late_give_the_story_back() {
        let mut w = World::new().with("auto", mark(7, true), true);
        w.load("auto");
        w.begun = false;
        assert_eq!(w.play(20.0), Some(100));
        w.begun = true;
        assert_eq!((w.play(10.0), w.payload), (Some(7), mark(7, true)));
        assert_eq!(w.lines, ["nouvelle histoire", "ce n'etait pas une nouvelle histoire"]);
    }

    #[test]
    fn another_mod_that_clears_the_saves_does_not_end_the_new_story() {
        let mut w = World::new().with("auto", mark(7, true), true);
        w.load("auto");
        w.play(60.0);
        w.new_game();
        w.play(5.0);
        (w.generation, w.payload) = (w.generation + 1, Saved::Nothing); // VISE's save_reset
        assert_eq!(w.play(20.0), Some(100));
        assert_eq!((w.play(40.0), w.payload), (Some(100), mark(100, false)));
        w.screen();
        assert_eq!((w.play(40.0), w.payload), (Some(100), mark(100, false)));
    }
}
