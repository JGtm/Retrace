//! What happens on the map from one frame to the next: the track is read when
//! the player asks for it, then drawn and replayed. A map opens without it.

use crate::barre::{self, Shown};
use crate::cadrage::{self, Delay, Map, Memory, Size};
use crate::dessin::{Canvas, STEP, Scene, next_step};
use crate::lecteur::{Button, Player, Press};
use crate::lecture::{Replay, Spot, dist, spots};
use crate::track::{self, BREAK, Mode, Point, Vehicle, Who};
use commun::reglages::Reglages;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// An open map whose view could not be read for this long, in seconds, counts
/// as closed. Less does not hide the track.
const CLOSED_AFTER: f64 = 1.0;
/// While the game is not found in memory, it is looked for this often, in seconds.
const LOOK_EVERY: f64 = 1.0;
const TRACK_FILE: &str = "Retrace.trk";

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
            let age = if l.flags & BREAK != 0 { TAIL_LATE } else { TAIL_WRITTEN };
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
    /// X or G.
    pub second: bool,
    /// The second one can be used. If not, the first does without it.
    pub two: bool,
    pub shown: Shown,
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
    track_file: PathBuf,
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
        Self {
            files: [mods.with_file_name("plugins"), mods.clone()].map(|dir| (dir.join(commun::SETTINGS_FILE), Reglages::default())),
            settings: Settings::read(&Reglages::default()),
            track_file: mods.join(TRACK_FILE),
            size: Size::default(),
            delay: Delay::default(),
            game: None,
            next_look: None,
            seen: None,
            button: Button::default(),
            second: Button::default(),
            moving: false,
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
        let press = self.button.update(down, now);
        // The second one is the game's own, but for the time of the replay.
        let playing = self.shown.as_ref().is_some_and(|(_, player)| player.playing);
        let second = if playing {
            self.second.update(input.second, now)
        } else {
            self.second = Button::default();
            Press::None
        };
        match (&mut self.shown, press) {
            (None, Press::Short) => line = Some(self.show(settings, now, view.centre[2], tail)),
            // Held during the replay: faster, and it stays so. Held while it stands still: hidden.
            (Some(_), Press::Long) if !self.moving => {
                self.shown = None;
                line = Some("trajet masque".to_owned());
            }
            (Some((_, player)), _) => {
                if !down && !input.second {
                    player.let_go(now);
                }
                let changed = player.playing && (press == Press::Long || second == Press::Long && !down);
                if changed {
                    player.change(press == Press::Long, !input.two, now);
                }
                player.advance(dt);
                if press != Press::None && self.moving && !player.playing {
                    // Its end came first: nothing left to pause or to speed up.
                } else if press == Press::Short && player.done {
                    self.shown = None;
                    line = Some("trajet masque".to_owned());
                } else if press == Press::Short {
                    player.play_or_pause();
                    line = Some(if player.playing { "lecture" } else { "pause" }.to_owned());
                } else if changed {
                    line = Some(format!("vitesse x{:.1}", player.speed()));
                }
            }
            _ => {}
        }
        if !down {
            self.moving = self.shown.as_ref().is_some_and(|(_, player)| player.playing);
        }
        let view = self.delay.view(now)?;
        let words = if self.french { &barre::FRENCH } else { &barre::ENGLISH };
        let Some((spots, player)) = &self.shown else {
            barre::hint(canvas, screen, input.shown, words);
            return line;
        };
        let mut scene = Scene { view, screen, step: self.step, edged: self.edged, thick: settings.thick, canvas };
        let shapes = scene.replay(spots, &player.replay, player.at);
        self.edged = scene.edged;
        // A press the end of the replay came during does nothing more.
        let main = if self.moving && !player.playing { 0.0 } else { self.button.held(now) };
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
        let file = folder.join(TRACK_FILE);
        let there = file.is_file();
        if there {
            self.track_file = file;
        }
        there
    }

    /// Whether the track is on the map.
    pub fn track_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// Whether a press of the second button is for the replay, not for the game.
    pub fn keeps_second(&self) -> bool {
        self.shown.as_ref().is_some_and(|(_, player)| player.playing)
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
        // Where the other one took over there is a break already. What has no
        // name stays: it may be this one's.
        let alone = settings.played_only && played != Who::Unknown;
        if alone {
            points.retain(|p| p.who == played || p.who == Who::Unknown);
        }
        let spots = spots(&points, height);
        let replay = Replay::new(&spots, settings.speed);
        let line = format!(
            "trajet affiche : {written} points enregistres et {recent} recents, {}, lecture de {:.1} s, vitesse x{:.1}, {} sauts{}",
            if alone { format!("{played:?} seulement") } else { "les deux personnages".to_owned() },
            replay.length(),
            replay.speed,
            replay.jumps(),
            stored.err().map(|e| format!(", Retrace.trk illisible : {e}")).unwrap_or_default()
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
        let line = d.frame(g, now, SCREEN, &mut sheet, &|| Input { main: down, second: false, two: true, shown: Shown::Pad }, |f| f(tail));
        (sheet, line)
    }

    /// One frame with the second button.
    fn second(d: &mut Display, g: &Fake, now: f64, down: bool) -> Option<String> {
        let input = Input { main: false, second: down, two: true, shown: Shown::Pad };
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

    /// The segments of the track.
    fn track(sheet: &Sheet, colour: crate::dessin::Colour) -> Vec<([f32; 2], [f32; 2])> {
        sheet.of(colour).into_iter().filter(|l| l.0[1] == 600.0).collect()
    }

    #[test]
    fn the_options_are_read_and_nothing_plays_by_itself_by_default() {
        let on = Settings { line: true, animation: false, speed: None, recording: true, played_only: false, thick: 1.0 };
        assert_eq!(Settings::read(&Reglages::default()), on);
        let r = Reglages::from_text("trajet_trace = 0\ntrajet_animation = 1\ntrajet_vitesse = 20\ntrajet_actif = 0\ntrajet_personnage_joue = 1\ntrajet_epaisseur = 1,5\n");
        let other = Settings { line: false, animation: true, speed: Some(20.0), recording: false, played_only: true, thick: 1.5 };
        assert_eq!(Settings::read(&r), other);
        for wrong in ["0.1", "5", "large"] {
            assert_eq!(Settings::read(&Reglages::from_text(&format!("trajet_epaisseur = {wrong}"))).thick, 1.0);
        }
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
        let (sheet, line) = tap(&mut d, &g, 100.0, &none);
        assert!(line.unwrap().contains("3 points enregistres et 0 recents, les deux personnages, lecture de 20.0 s, vitesse x1.0, 0 sauts"));
        assert_eq!((track(&sheet, BLUE).len(), sheet.words("PLAY")), (2, 5));
        assert_eq!(track(&frame(&mut d, &g, 100.8, &none).0, BLUE).len(), 2);
        // Played from the start; the view is missing for one frame.
        assert_eq!(tap(&mut d, &g, 101.0, &none).1.unwrap(), "lecture");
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
        assert_eq!(tap(&mut d, &g, 107.5, &none).1.unwrap(), "lecture");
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
        // Y held while it stands still: hidden, once.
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
        assert!(second(&mut d, &g, 1.1, true).is_none() && !d.keeps_second() && !d.track_shown());
        tap(&mut d, &g, 1.5, &none);
        assert!(d.track_shown() && !d.keeps_second());
        // Down since before the replay: it does nothing here until it is up.
        second(&mut d, &g, 1.6, true);
        assert!(!d.keeps_second());
        assert_eq!(tap(&mut d, &g, 2.0, &none).1.unwrap(), "lecture");
        assert!(d.keeps_second());
        // Held when the end comes: nothing more happens.
        for i in 0..18 {
            frame(&mut d, &g, 2.5 + f64::from(i) * 0.5, &none);
        }
        second(&mut d, &g, 11.8, true);
        assert!(second(&mut d, &g, 12.05, true).is_none());
        assert!(d.shown.as_ref().is_some_and(|(_, p)| !p.playing) && !d.keeps_second());
        assert!(second(&mut d, &g, 12.6, true).is_none());
        assert!(second(&mut d, &g, 12.7, false).is_none());
        assert!(d.shown.as_ref().is_some_and(|(_, p)| p.whole()));
        // The map closes during a replay: the game has it back.
        tap(&mut d, &g, 13.0, &none);
        tap(&mut d, &g, 13.5, &none);
        assert_eq!(tap(&mut d, &g, 14.0, &none).1.unwrap(), "lecture");
        g.open(false);
        frame(&mut d, &g, 14.1, &none);
        assert!(!d.keeps_second());
    }

    #[test]
    fn a_press_during_which_the_replay_ends_neither_hides_the_track_nor_starts_it_again() {
        let f = Folder::new("end", "trajet_vitesse = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        for held in [0.2, 0.6] {
            let mut d = Display::new(f.0.clone());
            frame(&mut d, &g, 2.5, &none);
            tap(&mut d, &g, 2.7, &none);
            assert_eq!(tap(&mut d, &g, 3.0, &none).1.unwrap(), "lecture");
            for i in 1..=19 {
                frame(&mut d, &g, 3.0 + f64::from(i) * 0.5, &none);
            }
            frame(&mut d, &g, 12.8, &none);
            press(&mut d, &g, 12.9, &none, true);
            for t in [13.05, 12.9 + held] {
                assert!(press(&mut d, &g, t, &none, true).1.is_none());
            }
            assert!(frame(&mut d, &g, 13.6, &none).1.is_none());
            assert!(d.shown.as_ref().is_some_and(|(_, p)| p.whole() && !p.playing), "held {held} s");
            // Read to the end: the next press hides it, and the one after shows it, not played yet.
            assert_eq!(tap(&mut d, &g, 14.0, &none).1.unwrap(), "trajet masque");
            assert!(d.shown.is_none());
            assert!(tap(&mut d, &g, 14.5, &none).1.unwrap().starts_with("trajet affiche"));
            assert_eq!(tap(&mut d, &g, 15.0, &none).1.unwrap(), "lecture");
        }
    }

    #[test]
    fn a_map_closed_with_the_track_opens_again_without_it() {
        let f = Folder::new("again", "trajet_animation = 1\n", &[(0.0, 0), (100.0, 10_000)]);
        let (g, none) = (game(), Tail::default());
        let mut d = Display::new(f.0.clone());
        frame(&mut d, &g, 1.0, &none);
        let (sheet, _) = tap(&mut d, &g, 1.5, &none);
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
        let (sheet, line) = tap(&mut d, &game(), 1.0, &Tail::default());
        assert!(sheet.lines.is_empty() && sheet.texts.is_empty() && line.is_none());
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_trace = 1\n; plus long\n").unwrap();
        frame(&mut d, &game(), 3.5, &Tail::default());
        assert_eq!(track(&tap(&mut d, &game(), 4.0, &Tail::default()).0, BLUE).len(), 1);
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
        let (sheet, line) = tap(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("les deux personnages"));
        assert_eq!(track(&sheet, BLUE), [([1260.0, 600.0], [1360.0, 600.0]), ([1010.0, 600.0], [970.0, 600.0])]);
        assert_eq!(track(&sheet, PEACH), [([960.0, 600.0], [1060.0, 600.0]), ([1060.0, 600.0], [1010.0, 600.0])]);
        // Only the one being played: the same way, without the other's.
        std::fs::write(f.0.join("ReglagesMods.ini"), "trajet_personnage_joue = 1\n").unwrap();
        let (alone, line) = tap(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("Jason seulement"));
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
        assert!(tap(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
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
        std::fs::remove_file(copy.0.join(TRACK_FILE)).unwrap();
        let mut d = Display::new(mods.0.clone());
        assert!(!d.recorded_in(&copy.0));
        assert!(tap(&mut d, &game(), 1.0, &Tail::default()).1.unwrap().starts_with("trajet affiche : 2 points"));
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
        let (sheet, line) = tap(&mut Display::new(f.0.clone()), &game(), 1.0, &tail);
        assert!(line.unwrap().contains("2 points enregistres et 4 recents"));
        assert_eq!(track(&sheet, BLUE).last().unwrap().1, [1900.0, 600.0]);
    }
}
