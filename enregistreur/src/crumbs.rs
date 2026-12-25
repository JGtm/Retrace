//! Where to put dots on the game's map so they follow the track evenly.
//!
//! The points of the track are close together in bends and far apart on
//! straight lines. The dots are spread along the line instead.

use crate::track::{BREAK, Point};

pub struct Crumbs {
    spacing: f32,
    last: Option<[f32; 2]>,
    /// Metres left along the track before the next dot.
    left: f32,
}

impl Crumbs {
    pub fn new(spacing: f32) -> Self {
        Self { spacing, last: None, left: spacing }
    }

    /// The dots to add now that the track reached `p`.
    pub fn feed(&mut self, p: &Point) -> Vec<[f32; 2]> {
        let to = [p.x, p.y];
        let from = match self.last.replace(to) {
            Some(from) if p.flags & BREAK == 0 => from,
            // A stretch starts with a dot.
            _ => {
                self.left = self.spacing;
                return vec![to];
            }
        };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let len = dx.hypot(dy);
        let mut dots = Vec::new();
        let mut at = self.left;
        while at <= len {
            dots.push([from[0] + dx * at / len, from[1] + dy * at / len]);
            at += self.spacing;
        }
        self.left = at - len;
        dots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Mode;

    fn point(x: f32, y: f32, flags: u8) -> Point {
        Point { x, y, z: None, t: 0, mode: Mode::Car, flags, who: Default::default(), vehicle: Default::default() }
    }

    #[test]
    fn dots_are_spread_evenly_whatever_the_points() {
        let mut c = Crumbs::new(100.0);
        assert_eq!(c.feed(&point(0.0, 0.0, BREAK)), [[0.0, 0.0]]);
        assert_eq!(c.feed(&point(250.0, 0.0, 0)), [[100.0, 0.0], [200.0, 0.0]]);
        // 50 m are left over; short segments add up.
        assert!(c.feed(&point(250.0, 30.0, 0)).is_empty());
        assert_eq!(c.feed(&point(250.0, 60.0, 0)), [[250.0, 50.0]]);
    }

    #[test]
    fn a_break_starts_again_with_a_dot() {
        let mut c = Crumbs::new(100.0);
        c.feed(&point(0.0, 0.0, BREAK));
        c.feed(&point(90.0, 0.0, 0));
        assert_eq!(c.feed(&point(5000.0, 0.0, BREAK)), [[5000.0, 0.0]]);
        assert_eq!(c.feed(&point(5100.0, 0.0, 0)), [[5100.0, 0.0]]);
    }
}
