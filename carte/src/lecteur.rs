//! The player: one button, and where the replay is. The game's map uses
//! nearly the whole pad (A, B, X, both stick clicks, the bumpers, the
//! triggers, the cross): Y alone is left.

use crate::lecture::Replay;

/// Held longer than this, in seconds, is a long press.
const LONG: f64 = 0.4;
/// Two short presses let go within this time, in seconds, are a double press.
const DOUBLE: f64 = 0.35;
/// Speeds, one after the other, times that of the settings.
const RATES: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 0.25, 0.5];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    None,
    /// Let go after a short press. It may be the first half of a `Double`.
    Short,
    /// The second of two short presses.
    Double,
    /// Just became a long press.
    Long,
}

/// The button. One already down when the map opens counts once let go.
#[derive(Default)]
pub struct Button {
    ready: bool,
    since: Option<f64>,
    long: bool,
    /// When the last short press ended.
    last: Option<f64>,
}

impl Button {
    pub fn update(&mut self, down: bool, now: f64) -> Press {
        if !down {
            self.ready = true;
            if self.since.take().is_none() || std::mem::take(&mut self.long) {
                return Press::None;
            }
            if self.last.take().is_some_and(|last| now - last <= DOUBLE) {
                return Press::Double;
            }
            self.last = Some(now);
            return Press::Short;
        }
        if !self.ready || self.long {
            return Press::None;
        }
        self.long = now - *self.since.get_or_insert(now) >= LONG;
        if self.long { Press::Long } else { Press::None }
    }
}

/// The track on screen. At the end of the replay the whole line shows: it is
/// also where the player starts when the track is only shown.
pub struct Player {
    pub replay: Replay,
    pub at: f64,
    pub playing: bool,
    rate: usize,
    /// `at` and `playing` before the last short press.
    before: Option<(f64, bool)>,
}

impl Player {
    pub fn new(replay: Replay, playing: bool) -> Self {
        let at = if playing { 0.0 } else { replay.length() };
        Self { replay, at, playing, rate: 0, before: None }
    }

    pub fn whole(&self) -> bool {
        self.at >= self.replay.length()
    }

    /// Plays, or stops where it is. From the end it starts over.
    pub fn play_or_pause(&mut self) {
        self.before = Some((self.at, self.playing));
        if !self.playing && self.whole() {
            self.at = 0.0;
        }
        self.playing = !self.playing;
    }

    /// A double press: its first half has just played or paused, which is undone.
    pub fn next_speed(&mut self) {
        if let Some((at, playing)) = self.before.take() {
            self.at = at;
            self.playing = playing;
        }
        self.rate = (self.rate + 1) % RATES.len();
    }

    /// Times faster than in the game.
    pub fn speed(&self) -> f64 {
        self.replay.speed * RATES[self.rate]
    }

    pub fn advance(&mut self, dt: f64) {
        if self.playing {
            self.at = (self.at + dt * RATES[self.rate]).min(self.replay.length());
            self.playing = !self.whole();
        }
    }

    /// From 0 to 1.
    pub fn part(&self) -> f32 {
        if self.whole() { 1.0 } else { (self.at / self.replay.length()) as f32 }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::lecture::spots;
    use crate::track::{BREAK, Mode, Point};

    pub fn player(playing: bool) -> Player {
        let point = |x, t, flags| Point { x, y: 0.0, z: None, t, mode: Mode::Foot, flags };
        // 40 seconds, at real speed.
        let s = spots(&[point(0.0, 0, BREAK), point(100.0, 40_000, 0)], 0.0);
        Player::new(Replay::new(&s, Some(1.0)), playing)
    }

    #[test]
    fn a_short_press_counts_when_let_go_and_a_long_one_only_once() {
        let mut b = Button::default();
        assert_eq!(b.update(true, 0.0), Press::None, "down since before the map opened");
        assert_eq!(b.update(true, 5.0), Press::None);
        assert_eq!(b.update(false, 5.1), Press::None);
        assert_eq!(b.update(true, 6.0), Press::None);
        assert_eq!(b.update(false, 6.1), Press::Short);
        assert_eq!(b.update(false, 6.2), Press::None);
        assert_eq!(b.update(true, 7.0), Press::None);
        assert_eq!(b.update(true, 7.5), Press::Long);
        assert_eq!(b.update(true, 7.6), Press::None);
        assert_eq!(b.update(false, 7.7), Press::None);
    }

    #[test]
    fn two_quick_presses_are_a_double_and_a_third_starts_again() {
        let mut b = Button::default();
        b.update(false, 0.0);
        let mut tap = |at: f64| {
            b.update(true, at - 0.1);
            b.update(false, at)
        };
        assert_eq!([1.0, 1.3, 1.6, 1.9].map(&mut tap), [Press::Short, Press::Double, Press::Short, Press::Double]);
        assert_eq!([3.0, 3.5].map(&mut tap), [Press::Short, Press::Short], "too slow");
    }

    #[test]
    fn it_shows_the_whole_track_plays_from_the_start_and_stops_at_the_end() {
        let mut p = player(false);
        p.advance(1.0);
        assert!(p.whole() && !p.playing && p.part() == 1.0);
        p.play_or_pause();
        p.advance(10.0);
        assert_eq!((p.at, p.part(), p.playing), (10.0, 0.25, true));
        p.play_or_pause();
        p.advance(10.0);
        assert_eq!((p.at, p.playing), (10.0, false), "paused where it was");
        p.play_or_pause();
        p.advance(100.0);
        assert!(p.whole() && !p.playing);
        assert_eq!(player(true).at, 0.0);
    }

    #[test]
    fn the_speed_goes_round() {
        let mut p = player(true);
        let speeds: Vec<f64> = (0..7).map(|_| { let s = p.speed(); p.next_speed(); s }).collect();
        assert_eq!(speeds, [1.0, 2.0, 4.0, 8.0, 0.25, 0.5, 1.0]);
        p.advance(3.0);
        assert_eq!(p.at, 6.0, "twice as fast");
    }

    #[test]
    fn a_double_press_changes_the_speed_and_nothing_else() {
        for (at, playing) in [(10.0, true), (10.0, false), (40.0, false)] {
            let mut p = player(playing);
            p.at = at;
            p.play_or_pause();
            p.advance(0.2);
            p.next_speed();
            assert_eq!((p.at, p.playing, p.speed()), (at, playing, 2.0));
        }
    }

    #[test]
    fn an_empty_track_does_no_harm() {
        let mut p = Player::new(Replay::new(&[], None), true);
        p.advance(0.1);
        p.play_or_pause();
        p.advance(0.1);
        assert!(p.whole() && p.part() == 1.0);
    }
}
