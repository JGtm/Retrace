//! The bar and the button hints, in the look of the game's own map: its font
//! and its button pictures when VISE has them, its sizes and its colours.
//! No box: the words have a dark edge, as the game's own hints on its map, and
//! the bar is its slider. The hints go on with the column the game has at the
//! bottom right. Sizes measured on the game's screens by VISE's UI kit (MIT) and
//! on a picture of its map, for a screen of 1920 by 1080.

use crate::dessin::{Canvas, Colour};
use crate::lecteur::Player;
use std::collections::HashMap;

const fn rgb(r: u8, g: u8, b: u8, a: f32) -> Colour {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

const WORD: Colour = rgb(249, 249, 249, 1.0);
const INK: Colour = rgb(32, 32, 44, 1.0);
/// The game's sliders, where they are not pink.
const SLIDER_BACK: Colour = rgb(37, 34, 47, 1.0);
const EDGE: Colour = rgb(2, 2, 4, 1.0);
/// The game's pink: its sliders, the chosen tab of the map.
pub const PINK: Colour = rgb(253, 138, 180, 1.0);
/// A picture in its own colours.
const PLAIN: Colour = [1.0; 4];

/// The height of capitals and the space between letters: measured on pictures
/// of the game's map, on its own hints and on ours.
const CAP: f32 = 18.1;
const SPACING: f32 = 0.45;
const OUTLINE: f32 = 1.55;
const BUTTON: f32 = 30.0;
/// The dark edge past the picture of the button.
const RIM: f32 = 0.4;
const KEY: f32 = 28.0;
const WORD_GAP: f32 = 11.5;
/// The game's own hints on its map: the middle of their buttons from the right
/// of the screen, that of the last one from the bottom, and from one to the next.
const COLUMN: f32 = 53.5;
const LAST: f32 = 43.0;
const LINE: f32 = 52.0;
/// The lines of the game, under ours.
const GAME_LINES: f32 = 5.0;
/// Around the words of the game.
const CLEAR: f32 = 8.0;
const WIDTH: f32 = 480.0;
/// The middle of the slider, from the bottom: level with the game's last hint.
const SLIDER: f32 = LAST;
const SLIDER_HEIGHT: f32 = 13.0;
/// The mark at the end of its pink part.
const MARK: [f32; 2] = [5.0, 17.0];
/// The circle of a button to hold: how far it is around the button, and its line.
const RING_GAP: f32 = 1.6;
const RING: f32 = 2.2;
/// How much of it shows before the button is held.
const RING_REST: f32 = 0.75;
/// Lines in a whole circle.
const RING_STEPS: f32 = 40.0;
/// The speed while it changes: its height, and its bottom from that of the screen.
const SPEED_CAP: f32 = 30.0;
/// The part of a button its letter takes.
const LETTER: f32 = 0.45;
const SPEED: f32 = SLIDER + 24.0;

/// The heights of all that is written.
pub const CAPS: [f32; 3] = [BUTTON * LETTER, CAP, SPEED_CAP];

/// Places are left, top, width, height in the picture's pixels.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub place: [f32; 4],
    pub offset: f32,
    pub advance: f32,
}

#[derive(Debug)]
pub struct Font {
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
    /// The smallest font at least as big as wanted, or the biggest.
    fn font(&self, cap: f32) -> Option<&Font> {
        let mut fonts: Vec<&Font> = self.fonts.iter().filter(|f| f.cap > 0.0).collect();
        fonts.sort_by(|a, b| a.cap.total_cmp(&b.cap));
        fonts.iter().find(|f| f.cap >= cap * 0.95).or(fonts.last()).copied()
    }
}

impl Font {
    /// A letter, and whether an acute accent is to be drawn on it: the game's
    /// picture has no É, the only accent in what is written here.
    fn letter(&self, c: char) -> Option<(&Glyph, bool)> {
        self.glyphs.get(&c).map(|g| (g, false)).or_else(|| (c == 'É').then(|| self.glyphs.get(&'E')).flatten().map(|g| (g, true)))
    }
}

/// The buttons that command the track, as they are drawn: Y and X, or T and G.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    Pad,
    Keys,
}

/// How far each button is towards what holding it does, from 0 to 1.
#[derive(Default)]
pub struct Held {
    pub main: f32,
    pub second: f32,
    /// The second button can be used.
    pub two: bool,
    pub now: f64,
}

/// A word and its button.
#[derive(Clone, Copy)]
struct Hint {
    word: &'static str,
    /// X or G, not Y or T.
    second: bool,
    /// It is to be held: how much of its circle is full.
    ring: Option<f32>,
}

fn tap(word: &'static str) -> Hint {
    Hint { word, second: false, ring: None }
}

/// The first button, to be held.
fn hold(word: &'static str, full: f32) -> Hint {
    Hint { word, second: false, ring: Some(full) }
}

/// What is written on the map.
#[derive(Debug)]
pub struct Words {
    /// The button's hint while the track is hidden.
    show: &'static str,
    play: &'static str,
    pause: &'static str,
    hide: &'static str,
    slower: &'static str,
    faster: &'static str,
    /// Both ways with one button.
    speed: &'static str,
    /// In a number.
    point: &'static str,
    /// Where the game's own hints on its map start, from the right of the
    /// screen, the last one first: measured on pictures of the game.
    game: [f32; GAME_LINES as usize],
}

pub const ENGLISH: Words = Words {
    show: "RETRACE",
    play: "PLAY",
    pause: "PAUSE",
    hide: "HIDE",
    slower: "SLOW DOWN",
    faster: "SPEED UP",
    speed: "SPEED",
    point: ".",
    game: [121.0, 246.0, 205.0, 156.0, 178.0],
};

pub const FRENCH: Words = Words {
    show: "TRAJET",
    play: "LIRE",
    pause: "PAUSE",
    hide: "MASQUER",
    slower: "RALENTIR",
    faster: "ACCÉLÉRER",
    speed: "VITESSE",
    point: ",",
    game: [160.0, 333.0, 281.0, 148.0, 191.0],
};

struct Pen<'a> {
    canvas: &'a mut dyn Canvas,
    u: f32,
}

impl Pen<'_> {
    /// How wide a word is.
    fn width(&self, text: &str, cap: f32) -> f32 {
        let spaces = SPACING * self.u * text.chars().count().saturating_sub(1) as f32;
        match self.canvas.atlas().and_then(|a| a.font(cap)) {
            Some(font) => {
                let letters: f32 = text.chars().filter_map(|c| font.letter(c)).map(|(g, _)| g.advance).sum();
                letters * cap / font.cap + spaces
            }
            None => self.canvas.text_width(&plain(text), cap / 0.7),
        }
    }

    /// `at` is the left of the word and the top of its capitals.
    fn word(&mut self, text: &str, at: [f32; 2], cap: f32, colour: Colour) {
        let Some((atlas, font)) = self.canvas.atlas().and_then(|a| Some((a, a.font(cap)?))) else {
            let size = cap / 0.7;
            return self.canvas.text([at[0], at[1] - size * 0.2], &plain(text), size, colour);
        };
        let scale = cap / font.cap;
        let mut x = at[0];
        for c in text.chars() {
            let Some((g, acute)) = font.letter(c) else { continue };
            if c != ' ' {
                let place = [x + g.offset * scale, at[1] - font.cap_top * scale, g.place[2] * scale, g.place[3] * scale];
                self.canvas.image(atlas, place, g.place, colour);
            }
            if acute {
                let (middle, top) = (x + (g.offset + g.place[2] / 2.0) * scale, at[1] - 0.09 * cap);
                self.canvas.line([middle + 0.13 * cap, top - 0.21 * cap], [middle - 0.06 * cap, top - 0.02 * cap], colour, 0.16 * cap);
            }
            x += g.advance * scale + SPACING * self.u;
        }
    }

    /// The button, its left at `x` and its middle at `y`.
    fn button(&mut self, shown: Shown, second: bool, x: f32, y: f32) {
        let u = self.u;
        let (side, letter, icon) = match (shown, second) {
            (Shown::Pad, false) => (BUTTON * u, "Y", "btn_y"),
            (Shown::Pad, true) => (BUTTON * u, "X", "btn_x"),
            (Shown::Keys, false) => (KEY * u, "T", ""),
            (Shown::Keys, true) => (KEY * u, "G", ""),
        };
        let place = [x, y - side / 2.0, side, side];
        if shown == Shown::Pad {
            let centre = [x + side / 2.0, y];
            if let Some((atlas, &icon)) = self.canvas.atlas().and_then(|a| Some((a, a.icons.get(icon)?))) {
                // The dark edge of the game's: the picture's own is cut thin.
                self.canvas.disc(centre, side / 2.0 + RIM * u, EDGE);
                self.canvas.image(atlas, place, icon, PLAIN);
                return;
            }
            self.canvas.disc(centre, side / 2.0, INK);
            self.canvas.disc(centre, side / 2.0 - 2.0 * u, WORD);
        } else {
            self.canvas.rect(place, WORD, 5.0 * u);
        }
        let cap = side * LETTER;
        let left = x + (side - self.width(letter, cap)) / 2.0;
        self.word(letter, [left, y - cap / 2.0], cap, INK);
    }

    /// The circle around a button to hold, dark up to the button: no map shows
    /// between them. It fills from the top, clockwise.
    /// `radius` is that of the middle of its line.
    fn ring(&mut self, centre: [f32; 2], radius: f32, full: f32) {
        let u = self.u;
        let line = RING * u;
        let edge = 1.2 * u;
        self.canvas.disc(centre, radius + line / 2.0 + edge, EDGE);
        self.canvas.ring(centre, radius, faint(WORD, RING_REST), line);
        let steps = (full * RING_STEPS).ceil();
        let at = |i: f32| {
            let (sin, cos) = (std::f32::consts::TAU * (i / RING_STEPS).min(full)).sin_cos();
            [centre[0] + radius * sin, centre[1] - radius * cos]
        };
        for i in 0..steps as usize {
            // A little longer than its share: no gap on the outside.
            self.canvas.line(at(i as f32), at(i as f32 + 1.15), PINK, line);
        }
    }

    /// A word that shows on any map. `alpha` is how much of it shows.
    fn edged(&mut self, text: &str, at: [f32; 2], cap: f32, alpha: f32) {
        let edge = OUTLINE * self.u;
        for d in [[-edge, -edge], [edge, -edge], [-edge, edge], [edge, edge]] {
            self.word(text, [at[0] + d[0], at[1] + d[1]], cap, faint(EDGE, alpha));
        }
        self.word(text, at, cap, faint(WORD, alpha));
    }

    /// Words, each before its button, one above the other over the game's own.
    /// The first of the list is the lowest: it stays in place when others come.
    fn hints(&mut self, screen: [f32; 2], shown: Shown, list: &[Hint]) {
        let (u, cap) = (self.u, CAP * self.u);
        // A key is square: its circle goes around the corners.
        let (side, across) = if shown == Shown::Pad { (BUTTON * u, BUTTON * u) } else { (KEY * u, KEY * u * 1.3) };
        let radius = across / 2.0 + (RING_GAP + RING / 2.0) * u;
        let middle = screen[0] - COLUMN * u;
        // The words end where the game's do, a circle or not.
        let end = middle - (BUTTON / 2.0 + WORD_GAP) * u;
        for (i, hint) in list.iter().enumerate() {
            let y = screen[1] - (LAST + LINE * (GAME_LINES + i as f32)) * u;
            self.edged(hint.word, [end - self.width(hint.word, cap), y - cap / 2.0], cap, 1.0);
            if let Some(full) = hint.ring {
                self.ring([middle, y], radius, full);
            }
            self.button(shown, hint.second, middle - side / 2.0, y);
        }
    }
}

/// VISE's own font has few accents: capitals go without.
fn plain(text: &str) -> String {
    text.replace('É', "E").replace('×', "x")
}

fn faint([r, g, b, a]: Colour, alpha: f32) -> Colour {
    [r, g, b, a * alpha]
}

/// "×8", or "×2,5" for an odd speed from the settings.
fn times(speed: f64, words: &Words) -> String {
    let tenths = (speed * 10.0).round();
    if speed < 10.0 && tenths % 10.0 != 0.0 { format!("×{:.1}", speed).replace('.', words.point) } else { format!("×{speed:.0}") }
}

fn pen(canvas: &mut dyn Canvas, screen: [f32; 2]) -> Pen<'_> {
    Pen { canvas, u: unit(screen) }
}

/// Pixels for one unit of the sizes above. As the game's own: no bigger on a screen that is only higher.
pub fn unit(screen: [f32; 2]) -> f32 {
    (screen[0] / 1920.0).min(screen[1] / 1080.0)
}

/// The places of the game's own hints at the bottom right, from the last one up:
/// left, top, right, bottom, in pixels. They touch: nothing shows between two lines.
pub fn hints_of_the_game(screen: [f32; 2], words: &Words) -> [[f32; 4]; GAME_LINES as usize] {
    let u = unit(screen);
    std::array::from_fn(|i| {
        let y = screen[1] - (LAST + LINE * i as f32) * u;
        let bottom = if i == 0 { screen[1] } else { y + LINE / 2.0 * u };
        [screen[0] - (words.game[i] + CLEAR) * u, y - LINE / 2.0 * u, screen[0], bottom]
    })
}

/// What the button does while the track is hidden. `held` is how far it is.
pub fn hint(canvas: &mut dyn Canvas, screen: [f32; 2], shown: Shown, held: f32, words: &Words) {
    pen(canvas, screen).hints(screen, shown, &[hold(words.show, held)]);
}

/// Where the replay is and its speed while it changes, in the middle of the
/// bottom, and the buttons.
pub fn bar(canvas: &mut dyn Canvas, screen: [f32; 2], player: &Player, shown: Shown, held: &Held, words: &Words) {
    let mut pen = pen(canvas, screen);
    let u = pen.u;
    // At the last speed the circle stays full: there is nothing more to wait for.
    let full = |faster: bool, held: f32| if held > 0.0 && player.at_the_end(faster) { 1.0 } else { held };
    let hints: &[Hint] = if player.playing && held.two {
        &[
            tap(words.pause),
            hold(words.faster, full(true, held.main)),
            Hint { second: true, ..hold(words.slower, full(false, held.second)) },
        ]
    } else if player.playing {
        &[tap(words.pause), hold(words.speed, held.main)]
    } else {
        &[hold(if player.done { words.hide } else { words.play }, held.main)]
    };
    if let Some((speed, alpha)) = player.told(held.now) {
        let (text, cap) = (times(speed, words), SPEED_CAP * u);
        let at = [(screen[0] - pen.width(&text, cap)) / 2.0, screen[1] - SPEED * u - cap];
        pen.edged(&text, at, cap, alpha);
    }
    let (left, right) = ((screen[0] - WIDTH * u) / 2.0, (screen[0] + WIDTH * u) / 2.0);
    // The game's slider: a pink part and a mark at its end, both on dark.
    let (y, high, edge) = (screen[1] - SLIDER * u, SLIDER_HEIGHT * u, 1.5 * u);
    let whole = [left, y - high / 2.0, right - left, high];
    let inside = [left + edge, whole[1] + edge, whole[2] - 2.0 * edge, high - 2.0 * edge];
    let here = inside[2] * player.part();
    pen.canvas.rect(whole, SLIDER_BACK, 0.0);
    pen.canvas.rect([inside[0], inside[1], here, inside[3]], PINK, 0.0);
    let [wide, tall] = MARK.map(|v| v * u);
    let at = (inside[0] + here - wide / 2.0).clamp(left, right - wide);
    pen.canvas.rect([at - edge, y - tall / 2.0 - edge, wide + 2.0 * edge, tall + 2.0 * edge], SLIDER_BACK, 0.0);
    pen.canvas.rect([at, y - tall / 2.0, wide, tall], PINK, 0.0);
    pen.hints(screen, shown, hints);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::dessin::tests::Sheet;
    use crate::lecteur::tests::player;

    const SCREEN: [f32; 2] = [1920.0, 1200.0];
    /// As on the game's own: the width decides here.
    const U: f32 = 1.0;

    /// Letters 10 wide and 20 high in a place of 14 by 30.
    fn letters() -> &'static Atlas {
        let glyph = |i: usize| Glyph { place: [i as f32 * 16.0, 0.0, 14.0, 30.0], offset: -2.0, advance: 10.0 };
        let font = |k: f32| Font {
            cap_top: 5.0 * k,
            cap: 20.0 * k,
            glyphs: (' '..='z').chain(['\u{d7}']).enumerate().map(|(i, c)| (c, glyph(i))).collect(),
        };
        Box::leak(Box::new(Atlas {
            size: [2048.0, 1024.0],
            fonts: vec![font(2.0), font(1.0)],
            icons: HashMap::from([("btn_y", 500.0), ("btn_x", 600.0)].map(|(name, x)| (name.to_owned(), [x, 500.0, 40.0, 40.0]))),
        }))
    }

    const TWO: Held = Held { main: 0.0, second: 0.0, two: true, now: 0.0 };

    fn all(w: &Words) -> [&'static str; 7] {
        [w.show, w.play, w.pause, w.hide, w.slower, w.faster, w.speed]
    }

    fn sheet(with: bool, f: impl FnOnce(&mut Sheet)) -> Sheet {
        let mut sheet = Sheet { atlas: with.then(letters), ..Sheet::default() };
        f(&mut sheet);
        sheet
    }

    #[test]
    fn the_smallest_font_that_is_big_enough_is_taken() {
        let a = letters();
        assert_eq!([10.0, 20.5, 21.5, 90.0].map(|cap| a.font(cap).unwrap().cap), [20.0, 20.0, 40.0, 40.0]);
    }

    #[test]
    fn the_hint_is_the_word_with_a_dark_edge_then_the_games_button_over_the_games_own() {
        let s = sheet(true, |s| hint(s, SCREEN, Shown::Pad, 0.0, &FRENCH));
        // TRAJET five times, then the button.
        assert_eq!(s.images.len(), 6 * 5 + 1);
        assert_eq!(s.images.iter().filter(|i| i.2 == EDGE).count(), 24);
        let button = s.images.last().unwrap();
        assert_eq!(button.1, [500.0, 500.0, 40.0, 40.0]);
        // On a picture of the game's map, 1920 by 1080: its buttons have their middle at 1866.5, its last at 1037, its
        // words end at 1839, and there is a line every 52.
        let [x, y, w, h] = button.0;
        assert_eq!((x + w / 2.0, SCREEN[1] - y - h / 2.0), (1866.5, 43.0 + 5.0 * 52.0));
        let last = s.images[29].0;
        let k = CAP * U / 20.0;
        assert!((last[0] + 12.0 * k - 1840.0).abs() < 1.0, "{last:?}");
        assert!(s.texts.is_empty());
        // Wider than usual: the height decides, still from the right.
        let wide = sheet(true, |s| hint(s, [5120.0, 1440.0], Shown::Pad, 0.0, &FRENCH));
        let [x, y, w, h] = wide.images.last().unwrap().0;
        let k = 1440.0 / 1080.0;
        assert!((5120.0 - x - w / 2.0 - 53.5 * k).abs() < 0.01 && (1440.0 - y - h / 2.0 - 303.0 * k).abs() < 0.01 && (w - 30.0 * k).abs() < 0.01);
    }

    #[test]
    fn an_accent_missing_from_the_games_font_is_drawn_on_its_letter() {
        let word = |text: &str| sheet(true, |s| pen(s, SCREEN).word(text, [100.0, 100.0], 20.0, WORD));
        let (with, without) = (word("PÉPÉ"), word("PEPE"));
        assert_eq!((&with.images, without.lines.len()), (&without.images, 0));
        assert_eq!(with.lines.len(), 2);
        for (line, letter) in with.lines.iter().zip([&with.images[1], &with.images[3]]) {
            let [x, _, w, _] = letter.0;
            assert!(line.0[1] < line.1[1] && line.1[1] < 100.0, "above the letter");
            assert!(line.1[0] > x && line.0[0] < x + w);
        }
        // Every letter of the French words can be written.
        let font = letters().font(20.0).unwrap();
        for text in all(&FRENCH).into_iter().chain(["×2,5"]) {
            assert!(text.chars().all(|c| font.letter(c).is_some()), "{text}");
        }
    }

    #[test]
    fn without_the_games_font_vises_own_writes_the_same_words() {
        let s = sheet(false, |s| hint(s, SCREEN, Shown::Pad, 0.0, &FRENCH));
        assert_eq!((s.images.len(), s.discs.len()), (0, 3));
        assert_eq!((s.words("TRAJET"), s.words("Y")), (5, 1));
        let s = sheet(false, |s| hint(s, SCREEN, Shown::Keys, 0.0, &FRENCH));
        assert_eq!((s.rects.len(), s.words("T")), (1, 1));
    }

    #[test]
    fn the_bar_says_where_the_replay_is_and_stays_between_the_games_own_panels() {
        let mut p = player(true);
        p.at = 10.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Pad, &TWO, &FRENCH));
        for word in ["PAUSE", "RALENTIR", "ACCELERER"] {
            assert_eq!(s.words(word), 5, "{word}");
        }
        assert_eq!((s.words("Y"), s.words("X")), (2, 1));
        assert_eq!(s.texts.len(), 18, "nothing else is written");
        // A quarter of the way.
        let [whole, done, _, mark] = s.rects[..] else { panic!("{:?}", s.rects) };
        assert_eq!((whole.1, done.1, mark.1), (SLIDER_BACK, PINK, PINK));
        assert!((done.0[2] / whole.0[2] - 0.25).abs() < 0.005);
        assert!(s.rects.iter().all(|r| r.0[0] > SCREEN[0] * 0.2 && r.0[0] + r.0[2] < SCREEN[0] * 0.8));
        // The hints: from the lowest, in the place of the one of the hidden track, right over the game's five lines.
        let y = |word: &str| s.texts.iter().filter(|t| t.1 == word).map(|t| t.0[1]).fold(0.0, f32::max);
        assert!(y("PAUSE") > y("ACCELERER") && y("ACCELERER") > y("RALENTIR"));
        assert!((y("PAUSE") - y("ACCELERER") - 52.0).abs() < 0.01 && y("PAUSE") + 30.0 < SCREEN[1] - 43.0 - 4.0 * 52.0 - 20.0);
        assert!(s.texts.iter().all(|t| t.0[0] > SCREEN[0] * 0.8), "{:?}", s.texts);
    }

    #[test]
    fn a_game_in_another_language_than_french_gets_english() {
        let mut p = player(true);
        p.at = 10.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Pad, &TWO, &ENGLISH));
        assert!(s.words("PAUSE") == 5 && s.words("SPEED UP") == 5);
        // The font of the game's hints has all of these letters.
        for word in all(&ENGLISH) {
            assert!(word.chars().all(|c| c.is_ascii_uppercase() || c == ' '), "{word}");
        }
    }

    #[test]
    fn the_words_follow_what_the_player_does() {
        let mut p = player(true);
        p.at = 10.0;
        p.playing = false;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Keys, &TWO, &FRENCH));
        assert!(s.words("PAUSE") == 0 && s.words("LIRE") == 5 && s.words("MASQUER") == 0 && s.rings.len() == 1);
        p.at = 40.0;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Keys, &TWO, &FRENCH));
        assert!(s.words("MASQUER") == 0 && s.words("LIRE") == 5);
        p.done = true;
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Keys, &TWO, &FRENCH));
        assert!(s.words("MASQUER") == 5 && s.words("LIRE") == 0 && s.words("T") == 1 && s.rings.len() == 1);
        // The mark stays inside the track at both ends.
        for at in [0.0, 40.0] {
            p.at = at;
            let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Keys, &TWO, &FRENCH));
            let (whole, mark) = (s.rects[0].0, s.rects[3].0);
            assert!(mark[0] >= whole[0] - 0.01 && mark[0] + mark[2] <= whole[0] + whole[2] + 0.01);
        }
    }

    #[test]
    fn a_button_to_hold_has_a_circle_that_fills_from_the_top() {
        let mut p = player(true);
        p.at = 10.0;
        let draw = |p: &Player, held: Held| sheet(true, |s| bar(s, SCREEN, p, Shown::Pad, &held, &ENGLISH));
        let s = draw(&p, TWO);
        assert_eq!((s.rings.len(), s.discs.len(), s.lines.len()), (2, 5, 0), "slower and faster, each a line on dark; three buttons, each a dark edge");
        // The circles do not touch the words or the other buttons.
        let buttons: Vec<[f32; 4]> = s.images.iter().filter(|i| i.1[1] == 500.0).map(|i| i.0).collect();
        assert_eq!(buttons.len(), 3);
        for ring in &s.rings {
            let reach = ring.1 + (RING / 2.0 + 1.2) * U;
            let clear = |[x, y, w, h]: [f32; 4]| {
                x + w <= ring.0[0] - reach || x >= ring.0[0] + reach || y + h <= ring.0[1] - reach || y >= ring.0[1] + reach
            };
            let own: Vec<_> = buttons.iter().filter(|b| !clear(**b)).collect();
            let [[x, y, w, h]] = own[..] else { panic!("its own button only: {own:?}") };
            assert!((x + w / 2.0 - ring.0[0]).abs() < 0.001 && (y + h / 2.0 - ring.0[1]).abs() < 0.001, "the same middle");
            assert!(s.discs.iter().any(|d| d.0 == ring.0));
            assert!(ring.0[0] + reach < SCREEN[0]);
            assert!(s.images.iter().filter(|i| i.1[1] == 0.0).all(|i| clear([i.0[0] + 2.0, i.0[1], i.0[2] - 4.0, i.0[3]])));
        }
        // Half way: from the top to the bottom, by the right.
        let s = draw(&p, Held { main: 0.5, ..TWO });
        let (first, last, centre) = (s.lines[0], *s.lines.last().unwrap(), s.rings[0].0);
        assert_eq!(s.lines.len(), 20);
        assert!((first.0[0] - centre[0]).abs() < 0.01 && first.0[1] < centre[1] && first.1[0] > centre[0]);
        assert!((last.1[0] - centre[0]).abs() < 0.01 && last.1[1] > centre[1]);
        assert!(s.lines.iter().all(|l| l.2 == PINK));
        // Nothing slower than the first speed: full at once. Up: nothing.
        assert_eq!(draw(&p, Held { second: 0.1, ..TWO }).lines.len(), 40);
        // Without the second button, one for both ways.
        let s = sheet(false, |s| bar(s, SCREEN, &p, Shown::Pad, &Held { two: false, ..TWO }, &FRENCH));
        assert_eq!((s.words("VITESSE"), s.words("RALENTIR"), s.words("X"), s.rings.len()), (5, 0, 0, 1));
    }

    #[test]
    fn the_speed_shows_in_the_middle_while_it_changes_then_goes_away() {
        let mut p = player(true);
        p.at = 10.0;
        let at = |p: &Player, now: f64, words: &Words| sheet(false, |s| bar(s, SCREEN, p, Shown::Pad, &Held { now, ..TWO }, words));
        assert_eq!(at(&p, 0.0, &FRENCH).texts.len(), 18);
        p.change(true, false, 1.0);
        let s = at(&p, 1.1, &FRENCH);
        assert_eq!(s.words("x2"), 5);
        let place = s.texts.iter().find(|t| t.1 == "x2").unwrap().0;
        assert!((place[0] - SCREEN[0] / 2.0).abs() < 40.0 && place[1] < s.rects[0].0[1]);
        assert_eq!(at(&p, 2.6, &FRENCH).words("x2"), 0);
        assert_eq!((times(2.5, &FRENCH), times(2.5, &ENGLISH), times(8.0, &FRENCH), times(237.4, &FRENCH)), ("×2,5".into(), "×2.5".into(), "×8".into(), "×237".into()));
    }
}
