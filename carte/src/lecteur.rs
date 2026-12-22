//! The player: one button, and where the replay is. The game's map uses
//! nearly the whole pad (A, B, X, both stick clicks, the bumpers, the
//! triggers, the cross): Y alone is left.

use crate::lecture::Replay;

/// Held longer than this, in seconds, is a long press.
const LONG: f64 = 0.4;
/// Held on, it is one more long press each time this many seconds go by.
const AGAIN: f64 = 0.7;
/// How many times faster the replay goes. One button for both ways, as on a
/// lamp: held, it goes up; let go and held again, it goes down. At either end
/// it turns back.
const PACES: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];
const FIRST_PACE: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    None,
    /// Let go after a short press.
    Short,
    /// Just became a long press, or still is one after `AGAIN`.
    Long,
}

/// The button. One already down when the map opens counts once let go.
#[derive(Default)]
pub struct Button {
    ready: bool,
    since: Option<f64>,
    /// When the last long press was told.
    long: Option<f64>,
}

impl Button {
    pub fn update(&mut self, down: bool, now: f64) -> Press {
        if !down {
            self.ready = true;
            if self.long.take().is_some() | self.since.take().is_none() {
                return Press::None;
            }
            return Press::Short;
        }
        if !self.ready {
            return Press::None;
        }
        let since = *self.since.get_or_insert(now);
        if now - self.long.unwrap_or(since) < if self.long.is_some() { AGAIN } else { LONG } {
            return Press::None;
        }
        self.long = Some(now);
        Press::Long
    }
}

/// The track on screen. At the end of the replay the whole line shows: it is
/// also where the player starts when the track is only shown.
pub struct Player {
    pub replay: Replay,
    pub at: f64,
    pub playing: bool,
    /// Which of `PACES`. It stays through a pause.
    pace: usize,
    up: bool,
    /// The pace changed since the button is down.
    held: bool,
    /// Played up to the end.
    pub done: bool,
}

impl Player {
    pub fn new(replay: Replay, playing: bool) -> Self {
        let at = if playing { 0.0 } else { replay.length() };
        Self { replay, at, playing, pace: FIRST_PACE, up: true, held: false, done: false }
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

    /// What holding the button does next: faster, or slower.
    pub fn faster(&self) -> bool {
        self.pace == 0 || (self.up && self.pace + 1 < PACES.len())
    }

    pub fn next_pace(&mut self) {
        self.up = self.faster();
        self.pace = if self.up { self.pace + 1 } else { self.pace - 1 };
        self.held = true;
    }

    /// The button is up: the next time, the other way.
    pub fn let_go(&mut self) {
        self.up ^= std::mem::take(&mut self.held);
    }

    /// Times faster than in the game.
    pub fn speed(&self) -> f64 {
        self.replay.speed * PACES[self.pace]
    }

    pub fn advance(&mut self, dt: f64) {
        if self.playing {
            self.at = (self.at + dt * PACES[self.pace]).min(self.replay.length());
            self.playing = !self.whole();
            self.done = !self.playing;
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
        assert_eq!(b.update(true, 8.1), Press::None);
        assert_eq!(b.update(true, 8.25), Press::Long, "still held: once more");
        assert_eq!(b.update(true, 8.3), Press::None);
        assert_eq!(b.update(false, 8.4), Press::None);
        assert_eq!(b.update(true, 9.0), Press::None);
        assert_eq!(b.update(true, 9.45), Press::Long, "a new press starts from nothing");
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
    fn held_on_the_speed_goes_up_then_down_and_let_go_it_turns_back() {
        let hold = |p: &mut Player, n: usize| -> Vec<f64> { (0..n).map(|_| { p.next_pace(); p.speed() }).collect() };
        let mut p = player(true);
        assert_eq!(hold(&mut p, 9), [2.0, 4.0, 8.0, 4.0, 2.0, 1.0, 0.5, 1.0, 2.0], "every speed comes by");
        // One step too far: held again, it comes back.
        let mut p = player(true);
        hold(&mut p, 2);
        p.let_go();
        p.let_go();
        assert!(!p.faster());
        assert_eq!(hold(&mut p, 1), [2.0]);
        p.let_go();
        assert!(p.faster());
        // Let go at an end: only one way is left.
        assert_eq!(hold(&mut p, 2), [4.0, 8.0]);
        assert!(!p.faster());
        p.let_go();
        assert!(!p.faster());
        assert_eq!(hold(&mut p, 1), [4.0]);
        let mut p = player(true);
        hold(&mut p, 1);
        p.advance(3.0);
        p.play_or_pause();
        p.advance(3.0);
        p.play_or_pause();
        p.advance(3.0);
        assert_eq!((p.at, p.speed()), (12.0, 2.0), "a pause does not change it");
        p.next_pace();
        p.advance(10.0);
        assert!(p.whole() && !p.playing);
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
