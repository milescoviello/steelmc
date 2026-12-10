//! Linux key codes: what the keyboard's keys are called in key events, and what virtual keys send.

use crate::Error;
use crate::keys::{ALIASES, SENSORS};
use steelmc_common::py_repr;

/// Keys with no sensor, by name and Linux key code.
const OTHER_CODES: [(&str, u16); 38] = [
    ("ESC", 1),
    ("PRTSC", 99),
    ("SCRLK", 70),
    ("PAUSE", 119),
    ("INSERT", 110),
    ("DELETE", 111),
    ("HOME", 102),
    ("END", 107),
    ("PGUP", 104),
    ("PGDN", 109),
    ("UP", 103),
    ("LEFT", 105),
    ("RIGHT", 106),
    ("DOWN", 108),
    ("MENU", 127),
    ("F1", 59),
    ("F2", 60),
    ("F3", 61),
    ("F4", 62),
    ("F5", 63),
    ("F6", 64),
    ("F7", 65),
    ("F8", 66),
    ("F9", 67),
    ("F10", 68),
    ("F11", 87),
    ("F12", 88),
    ("F13", 183),
    ("F14", 184),
    ("F15", 185),
    ("F16", 186),
    ("F17", 187),
    ("F18", 188),
    ("F19", 189),
    ("F20", 190),
    ("F21", 191),
    ("F22", 192),
    ("F23", 193),
];
const F24: (&str, u16) = ("F24", 194);

/// The numpad's key codes, for its key events.
const NUMPAD_CODES: [(u16, &str); 18] = [
    (69, "KP_NUM"),
    (98, "KP_DIV"),
    (55, "KP_MUL"),
    (74, "KP_SUB"),
    (78, "KP_ADD"),
    (96, "KP_ENTER"),
    (79, "KP1"),
    (80, "KP2"),
    (81, "KP3"),
    (75, "KP4"),
    (76, "KP5"),
    (77, "KP6"),
    (71, "KP7"),
    (72, "KP8"),
    (73, "KP9"),
    (82, "KP0"),
    (83, "KP_DOT"),
    (121, "KP_COMMA"),
];

/// Every key name with a Linux key code: the sensor keys, then the others.
pub fn keycodes() -> impl Iterator<Item = (&'static str, u16)> {
    SENSORS
        .iter()
        .filter_map(|s| s.code.map(|c| (s.name, c)))
        .chain(OTHER_CODES.iter().copied())
        .chain(std::iter::once(F24))
}

/// A key's Linux key code: `w`, `F13`, `space`...
pub fn keycode(name: &str) -> Result<u16, Error> {
    let mut chars = name.chars();
    let symbol = matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphabetic());
    let upper = if symbol { name.to_owned() } else { name.to_uppercase() };
    let upper = ALIASES.iter().find(|(from, _)| *from == upper).map_or(upper.clone(), |(_, to)| (*to).to_owned());
    keycodes().find(|(n, _)| *n == upper).map(|(_, c)| c).ok_or_else(|| {
        let mut known: Vec<&str> = keycodes().map(|(n, _)| n).collect();
        known.sort_unstable();
        known.dedup();
        Error::Invalid(format!("unknown key {}. Known: {}", py_repr(name), known.join(" ")))
    })
}

/// The name of a key with no sensor from its Linux key code: only its key events show it was pressed. The board has
/// no Menu key.
pub fn unsensed(code: u16) -> Option<&'static str> {
    crate::keys::NO_SENSOR
        .iter()
        .find_map(|(name, _)| keycodes().find(|(n, c)| n == name && *c == code).map(|(n, _)| n))
        .or_else(|| NUMPAD_CODES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n))
}

#[cfg(test)]
mod tests {
    use super::{keycode, unsensed};

    #[test]
    fn codes() {
        assert_eq!(keycode("w").unwrap(), 17);
        assert_eq!(keycode("F13").unwrap(), 183);
        assert_eq!(keycode("F24").unwrap(), 194);
        assert_eq!(keycode("ctrl").unwrap(), 29);
        assert!(keycode("SS").is_err());
        assert_eq!(unsensed(1), Some("ESC"));
        assert_eq!(unsensed(63), Some("F5"));
        assert_eq!(unsensed(96), Some("KP_ENTER"));
        assert_eq!(unsensed(17), None);
        assert_eq!(unsensed(127), None);
    }
}
