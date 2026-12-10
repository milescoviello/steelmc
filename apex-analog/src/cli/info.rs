//! `apex-analog info`: the keyboard, the access this user has, and every key's settings.

use super::Context;
use crate::commands::RAPID_TRIGGER_MODE;
use crate::keyboard::{Changes, Pair, experimental_note};
use crate::{Error, Keys};
use steelmc_common::{Json, py_round};

/// A deeper press, named by the firmware level its release point sits closest to.
pub fn deep_level(release: f64) -> f64 {
    const LEVEL_TENTHS: [u8; 20] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 37, 40];
    let distance = |t: u8| (f64::from(t) / 10.0 - release).abs();
    let best = LEVEL_TENTHS
        .iter()
        .copied()
        .fold(LEVEL_TENTHS[0], |best, t| if distance(t) < distance(best) { t } else { best });
    f64::from(best) / 10.0
}

/// A rapid tap pair as the command line says it: `A/D (the last one pressed wins)`.
pub fn describe_pair(pair: &Pair) -> String {
    let says = match pair.mode.as_str() {
        "last" => "the last one pressed wins".to_owned(),
        "first" => format!("{} wins", pair.a),
        "second" => format!("{} wins", pair.b),
        "neither" => "neither counts".to_owned(),
        other => other.to_owned(),
    };
    format!("{}/{} ({says})", pair.a, pair.b)
}

pub fn pairs_json(pairs: &[Pair]) -> Json {
    Json::List(
        pairs
            .iter()
            .map(|p| {
                Json::obj([("a", p.a.as_str().into()), ("b", p.b.as_str().into()), ("mode", p.mode.as_str().into())])
            })
            .collect(),
    )
}

pub fn info(ctx: &mut Context, json: bool) -> Result<i32, Error> {
    let mut kb = ctx.keyboard()?;
    let settings = kb.actuation(&Keys::All)?;
    let deep = kb.deep_actuation(&Keys::All)?;
    let depths = kb.read(&Keys::All)?;
    let rapid = kb.rapid_distance(&Keys::All)?;
    let (rapid_on, pairs) = kb.rapid_tap()?;
    let icon = kb.actuation_icon()?;
    let rows: Vec<(&str, Json, f64, u8, Option<f64>)> = kb
        .keys
        .iter()
        .map(|&key| {
            let (point, mode) =
                settings.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).expect("every key has settings");
            let deep = deep.iter().find(|(k, _)| *k == key).and_then(|(_, v)| *v).map(|p| deep_level(p.release));
            let mm = depths.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, v)| *v);
            let distance = rapid.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
            let fields = Json::obj([
                ("mm", Json::Float(py_round(mm, 2))),
                ("press", Json::Float(point.press)),
                ("release", Json::Float(point.release)),
                ("press_raw", Json::Int(point.press_raw.into())),
                ("release_raw", Json::Int(point.release_raw.into())),
                ("mode", Json::Int(mode.into())),
                ("deep", deep.map_or(Json::Null, Json::Float)),
                ("rapid_distance", distance.map_or(Json::Null, Json::Float)),
            ]);
            (key, fields, py_round(mm, 2), mode, distance)
        })
        .collect();
    if json {
        let report = Json::obj([
            ("keyboard", Json::Str(format!("1038:{}", kb.product))),
            ("model", kb.model.as_str().into()),
            ("can_change_settings", kb.writable().into()),
            ("changes", kb.changes.as_str().into()),
            ("firmware", kb.firmware.as_str().into()),
            ("node", kb.node.as_str().into()),
            ("virtual_devices", ctx.uinput.into()),
            ("can_stop_keys_typing", ctx.key_nodes.into()),
            ("oled_actuation_icon", icon.into()),
            ("rapid_tap", Json::obj([("on", rapid_on.into()), ("pairs", pairs_json(&pairs))])),
            ("keys", Json::Obj(rows.into_iter().map(|(k, fields, ..)| (k.to_owned(), fields)).collect())),
        ]);
        ctx.say(&report.dumps());
        return Ok(0);
    }
    let access = |ok: bool| if ok { "ok" } else { "no access, run ./install.sh" };
    ctx.say(&format!(
        "{} (1038:{}), firmware {}, {}, {} keys with sensors",
        kb.model,
        kb.product,
        kb.firmware,
        kb.node,
        rows.len()
    ));
    if kb.changes == Changes::Experimental {
        ctx.say(&experimental_note(&kb.model));
    } else if !kb.writable() {
        ctx.say("Read-only on this model for now: key depth and everything built on it works, changing its settings doesn't yet.");
    }
    ctx.say(&format!("Virtual controller, mouse, keystrokes: {}", access(ctx.uinput)));
    ctx.say(&format!("Stopping mapped keys from typing:      {}", access(ctx.key_nodes)));
    ctx.say(&format!("OLED ACTUATION ICON setting:           {}", if icon { "on" } else { "off" }));
    let described: Vec<String> = pairs.iter().map(describe_pair).collect();
    let pairs_text = if described.is_empty() { "no pairs".to_owned() } else { described.join(", ") };
    ctx.say(&format!("Rapid tap:                             {}, {pairs_text}", if rapid_on { "on" } else { "off" }));
    ctx.say("");
    ctx.say(&format!(
        "{:8}{:>6}{:>7}{:>9}{:>6}{:>7}   (mm; rapid is rapid trigger's distance, when it's on)",
        "key", "now", "press", "release", "mode", "rapid"
    ));
    for (key, _, mm, mode, distance) in &rows {
        let (point, _) = settings.iter().find(|(k, _)| k == key).map(|(_, v)| *v).expect("every key has settings");
        let rapid = match distance {
            Some(d) if *mode == RAPID_TRIGGER_MODE && *d != 0.0 => format!("{d:.1}"),
            _ => String::new(),
        };
        ctx.say(&format!("{key:8}{mm:6.1}{:7.2}{:9.2}{mode:6}{rapid:>7}", point.press, point.release));
    }
    Ok(0)
}
