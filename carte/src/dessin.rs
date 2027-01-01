//! What is drawn on the map: the line, the figure, the effects. The bar is in `barre`.

use crate::barre::{self, Atlas, Words};
use crate::cadrage::{Clip, NEAR, View};
use crate::lecture::{Replay, Spot, Step, leaving};
use crate::track::Who;
use crate::vehicules::{self, Limb, Panel};
use crate::voile::Veil;
use std::f32::consts::PI;
use std::ops::Range;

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

/// Jason's blue, also for a way recorded before the character was.
pub const BLUE: Colour = [0.15, 0.9, 1.0, 1.0];
/// Lucia's pastel peach.
pub const PEACH: Colour = [1.0, 0.72, 0.56, 1.0];
/// How much shows of the way already replayed: the same colour, see-through,
/// without an edge (it would show under the line). `Veil` draws each place once.
/// Peach needs more: the roads and the towns of the map are pale.
const FADE: [f32; 2] = [0.45, 0.62];

/// The way still to go, and the whole line when nothing is replayed.
pub fn bright(who: Who) -> Colour {
    if who == Who::Lucia { PEACH } else { BLUE }
}

pub fn faded(who: Who) -> Colour {
    let [r, g, b, _] = bright(who);
    [r, g, b, FADE[usize::from(who == Who::Lucia)]]
}

/// The figure: the same colour, lighter, so it shows on its own line.
fn body(who: Who) -> Colour {
    let [r, g, b, _] = bright(who).map(|v| v + (1.0 - v) * 0.4);
    [r, g, b, 1.0]
}

/// The dark edge of the line, the colour of the game's panels.
pub const EDGE: Colour = [0.125, 0.125, 0.173, 1.0];
const DEATH: Colour = [1.0, 0.2, 0.15, 1.0];
/// The size of the figure.
const FIGURE: f32 = 1.25;
/// The radius of what it stands on.
const BASE: f32 = 7.0;
/// Where the figure breaks in two, from its feet.
const WAIST: f32 = 12.4;
/// A killed figure blinks this many times, both colours counted, before it
/// breaks at this part of the effect.
const BLINKS: f32 = 6.0;
const BREAKS_AT: f32 = 0.45;
const BLACK: Colour = [0.0, 0.0, 0.0, 0.85];

/// On a screen 1080 high, like all sizes here but STEP. Times `Scene::thick`.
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

/// The game's own panels on its map: the bar of the tabs, all along the top, and
/// the column of icons on the left. Left, top, right, bottom, in the units of
/// `barre`, measured on pictures of the game. The line goes under them, and
/// under the game's hints at the bottom right (`barre::hints_of_the_game`).
const TABS: f32 = 92.3;
const ICONS: [f32; 4] = [19.5, 110.0, 94.0, 622.0];
/// The figure needs this much room under the tabs, and this much beside the icons.
const HEAD: f32 = 40.0;
const SIDE: f32 = 16.0;

/// Where to draw, and with what view.
pub struct Scene<'a> {
    pub view: View,
    pub screen: [f32; 2],
    /// Shortest segment drawn, in pixels: STEP, or more (`next_step`).
    pub step: f32,
    /// The line has its edge: from one frame to the next, see EDGE_MAX.
    pub edged: bool,
    /// Times the usual width of the line. Its edge and the figure keep their size.
    pub thick: f32,
    /// Those of the game's language: its hints are as wide as its words.
    pub words: &'a Words,
    pub canvas: &'a mut dyn Canvas,
}

/// The part of a segment between two corners, from 0 to 1 along it.
fn between(a: [f32; 2], b: [f32; 2], low: [f32; 2], high: [f32; 2]) -> Option<(f32, f32)> {
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for i in 0..2 {
        let d = b[i] - a[i];
        for (p, q) in [(-d, a[i] - low[i]), (d, high[i] - a[i])] {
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
    (from <= to).then_some((from, to))
}

/// The place `k` of the way from `a` to `b`: exactly those at both ends.
fn part(a: [f32; 2], b: [f32; 2], k: f32) -> [f32; 2] {
    if k == 1.0 { b } else { [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k] }
}

/// The part of a segment inside the screen and its margin.
fn cut(a: [f32; 2], b: [f32; 2], screen: [f32; 2]) -> Option<Stroke> {
    let (from, to) = between(a, b, [-MARGIN; 2], screen.map(|side| side + MARGIN))?;
    Some((part(a, b, from), part(a, b, to)))
}

/// A segment on the screen, in pixels.
pub type Stroke = ([f32; 2], [f32; 2]);

/// The figure standing: its feet are at 0, its head at 28. `step`: how far apart the feet are.
fn limbs(who: Who, step: f32) -> Vec<Limb> {
    if who == Who::Lucia {
        vec![
            ([-3.0, 30.0], [-7.6, 29.6], 2.6),
            ([-7.6, 29.6], [-10.0, 25.0], 3.4),
            ([-10.0, 25.0], [-9.4 - step * 0.4, 19.0], 2.2),
            ([-1.8, 12.0], [-step - 1.8, 1.0], 3.0),
            ([1.8, 12.0], [step + 1.8, 1.0], 3.0),
            ([-1.9, 12.2], [1.9, 12.2], 4.4),
            ([0.0, 12.0], [0.0, 20.0], 3.8),
            ([-2.4, 20.6], [2.4, 20.6], 3.0),
            ([-3.4, 20.4], [-step - 5.6, 13.0], 2.2),
            ([3.4, 20.4], [step + 5.6, 13.0], 2.2),
        ]
    } else {
        vec![
            ([-2.0, 11.0], [-step - 2.2, 1.0], 3.8),
            ([2.0, 11.0], [step + 2.2, 1.0], 3.8),
            ([0.0, 12.5], [0.0, 18.5], 7.4),
            ([-4.4, 20.0], [4.4, 20.0], 4.6),
            ([-5.6, 20.0], [-step - 7.6, 12.0], 3.2),
            ([5.6, 20.0], [step + 7.6, 12.0], 3.2),
        ]
    }
}

/// Where dots round the line: at both ends of each stretch, and at the sharp
/// turns, where two wide segments leave a notch. Each with its segment.
fn dots(strokes: &[Stroke]) -> Vec<([f32; 2], usize)> {
    let mut dots = Vec::new();
    let mut before: Option<Stroke> = None;
    for (i, &(a, b)) in strokes.iter().enumerate() {
        match before {
            Some((from, to)) if to == a => {
                let (u, v) = ([to[0] - from[0], to[1] - from[1]], [b[0] - a[0], b[1] - a[1]]);
                if u[0] * v[0] + u[1] * v[1] < SHARP * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
                    dots.push((a, i));
                }
            }
            _ => dots.extend(before.map(|s| (s.1, i - 1)).into_iter().chain([(a, i)])),
        }
        before = Some((a, b));
    }
    dots.extend(before.map(|s| (s.1, strokes.len() - 1)));
    dots
}

/// The runs of segments of the same character.
fn runs(whos: &[Who]) -> Vec<Range<usize>> {
    let mut from = 0;
    whos.chunk_by(|a, b| a == b)
        .map(|run| {
            from += run.len();
            from - run.len()..from
        })
        .collect()
}

/// The line cut in two where the replay is.
struct Split {
    done: Vec<Stroke>,
    to_go: Vec<Stroke>,
    /// Who went each segment of the whole line. `done` has its first ones and
    /// `to_go` its last ones; the one under the figure can be in both.
    whos: Vec<Who>,
}

impl Split {
    fn whos_done(&self) -> &[Who] {
        &self.whos[..self.done.len()]
    }

    fn whos_to_go(&self) -> &[Who] {
        &self.whos[self.whos.len() - self.to_go.len()..]
    }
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
    fn split(&self, spots: &[Spot], from: usize, here: Option<[f32; 2]>) -> Split {
        let (mut done, joins) = self.strokes(spots);
        let whos = joins.iter().map(|j| spots[j.1].who).collect();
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
                return Split { done, to_go, whos };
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
        Split { done, to_go, whos }
    }

    /// The game's panels, in pixels: the tabs, the icons.
    fn panels_of_the_game(&self) -> [[f32; 4]; 2] {
        let u = barre::unit(self.screen);
        [[-MARGIN * 2.0, -MARGIN * 2.0, self.screen[0] + MARGIN * 2.0, TABS * u], ICONS.map(|v| v * u)]
    }

    /// The game's hints, in pixels. Those at the edge of the screen go on past it.
    fn hints_of_the_game(&self) -> impl Iterator<Item = [f32; 4]> + use<> {
        let [_, high] = self.screen;
        barre::hints_of_the_game(self.screen, self.words).into_iter().map(move |[left, top, right, bottom]| {
            [left, top, right + MARGIN * 2.0, if bottom >= high { bottom + MARGIN * 2.0 } else { bottom }]
        })
    }

    /// The line without what is under the game's panels: it ends, rounded, at
    /// their edge. Each piece with the segment it comes from.
    fn uncovered(&self, strokes: &[Stroke]) -> Vec<(Stroke, usize)> {
        let half = (LINE * self.thick / 2.0 + EDGE_WIDTH) * self.unit();
        let mut pieces: Vec<(Stroke, usize)> = strokes.iter().copied().zip(0..).collect();
        for [left, top, right, bottom] in self.panels_of_the_game().into_iter().chain(self.hints_of_the_game()) {
            let (low, high) = ([left - half, top - half], [right + half, bottom + half]);
            pieces = pieces
                .into_iter()
                .flat_map(|((a, b), i)| match between(a, b, low, high) {
                    None => [Some(((a, b), i)), None],
                    Some((from, to)) => {
                        [(from > 0.0).then(|| ((a, part(a, b, from)), i)), (to < 1.0).then(|| ((part(a, b, to), b), i))]
                    }
                })
                .flatten()
                .collect();
        }
        pieces
    }

    /// Draws the bright line, each segment in the colour of its character.
    /// The whole edge goes under the whole line: at a crossing, or on a road
    /// taken twice, no edge cuts the line. `others`
    /// is how many shapes the rest takes: too much goes without the edge.
    /// Returns how many shapes were drawn.
    fn ink(&mut self, strokes: &[Stroke], whos: &[Who], others: usize) -> usize {
        let u = self.unit();
        let (strokes, whos): (Vec<Stroke>, Vec<Who>) = self.uncovered(strokes).into_iter().map(|(s, i)| (s, whos[i])).unzip();
        let dots = dots(&strokes);
        let shapes = strokes.len() + dots.len();
        self.edged = (others + shapes) * 2 <= if self.edged { EDGE_MAX.0 } else { EDGE_MAX.1 };
        let line = LINE * self.thick;
        let edge = self.edged.then_some((Some(EDGE), line + EDGE_WIDTH * 2.0));
        for (colour, width) in edge.into_iter().chain([(None, line)]) {
            let colour = |i: usize| colour.unwrap_or_else(|| bright(whos[i]));
            let mut dots = dots.iter().peekable();
            // Run by run: where the two characters crossed, the last one is on top.
            for run in runs(&whos) {
                for i in run.clone() {
                    self.canvas.line(strokes[i].0, strokes[i].1, colour(i), width * u);
                }
                while let Some(&(at, i)) = dots.next_if(|d| d.1 < run.end) {
                    self.canvas.disc(at, width * u / 2.0, colour(i));
                }
            }
        }
        if self.edged { shapes * 2 } else { shapes }
    }

    /// The whole track, bright.
    pub fn whole(&mut self, spots: &[Spot]) -> usize {
        let (line, joins) = self.strokes(spots);
        let whos: Vec<Who> = joins.iter().map(|j| spots[j.1].who).collect();
        self.ink(&line, &whos, 0)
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
        let line = self.split(spots, from, here);
        let width = LINE * self.thick * self.unit();
        let mut veil = Veil::new(self.screen, MARGIN, width);
        // From the last run back: on a road both characters took, the last one shows.
        for run in runs(line.whos_done()).into_iter().rev() {
            let colour = faded(line.whos[run.start]);
            for ((a, b), _) in self.uncovered(&veil.add(&line.done[run])) {
                self.canvas.line(a, b, colour, width);
            }
        }
        // On top: a road taken again later stays bright until the last time.
        let drawn = line.done.len() + self.ink(&line.to_go, line.whos_to_go(), line.done.len());
        match step {
            Step::Move { at, .. } => {
                if let Some(p) = self.view.clip(at, self.screen).pixel() {
                    let (who, to) = (spots[from].who, spots[from + 1]);
                    if self.inside(p) {
                        self.base(p, self.unit(), who, body(who));
                        if let Some(kind) = vehicules::kind(to.mode, to.vehicle) {
                            // The map can be turned: east is not always on the right.
                            let beside = self.view.clip([at[0] + 1.0, at[1], at[2]], self.screen).pixel();
                            let right = beside.is_none_or(|b| b[0] >= p[0]) == to.east;
                            self.vehicle(p, kind, who, right, t as f32);
                        } else {
                            // The legs swing.
                            self.person(p, self.unit(), (t * 9.0).sin() as f32, who, body(who), None);
                        }
                    } else {
                        self.pointer(p, body(who));
                    }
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

    /// The figure shows at `p`: on the screen, and clear of the game's panels.
    fn inside(&self, p: [f32; 2]) -> bool {
        let u = self.unit();
        let [tabs, icons] = self.panels_of_the_game();
        let covered = std::iter::once(icons).chain(self.hints_of_the_game()).any(|[left, top, right, bottom]| {
            (left - SIDE * u..right + SIDE * u).contains(&p[0]) && (top..bottom + HEAD * u).contains(&p[1])
        });
        (0.0..=self.screen[0]).contains(&p[0]) && (tabs[3] + HEAD * u..=self.screen[1]).contains(&p[1]) && !covered
    }

    /// First the figure vanishes where it was, then it comes back where it
    /// goes on from. Killed, it blinks red and breaks in two. When the other
    /// character takes over nobody travelled: one leaves, the other comes,
    /// without the rings.
    fn jump(&mut self, from: Spot, to: Spot, k: f32, death: bool) {
        let share = leaving(death);
        let leaves = k < share;
        let part = if leaves { k / share } else { (k - share) / (1.0 - share) };
        let spot = if leaves { from } else { to };
        let Some(p) = self.view.clip(spot.at, self.screen).pixel().filter(|&p| self.inside(p)) else { return };
        let u = self.unit();
        if death && leaves {
            return self.death(p, spot.who, part);
        }
        // The ring opens and fades as it leaves, and closes on the new place.
        let open = if leaves { part } else { 1.0 - part };
        if !from.hands_over(&to) {
            self.rings(p, open, bright(spot.who));
        }
        self.base(p, (1.0 - open) * u, spot.who, body(spot.who));
        self.person(p, (1.0 - open) * u, 0.0, spot.who, body(spot.who), None);
    }

    fn rings(&mut self, p: [f32; 2], open: f32, [r, g, b, _]: Colour) {
        let u = self.unit();
        let colour = [r, g, b, 1.0 - open * 0.8];
        self.canvas.ring(p, (6.0 + 44.0 * open) * u, colour, 4.0 * u);
        self.canvas.ring(p, (3.0 + 24.0 * open) * u, colour, 2.0 * u);
    }

    /// Killed at `p`; `part` goes from 0 to 1.
    fn death(&mut self, p: [f32; 2], who: Who, part: f32) {
        let u = self.unit();
        if part < BREAKS_AT {
            // Red first, then its own colour, and so on; red when it breaks.
            let red = ((part / BREAKS_AT * BLINKS) as u32).is_multiple_of(2);
            let colour = if red { DEATH } else { body(who) };
            self.base(p, u, who, colour);
            return self.person(p, u, 0.0, who, colour, None);
        }
        let fall = (part - BREAKS_AT) / (1.0 - BREAKS_AT);
        self.rings(p, fall, DEATH);
        // The two halves fall, lie there, then shrink away.
        let size = ((1.0 - fall) / 0.25).min(1.0) * u;
        self.base(p, size, who, DEATH);
        self.person(p, size, 0.0, who, DEATH, Some((fall / 0.6).min(1.0)));
    }

    /// The vehicle at `p`, in the colour of who drives it, and who drives it
    /// where that shows. `right`: which side it goes on the screen. It moves
    /// with `t`, the seconds of the replay: paused, it stands still.
    fn vehicle(&mut self, p: [f32; 2], kind: vehicules::Kind, who: Who, right: bool, t: f32) {
        let u = self.unit() * FIGURE;
        let side = if right { u } else { -u };
        let lift = vehicules::lift(kind, t);
        let ground = move |[x, y]: [f32; 2]| [p[0] + x * side, p[1] - y * u];
        let at = move |[x, y]: [f32; 2]| ground([x, y + lift]);
        let (colour, d) = (body(who), vehicules::drawing(kind));
        let short = (1.0 - vehicules::blade(t)) / 2.0;
        let blades: Vec<Limb> = d
            .blades
            .iter()
            .map(|&(a, b, width)| {
                let part = |k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
                (part(short), part(1.0 - short), width)
            })
            .collect();
        if d.inside {
            self.rider(&d, at, u, who);
        }
        for (extra, c) in [(3.0, BLACK), (0.0, colour)] {
            // The wheels first: the body hides their top.
            for &(x, r) in d.wheels {
                if d.open_wheels {
                    self.canvas.ring(ground([x, r]), (r + extra / 2.0) * u, c, (1.8 + extra) * u);
                } else if extra > 0.0 {
                    self.canvas.disc(ground([x, r]), (r + extra / 2.0) * u, c);
                }
            }
            self.panels(d.panels, at, extra, u, c);
            self.limbs(d.body, at, extra, u, c);
            self.limbs(&blades, at, extra, u, c);
        }
        self.panels(d.windows, at, 0.0, u, EDGE);
        if !d.open_wheels {
            for &(x, r) in d.wheels {
                self.canvas.disc(ground([x, r]), r * u, EDGE);
                self.canvas.disc(ground([x, r]), r * 0.5 * u, colour);
            }
        }
        if !d.inside {
            self.rider(&d, at, u, who);
        }
    }

    fn rider(&mut self, d: &vehicules::Drawing, at: impl Fn([f32; 2]) -> [f32; 2], u: f32, who: Who) {
        let Some([x, y]) = d.seat else { return };
        let (limbs, head) = vehicules::rider(who);
        let limbs = if d.inside { &limbs[..limbs.len() - vehicules::LEG] } else { limbs };
        let sits = |[a, b]: [f32; 2]| at([x + a, y + b]);
        for (extra, c) in [(3.0, BLACK), (0.0, body(who))] {
            self.limbs(limbs, sits, extra, u, c);
            self.canvas.disc(sits(head), (4.4 + extra / 2.0) * u, c);
        }
    }

    /// Boxes with round corners, `extra` wider and higher.
    fn panels(&mut self, panels: &[Panel], at: impl Fn([f32; 2]) -> [f32; 2], extra: f32, u: f32, colour: Colour) {
        for &([left, bottom, right, top], round) in panels {
            let (a, b, more) = (at([left, top]), at([right, bottom]), extra / 2.0 * u);
            let place = [a[0].min(b[0]) - more, a[1] - more, (b[0] - a[0]).abs() + more * 2.0, b[1] - a[1] + more * 2.0];
            self.canvas.rect(place, colour, round * u + more);
        }
    }

    /// Strokes with round ends, each `extra` wider.
    fn limbs(&mut self, limbs: &[Limb], at: impl Fn([f32; 2]) -> [f32; 2], extra: f32, u: f32, colour: Colour) {
        for &(a, b, width) in limbs {
            self.canvas.line(at(a), at(b), colour, (width + extra) * u);
            for end in [a, b] {
                self.canvas.disc(at(end), (width + extra) / 2.0 * u, colour);
            }
        }
    }

    /// What the figure stands on. The two parts of the line meet under it:
    /// nothing shows through.
    fn base(&mut self, p: [f32; 2], u: f32, who: Who, colour: Colour) {
        let u = u * FIGURE;
        if u < 0.1 {
            return;
        }
        self.canvas.disc(p, (BASE + EDGE_WIDTH) * u, EDGE);
        self.canvas.disc(p, BASE * u, if colour == DEATH { DEATH } else { bright(who) });
    }

    /// Jason with wide shoulders, or Lucia, slimmer, her hair tied behind.
    /// `broken`: in two at the waist, from 0, still in one piece, to 1, on
    /// the ground.
    fn person(&mut self, p: [f32; 2], u: f32, swing: f32, who: Who, colour: Colour, broken: Option<f32>) {
        let u = u * FIGURE;
        if u < 0.1 {
            return;
        }
        let limbs = limbs(who, swing * 5.0);
        let halves: &[Option<bool>] = if broken.is_some() { &[Some(false), Some(true)] } else { &[None] };
        for &half in halves {
            // Where a point of the figure goes: the top falls to the right, the legs to the left.
            let at = |[x, y]: [f32; 2]| {
                let (x, y) = match (half, broken) {
                    (Some(top), Some(k)) => {
                        let fall = k * k;
                        let (turn, pivot, shift) = if top {
                            (1.45 * fall, WAIST, [2.0 * k + 5.0 * fall, 5.0 * (k * PI).sin() - 9.0 * fall])
                        } else {
                            (-1.2 * fall, 0.0, [-2.0 * fall, 1.5 * fall])
                        };
                        let (sin, cos) = turn.sin_cos();
                        let y = y - pivot;
                        (x * cos + y * sin + shift[0], y * cos - x * sin + pivot + shift[1])
                    }
                    _ => (x, y),
                };
                [p[0] + x * u, p[1] - y * u]
            };
            // A dark edge under the whole figure first, so it shows on any map.
            for (extra, c) in [(3.0, BLACK), (0.0, colour)] {
                for &(a, b, width) in limbs.iter().filter(|l| half.is_none_or(|top| top == (l.0[1].max(l.1[1]) > WAIST))) {
                    self.limbs(&[(a, b, width)], at, extra, u, c);
                }
                if half != Some(false) {
                    self.canvas.disc(at([0.0, 28.0]), (5.0 + extra / 2.0) * u, c);
                }
            }
        }
    }

    /// The figure is off the screen or under a panel, towards `p`: a dot at the edge says where.
    fn pointer(&mut self, p: [f32; 2], colour: Colour) {
        let u = self.unit();
        let half = [self.screen[0] / 2.0, self.screen[1] / 2.0];
        let d = [p[0] - half[0], p[1] - half[1]];
        let edge = 36.0 * u;
        // Beside the game's panels, not on them.
        let [tabs, icons] = self.panels_of_the_game();
        let across = half[0] - if d[0] < 0.0 { icons[2] + SIDE * u } else { edge };
        let along = half[1] - if d[1] < 0.0 { tabs[3] + HEAD * u } else { edge };
        let k = (across / d[0].abs().max(1.0)).min(along / d[1].abs().max(1.0)).min(1.0);
        let mut at = [half[0] + d[0] * k, half[1] + d[1] * k];
        let side = SIDE * u;
        for [left, top, right, bottom] in self.hints_of_the_game() {
            if let Some((from, _)) = between(half, at, [left - side, top - side], [right + side, bottom + side]) {
                at = part(half, at, from);
            }
        }
        self.canvas.disc(at, 9.0 * u, BLACK);
        self.canvas.disc(at, 6.5 * u, colour);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::cadrage::tests::flat;
    use crate::track::{BREAK, Mode};

    #[derive(Default)]
    pub struct Sheet {
        pub lines: Vec<([f32; 2], [f32; 2], Colour)>,
        /// The width of each line.
        pub widths: Vec<f32>,
        pub discs: Vec<([f32; 2], Colour)>,
        pub rings: Vec<([f32; 2], f32, Colour)>,
        pub texts: Vec<([f32; 2], String)>,
        pub rects: Vec<([f32; 4], Colour)>,
        pub images: Vec<([f32; 4], [f32; 4], Colour)>,
        pub atlas: Option<&'static Atlas>,
    }

    impl Canvas for Sheet {
        fn line(&mut self, a: [f32; 2], b: [f32; 2], colour: Colour, width: f32) {
            self.lines.push((a, b, colour));
            self.widths.push(width);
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
        Spot { at: [x, 0.0, 0.0], t, mode: Mode::Foot, flags, who: Who::Unknown, vehicle: Default::default(), east: true }
    }

    /// One pixel per metre, (0, 0) in the middle of the screen.
    fn draw(f: impl FnOnce(&mut Scene)) -> Sheet {
        let mut sheet = Sheet::default();
        f(&mut Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet });
        sheet
    }

    #[test]
    fn the_whole_line_is_bright_and_stops_at_breaks() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 1, 0), spot(300.0, 2, BREAK), spot(400.0, 3, 0)];
        let sheet = draw(|scene| { scene.whole(&s); });
        assert_eq!(sheet.of(BLUE), [([960.0, 600.0], [1060.0, 600.0]), ([1260.0, 600.0], [1360.0, 600.0])]);
        assert_eq!(sheet.dots(BLUE), [960.0, 1060.0, 1260.0, 1360.0], "round at both ends");
    }

    #[test]
    fn the_line_thickens_before_and_after_the_figure_and_nothing_else_does() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let widths = |thick: f32| {
            let mut sheet = Sheet::default();
            Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick, words: &barre::ENGLISH, canvas: &mut sheet }.replay(&s, &r, 5.0);
            sheet.widths
        };
        // In this order: the way done, the edge of the rest, the rest, the figure.
        let (thin, usual, thick) = (widths(0.5), widths(1.0), widths(2.0));
        let u = SCREEN[1] / 1080.0;
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        for (got, times) in [(&thin, 0.5), (&usual, 1.0), (&thick, 2.0)] {
            assert!(near(got[0], LINE * times * u) && near(got[2], LINE * times * u), "{got:?}");
            assert!(near(got[1], (LINE * times + EDGE_WIDTH * 2.0) * u), "{got:?}");
            assert!(got.len() > 3 && got[3..] == usual[3..]);
        }
    }

    #[test]
    fn from_afar_small_steps_merge_into_one_unbroken_line() {
        let s: Vec<Spot> = (0..5000).map(|i| spot(i as f32 * 0.1, i, 0)).collect();
        let sheet = draw(|scene| { scene.whole(&s); });
        let lines = sheet.of(BLUE);
        assert!(lines.len() > 250 && lines.len() < 340, "{}", lines.len());
        assert!(lines.windows(2).all(|w| w[0].1 == w[1].0));
    }

    #[test]
    fn a_huge_history_seen_whole_is_drawn_with_longer_steps_that_settle() {
        // 200 000 points going round and round, 2.3 pixels apart.
        let s: Vec<Spot> = (0..200_000_u64)
            .map(|i| {
                let a = i as f32 * 0.01;
                Spot { at: [a.cos() * 230.0, a.sin() * 230.0, 0.0], t: i, mode: Mode::Car, flags: 0, who: Who::Unknown, vehicle: Default::default(), east: true }
            })
            .collect();
        let mut step = STEP;
        let mut drawn = Vec::new();
        for _ in 0..12 {
            let mut sheet = Sheet::default();
            drawn.push(Scene { view: flat(0.0), screen: SCREEN, step, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet }.whole(&s));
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
        // Under the game's icons it does not show.
        let (left, right) = (19.5 - HALF, 94.0 + HALF);
        let near = |a: f32, b: f32| (a - b).abs() < 0.02;
        let lines = sheet.of(BLUE);
        assert_eq!((lines.len(), lines[0].0, lines[1].1, lines[2]), (3, [-40.0, 600.0], [960.0, 600.0], ([960.0, 600.0], [1960.0, 600.0])));
        assert!(near(lines[0].1[0], left) && near(lines[1].0[0], right), "{lines:?}");
    }

    /// Half of the line and its edge, on SCREEN.
    const HALF: f32 = (LINE / 2.0 + EDGE_WIDTH) * SCREEN[1] / 1080.0;

    fn at(x: f32, y: f32, t: u64, flags: u8) -> Spot {
        Spot { at: [x, y, 0.0], ..spot(0.0, t, flags) }
    }

    #[test]
    fn the_line_never_covers_the_tabs_nor_the_icons_of_the_game() {
        // Up through the tabs, along them, back down, then slantwise through the icons.
        let s = [at(0.0, 0.0, 0, BREAK), at(100.0, 590.0, 10_000, 0), at(400.0, 580.0, 20_000, 0), at(500.0, 0.0, 30_000, 0), at(-960.0, 400.0, 40_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let u = barre::unit(SCREEN);
        for t in [None, Some(5.0), Some(15.0), Some(35.0), Some(39.9)] {
            for thick in [0.5, 1.0, 2.0] {
                let mut sheet = Sheet::default();
                let mut scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick, words: &barre::ENGLISH, canvas: &mut sheet };
                match t {
                    None => scene.whole(&s),
                    Some(t) => scene.replay(&s, &r, t),
                };
                assert!(sheet.lines.len() > 3);
                let half = (LINE * thick / 2.0 + EDGE_WIDTH) * SCREEN[1] / 1080.0 - 0.01;
                for &(a, b, colour) in sheet.lines.iter().filter(|l| [BLUE, EDGE, faded(Who::Unknown)].contains(&l.2)) {
                    for k in 0..=1000 {
                        let [x, y] = part(a, b, k as f32 / 1000.0);
                        assert!(y >= TABS * u + half, "{colour:?} over the tabs at {x}, {y}");
                        let icons = x > ICONS[0] * u - half && x < ICONS[2] * u + half && y > ICONS[1] * u - half && y < ICONS[3] * u + half;
                        assert!(!icons, "{colour:?} over the icons at {x}, {y}");
                    }
                }
            }
        }
        // It goes right up to them.
        let sheet = draw(|scene| { scene.whole(&s); });
        let top = sheet.of(BLUE).iter().flat_map(|l| [l.0[1], l.1[1]]).fold(f32::MAX, f32::min);
        assert!((top - TABS * u - HALF).abs() < 0.02, "{top}");
        assert!(sheet.discs.iter().any(|d| (d.0[1] - top).abs() < 0.02), "and ends rounded there");
    }

    #[test]
    fn a_figure_under_a_panel_of_the_game_shows_as_a_dot_beside_it() {
        // One pixel per metre: 560 up is under the tabs, 900 left under the icons.
        for (x, y) in [(0.0, 560.0), (-900.0, 300.0)] {
            let s = [at(x - 5.0, y, 0, BREAK), at(x + 5.0, y, 10_000, 0)];
            let r = Replay::new(&s, Some(1.0));
            let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
            assert!(sheet.lines.is_empty(), "{:?}", sheet.lines);
            assert_eq!(sheet.discs.len(), 2, "{:?}", sheet.discs);
            let [x, y] = sheet.discs[0].0;
            assert!(y - 10.0 > TABS && !(x - 10.0 < ICONS[2] && y < ICONS[3]), "{x}, {y}");
        }
    }

    #[test]
    fn the_line_never_covers_the_hints_of_the_game_and_goes_right_up_to_them() {
        // Along each of the five lines, then slantwise through all of them.
        for words in [&barre::ENGLISH, &barre::FRENCH] {
            let hints = barre::hints_of_the_game(SCREEN, words);
            for [left, top, _, bottom] in hints {
                let y = SCREEN[1] / 2.0 - (top + bottom) / 2.0;
                let s = [at(0.0, y, 0, BREAK), at(959.0, y, 10_000, 0), at(400.0, -599.0, 20_000, 0), at(950.0, -200.0, 30_000, 0)];
                let r = Replay::new(&s, Some(1.0));
                for t in [None, Some(5.0), Some(15.0), Some(29.9)] {
                    let mut sheet = Sheet::default();
                    let mut scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words, canvas: &mut sheet };
                    match t {
                        None => scene.whole(&s),
                        Some(t) => scene.replay(&s, &r, t),
                    };
                    for &(a, b, colour) in sheet.lines.iter().filter(|l| [BLUE, EDGE, faded(Who::Unknown)].contains(&l.2)) {
                        for k in 0..=1000 {
                            let [x, y] = part(a, b, k as f32 / 1000.0);
                            let over = hints.iter().any(|h| x > h[0] - HALF + 0.02 && y > h[1] - HALF + 0.02 && y < h[3] + HALF - 0.02);
                            assert!(!over, "{colour:?} over the hints at {x}, {y}");
                        }
                    }
                    if t.is_none() {
                        let level = SCREEN[1] / 2.0 - y;
                        let end = sheet.of(BLUE).iter().filter(|l| (l.0[1] - level).abs() < 0.02 && (l.1[1] - level).abs() < 0.02).map(|l| l.1[0]).fold(0.0, f32::max);
                        assert!(end <= left - HALF + 0.02 && end > left - 110.0, "{end} for {left}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_figure_under_the_hints_of_the_game_shows_as_a_dot_beside_them() {
        for (x, y) in [(900.0, -555.0), (800.0, -500.0), (900.0, -360.0), (5000.0, -3000.0)] {
            let s = [at(x - 5.0, y, 0, BREAK), at(x + 5.0, y, 10_000, 0)];
            let r = Replay::new(&s, Some(1.0));
            let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
            assert_eq!(sheet.discs.len(), 2, "{:?}", sheet.discs);
            let [x, y] = sheet.discs[0].0;
            let over = barre::hints_of_the_game(SCREEN, &barre::ENGLISH).iter().any(|h| x + 10.0 > h[0] && y + 10.0 > h[1] && y - 10.0 < h[3]);
            assert!(!over && x < SCREEN[0] && y < SCREEN[1], "{x}, {y}");
        }
    }

    #[test]
    fn a_line_going_behind_the_camera_is_cut_there() {
        let mut view = flat(0.0);
        view.m[3] = -0.01; // the camera's plane is 100 m to the right
        let mut sheet = Sheet::default();
        let s = [spot(0.0, 0, BREAK), spot(200.0, 1, 0), spot(300.0, 2, 0)];
        Scene { view, screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet }.whole(&s);
        assert_eq!(sheet.of(BLUE).len(), 1);
        assert!(sheet.lines.iter().all(|l| l.0.iter().chain(&l.1).all(|v| v.is_finite() && v.abs() < 3000.0)));
    }

    #[test]
    fn during_the_replay_the_way_done_is_faded_and_the_way_to_go_bright() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0), spot(300.0, 20_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        assert_eq!(sheet.of(faded(Who::Unknown)), [([960.0, 600.0], [1010.0, 600.0])]);
        assert_eq!(sheet.of(BLUE), [([1010.0, 600.0], [1060.0, 600.0]), ([1060.0, 600.0], [1260.0, 600.0])]);
        assert!(sheet.discs.iter().any(|d| d.1 == body(Who::Unknown) && d.0[0].round() == 1010.0), "the figure stands where the colours meet");
        // At the end everything is bright again and the figure is gone.
        let sheet = draw(|scene| { scene.replay(&s, &r, 20.0); });
        assert!(sheet.of(faded(Who::Unknown)).is_empty() && !sheet.discs.iter().any(|d| d.1 == body(Who::Unknown)));
    }

    #[test]
    fn the_way_done_is_under_the_edge_and_the_edge_under_the_line() {
        // Two roads that cross, the second half replayed.
        let up = |y: f32, t: u64, flags: u8| Spot { at: [50.0, y, 0.0], t, mode: Mode::Car, flags, who: Who::Unknown, vehicle: Default::default(), east: true };
        let s = [spot(0.0, 0, BREAK), spot(100.0, 10_000, 0), up(-50.0, 10_000, BREAK), up(50.0, 20_000, 0)];
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, 5.0); });
        let place = |c: Colour| {
            let at: Vec<usize> = (0..sheet.lines.len()).filter(|&i| sheet.lines[i].2 == c).collect();
            (at[0], at[at.len() - 1])
        };
        assert!(place(faded(Who::Unknown)).1 < place(EDGE).0 && place(EDGE).1 < place(BLUE).0);
        assert_eq!((BLUE[3], EDGE[3]), (1.0, 1.0), "nothing adds up where lines cross");
        assert_eq!(sheet.of(EDGE), sheet.of(BLUE));
    }

    #[test]
    fn both_parts_meet_at_the_figure_and_the_rest_keeps_its_shape() {
        // A winding road of small steps, seen from so far that points are skipped.
        let s: Vec<Spot> = (0..400_u64)
            .map(|i| Spot { at: [i as f32 - 200.0, (i as f32 * 0.07).sin() * 30.0, 0.0], t: i * 1000, mode: Mode::Car, flags: 0, who: Who::Unknown, vehicle: Default::default(), east: true })
            .collect();
        let r = Replay::new(&s, Some(1.0));
        for step in [STEP, STEP_MAX] {
            let mut sheet = Sheet::default();
            let scene = Scene { view: flat(0.0), screen: SCREEN, step, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet };
            let whole = scene.strokes(&s).0;
            for i in 1..200 {
                let Step::Move { from, at, .. } = r.at(&s, i as f64 * 1.93) else { panic!("not moving") };
                let here = scene.view.clip(at, SCREEN).pixel().unwrap();
                let Split { done, to_go, .. } = scene.split(&s, from, Some(here));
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
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet };
        for (x, sizes) in [(-1400.0, (0, 1)), (0.0, (1, 1)), (1400.0, (1, 0))] {
            let here = scene.view.clip([x, 0.0, 0.0], SCREEN).pixel();
            let Split { done, to_go, .. } = scene.split(&s, 0, here);
            assert_eq!((done.len(), to_go.len()), sizes, "figure at {x}");
        }
    }

    #[test]
    fn at_a_jump_the_line_is_cut_between_the_two_places() {
        let s = [spot(0.0, 0, BREAK), spot(100.0, 1, 0), spot(300.0, 2, BREAK), spot(400.0, 3, 0)];
        let mut sheet = Sheet::default();
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet };
        let Split { done, to_go, .. } = scene.split(&s, 1, None);
        assert_eq!((done.len(), to_go.len(), to_go[0].0), (1, 1, [1260.0, 600.0]));
    }

    #[test]
    fn only_a_sharp_turn_is_rounded() {
        let at = |x: f32, y: f32| Spot { at: [x, y, 0.0], ..spot(0.0, 0, 0) };
        let mut sheet = Sheet::default();
        let scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet };
        let count = |points: [Spot; 3]| dots(&scene.strokes(&points).0).len();
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(200.0, 10.0)]), 2);
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(100.0, 100.0)]), 3);
        assert_eq!(count([at(0.0, 0.0), at(100.0, 0.0), at(0.0, 0.0)]), 3);
    }

    #[test]
    fn a_very_long_line_goes_without_its_edge_and_does_not_blink() {
        let zigzag = |n: u64| -> Vec<Spot> {
            (0..n).map(|i| Spot { at: [(i % 2) as f32 * 50.0, 0.0, 0.0], t: i, mode: Mode::Car, flags: 0, who: Who::Unknown, vehicle: Default::default(), east: true }).collect()
        };
        let mut sheet = Sheet::default();
        let mut scene = Scene { view: flat(0.0), screen: SCREEN, step: STEP, edged: true, thick: 1.0, words: &barre::ENGLISH, canvas: &mut sheet };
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
    fn a_jump_leaves_one_place_and_arrives_at_the_other() {
        for flag in [0, crate::track::DEATH] {
            let s = [spot(-200.0, 0, BREAK), spot(-100.0, 1_000, flag), spot(400.0, 1_000, BREAK), spot(500.0, 2_000, 0)];
            let r = Replay::new(&s, Some(1.0));
            let long = r.length() - 2.0;
            let leaving = draw(|scene| { scene.replay(&s, &r, 1.0 + long * 0.4); });
            assert_eq!(leaving.rings[0].0, [860.0, 600.0]);
            assert_eq!(leaving.rings[0].2[..3], if flag == 0 { BLUE } else { DEATH }[..3]);
            assert_eq!(leaving.of(DEATH).is_empty(), flag == 0);
            let arriving = draw(|scene| { scene.replay(&s, &r, 1.0 + long * 0.9); });
            assert_eq!((arriving.rings[0].0, &arriving.rings[0].2[..3]), ([1360.0, 600.0], &BLUE[..3]));
            assert!(arriving.of(DEATH).is_empty());
            // No line joins the two places.
            assert!(leaving.of(BLUE).iter().chain(&arriving.of(faded(Who::Unknown))).all(|l| l.1[0] <= 860.0 || l.0[0] >= 1360.0 || l.0 == l.1));
        }
    }

    #[test]
    fn a_killed_figure_blinks_red_then_breaks_in_two_and_is_gone() {
        for who in [Who::Jason, Who::Lucia] {
            let at = |part: f32| draw(|scene| scene.death([960.0, 600.0], who, part));
            let red: Vec<bool> = (0..6).map(|i| !at((i as f32 + 0.5) / BLINKS * BREAKS_AT).of(DEATH).is_empty()).collect();
            assert_eq!(red, [true, false, true, false, true, false]);
            // It breaks from where it stood: nothing leaps.
            let whole = draw(|scene| scene.person([960.0, 600.0], scene.unit(), 0.0, who, DEATH, None));
            let mut first = at(BREAKS_AT).of(DEATH);
            let mut standing = whole.of(DEATH);
            let order = |a: &Stroke, b: &Stroke| a.partial_cmp(b).unwrap();
            first.sort_by(order);
            standing.sort_by(order);
            assert_eq!(first, standing);
            // On the ground: the head on one side, the feet on the other.
            let down = at(BREAKS_AT + (1.0 - BREAKS_AT) * 0.65);
            let xs = down.dots(DEATH);
            let (left, right) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(0.0, f32::max));
            assert!(left < 955.0 && right > 975.0, "{left} {right}");
            assert!(at(1.0).of(DEATH).is_empty());
        }
    }

    fn by(who: Who, x: f32, y: f32, t: u64, flags: u8) -> Spot {
        Spot { at: [x, y, 0.0], who, ..spot(0.0, t, flags) }
    }

    #[test]
    fn where_the_two_characters_cross_the_last_one_is_on_top_and_seen_through_once() {
        // Lucia along a road, Jason along the same one, then Lucia elsewhere.
        let (jason, lucia) = (Who::Jason, Who::Lucia);
        let s = [
            by(lucia, 0.0, 0.0, 0, BREAK),
            by(lucia, 300.0, 0.0, 1_000, 0),
            by(jason, 100.0, 0.0, 1_000, BREAK),
            by(jason, 200.0, 0.0, 2_000, 0),
            by(lucia, 0.0, 200.0, 2_000, BREAK),
            by(lucia, 300.0, 200.0, 12_000, 0),
        ];
        let sheet = draw(|scene| { scene.whole(&s); });
        let colours: Vec<Colour> = sheet.lines.iter().map(|l| l.2).collect();
        assert_eq!(colours, [EDGE, EDGE, EDGE, PEACH, BLUE, PEACH]);
        assert_eq!((sheet.dots(BLUE), sheet.dots(PEACH)), (vec![1060.0, 1160.0], vec![960.0, 1260.0, 960.0, 1260.0]));
        // Both ways done: the road shows Jason where he went, Lucia on each side.
        let r = Replay::new(&s, Some(1.0));
        let sheet = draw(|scene| { scene.replay(&s, &r, r.length() - 5.0); });
        assert_eq!(sheet.of(faded(jason)), [([1060.0, 600.0], [1160.0, 600.0])]);
        let road: Vec<_> = sheet.of(faded(lucia)).into_iter().filter(|l| l.0[1] == 600.0).collect();
        assert_eq!(road.len(), 2, "{road:?}");
        assert!(road[0].1[0] < 1060.0 && road[1].0[0] > 1160.0, "{road:?}");
        assert_eq!(sheet.of(PEACH), [([1110.0, 400.0], [1260.0, 400.0])]);
    }

    #[test]
    fn one_character_leaves_and_the_other_comes_without_the_rings_of_a_jump() {
        let s = [
            by(Who::Lucia, -200.0, 0.0, 0, BREAK),
            by(Who::Lucia, -100.0, 0.0, 1_000, 0),
            by(Who::Jason, 400.0, 0.0, 1_000, BREAK),
            by(Who::Jason, 500.0, 0.0, 2_000, 0),
        ];
        let r = Replay::new(&s, Some(1.0));
        for (k, who, other, x) in [(0.25, Who::Lucia, Who::Jason, 860.0), (0.75, Who::Jason, Who::Lucia, 1360.0)] {
            let sheet = draw(|scene| { scene.replay(&s, &r, 1.0 + 0.9 * k); });
            assert!(sheet.rings.is_empty());
            assert!(sheet.dots(body(other)).is_empty());
            let around = sheet.dots(body(who));
            assert!(!around.is_empty() && around.iter().all(|at| (at - x).abs() < 20.0), "{around:?}");
        }
        // Killed, then the other one: the death shows, and nobody travels.
        let mut s = s;
        s[1].flags = crate::track::DEATH;
        let r = Replay::new(&s, Some(1.0));
        let long = r.length() - 2.0;
        assert!(!draw(|scene| { scene.replay(&s, &r, 1.0 + long * 0.5); }).of(DEATH).is_empty());
        assert!(draw(|scene| { scene.replay(&s, &r, 1.0 + long * 0.9); }).rings.is_empty());
    }

    #[test]
    fn the_two_figures_have_their_own_shape() {
        let figure = |who| draw(|scene| scene.person([960.0, 600.0], scene.unit(), 0.0, who, DEATH, None)).of(DEATH);
        assert_ne!(figure(Who::Jason), figure(Who::Lucia));
        assert_eq!(figure(Who::Jason), figure(Who::Unknown));
    }

    #[test]
    fn a_vehicle_faces_the_way_it_goes_and_shows_its_kind() {
        // A bus going east then back west; the class comes with the point.
        let bus = |x: f32, t: u64, flags: u8, east: bool| Spot {
            mode: Mode::Car, vehicle: crate::track::Vehicle { class: Some(17), model: 0x684A_6B97_B6B0_AC27 }, east, ..spot(x, t, flags)
        };
        let s = [bus(0.0, 0, BREAK, true), bus(100.0, 10_000, 0, true), bus(0.0, 20_000, 0, false)];
        let r = Replay::new(&s, Some(1.0));
        let windows = |t: f64| {
            let sheet = draw(|scene| { scene.replay(&s, &r, t); });
            assert!(sheet.dots(body(Who::Unknown)).len() == 2, "two wheels, nobody on foot");
            let mut xs: Vec<f32> = sheet.rects.iter().filter(|r| r.1 == EDGE).map(|r| r.0[0] + r.0[2] / 2.0 - 1010.0).collect();
            xs.sort_by(f32::total_cmp);
            xs
        };
        // Seen 50 m along the road, both ways: one is the mirror of the other.
        let (there, back) = (windows(5.0), windows(15.0));
        assert_eq!((there.len(), back.len()), (5, 5));
        assert!(there.iter().zip(back.iter().rev()).all(|(a, b)| (a + b).abs() < 0.01), "{there:?} {back:?}");
        assert!(there.iter().sum::<f32>().abs() > 1.0);
    }

    #[test]
    fn a_vehicle_shakes_on_its_wheels_and_the_blades_turn() {
        use vehicules::Kind;
        let at = |kind, t: f32| draw(|scene| scene.vehicle([960.0, 600.0], kind, Who::Jason, true, t));
        // The wheels stay on the ground while the body goes up.
        let (still, up) = (at(Kind::Sedan, 0.0), at(Kind::Sedan, 0.2));
        assert_eq!(still.discs.last(), up.discs.last());
        assert!(still.rects.iter().zip(&up.rects).all(|(a, b)| a.0[1] > b.0[1] && a.0[0] == b.0[0]));
        // The rotor is the widest stroke.
        let rotor = |t| at(Kind::Helicopter, t).of(body(Who::Jason)).iter().map(|l| l.1[0] - l.0[0]).fold(0.0, f32::max);
        assert!(rotor(0.0) > 40.0 && rotor(0.11) < rotor(0.0) / 2.0);
        assert_eq!(rotor(0.3), rotor(0.3), "nothing moves by itself");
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
