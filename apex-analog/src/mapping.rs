use crate::Error;
use crate::codes::keycode;
use crate::config::value_repr;
use crate::holder::lock;
use crate::keys::key_name;
use crate::vdev::{AXIS_LIMIT, BUTTONS, DPAD, MOUSE_BUTTONS, PEDALS, STICKS, SharedKeys, TRIGGERS};
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;
use steelmc_common::py_repr;
use steelmc_keymap::{Keymap, Press};

pub const PRESETS: [(&str, &str); 6] = [
    ("drive", "W=rt S=lt A=lx- D=lx+"),
    ("stick", "W=ly- S=ly+ A=lx- D=lx+"),
    ("mouse", "I=mouse-y- K=mouse-y+ J=mouse-x- L=mouse-x+ U=wheel+ O=wheel- H=mouse-left ;=mouse-right"),
    ("drive2", "W=rt S=lt A=lx- D=lx+ I=p2:rt K=p2:lt J=p2:lx- L=p2:lx+"),
    ("stick2", "W=ly- S=ly+ A=lx- D=lx+ I=p2:ly- K=p2:ly+ J=p2:lx- L=p2:lx+"),
    ("manual", "W=rt S=lt A=lx- D=lx+ LSHIFT=clutch SPACE=handbrake"),
];
const RUN_TARGETS: [(&str, &str); 4] = [
    ("volume+", "wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 2%+"),
    ("volume-", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 2%-"),
    ("brightness+", "brightnessctl -q set +2%"),
    ("brightness-", "brightnessctl -q set 2%-"),
];
pub const HYSTERESIS_MM: f64 = 0.15;
/// Hold the SteelSeries key and press another. The keyboard stops that key typing by itself.
pub const SHORTCUT_HOLD: &str = "SS";
pub const SHORTCUT_DOWN: f64 = 0.5;
/// A rule on SS itself fires on a quick tap with nothing else pressed, so holding it still works for combos.
pub const SS_TAP_SECONDS: f64 = 0.35;
/// The keyboard's own combos, lit red while SS is held.
pub const SHORTCUT_TAKEN: [&str; 5] = ["Q", "I", "O", "T", "LGUI"];

pub fn preset(name: &str) -> Option<&'static str> {
    PRESETS.iter().find(|(n, _)| *n == name).map(|(_, rules)| *rules)
}

pub fn expand_maps(items: &[String]) -> Vec<String> {
    items
        .iter()
        .flat_map(|i| preset(i).map_or_else(|| vec![i.clone()], |rules| rules.split(' ').map(str::to_owned).collect()))
        .collect()
}

/// Depth turned into on and off at a set point. With `rapid` it also re-triggers on direction changes anywhere in the
/// travel.
#[derive(Clone, Debug)]
pub struct Digital {
    at: f64,
    rapid: f64,
    pub down: bool,
    peak: f64,
    trough: f64,
}

impl Digital {
    pub fn new(at: f64, rapid: f64) -> Digital {
        Digital { at, rapid, down: false, peak: 0.0, trough: 0.0 }
    }

    pub fn update(&mut self, mm: f64) -> bool {
        if self.down {
            self.peak = self.peak.max(mm);
            if mm < self.at - HYSTERESIS_MM || (self.rapid != 0.0 && mm <= self.peak - self.rapid) {
                (self.down, self.trough) = (false, mm);
            }
        } else {
            self.trough = self.trough.min(mm);
            if mm >= self.at && (self.rapid == 0.0 || mm >= self.trough + self.rapid) {
                (self.down, self.peak) = (true, mm);
            }
        }
        self.down
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Macro(String),
    Key(u16),
    Tap(u16),
    Run(String),
    Pedal(String),
    /// An axis, whole (sign 0) or the top (+1) or bottom (-1) half of one two keys share.
    Axis(u32, i8),
    MouseButton(String),
    Button(String),
    Trigger(String),
    Stick(String, i8),
    MouseAxis(String, i8),
}

#[derive(Clone, Debug)]
pub struct Mapping {
    pub text: String,
    pub key: &'static str,
    pub chord: Option<&'static str>,
    pub ready: bool,
    pub player: u8,
    pub target: Target,
    pub digital: Option<Digital>,
    pub owed: f64,
    pub active: bool,
    pub ss_tap: bool,
}

fn unknown_output(target: &str, text: &str) -> Error {
    let buttons: Vec<&str> = BUTTONS.iter().map(|(n, _)| *n).collect();
    let pedals: Vec<&str> = PEDALS.iter().map(|(n, _)| *n).collect();
    Error::Invalid(format!(
        "unknown output {} in {}. Sticks: lx- lx+ ly- ly+ rx- rx+ ry- ry+. Triggers: lt rt. Buttons: {} dpad-up \
         dpad-down dpad-left dpad-right. Add p2: for a second controller. Pedals: {}. Any number of plain axes, eight to a \
         device: axis:1 to axis:{AXIS_LIMIT}, or axis:1+ and axis:1- for two keys sharing one, resting in the middle. \
         Mouse: mouse-x- mouse-x+ mouse-y- mouse-y+ wheel- wheel+ hwheel- hwheel+ mouse-left mouse-right mouse-middle. \
         Keystroke: key:F13. Repeating keystroke: tap:RIGHT. Desktop: volume+ volume- brightness+ brightness-. Command: \
         run:your-command. Macro: macro:NAME",
        py_repr(target),
        py_repr(text),
        buttons.join(" "),
        pedals.join(" ")
    ))
}

fn parse_axis(rest: &str) -> Option<(u32, i8)> {
    let digits = rest.trim_end_matches(['+', '-']);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || rest.len() - digits.len() > 1 {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    if !(1..=AXIS_LIMIT).contains(&number) {
        return None;
    }
    Some((
        number,
        if rest.ends_with('+') {
            1
        } else if rest.ends_with('-') {
            -1
        } else {
            0
        },
    ))
}

fn parse_target(target: &str, text: &str) -> Result<Target, Error> {
    let stripped = |prefix: &str| target.strip_prefix(prefix).filter(|r| !r.is_empty());
    let under = target.replace('-', "_");
    let (body, last) = target.char_indices().last().map_or(("", ""), |(i, _)| target.split_at(i));
    let sign = if last == "+" { 1 } else { -1 };
    Ok(if let Some(name) = stripped("macro:") {
        Target::Macro(name.to_owned())
    } else if let Some(name) = target.strip_prefix("key:") {
        Target::Key(keycode(name)?)
    } else if let Some(name) = target.strip_prefix("tap:") {
        Target::Tap(keycode(name)?)
    } else if let Some(command) = stripped("run:") {
        Target::Run(command.to_owned())
    } else if let Some((_, command)) = RUN_TARGETS.iter().find(|(n, _)| *n == target) {
        Target::Run((*command).to_owned())
    } else if PEDALS.iter().any(|(n, _)| *n == target) {
        Target::Pedal(target.to_owned())
    } else if let Some((number, sign)) = target.strip_prefix("axis:").and_then(parse_axis) {
        Target::Axis(number, sign)
    } else if let Some(name) = target.strip_prefix("mouse-").filter(|n| MOUSE_BUTTONS.iter().any(|(b, _)| b == n)) {
        Target::MouseButton(name.to_owned())
    } else if BUTTONS.iter().any(|(n, _)| *n == under) || DPAD.iter().any(|(n, _)| *n == under) {
        Target::Button(under)
    } else if TRIGGERS.iter().any(|(n, _)| *n == target) {
        Target::Trigger(target.to_owned())
    } else if (last == "+" || last == "-") && STICKS.iter().any(|(n, _)| *n == body) {
        Target::Stick(body.to_owned(), sign)
    } else if (last == "+" || last == "-") && ["mouse-x", "mouse-y", "wheel", "hwheel"].contains(&body) {
        Target::MouseAxis(body.trim_start_matches("mouse-").to_owned(), sign)
    } else {
        return Err(unknown_output(target, text));
    })
}

impl Mapping {
    pub fn parse(text: &str, rapid: f64) -> Result<Mapping, Error> {
        let whole = text.to_owned();
        let chord =
            (text.len() > 3 && text.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("SS+"))).then_some(SHORTCUT_HOLD);
        let text = if chord.is_some() { &text[3..] } else { text };
        let mut chars = text.chars();
        let first = chars
            .next()
            .ok_or_else(|| Error::Invalid(format!("{} should look like W=rt or J=key:F13@2.0", py_repr(text))))?;
        let (source, target) = chars
            .as_str()
            .split_once('=')
            .filter(|(_, t)| !t.is_empty())
            .ok_or_else(|| Error::Invalid(format!("{} should look like W=rt or J=key:F13@2.0", py_repr(text))))?;
        let key = key_name(&format!("{first}{source}"))?;
        if chord.is_some() && (SHORTCUT_TAKEN.contains(&key) || key == SHORTCUT_HOLD) {
            return Err(Error::Invalid(format!(
                "SS+{key} belongs to the keyboard. Hold SS to see the keys it uses, lit red."
            )));
        }
        let (player, target) = target.strip_prefix("p2:").map_or((1, target), |t| (2, t));
        let (target, at) = match target.rsplit_once('@').filter(|_| !target.starts_with("run:")) {
            Some((t, at)) => (
                t,
                at.trim()
                    .parse::<f64>()
                    .map_err(|_| Error::Invalid(format!("could not convert string to float: {}", py_repr(at))))?,
            ),
            None => (target, 1.0),
        };
        let parsed = parse_target(target, text)?;
        if player == 2 && !matches!(parsed, Target::Stick(..) | Target::Trigger(_) | Target::Button(_)) {
            return Err(Error::Invalid(format!("{}: p2: only applies to controller outputs", py_repr(text))));
        }
        let ss_tap = key == SHORTCUT_HOLD && chord.is_none();
        if ss_tap && !matches!(parsed, Target::Key(_) | Target::Macro(_) | Target::Run(_)) {
            return Err(Error::Invalid(format!(
                "{}: a tap of the SteelSeries key can send a keystroke, a macro or a command, not {target}",
                py_repr(text)
            )));
        }
        let on_off = matches!(parsed, Target::Key(_) | Target::MouseButton(_) | Target::Button(_) | Target::Macro(_))
            || (chord.is_some() && matches!(parsed, Target::Run(_)));
        Ok(Mapping {
            text: whole,
            key,
            chord,
            ready: true,
            player,
            target: parsed,
            digital: on_off.then(|| Digital::new(at, rapid)),
            owed: 0.0,
            active: false,
            ss_tap,
        })
    }
}

/// Between keystrokes, so apps see each one.
const MACRO_GAP_MS: f64 = 8.0;
const TEXT_SHIFTED: [(char, char); 21] = [
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
    ('_', '-'),
    ('+', '='),
    ('{', '['),
    ('}', ']'),
    ('|', '\\'),
    (':', ';'),
    ('"', '\''),
    ('~', '`'),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
];

pub type MacroEvent = (u16, i32, WaitMsBefore);
type WaitMsBefore = f64;

fn us_press(character: char) -> Result<Press, Error> {
    let mapped = TEXT_SHIFTED.iter().find(|(c, _)| *c == character).map(|(_, base)| *base);
    let code = keycode(&mapped.unwrap_or(character).to_string())?;
    Ok(Press { code, shift: character.is_uppercase() || mapped.is_some(), altgr: false })
}

fn presses(character: char, layout: Option<&Keymap>) -> Result<Vec<Press>, Error> {
    let plain = |name| keycode(name).map(|code| vec![Press { code, shift: false, altgr: false }]);
    match (character, layout) {
        (' ', _) => plain("SPACE"),
        ('\n', _) => plain("ENTER"),
        ('\t', _) => plain("TAB"),
        (_, None) => us_press(character).map(|press| vec![press]),
        (_, Some(map)) => map.presses(character).ok_or_else(|| {
            Error::Invalid(format!(
                "{} isn't on this keyboard layout, so it can't be typed",
                py_repr(&character.to_string())
            ))
        }),
    }
}

fn text_events(text: &str, layout: Option<&Keymap>) -> Result<Vec<MacroEvent>, Error> {
    let (shift, altgr) = (keycode("LSHIFT")?, keycode("RALT")?);
    let mut events = Vec::new();
    for character in text.chars() {
        for press in presses(character, layout)? {
            let held =
                [(press.shift, shift), (press.altgr, altgr)].into_iter().filter_map(|(on, code)| on.then_some(code));
            let keys: Vec<u16> = held.chain([press.code]).collect();
            events.extend(keys.iter().map(|&code| (code, 1, MACRO_GAP_MS)));
            events.extend(keys.iter().rev().map(|&code| (code, 0, MACRO_GAP_MS)));
        }
    }
    Ok(events)
}

pub fn compile_macro(steps: &[Value], layout: Option<&Keymap>) -> Result<Vec<MacroEvent>, Error> {
    let mut events: Vec<MacroEvent> = Vec::new();
    let mut wait = 0.0;
    for step in steps {
        let mut new: Vec<MacroEvent> = match step {
            Value::Number(n) => {
                wait += n.as_f64().unwrap_or(0.0);
                continue;
            }
            Value::String(combo) => {
                let codes = combo.split('+').map(keycode).collect::<Result<Vec<u16>, Error>>()?;
                codes
                    .iter()
                    .map(|&c| (c, 1, MACRO_GAP_MS))
                    .chain(codes.iter().rev().map(|&c| (c, 0, MACRO_GAP_MS)))
                    .collect()
            }
            Value::Object(map) if map.contains_key("text") => text_events(map["text"].as_str().unwrap_or(""), layout)?,
            Value::Object(map) if map.contains_key("events") => map["events"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| {
                    let n = |i: usize| e[i].as_f64().unwrap_or(0.0);
                    (n(0) as u16, n(1) as i32, n(2).trunc())
                })
                .collect(),
            other => return Err(Error::Invalid(format!("unknown macro step {}", value_repr(other)))),
        };
        if !new.is_empty() && wait != 0.0 {
            new[0].2 += wait;
            wait = 0.0;
        }
        events.extend(new);
    }
    Ok(events)
}

/// Plays a macro's key events in order, then lets go of any key it left down. Stops early, during a wait, if asked.
pub fn play_macro(output: &SharedKeys, events: &[MacroEvent], sleep: fn(Duration), stopped: &mut dyn FnMut() -> bool) {
    let mut pressed = BTreeSet::new();
    'events: for &(code, value, delay) in events {
        let mut left = delay.max(0.0) / 1000.0;
        while left > 0.0 {
            if stopped() {
                break 'events;
            }
            let step = left.min(0.1);
            sleep(Duration::from_secs_f64(step));
            left -= step;
        }
        lock(output).send(code, value);
        if value == 0 {
            pressed.remove(&code);
        } else {
            pressed.insert(code);
        }
    }
    for code in pressed {
        lock(output).send(code, 0); // nothing may stay held
    }
}

#[cfg(test)]
mod tests {
    use super::{Digital, Mapping, Target, compile_macro, play_macro};
    use crate::vdev::{VirtualDevice, VirtualKeys};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use steelmc_keymap::Keymap;

    #[test]
    fn rules() {
        let m = Mapping::parse("W=rt", 0.0).unwrap();
        assert_eq!((m.key, &m.target), ("W", &Target::Trigger("rt".to_owned())));
        let m = Mapping::parse("SS+J=volume+", 0.0).unwrap();
        assert_eq!((m.chord, m.digital.is_some()), (Some("SS"), true));
        assert_eq!(Mapping::parse("==key:F13@2.0", 0.0).unwrap().key, "=");
        assert_eq!(Mapping::parse("J=axis:3-", 0.0).unwrap().target, Target::Axis(3, -1));
        assert!(Mapping::parse("J=axis:65", 0.0).is_err());
        assert!(Mapping::parse("SS+Q=esc", 0.0).is_err());
        assert!(Mapping::parse("J=p2:mouse-left", 0.0).is_err());
        assert!(Mapping::parse("SS=lx-", 0.0).is_err());
    }

    #[test]
    fn digital_with_rapid() {
        let mut d = Digital::new(1.0, 0.3);
        assert!(!d.update(0.5));
        assert!(d.update(1.2));
        assert!(d.update(2.0));
        assert!(!d.update(1.6));
        assert!(d.update(1.95));
    }

    struct Keys(Arc<Mutex<Vec<(u16, i32)>>>);

    impl VirtualDevice for Keys {
        fn emit(&mut self, kind: u16, code: u16, value: i32) {
            if kind == 1 {
                self.0.lock().unwrap().push((code, value));
            }
        }
        fn path(&self) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_stopped_macro_lets_go() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let keys = Arc::new(Mutex::new(VirtualKeys::on(Box::new(Keys(Arc::clone(&sent))))));
        let events = compile_macro(&[json!("LCTRL+C"), json!(5000), json!("A")], None).unwrap();
        let mut asked = 0;
        play_macro(&keys, &events, |_| {}, &mut || {
            asked += 1;
            asked > 2 // during the wait before the third key event
        });
        assert_eq!(*sent.lock().unwrap(), [(29, 1), (46, 1), (29, 0), (46, 0)], "nothing stays held");
    }

    #[test]
    fn macros() {
        let events = compile_macro(&[json!(100), json!("LCTRL+C"), json!({"text": "Hi!"})], None).unwrap();
        assert_eq!(events[0], (29, 1, 108.0));
        assert_eq!(events.len(), 4 + (4 + 2 + 4), "a combo, then H i ! with Shift around H and !");
        assert!(compile_macro(&[json!(true)], None).is_err());
    }

    #[test]
    fn text_is_typed_as_the_layout_has_it() {
        let mut symbols = vec![0; 4 * 128];
        let mut key = |code: usize, levels: [u32; 4]| symbols[4 * (code + 8)..][..4].copy_from_slice(&levels);
        key(16, [0x71, 0x51, 0x40, 0]);
        key(21, [0x7A, 0x5A, 0, 0]);
        key(39, [0xF6, 0xD6, 0, 0]);
        key(100, [0xFE03; 4]);
        let german = Keymap::new(0, 4, symbols);
        let typed = |text: &str, layout| {
            let events = compile_macro(&[json!({ "text": text })], layout)?;
            Ok::<_, crate::Error>(events.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>())
        };
        let expected = [(21, 1), (21, 0), (42, 1), (39, 1), (39, 0), (42, 0), (100, 1), (16, 1), (16, 0), (100, 0)];
        assert_eq!(typed("z\u{d6}@", Some(&german)).unwrap(), expected);
        assert_eq!(typed(" \n", Some(&german)).unwrap(), [(57, 1), (57, 0), (28, 1), (28, 0)]);
        assert_eq!(typed("z", None).unwrap(), [(44, 1), (44, 0)]);
        let refused = typed("\u{416}", Some(&german)).unwrap_err().to_string();
        assert!(refused.contains("isn't on this keyboard layout"), "{refused}");
        assert!(typed("\u{f6}", None).is_err());
    }
}
