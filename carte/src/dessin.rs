//! What is drawn on the map: the line, the figure, the effects. The bar is in `barre`.

use crate::barre::Atlas;
use crate::cadrage::{Clip, NEAR, View};
use crate::lecture::{Replay, Spot, Step};
use crate::track::Mode;

pub type Colour = [f32; 4];

/// Pixels, from the top left of the screen.
pub trait Canvas {
    fn line(&mut self, a: [f32; 2], b: [f32; 2], colour: Colour, thickness: f32);
    fn disc(&mut self, centre: [f32; 2], radius: f32, colour: Colour);
    fn ring(&mut self, centre: [f32; 2], radius: f32, colour: Colour, thickness: f32);
    /// Left, top, width, height.
    fn rect(&mut self, place: [f32; 4], colour: Colour, rounding: f32);
    /// In VISE's own font. `at` is the top left of the text.
    fn text(&mut self, at: [f32; 2], text: &str, size: f32, colour: Colour);
    fn text_width(&self, text: &str, size: f32) -> f32;
    /// The picture with the game's letters and buttons, once it can be drawn.
    fn atlas(&self) -> Option<&'static Atlas>;
    /// The part `from` of that picture, tinted.
    fn image(&mut self, atlas: &Atlas, place: [f32; 4], from: [f32; 4], colour: Colour);
}

/// The way still to go, and the whole line when nothing is replayed.
pub const BRIGHT: Colour = [0.15, 0.9, 1.0, 0.95];
/// The way already replayed.
pub const FADED: Colour = [0.6, 0.72, 0.78, 0.38];
const FIGURE: Colour = [1.0, 0.95, 0.8, 1.0];
const DEATH: Colour = [1.0, 0.2, 0.15, 1.0];
const BLACK: Colour = [0.0, 0.0, 0.0, 0.85];

const LINE: f32 = 3.0;
/// A point closer than this to the last one drawn is skipped, in pixels:
/// from afar, thousands of points fall on the same few pixels.
pub const STEP: f32 = 1.5;
const STEP_MAX: f32 = 12.0;
/// Segments per frame VISE draws without slowing the game (20 000 took 5 to
/// 7 ms on 21/12/2026).
const SEGMENTS_MAX: usize = 20_000;

/// The step for the next frame: longer when too much was drawn, as a history
/// of tens of hours seen whole, and back when there is room.
pub fn next_step(step: f32, drawn: usize) -> f32 {
    if drawn > SEGMENTS_MAX {
        (step * 1.5).min(STEP_MAX)
    } else if drawn < SEGMENTS_MAX / 4 {
        (step / 1.5).max(STEP)
    } else {
        step
    }
}
/// Lines are cut this far outside of the screen.
const MARGIN: f32 = 40.0;

/// Where to draw, and with what view.
pub struct Scene<'a> {
    pub view: View,
    pub screen: [f32; 2],
    /// Shortest segment drawn, in pixels: STEP, or more (`next_step`).
    pub step: f32,
    pub canvas: &'a mut dyn Canvas,
}

/// The part of a segment inside the screen and its margin.
fn cut(a: [f32; 2], b: [f32; 2], screen: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for i in 0..2 {
        let d = b[i] - a[i];
        for (p, q) in [(-d, a[i] + MARGIN), (d, screen[i] + MARGIN - a[i])] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                from = from.max(q / p);
            } else {
                to = to.min(q / p);
            }
        }
    }
    let at = |k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
    (from <= to).then(|| (at(from), at(to)))
}

impl Scene<'_> {
    /// Draws a line through points; each says whether it is linked to the one
    /// before. Returns how many segments were drawn.
    pub fn path(&mut self, points: impl Iterator<Item = ([f32; 3], bool)>, colour: Colour) -> usize {
        let mut drawn = 0;
        let mut last: Option<Clip> = None;
        for (at, linked) in points {
            let here = self.view.clip(at, self.screen);
            let Some(before) = last.filter(|_| linked) else {
                last = Some(here);
                continue;
            };
            // The part behind the camera is cut off.
            let k = (NEAR * 2.0 - before.w) / (here.w - before.w);
            let (a, b) = match (before.w > NEAR, here.w > NEAR) {
                (true, true) => (before, here),
                (true, false) => (before, before.towards(here, k)),
                (false, true) => (before.towards(here, k), here),
                (false, false) => {
                    last = Some(here);
                    continue;
                }
            };
            let (Some(a), Some(b)) = (a.pixel(), b.pixel()) else {
                last = Some(here);
                continue;
            };
            if (b[0] - a[0]).hypot(b[1] - a[1]) < self.step {
                continue; // `last` stays: small steps add up until they show
            }
            last = Some(here);
            if let Some((a, b)) = cut(a, b, self.screen) {
                self.canvas.line(a, b, colour, LINE);
                drawn += 1;
            }
        }
        drawn
    }

    /// The whole track, bright.
    pub fn whole(&mut self, spots: &[Spot]) -> usize {
        self.path(spots.iter().map(|s| (s.at, s.linked())), BRIGHT)
    }

    /// The track with the replay `t` seconds after its start. Returns how
    /// many segments were drawn.
    pub fn replay(&mut self, spots: &[Spot], replay: &Replay, t: f64) -> usize {
        let step = replay.at(spots, t);
        let (from, here) = match step {
            Step::Done => return self.whole(spots),
            Step::Move { from, at, .. } => (from, Some(at)),
            Step::Jump { from, .. } => (from, None),
        };
        let link = |s: &Spot| (s.at, s.linked());
        let mut drawn = self.path(spots[..=from].iter().map(link).chain(here.map(|at| (at, true))), FADED);
        drawn += self.path(here.map(|at| (at, false)).into_iter().chain(spots[from + 1..].iter().map(link)), BRIGHT);
        match step {
            Step::Move { at, mode, .. } => {
                if let Some(p) = self.view.clip(at, self.screen).pixel() {
                    // The legs swing on foot; in a vehicle the figure stands on it.
                    let swing = if mode.on_foot() { (t * 9.0).sin() as f32 } else { 0.0 };
                    if self.inside(p) { self.figure(p, 1.0, swing, mode, FIGURE) } else { self.pointer(p) }
                }
            }
            Step::Jump { from, k, death } => self.jump(spots[from], spots[from + 1], k, death),
            Step::Done => {}
        }
        drawn
    }

    fn unit(&self) -> f32 {
        self.screen[1] / 1080.0
    }

    fn inside(&self, p: [f32; 2]) -> bool {
        (0..2).all(|i| (0.0..=self.screen[i]).contains(&p[i]))
    }

    /// First half: the figure vanishes where it was. Second half: it comes
    /// back where it goes on from. Red, with a cross, for a death.
    fn jump(&mut self, from: Spot, to: Spot, k: f32, death: bool) {
        let leaving = k < 0.5;
        let part = if leaving { k * 2.0 } else { k * 2.0 - 1.0 };
        let spot = if leaving { from } else { to };
        let Some(p) = self.view.clip(spot.at, self.screen).pixel().filter(|&p| self.inside(p)) else { return };
        let u = self.unit();
        let red = death && leaving;
        let mut colour = if red { DEATH } else { BRIGHT };
        // The ring opens and fades as it leaves, and closes on the new place.
        let open = if leaving { part } else { 1.0 - part };
        colour[3] = 1.0 - open * 0.8;
        self.canvas.ring(p, (6.0 + 44.0 * open) * u, colour, 4.0 * u);
        self.canvas.ring(p, (3.0 + 24.0 * open) * u, colour, 2.0 * u);
        self.figure(p, 1.0 - open, 0.0, Mode::Foot, if red { DEATH } else { FIGURE });
        if red {
            let arm = 13.0 * u;
            for (thickness, c) in [(8.0 * u, BLACK), (4.5 * u, DEATH)] {
                self.canvas.line([p[0] - arm, p[1] - arm], [p[0] + arm, p[1] + arm], c, thickness);
                self.canvas.line([p[0] - arm, p[1] + arm], [p[0] + arm, p[1] - arm], c, thickness);
            }
        }
    }

    /// A small person standing at `p`, `size` from 0 to 1.
    fn figure(&mut self, p: [f32; 2], size: f32, swing: f32, mode: Mode, colour: Colour) {
        let u = self.unit() * size * 1.25;
        if u < 0.1 {
            return;
        }
        let at = |x: f32, y: f32| [p[0] + x * u, p[1] - y * u];
        self.canvas.disc(p, 7.0 * u, [BRIGHT[0], BRIGHT[1], BRIGHT[2], 0.55]);
        if !mode.on_foot() {
            self.canvas.ring(p, 11.0 * u, colour, 2.5 * u); // on wheels, on water or in the air
        }
        let step = swing * 5.0;
        let limbs = [
            ([0.0, 12.0], [step, 0.0]),
            ([0.0, 12.0], [-step, 0.0]),
            ([0.0, 12.0], [0.0, 23.0]),
            ([0.0, 21.0], [-step - 2.0, 13.0]),
            ([0.0, 21.0], [step + 2.0, 13.0]),
        ];
        // A dark edge under the whole figure first, so it shows on any map.
        for (extra, c) in [(3.0, BLACK), (0.0, colour)] {
            for (a, b) in limbs {
                self.canvas.line(at(a[0], a[1]), at(b[0], b[1]), c, (3.2 + extra) * u);
            }
            self.canvas.disc(at(0.0, 28.0), (5.0 + extra / 2.0) * u, c);
        }
    }

    /// The figure is off the screen, towards `p`: a dot at the edge says where.
    fn pointer(&mut self, p: [f32; 2]) {
        let u = self.unit();
        let half = [self.screen[0] / 2.0, self.screen[1] / 2.0];
        let d = [p[0] - half[0], p[1] - half[1]];
        let edge = 36.0 * u;
        let k = ((half[0] - edge) / d[0].abs().max(1.0)).min((half[1] - edge) / d[1].abs().max(1.0));
        let at = [half[0] + d[0] * k, half[1] + d[1] * k];
        self.canvas.disc(at, 9.0 * u, BLACK);
        self.canvas.disc(at, 6.5 * u, FIGURE);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::cadrage::tests::flat;
    use crate::track::BREAK;

    #[derive(Default)]
    pub struct Sheet {
        pub lines: Vec<([f32; 2], [f32; 2], Colour)>,
        pub discs: Vec<([f32; 2], Colour)>,
        pub rings: Vec<([f32; 2], f32, Colour)>,
        pub texts: Vec<([f32; 2], String)>,
        pub rects: Vec<([f32; 4], Colour)>,
        pub images: Vec<([f32; 4], [f32; 4], Colour)>,
        pub atlas: Option<&'static Atlas>,
    }

    impl Canvas for Sheet {
        fn line(&mut self, a: [f32; 2], b: [f32; 2], colour: Colour, _: f32) {
            self.lines.push((a, b, colour));
        }
        fn disc(&mut self, centre: [f32; 2], _: f32, colour: Colour) {
            self.discs.push((centre, colour));
        }
        fn ring(&mut self, centre: [f32; 2], radius: f32, colour: Colour, _: f32) {
            self.rings.push((centre, radius, colour));
        }
        fn text(&mut self, at: [f32; 2], text: &str, _: f32, _: Colour) {
            self.texts.push((at, text.to_owned()));
        }
        fn rect(&mut self, place: [f32; 4], colour: Colour, _: f32) {
            self.rects.push((place, colour));
        }
        fn text_width(&self, text: &str, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.55
        }
        fn atlas(&self) -> Option<&'static Atlas> {
            self.atlas
        }
        fn image(&mut self, _: &Atlas, place: [f32; 4], from: [f32; 4], colour: Colour) {
            self.images.push((place, from, colour));
        }
    }

    impl Sheet {
        /// How many times a word was written.
        pub fn words(&self, word: &str) -> usize {
            self.texts.iter().filter(|t| t.1 == word).count()
        }
        pub fn of(&self, colour: Colour) -> Vec<([f32; 2], [f32; 2])> {
            let round = |p: [f32; 2]| p.map(|v| (v * 100.0).round() / 100.0);
            self.lines.iter().filter(|l| l.2 == colour).map(|l| (round(l.0), round(l.1))).collect()
        }
    }

    const SCREEN: [f32; 2] = [1920.0, 1200.0];

    fn spot(x: f32, t: u64, flags: u8) -> Spot {
        Spot { at: [x, 0.0, 0.0], t, mode: Mode::Foot, flags }
    }

    /// One pixel per metre, (0, 0) in the middle of the screen.
    fn draw(f: impl FnOnce(&mut Scene)) -> Sheet {
        let mut sheet = Sheet::default();
        f(&mut Scene { view: flat(0.0), screen: SCREEN, step: STEP, canvas: &mut sheet });
        sheet
    }

    #[test]
    fn the_whole_line_is_bright_and_stops_at_breaks() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 1, 0), spot(300.0, 2, BREAK), spot(400.0, 3, 0)];
        let sheet = draw(|scene| assert_eq!(scene.whole(&s), 2));
        assert_eq!(sheet.of(BRIGHT), [([960.0, 600.0], [1060.0, 600.0]), ([1260.0, 600.0], [1360.0, 600.0])]);
    }

    #[test]
    fn from_afar_small_steps_merge_into_one_unbroken_line() {
        let s: Vec<Spot> = (0..5000).map(|i| spot(i as f32 * 0.1, i, 0)).collect();
        let sheet = draw(|scene| { scene.whole(&s); });
        let lines = sheet.of(BRIGHT);
        assert!(lines.len() > 250 && lines.len() < 340, "{}", lines.len());
        assert!(lines.windows(2).all(|w| w[0].1 == w[1].0));
    }

    #[test]
    fn a_huge_history_seen_whole_is_drawn_with_longer_steps_that_settle() {
        // 200 000 points going round and round, 2.3 pixels apart.
        let s: Vec<Spot> = (0..200_000_u64)
            .map(|i| {
                let a = i as f32 * 0.01;
                Spot { at: [a.cos() * 230.0, a.sin() * 230.0, 0.0], t: i, mode: Mode::Car, flags: 0 }
            })
            .collect();
        let mut step = STEP;
        let mut drawn = Vec::new();
        for _ in 0..12 {
            let mut sheet = Sheet::default();
            drawn.push(Scene { view: flat(0.0), screen: SCREEN, step, canvas: &mut sheet }.whole(&s));
            step = next_step(step, drawn[drawn.len() - 1]);
        }
        assert!(drawn[0] > 190_000 && drawn[11] <= 40_000, "{drawn:?}");
        assert_eq!(drawn[10], drawn[11], "the line does not change from one frame to the next");
        assert_eq!((next_step(STEP, 10), next_step(3.0, 10)), (STEP, 2.0));
    }

    #[test]
    fn lines_are_cut_at_the_edges_and_those_outside_left_out() {
        let s = [spot(-1e7, 0, BREAK), spot(0.0, 1, 0), spot(5000.0, 2, 0), spot(6000.0, 3, 0)];
        let sheet = draw(|scene| assert_eq!(scene.whole(&s), 2));
        assert_eq!(sheet.of(BRIGHT), [([-40.0, 600.0], [960.0, 600.0]), ([960.0, 600.0], [1960.0, 600.0])]);
    }

    #[test]
    fn a_line_going_behind_the_camera_is_cut_there() {
        let mut view = flat(0.0);
        view.m[3] = -0.01; // the camera's plane is 100 m to the right
        let mut sheet = Sheet::default();
        let s = [spot(0.0, 0, BREAK), spot(200.0, 1, 0), spot(300.0, 2, 0)];
        let drawn = Scene { view, screen: SCREEN, step: STEP, canvas: &mut sheet }.whole(&s);
        assert_eq!(drawn, 1);
        assert!(sheet.lines.iter().all(|l| l.0.iter().chain(&l.1).all(|v| v.is_finite() && v.abs() < 3000.0)));
    }

    #[test]
    fn during_the_replay_the_way_done_is_faded_and_the_way_to_go_bright() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0), spot(300.0, 20_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        assert_eq!(sheet.of(FADED), [([960.0, 600.0], [1010.0, 600.0])]);
        assert_eq!(sheet.of(BRIGHT), [([1010.0, 600.0], [1060.0, 600.0]), ([1060.0, 600.0], [1260.0, 600.0])]);
        assert_eq!(sheet.discs[0].0.map(f32::round), [1010.0, 600.0], "the figure stands where the colours meet");
        // At the end everything is bright again and the figure is gone.
        let sheet = draw(|scene| { scene.replay(&s, &r, 20.0); });
        assert!(sheet.of(FADED).is_empty() && sheet.discs.is_empty());
    }

    #[test]
    fn a_jump_leaves_one_place_and_arrives_at_the_other_and_a_death_is_red() {
        for (flag, colour) in [(0, BRIGHT), (crate::track::DEATH, DEATH)] {
            let s = [spot(-200.0, 0, BREAK), spot(-100.0, 1_000, flag), spot(400.0, 1_000, BREAK), spot(500.0, 2_000, 0)];
            let r = Replay::new(&s, Some(1.0));
            let leaving = draw(|scene| { scene.replay(&s, &r, 1.0 + 0.9 * 0.25); });
            assert_eq!(leaving.rings[0].0, [860.0, 600.0]);
            assert_eq!(leaving.rings[0].2[..3], colour[..3]);
            assert_eq!(leaving.of(DEATH).is_empty(), flag == 0);
            let arriving = draw(|scene| { scene.replay(&s, &r, 1.0 + 0.9 * 0.75); });
            assert_eq!(arriving.rings[0].0, [1360.0, 600.0]);
            // No line joins the two places.
            assert!(leaving.of(BRIGHT).iter().chain(&arriving.of(FADED)).all(|l| l.1[0] <= 860.0 || l.0[0] >= 1360.0 || l.0 == l.1));
        }
    }

    #[test]
    fn a_figure_off_the_screen_shows_as_a_dot_at_the_edge() {
        let s = [spot(5000.0, 0, BREAK), spot(6000.0, 10_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        assert!(sheet.lines.is_empty());
        assert_eq!(sheet.discs.len(), 2);
        let [x, y] = sheet.discs[0].0;
        assert!(x > 1850.0 && x < 1920.0 && y == 600.0);
    }
}
