//! The keyboard's keys: sensor channels, HID usages, LEDs and what can be rebound, from its own tables.

use crate::Error;
use steelmc_common::py_repr;

/// A key with a sensor: its channel, HID usage, name, and Linux key code (none for the SteelSeries key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sensor {
    pub channel: u8,
    pub hid: u8,
    pub name: &'static str,
    pub code: Option<u16>,
}

const fn s(channel: u8, hid: u8, name: &'static str, code: u16) -> Sensor {
    Sensor { channel, hid, name, code: Some(code) }
}

/// Every sensor channel, in channel order. ESC, the F row, nav keys and arrows have no sensor. INT1-5, # and ISO\
/// exist only on JIS or ISO boards.
pub const SENSORS: [Sensor; 68] = [
    s(0, 0x35, "`", 41),
    s(1, 0x1E, "1", 2),
    s(2, 0x1F, "2", 3),
    s(3, 0x20, "3", 4),
    s(4, 0x21, "4", 5),
    s(5, 0x22, "5", 6),
    s(6, 0x23, "6", 7),
    s(7, 0x24, "7", 8),
    s(8, 0x25, "8", 9),
    s(9, 0x26, "9", 10),
    s(10, 0x27, "0", 11),
    s(11, 0x2D, "-", 12),
    s(12, 0x2E, "=", 13),
    s(13, 0x89, "INT3", 124),
    s(14, 0x2B, "TAB", 15),
    s(15, 0x14, "Q", 16),
    s(16, 0x1A, "W", 17),
    s(17, 0x08, "E", 18),
    s(18, 0x15, "R", 19),
    s(19, 0x17, "T", 20),
    s(20, 0x1C, "Y", 21),
    s(21, 0x18, "U", 22),
    s(22, 0x0C, "I", 23),
    s(23, 0x12, "O", 24),
    s(24, 0x13, "P", 25),
    s(25, 0x2F, "[", 26),
    s(26, 0x30, "]", 27),
    s(27, 0x31, "\\", 43),
    s(28, 0x39, "CAPS", 58),
    s(29, 0x04, "A", 30),
    s(30, 0x16, "S", 31),
    s(31, 0x07, "D", 32),
    s(32, 0x09, "F", 33),
    s(33, 0x0A, "G", 34),
    s(34, 0x0B, "H", 35),
    s(35, 0x0D, "J", 36),
    s(36, 0x0E, "K", 37),
    s(37, 0x0F, "L", 38),
    s(38, 0x33, ";", 39),
    s(39, 0x34, "'", 40),
    s(40, 0x32, "#", 43),
    s(41, 0x28, "ENTER", 28),
    s(42, 0xE1, "LSHIFT", 42),
    s(43, 0x64, "ISO\\", 86),
    s(44, 0x1D, "Z", 44),
    s(45, 0x1B, "X", 45),
    s(46, 0x06, "C", 46),
    s(47, 0x19, "V", 47),
    s(48, 0x05, "B", 48),
    s(49, 0x11, "N", 49),
    s(50, 0x10, "M", 50),
    s(51, 0x36, ",", 51),
    s(52, 0x37, ".", 52),
    s(53, 0x38, "/", 53),
    s(54, 0x87, "INT1", 89),
    s(55, 0xE5, "RSHIFT", 54),
    s(56, 0xE0, "LCTRL", 29),
    s(57, 0xE3, "LGUI", 125),
    s(58, 0xE2, "LALT", 56),
    s(59, 0x8B, "INT5", 94),
    s(60, 0x2C, "SPACE", 57),
    s(61, 0x8A, "INT4", 92),
    s(62, 0x88, "INT2", 93),
    s(63, 0xE6, "RALT", 100),
    s(64, 0xE7, "RGUI", 126),
    Sensor { channel: 65, hid: 0xF0, name: "SS", code: None },
    s(66, 0xE4, "RCTRL", 97),
    s(67, 0x2A, "BKSP", 14),
];

pub const ALIASES: [(&str, &str); 21] = [
    ("SHIFT", "LSHIFT"),
    ("CTRL", "LCTRL"),
    ("ALT", "LALT"),
    ("WIN", "LGUI"),
    ("META", "LGUI"),
    ("SUPER", "LGUI"),
    ("RETURN", "ENTER"),
    ("BACKSPACE", "BKSP"),
    ("CAPSLOCK", "CAPS"),
    ("COMMA", ","),
    ("PERIOD", "."),
    ("SLASH", "/"),
    ("BACKSLASH", "\\"),
    ("SEMICOLON", ";"),
    ("QUOTE", "'"),
    ("GRAVE", "`"),
    ("TILDE", "`"),
    ("MINUS", "-"),
    ("EQUALS", "="),
    ("LBRACKET", "["),
    ("RBRACKET", "]"),
];

/// Keys with an LED but no sensor, by HID usage.
pub const NO_SENSOR: [(&str, u8); 26] = [
    ("ESC", 0x29),
    ("F1", 0x3A),
    ("F2", 0x3B),
    ("F3", 0x3C),
    ("F4", 0x3D),
    ("F5", 0x3E),
    ("F6", 0x3F),
    ("F7", 0x40),
    ("F8", 0x41),
    ("F9", 0x42),
    ("F10", 0x43),
    ("F11", 0x44),
    ("F12", 0x45),
    ("PRTSC", 0x46),
    ("SCRLK", 0x47),
    ("PAUSE", 0x48),
    ("INSERT", 0x49),
    ("HOME", 0x4A),
    ("PGUP", 0x4B),
    ("DELETE", 0x4C),
    ("END", 0x4D),
    ("PGDN", 0x4E),
    ("RIGHT", 0x4F),
    ("LEFT", 0x50),
    ("DOWN", 0x51),
    ("UP", 0x52),
];
pub const MENU: (&str, u8) = ("MENU", 0x65);

/// The numpad and the controls around the wheel have no sensor.
pub const NUMPAD: [(&str, u8); 18] = [
    ("KP_NUM", 0x53),
    ("KP_DIV", 0x54),
    ("KP_MUL", 0x55),
    ("KP_SUB", 0x56),
    ("KP_ADD", 0x57),
    ("KP_ENTER", 0x58),
    ("KP1", 0x59),
    ("KP2", 0x5A),
    ("KP3", 0x5B),
    ("KP4", 0x5C),
    ("KP5", 0x5D),
    ("KP6", 0x5E),
    ("KP7", 0x5F),
    ("KP8", 0x60),
    ("KP9", 0x61),
    ("KP0", 0x62),
    ("KP_DOT", 0x63),
    ("KP_COMMA", 0x85),
];
/// The firmware also lists F2-F4 and F6-F8, which this board has no control for.
pub const WHEEL_KEYS: [(&str, u8); 2] = [("WHEEL_PRESS", 0xF1), ("MEDIA_BUTTON", 0xF5)];
pub const WHEEL_DIRECTIONS: [&str; 2] = ["WHEEL_UP", "WHEEL_DOWN"];

/// Every key the lighting chip has an LED for, sensor or not, from its own table.
pub const LED_HIDS: [u8; 113] = [
    0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16,
    0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29,
    0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0x3C,
    0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F,
    0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x61, 0x62,
    0x63, 0x64, 0x85, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0xE0, 0xE1, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xF0, 0xFB,
];

pub fn sensor(name: &str) -> Option<&'static Sensor> {
    SENSORS.iter().find(|s| s.name == name)
}

pub fn sensor_by_hid(hid: u8) -> Option<&'static Sensor> {
    SENSORS.iter().find(|s| s.hid == hid)
}

fn alias(name: &str) -> &str {
    ALIASES.iter().find(|(from, _)| *from == name).map_or(name, |(_, to)| to)
}

/// How a key name is read: upper-cased if it's a word or a letter, so `w`, `space` and `,` all work.
fn normalise(key: &str) -> String {
    let mut chars = key.chars();
    let single_symbol = matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphabetic());
    let name = if single_symbol { key.to_owned() } else { key.to_uppercase() };
    alias(&name).to_owned()
}

fn sorted_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut names: Vec<&str> = names.filter(|n| !n.starts_with("INT")).collect();
    names.sort_unstable();
    names.dedup();
    names.join(" ")
}

/// A key with a sensor: `w`, `W`, `space`, `SPACE`, `comma`, `,`.
pub fn key_name(key: &str) -> Result<&'static str, Error> {
    let name = normalise(key);
    sensor(&name).map(|s| s.name).ok_or_else(|| {
        Error::Invalid(format!(
            "{} has no sensor. Keys with one: {}",
            py_repr(key),
            sorted_names(SENSORS.iter().map(|s| s.name))
        ))
    })
}

/// Which keys a command is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keys {
    /// Every key with a sensor on this keyboard.
    All,
    /// As typed: `WASD`, `W,A,SPACE`, `SPACE`, or `,`.
    Text(String),
    List(Vec<String>),
}

impl From<&str> for Keys {
    fn from(text: &str) -> Keys {
        Keys::Text(text.to_owned())
    }
}

/// The key names in `keys`, or `None` for all of them. A text with commas is a list; a key's own name is that key;
/// anything else is one key per character.
pub fn key_names(keys: &Keys) -> Result<Option<Vec<&'static str>>, Error> {
    let items: Vec<String> = match keys {
        Keys::All => return Ok(None),
        Keys::List(list) => list.clone(),
        Keys::Text(text) if text.contains(',') && text != "," => {
            text.split(',').filter(|k| !k.is_empty()).map(str::to_owned).collect()
        }
        Keys::Text(text) => {
            let upper = text.to_uppercase();
            let named =
                sensor(&upper).is_some() || ALIASES.iter().any(|(from, _)| *from == upper) || sensor(text).is_some();
            if named { vec![text.clone()] } else { text.chars().map(String::from).collect() }
        }
    };
    items.iter().map(|k| key_name(k)).collect::<Result<_, _>>().map(Some)
}

/// The HID usage of any key with an LED, sensor or not.
pub fn led_hid(key: &str) -> Result<u8, Error> {
    let name = normalise(key);
    sensor(&name)
        .map(|s| s.hid)
        .or_else(|| NO_SENSOR.iter().chain(&[MENU]).chain(&NUMPAD).find(|(n, _)| *n == name).map(|(_, hid)| *hid))
        .ok_or_else(|| {
            let known =
                SENSORS.iter().map(|s| s.name).chain(NO_SENSOR.iter().chain(&[MENU]).chain(&NUMPAD).map(|(n, _)| *n));
            Error::Invalid(format!("{} isn't a key with an LED. Known: {}", py_repr(key), sorted_names(known)))
        })
}

/// Every key the keyboard lets you rebind, in the firmware table's order: sensor keys, the keys without a sensor, the
/// numpad, then the controls around the wheel.
pub fn bind_hids() -> impl Iterator<Item = (&'static str, u8)> {
    SENSORS
        .iter()
        .map(|s| (s.name, s.hid))
        .chain(NO_SENSOR.iter().copied())
        .chain(NUMPAD.iter().copied())
        .chain(WHEEL_KEYS.iter().copied())
}

pub fn bind_hid(name: &str) -> Option<u8> {
    bind_hids().find(|(n, _)| *n == name).map(|(_, hid)| hid)
}

pub fn bind_name(hid: u8) -> Option<&'static str> {
    bind_hids().find(|(_, h)| *h == hid).map(|(n, _)| n)
}

/// Whether a key has a sensor, and so a deeper press.
pub fn is_deep(hid: u8) -> bool {
    sensor_by_hid(hid).is_some()
}

/// A key the keyboard can rebind, or `WHEEL_UP` / `WHEEL_DOWN`: `caps`, `CAPS`, `f13`...
pub fn bind_key(key: &str) -> Result<&'static str, Error> {
    let name = normalise(key);
    if let Some(found) = bind_hids().map(|(n, _)| n).chain(WHEEL_DIRECTIONS).find(|n| *n == name) {
        return Ok(found);
    }
    Err(Error::Invalid(format!(
        "{} isn't a key the keyboard can rebind. Keys: {} {}",
        py_repr(key),
        sorted_names(bind_hids().map(|(n, _)| n)),
        WHEEL_DIRECTIONS.join(" ")
    )))
}

#[cfg(test)]
mod tests {
    use super::{Keys, bind_hids, bind_key, key_name, key_names, led_hid};

    #[test]
    fn names() {
        assert_eq!(key_name("w").unwrap(), "W");
        assert_eq!(key_name("space").unwrap(), "SPACE");
        assert_eq!(key_name("comma").unwrap(), ",");
        assert_eq!(key_name(",").unwrap(), ",");
        assert!(key_name("F1").is_err());
        assert_eq!(key_names(&"WASD".into()).unwrap().unwrap(), ["W", "A", "S", "D"]);
        assert_eq!(key_names(&"W,A,SPACE".into()).unwrap().unwrap(), ["W", "A", "SPACE"]);
        assert_eq!(key_names(&"space".into()).unwrap().unwrap(), ["SPACE"]);
        assert_eq!(key_names(&"F1".into()).unwrap().unwrap(), ["F", "1"]);
        assert_eq!(key_names(&Keys::All).unwrap(), None);
        assert_eq!(led_hid("esc").unwrap(), 0x29);
        assert_eq!(led_hid("KP1").unwrap(), 0x59);
        assert_eq!(bind_key("caps").unwrap(), "CAPS");
        assert_eq!(bind_key("wheel_up").unwrap(), "WHEEL_UP");
        assert_eq!(bind_hids().count(), 68 + 26 + 18 + 2);
    }
}
