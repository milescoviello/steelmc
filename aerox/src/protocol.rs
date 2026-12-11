//! What the mouse understands: the commands this tool may send, with their argument checks, and how its replies and
//! button records read. Every handler was read in firmware 1.2.4 and touches no flash, except SAVE.

use crate::Error;
use std::fmt::Write as _;
use steelmc_common::py_repr;

pub const VENDOR: u16 = 0x1038;
pub const FIRMWARE_BCD: &str = "0124";
pub const FIRMWARE: &str = "1.2.4";
/// The WOW Edition runs newer firmware. Only these commands' handlers came out the same as 1.2.4's, so only these are
/// sent to it. Everything that changes the mouse stays off until someone tries it on a real one.
pub const WOW_CHECKED: [u8; 7] = [0x90, 0xBC, 0xD0, 0xE3, 0xE6, 0xE8, 0xED];

/// One model: product ID, name, connection, bcdDevice, firmware version, and the commands checked on it (all if none).
pub struct Model {
    pub product: u16,
    pub name: &'static str,
    pub kind: &'static str,
    pub bcd: &'static str,
    pub firmware: &'static str,
    pub checked: Option<&'static [u8]>,
}

pub const MODELS: [Model; 4] = [
    Model {
        product: 0x1858,
        name: "Aerox 9 Wireless",
        kind: "dongle",
        bcd: FIRMWARE_BCD,
        firmware: FIRMWARE,
        checked: None,
    },
    Model {
        product: 0x185A,
        name: "Aerox 9 Wireless",
        kind: "wired",
        bcd: FIRMWARE_BCD,
        firmware: FIRMWARE,
        checked: None,
    },
    Model {
        product: 0x1874,
        name: "Aerox 9 Wireless WOW Edition",
        kind: "dongle",
        bcd: "0152",
        firmware: "1.5.2",
        checked: Some(&WOW_CHECKED),
    },
    Model {
        product: 0x1876,
        name: "Aerox 9 Wireless WOW Edition",
        kind: "wired",
        bcd: "0152",
        firmware: "1.5.2",
        checked: Some(&WOW_CHECKED),
    },
];

/// The vendor interface's report descriptor, from the firmware and checked on real hardware. hidraw numbers move
/// across replugs, so this is how the right node is found.
pub const DESCRIPTOR: [u8; 37] = [
    0x06, 0xc0, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x06, 0xc1, 0xff, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x09, 0xf0,
    0x95, 0x40, 0x81, 0x02, 0x09, 0xf1, 0x95, 0x40, 0x91, 0x02, 0x09, 0xf2, 0x96, 0x00, 0x02, 0xb1, 0x02, 0xc0,
];

/// The vendor's table for this mouse: the DPI is (index + 1) * 100 and the value is what the sensor register takes.
/// The steps aren't even, so it can't be replaced with a formula.
pub const DPI_LEVELS: [u8; 180] = [
    0, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 22, 23, 24, 25, 26, 27, 29, 30, 31, 32, 33, 35, 37,
    38, 39, 40, 41, 42, 44, 45, 46, 47, 48, 50, 51, 52, 53, 54, 56, 57, 58, 59, 60, 62, 63, 64, 65, 66, 68, 69, 70, 71,
    72, 74, 75, 76, 77, 78, 80, 81, 82, 83, 84, 86, 87, 88, 89, 90, 92, 93, 94, 95, 96, 98, 99, 100, 101, 102, 104,
    105, 106, 107, 108, 110, 111, 112, 113, 114, 116, 117, 118, 119, 120, 122, 123, 124, 125, 126, 128, 129, 130, 131,
    132, 134, 135, 136, 137, 138, 140, 141, 142, 143, 144, 146, 147, 148, 149, 150, 152, 153, 154, 155, 156, 158, 159,
    160, 161, 162, 164, 165, 166, 167, 168, 170, 171, 172, 173, 174, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185,
    186, 187, 188, 189, 191, 192, 194, 195, 196, 197, 198, 199, 201, 202, 203, 204, 205, 207, 208, 209, 210, 211, 213,
    214,
];
/// Polling rate index -> Hz.
pub const POLLING_HZ: [(u8, u32); 4] = [(0, 1000), (1, 500), (2, 250), (3, 125)];
/// The vendor's timers: off, then half minutes up to 20 minutes.
pub const TIMER_STEP_MS: u32 = 30000;
pub const TIMER_MAX_MS: u32 = 1_200_000;

/// Every read this tool can send, with the arguments it may carry (none for "takes no arguments"). Bit 7 set does NOT
/// mean "read" on this device: 0x91 and 0xD1 look like reads but wipe settings, so this stays a list of known bytes.
/// Through the dongle, bit 6 picks the device: clear for the dongle itself, set to forward to the mouse.
pub const READS: [(u8, Option<&[u8]>); 11] = [
    (0x90, Some(&[0, 1])),    // dongle: 0 = firmware version, 1 = git hash
    (0xBC, None),             // radio link up?
    (0xD0, Some(&[0, 1])),    // mouse: 0 = firmware version, 1 = git hash
    (0xD2, None),             // battery
    (0xE3, None),             // brightness, idle brightness, smart lighting, idle timeout
    (0xE6, None),             // reactive lighting
    (0xE8, None),             // sensor low power mode
    (0xE9, None),             // sleep time
    (0xEA, Some(&[0, 1, 2])), // button records, by page
    (0xEB, None),             // polling rate
    (0xED, None),             // DPI stages
];

pub const SAVE: u8 = 0x51;
/// The two flash blocks this tool changes.
pub const SAVE_BLOCKS: [(&str, u8); 2] = [("config", 1), ("lighting", 2)];
/// Every write this tool can send. None reach flash on their own: they change RAM until SAVE. The firmware itself
/// checks little, so the checks in [`check_write`] are the only ones.
pub const WRITES: [u8; 11] = [0x61, 0x62, 0x63, 0x66, 0x68, 0x69, 0x6A, 0x6B, 0x6D, 0x6E, SAVE];

const NO_ECHO: [u8; 2] = [0x90, 0xD0];
/// The dongle couldn't forward: mouse off, asleep or out of range.
pub const UNREACHABLE: [u8; 2] = [0x40, 0xFF];
const RECORD_KINDS: [u8; 16] = [0x00, 1, 2, 3, 4, 5, 6, 7, 8, 0x30, 0x31, 0x32, 0x33, 0x34, 0x51, 0x61];

fn is_timer(ms: u32) -> bool {
    ms <= TIMER_MAX_MS && ms % TIMER_STEP_MS == 0
}

fn u32_le(args: &[u8]) -> u32 {
    args.iter().rev().fold(0, |n, &b| (n << 8) | u32::from(b))
}

fn check_dpi(args: &[u8]) -> bool {
    let [count, current, levels @ ..] = args else { return false };
    levels.len() == 5
        && (1..=5).contains(count)
        && current < count
        && levels[..usize::from(*count)].iter().all(|v| DPI_LEVELS.contains(v))
}

fn check_buttons(args: &[u8]) -> bool {
    let [page, data @ ..] = args else { return false };
    let size = if *page == 2 { 40 } else { 30 };
    *page <= 2 && data.len() == size && (0..size).step_by(5).all(|i| RECORD_KINDS.contains(&data[i]))
}

fn check_colors(args: &[u8]) -> bool {
    let [n, data @ ..] = args else { return false };
    (1..=3).contains(n) && data.len() == usize::from(*n) * 4 && data.iter().step_by(4).all(|zone| *zone < 3)
}

/// Whether a write's arguments pass its check; `None` for a command that isn't a write.
fn check_write(cmd: u8, a: &[u8]) -> Option<bool> {
    Some(match cmd {
        0x61 => check_colors(a),
        0x62 => a.is_empty(),
        0x63 => a.len() == 8 && a[0] < 16 && a[1] < 16 && a[2] < 2 && a[3] == 0 && is_timer(u32_le(&a[4..])),
        0x66 => a.len() == 5 && a[0] < 2 && a[1] < 2,
        0x68 => a.len() == 1 && a[0] < 2,
        0x69 => a.len() == 4 && is_timer(u32_le(a)),
        0x6A => check_buttons(a),
        0x6B => a.len() == 1 && POLLING_HZ.iter().any(|(i, _)| *i == a[0]),
        0x6D => check_dpi(a),
        0x6E => a.len() == 1 && a[0] < 5,
        SAVE => a.len() == 1 && SAVE_BLOCKS.iter().any(|(_, b)| *b == a[0]),
        _ => return None,
    })
}

fn py_list(args: &[u8]) -> String {
    format!("[{}]", args.iter().map(u8::to_string).collect::<Vec<_>>().join(", "))
}

/// Refuses unless this exact command and these arguments are allowed.
pub fn check_allowed(cmd: u8, args: &[u8]) -> Result<(), Error> {
    let refused = |why: String| Err(Error::Message(format!("command {cmd:#04x} {why}")));
    if let Some(ok) = check_write(cmd, args) {
        return if ok { Ok(()) } else { refused(format!("doesn't accept arguments {}", py_list(args))) };
    }
    let Some((_, allowed)) = READS.iter().find(|(c, _)| *c == cmd) else {
        return refused("is not on the allowlist".to_owned());
    };
    match allowed {
        None if !args.is_empty() => refused("takes no arguments".to_owned()),
        Some(values) if args.len() != 1 || !values.contains(&args[0]) => {
            refused(format!("doesn't accept arguments {}", py_list(args)))
        }
        _ => Ok(()),
    }
}

/// Report number 0 (the interface has no report IDs), then 64 bytes, zero padded.
pub fn build_frame(cmd: u8, args: &[u8]) -> Result<[u8; 65], Error> {
    check_allowed(cmd, args)?;
    let mut frame = [0; 65];
    frame[1] = cmd;
    frame[2..2 + args.len().min(63)].copy_from_slice(&args[..args.len().min(63)]);
    Ok(frame)
}

/// Whether this is the answer to `cmd`. The dongle also pushes unasked `BC <state>` messages.
pub fn reply_matches(cmd: u8, reply: &[u8]) -> bool {
    if NO_ECHO.contains(&cmd) {
        let text = reply.iter().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b) || **b == b'.').count();
        return text > 0 && reply.get(text) == Some(&0);
    }
    reply.first() == Some(&cmd) && (cmd != 0xBC || reply.get(1).is_some_and(|s| *s <= 1))
}

/// The DPI for a sensor value, or none if the vendor's table doesn't list it.
pub fn level_to_dpi(level: u8) -> Option<u32> {
    DPI_LEVELS.iter().position(|v| *v == level).map(|i| (i as u32 + 1) * 100)
}

pub fn dpi_to_level(dpi: i64) -> Result<u8, Error> {
    let top = DPI_LEVELS.len() as i64 * 100;
    if dpi % 100 != 0 || !(100..=top).contains(&dpi) {
        return Err(Error::Message(format!("DPI must be a multiple of 100 from 100 to {top}, not {dpi}.")));
    }
    Ok(DPI_LEVELS[(dpi / 100 - 1) as usize])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub level: u8,
    pub percent: u8,
    pub charging: bool,
}

/// Bit 7 is charging; the rest is a level from 1 to 21, in 5% steps.
pub fn decode_battery(reply: &[u8]) -> Battery {
    let level = reply[1] & 0x7F;
    Battery { level, percent: (i32::from(level) - 1).clamp(0, 20) as u8 * 5, charging: reply[1] & 0x80 != 0 }
}

pub fn polling_hz(index: u8) -> Option<u32> {
    POLLING_HZ.iter().find(|(i, _)| *i == index).map(|(_, hz)| *hz)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dpi {
    pub count: u8,
    pub current: u8,
    pub levels: Vec<u8>,
}

impl Dpi {
    pub fn dpi(&self) -> Vec<Option<u32>> {
        self.levels.iter().map(|&v| level_to_dpi(v)).collect()
    }
}

pub fn decode_dpi(reply: &[u8]) -> Dpi {
    let (count, current) = (reply[1], reply[2]);
    let end = (3 + usize::from(count)).min(reply.len());
    Dpi { count, current, levels: reply[3..end].to_vec() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lighting {
    pub brightness: u8,
    pub idle_brightness: u8,
    pub smart: bool,
    pub idle_timeout_ms: u32,
}

pub fn decode_lighting(reply: &[u8]) -> Lighting {
    Lighting {
        brightness: reply[1],
        idle_brightness: reply[2],
        smart: reply[3] != 0,
        idle_timeout_ms: u32_le(&reply[5..9]),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reactive {
    pub enabled: bool,
    pub random: bool,
    pub color: [u8; 3],
}

pub fn decode_reactive(reply: &[u8]) -> Reactive {
    Reactive { enabled: reply[1] != 0, random: reply[2] != 0, color: [reply[3], reply[4], reply[5]] }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// HID usage -> key name, for what a button types.
pub fn key_name(usage: u8) -> Option<String> {
    const PUNCTUATION: [&str; 17] =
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
    Some(match usage {
        0x04..=0x1D => char::from(b'a' + usage - 0x04).to_string(),
        0x1E..=0x27 => ((usage - 0x1E + 1) % 10).to_string(),
        0x28..=0x38 => PUNCTUATION[usize::from(usage - 0x28)].to_owned(),
        0x39 => "capslock".to_owned(),
        0x3A..=0x45 => format!("f{}", usage - 0x3A + 1),
        0x46..=0x52 => NAVIGATION[usize::from(usage - 0x46)].to_owned(),
        0x68..=0x73 => format!("f{}", usage - 0x68 + 13),
        0xE0..=0xE7 => MODIFIERS[usize::from(usage - 0xE0)].to_owned(),
        _ => return None,
    })
}

fn key_usage(name: &str) -> Option<u8> {
    (0..=255).find(|&u| key_name(u).as_deref() == Some(name))
}

const KEY_ALIASES: [(&str, &str); 9] = [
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
pub const MEDIA: [(u8, &str); 7] = [
    (0xB5, "next"),
    (0xB6, "previous"),
    (0xB7, "stop"),
    (0xCD, "play-pause"),
    (0xE2, "mute"),
    (0xE9, "volume-up"),
    (0xEA, "volume-down"),
];
const SIMPLE_ACTIONS: [(&str, u8); 6] = [
    ("none", 0x00),
    ("dpi", 0x30),
    ("scroll-up", 0x31),
    ("scroll-down", 0x32),
    ("tilt-left", 0x33),
    ("tilt-right", 0x34),
];

/// What each record does out of the box, from the firmware's restore-defaults code.
pub fn defaults() -> Vec<[u8; 5]> {
    let mut out: Vec<[u8; 5]> = [0x01, 0x02, 0x03, 0x33, 0x34, 0x30].iter().map(|&b| [b, 0, 0, 0, 0]).collect();
    out.extend(
        [0x20, 0x23, 0x26, 0x2E, 0x1F, 0x22, 0x25, 0x2D, 0x1E, 0x21, 0x24, 0x27].iter().map(|&k| [0x51, k, 0, 0, 0]),
    );
    out.extend([[0x31, 0, 0, 0, 0], [0x32, 0, 0, 0, 0]]);
    out
}

/// In record order, from the vendor's button list for this mouse.
pub const RECORD_NAMES: [&str; 20] = [
    "left",
    "right",
    "middle",
    "tilt left",
    "tilt right",
    "dpi",
    "side 3",
    "side 6",
    "side 9",
    "side 12",
    "side 2",
    "side 5",
    "side 8",
    "side 11",
    "side 1",
    "side 4",
    "side 7",
    "side 10",
    "wheel up",
    "wheel down",
];

/// Finds a button by name: `side 12`, `side-12`, `s12`, `tilt left`, `dpi`, `left`.
pub fn record_index(name: &str) -> Result<usize, Error> {
    let lower = name.trim().to_lowercase();
    let mut wanted = String::new();
    for c in lower.chars() {
        let space = c.is_whitespace() || c == '_' || c == '-';
        if !(space && wanted.ends_with(' ')) {
            wanted.push(if space { ' ' } else { c });
        }
    }
    let side =
        wanted.strip_prefix('s').map(|r| r.strip_prefix("ide").unwrap_or(r)).map(|r| r.strip_prefix(' ').unwrap_or(r));
    if let Some(digits) = side.filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
        wanted = format!("side {}", digits.trim_start_matches('0').parse::<u64>().unwrap_or(0));
    }
    RECORD_NAMES.iter().position(|n| *n == wanted).ok_or_else(|| {
        Error::Message(format!("No button called {}. Buttons: {}.", py_repr(name), RECORD_NAMES.join(", ")))
    })
}

/// A record as the text [`parse_action`] takes, so what's printed can be typed back in.
pub fn describe_action(record: &[u8]) -> String {
    let kind = record[0];
    match kind {
        0x01..=0x08 => format!("mouse{kind}"),
        0x51 => {
            let keys: Vec<String> = record[1..]
                .iter()
                .filter(|k| **k != 0)
                .map(|&k| key_name(k).unwrap_or_else(|| format!("{k:#04x}")))
                .collect();
            if keys.is_empty() { "none".to_owned() } else { keys.join("+") }
        }
        0x61 => {
            let code = record[1];
            let name =
                MEDIA.iter().find(|(c, _)| *c == code).map_or_else(|| format!("{code:#04x}"), |(_, n)| (*n).to_owned());
            format!("media:{name}")
        }
        _ => SIMPLE_ACTIONS.iter().find(|(_, c)| *c == kind).map_or_else(
            || format!("unknown {}", record.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")),
            |(n, _)| (*n).to_owned(),
        ),
    }
}

/// Splits keys on `+`, except a `+` at the very end, which is the key itself.
fn split_keys(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == '+' && i + 1 < text.len() {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Turns `alt+tab`, `mouse4`, `dpi`, `scroll-up`, `media:mute` or `none` into a 5-byte record.
pub fn parse_action(text: &str) -> Result<[u8; 5], Error> {
    let lower = text.trim().to_lowercase();
    let t = if lower == "nothing" { "none" } else { lower.as_str() };
    if let Some((_, code)) = SIMPLE_ACTIONS.iter().find(|(n, _)| *n == t) {
        return Ok([*code, 0, 0, 0, 0]);
    }
    if let Some(n) = t.strip_prefix("mouse").map(|r| r.strip_prefix(' ').unwrap_or(r)) {
        if let [digit @ b'1'..=b'8'] = n.as_bytes() {
            return Ok([digit - b'0', 0, 0, 0, 0]);
        }
    }
    if let Some(name) = t.strip_prefix("media:") {
        let Some((code, _)) = MEDIA.iter().find(|(_, n)| *n == name) else {
            let names: Vec<&str> = MEDIA.iter().map(|(_, n)| *n).collect();
            return Err(Error::Message(format!(
                "Unknown media action {}. Choose from: {}.",
                py_repr(name),
                names.join(", ")
            )));
        };
        return Ok([0x61, *code, 0, 0, 0]);
    }
    let t = t.strip_prefix("keys:").unwrap_or(t);
    let names: Vec<&str> = split_keys(t)
        .into_iter()
        .map(str::trim)
        .map(|n| KEY_ALIASES.iter().find(|(a, _)| *a == n).map_or(n, |(_, k)| k))
        .collect();
    if !(1..=4).contains(&names.len()) {
        return Err(Error::Message("A button can send up to 4 keys at once.".to_owned()));
    }
    let unknown: Vec<&str> = names.iter().copied().filter(|n| key_usage(n).is_none()).collect();
    if !unknown.is_empty() {
        return Err(Error::Message(format!("Unknown key or action: {}.", unknown.join(", "))));
    }
    let mut record = [0x51, 0, 0, 0, 0];
    for (slot, name) in record[1..].iter_mut().zip(&names) {
        *slot = key_usage(name).expect("checked above");
    }
    Ok(record)
}

pub fn parse_color(text: &str) -> Result<[u8; 3], Error> {
    let value = text.trim().trim_start_matches('#');
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Message(format!("Colours look like ff5a00, not {}.", py_repr(text))));
    }
    Ok(std::array::from_fn(|i| u8::from_str_radix(&value[2 * i..2 * i + 2], 16).expect("checked above")))
}

/// `%g`, as Python formats a float with it: six significant digits, no trailing zeros.
pub fn py_g(x: f64) -> String {
    if x == 0.0 {
        return "0".to_owned();
    }
    let exponent = x.abs().log10().floor() as i32;
    let rounded = format!("{x:.5e}");
    let exponent = rounded.split('e').nth(1).and_then(|e| e.parse::<i32>().ok()).unwrap_or(exponent);
    if !(-4..6).contains(&exponent) {
        let (mantissa, _) = rounded.split_once('e').unwrap_or((&rounded, ""));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs());
    }
    let decimals = (5 - exponent).max(0) as usize;
    let fixed = format!("{x:.decimals$}");
    if fixed.contains('.') { fixed.trim_end_matches('0').trim_end_matches('.').to_owned() } else { fixed }
}

#[cfg(test)]
mod tests {
    use super::{
        READS, WRITES, build_frame, check_allowed, describe_action, parse_action, parse_color, py_g, record_index,
        reply_matches,
    };

    #[test]
    fn only_listed_commands_pass() {
        for cmd in 0..=255u8 {
            let listed = READS.iter().any(|(c, _)| *c == cmd) || WRITES.contains(&cmd);
            if !listed {
                assert!(check_allowed(cmd, &[]).is_err(), "{cmd:#04x}");
            }
        }
        assert!(check_allowed(0x91, &[]).is_err());
        assert!(check_allowed(0xD1, &[0]).is_err());
        assert_eq!(build_frame(0x90, &[1]).unwrap()[..3], [0, 0x90, 1]);
        assert!(check_allowed(0x6D, &[2, 0, 1, 9, 0, 0, 0]).is_err());
        assert!(check_allowed(0x69, &[1, 0, 0, 0]).is_err());
    }

    #[test]
    fn replies() {
        assert!(reply_matches(0xD0, b"1.2.4\0rest"));
        assert!(!reply_matches(0xD0, b"\0"));
        assert!(reply_matches(0xBC, &[0xBC, 1]));
        assert!(!reply_matches(0xBC, &[0xBC, 7]));
    }

    #[test]
    fn actions_and_buttons() {
        assert_eq!(parse_action("Alt+Tab").unwrap(), [0x51, 0xE2, 0x2B, 0, 0]);
        assert!(parse_action("ctrl++").is_err(), "+ is no key");
        assert_eq!(parse_action("mouse 4").unwrap(), [4, 0, 0, 0, 0]);
        assert_eq!(describe_action(&[0x51, 0xE2, 0x2B, 0, 0]), "alt+tab");
        assert_eq!(describe_action(&[0x99, 1, 2, 3, 4]), "unknown 99 01 02 03 04");
        assert_eq!(record_index("Side-12").unwrap(), 9);
        assert_eq!(record_index("s3").unwrap(), 6);
        assert!(record_index("side 13").is_err());
        assert_eq!(parse_color("#FF5A00").unwrap(), [255, 90, 0]);
        assert_eq!(py_g(2.5), "2.5");
        assert_eq!(py_g(5.0), "5");
        assert_eq!(py_g(12.345), "12.345");
        assert_eq!(py_g(71582.788), "71582.8");
    }
}
