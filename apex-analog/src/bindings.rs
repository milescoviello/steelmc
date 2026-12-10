//! What a key does, as the keyboard stores it: a 5-byte record per key and layer. Text in, text out, so what's printed
//! can be typed back in, and a check on every record before it's sent.

use crate::Error;
use crate::keys::bind_hids;
use steelmc_common::py_repr;

pub const KEYS_KIND: u8 = 0x51;
pub const MEDIA_KIND: u8 = 0x61;
pub const BUILTIN_KIND: u8 = 0x62;
pub type Record = [u8; 5];

pub const MEDIA: [(u8, &str); 7] = [
    (0xB5, "next"),
    (0xB6, "previous"),
    (0xB7, "stop"),
    (0xCD, "play-pause"),
    (0xE2, "mute"),
    (0xE9, "volume-up"),
    (0xEA, "volume-down"),
];
pub const SIMPLE: [(&str, u8); 5] =
    [("none", 0x00), ("scroll-up", 0x31), ("scroll-down", 0x32), ("tilt-left", 0x33), ("tilt-right", 0x34)];
/// The keyboard's own functions, as its defaults put them on the SteelSeries layer: (function, when) -> the key they
/// start on. "When" is 0 on press, 1 while held. Only these can be sent, so they can be moved or put back, never
/// invented.
pub const BUILTINS: [((u8, u8), &str); 9] = [
    ((1, 0), "F9"),
    ((2, 1), "F10"),
    ((3, 1), "F11"),
    ((4, 1), "F12"),
    ((5, 0), "LGUI"),
    ((6, 0), "O"),
    ((7, 0), "I"),
    ((8, 0), "T"),
    ((10, 0), "Q"),
];
const OUTPUT_ALIASES: [(&str, &str); 9] = [
    ("control", "ctrl"),
    ("win", "meta"),
    ("super", "meta"),
    ("return", "enter"),
    ("escape", "esc"),
    ("del", "delete"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("prtsc", "printscreen"),
];

fn named(first: u8, names: &[&'static str], usage: u8) -> Option<&'static str> {
    usage.checked_sub(first).and_then(|i| names.get(usize::from(i))).copied()
}

const LETTERS: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w",
    "x", "y", "z",
];
const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
const F_LOW: [&str; 12] = ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];
const F_HIGH: [&str; 12] = ["f13", "f14", "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24"];
const SYMBOLS: [&str; 17] =
    ["enter", "esc", "backspace", "tab", "space", "-", "=", "[", "]", "\\", "#", ";", "'", "`", ",", ".", "/"];
const NAVIGATION: [&str; 13] = [
    "printscreen",
    "scrolllock",
    "pause",
    "insert",
    "home",
    "pageup",
    "delete",
    "end",
    "pagedown",
    "right",
    "left",
    "down",
    "up",
];
const MODIFIERS: [&str; 8] = ["ctrl", "shift", "alt", "meta", "rctrl", "rshift", "ralt", "rmeta"];
const KEYPAD: [&str; 16] = [
    "numlock", "kp/", "kp*", "kp-", "kp+", "kp-enter", "kp1", "kp2", "kp3", "kp4", "kp5", "kp6", "kp7", "kp8", "kp9",
    "kp0",
];
const INTERNATIONAL: [&str; 5] = ["int1", "int2", "int3", "int4", "int5"];

/// What a keyboard usage is called in a binding, spelled as aerox spells it, so both tools take the same actions.
pub fn output_key(usage: u8) -> Option<&'static str> {
    named(0x04, &LETTERS, usage)
        .or_else(|| named(0x1E, &DIGITS, usage))
        .or_else(|| named(0x3A, &F_LOW, usage))
        .or_else(|| named(0x68, &F_HIGH, usage))
        .or_else(|| named(0x28, &SYMBOLS, usage))
        .or_else(|| named(0x46, &NAVIGATION, usage))
        .or_else(|| named(0xE0, &MODIFIERS, usage))
        .or_else(|| named(0x53, &KEYPAD, usage))
        .or_else(|| named(0x87, &INTERNATIONAL, usage))
        .or(match usage {
            0x39 => Some("capslock"),
            0x63 => Some("kp."),
            0x85 => Some("kp,"),
            0x64 => Some("iso\\"),
            0x65 => Some("menu"),
            _ => None,
        })
}

fn output_usage(name: &str) -> Option<u8> {
    (0..=255).find(|&usage| output_key(usage) == Some(name))
}

/// A key name in a binding, through its aliases: `control`, `win`, and apex-analog's own names like `lctrl` or `bksp`.
fn output_alias(name: &str) -> String {
    if let Some((_, to)) = OUTPUT_ALIASES.iter().find(|(from, _)| *from == name) {
        return (*to).to_owned();
    }
    bind_hids()
        .find(|(bind, hid)| {
            let lower = bind.to_lowercase();
            lower == name && output_usage(&lower).is_none() && output_key(*hid).is_some()
        })
        .and_then(|(_, hid)| output_key(hid))
        .map_or_else(|| name.to_owned(), str::to_owned)
}

fn media_name(usage: u8) -> Option<&'static str> {
    MEDIA.iter().find(|(u, _)| *u == usage).map(|(_, n)| *n)
}

fn simple_name(kind: u8) -> Option<&'static str> {
    SIMPLE.iter().find(|(_, k)| *k == kind).map(|(n, _)| *n)
}

fn builtin_key(function: u8, when: u8) -> Option<&'static str> {
    BUILTINS.iter().find(|(f, _)| *f == (function, when)).map(|(_, k)| *k)
}

/// What a key does out of the box on each layer, from the firmware's restore-defaults code.
pub fn default_binding(layer: u8, hid: u8) -> Record {
    match layer {
        0 => match hid {
            0xF1 => [MEDIA_KIND, 0xE2, 0, 0, 0],
            0xF5 => [MEDIA_KIND, 0xCD, 0, 0, 0],
            0xF6 => [MEDIA_KIND, 0xB5, 0, 0, 0],
            0xF7 => [MEDIA_KIND, 0xB6, 0, 0, 0],
            _ => [KEYS_KIND, hid, 0, 0, 0],
        },
        1 => BUILTINS
            .iter()
            .find(|(_, key)| crate::keys::bind_hid(key) == Some(hid))
            .map_or([0; 5], |((function, when), _)| [BUILTIN_KIND, *function, *when, 0, 0]),
        _ => [0; 5],
    }
}

/// What the volume wheel does out of the box: (up, down) on the normal and the SteelSeries layer.
pub fn default_wheel(layer: u8) -> (Record, Record) {
    if layer == 0 { ([MEDIA_KIND, 0xE9, 0, 0, 0], [MEDIA_KIND, 0xEA, 0, 0, 0]) } else { ([0; 5], [0; 5]) }
}

/// A binding as the text [`parse_binding`] takes.
pub fn describe_binding(record: &Record) -> String {
    let (kind, rest) = (record[0], &record[1..]);
    let quiet = |from: usize| record[from..].iter().all(|&b| b == 0);
    if (0x01..=0x08).contains(&kind) && quiet(1) {
        return format!("mouse{kind}");
    }
    if let Some(name) = simple_name(kind).filter(|_| quiet(1)) {
        return name.to_owned();
    }
    if kind == KEYS_KIND {
        let keys: Vec<String> = rest
            .iter()
            .filter(|&&k| k != 0)
            .map(|&k| output_key(k).map_or_else(|| format!("{k:#04x}"), str::to_owned))
            .collect();
        return if keys.is_empty() { "none".to_owned() } else { keys.join("+") };
    }
    if kind == MEDIA_KIND && quiet(2) {
        return format!("media:{}", media_name(rest[0]).map_or_else(|| format!("{:#04x}", rest[0]), str::to_owned));
    }
    if kind == BUILTIN_KIND && builtin_key(rest[0], rest[1]).is_some() && quiet(3) {
        let when = if rest[1] == 0 { String::new() } else { format!(":{}", rest[1]) };
        return format!("builtin:{}{when}", rest[0]);
    }
    format!("raw:{}", steelmc_hid::hex(record))
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

/// `esc`, `ctrl+c`, `media:mute`, `mouse4`, `scroll-up`, `builtin:10` or `none`, as the keyboard's 5-byte record.
pub fn parse_binding(text: &str) -> Result<Record, Error> {
    let t = text.trim().to_lowercase();
    let t = if t == "nothing" { "none".to_owned() } else { t };
    if let Some((_, code)) = SIMPLE.iter().find(|(name, _)| *name == t) {
        return Ok([*code, 0, 0, 0, 0]);
    }
    if let Some(n) = t.strip_prefix("mouse").map(|rest| rest.strip_prefix(' ').unwrap_or(rest)) {
        if let [digit @ b'1'..=b'8'] = n.as_bytes() {
            return Ok([digit - b'0', 0, 0, 0, 0]);
        }
    }
    if let Some(name) = t.strip_prefix("media:") {
        let Some((usage, _)) = MEDIA.iter().find(|(_, n)| *n == name) else {
            let names: Vec<&str> = MEDIA.iter().map(|(_, n)| *n).collect();
            return Err(invalid(format!("Unknown media action {}. Choose from: {}.", py_repr(name), names.join(", "))));
        };
        return Ok([MEDIA_KIND, *usage, 0, 0, 0]);
    }
    if let Some(found) = parse_builtin(&t) {
        let (function, when) = found;
        if builtin_key(function, when).is_none() {
            let known: Vec<String> = BUILTINS
                .iter()
                .map(|((f, w), k)| {
                    let when = if *w == 0 { String::new() } else { format!(":{w}") };
                    format!("builtin:{f}{when} (normally SS+{k})")
                })
                .collect();
            return Err(invalid(format!(
                "The keyboard's own functions can only be moved, not made up. Known: {}",
                known.join(", ")
            )));
        }
        return Ok([BUILTIN_KIND, function, when, 0, 0]);
    }
    let t = t.strip_prefix("keys:").unwrap_or(&t);
    let names: Vec<String> = split_plus(t).iter().map(|n| output_alias(n.trim())).collect();
    if !(1..=4).contains(&names.len()) {
        return Err(invalid("A key can send up to 4 keys at once."));
    }
    let unknown: Vec<&str> = names.iter().filter(|n| output_usage(n).is_none()).map(String::as_str).collect();
    if !unknown.is_empty() {
        return Err(invalid(format!("Unknown key or action: {}.", unknown.join(", "))));
    }
    let mut record = [KEYS_KIND, 0, 0, 0, 0];
    for (slot, name) in record[1..].iter_mut().zip(&names) {
        *slot = output_usage(name).expect("checked above");
    }
    Ok(record)
}

/// `builtin:N` or `builtin:N:W`, numbers only; numbers past a byte can't be a known function either.
fn parse_builtin(t: &str) -> Option<(u8, u8)> {
    let rest = t.strip_prefix("builtin:")?;
    let (function, when) = match rest.split_once(':') {
        Some((f, w)) => (f, Some(w)),
        None => (rest, None),
    };
    let number = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok());
    let function = number(function)?;
    let when = match when {
        Some(w) => number(w)?,
        None => Some(0),
    };
    let byte = |n: Option<u64>| n.and_then(|n| u8::try_from(n).ok()).unwrap_or(u8::MAX);
    Some((byte(function), byte(when)))
}

/// Splits on `+`, except a `+` at the very end, which is the key itself.
fn split_plus(t: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in t.char_indices() {
        if c == '+' && i + 1 != t.len() {
            parts.push(&t[start..i]);
            start = i + 1;
        }
    }
    parts.push(&t[start..]);
    parts
}

/// Only records whose effect was read in the firmware's key handling, with nothing stray in the unused bytes.
pub fn check_record(record: &[u8]) -> Result<(), Error> {
    if record.len() != 5 {
        return Err(invalid(format!("a binding is 5 bytes, not {}", record.len())));
    }
    let (kind, rest) = (record[0], &record[1..]);
    let quiet = |r: &[u8]| r.iter().all(|&b| b == 0);
    let ok = match kind {
        0x00..=0x08 => quiet(rest),
        _ if simple_name(kind).is_some() => quiet(rest),
        KEYS_KIND => !quiet(rest) && rest.iter().all(|&k| k == 0 || output_key(k).is_some()),
        MEDIA_KIND => media_name(rest[0]).is_some() && quiet(&rest[1..]),
        BUILTIN_KIND => builtin_key(rest[0], rest[1]).is_some() && quiet(&rest[2..]),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        let spaced: Vec<String> = record.iter().map(|b| format!("{b:02x}")).collect();
        Err(invalid(format!("refused to send binding {}: not a kind this tool knows is safe", spaced.join(" "))))
    }
}

#[cfg(test)]
mod tests {
    use super::{check_record, default_binding, describe_binding, parse_binding};

    #[test]
    fn round_trips() {
        for text in
            ["esc", "ctrl+c", "media:mute", "mouse4", "scroll-up", "builtin:10", "builtin:2:1", "none", "kp-enter"]
        {
            let record = parse_binding(text).unwrap();
            assert_eq!(describe_binding(&record), text, "{text}");
            check_record(&record).unwrap();
        }
        assert_eq!(parse_binding("LCTRL+Bksp").unwrap(), [0x51, 0xE0, 0x2A, 0, 0]);
        assert_eq!(parse_binding("mouse 3").unwrap(), [3, 0, 0, 0, 0]);
        assert_eq!(parse_binding("nothing").unwrap(), [0; 5]);
        assert!(parse_binding("builtin:9").is_err());
        assert!(parse_binding("a+b+c+d+e").is_err());
        assert!(parse_binding("ctrl++").is_err());
        assert_eq!(default_binding(1, 0x42), [0x62, 1, 0, 0, 0]);
        assert_eq!(default_binding(0, 0xF1), [0x61, 0xE2, 0, 0, 0]);
        assert!(check_record(&[0x51, 0, 0, 0, 0]).is_err());
        assert_eq!(describe_binding(&[0x77, 1, 2, 3, 4]), "raw:7701020304");
    }
}
