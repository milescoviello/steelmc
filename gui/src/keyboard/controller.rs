//! Keys as a game controller: what each key can be (a stick direction, a trigger, a button, or an axis of its own),
//! and the setup kept on this computer, as apex-analog map takes it.

use super::plate::{arg_key, key_arg};
use serde_json::{Map, Value, json};
use steelmc_common::py_g;

/// What a key can do: label, apex-analog map output, short label for the keycap. Sticks and triggers follow how far
/// the key is pressed; buttons press at the key's actuation point.
pub const OUTPUTS: [(&str, &str, &str); 25] = [
    ("Left stick up", "ly-", "LS\u{2191}"),
    ("Left stick down", "ly+", "LS\u{2193}"),
    ("Left stick left", "lx-", "LS\u{2190}"),
    ("Left stick right", "lx+", "LS\u{2192}"),
    ("Right stick up", "ry-", "RS\u{2191}"),
    ("Right stick down", "ry+", "RS\u{2193}"),
    ("Right stick left", "rx-", "RS\u{2190}"),
    ("Right stick right", "rx+", "RS\u{2192}"),
    ("Left trigger", "lt", "LT"),
    ("Right trigger", "rt", "RT"),
    ("A", "a", "A"),
    ("B", "b", "B"),
    ("X", "x", "X"),
    ("Y", "y", "Y"),
    ("Left bumper", "lb", "LB"),
    ("Right bumper", "rb", "RB"),
    ("Left stick click", "ls", "L3"),
    ("Right stick click", "rs", "R3"),
    ("Start", "start", "Start"),
    ("Back", "back", "Back"),
    ("Guide", "guide", "Home"),
    ("D-pad up", "dpad-up", "D\u{2191}"),
    ("D-pad down", "dpad-down", "D\u{2193}"),
    ("D-pad left", "dpad-left", "D\u{2190}"),
    ("D-pad right", "dpad-right", "D\u{2192}"),
];
/// apex-analog's plain axes: axis:1 to axis:64, eight to a virtual device.
pub const AXIS_LIMIT: u32 = 64;

/// The setup before anything is kept: no keys, no toggle, and the response curve apex-analog starts with.
pub fn defaults() -> Value {
    json!({"keys": {}, "toggle": null, "toggle_on": "00ff00", "toggle_off": "ff0000", "deadzone": 0.3, "full": 3.5,
           "curve": 1.0, "type_too": false})
}

/// (number, half) for a plain axis output: half is "" for the whole axis, "+" or "-" for one of two keys sharing it.
pub fn axis_of(out: &str) -> Option<(u32, &str)> {
    let rest = out.strip_prefix("axis:")?;
    let digits = rest.trim_end_matches(['+', '-']);
    let half = &rest[digits.len()..];
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) || half.len() > 1 {
        return None;
    }
    Some((digits.parse().ok()?, half))
}

pub fn controller_short(out: &str) -> String {
    if let Some((n, half)) = axis_of(out) {
        return format!("Ax{n}{}", arrow(half));
    }
    OUTPUTS.iter().find(|(_, o, _)| *o == out).map_or(out, |(_, _, short)| *short).to_owned()
}

fn arrow(half: &str) -> &'static str {
    match half {
        "+" => "\u{2191}",
        "-" => "\u{2193}",
        _ => "",
    }
}

pub fn controller_label(out: &str) -> String {
    if let Some((n, half)) = axis_of(out) {
        let which = match half {
            "+" => ", top half",
            "-" => ", bottom half",
            _ => "",
        };
        return format!("Axis {n}{which}");
    }
    OUTPUTS.iter().find(|(_, o, _)| *o == out).map_or(out, |(label, _, _)| *label).to_owned()
}

pub fn valid_output(out: &str) -> bool {
    OUTPUTS.iter().any(|(_, o, _)| *o == out) || axis_of(out).is_some_and(|(n, _)| (1..=AXIS_LIMIT).contains(&n))
}

/// The lowest free axis numbers, as outputs.
pub fn next_axes(taken: &[&str], count: usize) -> Result<Vec<String>, String> {
    let used: Vec<u32> = taken.iter().filter_map(|o| axis_of(o).map(|(n, _)| n)).collect();
    let free: Vec<u32> = (1..=AXIS_LIMIT).filter(|n| !used.contains(n)).collect();
    if free.len() < count {
        return Err(format!("Only {AXIS_LIMIT} axes: {} are free.", free.len()));
    }
    Ok(free[..count].iter().map(|n| format!("axis:{n}")).collect())
}

/// The setup as apex-analog map rules, one per line, by key.
pub fn controller_rules(keys: &Map<String, Value>) -> String {
    let mut rules: Vec<(&String, &Value)> = keys.iter().collect();
    rules.sort_by(|a, b| a.0.cmp(b.0));
    rules.iter().map(|(k, out)| format!("{}={}", key_arg(k), out.as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
}

/// The key a rule names, as the plate knows it: GRAVE or ` both mean `, w means W.
fn rule_key(name: &str) -> String {
    let upper = name.to_uppercase();
    arg_key(&upper).or_else(|| arg_key(name)).map_or(upper, str::to_owned)
}

/// KEY=OUTPUT lines back into a setup. The error names the first line that's wrong.
pub fn parse_controller_rules(text: &str, keys: &[String]) -> Result<Map<String, Value>, String> {
    let mut mapping = Map::new();
    for (number, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l)) {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some(first) = line.chars().next() else { continue };
        let (rest, sep, out) = match line[first.len_utf8()..].split_once('=') {
            Some((rest, out)) => (rest, true, out.trim()),
            None => (&line[first.len_utf8()..], false, ""),
        };
        let name = format!("{first}{rest}");
        let key = rule_key(name.trim());
        if !sep || !keys.contains(&key) {
            return Err(format!(
                "Line {number}: {} should be KEY=OUTPUT, with a key that has a sensor.",
                py_repr(line)
            ));
        }
        if !valid_output(out) {
            return Err(format!(
                "Line {number}: {} isn't a controller output. Use ly-, rt, a, dpad-up, axis:3, axis:3+ ...",
                py_repr(out)
            ));
        }
        mapping.insert(key, Value::from(out));
    }
    let halves = |whole: bool| -> Vec<u32> {
        mapping
            .values()
            .filter_map(|o| axis_of(o.as_str()?))
            .filter(|(_, h)| h.is_empty() == whole)
            .map(|(n, _)| n)
            .collect()
    };
    let (shared, whole) = (halves(false), halves(true));
    if let Some(n) = shared.iter().filter(|n| whole.contains(n)).min() {
        return Err(format!("Axis {n} is used whole and as halves. Use axis:N on its own, or axis:N+ and axis:N-."));
    }
    Ok(mapping)
}

/// Python's repr of a string, as the rules' messages quote it.
fn py_repr(text: &str) -> String {
    steelmc_common::py_repr(text)
}

/// The setup as an apex-analog map command line.
pub fn controller_args(config: &Value) -> Vec<String> {
    let mut keys: Vec<(&String, &Value)> = config["keys"].as_object().into_iter().flatten().collect();
    keys.sort_by(|a, b| a.0.cmp(b.0));
    let number = |key: &str| py_g(config[key].as_f64().unwrap_or(0.0));
    let mut argv = vec!["map".to_owned()];
    argv.extend(keys.iter().map(|(k, out)| format!("{}={}", key_arg(k), out.as_str().unwrap_or(""))));
    for (flag, key) in [("--deadzone", "deadzone"), ("--full", "full"), ("--curve", "curve")] {
        argv.extend([flag.to_owned(), number(key)]);
    }
    if let Some(toggle) = config["toggle"].as_str().filter(|t| !t.is_empty()) {
        let colors =
            format!("{},{}", config["toggle_on"].as_str().unwrap_or(""), config["toggle_off"].as_str().unwrap_or(""));
        argv.extend(["--toggle".to_owned(), toggle.to_owned(), "--toggle-colors".to_owned(), colors]);
    }
    if config["type_too"] == true {
        argv.push("--no-swallow".to_owned());
    }
    argv
}

/// A kept setup, with anything unknown or not a controller output left out.
pub fn from_file(data: &Value) -> Value {
    let mut config = defaults();
    let Some(kept) = data.as_object() else { return config };
    for key in ["toggle", "toggle_on", "toggle_off", "deadzone", "full", "curve", "type_too"] {
        if let Some(value) = kept.get(key) {
            config[key] = value.clone();
        }
    }
    let keys: Map<String, Value> = kept
        .get("keys")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, out)| out.as_str().is_some_and(valid_output))
        .map(|(k, out)| (k.clone(), out.clone()))
        .collect();
    config["keys"] = Value::Object(keys);
    config
}
