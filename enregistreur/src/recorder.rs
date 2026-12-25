//! Chooses which positions of the player become points of the track.
//!
//! A point is kept when the path bends, not when time passes: the straight
//! line between two points never leaves the positions seen in between by
//! more than a tolerance. A straight road at any speed gives few points, a
//! hairpin gives many, and no corner is cut. Distances count the altitude:
//! a climb or a dive is followed like a bend.

use crate::track::{BREAK, DEATH, Mode, Point, Vehicle, Who};

/// One reading of the player's position, altitude included: the map in 3D
/// places a point by its altitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Milliseconds since the session started.
    pub t: u64,
    pub mode: Mode,
    pub who: Who,
    pub vehicle: Vehicle,
}

/// How far, in metres, the drawn line may be from where the player went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    pub foot: f32,
    pub vehicle: f32,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self { foot: 1.0, vehicle: 2.5 }
    }
}

impl Tolerance {
    fn of(self, mode: Mode) -> f32 {
        if mode.on_foot() { self.foot } else { self.vehicle }
    }
}

/// A move shorter than this is not a move: a ped standing still shifts a little.
pub const MIN_STEP: f32 = 0.25;
/// A point at least this often along a straight line, in metres.
pub const MAX_SEGMENT: f32 = 250.0;
/// Readings looked at for one segment at most.
const MAX_WINDOW: usize = 512;
/// Standing still this long ends the segment, so the wait shows in the times.
const IDLE_MS: u64 = 3000;
/// A move longer than this (metres) and faster than this (metres per second)
/// is a teleport. On foot, doors and scenes move the player a short way; the
/// fastest there is a free fall. No vehicle of the game goes 900 km/h.
const JUMP_ON_FOOT: (f32, f32) = (15.0, 100.0);
const JUMP_IN_VEHICLE: (f32, f32) = (50.0, 250.0);
/// The game stands still while it loads, and the player with it: a longer
/// time between two readings, in ms, does not make a long move believable.
const READ_GAP_MAX: u64 = 250;
/// After a cut, a player found this close to the last point has not jumped.
const RESUME_RADIUS: f32 = 5.0;

#[derive(Default)]
pub struct Recorder {
    tolerance: Tolerance,
    /// The last point kept.
    anchor: Option<Sample>,
    /// The readings since the anchor. All have the same mode and vehicle.
    window: Vec<Sample>,
    /// The next reading starts a new stretch (see `cut`).
    cut: bool,
    /// Time of the reading before, kept or not.
    read_at: u64,
    out: Vec<Point>,
}

impl Recorder {
    pub fn set_tolerance(&mut self, tolerance: Tolerance) {
        self.tolerance = tolerance;
    }

    /// Takes a reading of the player's position.
    pub fn push(&mut self, s: Sample) {
        let since_read = s.t.saturating_sub(self.read_at).min(READ_GAP_MAX);
        self.read_at = s.t;
        let Some(anchor) = self.anchor else {
            self.emit(s, BREAK);
            return;
        };
        if s.who != anchor.who {
            // The other character, even standing next to this one: another way.
            self.flush();
            self.cut = false;
            self.emit(s, BREAK);
            return;
        }
        if self.cut {
            self.cut = false;
            let near = dist(anchor, s) <= RESUME_RADIUS;
            self.emit(s, if near { 0 } else { BREAK });
            return;
        }
        let last = *self.window.last().unwrap_or(&anchor);
        let moved = dist(last, s);
        let waited = s.t.saturating_sub(last.t);
        // Since the reading before, not since the last one kept: time spent
        // standing still does not make a jump believable.
        let on_foot = last.mode.on_foot() || s.mode.on_foot();
        let (least, speed) = if on_foot { JUMP_ON_FOOT } else { JUMP_IN_VEHICLE };
        if moved > least && moved > speed * since_read as f32 / 1000.0 {
            self.flush();
            self.emit(s, BREAK);
            return;
        }
        if (s.mode, s.vehicle) != (last.mode, last.vehicle) {
            // The stretch in the old mode, or the old car, ends where the player last was.
            self.flush();
        }
        if moved < MIN_STEP {
            if waited >= IDLE_MS {
                self.flush();
            }
            return;
        }
        if waited >= IDLE_MS {
            // The player waited at the last place: a second point there says until when.
            self.flush();
            if let Some(place) = self.anchor {
                self.emit(Sample { t: s.t, ..place }, 0);
            }
        }
        self.window.push(s);
        self.shrink();
    }

    /// Ends the stretch: the next reading is not linked to it, unless the
    /// player is still at the same place. For a loading screen, a teleport,
    /// a change of character.
    pub fn cut(&mut self) {
        self.flush();
        self.cut = self.anchor.is_some();
    }

    /// The player died at `s`: the track ends there, with the mark.
    pub fn death(&mut self, s: Sample) {
        self.push(s);
        self.flush();
        match self.out.last_mut() {
            Some(p) if (p.x, p.y) == (s.x, s.y) => p.flags |= DEATH,
            _ => self.emit(s, DEATH),
        }
        self.cut = true;
    }

    /// Keeps the last reading as a point, so the track ends where the player is.
    pub fn flush(&mut self) {
        if let Some(last) = self.window.pop() {
            self.window.clear();
            self.emit(last, 0);
        }
    }

    /// A break or a death was kept since the last call of `take`.
    pub fn marked(&self) -> bool {
        self.out.iter().any(|p| p.flags != 0)
    }

    /// The points kept since the last call.
    pub fn take(&mut self) -> Vec<Point> {
        std::mem::take(&mut self.out)
    }

    fn emit(&mut self, s: Sample, flags: u8) {
        self.out.push(Point { x: s.x, y: s.y, z: Some(s.z), t: s.t, mode: s.mode, flags, who: s.who, vehicle: s.vehicle });
        self.anchor = Some(s);
    }

    /// Keeps points until one straight line from the anchor to the last
    /// reading is close enough to every reading in between.
    fn shrink(&mut self) {
        while let (Some(anchor), Some(&end)) = (self.anchor, self.window.last()) {
            let between = &self.window[..self.window.len() - 1];
            let tolerance = self.tolerance.of(end.mode);
            let fits = self.window.len() <= MAX_WINDOW
                && dist(anchor, end) <= MAX_SEGMENT
                && between.iter().all(|&p| dist_to_segment(p, anchor, end) <= tolerance);
            if fits {
                break;
            }
            match between.last().copied() {
                // The line to the reading before did fit: it becomes a point.
                Some(before) => {
                    self.window.clear();
                    self.window.push(end);
                    self.emit(before, 0);
                }
                None => {
                    self.window.clear();
                    self.emit(end, 0);
                }
            }
        }
    }
}

fn dist(a: Sample, b: Sample) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// Distance from `p` to the segment from `a` to `b`, altitude included.
pub fn dist_to_segment(p: Sample, a: Sample, b: Sample) -> f32 {
    let (dx, dy, dz) = (b.x - a.x, b.y - a.y, b.z - a.z);
    let len2 = dx * dx + dy * dy + dz * dz;
    let along = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy + (p.z - a.z) * dz) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, Sample { x: a.x + along * dx, y: a.y + along * dy, z: a.z + along * dz, ..p })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player driven along a path, read 20 times a second.
    struct Drive {
        recorder: Recorder,
        seen: Vec<Sample>,
        now: Sample,
        heading: f32,
    }

    impl Drive {
        fn new(mode: Mode) -> Self {
            let now = Sample { x: 100.0, y: -50.0, z: 0.0, t: 0, mode, who: Who::Lucia, vehicle: Vehicle::default() };
            let mut d = Self { recorder: Recorder::default(), seen: Vec::new(), now, heading: 0.0 };
            d.read();
            d
        }

        fn read(&mut self) {
            self.seen.push(self.now);
            self.recorder.push(self.now);
        }

        /// Moves for `seconds` at `speed` m/s, turning `turn` radians per second.
        fn go(&mut self, seconds: f32, speed: f32, turn: f32) {
            for _ in 0..(seconds * 20.0) as u32 {
                self.heading += turn / 20.0;
                self.now.x += self.heading.cos() * speed / 20.0;
                self.now.y += self.heading.sin() * speed / 20.0;
                self.now.t += 50;
                self.read();
            }
        }

        fn points(&mut self) -> Vec<Point> {
            self.recorder.flush();
            self.recorder.take()
        }
    }

    fn near(p: &Point, s: Sample) -> bool {
        (p.x - s.x).hypot(p.y - s.y) <= MIN_STEP
    }

    fn as_sample(p: &Point) -> Sample {
        Sample { x: p.x, y: p.y, z: p.z.unwrap_or(0.0), t: p.t, mode: p.mode, who: p.who, vehicle: p.vehicle }
    }

    /// The farthest a reading is from the line drawn through the points. A
    /// reading no segment covers in time counts from the nearest point, so a
    /// lost stretch shows as a large gap.
    fn worst_gap(seen: &[Sample], points: &[Point]) -> f32 {
        seen.iter()
            .map(|&s| {
                let on_line = points
                    .windows(2)
                    .filter(|w| w[1].flags & BREAK == 0 && w[0].t <= s.t && s.t <= w[1].t)
                    .map(|w| dist_to_segment(s, as_sample(&w[0]), as_sample(&w[1])))
                    .fold(f32::INFINITY, f32::min);
                if on_line.is_finite() {
                    return on_line;
                }
                points.iter().map(|p| dist(s, as_sample(p))).fold(f32::INFINITY, f32::min)
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_straight_road_at_speed_takes_a_point_every_250_metres() {
        let mut d = Drive::new(Mode::Car);
        d.go(60.0, 80.0, 0.0); // 288 km/h for a minute: 4.8 km
        let points = d.points();
        assert!((20..=22).contains(&points.len()), "{} points", points.len());
        assert!(worst_gap(&d.seen, &points) < 0.01);
    }

    #[test]
    fn a_bend_at_speed_is_followed_within_the_tolerance() {
        let mut d = Drive::new(Mode::Car);
        d.go(10.0, 60.0, 0.0);
        d.go(4.0, 60.0, 0.6); // a 100 m radius bend at 216 km/h
        d.go(5.0, 30.0, -1.5); // a 20 m radius hairpin
        d.go(10.0, 60.0, 0.0);
        let points = d.points();
        let gap = worst_gap(&d.seen, &points);
        assert!(gap <= 2.5 + 0.001, "gap {gap}");
        // Far fewer points than readings, and no 6 second gaps: the longest
        // segment in the bends is short.
        assert!(points.len() < d.seen.len() / 8, "{} points for {} readings", points.len(), d.seen.len());
    }

    #[test]
    fn a_plane_and_a_walker_keep_their_own_tolerance() {
        let mut plane = Drive::new(Mode::Air);
        plane.go(120.0, 110.0, 0.05); // a wide turn at 400 km/h
        let points = plane.points();
        assert!(worst_gap(&plane.seen, &points) <= 2.5 + 0.001);

        let mut walker = Drive::new(Mode::Foot);
        for i in 0..40 {
            walker.go(1.5, 1.8, if i % 2 == 0 { 1.2 } else { -1.2 }); // weaving along a pavement
        }
        let points = walker.points();
        assert!(worst_gap(&walker.seen, &points) <= 1.0 + MIN_STEP);
    }

    #[test]
    fn a_climb_and_a_dive_are_followed_like_a_bend() {
        // A plane in a straight line on the map, climbing then diving: seen
        // from above it is one line, and the altitude would be lost.
        let mut plane = Drive::new(Mode::Air);
        for i in 0..(90 * 20) {
            plane.now.x += 80.0 / 20.0;
            plane.now.z = 400.0 * (i as f32 / 300.0).sin();
            plane.now.t += 50;
            plane.read();
        }
        let points = plane.points();
        assert!(worst_gap(&plane.seen, &points) <= 2.5 + 0.001);
        let heights: Vec<f32> = points.iter().map(|p| p.z.unwrap()).collect();
        assert!(heights.iter().any(|&z| z > 390.0) && heights.iter().any(|&z| z < -390.0));

        // A lift: the player does not move on the map, the track still follows.
        let mut walker = Drive::new(Mode::Foot);
        for _ in 0..(10 * 20) {
            walker.now.z += 3.0 / 20.0;
            walker.now.t += 50;
            walker.read();
        }
        let points = walker.points();
        assert!((points.last().unwrap().z.unwrap() - 30.0).abs() < 0.01);
    }

    #[test]
    fn any_path_stays_within_the_tolerance() {
        // Random speeds and turns, from a fixed seed.
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1_u64 << 24) as f32
        };
        let mut d = Drive::new(Mode::Car);
        for _ in 0..400 {
            let (seconds, speed, turn) = (0.2 + random() * 3.0, random() * 90.0, (random() - 0.5) * 3.0);
            d.go(seconds, speed, turn);
        }
        let points = d.points();
        // A reading closer than MIN_STEP to the one before is not looked at.
        let gap = worst_gap(&d.seen, &points);
        assert!(gap <= 2.5 + MIN_STEP, "gap {gap}");
        assert!(points.iter().all(|p| p.flags & BREAK == 0 || p.t == 0));
    }

    /// The farthest a reading is from a line drawn through one reading every `seconds`.
    fn worst_gap_by_time(seen: &[Sample], seconds: usize) -> f32 {
        let kept: Vec<Sample> = seen.iter().copied().step_by(seconds * 20).collect();
        seen.iter()
            .map(|&s| {
                kept.windows(2)
                    .filter(|w| w[0].t <= s.t && s.t <= w[1].t)
                    .map(|w| dist_to_segment(s, w[0], w[1]))
                    .fold(f32::INFINITY, f32::min)
            })
            .filter(|gap| gap.is_finite())
            .fold(0.0, f32::max)
    }

    #[test]
    fn an_hour_of_play_is_small_and_true() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1_u64 << 24) as f32
        };
        let mut d = Drive::new(Mode::Foot);
        // Twelve times five minutes: a walk, a drive in town, a road, a flight.
        for _ in 0..3 {
            d.now.mode = Mode::Foot;
            for _ in 0..100 {
                d.go(3.0, 1.5 + random() * 4.0, (random() - 0.5) * 1.6);
            }
            d.now.mode = Mode::Car;
            for _ in 0..60 {
                d.go(4.0, 12.0 + random() * 15.0, 0.0); // a street
                d.go(1.0, 8.0, if random() < 0.5 { 1.57 } else { -1.57 }); // a corner
            }
            for _ in 0..30 {
                d.go(10.0, 40.0 + random() * 30.0, (random() - 0.5) * 0.1);
            }
            d.now.mode = Mode::Air;
            for _ in 0..15 {
                d.go(20.0, 90.0 + random() * 40.0, (random() - 0.5) * 0.2);
            }
        }
        let points = d.points();
        let gap = worst_gap(&d.seen, &points);
        let by_time = worst_gap_by_time(&d.seen, 6);
        println!(
            "one hour: {} points, {} KB, at most {gap:.2} m off; one reading every 6 s: {} points, at most {by_time:.0} m off",
            points.len(),
            points.len() * crate::track::POINT_LEN / 1024,
            d.seen.len() / 120
        );
        assert!(gap <= 2.5 + MIN_STEP);
        assert!(points.len() * crate::track::POINT_LEN < 100 * 1024, "{} points", points.len());
    }

    #[test]
    fn standing_still_adds_no_points_and_a_wait_shows_in_the_times() {
        let mut d = Drive::new(Mode::Foot);
        d.go(5.0, 2.0, 0.0);
        let stopped_at = d.now;
        d.go(600.0, 0.0, 0.0); // ten minutes without moving
        // The track already ends where the player stands, before any flush.
        let so_far = d.recorder.take();
        assert_eq!(so_far.len(), 2);
        assert!(near(&so_far[1], stopped_at));
        d.go(5.0, 2.0, 0.0);
        let points = d.points();
        // A second point at the same place, ten minutes later, then the way on.
        assert_eq!(points.len(), 2);
        assert!(near(&points[0], stopped_at));
        assert!(points[0].t - stopped_at.t >= 600_000);
    }

    #[test]
    fn a_teleport_is_a_break_and_a_fast_plane_is_not() {
        let mut d = Drive::new(Mode::Foot);
        d.go(2.0, 2.0, 0.0);
        d.now.x += 3000.0; // fast travel
        d.now.t += 50;
        d.read();
        d.go(2.0, 2.0, 0.0);
        let points = d.points();
        let breaks: Vec<_> = points.iter().filter(|p| p.flags & BREAK != 0).collect();
        assert_eq!(breaks.len(), 2); // the start, and the arrival
        assert_eq!(points[1].flags, 0); // the track goes up to where the player left from

        let mut plane = Drive::new(Mode::Air);
        plane.go(30.0, 200.0, 0.0); // 720 km/h
        assert_eq!(plane.points().iter().filter(|p| p.flags & BREAK != 0).count(), 1);
    }

    #[test]
    fn a_door_and_a_long_loading_are_breaks_and_a_fall_or_a_slow_game_is_not() {
        let breaks = |mode: Mode, speed: f32, wait: u64, jump: f32| {
            let mut d = Drive::new(mode);
            d.go(2.0, speed, 0.0);
            d.now.x += jump;
            d.now.t += wait;
            d.read();
            d.go(2.0, speed, 0.0);
            d.points().iter().filter(|p| p.flags & BREAK != 0).count() - 1
        };
        assert_eq!(breaks(Mode::Foot, 2.0, 50, 30.0), 1, "a door, a scene");
        assert_eq!(breaks(Mode::Foot, 2.0, 8_000, 1_500.0), 1, "the game stood still for 8 s, then the player is far");
        assert_eq!(breaks(Mode::Car, 20.0, 8_000, 1_500.0), 1);
        assert_eq!(breaks(Mode::Foot, 60.0, 50, 3.0), 0, "a free fall");
        assert_eq!(breaks(Mode::Foot, 6.0, 250, 1.5), 0);
        assert_eq!(breaks(Mode::Air, 130.0, 250, 32.5), 0, "a plane, with the game at 4 images per second");
    }

    #[test]
    fn a_teleport_after_standing_still_is_a_break_too() {
        let mut d = Drive::new(Mode::Foot);
        d.go(2.0, 2.0, 0.0);
        d.go(30.0, 0.0, 0.0); // half a minute without moving
        d.now.x += 2000.0;
        d.go(2.0, 2.0, 0.0);
        let points = d.points();
        assert_eq!(points.iter().filter(|p| p.flags & BREAK != 0).count(), 2);
        // No line across the map: every segment drawn is short.
        let longest = points
            .windows(2)
            .filter(|w| w[1].flags & BREAK == 0)
            .map(|w| (w[0].x - w[1].x).hypot(w[0].y - w[1].y))
            .fold(0.0, f32::max);
        assert!(longest < 10.0, "a segment of {longest} m");
    }

    #[test]
    fn a_change_of_mode_ends_the_segment() {
        let mut d = Drive::new(Mode::Foot);
        d.go(4.0, 2.0, 0.0);
        let door = d.now;
        d.now.mode = Mode::Car;
        d.go(4.0, 20.0, 0.0);
        let points = d.points();
        let modes: Vec<_> = points.iter().map(|p| p.mode).collect();
        assert_eq!(modes, [Mode::Foot, Mode::Foot, Mode::Car]);
        assert!(near(&points[1], door));
    }

    #[test]
    fn another_car_ends_the_segment_and_each_way_has_its_own() {
        let mut d = Drive::new(Mode::Car);
        let cars = [Vehicle { class: Some(1), model: 11 }, Vehicle { class: Some(2), model: 22 }];
        d.now.vehicle = cars[0];
        d.go(4.0, 20.0, 0.0);
        let left = d.now;
        d.now.vehicle = cars[1];
        d.go(4.0, 20.0, 0.0);
        let points = d.points();
        assert_eq!(points.iter().skip(1).map(|p| p.vehicle).collect::<Vec<_>>(), cars);
        assert!(near(&points[1], left));
    }

    #[test]
    fn a_cut_breaks_only_when_the_player_moved_away() {
        let mut d = Drive::new(Mode::Foot);
        d.go(2.0, 2.0, 0.0);
        d.recorder.cut(); // a loading screen, back at the same place
        d.go(2.0, 2.0, 0.0);
        d.recorder.cut(); // a change of character
        d.now.y += 800.0;
        d.go(2.0, 2.0, 0.0);
        let flags: Vec<_> = d.points().iter().map(|p| p.flags).collect();
        assert_eq!(flags, [BREAK, 0, 0, 0, BREAK, 0]);
    }

    #[test]
    fn the_other_character_starts_another_way_even_from_the_same_place() {
        for cut in [false, true] {
            let mut d = Drive::new(Mode::Foot);
            d.go(2.0, 2.0, 0.0);
            let left = d.now;
            if cut {
                d.recorder.cut();
            }
            d.now.who = Who::Jason;
            d.go(2.0, 2.0, 0.0);
            let points = d.points();
            assert!(near(&points[1], left), "the way of the first one goes to its end");
            let kept: Vec<_> = points.iter().map(|p| (p.who, p.flags)).collect();
            assert_eq!(kept, [(Who::Lucia, BREAK), (Who::Lucia, 0), (Who::Jason, BREAK), (Who::Jason, 0)]);
        }
    }

    #[test]
    fn a_death_is_marked_and_the_respawn_is_not_linked_to_it() {
        let mut d = Drive::new(Mode::Car);
        d.go(3.0, 30.0, 0.0);
        d.recorder.death(d.now);
        d.now.x -= 40.0; // the hospital is close: too close for a jump
        d.go(2.0, 2.0, 0.0);
        let flags: Vec<_> = d.points().iter().map(|p| p.flags).collect();
        assert_eq!(flags, [BREAK, DEATH, BREAK, 0]);
    }
}
