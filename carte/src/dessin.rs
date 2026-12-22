//! What is drawn on the map: the line, the figure, the effects. The bar is in `barre`.

use crate::barre::Atlas;
use crate::cadrage::{Clip, NEAR, View};
use crate::lecture::{Replay, Spot, Step};
use crate::track::Mode;
use crate::voile::Veil;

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
pub const BRIGHT: Colour = [0.15, 0.9, 1.0, 1.0];
/// The way already replayed: the same blue, see-through, without an edge
/// (it would show under the line). `Veil` draws each place once.
pub const FADED: Colour = [0.15, 0.9, 1.0, 0.45];
/// The dark edge of the line, the colour of the game's panels.
pub const EDGE: Colour = [0.125, 0.125, 0.173, 1.0];
const FIGURE: Colour = [1.0, 0.95, 0.8, 1.0];
const DEATH: Colour = [1.0, 0.2, 0.15, 1.0];
const BLACK: Colour = [0.0, 0.0, 0.0, 0.85];

/// On a screen 1080 high, like all sizes here but STEP.
const LINE: f32 = 3.6;
/// On each side of the line.
const EDGE_WIDTH: f32 = 1.1;
/// The cosine of a turn sharp enough to show a notch between two segments.
const SHARP: f32 = 0.9;
/// A point closer than this to the last one drawn is skipped, in pixels:
/// from afar, thousands of points fall on the same few pixels.
pub const STEP: f32 = 1.5;
const STEP_MAX: f32 = 12.0;
/// Lines and dots per frame VISE draws without slowing the game (20 000
/// lines took 5 to 7 ms on 21/12/2026).
const SHAPES_MAX: usize = 20_000;
/// The edge doubles the shapes. It goes above the first number of shapes and
/// comes back below the second: at the limit it does not blink.
const EDGE_MAX: (usize, usize) = (SHAPES_MAX, SHAPES_MAX * 3 / 4);

/// The step for the next frame: longer when too much was drawn, as a history
/// of tens of hours seen whole, and back when there is room.
pub fn next_step(step: f32, drawn: usize) -> f32 {
    if drawn > SHAPES_MAX {
        (step * 1.5).min(STEP_MAX)
    } else if drawn < SHAPES_MAX / 4 {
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
    /// The line has its edge: from one frame to the next, see EDGE_MAX.
    pub edged: bool,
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

/// A segment on the screen, in pixels.
pub type Stroke = ([f32; 2], [f32; 2]);

/// Where dots round the line: at both ends of each stretch, and at the sharp
/// turns, where two wide segments leave a notch.
fn dots(strokes: &[Stroke]) -> Vec<[f32; 2]> {
    let mut dots = Vec::new();
    let mut before: Option<Stroke> = None;
    for &(a, b) in strokes {
        match before {
            Some((from, to)) if to == a => {
                let (u, v) = ([to[0] - from[0], to[1] - from[1]], [b[0] - a[0], b[1] - a[1]]);
                if u[0] * v[0] + u[1] * v[1] < SHARP * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
                    dots.push(a);
                }
            }
            _ => dots.extend(before.map(|s| s.1).into_iter().chain([a])),
        }
        before = Some((a, b));
    }
    dots.extend(before.map(|s| s.1));
    dots
}

impl Scene<'_> {
    /// The line through the spots, and the two spots each segment joins.
    fn strokes(&self, spots: &[Spot]) -> (Vec<Stroke>, Vec<(usize, usize)>) {
        let mut strokes = Vec::new();
        let mut joins = Vec::new();
        let mut last: Option<(Clip, usize)> = None;
        for (i, spot) in spots.iter().enumerate() {
            let here = self.view.clip(spot.at, self.screen);
            let Some((before, start)) = last.filter(|_| spot.linked()) else {
                last = Some((here, i));
                continue;
            };
            // The part behind the camera is cut off.
            let k = (NEAR * 2.0 - before.w) / (here.w - before.w);
            let (a, b) = match (before.w > NEAR, here.w > NEAR) {
                (true, true) => (before, here),
                (true, false) => (before, before.towards(here, k)),
                (false, true) => (before.towards(here, k), here),
                (false, false) => {
                    last = Some((here, i));
                    continue;
                }
            };
            let (Some(a), Some(b)) = (a.pixel(), b.pixel()) else {
                last = Some((here, i));
                continue;
            };
            if (b[0] - a[0]).hypot(b[1] - a[1]) < self.step {
                continue; // `last` stays: small steps add up until they show
            }
            last = Some((here, i));
            if let Some(stroke) = cut(a, b, self.screen) {
                strokes.push(stroke);
                joins.push((start, i));
            }
        }
        (strokes, joins)
    }

    /// The line cut in two where the replay is: past the spot `from`, at
    /// `here` on the screen. The whole line is made first, then cut: the rest
    /// does not change shape as the figure moves on, and both parts end
    /// exactly under it.
    fn split(&self, spots: &[Spot], from: usize, here: Option<[f32; 2]>) -> (Vec<Stroke>, Vec<Stroke>) {
        let (mut done, joins) = self.strokes(spots);
        let mut to_go = done.split_off(joins.partition_point(|j| j.1 <= from));
        if let Some(&(start, _)) = joins.get(done.len())
            && start <= from
            && let (Some(here), Some(first)) = (here, to_go.first_mut())
        {
            let edge = |i: usize| (-MARGIN..=self.screen[i] + MARGIN).contains(&here[i]);
            if !(edge(0) && edge(1)) {
                // The figure is off the screen, on one side or the other of what shows.
                let (a, b) = *first;
                let past = (0..2).map(|i| (here[i] - b[i]) * (b[i] - a[i])).sum::<f32>() >= 0.0;
                if past {
                    done.push(to_go.remove(0));
                }
                return (done, to_go);
            }
            let before = (first.0, here);
            first.0 = here;
            if before.0 != before.1 {
                done.push(before);
            }
            if first.0 == first.1 {
                to_go.remove(0);
            }
        }
        (done, to_go)
    }

    /// Draws the bright line. The whole edge goes under the whole line: at a
    /// crossing, or on a road taken twice, no edge cuts the line. `others`
    /// is how many shapes the rest takes: too much goes without the edge.
    /// Returns how many shapes were drawn.
    fn ink(&mut self, strokes: &[Stroke], others: usize) -> usize {
        let u = self.unit();
        let dots = dots(strokes);
        let shapes = strokes.len() + dots.len();
        self.edged = (others + shapes) * 2 <= if self.edged { EDGE_MAX.0 } else { EDGE_MAX.1 };
        let edge = self.edged.then_some((EDGE, LINE + EDGE_WIDTH * 2.0));
        for (colour, width) in edge.into_iter().chain([(BRIGHT, LINE)]) {
            for &(a, b) in strokes {
                self.canvas.line(a, b, colour, width * u);
            }
            for &at in &dots {
                self.canvas.disc(at, width * u / 2.0, colour);
            }
        }
        if self.edged { shapes * 2 } else { shapes }
    }

    /// The whole track, bright.
    pub fn whole(&mut self, spots: &[Spot]) -> usize {
        let (line, _) = self.strokes(spots);
        self.ink(&line, 0)
    }

    /// The track with the replay `t` seconds after its start. Returns how
    /// many shapes were drawn.
    pub fn replay(&mut self, spots: &[Spot], replay: &Replay, t: f64) -> usize {
        let step = replay.at(spots, t);
        let (from, here) = match step {
            Step::Done => return self.whole(spots),
            Step::Move { from, at, .. } => (from, Some(at)),
            Step::Jump { from, .. } => (from, None),
        };
        let here = here.and_then(|at| self.view.clip(at, self.screen).pixel());
        let (done, to_go) = self.split(spots, from, here);
        let width = LINE * self.unit();
        for (a, b) in Veil::new(self.screen, MARGIN, width).add(&done) {
            self.canvas.line(a, b, FADED, width);
        }
        // On top: a road taken again later stays bright until the last time.
        let drawn = done.len() + self.ink(&to_go, done.len());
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
        // The two parts of the line meet under this base: nothing shows through.
        // Up to the ring when there is one, so no sliver of line shows in between.
        let base = if mode.on_foot() { 7.0 } else { 8.9 };
        self.canvas.disc(p, (base + EDGE_WIDTH) * u, EDGE);
        self.canvas.disc(p, base * u, BRIGHT);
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
        /// Where the dots of a colour are, from the left.
        pub fn dots(&self, colour: Colour) -> Vec<f32> {
            self.discs.iter().filter(|d| d.1 == colour).map(|d| d.0[0]).collect()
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
        f(&mut Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet });
        sheet
    }

    #[test]
    fn the_whole_line_is_bright_and_stops_at_breaks() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 1, 0), spot(300.0, 2, BREAK), spot(400.0, 3, 0)];
        let sheet = draw(|scene| { scene.whole(&s); });
        assert_eq!(sheet.of(BRIGHT), [([960.0, 600.0], [1060.0, 600.0]), ([1260.0, 600.0], [1360.0, 600.0])]);
        assert_eq!(sheet.dots(BRIGHT), [960.0, 1060.0, 1260.0, 1360.0], "round at both ends");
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
            drawn.push(Scene { view: flat(0.0), screen: SCREEN, step, edged: true, canvas: &mut sheet }.whole(&s));
            step = next_step(step, drawn[drawn.len() - 1]);
        }
        assert!(drawn[0] > 190_000 && drawn[11] <= 40_000, "{drawn:?}");
        assert_eq!(drawn[10], drawn[11], "the line does not change from one frame to the next");
        assert_eq!((next_step(STEP, 10), next_step(3.0, 10)), (STEP, 2.0));
    }

    #[test]
    fn lines_are_cut_at_the_edges_and_those_outside_left_out() {
        let s = [spot(-1e7, 0, BREAK), spot(0.0, 1, 0), spot(5000.0, 2, 0), spot(6000.0, 3, 0)];
        let sheet = draw(|scene| { scene.whole(&s); });
        assert_eq!(sheet.of(BRIGHT), [([-40.0, 600.0], [960.0, 600.0]), ([960.0, 600.0], [1960.0, 600.0])]);
    }

    #[test]
    fn a_line_going_behind_the_camera_is_cut_there() {
        let mut view = flat(0.0);
        view.m[3] = -0.01; // the camera's plane is 100 m to the right
        let mut sheet = Sheet::default();
        let s = [spot(0.0, 0, BREAK), spot(200.0, 1, 0), spot(300.0, 2, 0)];
        Scene { view, screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet }.whole(&s);
        assert_eq!(sheet.of(BRIGHT).len(), 1);
        assert!(sheet.lines.iter().all(|l| l.0.iter().chain(&l.1).all(|v| v.is_finite() && v.abs() < 3000.0)));
    }

    #[test]
    fn during_the_replay_the_way_done_is_faded_and_the_way_to_go_bright() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0), spot(300.0, 20_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        assert_eq!(sheet.of(FADED), [([960.0, 600.0], [1010.0, 600.0])]);
        assert_eq!(sheet.of(BRIGHT), [([1010.0, 600.0], [1060.0, 600.0]), ([1060.0, 600.0], [1260.0, 600.0])]);
        assert!(sheet.discs.iter().any(|d| d.1 == FIGURE && d.0[0].round() == 1010.0), "the figure stands where the colours meet");
        // At the end everything is bright again and the figure is gone.
        let sheet = draw(|scene| { scene.replay(&s, &r, 20.0); });
        assert!(sheet.of(FADED).is_empty() && !sheet.discs.iter().any(|d| d.1 == FIGURE));
    }

    #[test]
    fn the_way_done_is_under_the_edge_and_the_edge_under_the_line() {
        // Two roads that cross, the second half replayed.
        let up = |y: f32, t: u64, flags: u8| Spot { at: [50.0, y, 0.0], t, mode: Mode::Car, flags };
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0), up(-50.0, 10_000, BREAK), up(50.0, 20_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        let place = |c: Colour| {
            let at: Vec<usize> = (0..sheet.lines.len()).filter(|&i| sheet.lines[i].2 == c).collect();
            (at[0], at[at.len() - 1])
        };
        assert!(place(FADED).1 < place(EDGE).0 && place(EDGE).1 < place(BRIGHT).0);
        assert_eq!((BRIGHT[3], EDGE[3]), (1.0, 1.0), "nothing adds up where lines cross");
        assert_eq!(sheet.of(EDGE), sheet.of(BRIGHT));
    }

    #[test]
    fn both_parts_meet_at_the_figure_and_the_rest_keeps_its_shape() {
        // A winding road of small steps, seen from so far that points are skipped.
        let s: Vec<Spot> = (0..400_u64)
            .map(|i| Spot { at: [i as f32 - 200.0, (i as f32 * 0.07).sin() * 30.0, 0.0], t: i * 1000, mode: Mode::Car, flags: 0 })
            .collect();
        let r = Replay::new(&s, Some(1.0));
        for step in [STEP, STEP_MAX] {
            let mut sheet = Sheet::default();
            let scene = Scene { view: flat(0.0), screen: SCREEN, step, edged: true, canvas: &mut sheet };
            let whole = scene.strokes(&s).0;
            for i in 1..200 {
                let Step::Move { from, at, .. } = r.at(&s, i as f64 * 1.93) else { panic!("not moving") };
                let here = scene.view.clip(at, SCREEN).pixel().unwrap();
                let (done, to_go) = scene.split(&s, from, Some(here));
                // No hole: each part goes on from the one before, up to the figure and from it.
                let all: Vec<Stroke> = done.iter().chain(&to_go).copied().collect();
                assert!(all.windows(2).all(|w| w[0].1 == w[1].0));
                if to_go.is_empty() {
                    continue; // the last few pixels
                }
                assert_eq!((done.last().unwrap().1, to_go[0].0), (here, here));
                assert_eq!(to_go[1..], whole[whole.len() + 1 - to_go.len()..]);
            }
        }
    }

    #[test]
    fn a_figure_off_the_screen_leaves_the_way_done_as_it_is() {
        // One long straight road, wider than the screen.
        let s = [spot(-1500.0, 0, BREAK), spot(1500.0, 30_000, 0)];
        let mut sheet = Sheet::default();
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet };
        for (x, sizes) in [(-1400.0, (0, 1)), (0.0, (1, 1)), (1400.0, (1, 0))] {
            let here = scene.view.clip([x, 0.0, 0.0], SCREEN).pixel();
            let (done, to_go) = scene.split(&s, 0, here);
            assert_eq!((done.len(), to_go.len()), sizes, "figure at {x}");
        }
    }

    #[test]
    fn at_a_jump_the_line_is_cut_between_the_two_places() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 1, 0), spot(300.0, 2, BREAK), spot(400.0, 3, 0)];
        let mut sheet = Sheet::default();
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet };
        let (done, to_go) = scene.split(&s, 1, None);
        assert_eq!((done.len(), to_go.len(), to_go[0].0), (1, 1, [1260.0, 600.0]));
    }

    #[test]
    fn only_a_sharp_turn_is_rounded() {
        let at = |x: f32, y: f32| Spot { at: [x, y, 0.0], ..spot(0.0, 0, 0) };
        let mut sheet = Sheet::default();
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet };
        let count = |points: [Spot; 3]| dots(&scene.strokes(&points).0).len();
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(200.0, 10.0)]), 2);
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(100.0, 100.0)]), 3);
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(0.0, 0.0)]), 3);
    }

    #[test]
    fn a_very_long_line_goes_without_its_edge_and_does_not_blink() {
        let zigzag = |n: u64| -> Vec<Spot> {
            (0..n).map(|i| Spot { at: [(i % 2) as f32 * 50.0, 0.0, 0.0], t: i, mode: Mode::Car, flags: 0 }).collect()
        };
        let mut sheet = Sheet::default();
        let mut scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, canvas: &mut sheet };
        // Two shapes per point here: a segment and the dot of the turn.
        let edges: Vec<bool> = [4_000, 4_900, 5_100, 4_900, 4_000, 3_700, 4_900]
            .into_iter()
            .map(|n| {
                assert!(scene.whole(&zigzag(n)) <= SHAPES_MAX);
                scene.edged
            })
            .collect();
        assert_eq!(edges, [true, true, false, false, false, true, true]);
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
        assert_eq!(sheet.discs.len(), 2, "{:?}", sheet.discs);
        let [x, y] = sheet.discs[0].0;
        assert!(x > 1850.0 && x < 1920.0 && y == 600.0);
    }
}
