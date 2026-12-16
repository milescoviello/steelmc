//! Every keyboard call recorded from the Python version (before it was removed) must send the same reports and give the
//! same result or error here; and every key name the app sends must be one this reads back as that key.

use apex_analog::bindings::{Record, parse_binding};
use apex_analog::keyboard::{Pair, Point, check_firmware};
use apex_analog::{Direct, Error, Keyboard, Keys};
use serde_json::Value;
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use steelmc_common::Json;
use steelmc_hid::{Replay, fixtures, hex};

type Board<'a> = Keyboard<Direct<&'a mut Replay>>;

fn json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => n.as_i64().map_or_else(|| Json::Float(n.as_f64().expect("a number")), Json::Int),
        Value::String(s) => Json::Str(s.clone()),
        Value::Array(items) => Json::List(items.iter().map(json).collect()),
        Value::Object(map) => Json::obj(map.iter().map(|(k, v)| (k.as_str(), json(v)))),
    }
}

fn kind(error: &Error) -> &'static str {
    match error {
        Error::Invalid(_) => "ValueError",
        Error::Apex(_) => "ApexError",
        Error::NotFound(_) => "NotFound",
        Error::AccessDenied(_) => "AccessDenied",
        Error::Disconnected(_) => "Disconnected",
        Error::Closed => "BrokenPipeError",
    }
}

fn keys(value: Option<&Value>) -> Keys {
    match value {
        None | Some(Value::Null) => Keys::All,
        Some(Value::String(text)) => Keys::Text(text.clone()),
        Some(Value::Array(items)) => Keys::List(items.iter().map(|k| k.as_str().expect("key").to_owned()).collect()),
        Some(other) => panic!("keys {other}"),
    }
}

fn int(value: &Value) -> i64 {
    value.as_i64().expect("an integer")
}

fn byte(value: &Value) -> u8 {
    u8::try_from(int(value)).expect("a byte")
}

fn binding(value: &Value) -> Record {
    let text = value.as_str().expect("binding").strip_prefix("binding:").expect("binding:...");
    parse_binding(text).expect("a binding the recorder could parse")
}

fn rgb(value: &Value) -> [u8; 3] {
    let v = value.as_array().expect("rgb");
    [byte(&v[0]), byte(&v[1]), byte(&v[2])]
}

fn per_key<T>(values: Vec<(&str, T)>, f: impl Fn(T) -> Json) -> Json {
    Json::obj(values.into_iter().map(|(k, v)| (k, f(v))))
}

fn point(p: Point) -> Vec<(&'static str, Json)> {
    vec![
        ("press", Json::Float(p.press)),
        ("release", Json::Float(p.release)),
        ("press_raw", Json::Int(p.press_raw.into())),
        ("release_raw", Json::Int(p.release_raw.into())),
    ]
}

fn record(r: Record) -> Json {
    Json::Str(hex(&r))
}

fn call(kb: &mut Board, name: &str, args: &[Value]) -> Result<Json, Error> {
    let arg = |i: usize| args.get(i);
    Ok(match name {
        "read" => per_key(kb.read(&keys(arg(0)))?, Json::Float),
        "raw" => per_key(kb.raw(&keys(arg(0)))?, |v| Json::Int(v.into())),
        "channels" => {
            Json::obj(kb.channels()?.into_iter().map(|(c, v)| (c.to_string(), Json::Int(v.into()))).collect::<Vec<_>>())
        }
        "actuation" => per_key(kb.actuation(&keys(arg(0)))?, |(p, mode)| {
            let mut fields = point(p);
            fields.push(("mode", Json::Int(mode.into())));
            Json::obj(fields)
        }),
        "actuation_icon" => Json::Bool(kb.actuation_icon()?),
        "active_slot" => Json::Int(kb.active_slot()?.into()),
        "set_actuation" => Json::Float(kb.set_actuation(&keys(arg(0)), args[1].as_f64().expect("mm"))?),
        "set_actuation_points" => {
            kb.set_actuation_points(&keys(arg(0)), byte(&args[1]), byte(&args[2]))?;
            Json::Null
        }
        "set_mode" => {
            kb.set_mode(&keys(arg(0)), byte(&args[1]))?;
            Json::Null
        }
        "rapid_distance" => per_key(kb.rapid_distance(&keys(arg(0)))?, Json::Float),
        "set_rapid_distance" => Json::Float(kb.set_rapid_distance(&keys(arg(0)), args[1].as_f64().expect("mm"))?),
        "rapid_tap" => {
            let (on, pairs) = kb.rapid_tap()?;
            let pairs = pairs.into_iter().map(|p| Json::List(vec![p.a.into(), p.b.into(), p.mode.into()])).collect();
            Json::obj([("on", Json::Bool(on)), ("pairs", Json::List(pairs))])
        }
        "set_rapid_tap" => {
            let on = arg(0).and_then(Value::as_bool);
            let pairs: Option<Vec<Pair>> = arg(1).and_then(Value::as_array).map(|pairs| {
                pairs
                    .iter()
                    .map(|p| {
                        let text = |i: usize| p[i].as_str().expect("pair").to_owned();
                        Pair { a: text(0), b: text(1), mode: text(2) }
                    })
                    .collect()
            });
            kb.set_rapid_tap(on, pairs.as_deref())?;
            Json::Null
        }
        _ => return change(kb, name, args),
    })
}

/// The calls about rapid tap, the deeper press, bindings, the layer, the wheel, colours and saving.
fn change(kb: &mut Board, name: &str, args: &[Value]) -> Result<Json, Error> {
    let arg = |i: usize| args.get(i);
    Ok(match name {
        "deep_actuation" => {
            per_key(kb.deep_actuation(&keys(arg(0)))?, |p| p.map_or(Json::Null, |p| Json::obj(point(p))))
        }
        "set_deep_actuation" => {
            kb.set_deep_actuation(&keys(arg(0)), args[1].as_f64())?;
            Json::Null
        }
        "bindings" => {
            let names: Option<Vec<String>> = arg(1)
                .map(|k| k.as_array().expect("keys").iter().map(|n| n.as_str().expect("key").to_owned()).collect());
            per_key(kb.bindings(int(&args[0]), names.as_deref())?, record)
        }
        "set_bindings" => {
            let changes: Vec<(String, Record)> =
                args[1].as_object().expect("changes").iter().map(|(k, v)| (k.clone(), binding(v))).collect();
            kb.set_bindings(byte(&args[0]), &changes)?;
            Json::Null
        }
        "layer_lights" => Json::List(kb.layer_lights()?.into_iter().map(|h| Json::Int(h.into())).collect()),
        "layer_light_color" => Json::List(kb.layer_light_color()?.iter().map(|&c| Json::Int(c.into())).collect()),
        "set_layer_light_color" => {
            kb.set_layer_light_color(rgb(&args[0]))?;
            Json::Null
        }
        "set_layer_lights" => {
            let hids: BTreeSet<u8> = args[0].as_array().expect("hids").iter().map(byte).collect();
            kb.set_layer_lights(&hids)?;
            Json::Null
        }
        "layer_key" => Json::Int(kb.layer_key()?.into()),
        "set_layer_key" => {
            kb.set_layer_key(args[0].as_str().expect("key"))?;
            Json::Null
        }
        "wheel" => {
            let (up, down) = kb.wheel(int(&args[0]))?;
            Json::List(vec![record(up), record(down)])
        }
        "set_wheel" => {
            kb.set_wheel(byte(&args[0]), binding(&args[1]), binding(&args[2]))?;
            Json::Null
        }
        "set_colors" => {
            let colors: Vec<(String, [u8; 3])> =
                args[0].as_object().expect("colors").iter().map(|(k, v)| (k.clone(), rgb(v))).collect();
            kb.set_colors(&colors)?;
            Json::Null
        }
        "set_all_colors" => {
            kb.set_all_colors(byte(&args[0]), byte(&args[1]), byte(&args[2]))?;
            Json::Null
        }
        "clear_colors" => {
            kb.clear_colors()?;
            Json::Null
        }
        "save_to_keyboard" => {
            kb.save_to_keyboard(int(&args[0]))?;
            Json::Null
        }
        other => panic!("no Rust call for {other}"),
    })
}

fn outcome(result: Result<Json, Error>) -> String {
    match result {
        Ok(value) => value.dumps(),
        Err(e) => format!("{}: {}", kind(&e), e.message()),
    }
}

fn expected(recorded: &Value) -> String {
    match recorded.get("error") {
        Some(kind) => format!("{}: {}", kind.as_str().expect("kind"), recorded["message"].as_str().expect("message")),
        None => json(&recorded["result"]).dumps(),
    }
}

fn check(case: &Value) -> Vec<String> {
    let text = |key: &str| case[key].as_str().expect("text").to_owned();
    let mut replay = Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event));
    let mut problems = Vec::new();
    let opened = catch_unwind(AssertUnwindSafe(|| {
        check_firmware(&text("firmware"))?;
        let mut kb = Keyboard::new(Direct::new(&mut replay, |_| {}), "/dev/fake", &text("firmware"), &text("product"))?;
        let opened = Json::obj([
            ("keys", Json::List(kb.keys.iter().map(|&k| Json::from(k)).collect())),
            ("model", Json::from(kb.model.as_str())),
            ("changes", Json::from(kb.changes.as_str())),
        ]);
        let mut calls = Vec::new();
        for recorded in case["calls"].as_array().expect("calls") {
            let name = recorded["call"].as_str().expect("call");
            let args = recorded["args"].as_array().expect("args");
            calls.push((name.to_owned(), outcome(call(&mut kb, name, args)), expected(recorded)));
        }
        Ok::<_, Error>((opened, calls))
    }));
    match opened {
        Err(panic) => problems.push(panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned())),
        Ok(Err(e)) => {
            let got = format!("{}: {}", kind(&e), e.message());
            if got != expected(&case["open"]) {
                problems.push(format!("opening: {got}\nrecorded: {}", expected(&case["open"])));
            }
        }
        Ok(Ok((opened, calls))) => {
            if opened.dumps() != expected(&case["open"]) {
                problems.push(format!("opening: {}\nrecorded: {}", opened.dumps(), expected(&case["open"])));
            }
            for (name, got, want) in calls {
                if got != want {
                    problems.push(format!("{name}: {got}\nrecorded: {want}"));
                }
            }
        }
    }
    if !replay.remaining().is_empty() {
        problems.push(format!("never sent or read: {} steps", replay.remaining().len()));
    }
    problems
}

#[test]
fn every_recorded_call_matches_the_python_tool() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    assert!(cases.len() >= 20, "only {} cases", cases.len());
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let problems = check(case);
            (!problems.is_empty()).then(|| format!("{}:\n{}", case["name"], problems.join("\n")))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}

/// The keys the app draws (tests/app_keys.json, which the app's own test checks against its plate): the ones it sends,
/// as it spells them, read back as themselves, one at a time and all together; the others aren't keys with a sensor.
#[test]
fn every_key_the_app_sends_reads_back_as_itself() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app_keys.json");
    let keys: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("app_keys.json")).expect("json");
    let sends: Vec<(&str, &str)> = keys["sends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| (pair[0].as_str().unwrap(), pair[1].as_str().unwrap()))
        .collect();
    assert_eq!(sends.len(), 61);
    for (name, arg) in &sends {
        assert_eq!(apex_analog::keys::key_names(&Keys::from(*arg)).unwrap(), Some(vec![*name]), "{arg}");
    }
    let all: Vec<&str> = sends.iter().map(|(_, arg)| *arg).collect();
    let names: Vec<&str> = sends.iter().map(|(name, _)| *name).collect();
    assert_eq!(apex_analog::keys::key_names(&Keys::from(all.join(",").as_str())).unwrap(), Some(names));
    for skipped in keys["skips"].as_array().unwrap() {
        assert!(apex_analog::keys::key_name(skipped.as_str().unwrap()).is_err(), "{skipped}");
    }
}
