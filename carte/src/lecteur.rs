//! The player: one button, and where the replay is. The game's map uses
//! nearly the whole pad (A, B, X, both stick clicks, the bumpers, the
//! triggers, the cross): Y alone is left.

use crate::lecture::Replay;

/// Held longer than this, in seconds, is a long press.
const LONG: f64 = 0.4;
/// Times faster while the button is held.
const FAST: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    None,
    /// Let go after a short press.
    Short,
    /// Just became a long press.
    Long,
}

/// The button. One already down when the map opens counts once let go.
#[derive(Default)]
pub struct Button {
    ready: bool,
    since: Option<f64>,
    long: bool,
}

impl Button {
    pub fn update(&mut self, down: bool, now: f64) -> Press {
        if !down {
            self.ready = true;
            if self.since.take().is_none() || std::mem::take(&mut self.long) {
                return Press::None;
            }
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
    /// The button is held: faster.
    pub fast: bool,
    /// Played up to the end.
    pub done: bool,
}

impl Player {
    pub fn new(replay: Replay, playing: bool) -> Self {
        let at = if playing { 0.0 } else { replay.length() };
        Self { replay, at, playing, fast: false, done: false }
    }

    pub fn whole(&self) -> bool {
        self.at >= self.replay.length()
    }

    /// Plays, or stops where it is. From the end it starts over.
    pub fn play_or_pause(&mut self) {
        if !self.playing && self.whole() {
            self.at = 0.0;
        }
        self.playing = !self.playing;
    }

    fn rate(&self) -> f64 {
        if self.fast { FAST } else { 1.0 }
    }

    /// Times faster than in the game.
    pub fn speed(&self) -> f64 {
        self.replay.speed * self.rate()
    }

    pub fn advance(&mut self, dt: f64) {
        if self.playing {
            self.at = (self.at + dt * self.rate()).min(self.replay.length());
            self.playing = !self.whole();
            self.done = !self.playing;
            self.fast &= self.playing;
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
        let point = |x, t, flags| Point { x, y: 0.0, z: None, t, mode: Mode::Foot, flags, who: Default::default() };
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
    fn two_quick_presses_are_two_presses() {
        let mut b = Button::default();
        b.update(false, 0.0);
        b.update(true, 0.9);
        assert_eq!(b.update(false, 1.0), Press::Short);
        b.update(true, 1.1);
        assert_eq!(b.update(false, 1.2), Press::Short);
    }

    #[test]
    fn it_shows_the_whole_track_plays_from_the_start_and_stops_at_the_end() {
        let mut p = player(false);
        p.advance(1.0);
        assert!(p.whole() && !p.playing && !p.done && p.part() == 1.0);
        p.play_or_pause();
        p.advance(10.0);
        assert_eq!((p.at, p.part(), p.playing), (10.0, 0.25, true));
        p.play_or_pause();
        p.advance(10.0);
        assert_eq!((p.at, p.playing), (10.0, false), "paused where it was");
        p.play_or_pause();
        assert!(!p.done);
        p.advance(100.0);
        assert!(p.whole() && !p.playing && p.done);
        assert_eq!(player(true).at, 0.0);
    }

    #[test]
    fn it_goes_faster_while_asked_and_stops_at_the_end_all_the_same() {
        let mut p = player(true);
        p.fast = true;
        p.advance(3.0);
        assert_eq!((p.at, p.speed()), (12.0, 4.0));
        p.fast = false;
        p.advance(3.0);
        assert_eq!((p.at, p.speed()), (15.0, 1.0));
        p.fast = true;
        p.advance(10.0);
        assert!(p.whole() && !p.playing);
        assert_eq!(p.speed(), 1.0, "nothing moves any more");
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
