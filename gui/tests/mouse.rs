//! Every case recorded from gui.py's mouse page (record_fixtures.py) must make the same calls and show the same here.

mod support;

use aerox::Error;
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::ask::Confirm;
use steelmc_app::mouse::{Call, MouseDevice, MousePage};
use steelmc_app::runner::Runner;
use support::{arg_bool, arg_i64, arg_str, choice};

#[derive(Default)]
struct State {
    data: Value,
    calls: Vec<Value>,
    fail: Option<Error>,
}

/// test_gui.py's FakeMouse: hands out its data, records calls, and fails when told to.
struct FakeMouse(Arc<Mutex<State>>);

impl FakeMouse {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().expect("one test at a time")
    }

    fn failing(&self) -> Result<(), Error> {
        self.state().fail.clone().map_or(Ok(()), Err)
    }
}

impl MouseDevice for FakeMouse {
    fn read(&mut self) -> Result<Value, Error> {
        self.failing()?;
        Ok(self.state().data.clone())
    }

    fn battery(&mut self) -> Result<Value, Error> {
        self.failing()?;
        Ok(self.state().data["battery"].clone())
    }

    fn call(&mut self, call: &Call) -> Result<Value, Error> {
        self.failing()?;
        let mut state = self.state();
        state.calls.push(call.to_json());
        Ok(if *call == Call::Buttons { state.data["buttons"].clone() } else { Value::Null })
    }

    fn undo(&mut self, backup: &Value) -> Result<(), Error> {
        self.state().calls.push(json!(["undo", [backup], {}]));
        Ok(())
    }
}

fn view(p: &MousePage) -> Value {
    let stages: Vec<Value> = (0..5)
        .map(|i| {
            let on = p.content && p.stage_used[i];
            json!([p.stage_checked == Some(i), on, p.stages[i], on])
        })
        .collect();
    let caps: Map<String, Value> = p
        .caps
        .iter()
        .map(|(name, cap)| (name.clone(), json!([cap.detail, cap.marked, p.selected.as_deref() == Some(name)])))
        .collect();
    json!({
        "connection": p.connection, "firmware": p.firmware, "battery": p.battery,
        "meter": [p.meter.0, p.meter.1, p.meter.2], "retry": p.retry, "content": p.content,
        "status": [p.status.text, p.status.kind], "stages": stages, "stage_count": choice(&p.stage_count),
        "polling": choice(&p.polling), "sleep": choice(&p.sleep), "low_power": p.low_power,
        "brightness": p.brightness, "idle_brightness": p.idle_brightness, "idle_timeout": choice(&p.idle_timeout),
        "smart": p.smart, "reactive": p.reactive, "reactive_random": p.reactive_random,
        "reactive_color": p.reactive_color, "zones": p.zones, "caps": caps, "editing": p.editing,
        "bind": [p.bind_text, p.content && p.bind_enabled], "default": p.content && p.default_enabled,
        "picker": [p.picker.kind.value(), p.picker.keys, p.picker.mouse_number.value(), p.picker.media.value()],
        "save": p.save_enabled, "undo": p.undo_enabled,
    })
}

fn set_flag(flag: &mut bool, on: bool) -> bool {
    let changed = *flag != on;
    *flag = on;
    changed
}

/// What one recorded step does: what Qt does for the widget, then the handler its signal reaches.
fn step(p: &mut MousePage, state: &Arc<Mutex<State>>, s: &Value) {
    let top = aerox::protocol::DPI_LEVELS.len() as i64 * 100;
    match s[0].as_str().expect("a step name") {
        "refresh" | "retry" => p.refresh(),
        "poll" => p.poll(),
        "wait_timers" => p.fire_timers(None),
        "fail" => {
            let message = arg_str(s, 2);
            state.lock().unwrap().fail = match s[1].as_str() {
                Some("unreachable") => Some(Error::Unreachable(message)),
                Some(_) => Some(Error::Message(message)),
                None => None,
            };
        }
        "data" => {
            let mut state = state.lock().unwrap();
            for (key, value) in s[1].as_object().unwrap() {
                state.data[key] = value.clone();
            }
        }
        "confirm" => p.confirm = Confirm::Always(arg_bool(s, 1)),
        "spin" => {
            let (i, value) = (arg_i64(s, 1) as usize, arg_i64(s, 2).clamp(100, top));
            if p.stages[i] != value {
                p.stages[i] = value;
                p.dpi_changed();
            }
        }
        "stage" => p.stage_picked(arg_i64(s, 1) as usize),
        "stage_count" => {
            let index = Some(arg_i64(s, 1) as usize - 1);
            if p.stage_count.index != index {
                p.stage_count.index = index;
                p.count_changed();
            }
        }
        _ => step_more(p, s),
    }
}

fn step_more(p: &mut MousePage, s: &Value) {
    match s[0].as_str().expect("a step name") {
        "polling" if p.polling.pick(&arg_i64(s, 1)) => p.polling_changed(),
        "sleep" if p.sleep.pick(&arg_i64(s, 1)) => p.sleep_changed(),
        "low_power" if set_flag(&mut p.low_power, arg_bool(s, 1)) => p.low_power_changed(),
        "brightness" | "idle_brightness" => {
            let slider = if s[0] == "brightness" { &mut p.brightness } else { &mut p.idle_brightness };
            let value = arg_i64(s, 1).clamp(0, 15);
            if *slider != value {
                *slider = value;
                p.lighting_changed();
            }
        }
        "idle_timeout" if p.idle_timeout.pick(&arg_i64(s, 1)) => p.lighting_changed(),
        "smart" if set_flag(&mut p.smart, arg_bool(s, 1)) => p.lighting_changed(),
        "reactive" if set_flag(&mut p.reactive, arg_bool(s, 1)) => p.reactive_changed(),
        "reactive_random" if set_flag(&mut p.reactive_random, arg_bool(s, 1)) => p.reactive_changed(),
        "reactive_color" => {
            p.reactive_color = arg_str(s, 1);
            p.reactive_changed();
        }
        "zone" => p.zone_picked(arg_i64(s, 1) as usize, &arg_str(s, 2)),
        "clear_zones" if p.content => p.clear_zone_colors(),
        "cap" if p.content => p.select_button(&arg_str(s, 1)),
        "kind" => drop(p.picker.kind.pick(&arg_str(s, 1))),
        "keys" => p.picker.keys = arg_str(s, 1),
        "mouse_number" => drop(p.picker.mouse_number.pick(&arg_str(s, 1))),
        "media" => drop(p.picker.media.pick(&arg_str(s, 1))),
        "bind" if p.content && p.bind_enabled => p.bind(),
        "default" if p.content && p.default_enabled => p.reset_button(),
        "save" if p.save_enabled => p.save(),
        "undo" if p.undo_enabled => p.undo(),
        "polling" | "sleep" | "low_power" | "idle_timeout" | "smart" | "reactive" | "reactive_random"
        | "clear_zones" | "cap" | "bind" | "default" | "save" | "undo" => {}
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Value, start: &Map<String, Value>, case: &Value) -> Vec<String> {
    let state = Arc::new(Mutex::new(State { data: device.clone(), ..State::default() }));
    let mut page = MousePage::new(Runner::inline(Box::new(FakeMouse(state.clone()))), Confirm::Always(true));
    page.refresh();
    page.pump();
    let mut shown = start.clone();
    let mut problems = Vec::new();
    for (i, recorded) in case["steps"].as_array().unwrap().iter().enumerate() {
        if i > 0 {
            step(&mut page, &state, &recorded["step"]);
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
fn every_recorded_mouse_case() {
    let recording = support::load("mouse.json");
    support::check_all(&recording.cases, |case| run(&recording.device, &recording.start, case));
}
