//! What the figure rides: which drawing goes with a vehicle of the game, and
//! the drawings, in the same strokes as the two figures.
//!
//! The game's class of the vehicle says most of it. A few models are told by
//! their name, where a class holds several shapes: a motocross is a
//! motorcycle for the game, and a bus is a "service" vehicle like a taxi.

use crate::track::{Mode, Vehicle, Who};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Sedan,
    Sport,
    Suv,
    Pickup,
    OffRoad,
    Buggy,
    Van,
    Truck,
    Bus,
    Police,
    Cart,
    Motorbike,
    Motocross,
    Quad,
    Bicycle,
    Boat,
    Jetski,
    Airboat,
    Kayak,
    Helicopter,
    Plane,
    Train,
}

/// Model names as in the catalogue of the VISE project (MIT).
const NAMES: [(Kind, &[&str]); 11] = [
    (Kind::Bus, &["bus2", "airbus", "coach", "rentalbus", "shuttle"]),
    (Kind::Motocross, &["sanchez", "manchez", "enduro"]),
    (Kind::Quad, &["blazer4", "verus"]),
    (Kind::Buggy, &["bandito", "bfinjection4", "dominatorbuggy", "blast", "outlaw"]),
    (Kind::Cart, &["caddy", "caddy2", "golfcarthotrod", "airtug"]),
    (Kind::Van, &["ambulance", "ambulance2", "journey", "taco", "minivan"]),
    (Kind::Truck, &["firetruk2", "riot", "apc", "brigade", "rhino", "ridgway"]),
    (Kind::Jetski, &["seashark", "sedna", "azure"]),
    (Kind::Airboat, &["airgator"]),
    (Kind::Kayak, &["kayak"]),
    (Kind::Helicopter, &["polmav", "buzzard", "annihilator", "cargobob", "valkyrie", "seasparrow"]),
];

static MODELS: LazyLock<HashMap<u64, Kind>> =
    LazyLock::new(|| NAMES.iter().flat_map(|(kind, names)| names.iter().map(|name| (model_key(name), *kind))).collect());

/// None on foot. A way recorded before version 0.12.0 has the mode alone.
pub fn kind(mode: Mode, vehicle: Vehicle) -> Option<Kind> {
    if mode.on_foot() {
        return None;
    }
    if let Some(&named) = MODELS.get(&vehicle.model) {
        return Some(named);
    }
    let by_mode = match mode {
        Mode::Bike => Kind::Motorbike,
        Mode::Boat => Kind::Boat,
        Mode::Air => Kind::Plane,
        _ => Kind::Sedan,
    };
    // The order of the game's list (eVehicleClass); five have no known name.
    Some(match vehicle.class {
        _ if mode == Mode::Boat => Kind::Boat,
        Some(0 | 1 | 17) if mode != Mode::Bike => Kind::Sedan,
        Some(2) => Kind::Suv,
        Some(3..=7) => Kind::Sport,
        Some(9) if mode == Mode::Bike => Kind::Motocross,
        Some(9) => Kind::OffRoad,
        Some(10 | 11 | 20) => Kind::Truck,
        Some(12) => Kind::Van,
        Some(13) => Kind::Bicycle,
        Some(15) => Kind::Helicopter,
        Some(18 | 19) if mode == Mode::Air => Kind::Helicopter,
        Some(18) if mode != Mode::Bike => Kind::Police,
        Some(19) if mode != Mode::Bike => Kind::Truck,
        Some(21) => Kind::Train,
        Some(22) => Kind::Buggy,
        Some(23) => Kind::Cart,
        Some(29) => Kind::Pickup,
        _ => by_mode,
    })
}

/// The game's key for a model: the first half of the MurmurHash3 (x64, 128
/// bits, seed 0) of its name in lower case.
fn model_key(name: &str) -> u64 {
    const C1: u64 = 0x87C3_7B91_1142_53D5;
    const C2: u64 = 0x4CF5_AD43_2745_937F;
    let mix1 = |k: u64| k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    let mix2 = |k: u64| k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    let last = |mut k: u64| {
        k = (k ^ k >> 33).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        k = (k ^ k >> 33).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
        k ^ k >> 33
    };
    // Eight bytes at a time, zeros past the end.
    let word = |part: &[u8]| part.iter().rev().fold(0_u64, |k, &b| k << 8 | u64::from(b));
    let (mut h1, mut h2) = (0_u64, 0_u64);
    let blocks = name.as_bytes().chunks_exact(16);
    let rest = blocks.remainder();
    for block in blocks {
        h1 ^= mix1(word(&block[..8]));
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52DC_E729);
        h2 ^= mix2(word(&block[8..]));
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5AB5);
    }
    let (low, high) = rest.split_at(rest.len().min(8));
    h2 ^= mix2(word(high));
    h1 ^= mix1(word(low));
    let len = name.len() as u64;
    (h1, h2) = (h1 ^ len, h2 ^ len);
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    last(h1).wrapping_add(last(h2))
}

/// From, to, and how wide, with round ends. The ground is at 0, up is up.
pub type Limb = ([f32; 2], [f32; 2], f32);

/// Left, bottom, right, top, and how round the corners are.
pub type Panel = ([f32; 4], f32);

/// A vehicle seen from the side, going to the right.
pub struct Drawing {
    pub panels: &'static [Panel],
    pub body: &'static [Limb],
    /// Blades that turn, seen edge on: they shorten and lengthen from their middle.
    pub blades: &'static [Limb],
    /// Dark, on the body.
    pub windows: &'static [Panel],
    /// Where along the ground, and the radius.
    pub wheels: &'static [(f32, f32)],
    /// Thin wheels: seen through, as those of a bicycle.
    pub open_wheels: bool,
    /// Where the rider sits, when the vehicle shows one.
    pub seat: Option<[f32; 2]>,
    /// The rider sits in it: the vehicle hides the legs.
    pub inside: bool,
}

const PLAIN: Drawing =
    Drawing { panels: &[], body: &[], blades: &[], windows: &[], wheels: &[], open_wheels: false, seat: None, inside: false };

const SEDAN: Drawing = Drawing {
    panels: &[([-19.5, 4.2, 19.0, 11.0], 3.0), ([-8.0, 9.0, 4.0, 17.0], 1.6)],
    body: &[([-13.0, 10.0], [-7.0, 15.5], 3.0), ([3.4, 15.5], [9.6, 9.6], 3.0)],
    windows: &[([-7.6, 11.4, -2.4, 14.6], 1.0), ([-0.8, 11.4, 4.6, 14.6], 1.0)],
    wheels: &[(-10.5, 4.2), (10.5, 4.2)],
    ..PLAIN
};

pub fn drawing(kind: Kind) -> Drawing {
    match kind {
        Kind::Sedan => SEDAN,
        // The bar of lights on the roof.
        Kind::Police => Drawing { panels: &[([-19.5, 4.2, 19.0, 11.0], 3.0), ([-8.0, 9.0, 4.0, 17.0], 1.6), ([-5.6, 18.2, 2.0, 21.2], 1.2)], ..SEDAN },
        Kind::Sport => Drawing {
            panels: &[([-19.5, 4.0, 14.0, 9.4], 2.6)],
            body: &[([10.0, 6.4], [17.5, 5.4], 3.8), ([-12.0, 9.0], [-3.0, 12.4], 3.0), ([-3.0, 12.4], [2.4, 12.2], 3.0), ([2.4, 12.2], [11.0, 7.6], 3.0), ([-6.0, 10.0], [4.0, 9.6], 4.0), ([-17.0, 9.0], [-17.0, 12.0], 2.0), ([-19.4, 12.6], [-14.4, 12.6], 2.0)],
            windows: &[([-3.6, 9.4, 4.2, 11.8], 1.0)],
            wheels: &[(-10.5, 4.2), (11.0, 4.2)],
            ..PLAIN
        },
        Kind::Suv => Drawing {
            panels: &[([-18.5, 4.6, 19.0, 13.0], 3.0), ([-16.5, 9.0, 5.0, 20.0], 2.2), ([-13.0, 20.8, 2.0, 22.4], 0.8)],
            body: &[([4.0, 18.2], [9.4, 12.0], 3.4)],
            windows: &[([-14.4, 13.2, -8.6, 17.4], 1.0), ([-7.0, 13.2, -1.2, 17.4], 1.0), ([0.4, 13.2, 5.4, 17.4], 1.0)],
            wheels: &[(-10.0, 5.0), (10.0, 5.0)],
            ..PLAIN
        },
        Kind::Pickup => Drawing {
            panels: &[([-20.0, 5.2, 19.5, 13.0], 2.4), ([-4.6, 9.0, 5.0, 20.0], 2.0), ([-20.0, 12.0, -7.0, 14.0], 0.8)],
            body: &[([4.6, 18.2], [9.8, 12.0], 3.4)],
            windows: &[([-2.4, 13.4, 5.4, 17.4], 1.0)],
            wheels: &[(-11.0, 5.0), (10.5, 5.0)],
            ..PLAIN
        },
        Kind::OffRoad => Drawing {
            panels: &[([-16.0, 8.0, 18.0, 15.0], 2.0), ([-15.0, 12.0, 6.0, 23.0], 1.6), ([-19.4, 9.4, -15.6, 18.4], 1.6)],
            body: &[],
            windows: &[([-12.6, 15.6, -5.6, 20.4], 0.8), ([-3.4, 15.6, 3.6, 20.4], 0.8)],
            wheels: &[(-9.5, 6.2), (10.0, 6.2)],
            ..PLAIN
        },
        Kind::Buggy => Drawing {
            body: &[([-12.0, 9.5], [13.0, 7.5], 4.5), ([-9.0, 10.0], [-5.0, 20.5], 2.2), ([-5.0, 20.5], [3.0, 20.5], 2.2), ([3.0, 20.5], [9.0, 9.5], 2.2), ([-13.0, 10.0], [-14.0, 14.0], 2.4)],
            wheels: &[(-11.0, 6.2), (11.5, 5.2)],
            ..PLAIN
        },
        Kind::Van => Drawing {
            panels: &[([-19.0, 4.4, 19.0, 11.4], 2.6), ([-19.0, 8.0, 7.6, 21.6], 2.6)],
            body: &[([6.2, 19.0], [14.6, 10.8], 4.6), ([5.0, 14.0], [10.0, 11.0], 5.0)],
            windows: &[([1.6, 13.2, 8.4, 18.0], 1.4)],
            wheels: &[(-10.5, 4.4), (11.0, 4.4)],
            ..PLAIN
        },
        Kind::Truck => Drawing {
            panels: &[([-21.0, 5.0, 20.5, 8.6], 1.4), ([-21.0, 9.4, 7.0, 25.0], 1.4), ([8.8, 5.0, 20.5, 21.0], 2.4)],
            windows: &[([12.8, 13.4, 18.6, 18.4], 1.2)],
            wheels: &[(-14.5, 4.4), (-4.8, 4.4), (14.0, 4.4)],
            ..PLAIN
        },
        Kind::Bus => Drawing {
            panels: &[([-22.5, 4.2, 22.5, 22.0], 3.0)],
            windows: &[([-20.4, 13.0, -14.0, 18.4], 1.0), ([-12.2, 13.0, -5.8, 18.4], 1.0), ([-4.0, 13.0, 2.4, 18.4], 1.0), ([4.2, 13.0, 10.6, 18.4], 1.0), ([15.4, 9.4, 20.6, 18.4], 1.0)],
            wheels: &[(-13.0, 4.4), (10.5, 4.4)],
            ..PLAIN
        },
        Kind::Cart => Drawing {
            panels: &[([-12.5, 4.4, 13.0, 9.6], 2.4), ([-12.0, 20.8, 10.5, 23.2], 1.2)],
            body: &[([9.0, 8.0], [7.5, 21.5], 2.0), ([-10.0, 8.0], [-9.0, 21.5], 2.0), ([-6.0, 9.0], [-7.0, 14.0], 2.6)],
            wheels: &[(-7.5, 3.6), (8.0, 3.6)],
            ..PLAIN
        },
        Kind::Motorbike => Drawing {
            body: &[([-7.0, 8.0], [5.0, 8.0], 6.0), ([-13.0, 12.5], [-3.0, 11.5], 3.4), ([0.0, 12.5], [6.0, 12.5], 5.0), ([8.0, 14.5], [12.0, 5.0], 2.4), ([7.0, 16.5], [9.0, 13.0], 2.4), ([-7.0, 7.0], [-11.0, 5.0], 2.6)],
            wheels: &[(-11.0, 5.2), (12.0, 5.2)],
            seat: Some([-4.0, 14.5]),
            ..PLAIN
        },
        Kind::Motocross => Drawing {
            body: &[([-4.0, 10.5], [4.0, 10.5], 4.4), ([-15.0, 17.0], [-3.0, 14.5], 2.6), ([-3.0, 14.5], [6.0, 16.5], 3.0), ([7.0, 19.5], [12.5, 6.0], 2.2), ([9.0, 14.5], [17.0, 14.0], 2.0), ([-4.0, 9.5], [-11.0, 6.0], 2.2)],
            wheels: &[(-11.5, 6.0), (12.5, 6.0)],
            open_wheels: true,
            seat: Some([-3.0, 17.0]),
            ..PLAIN
        },
        Kind::Quad => Drawing {
            body: &[([-8.0, 9.0], [8.0, 9.0], 5.0), ([-14.0, 13.0], [-3.0, 13.0], 3.2), ([4.0, 13.5], [14.0, 12.5], 3.2), ([6.0, 13.5], [5.0, 18.5], 2.2)],
            wheels: &[(-9.5, 5.6), (10.0, 5.6)],
            seat: Some([-4.0, 15.5]),
            ..PLAIN
        },
        Kind::Bicycle => Drawing {
            body: &[([-10.0, 6.0], [-4.0, 14.5], 1.8), ([-10.0, 6.0], [0.0, 6.0], 1.8), ([0.0, 6.0], [-4.0, 14.5], 1.8), ([0.0, 6.0], [7.0, 14.0], 1.8), ([-3.6, 13.6], [7.0, 14.0], 1.8), ([6.0, 18.0], [10.5, 6.0], 1.8)],
            wheels: &[(-10.0, 6.0), (10.5, 6.0)],
            open_wheels: true,
            seat: Some([-4.0, 17.5]),
            ..PLAIN
        },
        Kind::Boat => Drawing {
            panels: &[([-18.0, 0.6, 9.0, 9.6], 2.4), ([-9.6, 9.0, 3.4, 14.0], 1.0), ([-10.4, 17.6, 4.0, 20.0], 1.0)],
            body: &[([7.0, 3.0], [16.0, 8.6], 4.4), ([6.0, 8.0], [18.0, 8.8], 3.0), ([-8.6, 13.0], [-8.6, 18.0], 1.8), ([5.4, 12.0], [2.4, 18.0], 1.8), ([1.0, 12.0], [6.0, 10.4], 3.0)],
            windows: &[([-16.0, 5.4, 10.0, 6.6], 0.5)],
            ..PLAIN
        },
        Kind::Jetski => Drawing {
            panels: &[([-16.0, 0.8, 9.0, 6.0], 1.8), ([-14.0, 4.0, 5.0, 9.2], 1.4)],
            body: &[([8.0, 2.6], [17.0, 7.4], 3.2), ([4.0, 5.0], [11.0, 5.8], 3.2), ([4.0, 7.0], [17.0, 7.4], 3.2), ([4.0, 9.4], [12.0, 7.6], 3.0), ([6.0, 9.4], [4.5, 15.0], 2.2)],
            seat: Some([-4.5, 11.5]),
            ..PLAIN
        },
        Kind::Airboat => Drawing {
            panels: &[([-18.5, 1.0, 13.0, 6.0], 2.0), ([-2.6, 5.0, 0.6, 10.0], 1.0)],
            body: &[([12.0, 3.6], [18.0, 7.2], 3.8), ([-17.5, 8.0], [-17.5, 26.0], 1.8), ([-9.5, 8.0], [-9.5, 26.0], 1.8), ([-17.5, 26.0], [-9.5, 26.0], 1.8), ([-17.5, 8.0], [-9.5, 8.0], 1.8), ([-13.5, 5.0], [-13.5, 8.0], 1.8)],
            blades: &[([-13.5, 10.0], [-13.5, 24.0], 1.8)],
            seat: Some([-1.0, 13.0]),
            ..PLAIN
        },
        Kind::Kayak => Drawing {
            panels: &[([-15.0, 1.0, 15.0, 6.4], 2.4)],
            body: &[([-20.0, 7.0], [-13.0, 3.6], 2.8), ([13.0, 3.6], [20.0, 7.0], 2.8)],
            seat: Some([-3.0, 7.0]),
            inside: true,
            ..PLAIN
        },
        Kind::Helicopter => Drawing {
            body: &[([-3.0, 12.0], [7.0, 11.5], 10.0), ([-5.0, 14.0], [-19.0, 16.5], 3.0), ([-19.5, 14.0], [-20.5, 21.0], 2.4), ([2.0, 17.0], [2.0, 21.5], 2.4), ([-6.0, 2.0], [10.0, 2.0], 1.8), ([-2.0, 7.0], [-3.5, 2.0], 1.6), ([6.0, 7.0], [7.0, 2.0], 1.6)],
            blades: &[([-16.0, 22.0], [20.0, 22.0], 2.0)],
            windows: &[([4.0, 10.4, 10.8, 15.0], 2.2)],
            ..PLAIN
        },
        Kind::Plane => Drawing {
            panels: &[([-17.0, 8.0, 14.0, 14.6], 3.2)],
            body: &[([12.0, 11.0], [17.6, 10.4], 5.0), ([-15.0, 12.6], [-18.8, 20.4], 3.4), ([5.0, 9.0], [-7.0, 3.0], 3.2), ([1.0, 9.0], [-7.0, 3.0], 3.2)],
            windows: &[([12.0, 11.4, 16.0, 13.6], 0.8), ([-10.0, 11.0, -7.8, 13.0], 0.8), ([-5.6, 11.0, -3.4, 13.0], 0.8), ([-1.2, 11.0, 1.0, 13.0], 0.8), ([3.2, 11.0, 5.4, 13.0], 0.8)],
            ..PLAIN
        },
        Kind::Train => Drawing {
            panels: &[([-22.5, 4.0, 20.5, 12.0], 2.4), ([-22.5, 8.0, 13.6, 22.0], 2.4)],
            body: &[([12.0, 19.6], [18.4, 9.6], 4.6), ([12.0, 14.0], [15.0, 11.0], 4.6)],
            windows: &[([-20.0, 13.4, -10.0, 18.4], 1.0), ([-7.6, 13.4, 2.4, 18.4], 1.0), ([8.0, 13.4, 13.4, 18.4], 1.2)],
            wheels: &[(-16.5, 2.8), (-10.0, 2.8), (7.5, 2.8), (14.0, 2.8)],
            ..PLAIN
        },
    }
}

/// How high the vehicle is `t` seconds into the replay: the road shakes it,
/// the waves lift it slowly, and it hovers in the air. Its wheels stay down.
pub fn lift(kind: Kind, t: f32) -> f32 {
    match kind {
        Kind::Boat | Kind::Jetski | Kind::Airboat | Kind::Kayak => 0.8 + 0.8 * (t * 3.5).sin(),
        Kind::Helicopter | Kind::Plane => 1.0 + (t * 2.5).sin(),
        _ => 0.7 * (t * 8.0).sin().abs(),
    }
}

/// How long the blades look, from 0.2 to 1, `t` seconds into the replay.
pub fn blade(t: f32) -> f32 {
    (t * 14.0).cos().abs().max(0.2)
}

/// How many strokes the leg of the rider has.
pub const LEG: usize = 2;

/// The rider from the seat, the two strokes of the leg last, and the middle of the head.
pub fn rider(who: Who) -> (&'static [Limb], [f32; 2]) {
    if who == Who::Lucia {
        (
            &[
                ([1.6, 14.4], [-3.4, 14.0], 2.4),
                ([-3.4, 14.0], [-5.4, 9.6], 3.0),
                ([0.0, 0.6], [2.4, 7.4], 4.0),
                ([2.8, 7.0], [10.0, 3.2], 2.2),
                ([0.0, 0.0], [5.4, -1.6], 3.0),
                ([5.4, -1.6], [3.2, -7.6], 2.8),
            ],
            [4.0, 13.4],
        )
    } else {
        (
            &[
                ([0.0, 0.8], [2.4, 7.2], 6.4),
                ([3.0, 7.0], [10.0, 3.2], 3.0),
                ([0.0, 0.0], [5.4, -1.6], 3.8),
                ([5.4, -1.6], [3.2, -7.6], 3.4),
            ],
            [4.2, 13.8],
        )
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const ALL: [Kind; 22] = [
        Kind::Sedan, Kind::Sport, Kind::Suv, Kind::Pickup, Kind::OffRoad, Kind::Buggy, Kind::Van, Kind::Truck, Kind::Bus,
        Kind::Police, Kind::Cart, Kind::Motorbike, Kind::Motocross, Kind::Quad, Kind::Bicycle, Kind::Boat, Kind::Jetski,
        Kind::Airboat, Kind::Kayak, Kind::Helicopter, Kind::Plane, Kind::Train,
    ];

    #[test]
    fn a_name_gives_the_games_key() {
        // Keys read in the game's own files by the VISE project.
        for (name, key) in [("bmx", 0x70D5_4E4D_4361_6BCB), ("bus2", 0x684A_6B97_B6B0_AC27), ("sanchez", 0x10D3_23D5_55AC_74DB)] {
            assert_eq!(model_key(name), key, "{name}");
        }
        assert_eq!(MODELS.len(), NAMES.iter().map(|n| n.1.len()).sum::<usize>(), "no name twice");
    }

    #[test]
    fn the_name_then_the_class_then_the_mode_say_what_to_draw() {
        let of = |mode, class, name: &str| kind(mode, Vehicle { class, model: if name.is_empty() { 1 } else { model_key(name) } });
        assert_eq!(of(Mode::Car, Some(2), ""), Some(Kind::Suv));
        assert_eq!(of(Mode::Car, Some(1), ""), Some(Kind::Sedan));
        assert_eq!(of(Mode::Car, Some(29), ""), Some(Kind::Pickup));
        assert_eq!(of(Mode::Bike, Some(8), ""), Some(Kind::Motorbike));
        assert_eq!(of(Mode::Bike, Some(8), "sanchez"), Some(Kind::Motocross));
        assert_eq!(of(Mode::Car, Some(17), "bus2"), Some(Kind::Bus));
        assert_eq!(of(Mode::Car, Some(17), ""), Some(Kind::Sedan), "a taxi");
        assert_eq!(of(Mode::Boat, Some(18), ""), Some(Kind::Boat), "the coast guard");
        assert_eq!(of(Mode::Boat, Some(14), "seashark"), Some(Kind::Jetski));
        assert_eq!(of(Mode::Car, Some(26), ""), Some(Kind::Sedan), "a class without a name");
        // A car off a cliff is still a car.
        assert_eq!(of(Mode::Air, Some(2), ""), Some(Kind::Suv));
        assert_eq!(of(Mode::Foot, Some(2), "bus2"), None);
    }

    #[test]
    fn a_way_recorded_before_the_vehicle_was_has_a_drawing_too() {
        let old = |mode| kind(mode, Vehicle::default());
        assert_eq!([Mode::Foot, Mode::Swim].map(old), [None, None]);
        assert_eq!(
            [Mode::Bike, Mode::Car, Mode::Boat, Mode::Air].map(old),
            [Kind::Motorbike, Kind::Sedan, Kind::Boat, Kind::Plane].map(Some)
        );
    }

    #[test]
    fn the_leg_comes_last() {
        for who in [Who::Jason, Who::Lucia] {
            let limbs = rider(who).0;
            let (rest, leg) = limbs.split_at(limbs.len() - LEG);
            assert!(leg.iter().all(|l| l.1[1] < 0.0) && rest.iter().all(|l| l.1[1] > 0.0));
        }
    }

    #[test]
    fn a_vehicle_moves_a_little_and_never_below_the_ground() {
        for kind in ALL {
            let (low, high) = (0..600).map(|i| lift(kind, i as f32 / 60.0)).fold((f32::MAX, 0.0_f32), |(l, h), v| (l.min(v), h.max(v)));
            assert!((0.0..0.1).contains(&low) && (0.5..=2.0).contains(&high), "{kind:?} {low} {high}");
        }
        assert!((0..600).all(|i| (0.2..=1.0).contains(&blade(i as f32 / 60.0))));
    }

    #[test]
    fn every_drawing_stands_on_the_ground_and_keeps_to_its_size() {
        for kind in ALL {
            let d = drawing(kind);
            let round = d.body.iter().chain(d.blades).flat_map(|l| [(l.0, l.2 / 2.0), (l.1, l.2 / 2.0)]).chain(d.wheels.iter().map(|w| ([w.0, w.1], w.1)));
            let mut boxes: Vec<[f32; 4]> = round.map(|([x, y], r)| [x - r, y - r, x + r, y + r]).collect();
            boxes.extend(d.panels.iter().chain(d.windows).map(|p| p.0));
            let low = boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min);
            assert!((-0.1..=1.6).contains(&low), "{kind:?} {low}");
            assert!(boxes.iter().all(|b| b[0] >= -23.0 && b[2] <= 23.0 && b[3] <= 28.0 && b[0] < b[2] && b[1] < b[3]), "{kind:?}");
        }
    }
}
