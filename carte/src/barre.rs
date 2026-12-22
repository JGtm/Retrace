//! The bar and the button hints, in the look of the game's own map: its font
//! and its button pictures when VISE has them, its sizes and its colours.
//! Sizes measured on the game's screens by VISE's UI kit (MIT), for a screen
//! 1080 pixels high.

use crate::dessin::{Canvas, Colour};
use crate::lecteur::Player;
use std::collections::HashMap;

const fn rgb(r: u8, g: u8, b: u8, a: f32) -> Colour {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

const WORD: Colour = rgb(249, 249, 249, 1.0);
const INK: Colour = rgb(32, 32, 44, 1.0);
const PANEL: Colour = rgb(32, 32, 44, 0.9);
const EDGE: Colour = rgb(2, 2, 4, 1.0);
const TRACK: Colour = rgb(255, 255, 255, 0.22);
/// The game's pink: its sliders, the chosen tab of the map.
pub const PINK: Colour = rgb(253, 138, 180, 1.0);
/// A picture in its own colours.
const PLAIN: Colour = [1.0; 4];

/// The height of capitals.
const CAP: f32 = 17.6;
const SPACING: f32 = 1.35;
const OUTLINE: f32 = 1.55;
const BUTTON: f32 = 31.0;
const KEY: f32 = 28.0;
const WORD_GAP: f32 = 11.0;
const PAIR_GAP: f32 = 26.0;
/// The middle of the hints, from the bottom: level with the game's last one.
const HINTS: f32 = 43.0;
const PANEL_WIDTH: f32 = 640.0;
const PANEL_HEIGHT: f32 = 62.0;
const PANEL_BOTTOM: f32 = 76.0;
const PAD: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// Titles and tabs.
    Condensed,
    /// Button hints.
    Heavy,
}

/// Places are left, top, width, height in the picture's pixels.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub place: [f32; 4],
    pub offset: f32,
    pub advance: f32,
}

#[derive(Debug)]
pub struct Font {
    pub face: Face,
    /// From the top of a glyph's place to the top of the capitals.
    pub cap_top: f32,
    pub cap: f32,
    pub glyphs: HashMap<char, Glyph>,
}

/// One picture with the game's letters and buttons.
#[derive(Debug)]
pub struct Atlas {
    pub size: [f32; 2],
    pub fonts: Vec<Font>,
    pub icons: HashMap<String, [f32; 4]>,
}

impl Atlas {
    /// The smallest font of a face at least as big as wanted, or the biggest.
    fn font(&self, face: Face, cap: f32) -> Option<&Font> {
        let mut fonts: Vec<&Font> = self.fonts.iter().filter(|f| f.face == face && f.cap > 0.0).collect();
        fonts.sort_by(|a, b| a.cap.total_cmp(&b.cap));
        fonts.iter().find(|f| f.cap >= cap * 0.95).or(fonts.last()).copied()
    }
}

/// The button that commands the track, as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    PadY,
    KeyT,
}

/// What is written on the map.
#[derive(Debug)]
pub struct Words {
    /// The button's hint while the track is hidden.
    show: &'static str,
    whole: &'static str,
    playing: &'static str,
    fast: &'static str,
    paused: &'static str,
    speed: &'static str,
    play: &'static str,
    pause: &'static str,
    hide: &'static str,
    hold_fast: &'static str,
    hold_hide: &'static str,
    /// Between the units and the tenths.
    point: &'static str,
}

pub const ENGLISH: Words = Words {
    show: "RETRACE",
    whole: "FULL ROUTE",
    playing: "PLAYING",
    fast: "FAST FORWARD",
    paused: "PAUSED",
    speed: "SPEED",
    play: "PLAY",
    pause: "PAUSE",
    hide: "HIDE",
    hold_fast: "FAST FORWARD (HOLD)",
    hold_hide: "HIDE (HOLD)",
    point: ".",
};

pub const FRENCH: Words = Words {
    show: "TRAJET",
    whole: "TRAJET ENTIER",
    playing: "LECTURE",
    fast: "AVANCE RAPIDE",
    paused: "PAUSE",
    speed: "VITESSE",
    play: "LIRE",
    pause: "PAUSE",
    hide: "MASQUER",
    hold_fast: "AVANCE RAPIDE (MAINTENIR)",
    hold_hide: "MASQUER (MAINTENIR)",
    point: ",",
};

struct Pen<'a> {
    canvas: &'a mut dyn Canvas,
    u: f32,
}

impl Pen<'_> {
    /// How wide a word is.
    fn width(&self, text: &str, face: Face, cap: f32) -> f32 {
        let spaces = SPACING * self.u * text.chars().count().saturating_sub(1) as f32;
        match self.canvas.atlas().and_then(|a| a.font(face, cap)) {
            Some(font) => {
                let letters: f32 = text.chars().filter_map(|c| font.glyphs.get(&c)).map(|g| g.advance).sum();
                letters * cap / font.cap + spaces
            }
            None => self.canvas.text_width(text, cap / 0.7),
        }
    }

    /// `at` is the left of the word and the top of its capitals.
    fn word(&mut self, text: &str, at: [f32; 2], face: Face, cap: f32, colour: Colour) {
        let Some((atlas, font)) = self.canvas.atlas().and_then(|a| Some((a, a.font(face, cap)?))) else {
            let size = cap / 0.7;
            return self.canvas.text([at[0], at[1] - size * 0.2], text, size, colour);
        };
        let scale = cap / font.cap;
        let mut x = at[0];
        for c in text.chars() {
            let Some(g) = font.glyphs.get(&c) else { continue };
            if c != ' ' {
                let place = [x + g.offset * scale, at[1] - font.cap_top * scale, g.place[2] * scale, g.place[3] * scale];
                self.canvas.image(atlas, place, g.place, colour);
            }
            x += g.advance * scale + SPACING * self.u;
        }
    }

    /// The button, its left at `x` and its middle at `y`. Returns its width.
    fn button(&mut self, shown: Shown, x: f32, y: f32) -> f32 {
        let u = self.u;
        let (side, letter) = match shown {
            Shown::PadY => (BUTTON * u, "Y"),
            Shown::KeyT => (KEY * u, "T"),
        };
        let place = [x, y - side / 2.0, side, side];
        if shown == Shown::PadY {
            if let Some((atlas, &icon)) = self.canvas.atlas().and_then(|a| Some((a, a.icons.get("btn_y")?))) {
                self.canvas.image(atlas, place, icon, PLAIN);
                return side;
            }
            let centre = [x + side / 2.0, y];
            self.canvas.disc(centre, side / 2.0, INK);
            self.canvas.disc(centre, side / 2.0 - 2.0 * u, WORD);
        } else {
            self.canvas.rect(place, WORD, 5.0 * u);
        }
        let cap = side * 0.45;
        let left = x + (side - self.width(letter, Face::Heavy, cap)) / 2.0;
        self.word(letter, [left, y - cap / 2.0], Face::Heavy, cap, INK);
        side
    }

    /// Words, each before its button, in the middle of the bottom of the
    /// screen.
    fn hints(&mut self, screen: [f32; 2], shown: Shown, list: &[&str]) {
        let (u, cap) = (self.u, CAP * self.u);
        let side = if shown == Shown::PadY { BUTTON } else { KEY } * u;
        let wide = |pen: &Self, word: &str| pen.width(word, Face::Heavy, cap) + WORD_GAP * u + side;
        let total: f32 = list.iter().map(|word| wide(self, word)).sum::<f32>() + PAIR_GAP * u * (list.len() - 1) as f32;
        let mut x = (screen[0] - total) / 2.0;
        let y = screen[1] - HINTS * u;
        for word in list {
            let edge = OUTLINE * u;
            for d in [[-edge, -edge], [edge, -edge], [-edge, edge], [edge, edge]] {
                self.word(word, [x + d[0], y - cap / 2.0 + d[1]], Face::Heavy, cap, EDGE);
            }
            self.word(word, [x, y - cap / 2.0], Face::Heavy, cap, WORD);
            let end = x + wide(self, word);
            self.button(shown, end - side, y);
            x = end + PAIR_GAP * u;
        }
    }
}

/// A speed as it is read: 12, 1.5 or 0.25.
fn times(speed: f64, point: &str) -> String {
    let digits = if speed < 1.0 { 2 } else { usize::from(speed < 10.0) };
    let text = format!("{speed:.digits$}");
    let text = if digits > 0 { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    text.replace('.', point)
}

fn pen(canvas: &mut dyn Canvas, screen: [f32; 2]) -> Pen<'_> {
    Pen { canvas, u: screen[1] / 1080.0 }
}

/// What the button does while the track is hidden.
pub fn hint(canvas: &mut dyn Canvas, screen: [f32; 2], shown: Shown, words: &Words) {
    pen(canvas, screen).hints(screen, shown, &[words.show]);
}

/// Where the replay is, its speed, and the button. Between the game's list,
/// on the left, and its own hints, on the right.
pub fn bar(canvas: &mut dyn Canvas, screen: [f32; 2], player: &Player, shown: Shown, words: &Words) {
    let mut pen = pen(canvas, screen);
    let (u, cap) = (pen.u, CAP * pen.u);
    // The second hint is what holding the button does.
    let (state, hints): (_, &[&str]) = match (player.playing, player.whole()) {
        (true, _) => (if player.fast { words.fast } else { words.playing }, &[words.pause, words.hold_fast]),
        _ if player.done => (words.whole, &[words.hide]),
        (_, true) => (words.whole, &[words.play, words.hold_hide]),
        _ => (words.paused, &[words.play, words.hold_hide]),
    };
    let left = (screen[0] - PANEL_WIDTH * u) / 2.0;
    let top = screen[1] - (PANEL_BOTTOM + PANEL_HEIGHT) * u;
    pen.canvas.rect([left, top, PANEL_WIDTH * u, PANEL_HEIGHT * u], PANEL, 0.0);
    let (left, right) = (left + PAD * u, left + (PANEL_WIDTH - PAD) * u);
    pen.word(state, [left, top + 13.0 * u], Face::Condensed, cap, WORD);
    let speed = format!("{} \u{d7}{}", words.speed, times(player.speed(), words.point));
    let start = right - pen.width(&speed, Face::Condensed, cap);
    pen.word(&speed, [start, top + 13.0 * u], Face::Condensed, cap, WORD);
    // The game's slider: a pink part, and a thin mark at its end.
    let (y, height, mark) = (top + 45.0 * u, 7.0 * u, [5.0 * u, 17.6 * u]);
    let here = left + (right - left) * player.part();
    pen.canvas.rect([left, y - height / 2.0, right - left, height], TRACK, 0.0);
    pen.canvas.rect([left, y - height / 2.0, here - left, height], PINK, 0.0);
    let at = (here - mark[0] / 2.0).clamp(left, right - mark[0]);
    pen.canvas.rect([at, y - mark[1] / 2.0, mark[0], mark[1]], PINK, 0.0);
    pen.hints(screen, shown, hints);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::dessin::tests::Sheet;
    use crate::lecteur::tests::player;

    const SCREEN: [f32; 2] = [1920.0, 1200.0];

    /// Letters 10 wide and 20 high in a place of 14 by 30, for both faces.
    fn letters() -> &'static Atlas {
        let glyph = |i: usize| Glyph { place: [i as f32 * 16.0, 0.0, 14.0, 30.0], offset: -2.0, advance: 10.0 };
        let font = |face, k: f32| Font {
            face,
            cap_top: 5.0 * k,
            cap: 20.0 * k,
            glyphs: (' '..='z').chain(['\u{d7}']).enumerate().map(|(i, c)| (c, glyph(i))).collect(),
        };
        Box::leak(Box::new(Atlas {
            size: [2048.0, 1024.0],
            fonts: vec![font(Face::Heavy, 2.0), font(Face::Heavy, 1.0), font(Face::Condensed, 1.0)],
            icons: HashMap::from([("btn_y".to_owned(), [500.0, 500.0, 40.0, 40.0])]),
        }))
    }

    fn sheet(with: bool, f: impl FnOnce(&mut Sheet)) -> Sheet {
        let mut sheet = Sheet { atlas: with.then(letters), ..Sheet::default() };
        f(&mut sheet);
        sheet
    }

    #[test]
    fn the_smallest_font_that_is_big_enough_is_taken() {
        let a = letters();
        assert_eq!([10.0, 20.5, 21.5, 90.0].map(|cap| a.font(Face::Heavy, cap).unwrap().cap), [20.0, 20.0, 40.0, 40.0]);
    }

    #[test]
    fn the_hint_is_the_word_with_a_dark_edge_then_the_games_button_in_the_middle() {
        let s = sheet(true, |s| hint(s, SCREEN, Shown::PadY, &FRENCH));
        // TRAJET five times, then the button.
        assert_eq!(s.images.len(), 6 * 5 + 1);
        assert_eq!(s.images.iter().filter(|i| i.2 == EDGE).count(), 24);
        let button = s.images.last().unwrap();
        assert_eq!(button.1, [500.0, 500.0, 40.0, 40.0]);
        // The first letter's ink starts 2 to the right of its place, scaled.
        let k = CAP * SCREEN[1] / 1080.0 / 20.0;
        let left = s.images[24].0[0] + 2.0 * k;
        let right = button.0[0] + button.0[2];
        assert!((left + right - SCREEN[0]).abs() < 0.01, "{left} {right}");
        assert!(s.texts.is_empty());
    }

    #[test]
    fn without_the_games_font_vises_own_writes_the_same_words() {
        let s = sheet(false, |s| hint(s, SCREEN, Shown::PadY, &FRENCH));
        assert_eq!((s.images.len(), s.discs.len()), (0, 2));
        assert_eq!((s.words("TRAJET"), s.words("Y")), (5, 1));
        let s = sheet(false, |s| hint(s, SCREEN, Shown::KeyT, &FRENCH));
        assert_eq!((s.rects.len(), s.words("T")), (1, 1));
    }

    #[test]
    fn the_bar_says_where_the_replay_is_and_stays_between_the_games_own_panels() {
        let mut p = player(true);
        p.fast = true;
        p.at = 10.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::PadY, &FRENCH));
        for word in ["AVANCE RAPIDE", "VITESSE \u{d7}4", "PAUSE", "AVANCE RAPIDE (MAINTENIR)"] {
            assert!(s.words(word) > 0, "{word}");
        }
        assert_eq!((s.words("Y"), s.words("MASQUER (MAINTENIR)")), (2, 0));
        // A quarter of the way.
        let [_, whole, done, mark] = s.rects[..] else { panic!("{:?}", s.rects) };
        assert_eq!((done.1, mark.1), (PINK, PINK));
        assert!((done.0[2] / whole.0[2] - 0.25).abs() < 0.001);
        assert!(s.rects.iter().all(|r| r.0[0] > SCREEN[0] * 0.2 && r.0[0] + r.0[2] < SCREEN[0] * 0.8));
        let xs: Vec<f32> = s.texts.iter().map(|t| t.0[0]).collect();
        assert!(xs.iter().all(|&x| x > SCREEN[0] * 0.2 && x < SCREEN[0] * 0.8), "{xs:?}");
    }

    #[test]
    fn speeds_are_not_rounded_to_something_else() {
        assert_eq!([0.25, 0.5, 1.0, 1.53, 9.0, 10.0, 200.4].map(|speed| times(speed, ",")), ["0,25", "0,5", "1", "1,5", "9", "10", "200"]);
    }

    #[test]
    fn a_game_in_another_language_than_french_gets_english() {
        let mut p = player(true);
        p.at = 10.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::PadY, &ENGLISH));
        assert!(s.words("PLAYING") == 1 && s.words("SPEED \u{d7}1") == 1 && s.words("FAST FORWARD (HOLD)") == 5);
        assert_eq!(times(1.53, ENGLISH.point), "1.5");
        // The font of the game's titles and hints has all of these letters.
        let Words { show, whole, playing, fast, paused, speed, play, pause, hide, hold_fast, hold_hide, .. } = ENGLISH;
        for word in [show, whole, playing, fast, paused, speed, play, pause, hide, hold_fast, hold_hide] {
            assert!(word.chars().all(|c| c.is_ascii_uppercase() || " ()".contains(c)), "{word}");
        }
    }

    #[test]
    fn the_words_follow_what_the_player_does() {
        let mut p = player(true);
        p.at = 10.0;
        p.playing = false;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::KeyT, &FRENCH));
        assert!(s.words("PAUSE") == 1 && s.words("LIRE") == 5 && s.words("MASQUER (MAINTENIR)") == 5);
        p.at = 40.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::KeyT, &FRENCH));
        assert!(s.words("TRAJET ENTIER") == 1 && s.words("LIRE") == 5);
        p.done = true;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::KeyT, &FRENCH));
        assert!(s.words("TRAJET ENTIER") == 1 && s.words("MASQUER") == 5 && s.words("LIRE") == 0 && s.words("T") == 1);
        // The mark stays inside the track at both ends.
        for at in [0.0, 40.0] {
            p.at = at;
            let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::KeyT, &FRENCH));
            let (whole, mark) = (s.rects[1].0, s.rects[3].0);
            assert!(mark[0] >= whole[0] - 0.01 && mark[0] + mark[2] <= whole[0] + whole[2] + 0.01);
        }
    }
}
