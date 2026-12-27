//! Retrace: records where the player goes, to draw the way travelled on a map.
//!
//! The track goes to mods\Retrace.trk (see `track`), or to a file of its own
//! for each other story: the map says which one is played. A point is kept when the
//! path bends, not when time passes (see `recorder`), so a fast car or a
//! plane leaves a line as true as a walk.
//!
//! Settings in ReglagesMods.ini:
//! - trajet_actif: 1 records, 0 stops;
//! - trajet_tolerance_pied, trajet_tolerance_vehicule: how far the line may
//!   be from the real path, in metres;
//! - trajet_carte: 1 puts dots along the last part of the track on the game's
//!   own map (a trial: see README);
//! - trajet_carte_points, trajet_carte_espacement: how many dots, and how
//!   many metres apart.

pub mod crumbs;
pub mod recorder;
pub mod track;

use commun::histoire::{self, DECIDING, track_name};
use commun::reglages::Reglages;
use commun::{Arg, Entity, Script, call, call_bool, call_entity, call_float, call_int, call_vec3, log, player_ped};
use crumbs::Crumbs;
use recorder::{Recorder, Sample, Tolerance};
use std::collections::VecDeque;
use track::{Encoder, Mode, Point, TrackFile, Vehicle, Who};

// Ids from ViceHook's sdk/inc/natives.h, with its confidence for each.
const GET_ENTITY_COORDS: u64 = 0x6C660BB25792A0F9; // [corroborated]
const IS_ENTITY_DEAD: u64 = 0x18AFB44582A4E077; // [corroborated]
const IS_ENTITY_IN_AIR: u64 = 0xB68DFF497791C813; // [corroborated]
const GET_ENTITY_HEIGHT_ABOVE_GROUND: u64 = 0x5F709C16F2C4A451; // [verified-medium]
const GET_ENTITY_MODEL: u64 = 0x6DEF2C9A2589560C; // [corroborated]
const GET_VEHICLE_CLASS: u64 = 0xB9A1D69F41F0839E; // read in the game's code by the VISE project
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D157829F6B52FE; // [corroborated]
const IS_PED_ON_ANY_BIKE: u64 = 0x94C74948338D2A83; // [corroborated]
const IS_PED_SWIMMING: u64 = 0xED6A4B3D621CD89C; // [corroborated]
const IS_THIS_MODEL_A_BOAT: u64 = 0xA48BC4EA86630383; // [corroborated]
const IS_PLAYER_TELEPORT_ACTIVE: u64 = 0x787C014AF7A11514; // [corroborated]
const IS_PLAYER_SWITCH_IN_PROGRESS: u64 = 0xAD6886E212DF34E0; // [corroborated]
const GET_PLAYER_CHARACTER_HASH: u64 = 0x6BB683FC651CCE47; // answered Lucia in game on 21/12/2026
const BLIP_ADD_FOR_COORDS: u64 = 0x09692FFDAAB262AC; // [corroborated]
const SET_BLIP_COORDS: u64 = 0x1DC2B631B0098B0A; // [corroborated]
const REMOVE_BLIP: u64 = 0xB8555AB50D3C3625; // [corroborated]

/// The one blip style seen to draw on this build (a pink dot): the VISE
/// project's notes, docs/re-deep/blips-and-cash-1.0.2.1.md.
const BLIP_STYLE_OBJECTIVE: u64 = 0x1857A152;

/// The position is read this often, in ms.
const READ_EVERY: u64 = 50;
/// The way of moving is looked up this often, in ms.
const MODE_EVERY: u64 = 250;
/// The file is written this often, in ms, and at each break or death.
const WRITE_EVERY: u64 = 10_000;
/// The story being played is asked this often, in ms.
const ASK_EVERY: u64 = 250;
/// After a loading screen nothing is written for this long, in ms: the time
/// for the map to see that screen too.
const ARRIVAL: u64 = 500;
/// Nor while the map does not know which story it is, but for this long at most.
const DECIDED_WITHIN: u64 = 60_000;
/// The game stood still for this long, in ms: it was loading.
const STILL: u64 = 1_500;
/// A line in ViceHook.log this often, in ms.
const REPORT_EVERY: u64 = 60_000;
/// A vehicle off the ground and this high is flying, in metres.
const FLYING_ABOVE: f32 = 25.0;
/// The classes the game has, from 0, and those that tell the way of moving.
const CLASSES: i32 = 30;
const MOTORCYCLE: u8 = 8;
const BICYCLE: u8 = 13;
const BOAT: u8 = 14;
const HELICOPTER: u8 = 15;
const PLANE: u8 = 16;
/// Dots put on the map per frame at most.
const DOTS_PER_FRAME: usize = 4;
/// Points kept for another try when the file cannot be written: an hour of play.
const UNWRITTEN_MAX: usize = 4096 * track::POINT_LEN;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Config {
    actif: bool,
    tolerance: Tolerance,
    carte: bool,
    carte_points: usize,
    carte_espacement: f32,
}

impl Config {
    fn read(r: &Reglages) -> Self {
        let d = Tolerance::default();
        Self {
            actif: r.bool("trajet_actif", true),
            tolerance: Tolerance {
                foot: r.number("trajet_tolerance_pied", d.foot, 0.25, 10.0),
                vehicle: r.number("trajet_tolerance_vehicule", d.vehicle, 0.5, 20.0),
            },
            carte: r.bool("trajet_carte", false),
            carte_points: r.number("trajet_carte_points", 40.0, 5.0, 200.0) as usize,
            carte_espacement: r.number("trajet_carte_espacement", 75.0, 10.0, 500.0),
        }
    }
}

/// The dots on the game's map: the last `max` of them, the oldest moved to
/// the newest place.
struct MapDots {
    crumbs: Crumbs,
    waiting: VecDeque<[f32; 2]>,
    blips: Vec<u64>,
    next: usize,
    max: usize,
}

impl MapDots {
    fn new(cfg: &Config) -> Self {
        Self {
            crumbs: Crumbs::new(cfg.carte_espacement),
            waiting: VecDeque::new(),
            blips: Vec::new(),
            next: 0,
            max: cfg.carte_points,
        }
    }

    fn feed(&mut self, p: &Point) {
        self.waiting.extend(self.crumbs.feed(p));
        while self.waiting.len() > self.max {
            self.waiting.pop_front();
        }
    }

    /// Puts a few waiting dots on the map. `z` is the player's height: the
    /// track has none.
    fn place(&mut self, z: f32) {
        for _ in 0..DOTS_PER_FRAME {
            let Some([x, y]) = self.waiting.pop_front() else { return };
            let at = Arg::Vec3([x, y, z]);
            if self.blips.len() < self.max {
                let blip = call(BLIP_ADD_FOR_COORDS, &[Arg::Raw(BLIP_STYLE_OBJECTIVE), at])[0] & 0xFFFF_FFFF;
                if blip != 0 {
                    self.blips.push(blip);
                }
            } else {
                call(SET_BLIP_COORDS, &[Arg::Raw(self.blips[self.next]), at]);
                self.next = (self.next + 1) % self.max;
            }
        }
    }

    fn remove(&mut self) {
        for blip in self.blips.drain(..) {
            // The native takes the address of the handle, and zeroes it.
            let mut cell = blip;
            call(REMOVE_BLIP, &[Arg::Raw(&raw mut cell as u64)]);
        }
    }
}

struct Mod {
    reglages: Reglages,
    cfg: Config,
    recorder: Recorder,
    encoder: Encoder,
    /// The track of the story being played.
    file: Option<TrackFile>,
    story: u32,
    /// Asks which story it is.
    ask: fn() -> Option<u64>,
    /// Since when the points are kept back: they may be of another story.
    held: Option<u64>,
    next_ask: u64,
    /// The time of the tick before.
    ticked: u64,
    /// Points of the story before, which its file did not take yet.
    late: Option<(TrackFile, Vec<u8>)>,
    dots: Option<MapDots>,
    ped: Option<Entity>,
    dead: bool,
    mode: Mode,
    vehicle: Vehicle,
    /// None until the game was asked.
    who: Option<Who>,
    last: Option<Sample>,
    written: usize,
    /// Encoded points the file did not take yet.
    unwritten: Vec<u8>,
    next_read: u64,
    next_mode: u64,
    next_write: u64,
    next_report: u64,
    write_failed: bool,
}

fn who_is_played() -> Who {
    Who::from_hash(call(GET_PLAYER_CHARACTER_HASH, &[Arg::Int(0)])[0] as u32)
}

/// How the player moves, and what they ride.
fn mode_of(ped: Entity) -> (Mode, Vehicle) {
    let vehicle = call_entity(GET_VEHICLE_PED_IS_USING, &[Arg::Entity(ped), Arg::Bool(false)]);
    if !vehicle.valid() {
        let mode = if call_bool(IS_PED_SWIMMING, &[Arg::Entity(ped)]) { Mode::Swim } else { Mode::Foot };
        return (mode, Vehicle::default());
    }
    // All 64 bits: with half of them the game does not find the model.
    let model = call(GET_ENTITY_MODEL, &[Arg::Entity(vehicle)])[0];
    let class = call_int(GET_VEHICLE_CLASS, &[Arg::Entity(vehicle)]);
    // A native that failed returns zeros, and 0 is a class: the model tells.
    let class = (model != 0 && (0..CLASSES).contains(&class)).then_some(class as u8);
    let mode = match class {
        Some(BOAT) => Mode::Boat,
        Some(HELICOPTER | PLANE) => Mode::Air,
        Some(MOTORCYCLE | BICYCLE) => Mode::Bike,
        _ => mode_by_looks(ped, vehicle, model),
    };
    (mode, Vehicle { class, model })
}

/// For the classes that hold all sorts, as the police or the army.
fn mode_by_looks(ped: Entity, vehicle: Entity, model: u64) -> Mode {
    if call_bool(IS_THIS_MODEL_A_BOAT, &[Arg::Raw(model)]) {
        Mode::Boat
    } else if call_bool(IS_ENTITY_IN_AIR, &[Arg::Entity(vehicle)])
        && call_float(GET_ENTITY_HEIGHT_ABOVE_GROUND, &[Arg::Entity(vehicle), Arg::Bool(false)]) > FLYING_ABOVE
    {
        Mode::Air
    } else if call_bool(IS_PED_ON_ANY_BIKE, &[Arg::Entity(ped)]) {
        Mode::Bike
    } else {
        Mode::Car
    }
}

impl Script for Mod {
    fn tick(&mut self, now: u64) {
        if let Some(path) = commun::settings_path()
            && self.reglages.refresh(&path, now)
        {
            self.configure(Config::read(&self.reglages));
        }
        if now - std::mem::replace(&mut self.ticked, now) > STILL {
            self.recorder.cut();
            self.hold(now);
        }
        if now >= self.next_read {
            self.next_read = now + READ_EVERY;
            self.read(now);
        }
        if now >= self.next_ask {
            self.next_ask = now + ASK_EVERY;
            self.follow(now);
        }
        if let (Some(dots), Some(last)) = (&mut self.dots, self.last)
            && self.ped.is_some()
        {
            dots.place(last.z);
        }
        if now >= self.next_write && self.held.is_none() {
            self.next_write = now + WRITE_EVERY;
            self.write();
        }
        if now >= self.next_report {
            self.next_report = now + REPORT_EVERY;
            match self.last {
                _ if !self.cfg.actif => {}
                Some(s) => log(&format!(
                    "{} points ecrits depuis le lancement ; joueur en ({:.0}, {:.0}), mode {:?}, {:?}",
                    self.written, s.x, s.y, s.mode, s.who
                )),
                None => log("aucune position lue depuis le lancement"),
            }
        }
    }

    /// The dots off the map, and the track written up to where the player is.
    fn stop(&mut self) -> bool {
        if let Some(mut dots) = self.dots.take() {
            dots.remove();
        }
        // Held back, they may be of another story: not in this file.
        if self.held.is_none() {
            self.recorder.flush();
            self.write();
        }
        true
    }
}

impl Mod {
    fn new(file: Option<TrackFile>, ask: fn() -> Option<u64>) -> Self {
        let defaults = Reglages::default();
        Self {
            cfg: Config::read(&defaults),
            reglages: defaults,
            recorder: Recorder::default(),
            encoder: Encoder::default(),
            file,
            story: 0,
            ask,
            held: None,
            next_ask: 0,
            ticked: 0,
            late: None,
            dots: None,
            ped: None,
            dead: false,
            mode: Mode::Foot,
            vehicle: Vehicle::default(),
            who: None,
            last: None,
            written: 0,
            unwritten: Vec::new(),
            next_read: 0,
            next_mode: 0,
            next_write: WRITE_EVERY,
            next_report: REPORT_EVERY,
            write_failed: false,
        }
    }

    fn configure(&mut self, cfg: Config) {
        let dots_changed = (cfg.carte, cfg.carte_points, cfg.carte_espacement)
            != (self.cfg.carte, self.cfg.carte_points, self.cfg.carte_espacement);
        self.cfg = cfg;
        self.recorder.set_tolerance(cfg.tolerance);
        log(&format!(
            "reglages : actif {}, tolerance {} m a pied et {} m en vehicule, carte {}",
            cfg.actif, cfg.tolerance.foot, cfg.tolerance.vehicle, cfg.carte
        ));
        if !dots_changed {
            return;
        }
        if let Some(mut old) = self.dots.take() {
            old.remove();
        }
        if cfg.carte {
            // Start from what the file holds, so the dots are there at launch.
            self.write();
            let mut dots = MapDots::new(&cfg);
            let stored = self.file.as_ref().and_then(|f| std::fs::read(f.path()).ok());
            for p in stored.as_deref().and_then(track::decode).unwrap_or_default() {
                dots.feed(&p);
            }
            self.dots = Some(dots);
        }
    }

    /// What was recorded up to now is of the story played up to now; what
    /// comes next waits.
    fn hold(&mut self, now: u64) {
        if self.held.is_none() {
            self.write();
        }
        self.held = Some(now);
    }

    /// Follows the story being played, each in its own file.
    fn follow(&mut self, now: u64) {
        let Some(answer) = (self.ask)() else {
            // No map, or an older one: a single file, and nothing to wait for.
            self.held = None;
            return;
        };
        if self.ped.is_none() {
            return;
        }
        let waited = self.held.map(|since| now - since);
        if answer == DECIDING {
            match waited {
                None => self.hold(now),
                Some(waited) if waited >= DECIDED_WITHIN => self.held = None,
                Some(_) => {}
            }
            return;
        }
        if waited.is_some_and(|waited| waited < ARRIVAL) {
            return;
        }
        let story = answer as u32;
        if story != self.story {
            if waited.is_none() {
                self.recorder.flush();
                self.write();
            }
            self.change_story(story);
        }
        if self.held.take().is_some() {
            self.next_write = now;
        }
    }

    fn change_story(&mut self, story: u32) {
        self.story = story;
        self.write_failed = false;
        // The first point there is not linked to the last one here.
        self.encoder.lose();
        if let Some(file) = &mut self.file {
            let next = TrackFile::new(file.path().with_file_name(track_name(story)));
            let before = std::mem::replace(file, next);
            if !self.unwritten.is_empty() {
                self.late = Some((before, std::mem::take(&mut self.unwritten)));
            }
        }
        if let Some(mut old) = self.dots.take() {
            old.remove();
            self.dots = Some(MapDots::new(&self.cfg));
        }
        log(&format!("histoire {story:08x}, trajet {}", track_name(story)));
    }

    /// Reads where the player is and gives it to the recorder.
    fn read(&mut self, now: u64) {
        let ped = player_ped();
        let moving_by_itself = ped.is_none()
            || ped != self.ped
            || call_bool(IS_PLAYER_TELEPORT_ACTIVE, &[])
            || call_bool(IS_PLAYER_SWITCH_IN_PROGRESS, &[]);
        if ped != self.ped {
            self.who = None;
        }
        self.ped = ped;
        let Some(ped) = ped.filter(|_| self.cfg.actif && !moving_by_itself) else {
            // A loading screen, another character, a teleport: not a way travelled.
            self.recorder.cut();
            self.dead = false;
            if self.ped.is_none() {
                self.hold(now);
            }
            return;
        };
        let [x, y, z] = call_vec3(GET_ENTITY_COORDS, &[Arg::Entity(ped), Arg::Bool(true)]);
        // A native that failed returns zeros.
        if !(x.is_finite() && y.is_finite() && z.is_finite()) || (x, y, z) == (0.0, 0.0, 0.0) {
            return;
        }
        if now >= self.next_mode {
            self.next_mode = now + MODE_EVERY;
            let before = self.vehicle;
            (self.mode, self.vehicle) = mode_of(ped);
            if self.vehicle != before && self.vehicle != Vehicle::default() {
                let class = self.vehicle.class.map_or("inconnue".to_owned(), |c| c.to_string());
                log(&format!("vehicule : classe {class}, modele {:#018X}, mode {:?}", self.vehicle.model, self.mode));
            }
        }
        let who = match who_is_played() {
            // No answer this time: it is still the same ped.
            Who::Unknown => self.who.unwrap_or_default(),
            known => known,
        };
        if self.who.replace(who) != Some(who) {
            log(&format!("personnage joue : {who:?}"));
        }
        let sample = Sample { x, y, z, t: now, mode: self.mode, who, vehicle: self.vehicle };
        self.last = Some(sample);
        let dead = call_bool(IS_ENTITY_DEAD, &[Arg::Entity(ped)]);
        if dead && !self.dead {
            self.recorder.death(sample);
        } else if !dead {
            self.recorder.push(sample);
        }
        self.dead = dead;
        if self.recorder.marked() {
            // At once: the map would join the two sides of a break it does not know.
            self.next_write = now;
        }
    }

    /// Writes the points kept since the last time, and those a failed
    /// write left.
    fn write(&mut self) {
        if self.late.as_mut().is_some_and(|(file, points)| file.append(points).is_ok()) {
            self.late = None;
        }
        for p in self.recorder.take() {
            if self.unwritten.len() >= UNWRITTEN_MAX {
                // Too many to keep: the track will show a break here.
                self.unwritten.clear();
                self.encoder.lose();
            }
            self.unwritten.extend_from_slice(&self.encoder.encode(&p));
            if let Some(dots) = &mut self.dots {
                dots.feed(&p);
            }
        }
        let Some(file) = &mut self.file else {
            self.unwritten.clear();
            return;
        };
        if self.unwritten.is_empty() {
            return;
        }
        match file.append(&self.unwritten) {
            Ok(()) => {
                self.written += self.unwritten.len() / track::POINT_LEN;
                self.unwritten.clear();
                self.write_failed = false;
            }
            // Once per failure, not every 10 seconds.
            Err(e) if !self.write_failed => {
                self.write_failed = true;
                log(&format!("ecriture de {} impossible, nouvel essai dans 10 s : {e}", track_name(self.story)));
            }
            Err(_) => {}
        }
    }
}

extern "C" fn script_main() {
    commun::run(|| {
        log(concat!("version ", env!("CARGO_PKG_VERSION"), " demarree"));
        Mod::new(commun::folder().map(|dir| TrackFile::new(dir.join(track_name(0)))), histoire::ask)
    });
}

commun::plugin!("Retrace", script_main);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_record_without_touching_the_map() {
        let cfg = Config::read(&Reglages::default());
        assert!(cfg.actif && !cfg.carte);
        assert_eq!(cfg.tolerance, Tolerance { foot: 1.0, vehicle: 2.5 });
        assert_eq!((cfg.carte_points, cfg.carte_espacement), (40, 75.0));
    }

    #[test]
    fn settings_are_read_and_bad_values_keep_the_default() {
        let r = Reglages::from_text(
            "trajet_actif = 0\ntrajet_tolerance_pied = 0,5\ntrajet_tolerance_vehicule = 99\ntrajet_carte = 1\ntrajet_carte_points = 12\n",
        );
        let cfg = Config::read(&r);
        assert!(!cfg.actif && cfg.carte);
        assert_eq!(cfg.tolerance, Tolerance { foot: 0.5, vehicle: 2.5 });
        assert_eq!(cfg.carte_points, 12);
    }

    #[test]
    fn stopping_after_an_error_writes_the_track_up_to_the_player() {
        let dir = std::env::temp_dir().join(format!("retrace-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(track_name(0));
        let _ = std::fs::remove_file(&path);
        let mut state = Mod::new(Some(TrackFile::new(path.clone())), || None);
        for i in 0..40 {
            state.recorder.push(Sample { x: i as f32 * 2.0, y: 5.0, z: 0.0, t: i * 50, mode: Mode::Car, who: Who::Jason, vehicle: Vehicle::default() });
        }
        assert!(state.stop());
        let points = track::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(points.iter().map(|p| p.x).collect::<Vec<_>>(), [0.0, 78.0]);
        assert_eq!(state.written, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    thread_local! {
        /// What the map answers.
        static ANSWER: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    }

    /// A recorder in a folder of its own, driven from 0 to 78 m, then on.
    struct Drive {
        dir: std::path::PathBuf,
        state: Mod,
        now: u64,
        x: f32,
    }

    impl Drive {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("retrace-histoires-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let state = Mod::new(Some(TrackFile::new(dir.join(track_name(0)))), || ANSWER.get());
            Self { dir, state, now: 1_000, x: 0.0 }
        }

        /// The end of a tick, without the game.
        fn tick(&mut self) {
            self.now += 50;
            if self.now >= self.state.next_ask {
                self.state.next_ask = self.now + ASK_EVERY;
                self.state.follow(self.now);
            }
            if self.now >= self.state.next_write && self.state.held.is_none() {
                self.state.next_write = self.now + WRITE_EVERY;
                self.state.write();
            }
        }

        fn screen(&mut self) {
            self.state.ped = None;
            self.state.recorder.cut();
            for _ in 0..40 {
                self.state.hold(self.now);
                self.tick();
            }
        }

        /// Drives for this long, 40 m/s, from `x`.
        fn drive(&mut self, x: f32, ms: u64) {
            self.state.ped = Some(Entity(1, 1));
            self.x = x;
            for _ in 0..ms / 50 {
                self.x += 2.0;
                self.state.recorder.push(Sample { x: self.x, y: 0.0, z: 0.0, t: self.now, mode: Mode::Car, who: Who::Jason, vehicle: Vehicle::default() });
                if self.state.recorder.marked() {
                    self.state.next_write = self.now;
                }
                self.tick();
            }
        }

        fn track(&self, story: u32) -> Vec<(f32, u8)> {
            let bytes = std::fs::read(self.dir.join(track_name(story))).unwrap_or_default();
            track::decode(&bytes).unwrap_or_default().iter().map(|p| (p.x, p.flags)).collect()
        }
    }

    impl Drop for Drive {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn each_story_goes_to_its_own_file_with_nothing_of_the_other() {
        ANSWER.set(Some(0));
        let mut d = Drive::new("deux");
        d.drive(0.0, 3_000);
        // New Game: the map takes 15 seconds to be sure.
        ANSWER.set(Some(DECIDING));
        d.screen();
        let old = d.track(0);
        assert_eq!((old[0], old.last().unwrap().0), ((2.0, track::BREAK), 120.0), "written up to the screen");
        d.drive(5_000.0, 15_000);
        assert!(d.track(0) == old && d.track(0x64).is_empty());
        ANSWER.set(Some(0x64));
        d.drive(d.x, 12_000);
        let new = d.track(0x64);
        assert_eq!(new[0], (5_002.0, track::BREAK), "from its first step");
        assert!(new.iter().all(|p| p.0 > 5_000.0) && new.last().unwrap().0 > 5_600.0);
        // Back to the first one, 3 m from where it was left: still not linked to it by mistake.
        ANSWER.set(Some(DECIDING));
        d.screen();
        let new = d.track(0x64);
        ANSWER.set(Some(0));
        d.drive(new.last().unwrap().0, 12_000);
        assert_eq!(d.track(0x64), new);
        assert_eq!(d.track(0)[..old.len()], old);
        assert_eq!(d.track(0)[old.len()].1, track::BREAK);
    }

    #[test]
    fn the_same_story_after_a_loading_screen_is_written_almost_at_once() {
        ANSWER.set(Some(0));
        let mut d = Drive::new("meme");
        d.drive(0.0, 1_000);
        d.screen();
        let before = d.track(0).len();
        d.drive(900.0, 400);
        assert_eq!(d.track(0).len(), before, "the map may not have seen the screen yet");
        d.drive(d.x, 500);
        assert_eq!(d.track(0)[before], (902.0, track::BREAK));
    }

    #[test]
    fn a_new_story_taken_back_goes_on_in_the_file_before() {
        ANSWER.set(Some(0));
        let mut d = Drive::new("retour");
        d.drive(0.0, 1_000);
        ANSWER.set(Some(0x64));
        d.screen();
        d.drive(500.0, 3_000);
        ANSWER.set(Some(0));
        d.drive(d.x, 11_000);
        assert!(d.track(0x64).iter().all(|p| (500.0..=630.0).contains(&p.0)), "{:?}", d.track(0x64));
        assert!(d.track(0).last().unwrap().0 > 640.0);
    }

    #[test]
    fn without_a_map_that_knows_all_goes_to_one_file_as_before() {
        ANSWER.set(None);
        let mut d = Drive::new("seul");
        d.drive(0.0, 1_000);
        d.screen();
        d.drive(900.0, 300);
        assert!(d.track(0).contains(&(902.0, track::BREAK)));
        assert_eq!(std::fs::read_dir(&d.dir).unwrap().count(), 1);
    }

    #[test]
    fn points_a_file_did_not_take_reach_it_after_the_story_changed() {
        ANSWER.set(Some(0));
        let mut d = Drive::new("retard");
        d.drive(0.0, 1_000);
        let kept = d.track(0);
        // Another program has it open.
        let path = d.dir.join(track_name(0));
        let busy = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 1).open(&path).unwrap();
        d.drive(d.x, 2_000);
        d.screen();
        ANSWER.set(Some(0x64));
        d.drive(900.0, 1_000);
        assert_eq!((d.track(0), d.track(0x64)[0]), (kept.clone(), (902.0, track::BREAK)));
        drop(busy);
        d.drive(d.x, 11_000);
        assert_eq!(d.track(0)[..kept.len()], kept);
        assert_eq!(d.track(0).last(), Some(&(120.0, 0)));
    }

    #[test]
    fn an_error_while_the_story_is_not_known_mixes_nothing() {
        ANSWER.set(Some(0));
        let mut d = Drive::new("erreur");
        d.drive(0.0, 1_000);
        ANSWER.set(Some(DECIDING));
        d.screen();
        let old = d.track(0);
        d.drive(5_000.0, 5_000);
        assert!(d.state.stop());
        assert_eq!(d.track(0), old);
    }

    #[test]
    fn a_map_that_never_decides_loses_nothing() {
        ANSWER.set(Some(DECIDING));
        let mut d = Drive::new("jamais");
        d.screen();
        d.drive(0.0, 59_000);
        assert!(d.track(0).is_empty());
        d.drive(d.x, 3_000);
        assert_eq!(d.track(0)[0], (2.0, track::BREAK));
        assert!(d.track(0).last().unwrap().0 > 2_000.0);
    }

    #[test]
    fn the_map_keeps_only_the_last_dots_waiting() {
        let mut dots = MapDots::new(&Config { carte_points: 5, carte_espacement: 10.0, ..Config::read(&Reglages::default()) });
        dots.feed(&Point { x: 0.0, y: 0.0, z: None, t: 0, mode: Mode::Car, flags: track::BREAK, who: Who::Jason, vehicle: Vehicle::default() });
        dots.feed(&Point { x: 200.0, y: 0.0, z: None, t: 0, mode: Mode::Car, flags: 0, who: Who::Jason, vehicle: Vehicle::default() });
        assert_eq!(dots.waiting.len(), 5);
        assert_eq!(dots.waiting.back(), Some(&[200.0, 0.0]));
    }
}
