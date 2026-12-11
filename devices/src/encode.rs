//! Turning what someone typed into the bytes a setting sends, as its definition describes. Every value is checked here,
//! before anything goes to a device.

use crate::Error;
use steelmc_common::{Json, py_repr};

/// What was typed for a setting, or nothing: an action like a reset takes no value.
pub type Value<'a> = Option<&'a str>;

/// The value as Python's `str()` shows it: nothing is `None`.
fn text(value: Value<'_>) -> &str {
    value.unwrap_or("None")
}

/// The value as Python's `repr()` shows it, for messages.
fn repr(value: Value<'_>) -> String {
    value.map_or_else(|| "None".to_owned(), py_repr)
}

fn refused<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Refused(why.into()))
}

/// Whitespace as Python's `str.strip()` sees it.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Python's `float()` of a string: whitespace around it, underscores between digits, `inf` and `nan` allowed.
pub fn py_float(text: &str) -> Option<f64> {
    let t = strip(text);
    let chars: Vec<char> = t.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    if chars.iter().enumerate().any(|(i, &c)| c == '_' && !(digit(i.checked_sub(1)) && digit(Some(i + 1)))) {
        return None;
    }
    t.replace('_', "").parse().ok()
}

/// Python's `int(text, 0)`: decimal, or 0x, 0o or 0b, with a sign and underscores between digits. Huge numbers come
/// back clamped, which no key matches anyway.
fn py_int_any_base(t: &str) -> Option<i128> {
    let (negative, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, digits) = [("0x", 16), ("0o", 8), ("0b", 2)]
        .iter()
        .find_map(|(prefix, radix)| rest.strip_prefix(prefix).map(|d| (*radix, d.strip_prefix('_').unwrap_or(d))))
        .unwrap_or((10, rest));
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
        return None;
    }
    let clean = digits.replace('_', "");
    if !clean.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    if radix == 10 && clean.starts_with('0') && clean.chars().any(|c| c != '0') {
        return None; // 007 isn't a number to Python
    }
    let n = i128::from_str_radix(&clean, radix).unwrap_or(i128::MAX);
    Some(if negative { -n } else { n })
}

/// Python's `int(float(text))`: the number, cut toward zero. It stays a float, so huge numbers print in full.
fn number(value: Value<'_>) -> Result<f64, Error> {
    match py_float(text(value)) {
        Some(f) if f.is_finite() => Ok(f.trunc() + 0.0),
        _ => refused(format!("{} isn't a number.", repr(value))),
    }
}

/// A whole number from [`number`], as Python prints the int.
fn whole(f: f64) -> String {
    format!("{f:.0}")
}

// ---- reading a definition ------------------------------------------------------------------------------------------

fn field<'a>(spec: &'a Json, key: &str) -> &'a Json {
    spec.get(key).unwrap_or_else(|| panic!("a definition is missing {key}: {}", spec.py_repr()))
}

fn int(spec: &Json, key: &str) -> i64 {
    field(spec, key).as_i64().unwrap_or_else(|| panic!("{key} isn't a whole number in {}", spec.py_repr()))
}

/// A setting key's value, when it's there and not null (Python's `.get(key)`).
fn present<'a>(spec: &'a Json, key: &str) -> Option<&'a Json> {
    spec.get(key).filter(|v| **v != Json::Null)
}

fn byte(value: &Json) -> u8 {
    value.as_i64().and_then(|n| u8::try_from(n).ok()).unwrap_or_else(|| panic!("{} isn't a byte", value.py_repr()))
}

/// A list of bytes, or one byte.
fn bytes_of(value: &Json) -> Vec<u8> {
    value.as_list().map_or_else(|| vec![byte(value)], |items| items.iter().map(byte).collect())
}

/// A list of bytes under `key`, or none when it isn't there.
pub fn bytes(spec: &Json, key: &str) -> Vec<u8> {
    spec.get(key).map(bytes_of).unwrap_or_default()
}

fn list<'a>(spec: &'a Json, key: &str) -> &'a [Json] {
    spec.get(key).and_then(Json::as_list).unwrap_or_default()
}

fn obj<'a>(spec: &'a Json, key: &str) -> &'a [(String, Json)] {
    spec.get(key).and_then(Json::as_obj).unwrap_or_default()
}

/// A setting's `[first, last, step]`.
fn range(spec: &Json, key: &str) -> (i64, i64, i64) {
    let items: Vec<i64> = list(spec, key).iter().filter_map(Json::as_i64).collect();
    match items[..] {
        [first, last, step, ..] => (first, last, step),
        _ => panic!("{key} needs three whole numbers in {}", spec.py_repr()),
    }
}

/// Little-endian bytes of a number, as many as asked for.
fn le(value: i64, length: usize) -> Vec<u8> {
    (0..length).map(|i| ((value >> (8 * i).min(63)) & 0xFF) as u8).collect()
}

/// Python's floor division.
fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b != 0 && (a < 0) != (b < 0) { q - 1 } else { q }
}

/// The step nearest to a value inside a range, or why it's outside.
fn snap(value: f64, first: i64, last: i64, step: i64) -> Result<i64, Error> {
    if !(first as f64 <= value && value <= last as f64) {
        return refused(format!("{} is outside {first} to {last}.", whole(value)));
    }
    let value = value as i64;
    Ok(first + ((value - first) as f64 / step as f64).round_ties_even() as i64 * step)
}

/// The table entry whose key is nearest a value, the first of any tie.
fn nearest(table: &[(String, Json)], value: i64) -> &Json {
    let mut best: Option<(i64, &Json)> = None;
    for (key, entry) in table {
        let key: i64 = key.trim().parse().unwrap_or_else(|_| panic!("table key {key} isn't a whole number"));
        let distance = (key - value).abs();
        if best.is_none_or(|(d, _)| distance < d) {
            best = Some((distance, entry));
        }
    }
    best.expect("a table with entries").1
}

// ---- colours and keys ----------------------------------------------------------------------------------------------

const COLORS: [(&str, &str); 15] = [
    ("red", "ff0000"),
    ("green", "00ff00"),
    ("lime", "00ff00"),
    ("blue", "0000ff"),
    ("white", "ffffff"),
    ("black", "000000"),
    ("off", "000000"),
    ("yellow", "ffff00"),
    ("cyan", "00ffff"),
    ("aqua", "00ffff"),
    ("magenta", "ff00ff"),
    ("fuchsia", "ff00ff"),
    ("orange", "ff8000"),
    ("purple", "800080"),
    ("pink", "ff69b4"),
];

/// A colour: RRGGBB, RGB, either with a #, or a name.
pub fn parse_color(value: Value<'_>) -> Result<[u8; 3], Error> {
    let lowered = strip(text(value)).to_lowercase();
    let t = lowered.trim_start_matches('#');
    let t = COLORS.iter().find(|(name, _)| *name == t).map_or(t, |(_, hex)| hex);
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let doubled: String;
    let t = if t.len() == 3 && hex(t) {
        doubled = t.chars().flat_map(|c| [c, c]).collect();
        &doubled
    } else {
        t
    };
    if t.len() != 6 || !hex(t) {
        return refused(format!("{} isn't a colour. Use RRGGBB, like ff8000, or a name like red.", repr(value)));
    }
    let channel = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).expect("checked hex");
    Ok([channel(0), channel(2), channel(4)])
}

const LETTERS_TO_CAPS: [&str; 18] = [
    "enter",
    "escape",
    "backspace",
    "tab",
    "space",
    "minus",
    "equal",
    "leftbracket",
    "rightbracket",
    "backslash",
    "nonushash",
    "semicolon",
    "quote",
    "backtick",
    "comma",
    "dot",
    "slash",
    "capslock",
];
const PRINT_TO_UP: [&str; 13] = [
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
const MODIFIERS: [&str; 8] =
    ["leftctrl", "leftshift", "leftalt", "super", "rightctrl", "rightshift", "rightalt", "rightsuper"];
const KEYPAD: [&str; 6] = ["numlock", "kpslash", "kpasterisk", "kpminus", "kpplus", "kpenter"];
const ALIASES: [(&str, u8); 10] = [
    ("esc", 0x29),
    ("ctrl", 0xE0),
    ("shift", 0xE1),
    ("alt", 0xE2),
    ("meta", 0xE3),
    ("win", 0xE3),
    ("kp0", 0x62),
    ("kpdot", 0x63),
    ("nonusbackslash", 0x64),
    ("menu", 0x65),
];

fn after(names: &[&str], first: u8, name: &str) -> Option<u8> {
    names.iter().position(|n| *n == name).map(|i| first + i as u8)
}

/// A key a button can send, by name, as its HID usage.
pub fn key_code(name: &str) -> Option<u8> {
    let numbered = |prefix: &str| {
        name.strip_prefix(prefix)
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|n| n.to_string().len() == name.len() - prefix.len())
    };
    match name.as_bytes() {
        [c @ b'a'..=b'z'] => return Some(0x04 + (c - b'a')),
        [c @ b'1'..=b'9'] => return Some(0x1E + (c - b'1')),
        [b'0'] => return Some(0x27),
        _ => {}
    }
    if let Some(n) = numbered("f").filter(|n| (1..=24).contains(n)) {
        return Some(if n <= 12 { 0x3A + n - 1 } else { 0x68 + n - 13 });
    }
    if let Some(n) = numbered("kp").filter(|n| (1..=9).contains(n)) {
        return Some(0x59 + n - 1);
    }
    after(&LETTERS_TO_CAPS, 0x28, name)
        .or_else(|| after(&PRINT_TO_UP, 0x46, name))
        .or_else(|| after(&MODIFIERS, 0xE0, name))
        .or_else(|| after(&KEYPAD, 0x53, name))
        .or_else(|| ALIASES.iter().find(|(n, _)| *n == name).map(|(_, code)| *code))
}

/// Media actions a button can send, as consumer-page usages.
const MEDIA: [(&str, u8); 7] = [
    ("mute", 0xE2),
    ("playpause", 0xCD),
    ("next", 0xB5),
    ("previous", 0xB6),
    ("stop", 0xB7),
    ("volumeup", 0xE9),
    ("volumedown", 0xEA),
];

/// A key by name (w, f1, leftshift, kp5) or by HID usage number (0x1a or 26).
fn parse_key(name: &str) -> Result<i128, Error> {
    let t = strip(name).to_lowercase();
    if let Some(code) = key_code(&t) {
        return Ok(code.into());
    }
    py_int_any_base(&t).ok_or_else(|| {
        Error::Refused(format!(
            "{} isn't a key name. Use one like w, f1, space, leftshift, or a HID number like 0x1a.",
            py_repr(name)
        ))
    })
}

// ---- the kinds of setting ------------------------------------------------------------------------------------------

fn choice(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let key = strip(text(value)).to_lowercase();
    let choices = obj(s, "choices");
    if let Some((_, v)) = choices.iter().find(|(k, _)| k.to_lowercase() == key) {
        return Ok(bytes_of(v));
    }
    let names: Vec<&str> = choices.iter().map(|(k, _)| k.as_str()).collect();
    refused(format!("{} isn't one of: {}.", repr(value), names.join(", ")))
}

fn width(s: &Json) -> usize {
    s.get("bytes").and_then(Json::as_i64).map_or(1, |n| n as usize)
}

fn number_setting(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let (first, last, step) = range(s, "input");
    let (out_first, _, out_step) = range(s, "output");
    let matched = snap(number(value)?, first, last, step)?;
    Ok(le(out_first + floor_div(matched - first, step) * out_step, width(s)))
}

fn number_choice(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let (first, last, _) = range(s, "input");
    let v = number(value)?;
    if !(first as f64 <= v && v <= last as f64) {
        return refused(format!("{} is outside {first} to {last}.", whole(v)));
    }
    Ok(le(int_of(nearest(obj(s, "table"), v as i64)), width(s)))
}

fn int_of(value: &Json) -> i64 {
    value.as_i64().unwrap_or_else(|| panic!("{} isn't a whole number", value.py_repr()))
}

fn dpi_stages(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let typed = text(value).replace(' ', "");
    let dpis = typed.split(',').filter(|d| !d.is_empty()).map(|d| number(Some(d))).collect::<Result<Vec<f64>, _>>()?;
    if dpis.is_empty() {
        return refused("Give at least one DPI, like 800 or 400,800,1600.");
    }
    let most = int(s, "max_stages");
    if dpis.len() as i64 > most {
        return refused(format!("Up to {most} DPI stages, not {}.", dpis.len()));
    }
    let (first, last, step) = range(s, "input");
    let size = int(s, "bytes") as usize;
    let mut values = Vec::new();
    if let Some(table) = s.get("table").and_then(Json::as_obj) {
        for d in &dpis {
            if !(first as f64 <= *d && *d <= last as f64) {
                return refused(format!("{} DPI is outside {first} to {last}.", whole(*d)));
            }
            values.extend(le(int_of(nearest(table, *d as i64)), size));
        }
    } else {
        let (out_first, _, out_step) = range(s, "output");
        for d in &dpis {
            let matched = snap(*d, first, last, step)?;
            values.extend(le(out_first + floor_div(matched - first, step) * out_step, size));
        }
    }
    let count = match s.get("count") {
        None => dpis.len() as u8,
        Some(Json::Str(how)) if how == "number" => dpis.len() as u8,
        Some(_) => (0xFF_u32 >> 8_usize.saturating_sub(dpis.len())) as u8, // one bit per stage
    };
    Ok([vec![count, byte(field(s, "first_stage"))], values].concat())
}

fn reactive_color(value: Value<'_>) -> Result<Vec<u8>, Error> {
    if ["off", "none", "disable"].contains(&strip(text(value)).to_lowercase().as_str()) {
        return Ok(vec![0; 5]);
    }
    Ok([&[1, 0][..], &parse_color(value)?].concat())
}

/// One key's bytes: a colour, or one of the setting's named values (numbers match 1.5 and 1.50 alike).
fn key_value(s: &Json, typed: &str) -> Result<Vec<u8>, Error> {
    if s.get("value").and_then(Json::as_str) == Some("color") {
        return parse_color(Some(typed)).map(Vec::from);
    }
    let values = obj(s, "values");
    let find = |t: &str| values.iter().find(|(k, _)| k == t).map(|(_, v)| bytes_of(v));
    let t = strip(typed).to_lowercase();
    if let Some(found) = find(&t).or_else(|| py_float(&t).and_then(|f| find(&format!("{f:.1}")))) {
        return Ok(found);
    }
    let names: Vec<&str> = values.iter().map(|(k, _)| k.as_str()).collect();
    let shown = match names[..] {
        [first, .., last] if names.len() > 8 => format!("{first} to {last}"),
        _ => names.join(", "),
    };
    let unit = s.get("unit").filter(|u| u.truthy()).map(|u| format!(" {}", u.py_str())).unwrap_or_default();
    refused(format!("{} isn't a value here. Use {shown}{unit}.", py_repr(typed)))
}

/// One value for every key, then KEY=VALUE for any key that should differ: 1.5 or 1.5,w=0.5. Keys left out get the
/// setting's default. Sends the key count, then each key's HID usage and its value.
fn per_key(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let keys: Vec<i64> = list(s, "keys").iter().map(int_of).collect();
    let mut every = None;
    let mut apart: Vec<(i64, Vec<u8>)> = Vec::new();
    for part in text(value).split(',').map(strip).filter(|p| !p.is_empty()) {
        if let Some((name, v)) = part.split_once('=') {
            let hid = parse_key(name)?;
            let Some(&key) = keys.iter().find(|k| i128::from(**k) == hid) else {
                return refused(format!("{} isn't one of the keys this setting covers.", strip(name)));
            };
            let bytes = key_value(s, v)?;
            match apart.iter_mut().find(|(k, _)| *k == key) {
                Some(entry) => entry.1 = bytes,
                None => apart.push((key, bytes)),
            }
        } else if every.is_none() {
            every = Some(key_value(s, part)?);
        } else {
            return refused("Give one value for every key first, then KEY=VALUE for the keys that differ.");
        }
    }
    let every = match (every, present(s, "default")) {
        (Some(every), _) => every,
        (None, Some(default)) => key_value(s, &default.py_str())?,
        (None, None) => return refused("Give a value for every key first, like 1.5 or 1.5,w=0.5."),
    };
    let mut out = if s.get("count").is_none_or(Json::truthy) { vec![keys.len() as u8] } else { Vec::new() };
    out.extend(bytes(s, "after_count"));
    for key in keys {
        out.push(key as u8);
        out.extend(apart.iter().find(|(k, _)| *k == key).map_or(&every, |(_, b)| b));
    }
    Ok(out)
}

/// One colour for every zone, or one per zone in order, comma separated.
fn zones(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let count = int(s, "zones") as usize;
    let mut parts: Vec<&str> = text(value).split(',').map(strip).filter(|p| !p.is_empty()).collect();
    if let [one] = parts[..] {
        parts = vec![one; count];
    }
    if parts.len() != count {
        return refused(format!("Give one colour, or {count} colours (one per zone)."));
    }
    let per_zone = list(s, "zone_suffixes");
    let mut out = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        out.extend(parse_color(Some(part))?);
        out.extend(if per_zone.is_empty() { bytes(s, "zone_suffix") } else { bytes_of(&per_zone[i]) });
    }
    Ok(out)
}

/// NAME=ACTION,NAME=ACTION, or default. An action is another button, disable, dpi, scrollup, scrolldown, a key, or a
/// media key.
fn buttons(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let mut named: Vec<(String, &Json)> = Vec::new();
    for (name, data) in obj(s, "buttons") {
        let name = name.to_lowercase();
        match named.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 = data,
            None => named.push((name, data)),
        }
    }
    let find = |name: &str| named.iter().find(|(n, _)| n == name).map(|(_, d)| *d);
    let mut wanted: Vec<(String, String)> = Vec::new();
    let typed = strip(text(value));
    if typed.to_lowercase() != "default" {
        for part in typed.split(',') {
            let Some((name, action)) = part.split_once('=') else {
                return refused(format!("{} should look like button2=disable.", py_repr(part)));
            };
            let (name, action) = (strip(name).to_lowercase(), strip(action).to_lowercase());
            if find(&name).is_none() {
                let all: Vec<&str> = named.iter().map(|(n, _)| n.as_str()).collect();
                return refused(format!("No button called {}. Buttons: {}.", py_repr(&name), all.join(", ")));
            }
            match wanted.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 = action,
                None => wanted.push((name, action)),
            }
        }
    }
    let mut special: Vec<(&str, i64)> =
        obj(s, "special").iter().filter_map(|(k, v)| v.as_i64().map(|v| (k.as_str(), v))).collect();
    if let Some(&(_, disable)) = special.iter().find(|(k, _)| *k == "disable") {
        special.push(("disabled", disable));
    }
    let special = |action: &str| special.iter().rev().find(|(k, _)| *k == action).map(|(_, v)| *v as u8);
    let mut packet = vec![0; named.len() * int(s, "field_length") as usize];
    for (name, data) in &named {
        let default = field(data, "default").py_str().to_lowercase();
        let mut action = wanted.iter().find(|(n, _)| n == name).map_or_else(|| default.clone(), |(_, a)| a.clone());
        if action == "default" {
            action = default;
        }
        let offset = int(data, "offset") as usize;
        if let Some(target) = find(&action) {
            packet[offset] = byte(field(target, "id"));
        } else if let Some(code) = special(&action) {
            packet[offset] = code;
        } else if let (Some(code), Some(page)) =
            (MEDIA.iter().find(|(n, _)| *n == action).map(|(_, c)| *c), present(s, "media"))
        {
            packet[offset] = byte(page);
            packet[offset + 1] = code;
        } else if let (Some(code), Some(page)) = (key_code(&action), present(s, "keyboard")) {
            packet[offset] = byte(page);
            packet[offset + 1] = code;
        } else {
            return refused(format!("{} isn't something {name} can do here.", py_repr(&action)));
        }
    }
    Ok(packet)
}

/// A gradient's length in milliseconds, which can be typed with any number of digits: the low 64 bits (all a device
/// is ever sent) and the value itself, held at `u64::MAX` when it's bigger.
struct Duration {
    low: u64,
    value: u64,
}

/// A gradient's colours, each at a percentage of the way through.
type Stops = Vec<(i64, [u8; 3])>;

/// `[ms:]COLOR@PERCENT,COLOR@PERCENT...`, or one colour.
fn parse_gradient(value: Value<'_>) -> Result<(Duration, Stops), Error> {
    let mut typed = strip(text(value));
    let mut duration = Duration { low: 1000, value: 1000 };
    // Python's re.match(r"^(\d+)\s*ms\s*:\s*(.*)$"): the rest can't hold a line break, as . stops at one
    let digits = typed.bytes().take_while(u8::is_ascii_digit).count();
    let rest = (digits > 0)
        .then(|| typed[digits..].trim_start_matches(is_space).strip_prefix("ms"))
        .flatten()
        .and_then(|rest| rest.trim_start_matches(is_space).strip_prefix(':'))
        .map(|rest| rest.trim_start_matches(is_space))
        .filter(|rest| !rest.contains('\n'));
    if let Some(rest) = rest {
        duration = typed[..digits].bytes().fold(Duration { low: 0, value: 0 }, |d, b| {
            let digit = u64::from(b - b'0');
            Duration {
                low: d.low.wrapping_mul(10).wrapping_add(digit),
                value: d.value.saturating_mul(10).saturating_add(digit),
            }
        });
        typed = rest;
    }
    let mut stops: Stops = Vec::new();
    for part in typed.split(',').map(strip) {
        if let Some((color, position)) = part.rsplit_once('@') {
            let percent = number(Some(position.trim_end_matches('%')))?;
            if !(0.0..=100.0).contains(&percent) {
                return refused(format!("{}% is outside 0 to 100.", whole(percent)));
            }
            stops.push((percent as i64, parse_color(Some(color))?));
        } else {
            stops.push((if stops.is_empty() { 0 } else { 100 }, parse_color(Some(part))?));
        }
    }
    Ok((duration, stops))
}

fn gradient(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let h = field(s, "header");
    let (duration, stops) = parse_gradient(value)?;
    if stops.len() > 14 {
        return refused("Up to 14 colours.");
    }
    let mut header = vec![0; int(h, "length") as usize];
    header[int(h, "repeat") as usize] = u8::from(stops.len() == 1);
    header[int(h, "count") as usize] = stops.len() as u8;
    for offset in list(h, "led_offsets") {
        header[int_of(offset) as usize] = byte(field(s, "led"));
    }
    let at = int(h, "duration") as usize;
    for (i, b) in duration
        .low
        .to_le_bytes()
        .into_iter()
        .chain(std::iter::repeat(0))
        .take(int(h, "duration_length") as usize)
        .enumerate()
    {
        header[at + i] = b;
    }
    let mut body = stops[0].1.to_vec();
    let mut last = 0;
    for (position, color) in &stops {
        let real = (position * 255) as f64 / 100.0;
        let real = real as i64;
        if real < last {
            return refused("Colour positions have to go up.");
        }
        body.extend(color);
        body.push((real - last) as u8);
        last = real;
    }
    Ok([header, body].concat())
}

fn gradient2(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let h = field(s, "header");
    let (duration, stops) = parse_gradient(value)?;
    let most = int(h, "max_colors");
    if stops.len() as i64 > most {
        return refused(format!("Up to {most} colours."));
    }
    let shortest = (stops.len() as f64 * 33.3) as u64;
    if duration.value < shortest || duration.value > 30000 {
        return refused(format!("The duration has to be from {shortest} to 30000 ms."));
    }
    let duration = duration.value as i64;
    let mut packet = vec![byte(field(s, "led")), 0x1D, 0x01, 0x02, 0x31, 0x51, 0xFF, 0xC8, 0x00];
    let (mut last, start) = stops[0];
    let mut previous = start.map(i64::from);
    for (index, (position, color)) in stops[1..].iter().enumerate() {
        if *position <= last {
            return refused("Colour positions have to go up.");
        }
        let ms = (duration as f64 / 100.0 * (position - last) as f64) as i64;
        if ms == 0 {
            return refused("Two colours are too close together for this duration.");
        }
        last = *position;
        packet.extend([index as u8, 0]);
        for (i, channel) in color.iter().enumerate() {
            let channel = i64::from(*channel);
            packet.push((((channel - previous[i]) as f64 / ms as f64 * 16.0) as i64 & 0xFF) as u8);
            previous[i] = channel;
        }
        packet.push(0);
        packet.extend(le(ms, 2));
    }
    packet.resize(packet.len().max(int(h, "color_field_length") as usize), 0);
    for channel in start {
        packet.extend([(channel & 0x0F) << 4, channel >> 4]);
    }
    packet.extend([0xFF, 0x00]);
    packet.extend(le(1500, 2));
    packet.extend(le(650, 2));
    packet.extend([0, 0, 0, 0, 1, 0]);
    packet.extend(le(stops.len() as i64 - 1, 2));
    packet.extend(le(duration, int(h, "duration_length") as usize));
    Ok(packet)
}

/// A preset name, or one gain per band in dB, comma separated. Each byte is base + gain x per_db, as the device takes
/// it; some take each gain as a little-endian 32-bit float instead.
fn eq(s: &Json, value: Value<'_>) -> Result<Vec<u8>, Error> {
    let typed = strip(text(value)).to_lowercase();
    let presets = obj(s, "presets");
    let gains: Vec<f64> = if let Some((_, gains)) = presets.iter().find(|(name, _)| *name == typed) {
        gains.as_list().unwrap_or_default().iter().filter_map(Json::as_f64).collect()
    } else {
        let parsed: Option<Vec<f64>> =
            typed.replace(' ', "").split(',').filter(|g| !g.is_empty()).map(py_float).collect();
        let Some(parsed) = parsed else {
            let names: Vec<&str> = presets.iter().map(|(n, _)| n.as_str()).collect();
            let names = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
            return refused(format!("{} isn't a preset or a list of gains. Presets: {names}.", repr(value)));
        };
        parsed
    };
    let (low, high) = (field(s, "min"), field(s, "max"));
    let (bands, lowest, highest) =
        (int(s, "bands"), low.as_f64().unwrap_or_default(), high.as_f64().unwrap_or_default());
    if gains.len() as i64 != bands {
        return refused(format!("Give {bands} gains, one per band, from {} to {} dB.", low.py_str(), high.py_str()));
    }
    if gains.iter().any(|g| !(lowest <= *g && *g <= highest)) {
        return refused(format!("Each gain goes from {} to {} dB.", low.py_str(), high.py_str()));
    }
    if s.get("format").and_then(Json::as_str) == Some("float32") {
        return Ok(gains.iter().flat_map(|g| (*g as f32).to_le_bytes()).collect());
    }
    let (base, per_db) = (int(s, "base") as f64, int(s, "per_db") as f64);
    Ok(gains.iter().map(|g| ((base + g * per_db).trunc() as i64 & 0xFF) as u8).collect())
}

fn body(s: &Json, kind: &str, value: Value<'_>) -> Result<Vec<u8>, Error> {
    match kind {
        "choice" => choice(s, value),
        "number" => number_setting(s, value),
        "number_choice" => number_choice(s, value),
        "dpi_stages" => dpi_stages(s, value),
        "color" => parse_color(value).map(Vec::from),
        "reactive_color" => reactive_color(value),
        "action" => Ok(Vec::new()),
        "buttons" => buttons(s, value),
        "gradient" => gradient(s, value),
        "gradient2" => gradient2(s, value),
        "eq" => eq(s, value),
        "per_key" => per_key(s, value),
        "zones" => zones(s, value),
        _ => refused(format!("Setting this kind of value ({kind}) isn't supported yet.")),
    }
}

/// Pads a report to the setting's packet length, when it has one.
fn pad(spec: &Json, mut data: Vec<u8>) -> Vec<u8> {
    if let Some(length) = spec.get("packet_length").and_then(Json::as_i64).filter(|n| *n != 0) {
        data.resize(data.len().max(length as usize), 0);
    }
    data
}

/// Every report a setting sends for a value, after the report ID. Most send one; some send the same value to several
/// commands (`also`), like one brightness per zone. Refuses a bad value before anything is sent.
pub fn frames(setting: &Json, value: Value<'_>) -> Result<Vec<Vec<u8>>, Error> {
    let kind = field(setting, "type").py_str();
    if kind == "color_split" {
        // one colour, each channel to a command of its own: red, then green, then blue
        let color = parse_color(value)?;
        return Ok(list(setting, "commands")
            .iter()
            .zip(color)
            .map(|(command, channel)| {
                pad(setting, [bytes_of(command), vec![channel], bytes(setting, "suffix")].concat())
            })
            .collect());
    }
    let body = [body(setting, &kind, value)?, bytes(setting, "suffix")].concat();
    let commands = std::iter::once(field(setting, "command")).chain(list(setting, "also"));
    let length = setting.get("packet_length").and_then(Json::as_i64).filter(|n| *n != 0);
    commands
        .map(|command| {
            let data = [bytes_of(command), body.clone()].concat();
            match length {
                Some(length) if data.len() as i64 > length => {
                    refused(format!("That makes {} bytes, more than the {length} this setting can send.", data.len()))
                }
                _ => Ok(pad(setting, data)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{frames, key_code, parse_color, py_float, py_int_any_base};
    use crate::Error;
    use crate::definitions::Definitions;
    use steelmc_common::Json;

    #[test]
    fn numbers_read_like_python() {
        assert_eq!(py_float(" 1_000.5 "), Some(1000.5));
        assert_eq!(py_float("1__0"), None);
        assert_eq!(py_float("_1"), None);
        assert!(py_float("-inf").is_some_and(f64::is_infinite));
        assert_eq!(py_int_any_base("0x1a"), Some(26));
        assert_eq!(py_int_any_base("0x_1a"), Some(26));
        assert_eq!(py_int_any_base("-26"), Some(-26));
        assert_eq!(py_int_any_base("000"), Some(0));
        assert_eq!(py_int_any_base("007"), None);
        assert_eq!(py_int_any_base("0x"), None);
    }

    #[test]
    fn keys_by_name() {
        let named = [("a", 0x04), ("z", 0x1D), ("1", 0x1E), ("0", 0x27), ("f1", 0x3A), ("f12", 0x45), ("f13", 0x68)];
        for (name, code) in named.into_iter().chain([("f24", 0x73), ("kp1", 0x59), ("kp9", 0x61), ("kp0", 0x62)]) {
            assert_eq!(key_code(name), Some(code), "{name}");
        }
        for (name, code) in [("enter", 0x28), ("capslock", 0x39), ("up", 0x52), ("rightsuper", 0xE7), ("kpenter", 0x58)]
        {
            assert_eq!(key_code(name), Some(code), "{name}");
        }
        for name in ["f0", "f25", "f01", "kp10", "kp", "aa", ""] {
            assert_eq!(key_code(name), None, "{name}");
        }
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color(Some(" #F80 ")), Ok([0xFF, 0x88, 0x00]));
        assert_eq!(parse_color(Some("pink")), Ok([0xFF, 0x69, 0xB4]));
        assert!(matches!(parse_color(None), Err(Error::Refused(m)) if m.starts_with("None isn't")));
    }

    /// Every setting's own default must encode, and every byte a definition holds must be one: what Python would
    /// otherwise only find out on the way to a device.
    #[test]
    fn every_default_encodes() {
        let definitions = Definitions::load();
        for (pid, covered) in definitions.all() {
            for (name, setting) in covered.family.get("settings").and_then(Json::as_obj).unwrap() {
                let kind = setting.get("type").and_then(Json::as_str).unwrap();
                let default = setting.get("default").and_then(|d| (*d != Json::Null).then(|| d.py_str()));
                if kind.starts_with("unsupported") || (default.is_none() && kind != "action") {
                    continue;
                }
                let sent = frames(setting, default.as_deref()).unwrap_or_else(|e| panic!("{pid} {name}: {e}"));
                assert!(!sent.is_empty(), "{pid} {name}");
            }
        }
    }
}
