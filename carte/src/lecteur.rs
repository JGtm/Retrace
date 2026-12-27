//! The player: two buttons, and where the replay is. The game's map uses
//! nearly the whole pad (A, B, X, both stick clicks, the bumpers, the
//! triggers, the cross), and on some missions a short press of Y. X is borrowed
//! while the replay runs, see `retenue`.

use crate::lecture::Replay;

/// Held longer than this, in seconds, is a long press.
const LONG: f64 = 0.4;
/// Held on, it is one more long press each time this many seconds go by: the
/// time to read a speed and to lift the thumb.
const AGAIN: f64 = 0.6;
/// Let go this soon after a new speed: the thumb was already leaving, the
/// speed before is the one that was wanted.
const TOO_LATE: f64 = 0.2;
/// How long the speed stays on screen once let go, in seconds.
const TOLD: f64 = 1.5;
/// It fades out during the end of that time.
const FADE: f64 = 0.3;
/// The speeds one after the other, times faster than in the game: small steps
/// first, then big ones. Past the last of `FIRST`, `THEN` goes on, ten times
/// more each time.
const FIRST: [f64; 8] = [1.0, 2.0, 3.0, 5.0, 8.0, 12.0, 20.0, 30.0];
const THEN: [f64; 6] = [40.0, 60.0, 80.0, 120.0, 200.0, 300.0];
/// The highest speed, or this many times the first one if that is more.
const TOP: f64 = 40.0;
const TOP_TIMES: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    None,
    /// Let go after a short press.
    Short,
    /// Just became a long press, or still is one after `AGAIN`.
    Long,
}

/// A button. One already down when the map opens counts once let go.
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

    /// Whether a press may begin now.
    pub fn is_up(&self) -> bool {
        self.since.is_none()
    }

    /// How near the next long press is, from 0 to 1. 0 while it is up.
    pub fn held(&self, now: f64) -> f32 {
        let (from, wait) = match (self.since, self.long) {
            (_, Some(long)) => (long, AGAIN),
            (Some(since), None) => (since, LONG),
            (None, None) => return 0.0,
        };
        ((now - from) / wait).clamp(0.0, 1.0) as f32
    }
}

fn step(i: usize) -> f64 {
    FIRST.get(i).copied().unwrap_or_else(|| {
        let i = i - FIRST.len();
        THEN[i % THEN.len()] * 10_f64.powi((i / THEN.len()) as i32)
    })
}

/// The track on screen. At the end of the replay the whole line shows: it is
/// also where the player starts when the track is only shown.
pub struct Player {
    pub replay: Replay,
    pub at: f64,
    pub playing: bool,
    /// Times faster than in the game. It stays through a pause.
    speed: f64,
    /// While a button is held: how many times the speed changed.
    changes: u32,
    /// The speed before the last change, and when that was.
    before: (f64, f64),
    /// When the speed was last on screen for good.
    told: Option<f64>,
    /// Played up to the end.
    pub done: bool,
}

impl Player {
    pub fn new(replay: Replay, playing: bool) -> Self {
        let at = if playing { 0.0 } else { replay.length() };
        let speed = replay.speed;
        Self { replay, at, playing, speed, changes: 0, before: (speed, 0.0), told: None, done: false }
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

    /// The speed after this one, or the one before. None at the end.
    fn next(&self, faster: bool) -> Option<f64> {
        let (low, high) = (self.replay.speed.min(FIRST[0]), (self.replay.speed * TOP_TIMES).max(TOP));
        let steps = (0..).map(step).take_while(|&s| s <= high);
        // An odd speed from the settings is left for the round one next to it.
        let next = if faster { steps.into_iter().find(|&s| s > self.speed * 1.01) } else { steps.filter(|&s| s < self.speed * 0.99).last() };
        next.or((!faster && low < self.speed).then_some(low))
    }

    /// Nothing more this way.
    pub fn at_the_end(&self, faster: bool) -> bool {
        self.next(faster).is_none()
    }

    /// A button was held long enough: the next speed. With `around`, the
    /// slowest comes after the fastest: there is one button for both ways.
    pub fn change(&mut self, faster: bool, around: bool, now: f64) {
        self.told = Some(now);
        let first = self.replay.speed.min(FIRST[0]);
        if let Some(next) = self.next(faster).or(around.then_some(first)) {
            self.before = (self.speed, now);
            self.speed = next;
            self.changes += 1;
        }
    }

    /// The buttons are up: this speed is kept.
    pub fn let_go(&mut self, now: f64) {
        // The first change is wanted: it takes a long press.
        if std::mem::take(&mut self.changes) > 1 && now - self.before.1 < TOO_LATE {
            self.speed = self.before.0;
            self.told = Some(now);
        }
    }

    /// The speed, and how much of it shows, while and just after it changes.
    pub fn told(&self, now: f64) -> Option<(f64, f32)> {
        let left = self.told? + TOLD - now;
        (left > 0.0).then(|| (self.speed, (left / FADE).min(1.0) as f32))
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Seconds of the replay in one second.
    fn pace(&self) -> f64 {
        self.speed / self.replay.speed
    }

    pub fn advance(&mut self, dt: f64) {
        if self.playing {
            self.at = (self.at + dt * self.pace()).min(self.replay.length());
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
        let point = |x, t, flags| Point { x, y: 0.0, z: None, t, mode: Mode::Foot, flags, who: Default::default(), vehicle: Default::default() };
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
        assert!((b.held(6.1) - 0.25).abs() < 0.001);
        assert_eq!(b.update(false, 6.1), Press::Short);
        assert_eq!(b.held(6.2), 0.0);
        assert_eq!(b.update(false, 6.2), Press::None);
        assert_eq!(b.update(true, 7.0), Press::None);
        assert_eq!(b.update(true, 7.5), Press::Long);
        assert_eq!(b.update(true, 7.6), Press::None);
        assert_eq!(b.update(true, 8.0), Press::None);
        assert_eq!((b.held(7.2), b.held(7.8)), (0.0, 0.5));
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

    /// The speeds that come by while a button is held.
    fn hold(p: &mut Player, faster: bool, around: bool, n: usize) -> Vec<f64> {
        (0..n).map(|i| { p.change(faster, around, i as f64); p.speed() }).collect()
    }

    #[test]
    fn one_button_goes_up_and_the_other_down_by_growing_steps_and_both_stop_at_the_end() {
        let mut p = player(true);
        assert!(p.at_the_end(false) && !p.at_the_end(true));
        assert_eq!(hold(&mut p, true, false, 10), [2.0, 3.0, 5.0, 8.0, 12.0, 20.0, 30.0, 40.0, 40.0, 40.0]);
        assert!(p.at_the_end(true) && !p.at_the_end(false));
        assert_eq!(hold(&mut p, false, false, 9), [30.0, 20.0, 12.0, 8.0, 5.0, 3.0, 2.0, 1.0, 1.0]);
        // Without the second button, it goes round.
        assert_eq!(hold(&mut p, true, true, 10)[7..], [40.0, 1.0, 2.0]);
    }

    #[test]
    fn any_first_speed_joins_the_round_ones() {
        let at = |speed: f64| {
            let mut p = player(true);
            (p.replay.speed, p.speed) = (speed, speed);
            p
        };
        assert_eq!(hold(&mut at(237.4), true, false, 6), [300.0, 400.0, 600.0, 800.0, 1200.0, 1200.0]);
        assert_eq!(hold(&mut at(237.4), false, false, 2), [200.0, 120.0]);
        assert_eq!(hold(&mut at(0.5), true, false, 2), [1.0, 2.0]);
        let mut slow = at(0.5);
        assert_eq!(hold(&mut slow, true, false, 1), [1.0]);
        assert_eq!(hold(&mut slow, false, false, 2), [0.5, 0.5]);
        // The replay moves as fast as it says.
        let mut p = at(5.0);
        p.change(true, false, 0.0);
        p.advance(5.0);
        assert_eq!((p.speed(), p.at), (8.0, 8.0));
    }

    #[test]
    fn let_go_just_after_a_new_speed_the_one_before_is_kept() {
        let mut p = player(true);
        p.change(true, false, 1.0);
        p.let_go(1.05);
        assert_eq!(p.speed(), 2.0, "the first one took a long press: it is wanted");
        p.change(true, false, 2.0);
        p.change(true, false, 2.6);
        p.let_go(2.7);
        assert_eq!(p.speed(), 3.0);
        p.let_go(2.75);
        assert_eq!(p.speed(), 3.0, "once");
        p.change(true, false, 4.0);
        p.change(true, false, 4.6);
        p.let_go(4.9);
        assert_eq!(p.speed(), 8.0);
        // It shows until a while after, then fades out.
        assert_eq!(p.told(5.5), Some((8.0, 1.0)));
        assert!(p.told(6.0).is_some_and(|t| t.1 > 0.0 && t.1 < 1.0));
        assert_eq!((p.told(6.2), player(true).told(0.0)), (None, None));
        // Held at the end, it still says so.
        hold(&mut p, true, false, 9);
        p.change(true, false, 20.0);
        p.let_go(20.1);
        assert_eq!(p.told(20.5), Some((40.0, 1.0)));
    }

    #[test]
    fn a_pause_keeps_the_speed() {
        let mut p = player(true);
        p.change(true, false, 0.0);
        p.advance(3.0);
        p.play_or_pause();
        p.advance(3.0);
        p.play_or_pause();
        p.advance(3.0);
        assert_eq!((p.at, p.speed()), (12.0, 2.0));
        p.advance(30.0);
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
