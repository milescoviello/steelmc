//! Every case recorded from gui.py's keyboard page (record_fixtures.py) must make the same calls and show the same
//! here. Bindings keep apex-analog's order, so they're read from the recording with the workspace's own Json.

mod support;

use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::ask::Confirm;
use steelmc_app::keyboard::device::{Call, KeyboardDevice, KeyboardError, Reading};
use steelmc_app::keyboard::plate::IRect;
use steelmc_app::keyboard::screen::Screen;
use steelmc_app::keyboard::{KeyboardPage, NameAsk};
use steelmc_app::other::input::at;
use steelmc_app::runner::Runner;
use steelmc_app::widgets::number::Spin;
use steelmc_common::Json;
use support::{arg_bool, arg_i64, arg_str, choice};

struct State {
    data: Value,
    bindings: Option<Json>,
    oled: Value,
    calls: Vec<Value>,
    fail: Option<String>,
    oled_fail: Option<String>,
}

type Shared = Arc<Mutex<State>>;

/// record_fixtures.py's Keyboard: the tests' keyboard, reports, and failures on demand.
struct FakeKeyboard(Shared);

impl KeyboardDevice for FakeKeyboard {
    fn read(&mut self) -> Result<Reading, KeyboardError> {
        let state = self.0.lock().unwrap();
        if let Some(fail) = &state.fail {
            return Err(KeyboardError(fail.clone()));
        }
        Ok((state.data.clone(), state.bindings.clone()))
    }

    fn call(&mut self, call: &Call) -> Result<String, KeyboardError> {
        let mut state = self.0.lock().unwrap();
        // the recorder's report is noted before it fails; every other call fails first
        if let Call::Report(name) = call {
            state.calls.push(call.to_json());
            return state.fail.clone().map_or_else(|| Ok(format!("The {name} report.")), |f| Err(KeyboardError(f)));
        }
        if let Some(fail) = &state.fail {
            return Err(KeyboardError(fail.clone()));
        }
        state.calls.push(call.to_json());
        Ok(String::new())
    }

    fn stream_command(&self) -> Option<Vec<String>> {
        None
    }
}

/// record_fixtures.py's Oled: apex-oledd's answers, and what it's asked.
struct FakeScreen(Shared);

impl FakeScreen {
    fn note(&self, call: Value) {
        self.0.lock().unwrap().calls.push(call);
    }
}

impl Screen for FakeScreen {
    fn frame(&mut self) -> Result<Value, KeyboardError> {
        let state = self.0.lock().unwrap();
        state.oled_fail.clone().map_or_else(|| Ok(state.oled.clone()), |f| Err(KeyboardError(f)))
    }

    fn set_mode(&mut self, mode: &str) -> Result<(), KeyboardError> {
        self.note(json!(["oled", "mode", mode]));
        Ok(())
    }

    fn toggle_power(&mut self) -> Result<(), KeyboardError> {
        self.note(json!(["oled", "power"]));
        Ok(())
    }

    fn show_message(&mut self, text: &str) -> Result<(), KeyboardError> {
        self.note(json!(["oled", "message", text]));
        Ok(())
    }
}

fn enabled(p: &KeyboardPage, own: bool) -> bool {
    p.content && own
}

fn caps(p: &KeyboardPage) -> Map<String, Value> {
    let cap = |name: &String, c: &steelmc_app::widgets::cap::Cap| {
        json!([c.detail, c.fill, c.marked, p.picked.contains(name), c.inert, c.tip, c.live_mm, c.fires_at])
    };
    p.caps.iter().map(|(name, c)| (name.clone(), cap(name, c))).collect()
}

fn changed(p: &KeyboardPage) -> Vec<Value> {
    if p.mode != "bindings" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in &p.changed {
        out.push(json!([line.text, ""]));
        if let Some((_, name, _)) = &line.remove {
            out.push(json!(["Remove", format!("Put {name} back to what it does out of the box on this layer")]));
        }
    }
    out
}

fn view(p: &KeyboardPage) -> Value {
    let picker = &p.bind_picker;
    let bindings_shown = p.mode == "bindings";
    let placeholder = p.shortcut_placeholder();
    let turn_off: Vec<Value> =
        p.turn_off.iter().map(|(name, command)| json!([format!("Turn off {name}"), command])).collect();
    let features: Map<String, Value> = p.features.iter().map(|(n, on)| (n.clone(), Value::Bool(*on))).collect();
    json!({
        "connection": p.connection, "firmware": p.firmware, "retry": p.retry, "content": p.content,
        "save": p.save_enabled, "status": [p.status.text, p.status.kind], "caps": caps(p),
        "selection": p.selection_label, "set_depth": [p.set_depth_text, enabled(p, p.pick_enabled)],
        "rapid": [enabled(p, p.pick_enabled), enabled(p, p.pick_enabled), p.rapid_distance],
        "depth": [p.depth, p.depth_label()],
        "rapid_tap": [p.rapid_tap, enabled(p, p.rapid_tap_enabled), p.rapid_tap_tip, enabled(p, p.rapid_tap_enabled), p.rapid_pairs],
        "report": p.report, "mode": p.mode, "bindings_mode": [enabled(p, p.bindings_enabled), p.bindings_tip],
        "bind": [p.bind_title, p.bind_layer.qt_index(), p.bind_other.qt_index(), bindings_shown && p.deep_row,
                 p.deep_depth.qt_index(), enabled(p, p.deep_set_enabled), enabled(p, p.bind_apply_enabled),
                 enabled(p, p.bind_apply_enabled), p.bind_note, enabled(p, p.bind_undo_enabled)],
        "bind_picker": [picker.kind.value(), picker.keys, picker.mouse_number.value(), picker.media.value()],
        "changed": [p.changed_title, changed(p)], "ss_color": p.ss_color,
        "effect": [p.effect.qt_index(), p.effect_color, enabled(p, p.effect_has_color())], "features": features,
        "jobs": [p.jobs_label, p.turn_off.is_empty(), turn_off], "presets": choice(&p.preset),
        "shortcut": [p.shortcut_key, p.shortcut_kind.qt_index(), p.shortcut_value, placeholder, !placeholder.is_empty(),
                     enabled(p, p.shortcut_save_enabled), enabled(p, p.shortcut_remove_enabled), p.shortcut_list],
        "screen": [p.screen_state, p.screen_mode.qt_index(), p.screen_power, enabled(p, p.screen_enabled), p.screen_fb],
        "controller": [p.controller_on, p.controller_config],
    })
}

/// A point on the plate: a key's centre, or [x, y].
fn point(p: &KeyboardPage, at: &Value) -> (i32, i32) {
    match at.as_str() {
        Some(name) => {
            let i = p.caps.iter().position(|(n, _)| n == name).expect("a key");
            let rect: IRect = p.geometry[i];
            rect.center()
        }
        None => (at[0].as_i64().unwrap() as i32, at[1].as_i64().unwrap() as i32),
    }
}

fn drag(p: &mut KeyboardPage, points: &[Value]) {
    p.begin_drag(point(p, &points[0]));
    for at in &points[1..] {
        let to = point(p, at);
        p.continue_drag(to);
    }
    p.end_drag();
}

const RAPID: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };

/// What one recorded step does: what Qt does for the widget, then the handler its signal reaches. `ordered` is the
/// same step read with the workspace's Json, for bindings in their own order.
fn step(p: &mut KeyboardPage, state: &Shared, s: &Value, ordered: &Json) {
    let name = s[0].as_str().expect("a step name");
    match name {
        "refresh" | "retry" => p.refresh(),
        "data" | "info" | "fail" | "oled" | "oled_fail" => device_step(state, s, ordered),
        "confirm" => p.confirm = Confirm::Always(arg_bool(s, 1)),
        "name" => p.name_ask = NameAsk::Always(arg_str(s, 1), arg_bool(s, 2)),
        "pick" if s[1].is_null() => p.pick(None),
        "pick" => {
            let names: Vec<String> = s[1].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_owned()).collect();
            p.pick(Some(&names.iter().map(String::as_str).collect::<Vec<_>>()));
        }
        "cap" if p.content => p.toggle(&arg_str(s, 1)),
        "drag" => drag(p, s[1].as_array().unwrap()),
        "depth" => {
            let index = arg_i64(s, 1).clamp(0, 19) as usize;
            if index != p.depth {
                p.depth = index;
                p.depth_shown();
            }
        }
        "rapid_distance" => p.rapid_distance = RAPID.fit(s[1].as_f64().unwrap()),
        "rapid_pairs" => p.rapid_pairs = arg_str(s, 1),
        "report" => p.show_report(&arg_str(s, 1)),
        _ => step_panels(p, s),
    }
}

fn device_step(state: &Shared, s: &Value, ordered: &Json) {
    let mut state = state.lock().unwrap();
    match s[0].as_str().unwrap() {
        "data" => {
            for (key, value) in s[1].as_object().unwrap() {
                if key == "bindings" {
                    let kept = at(list_item(ordered, 1), "bindings").clone();
                    state.bindings = Some(kept).filter(|b| *b != Json::Null);
                } else {
                    state.data[key] = value.clone();
                }
            }
        }
        "info" => {
            for (key, value) in s[1].as_object().unwrap() {
                state.data["info"][key] = value.clone();
            }
        }
        "fail" => state.fail = s[1].as_str().map(str::to_owned),
        "oled" => {
            for (key, value) in s[1].as_object().unwrap() {
                state.oled[key] = value.clone();
            }
        }
        _ => state.oled_fail = s[1].as_str().map(str::to_owned),
    }
}

fn list_item(list: &Json, i: usize) -> &Json {
    list.as_list().and_then(|items| items.get(i)).expect("a step argument")
}

fn step_panels(p: &mut KeyboardPage, s: &Value) {
    let on = |own: bool| p.content && own;
    match s[0].as_str().unwrap() {
        "set_depth" if on(p.pick_enabled) => p.apply_actuation(),
        "rapid_on" if on(p.pick_enabled) => p.apply_rapid(true),
        "rapid_off" if on(p.pick_enabled) => p.apply_rapid(false),
        "rapid_tap" if on(p.rapid_tap_enabled) => {
            p.rapid_tap = !p.rapid_tap;
            p.apply_rapid_tap();
        }
        "rapid_tap_set" if on(p.rapid_tap_enabled) => p.apply_rapid_tap(),
        "mode" if arg_str(s, 1) == "actuation" || on(p.bindings_enabled) => p.set_mode(&arg_str(s, 1)),
        "layer" if p.bind_layer.pick(&arg_str(s, 1)) => p.layer_changed(),
        "other" => {
            p.bind_other.pick(&s[1].as_str().map(str::to_owned));
            p.other_picked();
        }
        "kind" => drop(p.bind_picker.kind.pick(&arg_str(s, 1))),
        "keys" => p.bind_picker.keys = arg_str(s, 1),
        "media" => drop(p.bind_picker.media.pick(&arg_str(s, 1))),
        "bind_apply" if on(p.bind_apply_enabled) => p.apply_binding(),
        "bind_reset" if on(p.bind_apply_enabled) => p.reset_binding(),
        "deep_depth" => drop(p.deep_depth.pick(&s[1].as_f64().unwrap())),
        "deep_set" if on(p.deep_set_enabled) => p.apply_deep(),
        "bind_undo" if on(p.bind_undo_enabled) => p.undo_bindings(),
        "remove_binding" => {
            let wanted = arg_str(s, 1);
            let line = p.changed.iter().find_map(|c| c.remove.clone().filter(|(_, name, _)| name.contains(&wanted)));
            let (key, name, layer) = line.expect("a Remove for that key");
            p.remove_binding(&key, &name, &layer);
        }
        "ss_lights" => p.sync_ss_lights(),
        "ss_color" => p.ss_color_picked(&arg_str(s, 1)),
        _ => step_lighting(p, s),
    }
}

fn step_lighting(p: &mut KeyboardPage, s: &Value) {
    let on = |own: bool| p.content && own;
    match s[0].as_str().unwrap() {
        "effect" => {
            let index = Some(arg_i64(s, 1) as usize);
            if p.effect.index != index {
                p.effect.index = index;
                p.effect_picked();
            }
        }
        "effect_color" => p.effect_color = arg_str(s, 1),
        "apply_effect" => p.apply_effect(),
        "feature" => {
            let name = arg_str(s, 1);
            let feature = p.features.iter_mut().find(|(n, _)| *n == name).expect("a feature");
            feature.1 = !feature.1;
            let now = feature.1;
            p.toggle_feature(&name, now);
        }
        "stop_job" => p.stop_job(&arg_str(s, 1)),
        "preset" => drop(p.preset.pick(&arg_str(s, 1))),
        "use_preset" => p.use_preset(),
        "save_preset" => p.save_preset(),
        "delete_preset" => p.delete_preset(),
        "shortcut_kind" => p.shortcut_kind.index = Some(arg_i64(s, 1) as usize),
        "shortcut_value" => p.shortcut_value = arg_str(s, 1),
        "shortcut_save" if on(p.shortcut_save_enabled) => p.save_shortcut(),
        "shortcut_remove" if on(p.shortcut_remove_enabled) => p.remove_shortcut(),
        "poll_screen" => p.poll_screen(),
        "screen_mode" => {
            p.screen_mode.pick(&arg_str(s, 1));
            p.mode_picked();
        }
        "screen_power" if on(p.screen_enabled) => p.toggle_screen(),
        "screen_text" => p.screen_text = arg_str(s, 1),
        "screen_send" if on(p.screen_enabled) => p.send_message(),
        "depths" => p.show_depths(s[1].as_object().unwrap()),
        "save" if p.save_enabled => p.save(),
        "save" | "cap" | "set_depth" | "rapid_on" | "rapid_off" | "rapid_tap" | "rapid_tap_set" | "mode" | "layer"
        | "bind_apply" | "bind_reset" | "deep_set" | "bind_undo" | "shortcut_save" | "shortcut_remove"
        | "screen_power" | "screen_send" => {}
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Json, start: &Map<String, Value>, case: &Value, ordered: &Json) -> Vec<String> {
    let keyboard = at(device, "keyboard");
    let mut data: Value = serde_json::from_str(&keyboard.dumps()).unwrap();
    data.as_object_mut().unwrap().remove("bindings");
    let state = Arc::new(Mutex::new(State {
        data,
        bindings: Some(at(keyboard, "bindings").clone()).filter(|b| *b != Json::Null),
        oled: serde_json::from_str(&at(device, "oled").dumps()).unwrap(),
        calls: Vec::new(),
        fail: None,
        oled_fail: None,
    }));
    let keys = Runner::inline(Box::new(FakeKeyboard(state.clone())) as Box<dyn KeyboardDevice>);
    let screen = Runner::inline(Box::new(FakeScreen(state.clone())) as Box<dyn Screen>);
    let mut page = KeyboardPage::new(keys, screen, Confirm::Always(true), None);
    page.refresh();
    page.pump();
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
fn every_recorded_keyboard_case() {
    let recording = support::load("keyboard.json");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keyboard.json");
    let ordered = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = at(&ordered, "cases").as_list().unwrap();
    let mut n = 0;
    support::check_all(&recording.cases, |case| {
        n += 1;
        run(at(&ordered, "device"), &recording.start, case, &cases[n - 1])
    });
}
