//! The replay of the track: where the figure is at each moment.
//!
//! The times come from the file. Standing still is cut short, and a jump
//! (fast travel, a new session, a respawn, the other character) takes a fixed time on screen,
//! whatever the speed: it is an effect, not a journey.

use crate::track::{BREAK, DEATH, Mode, Point, Vehicle, Who};

/// A point of the track, ready to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: [f32; 3],
    /// Milliseconds since the first point.
    pub t: u64,
    pub mode: Mode,
    pub flags: u8,
    pub who: Who,
    pub vehicle: Vehicle,
    /// The way to here goes east rather than west: a vehicle faces that side.
    pub east: bool,
}

impl Spot {
    /// A line goes from the point before to this one.
    pub fn linked(&self) -> bool {
        self.flags & BREAK == 0
    }

    /// From here the player goes on with the other character.
    pub fn hands_over(&self, to: &Self) -> bool {
        self.who != to.who && self.who != Who::Unknown && to.who != Who::Unknown
    }
}

/// The points with an altitude each: one that has none (recorded before
/// version 0.2.0) takes that of the nearest point that has one, or
/// `fallback`. At a wrong but steady altitude the line barely slides.
pub fn spots(points: &[Point], fallback: f32) -> Vec<Spot> {
    let known: Vec<(usize, f32)> = points.iter().enumerate().filter_map(|(i, p)| p.z.map(|z| (i, z))).collect();
    let mut next = 0;
    let east = facing(points);
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            while next < known.len() && known[next].0 < i {
                next += 1;
            }
            let after = known.get(next);
            let before = next.checked_sub(1).map(|b| &known[b]);
            let z = match (before, after) {
                (Some(b), Some(a)) => if i - b.0 < a.0 - i { b.1 } else { a.1 },
                (Some(one), None) | (None, Some(one)) => one.1,
                (None, None) => fallback,
            };
            Spot { at: [p.x, p.y, z], t: p.t, mode: p.mode, flags: p.flags, who: p.who, vehicle: p.vehicle, east: east[i] }
        })
        .collect()
}

/// A way has to come back this far, in metres, to turn a vehicle round: on a
/// road going north it would flip at each bend.
const TURN: f32 = 30.0;

/// For each point, whether the way there goes east.
fn facing(points: &[Point]) -> Vec<bool> {
    let mut east = vec![true; points.len()];
    // The farthest points west and east since the last turn or break, and the side now.
    let (mut west_end, mut east_end, mut side) = (0, 0, None);
    for (i, p) in points.iter().enumerate() {
        if p.flags & BREAK != 0 {
            (west_end, east_end, side) = (i, i, None);
        }
        if p.x <= points[west_end].x {
            west_end = i;
        }
        if p.x >= points[east_end].x {
            east_end = i;
        }
        // It turned where it was the farthest, not where that is noticed.
        let turned = if side != Some(true) && p.x - points[west_end].x > TURN {
            Some((west_end, true))
        } else if side != Some(false) && points[east_end].x - p.x > TURN {
            Some((east_end, false))
        } else {
            None
        };
        if let Some((from, to)) = turned {
            east[from + 1..=i].fill(to);
            side = Some(to);
            (west_end, east_end) = (i, i);
        } else {
            east[i] = side.unwrap_or(true);
        }
    }
    east
}

pub fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// Longest replay when the speed is chosen for the player, in seconds.
const WHOLE: f64 = 45.0;
/// A jump on screen, in seconds, and the share of a replay all of them may take.
const JUMP: f64 = 0.9;
const JUMPS_SHARE: f64 = 0.25;
/// A death takes this many times longer: there is more to see. All of it goes
/// to the place of the death, see `leaving`.
const DEATH_TIMES: f64 = 1.8;
/// A break shorter than this is no jump: the player was still there.
const JUMP_MIN: f32 = 20.0;
/// Standing still lasts no longer than this in the replay, in real seconds.
const WAIT_MAX: f64 = 1.0;
/// Slower than this, in metres per second, the player was standing for a part
/// of the time: the recorder joins two points a few metres and hours apart.
const SLOWEST: f64 = 1.0;

/// The share of a jump spent at the place that is left.
pub fn leaving(death: bool) -> f32 {
    if death { 1.0 - 0.5 / DEATH_TIMES as f32 } else { 0.5 }
}

pub struct Replay {
    /// When each point is reached, in seconds on screen.
    reached: Vec<f64>,
    jumps: Vec<bool>,
    pub speed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Between the point `from` and the next one.
    Move { from: usize, at: [f32; 3], mode: Mode },
    /// Leaving `from` for the next point without a line; `k` goes from 0 to 1.
    Jump { from: usize, k: f32, death: bool },
    Done,
}

impl Replay {
    /// `speed` is how many times faster than in the game; None fits the
    /// whole track in 45 seconds.
    pub fn new(spots: &[Spot], speed: Option<f64>) -> Self {
        let pair = |i: usize| i.checked_sub(1).map(|before| (spots[before], spots[i]));
        let jumps: Vec<bool> = (0..spots.len())
            .map(|i| pair(i).is_some_and(|(a, b)| {
                !b.linked() && (a.flags & DEATH != 0 || a.hands_over(&b) || dist(a.at, b.at) > JUMP_MIN)
            }))
            .collect();
        let real: Vec<f64> = (0..spots.len())
            .map(|i| match pair(i) {
                Some((a, b)) if b.linked() => {
                    let dt = b.t.saturating_sub(a.t) as f64 / 1000.0;
                    dt.min(WAIT_MAX + f64::from(dist(a.at, b.at)) / SLOWEST)
                }
                _ => 0.0,
            })
            .collect();
        // How long each jump lasts, in jumps.
        let times = |i: usize| match pair(i) {
            _ if !jumps[i] => 0.0,
            Some((a, _)) if a.flags & DEATH != 0 => DEATH_TIMES,
            _ => 1.0,
        };
        let count = (0..spots.len()).map(times).sum::<f64>();
        let (speed, jump) = match speed {
            Some(speed) => (speed.max(0.1), JUMP),
            None => {
                let jump = JUMP.min(WHOLE * JUMPS_SHARE / count.max(1.0));
                ((real.iter().sum::<f64>() / (WHOLE - jump * count)).max(1.0), jump)
            }
        };
        let mut now = 0.0;
        let reached = real
            .iter()
            .enumerate()
            .map(|(i, dt)| {
                now += if jumps[i] { jump * times(i) } else { dt / speed };
                now
            })
            .collect();
        Self { reached, jumps, speed }
    }

    pub fn length(&self) -> f64 {
        self.reached.last().copied().unwrap_or(0.0)
    }

    pub fn jumps(&self) -> usize {
        self.jumps.iter().filter(|&&j| j).count()
    }

    /// Where the replay is `t` seconds after its start.
    pub fn at(&self, spots: &[Spot], t: f64) -> Step {
        let next = self.reached.partition_point(|&r| r <= t.max(0.0));
        let (Some(&end), Some(from)) = (self.reached.get(next), next.checked_sub(1)) else { return Step::Done };
        let start = self.reached[from];
        let k = ((t - start) / (end - start)).clamp(0.0, 1.0) as f32;
        let (a, b) = (spots[from], spots[next]);
        if self.jumps[next] {
            return Step::Jump { from, k, death: a.flags & DEATH != 0 };
        }
        Step::Move { from, at: std::array::from_fn(|i| a.at[i] + (b.at[i] - a.at[i]) * k), mode: b.mode }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, z: Option<f32>, t: u64, flags: u8) -> Point {
        Point { x, y: 0.0, z, t, mode: Mode::Foot, flags, who: Who::Unknown, vehicle: Vehicle::default() }
    }

    #[test]
    fn a_point_without_altitude_takes_the_nearest_one() {
        let zs = [None, Some(10.0), None, None, None, Some(30.0), None];
        let points: Vec<Point> = zs.iter().map(|&z| point(0.0, z, 0, 0)).collect();
        let heights: Vec<f32> = spots(&points, 5.0).iter().map(|s| s.at[2]).collect();
        assert_eq!(heights, [10.0, 10.0, 10.0, 30.0, 30.0, 30.0, 30.0]);
        assert_eq!(spots(&[point(0.0, None, 0, 0)], 5.0)[0].at[2], 5.0);
    }

    #[test]
    fn the_figure_follows_the_times_and_the_speed() {
        let s = spots(&[point(0.0, None, 0, BREAK), point(100.0, None, 10_000, 0), point(200.0, None, 12_000, 0)], 0.0);
        let r = Replay::new(&s, Some(2.0));
        assert_eq!((r.length(), r.jumps()), (6.0, 0));
        assert_eq!(r.at(&s, 0.0), Step::Move { from: 0, at: [0.0; 3], mode: Mode::Foot });
        assert_eq!(r.at(&s, 2.5), Step::Move { from: 0, at: [50.0, 0.0, 0.0], mode: Mode::Foot });
        assert_eq!(r.at(&s, 5.5), Step::Move { from: 1, at: [150.0, 0.0, 0.0], mode: Mode::Foot });
        assert_eq!(r.at(&s, 6.0), Step::Done);
    }

    #[test]
    fn a_wait_is_cut_short_and_a_jump_lasts_the_same_at_any_speed() {
        let s = spots(
            &[
                point(0.0, None, 0, BREAK),
                point(0.0, None, 600_000, 0), // ten minutes without moving
                point(10.0, None, 602_000, DEATH),
                point(15.0, None, 602_000, BREAK), // back to life close by: still an effect
                point(20.0, None, 603_000, 0),
                point(25.0, None, 603_000, BREAK), // a loading screen, same place: none
                point(3000.0, None, 603_000, BREAK),
            ],
            0.0,
        );
        for speed in [1.0, 60.0] {
            let r = Replay::new(&s, Some(speed));
            assert_eq!(r.jumps(), 2);
            assert!((r.length() - (4.0 / speed + (1.0 + DEATH_TIMES) * JUMP)).abs() < 1e-9);
        }
        let r = Replay::new(&s, Some(1.0));
        assert_eq!(r.at(&s, 3.0 + JUMP * DEATH_TIMES / 2.0), Step::Jump { from: 2, k: 0.5, death: true });
        assert!(matches!(r.at(&s, r.length() - 0.01), Step::Jump { from: 5, death: false, .. }));
    }

    #[test]
    fn the_other_character_takes_over_even_from_the_same_place() {
        let by = |who, x, t, flags| Point { who, ..point(x, None, t, flags) };
        let (jason, lucia) = (Who::Jason, Who::Lucia);
        let s = spots(&[by(lucia, 0.0, 0, BREAK), by(lucia, 10.0, 1_000, 0), by(jason, 12.0, 1_000, BREAK), by(jason, 20.0, 2_000, 0)], 0.0);
        let r = Replay::new(&s, Some(1.0));
        assert_eq!((r.jumps(), r.length()), (1, 2.0 + JUMP));
        assert_eq!(r.at(&s, 1.0 + JUMP / 2.0), Step::Jump { from: 1, k: 0.5, death: false });
        // Not known who it was: nothing to show.
        let s = spots(&[by(Who::Unknown, 0.0, 0, BREAK), by(jason, 5.0, 0, BREAK)], 0.0);
        assert_eq!(Replay::new(&s, Some(1.0)).jumps(), 0);
    }

    #[test]
    fn a_long_absence_a_few_metres_away_is_cut_short_too() {
        let s = spots(&[point(0.0, None, 0, BREAK), point(4.0, None, 6_000_000, 0), point(104.0, None, 6_020_000, 0)], 0.0);
        assert_eq!(Replay::new(&s, Some(1.0)).length(), 5.0 + 20.0);
    }

    #[test]
    fn the_automatic_speed_fits_any_history_and_never_slows_down() {
        // Fifty hours with 400 jumps, and one minute.
        let long: Vec<Point> =
            (0..40_000).map(|i| point(i as f32 * 100.0, None, i * 4_500, if i % 100 == 0 { BREAK } else { 0 })).collect();
        let s = spots(&long, 0.0);
        let r = Replay::new(&s, None);
        assert!((r.length() - WHOLE).abs() < 0.01, "{}", r.length());
        let short = spots(&[point(0.0, None, 0, BREAK), point(90.0, None, 20_000, 0)], 0.0);
        let r = Replay::new(&short, None);
        assert_eq!((r.speed, r.length()), (1.0, 20.0));
        assert_eq!(Replay::new(&[], None).at(&[], 0.0), Step::Done);
    }

    #[test]
    fn a_vehicle_faces_the_way_it_goes_and_a_bend_does_not_turn_it() {
        let side = |xs: &[f32]| facing(&xs.iter().map(|&x| point(x, None, 0, 0)).collect::<Vec<_>>());
        // West from the start, then back: it turns at the end of the road.
        assert_eq!(side(&[0.0, -20.0, -60.0, -100.0, -90.0, -40.0])[1..], [false, false, false, true, true]);
        // A road going north, that winds.
        assert_eq!(side(&[0.0, 40.0, 25.0, 41.0, 20.0, 45.0])[1..], [true; 5]);
        // After a break the side before does not count.
        let mut p: Vec<Point> = [0.0, -100.0, 500.0, 510.0].iter().map(|&x| point(x, None, 0, 0)).collect();
        p[2].flags = BREAK;
        assert_eq!(facing(&p)[1..], [false, true, true]);
    }
}
