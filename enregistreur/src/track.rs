//! The track file: a header, then points of a fixed size, added as the player moves.
//!
//! The header gives its own length and the length of a point, so a reader
//! skips what it does not know. A version that stores more per point appends
//! bytes to the point and sets a bit of `fields`: an older reader still reads
//! the file, and this one still reads older files.
//!
//! Header, 32 bytes, little-endian:
//!   0  magic "TRJT"      4  version (2)        6  header length (32)
//!   8  point length (14) 10 position units per metre (8)
//!   12 time unit in ms (100)                   14 fields (1; bit 0: altitude)
//!   16 altitude units per metre (4)            18 zeros
//! Point, 14 bytes: x i32, y i32 (position units), time since the point
//! before u16 (time units; 0 after a break; a wait of more than 109 minutes
//! is stored as 109 minutes), mode u8, flags u8 (bit 0: break, bit 1: death,
//! bits 2 and 3: who was played, 0 when it is not known), altitude i16
//! (altitude units; -32768 when it is not known).
//!
//! Version 1 had no altitude: 12 bytes per point, fields 0. The map in 3D
//! places a point by its altitude, so a version 1 file is converted when it
//! is first written to, its points marked "altitude not known", and a copy
//! of it is kept beside it.

use std::fs::OpenOptions;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: [u8; 4] = *b"TRJT";
pub const VERSION: u16 = 2;
pub const HEADER_LEN: usize = 32;
pub const POINT_LEN: usize = 14;
pub const UNITS_PER_METRE: u16 = 8;
pub const TIME_UNIT_MS: u16 = 100;
/// Bit of `fields`: each point ends with its altitude.
pub const FIELD_ALTITUDE: u16 = 1;
/// A quarter of a metre, up to 8 km above or below the sea.
pub const ALTITUDE_UNITS_PER_METRE: u16 = 4;
const NO_ALTITUDE: i16 = i16::MIN;
/// What version 1 wrote: no altitude.
const V1_POINT_LEN: usize = 12;

/// The point is not linked to the one before: the first of a session, or
/// after a teleport, a loading screen or a change of character.
pub const BREAK: u8 = 1;
/// The player died here.
pub const DEATH: u8 = 2;
/// Where `Who` is in the flags of the file.
const WHO_SHIFT: u8 = 2;
const WHO_MASK: u8 = 3 << WHO_SHIFT;

/// The character played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Who {
    /// Recorded before version 0.5.0, or the game did not say.
    #[default]
    Unknown = 0,
    Jason = 1,
    Lucia = 2,
}

impl Who {
    /// From what the game answers for the character played: the hash of
    /// "player_jason" or "player_lucia".
    pub fn from_hash(hash: u32) -> Self {
        match hash {
            0x072B_3FF4 => Self::Jason,
            0xD058_819F => Self::Lucia,
            _ => Self::Unknown,
        }
    }

    fn from_flags(flags: u8) -> Self {
        match (flags & WHO_MASK) >> WHO_SHIFT {
            1 => Self::Jason,
            2 => Self::Lucia,
            _ => Self::Unknown,
        }
    }
}

/// How the player got to a point from the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Foot = 0,
    Swim = 1,
    Bike = 2,
    Car = 3,
    Boat = 4,
    Air = 5,
}

impl Mode {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Swim,
            2 => Self::Bike,
            3 => Self::Car,
            4 => Self::Boat,
            5 => Self::Air,
            _ => Self::Foot,
        }
    }

    pub fn on_foot(self) -> bool {
        matches!(self, Self::Foot | Self::Swim)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    /// Altitude in metres. None for a point of a version 1 file.
    pub z: Option<f32>,
    /// Milliseconds: since the session started when written, since the first
    /// point of the file when read.
    pub t: u64,
    pub mode: Mode,
    /// BREAK and DEATH.
    pub flags: u8,
    pub who: Who,
}

pub fn header() -> [u8; HEADER_LEN] {
    let mut h = [0; HEADER_LEN];
    h[..4].copy_from_slice(&MAGIC);
    for (at, value) in [
        (4, VERSION),
        (6, HEADER_LEN as u16),
        (8, POINT_LEN as u16),
        (10, UNITS_PER_METRE),
        (12, TIME_UNIT_MS),
        (14, FIELD_ALTITUDE),
        (16, ALTITUDE_UNITS_PER_METRE),
    ] {
        h[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    h
}

struct Layout {
    version: u16,
    header_len: usize,
    point_len: usize,
    units_per_metre: u16,
    time_unit_ms: u16,
    fields: u16,
    altitude_units_per_metre: u16,
}

impl Layout {
    /// Each point ends with an altitude this reader can use.
    fn has_altitude(&self) -> bool {
        self.fields & FIELD_ALTITUDE != 0 && self.point_len >= POINT_LEN && self.altitude_units_per_metre > 0
    }

    fn is_version_1(&self) -> bool {
        self.version == 1
            && self.header_len == HEADER_LEN
            && self.point_len == V1_POINT_LEN
            && self.units_per_metre == UNITS_PER_METRE
            && self.time_unit_ms == TIME_UNIT_MS
            && self.fields == 0
    }
}

fn layout(bytes: &[u8]) -> Option<Layout> {
    if bytes.len() < HEADER_LEN || bytes[..4] != MAGIC {
        return None;
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let l = Layout {
        version: u16_at(4),
        header_len: u16_at(6) as usize,
        point_len: u16_at(8) as usize,
        units_per_metre: u16_at(10),
        time_unit_ms: u16_at(12),
        fields: u16_at(14),
        altitude_units_per_metre: u16_at(16),
    };
    (l.header_len >= HEADER_LEN && l.point_len >= V1_POINT_LEN && l.units_per_metre > 0).then_some(l)
}

/// Turns points into the bytes of the file, one after the other.
#[derive(Default)]
pub struct Encoder {
    /// Time of the last point, in time units.
    last: Option<u64>,
}

impl Encoder {
    /// Points were lost before the next one: it will not be linked to the last.
    pub fn lose(&mut self) {
        self.last = None;
    }

    pub fn encode(&mut self, p: &Point) -> [u8; POINT_LEN] {
        let units = p.t / u64::from(TIME_UNIT_MS);
        let flags = if self.last.is_none() { p.flags | BREAK } else { p.flags };
        // From whole units, so rounding does not add up along the track.
        let dt = match self.last {
            Some(last) if flags & BREAK == 0 => units.saturating_sub(last).min(u64::from(u16::MAX)) as u16,
            _ => 0,
        };
        self.last = Some(units);
        let scale = f32::from(UNITS_PER_METRE);
        let mut b = [0; POINT_LEN];
        b[..4].copy_from_slice(&((p.x * scale).round() as i32).to_le_bytes());
        b[4..8].copy_from_slice(&((p.y * scale).round() as i32).to_le_bytes());
        b[8..10].copy_from_slice(&dt.to_le_bytes());
        b[10] = p.mode as u8;
        b[11] = flags | (p.who as u8) << WHO_SHIFT;
        let altitude = match p.z {
            Some(z) if z.is_finite() => {
                (z * f32::from(ALTITUDE_UNITS_PER_METRE)).round().clamp(f32::from(NO_ALTITUDE + 1), f32::from(i16::MAX)) as i16
            }
            _ => NO_ALTITUDE,
        };
        b[12..14].copy_from_slice(&altitude.to_le_bytes());
        b
    }
}

/// The points of a track file. None when it is not one. An unfinished last
/// point (the game stopped while writing) is left out.
pub fn decode(bytes: &[u8]) -> Option<Vec<Point>> {
    let l = layout(bytes)?;
    let scale = f32::from(l.units_per_metre);
    let mut t = 0_u64;
    let points = bytes
        .get(l.header_len..)?
        .chunks_exact(l.point_len)
        .map(|b| {
            let i32_at = |at: usize| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            t += u64::from(u16::from_le_bytes([b[8], b[9]])) * u64::from(l.time_unit_ms);
            let altitude = if l.has_altitude() { i16::from_le_bytes([b[12], b[13]]) } else { NO_ALTITUDE };
            Point {
                x: i32_at(0) as f32 / scale,
                y: i32_at(4) as f32 / scale,
                z: (altitude != NO_ALTITUDE).then(|| f32::from(altitude) / f32::from(l.altitude_units_per_metre)),
                t,
                mode: Mode::from_u8(b[10]),
                flags: b[11] & !WHO_MASK,
                who: Who::from_flags(b[11]),
            }
        })
        .collect();
    Some(points)
}

/// The track file on disk. It is opened for each write and closed after, so
/// another program can read it while the game runs.
pub struct TrackFile {
    path: PathBuf,
    checked: bool,
}

impl TrackFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path, checked: false }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds encoded points at the end. Converts a version 1 file first, and
    /// refuses a file of another format rather than damage it.
    pub fn append(&mut self, points: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&self.path)?;
        if !self.checked {
            let len = file.metadata()?.len();
            if len == 0 {
                file.write_all(&header())?;
            } else {
                let mut head = [0; HEADER_LEN];
                file.read_exact(&mut head).map_err(|_| other_format())?;
                let l = layout(&head).ok_or_else(other_format)?;
                let ours = l.version == VERSION
                    && l.header_len == HEADER_LEN
                    && l.point_len == POINT_LEN
                    && l.units_per_metre == UNITS_PER_METRE
                    && l.time_unit_ms == TIME_UNIT_MS
                    && l.fields == FIELD_ALTITUDE
                    && l.altitude_units_per_metre == ALTITUDE_UNITS_PER_METRE;
                if l.is_version_1() {
                    self.convert_version_1(&mut file)?;
                } else if !ours {
                    return Err(other_format());
                } else {
                    // Drop a point the game did not finish writing.
                    let whole = (len - HEADER_LEN as u64) / POINT_LEN as u64 * POINT_LEN as u64;
                    file.set_len(HEADER_LEN as u64 + whole)?;
                }
            }
            self.checked = true;
        }
        let end = file.seek(SeekFrom::End(0))?;
        file.write_all(points).inspect_err(|_| {
            // Take back a write cut short (disk full), or the points after
            // it would not line up; if that fails too, check again next time.
            self.checked = file.set_len(end).is_ok();
        })
    }
}

impl TrackFile {
    /// Where the copy of a version 1 file is kept: `Retrace.v1.trk` beside `Retrace.trk`.
    pub fn version_1_copy(&self) -> PathBuf {
        self.path.with_extension("v1.trk")
    }

    /// Rewrites a version 1 file in this format, each point with "altitude
    /// not known". The file is copied first: a rewrite cut short loses nothing.
    fn convert_version_1(&self, file: &mut std::fs::File) -> io::Result<()> {
        let mut old = Vec::new();
        file.seek(SeekFrom::Start(0))?;
        file.read_to_end(&mut old)?;
        let copy = self.version_1_copy();
        if !copy.exists() {
            std::fs::write(&copy, &old)?;
        }
        let mut new = header().to_vec();
        // An unfinished last point is left out by chunks_exact.
        for point in old[HEADER_LEN..].chunks_exact(V1_POINT_LEN) {
            new.extend_from_slice(point);
            new.extend_from_slice(&NO_ALTITUDE.to_le_bytes());
        }
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&new)?;
        file.set_len(new.len() as u64)
    }
}

fn other_format() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "le fichier a un autre format que celui de cette version")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32, t: u64, flags: u8) -> Point {
        Point { x, y, z: Some(12.25), t, mode: Mode::Car, flags, who: Who::Unknown }
    }

    /// A file as version 1 wrote it: 12 bytes per point, no altitude.
    fn version_1_file(points: &[Point]) -> Vec<u8> {
        let mut bytes = header().to_vec();
        bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
        bytes[8..10].copy_from_slice(&12_u16.to_le_bytes());
        bytes[14..18].copy_from_slice(&[0; 4]);
        let mut enc = Encoder::default();
        for p in points {
            bytes.extend_from_slice(&enc.encode(p)[..12]);
        }
        bytes
    }

    fn file_of(points: &[Point]) -> Vec<u8> {
        let mut enc = Encoder::default();
        let mut bytes = header().to_vec();
        for p in points {
            bytes.extend_from_slice(&enc.encode(p));
        }
        bytes
    }

    #[test]
    fn points_come_back_as_written() {
        let written = [
            point(-1234.5, 987.125, 5_000, BREAK),
            point(-1200.0, 990.0, 6_250, 0),
            point(4000.0, -4000.0, 9_999, DEATH),
        ];
        let read = decode(&file_of(&written)).unwrap();
        assert_eq!(read.len(), 3);
        for (w, r) in written.iter().zip(&read) {
            assert_eq!((w.x, w.y, w.z, w.mode, w.flags), (r.x, r.y, r.z, r.mode, r.flags));
        }
        // Times count from the first point, in tenths of a second.
        assert_eq!(read.iter().map(|p| p.t).collect::<Vec<_>>(), [0, 1_200, 4_900]);
    }

    #[test]
    fn who_was_played_is_kept_beside_the_marks() {
        let written: Vec<Point> = [(Who::Unknown, BREAK), (Who::Jason, BREAK | DEATH), (Who::Lucia, BREAK), (Who::Lucia, 0)]
            .into_iter()
            .map(|(who, flags)| Point { who, ..point(0.0, 0.0, 0, flags) })
            .collect();
        let bytes = file_of(&written);
        let read: Vec<(Who, u8)> = decode(&bytes).unwrap().iter().map(|p| (p.who, p.flags)).collect();
        assert_eq!(read, written.iter().map(|p| (p.who, p.flags)).collect::<Vec<_>>());
        // What older files hold there, and the place of the two bits, do not change.
        let marks: Vec<u8> = bytes[HEADER_LEN..].chunks_exact(POINT_LEN).map(|b| b[11]).collect();
        assert_eq!(marks, [1, 0b0111, 0b1001, 0b1000]);
    }

    #[test]
    fn rounding_of_time_does_not_add_up() {
        // 1000 points 150 ms apart: 150 s, not 100 s or 200 s.
        let written: Vec<Point> = (0..1000).map(|i| point(i as f32, 0.0, i * 150, 0)).collect();
        let read = decode(&file_of(&written)).unwrap();
        assert_eq!(read.last().unwrap().t, 149_800);
    }

    #[test]
    fn the_first_point_and_the_one_after_a_loss_are_breaks() {
        let mut enc = Encoder::default();
        assert_eq!(enc.encode(&point(0.0, 0.0, 0, 0))[11], BREAK);
        assert_eq!(enc.encode(&point(1.0, 0.0, 100, 0))[11], 0);
        enc.lose();
        let after = enc.encode(&point(900.0, 0.0, 60_000, DEATH));
        assert_eq!((after[11], u16::from_le_bytes([after[8], after[9]])), (BREAK | DEATH, 0));
    }

    #[test]
    fn a_break_restarts_the_time_between_points() {
        let read = decode(&file_of(&[point(0.0, 0.0, 0, BREAK), point(900.0, 0.0, 60_000, BREAK)])).unwrap();
        assert_eq!(read[1].t, 0);
    }

    #[test]
    fn the_altitude_is_kept_to_a_quarter_of_a_metre_and_can_be_unknown() {
        let at = |z: Option<f32>| Point { z, ..point(0.0, 0.0, 0, 0) };
        let written = [at(Some(-3.1)), at(Some(2500.6)), at(Some(99_999.0)), at(Some(f32::NAN)), at(None)];
        let read: Vec<Option<f32>> = decode(&file_of(&written)).unwrap().iter().map(|p| p.z).collect();
        // A plane above 8 km stays at the top of the scale; a broken reading is "not known".
        assert_eq!(read, [Some(-3.0), Some(2500.5), Some(8191.75), None, None]);
    }

    #[test]
    fn a_version_1_file_is_read_without_altitude() {
        let read = decode(&version_1_file(&[point(10.0, 20.0, 0, BREAK), point(30.0, 40.0, 1_000, 0)])).unwrap();
        assert_eq!((read[1].x, read[1].y, read[1].z, read[1].t), (30.0, 40.0, None, 1_000));
    }

    #[test]
    fn a_longer_point_of_a_later_version_is_still_read() {
        // What a later version could write: 2 more bytes per point, another bit of `fields`.
        let mut bytes = header().to_vec();
        bytes[8..10].copy_from_slice(&16_u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&3_u16.to_le_bytes());
        let mut enc = Encoder::default();
        for p in [point(10.0, 20.0, 0, BREAK), point(30.0, 40.0, 1_000, 0)] {
            bytes.extend_from_slice(&enc.encode(&p));
            bytes.extend_from_slice(&123_i16.to_le_bytes());
        }
        let read = decode(&bytes).unwrap();
        assert_eq!((read[1].x, read[1].y, read[1].z, read[1].t), (30.0, 40.0, Some(12.25), 1_000));
    }

    #[test]
    fn an_unfinished_point_and_a_foreign_file_are_handled() {
        let mut bytes = file_of(&[point(1.0, 2.0, 0, BREAK)]);
        bytes.extend_from_slice(&[1, 2, 3]);
        assert_eq!(decode(&bytes).unwrap().len(), 1);
        assert!(decode(b"pas un trajet").is_none());
    }

    #[test]
    fn the_file_grows_and_refuses_another_format() {
        let dir = std::env::temp_dir().join(format!("retrace-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Retrace.trk");
        let _ = std::fs::remove_file(&path);
        let mut enc = Encoder::default();
        let mut file = TrackFile::new(path.clone());
        file.append(&enc.encode(&point(1.0, 1.0, 0, BREAK))).unwrap();
        file.append(&enc.encode(&point(2.0, 1.0, 500, 0))).unwrap();
        // A new session finds the file, drops the unfinished point, and goes on.
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&[9; 5]).unwrap();
        let mut again = TrackFile::new(path.clone());
        again.append(&Encoder::default().encode(&point(50.0, 1.0, 0, BREAK))).unwrap();
        let read = decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(read.iter().map(|p| p.x).collect::<Vec<_>>(), [1.0, 2.0, 50.0]);

        let other = dir.join("Autre.trk");
        let mut later = header();
        later[8..10].copy_from_slice(&16_u16.to_le_bytes());
        std::fs::write(&other, later).unwrap();
        assert!(TrackFile::new(other.clone()).append(&[0; POINT_LEN]).is_err());
        assert_eq!(std::fs::read(&other).unwrap().len(), HEADER_LEN);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_1_file_is_converted_once_and_its_copy_kept() {
        let dir = std::env::temp_dir().join(format!("retrace-test-v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Retrace.trk");
        let mut old = version_1_file(&[point(1.0, 1.0, 0, BREAK), point(2.0, 1.0, 500, 0)]);
        old.extend_from_slice(&[9; 5]); // a point the game did not finish writing
        std::fs::write(&path, &old).unwrap();

        let mut file = TrackFile::new(path.clone());
        file.append(&Encoder::default().encode(&point(50.0, 1.0, 0, BREAK))).unwrap();
        let read = decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(read.iter().map(|p| (p.x, p.z)).collect::<Vec<_>>(), [(1.0, None), (2.0, None), (50.0, Some(12.25))]);
        assert_eq!(read[1].t, 500);
        assert_eq!(std::fs::read(file.version_1_copy()).unwrap(), old);

        // The next session finds a file of this version: nothing is converted again.
        TrackFile::new(path.clone()).append(&Encoder::default().encode(&point(60.0, 1.0, 0, BREAK))).unwrap();
        assert_eq!(decode(&std::fs::read(&path).unwrap()).unwrap().len(), 4);
        assert_eq!(std::fs::read(file.version_1_copy()).unwrap(), old);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
