//! Actuation, rapid trigger, rapid tap, presets on this computer, and saving to the keyboard's flash.

use super::info::{deep_level, describe_pair, pairs_json};
use super::{Context, OnOff, keys_count};
use crate::commands::RAPID_TRIGGER_MODE;
use crate::config::{load_json, to_json, write_private};
use crate::curve::actuation_level;
use crate::keyboard::{Changes, Pair};
use crate::keys::{key_name, key_names};
use crate::{Error, Keyboard, Keys, Link};
use clap::ValueEnum;
use serde_json::Value;
use std::fmt::Write as _;
use steelmc_common::{Json, float_repr, py_repr, py_round};

type Board = Keyboard<Box<dyn Link>>;

/// `all`, or the keys named, each of which must have a switch fitted.
fn fitted(kb: &Board, keys: &str) -> Result<Vec<&'static str>, Error> {
    let names =
        if keys == "all" { kb.keys.clone() } else { key_names(&Keys::Text(keys.to_owned()))?.unwrap_or_default() };
    let missing: Vec<&str> = names.iter().filter(|n| !kb.keys.contains(n)).copied().collect();
    if missing.is_empty() {
        Ok(names)
    } else {
        Err(Error::Invalid(format!("No sensor fitted on this keyboard for: {}", missing.join(" "))))
    }
}

fn list(names: &[&str]) -> Keys {
    Keys::List(names.iter().map(|&n| n.to_owned()).collect())
}

fn read_back_wrong(wrong: &[&str]) -> Result<(), Error> {
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(Error::Apex(format!("Sent, but these read back differently: {}", wrong.join(" "))))
    }
}

/// Where a deeper press starts, which has to be deeper than where the key first fires. 0 puts it back at the bottom.
fn set_deep(ctx: &Context, kb: &mut Board, names: &[&'static str], mm: f64) -> Result<Vec<&'static str>, Error> {
    let names: Vec<&'static str> = names.iter().filter(|n| **n != "LGUI").copied().collect();
    let target = if mm == 0.0 {
        None
    } else {
        let (_, press, release) = actuation_level(mm)?;
        let first = kb.actuation(&list(&names))?;
        let shallow: Vec<&str> = names
            .iter()
            .filter(|n| {
                let (p, _) = first.iter().find(|(k, _)| k == *n).map(|(_, v)| *v).expect("asked for");
                p.press_raw > press || p.release_raw > release
            })
            .copied()
            .collect();
        if !shallow.is_empty() {
            return Err(Error::Invalid(format!(
                "A deeper press has to start past where the key first fires. Too shallow for: {}",
                shallow.join(" ")
            )));
        }
        Some((press, release))
    };
    kb.set_deep_actuation(&list(&names), (mm != 0.0).then_some(mm))?;
    ctx.settle();
    let got = kb.deep_actuation(&list(&names))?;
    let wrong: Vec<&str> = names
        .iter()
        .filter(|n| {
            let point = got.iter().find(|(k, _)| k == *n).and_then(|(_, v)| *v);
            match (point, target) {
                (None, None) => false,
                (Some(p), Some((press, release))) => (p.press_raw, p.release_raw) != (press, release),
                _ => true,
            }
        })
        .copied()
        .collect();
    read_back_wrong(&wrong)?;
    Ok(names)
}

pub fn actuation(ctx: &mut Context, keys: Option<&str>, mm: Option<f64>, deep: bool) -> Result<i32, Error> {
    if mm.is_none() && keys.is_some() {
        return Err(Error::Invalid("Say how deep too, like: apex-analog actuation W 1.0".to_owned()));
    }
    let mut kb = ctx.keyboard()?;
    if let (Some(keys), Some(mm)) = (keys, mm) {
        let names = fitted(&kb, keys)?;
        if deep {
            let done = set_deep(ctx, &mut kb, &names, mm)?;
            let count = keys_count(done.len());
            if mm == 0.0 {
                ctx.say(&format!("The deeper press on {count} is back at the very bottom."));
            } else {
                ctx.say(&format!(
                    "The deeper press on {count} starts at {:.1} mm, read back from the keyboard. Give it something to \
                     do with apex-analog bind KEY ACTION --layer deep.",
                    actuation_level(mm)?.0
                ));
            }
            if names.contains(&"LGUI") {
                ctx.say("LGUI skipped: it can't have a deeper press.");
            }
            return Ok(0);
        }
        let level = kb.set_actuation(&list(&names), mm)?;
        ctx.settle();
        let changed: Vec<&'static str> = names.iter().filter(|n| **n != "LGUI").copied().collect();
        let (_, press, release) = actuation_level(mm)?;
        let settings = kb.actuation(&list(&changed))?;
        let wrong: Vec<&str> = changed
            .iter()
            .filter(|n| {
                let (p, _) = settings.iter().find(|(k, _)| k == *n).map(|(_, v)| *v).expect("asked for");
                (p.press_raw, p.release_raw) != (press, release)
            })
            .copied()
            .collect();
        read_back_wrong(&wrong)?;
        ctx.say(&format!("Set {} to {level:.1} mm and read it back.", keys_count(changed.len())));
        if names.contains(&"LGUI") {
            ctx.say("LGUI skipped: this command can't change it.");
        }
    }
    let settings = kb.actuation(&Keys::All)?;
    let deep_points = kb.deep_actuation(&Keys::All)?;
    let mut groups: Vec<(f64, Vec<&str>)> = Vec::new();
    for (name, (point, _)) in &settings {
        match groups.iter_mut().find(|(press, _)| press.to_bits() == point.press.to_bits()) {
            Some((_, names)) => names.push(name),
            None => groups.push((point.press, vec![name])),
        }
    }
    groups.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (press, names) in groups {
        let shown = if names.len() > 30 { "every other key".to_owned() } else { names.join(" ") };
        ctx.say(&format!("{press:.2} mm: {shown}"));
    }
    let mut deeper: Vec<(f64, Vec<&str>)> = Vec::new();
    for (name, point) in &deep_points {
        let Some(point) = point else { continue };
        let level = deep_level(point.release);
        match deeper.iter_mut().find(|(l, _)| l.to_bits() == level.to_bits()) {
            Some((_, names)) => names.push(name),
            None => deeper.push((level, vec![name])),
        }
    }
    deeper.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (level, names) in deeper {
        ctx.say(&format!("Deeper press at {level:.1} mm: {}", names.join(" ")));
    }
    Ok(0)
}

pub fn rapid(
    ctx: &mut Context,
    keys: Option<&str>,
    state: Option<OnOff>,
    distance: Option<f64>,
    json: bool,
) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    if let Some(keys) = keys {
        if state.is_none() && distance.is_none() {
            return Err(Error::Invalid(
                "Say on or off too, like: apex-analog rapid WASD on, or give --distance".to_owned(),
            ));
        }
        let names = fitted(&kb, keys)?;
        if let Some(distance) = distance {
            kb.set_rapid_distance(&list(&names), distance)?;
        }
        if let Some(state) = state {
            kb.set_mode(&list(&names), if state == OnOff::On { RAPID_TRIGGER_MODE } else { 0 })?;
        }
        ctx.settle();
        let (settings, distances) = (kb.actuation(&list(&names))?, kb.rapid_distance(&list(&names))?);
        let wrong: Vec<&str> = names
            .iter()
            .filter(|n| {
                let mode = settings.iter().find(|(k, _)| k == *n).map(|(_, v)| v.1).expect("asked for");
                let got = distances.iter().find(|(k, _)| k == *n).map(|(_, v)| *v).expect("asked for");
                state.is_some_and(|s| (mode == RAPID_TRIGGER_MODE) != (s == OnOff::On))
                    || distance.is_some_and(|d| (got - py_round(d, 1)).abs() > 0.01)
            })
            .copied()
            .collect();
        read_back_wrong(&wrong)?;
        let mut done = match state {
            Some(OnOff::On) => "Rapid trigger on".to_owned(),
            Some(OnOff::Off) => "Rapid trigger off".to_owned(),
            None => "Rapid trigger distance set".to_owned(),
        };
        if let (Some(d), Some(_)) = (distance, state) {
            let _ = write!(done, " at {} mm", float_repr(py_round(d, 1)));
        }
        ctx.say(&format!("{done} for {}, and read it back.", keys_count(names.len())));
    }
    let (settings, distances) = (kb.actuation(&Keys::All)?, kb.rapid_distance(&Keys::All)?);
    let distance_of = |name: &str| distances.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
    if json {
        let report = Json::obj(settings.iter().map(|(name, (_, mode))| {
            let fields = [("on", Json::Bool(*mode == RAPID_TRIGGER_MODE)), ("distance", distance_of(name).into())];
            (*name, Json::obj(fields))
        }));
        ctx.say(&report.dumps());
        return Ok(0);
    }
    let mut by_distance: Vec<(Option<f64>, Vec<&str>)> = Vec::new();
    for (name, (_, mode)) in &settings {
        if *mode != RAPID_TRIGGER_MODE {
            continue;
        }
        let d = distance_of(name);
        match by_distance.iter_mut().find(|(k, _)| *k == d) {
            Some((_, names)) => names.push(name),
            None => by_distance.push((d, vec![name])),
        }
    }
    by_distance.sort_by(|a, b| a.0.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.0.unwrap_or(f64::NEG_INFINITY)));
    let shown: Vec<String> = by_distance
        .iter()
        .map(|(d, names)| format!("{} at {} mm", names.join(" "), d.map_or_else(|| "None".to_owned(), float_repr)))
        .collect();
    ctx.say(&format!("Rapid trigger on: {}", if shown.is_empty() { "no keys".to_owned() } else { shown.join("; ") }));
    Ok(0)
}

/// `A/D` or `A/D:first`: two keys and who wins.
fn parse_pair(text: &str) -> Result<Pair, Error> {
    let (keys, mode) = text.split_once(':').unwrap_or((text, ""));
    let shape = || Error::Invalid(format!("a rapid tap pair looks like A/D, or A/D:first, not {}", py_repr(text)));
    let (a, b) = keys.split_once('/').ok_or_else(shape)?;
    if a.is_empty() || b.is_empty() {
        return Err(shape());
    }
    let mode = if mode.is_empty() { "last".to_owned() } else { mode.to_lowercase() };
    if !crate::commands::RAPID_TAP_MODES.iter().any(|(m, _)| *m == mode) {
        return Err(Error::Invalid(format!(
            "the rapid tap mode is one of last, first, second, neither, not {}",
            py_repr(&mode)
        )));
    }
    Ok(Pair { a: key_name(a)?.to_owned(), b: key_name(b)?.to_owned(), mode })
}

pub fn rapid_tap(ctx: &mut Context, state: Option<OnOff>, pairs: &[String], json: bool) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    if let Some(state) = state {
        let on = state == OnOff::On;
        let mut wanted = if pairs.is_empty() {
            None
        } else {
            Some(pairs.iter().map(|p| parse_pair(p)).collect::<Result<Vec<_>, _>>()?)
        };
        if on && wanted.is_none() && kb.rapid_tap()?.1.is_empty() {
            wanted = Some(vec![Pair { a: "A".to_owned(), b: "D".to_owned(), mode: "last".to_owned() }]);
        }
        kb.set_rapid_tap(Some(on), wanted.as_deref())?;
        ctx.settle();
        let (now_on, now_pairs) = kb.rapid_tap()?;
        if now_on != on || wanted.as_ref().is_some_and(|w| *w != now_pairs) {
            return Err(Error::Apex("Sent, but it read back differently. Try again.".to_owned()));
        }
        ctx.say(&format!(
            "Rapid tap {}, and read it back. SteelSeries + Q turns it on and off too; apex-analog save keeps it.",
            if on { "on" } else { "off" }
        ));
    } else if !pairs.is_empty() {
        return Err(Error::Invalid("Say on or off first, like: apex-analog rapid-tap on A/D W/S".to_owned()));
    }
    let (on, pairs) = kb.rapid_tap()?;
    if json {
        ctx.say(&Json::obj([("on", Json::Bool(on)), ("pairs", pairs_json(&pairs))]).dumps());
        return Ok(0);
    }
    let described: Vec<String> = pairs.iter().map(describe_pair).collect();
    ctx.say(&format!(
        "Rapid tap is {}. Pairs: {}",
        if on { "on" } else { "off" },
        if described.is_empty() { "none".to_owned() } else { described.join(", ") }
    ));
    Ok(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum PresetAction {
    Save,
    Use,
    List,
    Delete,
}

impl PresetAction {
    fn as_str(self) -> &'static str {
        match self {
            PresetAction::Save => "save",
            PresetAction::Use => "use",
            PresetAction::List => "list",
            PresetAction::Delete => "delete",
        }
    }
}

/// Puts keys back to a saved `{"W": [press, release, mode]}`.
pub(super) fn apply_preset(kb: &mut Board, keys: &serde_json::Map<String, Value>) -> Result<(), Error> {
    let mut points: Vec<((u8, u8), Vec<String>)> = Vec::new();
    let mut modes: Vec<(u8, Vec<String>)> = Vec::new();
    for (key, value) in keys {
        let Some((press, release, mode)) = triple(value) else { continue };
        if !kb.keys.iter().any(|k| k == key) {
            continue;
        }
        match points.iter_mut().find(|(p, _)| *p == (press, release)) {
            Some((_, names)) => names.push(key.clone()),
            None => points.push(((press, release), vec![key.clone()])),
        }
        match modes.iter_mut().find(|(m, _)| *m == mode) {
            Some((_, names)) => names.push(key.clone()),
            None => modes.push((mode, vec![key.clone()])),
        }
    }
    for ((press, release), names) in points {
        kb.set_actuation_points(&Keys::List(names), press, release)?;
    }
    for (mode, names) in modes {
        kb.set_mode(&Keys::List(names), mode)?;
    }
    Ok(())
}

fn triple(value: &Value) -> Option<(u8, u8, u8)> {
    let v = value.as_array()?;
    let byte = |i: usize| v.get(i).and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok());
    Some((byte(0)?, byte(1)?, byte(2)?))
}

pub fn preset(ctx: &mut Context, action: PresetAction, name: Option<&str>) -> Result<i32, Error> {
    let path = ctx.paths.config("presets.json");
    let failed = |e: std::io::Error| Error::Apex(format!("{}: {e}", path.display()));
    let mut presets = match load_json(&path).map_err(failed)? {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    let mut sorted: Vec<&String> = presets.keys().collect();
    sorted.sort();
    let names: Vec<String> = sorted.into_iter().cloned().collect();
    if action == PresetAction::List {
        ctx.say(&if names.is_empty() {
            "No presets yet. Save one with: apex-analog preset save NAME".to_owned()
        } else {
            names.join("\n")
        });
        return Ok(0);
    }
    let name =
        name.ok_or_else(|| Error::Invalid(format!("Name the preset: apex-analog preset {} NAME", action.as_str())))?;
    if action == PresetAction::Delete {
        if presets.shift_remove(name).is_none() {
            return Err(Error::Invalid(format!("No preset called {}", py_repr(name))));
        }
        write_private(&path, &to_json(&Value::Object(presets))).map_err(failed)?;
        ctx.say(&format!("Deleted {name}."));
        return Ok(0);
    }
    let mut kb = ctx.keyboard()?;
    if action == PresetAction::Save {
        let settings = kb.actuation(&Keys::All)?;
        let saved: serde_json::Map<String, Value> = settings
            .iter()
            .map(|(k, (p, mode))| ((*k).to_owned(), serde_json::json!([p.press_raw, p.release_raw, mode])))
            .collect();
        presets.insert(name.to_owned(), Value::Object(saved));
        write_private(&path, &to_json(&Value::Object(presets))).map_err(failed)?;
        ctx.say(&format!(
            "Saved {name} on this computer, with {} keys. The keyboard's flash wasn't touched.",
            settings.len()
        ));
        return Ok(0);
    }
    let Some(Value::Object(keys)) = presets.get(name) else {
        let have = if names.is_empty() { "none".to_owned() } else { names.join(" ") };
        return Err(Error::Invalid(format!("No preset called {}. You have: {have}", py_repr(name))));
    };
    apply_preset(&mut kb, keys)?;
    ctx.settle();
    let settings = kb.actuation(&Keys::All)?;
    let wrong: Vec<&str> = keys
        .iter()
        .filter(|(k, v)| {
            let Some(want) = triple(v) else { return false };
            k.as_str() != "LGUI"
                && settings
                    .iter()
                    .find(|(name, _)| name == k)
                    .is_some_and(|(_, (p, mode))| (p.press_raw, p.release_raw, *mode) != want)
        })
        .map(|(k, _)| k.as_str())
        .collect();
    read_back_wrong(&wrong)?;
    ctx.say(&format!("Using {name}."));
    Ok(0)
}

pub fn save(ctx: &mut Context, slot: Option<i64>, yes: bool) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let slot = match slot.filter(|s| *s != 0) {
        Some(slot) => slot,
        None => i64::from(kb.active_slot()?),
    };
    if !(1..=5).contains(&slot) {
        return Err(Error::Apex(format!(
            "The keyboard reports config slot {slot}, which isn't 1 to 5. Not writing anything."
        )));
    }
    ctx.say(&format!("This writes all the keyboard's current settings to its flash, replacing saved config {slot}."));
    ctx.say(&format!("It sends one command: 09 {slot:02X}. The keyboard's own Save Config menu runs the same code."));
    if kb.changes == Changes::Experimental {
        ctx.say(&format!(
            "This hasn't been tried on a real {} yet. Its firmware's save runs the same code as the Apex Pro Gen 3's.",
            kb.model
        ));
    }
    if !yes && !ctx.confirm("Type yes to write: ") {
        ctx.say("Nothing written.");
        return Ok(1);
    }
    kb.save_to_keyboard(slot)?;
    ctx.say(&format!("Saved to config {slot}, and the keyboard is answering again."));
    Ok(0)
}
