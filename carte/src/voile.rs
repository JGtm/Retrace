//! The way already replayed is drawn see-through. Two see-through lines, one
//! over the other, make a darker one: at each crossing, and all along a road
//! taken twice. So each place of the screen is drawn once.

use crate::dessin::Stroke;
use std::collections::VecDeque;

/// A see-through line keeps to the points within this distance, in pixels:
/// fewer pieces, so fewer joints to see.
const SMOOTH: f32 = 0.5;
/// Points looked at for one piece at most.
const WINDOW: usize = 64;
/// A piece between two places already drawn, no longer than this many times
/// the width of the line, is left out: it would look like a dash.
const CRUMB: f32 = 2.0;

/// The places of the screen, one per pixel, where the line went.
pub struct Veil {
    drawn: Vec<bool>,
    size: [usize; 2],
    margin: f32,
    width: f32,
    /// The pixels around a point of the line where another line would be over it.
    brush: Vec<[i32; 2]>,
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The points along a segment, a pixel apart at most, both ends included.
fn along((a, b): Stroke) -> impl Iterator<Item = [f32; 2]> {
    let n = dist(a, b).ceil().clamp(1.0, 8192.0) as u32;
    (0..=n).map(move |i| {
        let k = i as f32 / n as f32;
        if i == n { b } else { [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k] }
    })
}

/// Segments joining points, as few as `SMOOTH` allows.
fn join(points: &[[f32; 2]], out: &mut Vec<Stroke>) {
    let off = |p: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let k = if len2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
        dist(p, [a[0] + d[0] * k, a[1] + d[1] * k])
    };
    let mut from = 0;
    while from + 1 < points.len() {
        let mut to = from + 1;
        while to + 1 < points.len()
            && to - from < WINDOW
            && points[from + 1..=to].iter().all(|&p| off(p, points[from], points[to + 1]) <= SMOOTH)
        {
            to += 1;
        }
        if points[from] != points[to] {
            out.push((points[from], points[to]));
        }
        from = to;
    }
}

impl Veil {
    /// `margin`: how far lines go outside of the screen.
    pub fn new(screen: [f32; 2], margin: f32, width: f32) -> Self {
        let size = screen.map(|side| (side + margin * 2.0).ceil().clamp(1.0, 16384.0) as usize);
        let r = width.ceil() as i32;
        let brush = (-r..=r).flat_map(|y| (-r..=r).map(move |x| [x, y]));
        let brush = brush.filter(|p| (p[0] as f32).hypot(p[1] as f32) <= width).collect();
        Self { drawn: vec![false; size[0] * size[1]], size, margin, width, brush }
    }

    fn cell(&self, p: [f32; 2], by: [i32; 2]) -> Option<usize> {
        let at = |i: usize| {
            let v = (p[i] + self.margin).floor() as i32;
            usize::try_from(v.saturating_add(by[i])).ok().filter(|&v| v < self.size[i])
        };
        Some(at(1)? * self.size[0] + at(0)?)
    }

    fn has(&self, p: [f32; 2]) -> bool {
        self.cell(p, [0, 0]).is_some_and(|i| self.drawn[i])
    }

    fn mark(&mut self, p: [f32; 2]) {
        for i in 0..self.brush.len() {
            if let Some(cell) = self.cell(p, self.brush[i]) {
                self.drawn[cell] = true;
            }
        }
    }

    /// Adds a line. Returns the parts of it at places not drawn yet.
    pub fn add(&mut self, strokes: &[Stroke]) -> Vec<Stroke> {
        let mut out = Vec::new();
        let mut run: Vec<[f32; 2]> = Vec::new();
        let mut end: Option<[f32; 2]> = None;
        // The run began where the line came out of a place already drawn.
        let mut out_of = false;
        let mut began = 0.0;
        // The line is always over its own last pixels: they count as drawn
        // once it is further.
        let mut fresh: VecDeque<([f32; 2], f32)> = VecDeque::new();
        let mut gone = 0.0;
        let half = self.width / 2.0;
        for &(a, b) in strokes {
            if end != Some(a) {
                join(&run, &mut out);
                run.clear();
                out_of = false;
                for (p, _) in std::mem::take(&mut fresh) {
                    self.mark(p);
                }
            }
            end = Some(b);
            let mut last = a;
            // A piece stops where the middle of the line comes a width away
            // from another: half a width more, and the two touch.
            let long = dist(a, b).max(f32::MIN_POSITIVE);
            let more = [(b[0] - a[0]) / long * half, (b[1] - a[1]) / long * half];
            for p in along((a, b)) {
                gone += dist(last, p);
                while fresh.front().is_some_and(|f| gone - f.1 > self.width * 2.5) {
                    if let Some((p, _)) = fresh.pop_front() {
                        self.mark(p);
                    }
                }
                if self.has(p) {
                    if !run.is_empty() {
                        run.push([last[0] + more[0], last[1] + more[1]]);
                        let length: f32 = run.windows(2).map(|w| dist(w[0], w[1])).sum();
                        if !out_of || length > self.width * CRUMB {
                            join(&run, &mut out);
                        } else {
                            // Not drawn: it must not hide what comes next.
                            while fresh.back().is_some_and(|f| f.1 >= began) {
                                fresh.pop_back();
                            }
                        }
                        run.clear();
                    }
                    out_of = true;
                } else {
                    if run.is_empty() {
                        began = gone;
                        run.push(if out_of { [p[0] - more[0], p[1] - more[1]] } else { p });
                    }
                    if p == b || fresh.back().is_none_or(|f| gone - f.1 >= half) {
                        fresh.push_back((p, gone));
                    }
                }
                last = p;
            }
            if !run.is_empty() {
                run.push(b);
            }
        }
        join(&run, &mut out);
        for (p, _) in fresh {
            self.mark(p);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn veil() -> Veil {
        Veil::new([400.0, 300.0], 40.0, 4.0)
    }

    fn length(strokes: &[Stroke]) -> f32 {
        strokes.iter().map(|s| dist(s.0, s.1)).sum()
    }

    #[test]
    fn a_road_taken_twice_is_drawn_once() {
        let mut v = veil();
        let road = [([10.0, 50.0], [200.0, 50.0]), ([200.0, 50.0], [300.0, 120.0])];
        assert_eq!(v.add(&road), road);
        assert!(v.add(&road).is_empty());
        // There and back in one go: only the turn is drawn again.
        let back = [([10.0, 200.0], [300.0, 200.0]), ([300.0, 200.0], [10.0, 200.0])];
        let drawn = length(&v.add(&back));
        assert!((290.0..312.0).contains(&drawn), "{drawn}");
    }

    #[test]
    fn a_crossing_is_left_out_of_the_second_line_only() {
        let mut v = veil();
        assert_eq!(v.add(&[([100.0, 10.0], [100.0, 200.0])]).len(), 1);
        let second = v.add(&[([10.0, 100.0], [200.0, 100.0])]);
        assert_eq!(second.len(), 2);
        let hole = second[1].0[0] - second[0].1[0];
        assert!((4.0..=7.0).contains(&hole), "{hole}");
    }

    #[test]
    fn small_steps_become_one_piece_and_bends_stay() {
        let step = |i: i32| [10.0 + i as f32 * 2.0, 50.0];
        let line: Vec<Stroke> = (0..50).map(|i| (step(i), step(i + 1))).collect();
        assert_eq!(veil().add(&line), [([10.0, 50.0], [110.0, 50.0])]);
        let bend = [([10.0, 50.0], [60.0, 50.0]), ([60.0, 50.0], [60.0, 90.0])];
        assert_eq!(veil().add(&bend), bend);
    }

    #[test]
    fn a_road_taken_again_a_little_aside_leaves_no_crumbs() {
        let mut v = veil();
        v.add(&[([10.0, 50.0], [300.0, 50.0])]);
        // Weaving at the edge of the first line: in and out of it every few pixels.
        let weave = |i: i32| [10.0 + i as f32 * 3.0, if i % 2 == 0 { 51.0 } else { 53.2 }];
        let line: Vec<Stroke> = (0..90).map(|i| (weave(i), weave(i + 1))).collect();
        let drawn = v.add(&line);
        assert!(drawn.is_empty(), "{drawn:?}");
        // A short stretch on its own stays.
        assert_eq!(v.add(&[([100.0, 200.0], [103.0, 200.0])]).len(), 1);
    }

    #[test]
    fn a_very_winding_way_is_not_lost() {
        // Hairpins seen from afar: legs of `long` pixels, `apart` from each other.
        for (long, apart) in [(6.0, 2.0), (7.0, 1.0), (4.0, 1.5), (12.0, 3.0), (30.0, 5.0), (9.0, 0.5)] {
            let turn = |i: i32| {
                let x = 20.0 + ((i + 1) / 2) as f32 * apart;
                [x, if (i / 2) % 2 == 0 { 100.0 } else { 100.0 + long }]
            };
            let corner = |i: i32| [turn(i)[0], if ((i + 1) / 2) % 2 == 0 { 100.0 } else { 100.0 + long }];
            let points: Vec<[f32; 2]> = (0..200).map(|i| if i % 2 == 0 { corner(i) } else { turn(i) }).collect();
            let line: Vec<Stroke> = points.windows(2).map(|w| (w[0], w[1])).collect();
            let drawn: Vec<[f32; 2]> = veil().add(&line).into_iter().flat_map(along).collect();
            let far = line.iter().flat_map(|&s| along(s)).map(|p| drawn.iter().map(|&d| dist(p, d)).fold(f32::MAX, f32::min));
            let worst = far.fold(0.0, f32::max);
            assert!(worst <= 8.0, "legs of {long} px, {apart} px apart: {worst} px from any line drawn");
        }
    }

    #[test]
    fn nothing_and_points_outside_are_no_trouble() {
        let mut v = veil();
        assert!(v.add(&[]).is_empty());
        for bad in [f32::NAN, f32::INFINITY, -1e9] {
            v.add(&[([bad, 0.0], [10.0, bad])]);
        }
    }
}
