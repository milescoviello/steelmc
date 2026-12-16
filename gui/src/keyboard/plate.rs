//! The keyboard as drawn: an ANSI plate in key widths with the numpad beside it, the names apex-analog uses for
//! keys, and the labels printed on them. Positions are Qt's integer rectangles, so picking by drag lands on the same
//! keys as it always has.

/// The firmware's actuation levels, in mm. apex-analog picks the nearest for any depth.
pub const DEPTHS: [f64; 20] =
    [0.1, 0.2, 0.4, 0.6, 0.8, 1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.4, 2.6, 2.8, 3.0, 3.2, 3.4, 3.7, 4.0];
/// The mode byte that turns on rapid trigger.
pub const RAPID_TRIGGER_MODE: i64 = 2;
/// Where the depth slider starts: 1.0 mm.
pub const DEFAULT_DEPTH: usize = 5;
/// Pixels to a key width on the page.
pub const UNIT: f64 = 46.0;

/// How apex-analog spells keys that would otherwise break its comma list or its argument parser.
const KEY_ARGS: [(&str, &str); 11] = [
    ("`", "GRAVE"),
    ("-", "MINUS"),
    ("=", "EQUALS"),
    ("[", "LBRACKET"),
    ("]", "RBRACKET"),
    ("\\", "BACKSLASH"),
    (";", "SEMICOLON"),
    ("'", "QUOTE"),
    (",", "COMMA"),
    (".", "PERIOD"),
    ("/", "SLASH"),
];

const KEY_LABELS: [(&str, &str); 35] = [
    ("BKSP", "Backspace"),
    ("TAB", "Tab"),
    ("CAPS", "Caps"),
    ("ENTER", "Enter"),
    ("LSHIFT", "Shift"),
    ("RSHIFT", "Shift"),
    ("LCTRL", "Ctrl"),
    ("RCTRL", "Ctrl"),
    ("LGUI", "Meta"),
    ("RGUI", "Meta"),
    ("LALT", "Alt"),
    ("RALT", "Alt"),
    ("SPACE", "Space"),
    ("ESC", "Esc"),
    ("PRTSC", "PrtSc"),
    ("SCRLK", "ScrLk"),
    ("PAUSE", "Pause"),
    ("INSERT", "Ins"),
    ("HOME", "Home"),
    ("PGUP", "PgUp"),
    ("DELETE", "Del"),
    ("END", "End"),
    ("PGDN", "PgDn"),
    ("UP", "Up"),
    ("DOWN", "Down"),
    ("LEFT", "Left"),
    ("RIGHT", "Right"),
    ("KP_NUM", "Num"),
    ("KP_DIV", "/"),
    ("KP_MUL", "*"),
    ("KP_SUB", "-"),
    ("KP_ADD", "+"),
    ("KP_ENTER", "Enter"),
    ("KP_DOT", "."),
    ("SS", "SS"),
];

/// A key's name as apex-analog takes it on the command line.
pub fn key_arg(name: &str) -> String {
    KEY_ARGS.iter().find(|(k, _)| *k == name).map_or(name, |(_, arg)| *arg).to_owned()
}

/// A command-line name back to the key: GRAVE -> `.
pub fn arg_key(arg: &str) -> Option<&'static str> {
    KEY_ARGS.iter().find(|(_, a)| *a == arg).map(|(k, _)| *k)
}

/// What's printed on a key.
pub fn key_label(name: &str) -> String {
    if let Some(digit) = name.strip_prefix("KP").filter(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit())) {
        return digit.to_owned();
    }
    KEY_LABELS.iter().find(|(k, _)| *k == name).map_or(name, |(_, label)| *label).to_owned()
}

/// The rows of the plate, in key widths; an empty name is a gap.
fn rows() -> Vec<Vec<(&'static str, f64)>> {
    let one = |keys: &'static str| -> Vec<(&'static str, f64)> {
        keys.char_indices().map(|(i, _)| (&keys[i..=i], 1.0)).collect()
    };
    let mut number = one("`1234567890-=");
    number.extend([("BKSP", 2.0), ("", 0.25), ("INSERT", 1.0), ("HOME", 1.0), ("PGUP", 1.0)]);
    let mut top = vec![("TAB", 1.5)];
    top.extend(one("QWERTYUIOP[]"));
    top.extend([("\\", 1.5), ("", 0.25), ("DELETE", 1.0), ("END", 1.0), ("PGDN", 1.0)]);
    let mut home = vec![("CAPS", 1.75)];
    home.extend(one("ASDFGHJKL;'"));
    home.push(("ENTER", 2.25));
    let mut bottom = vec![("LSHIFT", 2.25)];
    bottom.extend(one("ZXCVBNM,./"));
    bottom.extend([("RSHIFT", 2.75), ("", 1.25), ("UP", 1.0)]);
    vec![
        vec![
            ("ESC", 1.0),
            ("", 1.0),
            ("F1", 1.0),
            ("F2", 1.0),
            ("F3", 1.0),
            ("F4", 1.0),
            ("", 0.5),
            ("F5", 1.0),
            ("F6", 1.0),
            ("F7", 1.0),
            ("F8", 1.0),
            ("", 0.5),
            ("F9", 1.0),
            ("F10", 1.0),
            ("F11", 1.0),
            ("F12", 1.0),
            ("", 0.25),
            ("PRTSC", 1.0),
            ("SCRLK", 1.0),
            ("PAUSE", 1.0),
        ],
        number,
        top,
        home,
        bottom,
        vec![
            ("LCTRL", 1.25),
            ("LGUI", 1.25),
            ("LALT", 1.25),
            ("SPACE", 6.25),
            ("RALT", 1.25),
            ("RGUI", 1.25),
            ("SS", 1.25),
            ("RCTRL", 1.25),
            ("", 0.25),
            ("LEFT", 1.0),
            ("DOWN", 1.0),
            ("RIGHT", 1.0),
        ],
    ]
}

pub const NUMPAD_X: f64 = 18.5;
/// The numpad: (name, column, row, width, height), counting from the number row.
const NUMPAD: [(&str, f64, f64, f64, f64); 17] = [
    ("KP_NUM", 0.0, 0.0, 1.0, 1.0),
    ("KP_DIV", 1.0, 0.0, 1.0, 1.0),
    ("KP_MUL", 2.0, 0.0, 1.0, 1.0),
    ("KP_SUB", 3.0, 0.0, 1.0, 1.0),
    ("KP7", 0.0, 1.0, 1.0, 1.0),
    ("KP8", 1.0, 1.0, 1.0, 1.0),
    ("KP9", 2.0, 1.0, 1.0, 1.0),
    ("KP_ADD", 3.0, 1.0, 1.0, 2.0),
    ("KP4", 0.0, 2.0, 1.0, 1.0),
    ("KP5", 1.0, 2.0, 1.0, 1.0),
    ("KP6", 2.0, 2.0, 1.0, 1.0),
    ("KP1", 0.0, 3.0, 1.0, 1.0),
    ("KP2", 1.0, 3.0, 1.0, 1.0),
    ("KP3", 2.0, 3.0, 1.0, 1.0),
    ("KP_ENTER", 3.0, 3.0, 1.0, 2.0),
    ("KP0", 0.0, 4.0, 2.0, 1.0),
    ("KP_DOT", 2.0, 4.0, 1.0, 1.0),
];
pub const PLATE_WIDTH: f64 = NUMPAD_X + 4.0;
pub const PLATE_HEIGHT: f64 = 6.25;

/// Every key as (name, x, y, width, height), in key widths. The F row sits a quarter key above the rest.
pub fn layout() -> Vec<(&'static str, f64, f64, f64, f64)> {
    let mut keys = Vec::new();
    let mut y = 0.0;
    for (index, row) in rows().into_iter().enumerate() {
        let mut x = 0.0;
        for (name, width) in row {
            if !name.is_empty() {
                keys.push((name, x, y, width, 1.0));
            }
            x += width;
        }
        y += if index == 0 { 1.25 } else { 1.0 };
    }
    keys.extend(NUMPAD.iter().map(|&(name, x, row, w, h)| (name, NUMPAD_X + x, 1.25 + row, w, h)));
    keys
}

/// A rectangle of whole pixels, with Qt's edges: it covers x to x + w - 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub fn contains(&self, (px, py): (i32, i32)) -> bool {
        (self.x..self.x + self.w).contains(&px) && (self.y..self.y + self.h).contains(&py)
    }

    pub fn intersects(&self, other: &IRect) -> bool {
        self.w > 0
            && self.h > 0
            && other.w > 0
            && other.h > 0
            && self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    pub fn center(&self) -> (i32, i32) {
        ((2 * self.x + self.w - 1) / 2, (2 * self.y + self.h - 1) / 2)
    }

    /// The rectangle between two corners, whichever way round.
    pub fn between((ax, ay): (i32, i32), (bx, by): (i32, i32)) -> IRect {
        IRect { x: ax.min(bx), y: ay.min(by), w: (ax - bx).abs() + 1, h: (ay - by).abs() + 1 }
    }
}

/// A key's place on the page, `unit` pixels to a key width, leaving a gap of 3 between keys.
pub fn area(x: f64, y: f64, w: f64, h: f64) -> IRect {
    let px = |v: f64| (v * UNIT).round_ties_even() as i32;
    IRect { x: px(x), y: px(y), w: px(w) - 3, h: px(h) - 3 }
}

/// Qt's rounding of a point scaled by a factor: halves away from zero.
pub fn qround(v: f64) -> i32 {
    v.round() as i32
}
