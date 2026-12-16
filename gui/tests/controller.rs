//! Every case recorded from gui.py's Controller window (record_fixtures.py) must make the same calls and show the same
//! here.

mod support;

use serde_json::{Map, Value, json};
use steelmc_app::keyboard::KeyboardPage;
use steelmc_app::keyboard::pad::{CURVE, DEADZONE, FULL, Pad, PadAction};
use steelmc_app::keyboard::plate::key_label;
use steelmc_app::other::input::at;
use steelmc_common::Json;
use support::keys::{Shared, device_step};
use support::{arg_bool, arg_str};

fn pad_view(w: &Pad) -> Value {
    let caps: Map<String, Value> = w
        .board
        .caps
        .iter()
        .map(|(name, c)| (name.clone(), json!([c.detail, c.marked, w.board.picked.contains(name), c.inert, c.tip])))
        .collect();
    let table: Vec<Value> = w.table.iter().map(|(key, does)| json!([key_label(key), does])).collect();
    json!({
        "state": w.state, "run": [w.run_text, w.run_enabled], "picked": w.picked_label,
        "roles": [w.roles_enabled, w.roles_enabled, w.shared_enabled, w.type_again_enabled], "caps": caps,
        "table": table, "toggle": w.toggle.qt_index(), "colors": [w.toggle_on, w.toggle_off],
        "numbers": [w.deadzone, w.full, w.curve], "type_too": w.type_too, "rules": w.rules,
        "status": [w.status.text, w.status.kind],
    })
}

fn view(p: &KeyboardPage) -> Value {
    json!({"open": p.pad.is_some(), "window": p.pad.as_ref().map(pad_view), "status": [p.status.text, p.status.kind],
           "controller": [p.controller_on, p.controller_config]})
}

fn step(p: &mut KeyboardPage, state: &Shared, s: &Value, ordered: &Json) {
    let name = s[0].as_str().expect("a step name");
    if name == "open" {
        p.open_controller();
        return;
    }
    if name == "refresh" {
        p.refresh();
        return;
    }
    if ["data", "fail"].contains(&name) {
        device_step(state, s, ordered);
        return;
    }
    let w = p.pad.as_mut().expect("the window is open");
    let action = match name {
        "pick" => {
            let names: Vec<String> = s[1].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_owned()).collect();
            w.board.pick_only(&names);
            w.selection_changed();
            None
        }
        "role" if w.roles_enabled => Some(PadAction::Role(arg_str(s, 1))),
        "own_axis" if w.roles_enabled => Some(PadAction::OwnAxes),
        "shared_axis" if w.shared_enabled => Some(PadAction::SharedAxis),
        "type_again" if w.type_again_enabled => Some(PadAction::TypeAgain),
        "remove" => Some(PadAction::Remove(arg_str(s, 1))),
        "quick" => Some(PadAction::Quick(arg_str(s, 1))),
        "use_settings" => Some(PadAction::UseSettings),
        "apply_rules" => Some(PadAction::ApplyRules),
        "run" if w.run_enabled => Some(PadAction::Run),
        _ => {
            settings_step(w, s);
            None
        }
    };
    if let Some(action) = action {
        p.pad_action(action);
    }
}

fn settings_step(w: &mut Pad, s: &Value) {
    match s[0].as_str().unwrap() {
        "toggle" => drop(w.toggle.pick(&s[1].as_str().map(str::to_owned))),
        "on_color" => w.toggle_on = arg_str(s, 1),
        "off_color" => w.toggle_off = arg_str(s, 1),
        "deadzone" => w.deadzone = DEADZONE.fit(s[1].as_f64().unwrap()),
        "full" => w.full = FULL.fit(s[1].as_f64().unwrap()),
        "curve" => w.curve = CURVE.fit(s[1].as_f64().unwrap()),
        "type_too" => w.type_too = arg_bool(s, 1),
        "rules" => w.rules = arg_str(s, 1),
        "role" | "own_axis" | "shared_axis" | "type_again" | "run" => {}
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Json, start: &Map<String, Value>, case: &Value, ordered: &Json) -> Vec<String> {
    let (mut page, state) = support::keys::page(device);
    let mut shown = start.clone();
    let mut problems = Vec::new();
    let steps = at(ordered, "steps").as_list().unwrap();
    for (i, recorded) in case["steps"].as_array().unwrap().iter().enumerate() {
        if i > 0 {
            step(&mut page, &state, &recorded["step"], at(&steps[i], "step"));
            page.pump();
        }
        support::update(&mut shown, &recorded["view"]);
        let calls = std::mem::take(&mut state.lock().unwrap().calls);
        if Value::from(calls.clone()) != recorded["calls"] {
            problems.push(format!("step {i} {}: calls {calls:?}\n  recorded {}", recorded["step"], recorded["calls"]));
        }
        let differences = support::differences(&shown, &view(&page));
        if !differences.is_empty() {
            problems.push(format!("step {i} {}:\n{}", recorded["step"], differences.join("\n")));
        }
    }
    problems
}

#[test]
fn every_recorded_controller_case() {
    let recording = support::load("controller.json");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/controller.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = at(&ordered, "cases").as_list().unwrap();
    let mut n = 0;
    support::check_all(&recording.cases, |case| {
        n += 1;
        run(at(&ordered, "device"), &recording.start, case, &cases[n - 1])
    });
}
