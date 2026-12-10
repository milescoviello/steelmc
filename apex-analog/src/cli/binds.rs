//! What keys do, set on the keyboard itself: bindings, the wheel, the SteelSeries layer and its lights.

use super::{Context, Layer, LayerChoice};
use crate::bindings::{Record, default_binding, default_wheel, describe_binding, parse_binding};
use crate::keys::{WHEEL_DIRECTIONS, WHEEL_KEYS, bind_hid, bind_key, bind_name, is_deep};
use crate::{Error, Keyboard, Link};
use clap::ValueEnum;
use std::collections::BTreeSet;
use steelmc_common::Json;
use steelmc_hid::hex;

type Board = Keyboard<Box<dyn Link>>;

const LAYER_NAMES: [&str; 3] = ["base", "ss", "deep"];
const LAYER_LABELS: [&str; 3] = ["normally", "while the SteelSeries key is held", "on a deeper press"];
/// The SteelSeries key: where the layer lives out of the box.
const LAYER_HOME: &str = "SS";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Sync {
    Sync,
}

/// One binding as `bindings --json` lists it.
struct Entry {
    key: &'static str,
    record: Record,
    default: bool,
}

impl Entry {
    fn new(key: &'static str, record: Record, default: Record) -> Entry {
        Entry { key, record, default: record == default }
    }

    fn json(&self) -> Json {
        Json::obj([
            ("action", Json::Str(describe_binding(&self.record))),
            ("raw", Json::Str(hex(&self.record))),
            ("default", Json::Bool(self.default)),
        ])
    }
}

/// Everything bound on the keyboard, layer by layer, with the wheel on the layers it has.
struct Report {
    layer_key: String,
    color: [u8; 3],
    layers: Vec<(u8, Vec<Entry>, Vec<Entry>)>,
}

fn read_bindings(kb: &mut Board, layers: &[u8]) -> Result<Report, Error> {
    let key = kb.layer_key()?;
    let layer_key = bind_name(key).map_or_else(|| format!("{key:#04x}"), str::to_owned);
    let color = kb.layer_light_color()?;
    let mut out = Vec::new();
    for &layer in layers {
        let keys: Vec<Entry> = kb
            .bindings(i64::from(layer), None)?
            .into_iter()
            .map(|(name, record)| Entry::new(name, record, default_binding(layer, bind_hid(name).expect("bindable"))))
            .collect();
        let wheel = if layer <= 1 {
            let (up, down) = kb.wheel(i64::from(layer))?;
            let (default_up, default_down) = default_wheel(layer);
            vec![Entry::new(WHEEL_DIRECTIONS[0], up, default_up), Entry::new(WHEEL_DIRECTIONS[1], down, default_down)]
        } else {
            Vec::new()
        };
        out.push((layer, keys, wheel));
    }
    Ok(Report { layer_key, color, layers: out })
}

pub fn bindings(ctx: &mut Context, layer: LayerChoice, full: bool, json: bool) -> Result<i32, Error> {
    let layers: Vec<u8> = match layer {
        LayerChoice::All => vec![0, 1, 2],
        LayerChoice::Base => vec![0],
        LayerChoice::Ss => vec![1],
        LayerChoice::Deep => vec![2],
    };
    let report = read_bindings(&mut ctx.keyboard()?, &layers)?;
    if json {
        let entries = |list: &[Entry]| Json::obj(list.iter().map(|e| (e.key, e.json())));
        let layers_json =
            Json::obj(report.layers.iter().map(|(l, keys, _)| (LAYER_NAMES[usize::from(*l)], entries(keys))));
        let wheel_json = Json::obj(
            report
                .layers
                .iter()
                .filter(|(l, ..)| *l <= 1)
                .map(|(l, _, wheel)| (LAYER_NAMES[usize::from(*l)], entries(wheel))),
        );
        let all = Json::obj([
            ("layer_key", Json::Str(report.layer_key.clone())),
            ("layers", layers_json),
            ("wheel", wheel_json),
            ("ss_light_color", Json::Str(hex(&report.color))),
        ]);
        ctx.say(&all.dumps());
        return Ok(0);
    }
    for (layer, keys, wheel) in &report.layers {
        let label = LAYER_LABELS[usize::from(*layer)];
        let shown: Vec<&Entry> = keys
            .iter()
            .chain(wheel)
            .filter(|e| full || !e.default || (*layer == 1 && describe_binding(&e.record) != "none"))
            .collect();
        let mut chars = label.chars();
        let first = chars.next().expect("labels aren't empty").to_uppercase();
        ctx.say(&format!("{first}{}:", chars.as_str()));
        if shown.is_empty() {
            ctx.say(if *layer == 0 { "  every key does what it normally does" } else { "  nothing bound" });
        }
        for entry in shown {
            let changed = if entry.default { "" } else { "   (changed)" };
            ctx.say(&format!("  {:13}{}{changed}", entry.key, describe_binding(&entry.record)));
        }
    }
    if report.layer_key != LAYER_HOME {
        ctx.say(&format!("The SteelSeries layer is on while {} is held.", report.layer_key));
    }
    Ok(0)
}

fn record_for(action: &str, default: Record) -> Result<Record, Error> {
    if action == "default" { Ok(default) } else { parse_binding(action) }
}

pub fn bind(ctx: &mut Context, key: &str, action: &str, layer: Layer) -> Result<i32, Error> {
    let code = layer.code();
    let key = bind_key(key)?;
    let mut kb = ctx.keyboard()?;
    let record = if let Some(i) = WHEEL_DIRECTIONS.iter().position(|d| *d == key) {
        if code == 2 {
            return Err(Error::Invalid("The wheel has no deeper press.".to_owned()));
        }
        let (up, down) = kb.wheel(i64::from(code))?;
        let mut records = [up, down];
        let defaults = default_wheel(code);
        records[i] = record_for(action, [defaults.0, defaults.1][i])?;
        kb.set_wheel(code, records[0], records[1])?;
        ctx.settle();
        let (up, down) = kb.wheel(i64::from(code))?;
        if [up, down] != records {
            return Err(Error::Apex("Sent, but the wheel reads back differently.".to_owned()));
        }
        records[i]
    } else {
        let hid = bind_hid(key).expect("bind_key only gives keys and wheel directions");
        if code == 2 && !is_deep(hid) {
            return Err(Error::Invalid(format!("{key} has no sensor, so it has no deeper press.")));
        }
        if code == 0 && hid == kb.layer_key()? {
            return Err(Error::Invalid(format!(
                "{key} turns on the SteelSeries layer while it's held, so a normal binding on it never fires. Bind it \
                 with --layer ss instead, which fires each time it's pressed, or move the layer to another key first \
                 with apex-analog layer-key KEY."
            )));
        }
        let record = record_for(action, default_binding(code, hid))?;
        kb.set_bindings(code, &[(key.to_owned(), record)])?;
        ctx.settle();
        if kb.bindings(i64::from(code), Some(&[key.to_owned()]))?[0].1 != record {
            if code == 2 {
                return Err(Error::Apex(format!(
                    "The keyboard refused it: {key}'s deeper press starts shallower than where it first fires. Move it \
                     with apex-analog actuation {key} 3.0 --deep."
                )));
            }
            return Err(Error::Apex("Sent, but it reads back differently.".to_owned()));
        }
        if code == 2 && record != [0; 5] && kb.deep_actuation(&crate::Keys::List(vec![key.to_owned()]))?[0].1.is_none()
        {
            ctx.say(&format!(
                "{key}'s deeper press is still at the very bottom. Choose where it starts with apex-analog actuation \
                 {key} 3.0 --deep."
            ));
        }
        record
    };
    let label = LAYER_LABELS[usize::from(code)];
    if action == "default" {
        ctx.say(&format!(
            "{key} is back to what it does out of the box {label}: {}. The keyboard reads it back.",
            describe_binding(&record)
        ));
    } else {
        ctx.say(&format!(
            "{key} now does {} {label}, and the keyboard reads it back. It lasts until you unplug the keyboard. \
             apex-analog save keeps it.",
            describe_binding(&record)
        ));
    }
    Ok(0)
}

pub fn unbind(ctx: &mut Context, key: &str, layer: Option<Layer>) -> Result<i32, Error> {
    if let Some(layer) = layer {
        return bind(ctx, key, "default", layer);
    }
    let key = bind_key(key)?;
    let report = read_bindings(&mut ctx.keyboard()?, &[0, 1, 2])?;
    let changed: Vec<u8> = report
        .layers
        .iter()
        .filter(|(_, keys, wheel)| keys.iter().chain(wheel).find(|e| e.key == key).is_some_and(|e| !e.default))
        .map(|(l, ..)| *l)
        .collect();
    if changed.is_empty() {
        ctx.say(&format!("{key} already does what it does out of the box on every layer."));
        return Ok(0);
    }
    for layer in changed {
        let layer = [Layer::Base, Layer::Ss, Layer::Deep][usize::from(layer)];
        bind(ctx, key, "default", layer)?;
    }
    Ok(0)
}

/// A colour like `FF5A00` or `#ff5a00`.
pub fn rgb(text: &str) -> Result<[u8; 3], Error> {
    let value = text.trim_start_matches('#');
    let bad = || Error::Invalid(format!("{} should be a colour like FF5A00", steelmc_common::py_repr(text)));
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let bytes = steelmc_hid::unhex(&value.to_lowercase()).ok_or_else(bad)?;
    Ok([bytes[0], bytes[1], bytes[2]])
}

pub fn ss_lights(ctx: &mut Context, sync: bool, color: Option<&str>) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    if let Some(color) = color {
        let rgb = rgb(color)?;
        kb.set_layer_light_color(rgb)?;
        ctx.settle();
        if kb.layer_light_color()? != rgb {
            return Err(Error::Apex("Sent, but the colour reads back differently.".to_owned()));
        }
        ctx.say(&format!(
            "While the SteelSeries key is held, its keys now glow {}. It lasts until you unplug the keyboard. \
             apex-analog save keeps it.",
            hex(&rgb)
        ));
        if !sync {
            return Ok(0);
        }
    }
    if sync {
        let bound = kb.bindings(1, None)?;
        let want: BTreeSet<u8> =
            bound.iter().filter(|(_, r)| r[0] != 0).map(|(n, _)| bind_hid(n).expect("bindable")).collect();
        kb.set_layer_lights(&want)?;
        ctx.settle();
        if kb.layer_lights()? != want {
            return Err(Error::Apex("Sent, but it reads back differently.".to_owned()));
        }
        ctx.say(&format!(
            "{} keys now light up while the SteelSeries layer is on: every key bound on it. It lasts until you unplug \
             the keyboard. apex-analog save keeps it.",
            want.len()
        ));
        return Ok(0);
    }
    let lit = kb.layer_lights()?;
    let color = kb.layer_light_color()?;
    let names: Vec<String> =
        lit.iter().map(|&h| bind_name(h).map_or_else(|| format!("{h:#04x}"), str::to_owned)).collect();
    ctx.say(&format!(
        "While the SteelSeries layer is on, these light up: {}, in {}.",
        if names.is_empty() { "none".to_owned() } else { names.join(" ") },
        hex(&color)
    ));
    Ok(0)
}

pub fn layer_key(ctx: &mut Context, key: Option<&str>) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let Some(key) = key else {
        let hid = kb.layer_key()?;
        let name = bind_name(hid).map_or_else(|| format!("{hid:#04x}"), str::to_owned);
        ctx.say(&format!("Holding {name} turns on the SteelSeries layer."));
        return Ok(0);
    };
    let key = bind_key(key)?;
    if WHEEL_DIRECTIONS.contains(&key) || WHEEL_KEYS.iter().any(|(n, _)| *n == key) {
        return Err(Error::Invalid(
            "Pick a key on the keyboard for the SteelSeries layer, not a control by the wheel.".to_owned(),
        ));
    }
    kb.set_layer_key(key)?;
    ctx.settle();
    if Some(kb.layer_key()?) != bind_hid(key) {
        return Err(Error::Apex("Sent, but it reads back differently.".to_owned()));
    }
    if key == LAYER_HOME {
        ctx.say("The SteelSeries layer is back on the SteelSeries key.");
    } else {
        ctx.say(&format!(
            "Holding {key} now turns on the SteelSeries layer, so {key} stops doing its own thing. The SteelSeries key \
             works like any other key: bind it with apex-analog bind SS ACTION. apex-analog layer-key SS puts it back. \
             It lasts until you unplug the keyboard. apex-analog save keeps it."
        ));
    }
    Ok(0)
}
