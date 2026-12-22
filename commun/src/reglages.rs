//! The shared settings file: one `key = value` per line, keys prefixed by the
//! mod (`horloge_ralenti`). Section lines and comments are ignored, as the
//! native Settings menu does, since it writes the same file.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

/// How often the file's date is checked, in milliseconds.
const CHECK_EVERY: u64 = 2000;

#[derive(Default)]
pub struct Reglages {
    values: BTreeMap<String, String>,
    stamp: Option<SystemTime>,
    next_check: u64,
    loaded: bool,
}

impl Reglages {
    /// Reads the file again if it changed. Returns true when the values changed.
    pub fn refresh(&mut self, path: &Path, now: u64) -> bool {
        if now < self.next_check {
            return false;
        }
        self.next_check = now + CHECK_EVERY;
        let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if self.loaded && stamp == self.stamp {
            return false;
        }
        self.loaded = true;
        self.stamp = stamp;
        let values = std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default();
        let changed = values != self.values;
        self.values = values;
        changed
    }

    pub fn from_text(text: &str) -> Self {
        Self { values: parse(text), ..Self::default() }
    }

    /// 1/0, oui/non, on/off, true/false. Anything else gives the default.
    pub fn bool(&self, key: &str, default: bool) -> bool {
        match self.values.get(key).map(|v| v.to_ascii_lowercase()).as_deref() {
            Some("1" | "oui" | "on" | "true") => true,
            Some("0" | "non" | "off" | "false") => false,
            _ => default,
        }
    }

    /// A number within min..=max, with a dot or a comma. Anything else gives the default.
    pub fn number(&self, key: &str, default: f32, min: f32, max: f32) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.replace(',', ".").parse::<f32>().ok())
            .filter(|n| n.is_finite() && (min..=max).contains(n))
            .unwrap_or(default)
    }
}

fn parse(text: &str) -> BTreeMap<String, String> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let pair = line.split([';', '#']).next()?;
            let (key, value) = pair.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            (!key.is_empty() && !key.starts_with('[')).then(|| (key, value.trim().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_and_ignores_the_rest() {
        let r = Reglages::from_text(
            "\u{feff}; commentaire\n[horloge]\nhorloge_ralenti = 2,5 ; plus lent\nhorloge_pause=oui\nnimporte quoi\n",
        );
        assert_eq!(r.number("horloge_ralenti", 1.0, 1.0, 20.0), 2.5);
        assert!(r.bool("horloge_pause", false));
        assert!(r.bool("absent", true));
    }

    #[test]
    fn bad_values_keep_the_default() {
        let r = Reglages::from_text("a = 99\nb = peut-etre\nc = NaN\n");
        assert_eq!(r.number("a", 1.0, 1.0, 20.0), 1.0);
        assert!(!r.bool("b", false));
        assert_eq!(r.number("c", 3.0, 1.0, 20.0), 3.0);
    }
}
