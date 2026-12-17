//! Colour handlers: which keys a game event lights, and in what colour, from its value at a moment.

use super::zones::zone;
use crate::lights::{Rgb, positions, scale};
use serde_json::Value;

/// A value, or a choice of values by which range the event's value falls in (bounds included).
#[derive(Clone, Debug, PartialEq)]
pub enum Ranged<T> {
    Fixed(T),
    Ranges(Vec<(f64, f64, Ranged<T>)>),
}

impl<T: Clone> Ranged<T> {
    /// What applies at `value`: None when no range holds it.
    pub fn at(&self, value: f64) -> Option<T> {
        match self {
            Ranged::Fixed(t) => Some(t.clone()),
            Ranged::Ranges(ranges) => {
                ranges.iter().find(|(low, high, _)| *low <= value && value <= *high).and_then(|(_, _, r)| r.at(value))
            }
        }
    }
}

/// A colour, or a gradient from the colour at 0 to the colour at 100.
#[derive(Clone, Debug, PartialEq)]
pub enum Colour {
    Static(Rgb),
    Gradient(Rgb, Rgb),
}

impl Colour {
    fn at(&self, value: f64) -> Rgb {
        match self {
            Colour::Static(rgb) => *rgb,
            Colour::Gradient(zero, hundred) => {
                let t = (value / 100.0).clamp(0.0, 1.0);
                std::array::from_fn(|i| {
                    (f64::from(zero[i]) + (f64::from(hundred[i]) - f64::from(zero[i])) * t).round() as u8
                })
            }
        }
    }
}

/// How the colour fills the zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Every key.
    Color,
    /// As many keys as the value's share of 100, the last one dimmed to the part of it that's lit.
    Percent,
    /// As many keys as the value.
    Count,
    /// Every key, in the colour the event sends with it.
    ContextColor,
}

/// Flashing: how often a second, and how many times before it stays on.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub frequency: Ranged<f64>,
    pub repeat_limit: Option<Ranged<f64>>,
}

/// What a handler does to the keys.
#[derive(Clone, Debug, PartialEq)]
pub enum Lighting {
    Zone {
        keys: Vec<u8>,
        mode: Mode,
        colour: Option<Ranged<Colour>>,
        context_key: Option<String>,
        flash: Option<Flash>,
    },
    /// A colour for every key from a 22 by 6 grid the event sends. `partial` leaves the keys of `excluded` events be.
    Bitmap { partial: bool, excluded: Vec<String> },
}

/// A handler as a game binds it, for a keyboard with a colour for every key. None for one meant for another kind of
/// device (a mouse, a headset, a screen); an error for one that doesn't make sense.
pub fn parse(handler: &Value) -> Result<Option<Lighting>, String> {
    let device = handler.get("device-type").and_then(Value::as_str).unwrap_or_default();
    let per_key = match device {
        "rgb-per-key-zones" => true,
        "keyboard" => false,
        _ => return Ok(None),
    };
    let mode = handler.get("mode").and_then(Value::as_str).ok_or("a handler needs a mode")?;
    if mode == "bitmap" || mode == "partial-bitmap" {
        let excluded = strings(handler.get("excluded-events"));
        return Ok(Some(Lighting::Bitmap { partial: mode == "partial-bitmap", excluded }));
    }
    let mode = match mode {
        "color" => Mode::Color,
        "percent" => Mode::Percent,
        "count" => Mode::Count,
        "context-color" => Mode::ContextColor,
        other => return Err(format!("unknown mode {other}")),
    };
    let keys = match (handler.get("zone").and_then(Value::as_str), handler.get("custom-zone-keys")) {
        (_, Some(Value::Array(codes))) => {
            codes.iter().filter_map(Value::as_u64).filter_map(|c| u8::try_from(c).ok()).collect()
        }
        (Some(name), _) => zone(name, per_key).unwrap_or_default(),
        _ => return Err("a handler needs a zone or custom-zone-keys".to_owned()),
    };
    let context_key = handler.get("context-frame-key").and_then(Value::as_str).map(str::to_owned);
    let colour = match mode {
        Mode::ContextColor if context_key.is_none() => return Err("context-color needs a context-frame-key".into()),
        Mode::ContextColor => None,
        _ => Some(colour(handler.get("color").ok_or("a handler needs a color")?)?),
    };
    let flash = handler.get("rate").map(flash).transpose()?;
    Ok(Some(Lighting::Zone { keys, mode, colour, context_key, flash }))
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// `{red, green, blue}`.
pub fn rgb(value: &Value) -> Option<Rgb> {
    let channel = |key: &str| value.get(key)?.as_u64().and_then(|c| u8::try_from(c).ok());
    Some([channel("red")?, channel("green")?, channel("blue")?])
}

fn colour(value: &Value) -> Result<Ranged<Colour>, String> {
    if let Some(ranges) = value.as_array() {
        return ranges.iter().map(|r| range(r, colour)).collect::<Result<_, _>>().map(Ranged::Ranges);
    }
    if let Some(gradient) = value.get("gradient") {
        let end = |key: &str| gradient.get(key).and_then(rgb).ok_or_else(|| format!("a gradient needs {key}"));
        return Ok(Ranged::Fixed(Colour::Gradient(end("zero")?, end("hundred")?)));
    }
    rgb(value).map(|c| Ranged::Fixed(Colour::Static(c))).ok_or_else(|| "a colour needs red, green and blue".to_owned())
}

/// One range of a ranged setting: its bounds and what applies inside them, under `key` (`color`, `frequency`...).
fn range<T>(
    value: &Value,
    inner: impl Fn(&Value) -> Result<Ranged<T>, String>,
) -> Result<(f64, f64, Ranged<T>), String> {
    let bound = |key: &str| value.get(key).and_then(Value::as_f64).ok_or_else(|| format!("a range needs {key}"));
    let key = ["color", "frequency", "repeat_limit"].into_iter().find(|k| value.get(k).is_some());
    let inside = key.and_then(|k| value.get(k)).ok_or("a range needs what applies in it")?;
    Ok((bound("low")?, bound("high")?, inner(inside)?))
}

fn number(value: &Value) -> Result<Ranged<f64>, String> {
    if let Some(ranges) = value.as_array() {
        return ranges.iter().map(|r| range(r, number)).collect::<Result<_, _>>().map(Ranged::Ranges);
    }
    value.as_f64().map(Ranged::Fixed).ok_or_else(|| "a rate needs a number or ranges".to_owned())
}

fn flash(rate: &Value) -> Result<Flash, String> {
    let frequency = number(rate.get("frequency").ok_or("a rate needs a frequency")?)?;
    let repeat_limit = rate.get("repeat_limit").map(number).transpose()?;
    Ok(Flash { frequency, repeat_limit })
}

impl Lighting {
    /// The colour of each key a zone handler lights, for an event at `value` with `frame`, `since` seconds after it
    /// came. Keys it holds dark are black.
    pub fn zone_keys(&self, value: f64, frame: &Value, since: f64) -> Vec<(u8, Rgb)> {
        let Lighting::Zone { keys, mode, colour, context_key, flash } = self else { return Vec::new() };
        let lit = match (mode, colour) {
            (Mode::ContextColor, _) => context_key.as_deref().and_then(|k| frame.get(k)).and_then(rgb),
            (_, Some(Ranged::Fixed(Colour::Static(_)))) if value == 0.0 => Some([0, 0, 0]),
            (_, Some(colour)) => Some(colour.at(value).map_or([0, 0, 0], |c| c.at(value))),
            (_, None) => None,
        };
        let Some(lit) = lit else { return Vec::new() };
        let on = flash.as_ref().is_none_or(|f| flash_on(f, value, since));
        let lit = if on { lit } else { [0, 0, 0] };
        let n = keys.len();
        let shares: Vec<f64> = match mode {
            Mode::Percent => {
                let filled = value.clamp(0.0, 100.0) / 100.0 * n as f64;
                (0..n).map(|i| (filled - i as f64).clamp(0.0, 1.0)).collect()
            }
            Mode::Count => (0..n).map(|i| if (i as f64) < value.floor() { 1.0 } else { 0.0 }).collect(),
            Mode::Color | Mode::ContextColor => vec![1.0; n],
        };
        keys.iter().zip(shares).map(|(key, share)| (*key, scale(lit, share))).collect()
    }
}

/// Whether a flashing zone is lit `since` seconds after the value came: on for the first half of each flash, and on
/// for good once the repeat limit has passed.
fn flash_on(flash: &Flash, value: f64, since: f64) -> bool {
    let frequency = flash.frequency.at(value).unwrap_or(0.0);
    if frequency <= 0.0 {
        return true;
    }
    let flashes = since * frequency;
    if flash.repeat_limit.as_ref().and_then(|r| r.at(value)).is_some_and(|limit| flashes >= limit) {
        return true;
    }
    flashes.fract() < 0.5
}

/// Where each key sits on a full-size board, in key widths: the keys effects move across, and the numpad.
fn grid_positions() -> Vec<(&'static str, (f64, f64))> {
    let mut out = positions();
    let numpad: [(&'static str, f64, f64); 17] = [
        ("KP_NUM", 18.5, 1.25),
        ("KP_DIV", 19.5, 1.25),
        ("KP_MUL", 20.5, 1.25),
        ("KP_SUB", 21.5, 1.25),
        ("KP7", 18.5, 2.25),
        ("KP8", 19.5, 2.25),
        ("KP9", 20.5, 2.25),
        ("KP_ADD", 21.5, 2.25),
        ("KP4", 18.5, 3.25),
        ("KP5", 19.5, 3.25),
        ("KP6", 20.5, 3.25),
        ("KP1", 18.5, 4.25),
        ("KP2", 19.5, 4.25),
        ("KP3", 20.5, 4.25),
        ("KP_ENTER", 21.5, 4.25),
        ("KP0", 18.5, 5.25),
        ("KP_DOT", 20.5, 5.25),
    ];
    out.extend(numpad.into_iter().map(|(name, x, y)| (name, (x, y))));
    out
}

/// Each key's colour from a 22 by 6 grid, top left first: the cell a key's middle falls in. Keys in `skip` are left
/// out. None when the grid isn't 132 colours.
pub fn bitmap_keys(bitmap: &Value, skip: &[u8]) -> Option<Vec<(u8, Rgb)>> {
    let cells: Vec<Rgb> = bitmap
        .as_array()?
        .iter()
        .map(|c| {
            let c = c.as_array()?;
            let channel = |i: usize| c.get(i)?.as_u64().and_then(|v| u8::try_from(v).ok());
            Some([channel(0)?, channel(1)?, channel(2)?])
        })
        .collect::<Option<_>>()?;
    if cells.len() != 132 {
        return None;
    }
    let mut out = Vec::new();
    for (name, (x, y)) in grid_positions() {
        let Ok(hid) = crate::keys::led_hid(name) else { continue };
        if skip.contains(&hid) {
            continue;
        }
        let (column, row) = (((x + 0.5).floor() as usize).min(21), (y.floor() as usize).min(5));
        out.push((hid, cells[row * 22 + column]));
    }
    Some(out)
}
