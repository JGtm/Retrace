//! What happens on the map from one frame to the next: the track is read when
//! the player asks for it, then drawn and replayed. A map opens without it.

use crate::barre::{self, Shown};
use crate::cadrage::{self, Delay, Map, Memory, Size};
use crate::dessin::{Canvas, STEP, Scene, next_step};
use crate::lecteur::{Button, Player, Press};
use crate::lecture::{Replay, Spot, dist, spots};
use crate::track::{self, BREAK, Mode, Point, Vehicle, Who};
use commun::histoire::track_name;
use commun::reglages::Reglages;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// An open map whose view could not be read for this long, in seconds, counts
/// as closed. Less does not hide the track.
const CLOSED_AFTER: f64 = 1.0;
/// While the game is not found in memory, it is looked for this often, in seconds.
const LOOK_EVERY: f64 = 1.0;

/// Which part of the track is shown. The file keeps everything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Period {
    All,
    /// Since the game was started.
    Session,
    /// The last hours of play, not of the clock.
    Hours(f32),
}

impl Period {
    /// "session", or a number of hours. Anything else shows everything: a
    /// wrong value must not look like a lost route.
    fn read(r: &Reglages) -> Self {
        if r.text("trajet_periode").is_some_and(|v| v.eq_ignore_ascii_case("session")) {
            return Self::Session;
        }
        let hours = r.number("trajet_periode", 0.0, 0.0, 100_000.0);
        if hours > 0.0 { Self::Hours(hours) } else { Self::All }
    }

    /// Leaves out what came before. `launched` is how many points there were
    /// when the game started.
    fn keep(self, points: &mut Vec<Point>, launched: usize) {
        let from = match self {
            Self::All => 0,
            Self::Session => launched,
            Self::Hours(hours) => {
                let end = points.last().map_or(0, |p| p.t);
                let start = end.saturating_sub((f64::from(hours) * 3_600_000.0) as u64);
                points.partition_point(|p| p.t < start)
            }
        };
        points.drain(..from.min(points.len()));
        if let Some(first) = points.first_mut() {
            first.flags |= BREAK;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The track can be shown on the map.
    pub line: bool,
    /// Plays as soon as it is shown.
    pub animation: bool,
    /// Times faster than in the game; None fits the whole track in 45 seconds.
    pub speed: Option<f64>,
    /// The recorder is on: what it has not written yet is added to the line.
    pub recording: bool,
    /// Only the way of the character being played, not both.
    pub played_only: bool,
    /// Times the usual width of the line.
    pub thick: f32,
    pub period: Period,
}

impl Settings {
    pub fn read(r: &Reglages) -> Self {
        let speed = r.number("trajet_vitesse", 0.0, 0.0, 1000.0);
        Self {
            line: r.bool("trajet_trace", true),
            animation: r.bool("trajet_animation", false),
            speed: (speed > 0.0).then_some(f64::from(speed)),
            recording: r.bool("trajet_actif", true),
            played_only: r.bool("trajet_personnage_joue", false),
            thick: r.number("trajet_epaisseur", 1.0, 0.5, 2.0),
            period: Period::read(r),
        }
    }
}

/// The last positions of the player. The recorder writes every 10 seconds
/// and only when the path bends: without this the line would stop short.
#[derive(Default)]
pub struct Tail(VecDeque<([f32; 3], u64, Who, bool)>);

const TAIL_KEPT: usize = 2000;
/// Between two positions a quarter of a second apart, more is a jump, in metres.
const TAIL_JUMP: f32 = 150.0;
/// How far the end of the file may be from the position it was made of.
const TAIL_MATCH: f32 = 100.0;
/// The last point of the file is at most this much older than its last
/// writing: 10 seconds between two writings, and the time to see a bend.
const TAIL_WRITTEN: u64 = 20_000;
/// The recorder writes at once where the player arrives after a jump or a
/// death; the position is read here a moment later, in milliseconds.
const TAIL_LATE: u64 = 500;
/// After a loading screen it waits to know which story it is, twice as long.
const TAIL_ARRIVED: u64 = 1_500;

impl Tail {
    /// `riding`: the player is in or on a vehicle.
    pub fn push(&mut self, at: [f32; 3], now_ms: u64, who: Who, riding: bool) {
        // No answer this time: still the same one, as in the recorder.
        let who = if who == Who::Unknown { self.played() } else { who };
        let same = |last: &([f32; 3], u64, Who, bool)| last.2 == who && dist(last.0, at) < 1.0;
        if !at.iter().all(|v| v.is_finite()) || self.0.back().is_some_and(same) {
            return;
        }
        self.0.push_back((at, now_ms, who, riding));
        while self.0.len() > TAIL_KEPT {
            self.0.pop_front();
        }
    }

    /// Leaves out what came before `from_ms`: it was in another story.
    pub fn forget(&mut self, from_ms: u64) {
        self.0.retain(|p| p.1 >= from_ms);
    }

    /// The character being played.
    fn played(&self) -> Who {
        self.0.back().map_or(Who::Unknown, |p| p.2)
    }

    /// The points that come after those of the file. `last` is its last
    /// point and `written` when it was last written, None before this launch.
    fn after(&self, last: Option<&Point>, written: Option<u64>) -> Vec<Point> {
        let near = |l: &Point, at: [f32; 3]| dist([l.x, l.y, l.z.unwrap_or(at[2])], at);
        // Only around the last writing: the player may have come back there
        // since. An arrival is written at once: the player may have been
        // there a few seconds before too, on the way in through a door.
        let same = last.zip(written).and_then(|(l, written)| {
            let age = if l.flags & BREAK != 0 { TAIL_ARRIVED } else { TAIL_WRITTEN };
            let from = self.0.partition_point(|p| p.1 <= written.saturating_sub(age)).saturating_sub(1);
            let to = self.0.partition_point(|p| p.1 <= written + TAIL_LATE);
            // The other character may have stood at the same place.
            let own = |i: &usize| l.who == Who::Unknown || self.0[*i].2 == l.who;
            let gaps = (from..to).filter(own).map(|i| (i, near(l, self.0[i].0)));
            gaps.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|g| g.1 <= TAIL_MATCH).map(|g| g.0)
        });
        let from = same.map_or(0, |i| i + 1);
        let start = self.0.get(from.saturating_sub(1)).map_or(0, |p| p.1);
        let mut before = same.map(|i| (self.0[i].0, self.0[i].2));
        let base = last.map_or(0, |l| l.t);
        // On from the file, in the same car until the player leaves it: the
        // first point on foot may take a while to be written.
        let mut ride = same.and(last).map_or((Mode::Foot, Vehicle::default()), |l| (l.mode, l.vehicle));
        self.0
            .iter()
            .skip(from)
            .map(|&(at, t, who, riding)| {
                let linked = before.is_some_and(|b| b.1 == who && dist(b.0, at) <= TAIL_JUMP);
                before = Some((at, who));
                let flags = if linked { 0 } else { BREAK };
                if !linked || !riding {
                    ride = (Mode::Foot, Vehicle::default());
                }
                Point { x: at[0], y: at[1], z: Some(at[2]), t: base + t.saturating_sub(start), mode: ride.0, flags, who, vehicle: ride.1 }
            })
            .collect()
    }
}

/// The buttons, as they are now.
#[derive(Clone, Copy)]
pub struct Input {
    /// Y or T.
    pub main: bool,
    /// It is Y on the pad, and it is kept from the game.
    pub pad: bool,
    /// X or G.
    pub second: bool,
    /// The second one can be used. If not, the first does without it.
    pub two: bool,
    pub shown: Shown,
    /// Another window is in front.
    pub away: bool,
}

/// What the map cost, for the journal.
#[derive(Default)]
struct Cost {
    frames: u32,
    total: f64,
    worst: f64,
    shapes: usize,
}

pub struct Display {
    /// The settings files, the first one going over the other: in plugins,
    /// beside this mod, and in mods. The game's menu writes in the folder it
    /// was installed in, which may not be the one of the recorder.
    files: [(PathBuf, Reglages); 2],
    settings: Settings,
    /// The file of the story being played, in the recorder's folder.
    track_file: PathBuf,
    story: u32,
    /// The track files, and how many points each had when the game started:
    /// what comes after is the current session.
    launched: Vec<(PathBuf, usize)>,
    size: Size,
    delay: Delay,
    /// Where the game is in memory, once found.
    game: Option<u64>,
    /// When to look for it again. None: not looked for yet.
    next_look: Option<f64>,
    /// When the map was last seen, while it is open.
    seen: Option<f64>,
    button: Button,
    second: Button,
    /// The replay was running when the button went down: what a press means
    /// must not change when the replay ends during it.
    moving: bool,
    /// This press did what it is for: nothing more until the button is up.
    acted: bool,
    /// The press is on the pad, and the game did not see it begin.
    on_pad: bool,
    /// A short press of the pad's button is for the game, see `for_the_game`.
    passed: bool,
    /// The track, while it is shown.
    shown: Option<(Vec<Spot>, Player)>,
    /// See `next_step`.
    step: f32,
    /// The line has its edge, see `Scene`.
    edged: bool,
    cost: Cost,
    /// The game is in French: so is what is written on the map. If not, English.
    pub french: bool,
}

impl Display {
    /// `mods` is the folder of Retrace.trk until `recorded_in`, beside the plugins folder.
    pub fn new(mods: PathBuf) -> Self {
        let tracks = [mods.with_file_name("plugins"), mods.clone()].map(|dir| dir.join(track_name(0)));
        Self {
            launched: tracks.into_iter().map(|file| (file.clone(), count(&file))).collect(),
            files: [mods.with_file_name("plugins"), mods.clone()].map(|dir| (dir.join(commun::SETTINGS_FILE), Reglages::default())),
            settings: Settings::read(&Reglages::default()),
            track_file: mods.join(track_name(0)),
            story: 0,
            size: Size::default(),
            delay: Delay::default(),
            game: None,
            next_look: None,
            seen: None,
            button: Button::default(),
            second: Button::default(),
            moving: false,
            acted: false,
            on_pad: false,
            passed: false,
            shown: None,
            step: STEP,
            edged: true,
            cost: Cost::default(),
            french: false,
        }
    }

    /// One frame at `now` seconds. `input` says whether the buttons are
    /// down and how to draw them; it is called while the map is open. `tail`
    /// gives access to the last positions; it is called when the track is
    /// shown. Returns a line for the journal.
    pub fn frame(
        &mut self,
        mem: &dyn Memory,
        now: f64,
        screen: [f32; 2],
        canvas: &mut dyn Canvas,
        input: &dyn Fn() -> Input,
        tail: impl Fn(&mut dyn FnMut(&Tail)),
    ) -> Option<String> {
        let ms = (now * 1000.0) as u64;
        // Both are looked at, whether or not the first one changed.
        let changed = self.files.each_mut().map(|(path, values)| values.refresh(path, ms));
        if changed.contains(&true) {
            self.settings = Settings::read(&self.files[0].1.over(&self.files[1].1));
        }
        let settings = self.settings;
        if !settings.line {
            return self.close();
        }
        if self.game.is_none() && self.next_look.is_none_or(|next| now >= next) {
            let first = self.next_look.replace(now + LOOK_EVERY).is_none();
            self.game = cadrage::find_game(mem);
            if self.game.is_none() && first {
                return Some("version du jeu inconnue, rien n'est trace".to_owned());
            }
        }
        let base = self.game?;
        let seen = match cadrage::read(mem, base) {
            Map::Closed => return self.close(),
            Map::Open(mut view) => self.size.apply(&mut view, screen).then_some(view),
            Map::Unread => None,
        };
        let Some(view) = seen else {
            let closed = self.seen.is_some_and(|seen| now - seen > CLOSED_AFTER);
            return if closed { self.close() } else { None };
        };
        let mut line = None;
        if self.seen.is_none_or(|seen| now - seen > CLOSED_AFTER) {
            self.close();
            line = Some("carte ouverte".to_owned());
        }
        let dt = now - self.seen.replace(now).unwrap_or(now);
        self.delay.push(now, view);
        let input = input();
        let down = input.main;
        if down && self.button.is_up() {
            self.on_pad = input.pad;
        }
        let press = self.button.update(down, now);
        // The second one is the game's own, but for the time of the replay.
        let playing = self.shown.as_ref().is_some_and(|(_, player)| player.playing);
        let second = if playing {
            self.second.update(input.second, now)
        } else {
            self.second = Button::default();
            Press::None
        };
        // Another window came in front: that is not letting go, and what is still down after it does nothing.
        let press = if input.away {
            self.button = Button::default();
            Press::None
        } else {
            press
        };
        if !down {
            self.acted = false;
        }
        // While nothing moves only a long press is ours, and only once.
        let still = !self.moving;
        let long = still && press == Press::Long;
        let wanted = long && !self.acted;
        self.acted |= long;
        self.passed |= still && press == Press::Short && self.on_pad;
        match &mut self.shown {
            None if wanted => line = Some(self.show(settings, now, view.centre[2], tail)),
            Some((_, player)) if still && player.done && wanted => {
                self.shown = None;
                line = Some("trajet masque".to_owned());
            }
            Some((_, player)) if still => {
                player.advance(dt);
                if wanted {
                    player.play_or_pause();
                    line = Some(if player.playing { "lecture" } else { "pause" }.to_owned());
                }
            }
            // During the replay: a short press stops it, a long one makes it faster, and it stays so.
            Some((_, player)) => {
                if !down && !input.second {
                    player.let_go(now);
                }
                let changed = player.playing && (press == Press::Long || second == Press::Long && !down);
                if changed {
                    player.change(press == Press::Long, !input.two, now);
                }
                player.advance(dt);
                if !player.playing {
                    // Its end came first: nothing left to pause or to speed up.
                } else if press == Press::Short {
                    player.play_or_pause();
                    line = Some("pause".to_owned());
                } else if changed {
                    line = Some(format!("vitesse x{:.1}", player.speed()));
                }
            }
            None => {}
        }
        if !down {
            self.moving = self.shown.as_ref().is_some_and(|(_, player)| player.playing);
        }
        let view = self.delay.view(now)?;
        let words = if self.french { &barre::FRENCH } else { &barre::ENGLISH };
        let main = if self.acted { 0.0 } else { self.button.held(now) };
        let Some((spots, player)) = &self.shown else {
            barre::hint(canvas, screen, input.shown, main, words);
            return line;
        };
        let mut scene = Scene { view, screen, step: self.step, edged: self.edged, thick: settings.thick, words, canvas };
        let shapes = scene.replay(spots, &player.replay, player.at);
        self.edged = scene.edged;
        // A press the end of the replay came during does nothing more.
        let main = if self.moving && !player.playing { 0.0 } else { main };
        let held = barre::Held { main, second: self.second.held(now), two: input.two, now };
        barre::bar(canvas, screen, player, input.shown, &held, words);
        self.step = next_step(self.step, shapes);
        self.cost.shapes = self.cost.shapes.max(shapes);
        line
    }

    /// Where the game is in memory, once found.
    pub fn game(&self) -> Option<u64> {
        self.game
    }

    /// Reads the track in the recorder's folder, given here, once there is one.
    /// ViceHook may load the recorder from a temporary copy, whose folder has none:
    /// the track is then still read in `mods`. True when the folder is taken.
    pub fn recorded_in(&mut self, folder: &Path) -> bool {
        let file = folder.join(track_name(self.story));
        let there = file.is_file() || folder.join(track_name(0)).is_file();
        if there {
            self.take(file);
        }
        there
    }

    /// The story being played from now on. True when it is another one: its
    /// track takes the place of the one on screen.
    pub fn story(&mut self, story: u32) -> bool {
        if story == self.story {
            return false;
        }
        self.story = story;
        self.take(self.track_file.with_file_name(track_name(story)));
        self.shown = None;
        true
    }

    /// Whether the first story has a track already.
    pub fn first_used(&self) -> bool {
        count(&self.track_file.with_file_name(track_name(0))) > 0
    }

    fn take(&mut self, file: PathBuf) {
        if !self.launched.iter().any(|(known, _)| *known == file) {
            self.launched.push((file.clone(), count(&file)));
        }
        self.track_file = file;
    }

    /// Whether the map is on screen: the first button is then sorted here, a
    /// long press for the track, a short one for the game but during the replay.
    pub fn map_open(&self) -> bool {
        self.seen.is_some()
    }

    /// Whether a short press of the pad's first button was the game's, since last asked.
    pub fn for_the_game(&mut self) -> bool {
        std::mem::take(&mut self.passed)
    }

    /// Whether the second button, then the first, is kept from the game: X
    /// during the replay, Y while the map is open.
    pub fn keeps(&self) -> [bool; 2] {
        [self.shown.as_ref().is_some_and(|(_, player)| player.playing), self.map_open()]
    }

    /// How long the last frame took, in seconds.
    pub fn took(&mut self, seconds: f64) {
        if self.seen.is_some() {
            self.cost.frames += 1;
            self.cost.total += seconds;
            self.cost.worst = self.cost.worst.max(seconds);
        }
    }

    fn show(
        &mut self,
        settings: Settings,
        now: f64,
        height: f32,
        tail: impl Fn(&mut dyn FnMut(&Tail)),
    ) -> String {
        let stored = std::fs::read(&self.track_file);
        let mut points = stored.as_deref().ok().and_then(track::decode).unwrap_or_default();
        let written = points.len();
        let mut played = Who::Unknown;
        tail(&mut |t| played = t.played());
        if settings.recording {
            let age = std::fs::metadata(&self.track_file).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
            let written = age.and_then(|age| ((now * 1000.0) as u64).checked_sub(age.as_millis() as u64));
            tail(&mut |t| {
                let more = t.after(points.last(), written);
                points.extend(more);
            });
        }
        let recent = points.len() - written;
        // More points at the start than now: the file was deleted since, all of this one is new.
        let launched = self.launched.iter().find(|(file, _)| *file == self.track_file).map_or(0, |l| l.1);
        settings.period.keep(&mut points, if launched > written { 0 } else { launched });
        // Where the other one took over there is a break already. What has no
        // name stays: it may be this one's.
        let alone = settings.played_only && played != Who::Unknown;
        if alone {
            points.retain(|p| p.who == played || p.who == Who::Unknown);
        }
        let period = match settings.period {
            Period::All => String::new(),
            Period::Session => format!(", session en cours : {} points montres", points.len()),
            Period::Hours(hours) => format!(", {hours} dernieres heures : {} points montres", points.len()),
        };
        let spots = spots(&points, height);
        let replay = Replay::new(&spots, settings.speed);
        let line = format!(
            "trajet affiche : {written} points enregistres et {recent} recents, {}, lecture de {:.1} s, vitesse x{:.1}, {} sauts{period}{}",
            if alone { format!("{played:?} seulement") } else { "les deux personnages".to_owned() },
            replay.length(),
            replay.speed,
            replay.jumps(),
            stored.err().map(|e| format!(", {} illisible : {e}", track_name(self.story))).unwrap_or_default()
        );
        self.shown = Some((spots, Player::new(replay, settings.animation)));
        line
    }

    fn close(&mut self) -> Option<String> {
        self.seen.take()?;
        self.delay.clear();
        self.shown = None;
        self.button = Button::default();
        self.second = Button::default();
        (self.moving, self.acted, self.passed) = (false, false, false);
        let c = std::mem::take(&mut self.cost);
        Some(format!(
            "carte fermee : {} images, {:.2} ms en moyenne, {:.2} ms au pire, {} formes au plus",
            c.frames,
            c.total * 1000.0 / f64::from(c.frames.max(1)),
            c.worst * 1000.0,
            c.shapes
        ))
    }
}

/// How many points a track file has. None yet: 0.
fn count(file: &Path) -> usize {
    std::fs::read(file).ok().and_then(|bytes| track::decode(&bytes)).map_or(0, |points| points.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cadrage::tests::Fake;
    use crate::dessin::tests::Sheet;
    use crate::dessin::{BLUE, PEACH, faded};
    use crate::track::{Encoder, TrackFile};

    const SCREEN: [f32; 2] = [1920.0, 1200.0];

    /// A folder of its own, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, ini: &str, xs: &[(f32, u64)]) -> Self {
            let dir = std::env::temp_dir().join(format!("retrace-carte-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("ReglagesMods.ini"), ini).unwrap();
            let mut e = Encoder::default();
            let mut bytes = Vec::new();
            for (i, &(x, t)) in xs.iter().enumerate() {
                let flags = if i == 0 { BREAK } else { 0 };
                bytes.extend(e.encode(&Point { x, y: 0.0, z: Some(0.0), t, mode: Mode::Foot, flags, who: Who::Unknown, vehicle: Default::default() }));
            }
            TrackFile::new(dir.join("Retrace.trk")).append(&bytes).unwrap();
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn game() -> Fake {
        Fake::game(SCREEN, [0.0; 3], 1.0)
    }

    fn press(d: &mut Display, g: &Fake, now: f64, tail: &Tail, down: bool) -> (Sheet, Option<String>) {
        let mut sheet = Sheet::default();
        let line = d.frame(g, now, SCREEN, &mut sheet, &|| Input { main: down, pad: true, second: false, two: true, shown: Shown::Pad, away: false }, |f| f(tail));
        (sheet, line)
    }

    /// One frame with the second button.
    fn second(d: &mut Display, g: &Fake, now: f64, down: bool) -> Option<String> {
        let input = Input { main: false, pad: false, second: down, two: true, shown: Shown::Pad, away: false };
        d.frame(g, now, SCREEN, &mut Sheet::default(), &|| input, |f| f(&Tail::default()))
    }

    fn frame(d: &mut Display, g: &Fake, now: f64, tail: &Tail) -> (Sheet, Option<String>) {
        press(d, g, now, tail, false)
    }

    /// A short press that ends at `now`.
    fn tap(d: &mut Display, g: &Fake, now: f64, tail: &Tail) -> (Sheet, Option<String>) {
        frame(d, g, now - 0.2, tail);
        press(d, g, now - 0.1, tail, true);
        frame(d, g, now, tail)
    }

    /// A press that is a long one at `now`, and goes on.
    fn hold(d: &mut Display, g: &Fake, now: f64, tail: &Tail) -> (Sheet, Option<String>) {
        frame(d, g, now - 0.45, tail);
        press(d, g, now - 0.42, tail, true);
        press(d, g, now, tail, true)
    }

    /// The segments of the track.
    fn track(sheet: &Sheet, colour: crate::dessin::Colour) -> Vec<([f32; 2], [f32; 2])> {
        sheet.of(colour).into_iter().filter(|l| l.0[1] == 600.0).collect()
    }

    #[test]
    fn the_options_are_read_and_nothing_plays_by_itself_by_default() {
        let on = Settings { line: true, animation: false, speed: None, recording: true, played_only: false, thick: 1.0, period: Period::All };
        assert_eq!(Settings::read(&Reglages::default()), on);
        let r = Reglages::from_text("trajet_trace = 0\ntrajet_animation = 1\ntrajet_vitesse = 20\ntrajet_actif = 0\ntrajet_personnage_joue = 1\ntrajet_epaisseur = 1,5\ntrajet_periode = 2\n");
        let other = Settings { line: false, animation: true, speed: Some(20.0), recording: false, played_only: true, thick: 1.5, period: Period::Hours(2.0) };
        assert_eq!(Settings::read(&r), other);
        for wrong in ["0.1", "5", "large"] {
            assert_eq!(Settings::read(&Reglages::from_text(&format!("trajet_epaisseur = {wrong}"))).thick, 1.0);
        }
        let period = |value: &str| Settings::read(&Reglages::from_text(&format!("trajet_periode = {value}"))).period;
        assert_eq!([period("Session"), period("0,5"), period("100")], [Period::Session, Period::Hours(0.5), Period::Hours(100.0)]);
        assert_eq!(["tout", "0", "-3", "NaN", "inf", "hier", ""].map(period), [Period::All; 7]);
    }

    #[test]
    fn only_the_last_hours_are_shown_and_the_file_keeps_everything() {
        const HOUR: u64 = 3_600_000;
        let way: Vec<(f32, u64)> = (0..=5).map(|h| (h as f32 * 100.0, h * HOUR)).collect();
        let f = Folder::new("heures", "", &way);
        let before = std::fs::read(f.0.join(track_name(0))).unwrap();
        for (value, lines) in [("tout", 5), ("1", 1), ("2", 2), ("3,5", 3), ("100", 5)] {
            std::fs::write(f.0.join("ReglagesMods.ini"), format!("trajet_periode = {value}\n")).unwrap();
            let mut d = Display::new(f.0.clone());
            let (sheet, line) = hold(&mut d, &game(), 1.0, &Tail::default());
            let seen = track(&sheet, BLUE);
            assert_eq!((seen.len(), seen.last().unwrap().1), (lines, [1460.0, 600.0]), "{value}");
            assert!(line.unwrap().contains("6 points enregistres et 0 recents"));
            assert!(d.shown.unwrap().0[0].flags & BREAK != 0, "nothing comes before the first point shown");
        }
        assert_eq!(std::fs::read(f.0.join(track_name(0))).unwrap(), before);
    }

    #[test]
    fn the_current_session_starts_with_the_game_not_with_the_map() {
        let f = Folder::new("session", "trajet_periode = session\n", &[(0.0, 0), (100.0, 10_000), (200.0, 20_000)]);
        let mut d = Display::new(f.0.clone());
        // Nothing walked yet: an empty map, and playing it does no harm.
        let (sheet, line) = hold(&mut d, &game(), 1.0, &Tail::default());
        assert!(track(&sheet, BLUE).is_empty() && line.unwrap().contains("3 points enregistres"));
        hold(&mut d, &game(), 2.0, &Tail::default());
        // This session, with a teleport in it: that does not start a new one.
        let mut e = Encoder::default();
        let bytes: Vec<u8> = [(300.0, 0, BREAK), (400.0, 1_000, 0), (50.0, 2_000, BREAK), (60.0, 3_000, 0)]
            .into_iter()
            .flat_map(|(x, t, flags)| {
                e.encode(&Point { x, y: 0.0, z: Some(0.0), t, mode: Mode::Foot, flags, who: Who::Unknown, vehicle: Default::default() })
            })
            .collect();
        TrackFile::new(f.0.join(track_name(0))).append(&bytes).unwrap();
        d.close();
        let (sheet, _) = hold(&mut d, &game(), 5.0, &Tail::default());
        assert_eq!(track(&sheet, BLUE), [([1260.0, 600.0], [1360.0, 600.0]), ([1010.0, 600.0], [1020.0, 600.0])]);
        // What is not in the file yet is of this session too.
        let mut tail = Tail::default();
        tail.push([500.0, 0.0, 0.0], 0, Who::Unknown, false);
        tail.push([600.0, 0.0, 0.0], 250, Who::Unknown, false);
        let (sheet, _) = hold(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert_eq!(track(&sheet, BLUE), [([1460.0, 600.0], [1560.0, 600.0])]);
        // The recorder is found elsewhere, after the start: what its file had then is older.
        let other = Folder::new("session-ailleurs", "", &[(0.0, 0), (100.0, 10_000)]);
        assert!(d.recorded_in(&other.0));
        d.close();
        assert!(track(&hold(&mut d, &game(), 9.0, &Tail::default()).0, BLUE).is_empty());
        // The file was deleted during the game: all of the new one is of this session.
        std::fs::remove_file(f.0.join(track_name(0))).unwrap();
        TrackFile::new(f.0.join(track_name(0))).append(&bytes[..2 * track::POINT_LEN]).unwrap();
        assert!(d.recorded_in(&f.0));
        d.close();
        assert_eq!(track(&hold(&mut d, &game(), 13.0, &Tail::default()).0, BLUE).len(), 1);
    }

    #[test]
    fn the_track_in_plugins_is_counted_from_the_start_too() {
        let mods = Folder::new("depart/mods", "trajet_periode = session\n", &[]);
        let plugins = Folder::new("depart/plugins", "", &[(0.0, 0), (100.0, 10_000)]);
        let mut d = Display::new(mods.0.clone());
        // Written before the recorder is found: still of this session.
        let (x, t, flags) = (300.0, 0, BREAK);
        let more = Encoder::default().encode(&Point { x, y: 0.0, z: Some(0.0), t, mode: Mode::Foot, flags, who: Who::Unknown, vehicle: Default::default() });
        TrackFile::new(plugins.0.join(track_name(0))).append(&more).unwrap();
        assert!(d.recorded_in(&plugins.0));
        assert!(hold(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().contains("session en cours : 1 points montres"));
    }

    #[test]
    fn the_map_opens_without_the_track_and_the_button_shows_it_plays_it_pauses_it_and_hides_it() {
        let f = Folder::new("replay", "trajet_vitesse = 1\n", &[(0.0, 0), (100.0, 10_000), (300.0, 20_000)]);
        let (g, none) = (game(), Tail::default());
        let mut d = Display::new(f.0.clone());
        // Y still down from before the map opened: no press.
        assert_eq!(press(&mut d, &g, 99.0, &none, true).1.unwrap(), "carte ouverte");
        let (sheet, line) = frame(&mut d, &g, 99.1, &none);
        assert!(line.is_none() && track(&sheet, BLUE).is_empty());
        assert!(sheet.words("RETRACE") > 0 && sheet.rects.is_empty());
        // Shown whole, and it stays so.
        let (sheet, line) = hold(&mut d, &g, 100.0, &none);
        assert!(line.unwrap().contains("3 points enregistres et 0 recents, les deux personnages, lecture de 20.0 s, vitesse x1.0, 0 sauts"));
        assert_eq!((track(&sheet, BLUE).len(), sheet.words("PLAY"), sheet.words("HIDE")), (2, 5, 0));
        assert_eq!(track(&frame(&mut d, &g, 100.8, &none).0, BLUE).len(), 2);
        // Played from the start; the view is missing for one frame.
        assert_eq!(hold(&mut d, &g, 101.0, &none).1.unwrap(), "lecture");
        g.show(false);
        assert!(frame(&mut d, &g, 101.5, &none).0.lines.is_empty());
        g.show(true);
        for i in 1..=5 {
            frame(&mut d, &g, 101.0 + f64::from(i), &none);
        }
        let (sheet, line) = tap(&mut d, &g, 106.3, &none);
        assert_eq!(line.unwrap(), "pause");
        let done = track(&sheet, faded(Who::Unknown));
        assert_eq!((done.len(), done[0].1[0].round()), (1, 1013.0), "5.3 s at 10 m/s");
        // Paused: it does not move. Played again, then Y held: twice as fast, and it stays so.
        assert_eq!(track(&frame(&mut d, &g, 107.0, &none).0, faded(Who::Unknown)), done);
        let place = |sheet: &Sheet| track(sheet, faded(Who::Unknown))[0].1[0].round();
        assert_eq!(hold(&mut d, &g, 107.5, &none).1.unwrap(), "lecture");
        frame(&mut d, &g, 107.5, &none);
        assert_eq!(place(&press(&mut d, &g, 107.7, &none, true).0), 1015.0);
        let (sheet, line) = press(&mut d, &g, 108.2, &none, true);
        assert_eq!(line.unwrap(), "vitesse x2.0");
        let from = place(&sheet);
        assert_eq!(place(&press(&mut d, &g, 108.6, &none, true).0), from + 8.0);
        let (sheet, line) = frame(&mut d, &g, 108.7, &none);
        assert!(line.is_none() && d.shown.is_some(), "let go: neither paused nor hidden");
        assert_eq!(place(&sheet), from + 10.0);
        assert_eq!(place(&frame(&mut d, &g, 109.0, &none).0), from + 16.0, "let go: still as fast");
        // The other one: slower. A short press of it does nothing.
        assert!(second(&mut d, &g, 109.02, true).is_none());
        assert_eq!(second(&mut d, &g, 109.45, true).unwrap(), "vitesse x1.0");
        assert!(second(&mut d, &g, 109.5, false).is_none());
        let before = d.shown.as_ref().unwrap().1.at;
        second(&mut d, &g, 109.52, true);
        assert!(second(&mut d, &g, 109.55, false).is_none());
        let (_, player) = d.shown.as_ref().unwrap();
        assert!(player.playing && player.speed() == 1.0 && (player.at - before - 0.05).abs() < 0.001);
        // Held up to the end: the whole track stays on screen.
        press(&mut d, &g, 109.6, &none, true);
        for i in 0..11 {
            press(&mut d, &g, 110.1 + f64::from(i) * 0.5, &none, true);
        }
        assert!(d.shown.as_ref().is_some_and(|(_, p)| p.whole() && !p.playing));
        frame(&mut d, &g, 115.2, &none);
        assert!(d.shown.is_some());
        // Y held once it is over: hidden, once.
        frame(&mut d, &g, 115.7, &none);
        press(&mut d, &g, 115.8, &none, true);
        let (sheet, line) = press(&mut d, &g, 116.3, &none, true);
        assert_eq!(line.unwrap(), "trajet masque");
        assert!(track(&sheet, BLUE).is_empty());
        press(&mut d, &g, 116.9, &none, true);
        assert!(frame(&mut d, &g, 117.0, &none).1.is_none() && d.shown.is_none());
    }

    #[test]
    fn the_second_button_is_kept_from_the_game_during_the_replay_only() {
        let f = Folder::new("second", "trajet_vitesse = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        let mut d = Display::new(f.0.clone());
        frame(&mut d, &g, 1.0, &none);
        assert!(second(&mut d, &g, 1.1, true).is_none() && !d.keeps()[0] && d.shown.is_none());
        hold(&mut d, &g, 1.5, &none);
        assert!(d.shown.is_some() && !d.keeps()[0]);
        // Down since before the replay: it does nothing here until it is up.
        second(&mut d, &g, 1.6, true);
        assert!(!d.keeps()[0]);
        assert_eq!(hold(&mut d, &g, 2.0, &none).1.unwrap(), "lecture");
        assert!(d.keeps()[0]);
        // Held when the end comes: nothing more happens.
        for i in 0..18 {
            frame(&mut d, &g, 2.5 + f64::from(i) * 0.5, &none);
        }
        second(&mut d, &g, 11.8, true);
        assert!(second(&mut d, &g, 12.05, true).is_none());
        assert!(d.shown.as_ref().is_some_and(|(_, p)| !p.playing) && !d.keeps()[0]);
        assert!(second(&mut d, &g, 12.6, true).is_none());
        assert!(second(&mut d, &g, 12.7, false).is_none());
        assert!(d.shown.as_ref().is_some_and(|(_, p)| p.whole()));
        // The map closes during a replay: the game has it back.
        hold(&mut d, &g, 13.0, &none);
        hold(&mut d, &g, 13.5, &none);
        assert_eq!(hold(&mut d, &g, 14.0, &none).1.unwrap(), "lecture");
        g.open(false);
        assert_eq!(d.keeps(), [true, true]);
        frame(&mut d, &g, 14.1, &none);
        assert_eq!(d.keeps(), [false, false]);
    }

    #[test]
    fn a_press_during_which_the_replay_ends_neither_hides_the_track_nor_starts_it_again() {
        let f = Folder::new("end", "trajet_vitesse = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        for held in [0.2, 0.6] {
            let mut d = Display::new(f.0.clone());
            frame(&mut d, &g, 2.5, &none);
            hold(&mut d, &g, 2.7, &none);
            assert_eq!(hold(&mut d, &g, 3.0, &none).1.unwrap(), "lecture");
            for i in 1..=19 {
                frame(&mut d, &g, 3.0 + f64::from(i) * 0.5, &none);
            }
            frame(&mut d, &g, 12.8, &none);
            press(&mut d, &g, 12.9, &none, true);
            for t in [13.05, 12.9 + held] {
                let (sheet, line) = press(&mut d, &g, t, &none, true);
                assert!(line.is_none() && sheet.lines.iter().all(|l| l.2 != crate::barre::PINK), "nor does a circle fill");
            }
            assert!(frame(&mut d, &g, 13.6, &none).1.is_none());
            assert!(d.shown.as_ref().is_some_and(|(_, p)| p.whole() && !p.playing), "held {held} s");
            assert!(!d.for_the_game(), "it was for the replay");
            // Read to the end: held, it hides the track, then shows it, not played yet.
            assert_eq!(hold(&mut d, &g, 14.0, &none).1.unwrap(), "trajet masque");
            assert!(d.shown.is_none());
            assert!(hold(&mut d, &g, 14.5, &none).1.unwrap().starts_with("trajet affiche"));
            assert_eq!(hold(&mut d, &g, 15.0, &none).1.unwrap(), "lecture");
        }
    }

    #[test]
    fn a_short_press_is_the_games_and_a_long_one_does_one_thing() {
        let f = Folder::new("short", "trajet_vitesse = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        let mut d = Display::new(f.0.clone());
        // Down since before the map: neither ours nor the game's.
        press(&mut d, &g, 1.0, &none, true);
        assert!(frame(&mut d, &g, 1.1, &none).1.is_none() && !d.for_the_game() && d.map_open());
        // Hidden, shown, paused: nothing happens here, the game has it, once.
        let mine = |d: &mut Display, now: f64| (tap(d, &g, now, &none).1, d.for_the_game(), d.for_the_game());
        assert_eq!(mine(&mut d, 2.0), (None, true, false));
        assert!(d.shown.is_none());
        // Its circle fills, then is empty: held on, it does not go to the next step.
        let filled = |s: &Sheet| s.lines.iter().filter(|l| l.2 == crate::barre::PINK).count();
        frame(&mut d, &g, 2.5, &none);
        press(&mut d, &g, 2.6, &none, true);
        assert_eq!(filled(&press(&mut d, &g, 2.8, &none, true).0), 20);
        assert!(press(&mut d, &g, 3.1, &none, true).1.unwrap().starts_with("trajet affiche"));
        for i in 1..=8 {
            let (sheet, line) = press(&mut d, &g, 3.1 + f64::from(i) * 0.3, &none, true);
            assert_eq!((filled(&sheet), line), (0, None));
        }
        assert!(frame(&mut d, &g, 5.6, &none).1.is_none() && !d.for_the_game());
        assert_eq!(mine(&mut d, 6.0), (None, true, false));
        assert!(!d.shown.as_ref().unwrap().1.playing);
        // Played, and held on: it does not go faster. Up, then held: it does.
        assert_eq!(hold(&mut d, &g, 7.0, &none).1.unwrap(), "lecture");
        assert!(press(&mut d, &g, 7.7, &none, true).1.is_none());
        assert_eq!(d.shown.as_ref().unwrap().1.speed(), 1.0);
        assert_eq!(hold(&mut d, &g, 8.5, &none).1.unwrap(), "vitesse x2.0");
        // The replay has the short press. Paused, the game has it again.
        frame(&mut d, &g, 8.6, &none);
        assert_eq!(mine(&mut d, 9.0), (Some("pause".to_owned()), false, false));
        assert_eq!(mine(&mut d, 9.5), (None, true, false));
        assert_eq!(hold(&mut d, &g, 10.2, &none).1.unwrap(), "lecture");
        // The T key is not the pad's: the game is given nothing.
        let mut d = Display::new(f.0.clone());
        for (now, main) in [(1.0, false), (1.1, true), (1.2, false)] {
            d.frame(&g, now, SCREEN, &mut Sheet::default(), &|| Input { main, pad: false, second: false, two: true, shown: Shown::Keys, away: false }, |f| f(&none));
        }
        assert!(!d.for_the_game());
        // One the game saw begin, before Y was kept from it: not given again.
        let step = |d: &mut Display, now: f64, main: bool, pad: bool, away: bool| {
            let input = Input { main, pad, second: false, two: true, shown: Shown::Pad, away };
            d.frame(&g, now, SCREEN, &mut Sheet::default(), &|| input, |f| f(&none))
        };
        step(&mut d, 1.3, true, false, false);
        step(&mut d, 1.4, true, true, false);
        step(&mut d, 1.5, false, true, false);
        assert!(!d.for_the_game());
        // Another window comes in front during a press: it is not over. Back with it still down: nothing.
        step(&mut d, 1.6, true, true, false);
        step(&mut d, 1.65, false, false, true);
        step(&mut d, 1.7, true, true, false);
        assert!(step(&mut d, 2.3, true, true, false).is_none() && d.shown.is_none());
        step(&mut d, 2.4, false, true, false);
        assert!(!d.for_the_game());
        // The map closes just after a press: it is not for the street.
        tap(&mut d, &g, 3.0, &none);
        g.open(false);
        frame(&mut d, &g, 3.1, &none);
        assert!(!d.for_the_game() && !d.map_open());
    }

    #[test]
    fn a_map_closed_with_the_track_opens_again_without_it() {
        let f = Folder::new("again", "trajet_animation = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        let mut d = Display::new(f.0.clone());
        frame(&mut d, &g, 1.0, &none);
        let (sheet, _) = hold(&mut d, &g, 1.5, &none);
        assert_eq!(sheet.words("PAUSE"), 5, "the option plays at once");
        d.french = true;
        assert_eq!(frame(&mut d, &g, 1.55, &none).0.words("ACCELERER"), 5);
        g.open(false);
        assert!(frame(&mut d, &g, 1.6, &none).1.unwrap().starts_with("carte fermee"));
        g.open(true);
        let (sheet, line) = frame(&mut d, &g, 1.8, &none);
        assert_eq!(line.unwrap(), "carte ouverte");
        assert!(track(&sheet, BLUE).is_empty() && sheet.rects.is_empty());
    }

    #[test]
    fn turned_off_in_the_settings_not_even_the_hint_is_drawn() {
        let f = Folder::new("hidden", "trajet_trace = 0\n", &[(0.0, 0), (100.0, 10_000)]);
        let mut d = Display::new(f.0.clone());
        let (sheet, line) = hold(&mut d, &game(), 1.0, &Tail::default());
        assert!(sheet.lines.is_empty() && sheet.texts.is_empty() && line.is_none());
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_trace = 1\n; plus long\n").unwrap();
        frame(&mut d, &game(), 3.5, &Tail::default());
        assert_eq!(track(&hold(&mut d, &game(), 4.0, &Tail::default()).0, BLUE).len(), 1);
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_trace = 0\n").unwrap();
        let (sheet, line) = frame(&mut d, &game(), 6.5, &Tail::default());
        assert!(sheet.lines.is_empty() && line.unwrap().starts_with("carte fermee"));
    }

    #[test]
    fn each_character_has_a_colour_and_one_can_be_shown_alone() {
        let f = Folder::new("two", "", &[]);
        let mut e = Encoder::default();
        let way = [(Who::Lucia, 0.0, BREAK), (Who::Lucia, 100.0, 0), (Who::Jason, 300.0, BREAK), (Who::Jason, 400.0, 0), (Who::Lucia, 100.0, BREAK), (Who::Lucia, 50.0, 0)];
        let bytes: Vec<u8> = way
            .iter()
            .enumerate()
            .flat_map(|(i, &(who, x, flags))| {
                e.encode(&Point { x, y: 0.0, z: Some(0.0), t: i as u64 * 1_000, mode: Mode::Foot, flags, who, vehicle: Default::default() })
            })
            .collect();
        TrackFile::new(f.0.join("Retrace.trk")).append(&bytes).unwrap();
        // Jason is played now, next to where Lucia was left.
        let mut tail = Tail::default();
        tail.push([50.0, 0.0, 0.0], 0, Who::Lucia, false);
        tail.push([50.0, 0.0, 0.0], 250, Who::Jason, false);
        tail.push([10.0, 0.0, 0.0], 500, Who::Unknown, false); // no answer this time
        assert_eq!((tail.0.len(), tail.played()), (3, Who::Jason));
        let (sheet, line) = hold(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("les deux personnages"));
        assert_eq!(track(&sheet, BLUE), [([1260.0, 600.0], [1360.0, 600.0]), ([1010.0, 600.0], [970.0, 600.0])]);
        assert_eq!(track(&sheet, PEACH), [([960.0, 600.0], [1060.0, 600.0]), ([1060.0, 600.0], [1010.0, 600.0])]);
        // Only the one being played: the same way, without the other's.
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_personnage_joue = 1\n").unwrap();
        let (alone, line) = hold(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("Jason seulement"));
        // The journal counts what is drawn: two points of the file and two recent ones, all Jason's.
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_personnage_joue = 1\ntrajet_periode = 1\n").unwrap();
        let (_, line) = hold(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.as_ref().unwrap().contains("1 dernieres heures : 4 points montres"), "{line:?}");
        assert!(track(&alone, PEACH).is_empty());
        assert_eq!(track(&alone, BLUE), track(&sheet, BLUE));
    }

    #[test]
    fn another_version_of_the_game_draws_nothing_and_says_so_once() {
        let f = Folder::new("version", "", &[(0.0, 0), (100.0, 1)]);
        let mut d = Display::new(f.0.clone());
        let g = Fake::default();
        assert!(frame(&mut d, &g, 1.0, &Tail::default()).1.unwrap().contains("version du jeu inconnue"));
        let (sheet, line) = frame(&mut d, &g, 2.0, &Tail::default());
        assert!(line.is_none() && sheet.lines.is_empty());
        // The game comes later: it is found then, not only at the first look.
        assert_eq!(d.game(), None);
        assert_eq!(frame(&mut d, &game(), 3.0, &Tail::default()).1.unwrap(), "carte ouverte");
        assert!(d.game().is_some());
    }

    #[test]
    fn the_track_is_the_one_beside_the_recorder() {
        let (old, new) = (Folder::new("ancien", "", &[(0.0, 0)]), Folder::new("nouveau", "", &[(0.0, 0), (100.0, 60_000)]));
        let mut d = Display::new(old.0.clone());
        assert!(d.recorded_in(&new.0));
        assert!(hold(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
    }

    #[test]
    fn each_story_shows_its_own_track() {
        let f = Folder::new("histoires", "trajet_periode = session\n", &[(0.0, 0), (100.0, 60_000)]);
        let mut e = Encoder::default();
        let mut way = |xs: &[f32]| -> Vec<u8> {
            xs.iter()
                .flat_map(|&x| e.encode(&Point { x, y: 0.0, z: Some(0.0), t: 0, mode: Mode::Foot, flags: 0, who: Who::Unknown, vehicle: Default::default() }))
                .collect()
        };
        let other = f.0.join(track_name(0x64));
        TrackFile::new(other.clone()).append(&way(&[10.0, 20.0, 30.0])).unwrap();
        let mut d = Display::new(f.0.clone());
        assert!(d.recorded_in(&f.0) && d.first_used() && !d.story(0));
        assert!(hold(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
        // Another save is loaded: what was on screen goes, the session of that story starts here.
        assert!(d.story(0x64) && d.shown.is_none() && !d.story(0x64));
        TrackFile::new(other).append(&way(&[40.0, 50.0])).unwrap();
        let line = hold(&mut d, &game(), 5.0, &Tail::default()).1.unwrap();
        assert!(line.starts_with("trajet affiche : 5 points") && line.contains("session en cours : 2 points"), "{line}");
        // A story without a file yet, then the first one again.
        assert!(d.story(7));
        let line = hold(&mut d, &game(), 10.0, &Tail::default()).1.unwrap();
        assert!(line.starts_with("trajet affiche : 0 points") && line.contains("Retrace-00000007.trk illisible"), "{line}");
        assert!(d.story(0));
        assert!(hold(&mut d, &game(), 15.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
        // A player whose first file is gone: the folder is still the right one.
        std::fs::remove_file(f.0.join(track_name(0))).unwrap();
        assert!(!d.first_used() && !d.recorded_in(&f.0));
        d.story(0x64);
        assert!(d.recorded_in(&f.0));
    }

    #[test]
    fn what_was_walked_in_the_other_story_is_forgotten() {
        let mut tail = Tail::default();
        for i in 0..8 {
            tail.push([i as f32 * 10.0, 0.0, 0.0], i * 250, Who::Jason, false);
        }
        tail.forget(1_000);
        assert_eq!(tail.after(None, None).iter().map(|p| p.x).collect::<Vec<_>>(), [40.0, 50.0, 60.0, 70.0]);
    }

    #[test]
    fn the_menu_may_write_its_settings_in_plugins_at_any_time() {
        let mods = Folder::new("deux/mods", "trajet_epaisseur = 0.5\ntrajet_personnage_joue = 1\n", &[(0.0, 0), (100.0, 60_000)]);
        let plugins = mods.0.with_file_name("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let mut d = Display::new(mods.0.clone());
        frame(&mut d, &game(), 1.0, &Tail::default());
        assert_eq!((d.settings.thick, d.settings.played_only), (0.5, true));
        // The first change in the menu creates the file: it counts, and the rest stays.
        std::fs::write(plugins.join(commun::SETTINGS_FILE), "trajet_epaisseur = 2\n").unwrap();
        frame(&mut d, &game(), 3.5, &Tail::default());
        assert_eq!((d.settings.thick, d.settings.played_only), (2.0, true));
        let _ = std::fs::remove_dir_all(&plugins);
    }

    #[test]
    fn the_recent_part_is_in_the_car_until_the_player_leaves_it() {
        let car = Vehicle { class: Some(5), model: 7 };
        let last = Point { x: 0.0, y: 0.0, z: Some(0.0), t: 5_000, mode: Mode::Car, flags: 0, who: Who::Lucia, vehicle: car };
        let mut tail = Tail::default();
        for (i, riding) in [true, true, true, false, false].into_iter().enumerate() {
            tail.push([i as f32 * 5.0, 0.0, 0.0], i as u64 * 250, Who::Lucia, riding);
        }
        let ways: Vec<(Mode, Vehicle)> = tail.after(Some(&last), Some(0)).iter().map(|p| (p.mode, p.vehicle)).collect();
        let foot = (Mode::Foot, Vehicle::default());
        assert_eq!(ways, [(Mode::Car, car), (Mode::Car, car), foot, foot]);
    }

    #[test]
    fn a_recorder_folder_without_a_track_is_not_taken() {
        let (mods, copy) = (Folder::new("mods", "", &[(0.0, 0), (100.0, 60_000)]), Folder::new("copie", "", &[(0.0, 0)]));
        std::fs::remove_file(copy.0.join(track_name(0))).unwrap();
        let mut d = Display::new(mods.0.clone());
        assert!(!d.recorded_in(&copy.0));
        assert!(hold(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
    }

    #[test]
    fn the_line_goes_on_to_the_player_and_a_jump_is_not_joined() {
        let mut tail = Tail::default();
        for (i, x) in [0.0, 0.5, 40.0, 100.0, 140.0, 180.0, 900.0, 940.0].into_iter().enumerate() {
            tail.push([x, 0.0, 0.0], i as u64 * 250, Who::Unknown, false);
        }
        assert_eq!(tail.0.len(), 7, "standing still adds nothing");
        let last = Point { x: 101.0, y: 0.0, z: None, t: 5_000, mode: Mode::Foot, flags: 0, who: Who::Unknown, vehicle: Default::default() };
        let more: Vec<(f32, u64, u8)> = tail.after(Some(&last), Some(750)).iter().map(|p| (p.x, p.t, p.flags)).collect();
        assert_eq!(more, [(140.0, 5_250, 0), (180.0, 5_500, 0), (900.0, 5_750, BREAK), (940.0, 6_000, 0)]);
        // The file ends far from here: the recent part stands on its own.
        let far = Point { x: -5000.0, ..last };
        assert_eq!(tail.after(Some(&far), Some(750))[0].flags, BREAK);
        assert_eq!(tail.after(Some(&far), Some(750)).len(), 7);
        assert!(Tail::default().after(Some(&last), Some(750)).is_empty());
        // Written before this launch: nothing recent is in the file.
        assert_eq!(tail.after(Some(&last), None).len(), 7);
        // There and back since the last writing: both ways are kept.
        let mut back = Tail::default();
        for (i, x) in [0.0, 100.0, 600.0, 1100.0, 600.0, 101.0, 50.0].into_iter().enumerate() {
            back.push([x, 0.0, 0.0], 30_000 + i as u64 * 4_000, Who::Unknown, false);
        }
        assert_eq!(back.after(Some(&last), Some(36_000)).len(), 5);
        // Back to life 60 m away, written at once: the way to the death is not drawn again.
        let mut respawn = Tail::default();
        for (i, x) in [0.0, 20.0, 40.0, 100.0, 110.0].into_iter().enumerate() {
            respawn.push([x, 0.0, 0.0], 10_000 + i as u64 * 250, Who::Unknown, false);
        }
        let arrival = Point { x: 99.0, flags: BREAK, ..last };
        let more: Vec<(f32, u8)> = respawn.after(Some(&arrival), Some(10_700)).iter().map(|p| (p.x, p.flags)).collect();
        assert_eq!(more, [(110.0, 0)]);
        // In through a door, and out by the same one: the inside is not drawn again.
        let mut door = Tail::default();
        for (i, x) in [90.0, 98.9, 150.0, 155.0, 152.0, 101.0, 112.0].into_iter().enumerate() {
            door.push([x, 0.0, 0.0], 10_000 + i as u64 * 1_000, Who::Unknown, false);
        }
        let more: Vec<f32> = door.after(Some(&arrival), Some(14_900)).iter().map(|p| p.x).collect();
        assert_eq!(more, [112.0]);
        let f = Folder::new("tail", "", &[(0.0, 0), (100.0, 10_000)]);
        let (sheet, line) = hold(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("2 points enregistres et 4 recents"));
        assert_eq!(track(&sheet, BLUE).last().unwrap().1, [1900.0, 600.0]);
    }
}
