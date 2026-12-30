use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::keyboard::device::{Call, KeyboardDevice, KeyboardError, Reading};
use steelmc_app::keyboard::screen::Screen;
use steelmc_app::other::input::at;
use steelmc_common::Json;

pub struct State {
    pub data: Value,
    pub bindings: Option<Json>,
    pub oled: Value,
    pub calls: Vec<Value>,
    pub fail: Option<String>,
    pub oled_fail: Option<String>,
}

pub type Shared = Arc<Mutex<State>>;

pub struct FakeKeyboard(pub Shared);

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
        // the recorder's report is noted before it fails; the tests' set_controller never fails, and keeps the setup
        if let Call::SetController(config, _) = call {
            state.calls.push(call.to_json());
            state.data["controller"] = config.clone();
            return Ok(String::new());
        }
        if let Call::Report(name) = call {
            state.calls.push(call.to_json());
            return state.fail.clone().map_or_else(|| Ok(format!("The {name} report.")), |f| Err(KeyboardError(f)));
        }
        if let Some(fail) = &state.fail {
            return Err(KeyboardError(fail.clone()));
        }
        state.calls.push(call.to_json());
        match call {
            Call::SetAppRules(rules, run) => {
                state.data["app_rules"] = rules.clone();
                if *run {
                    state.data["jobs"] = json!([{"name": "lights", "on": true, "command": "auto", "age": "0 min"}]);
                }
            }
            Call::OpenWindows => {
                return match &state.data["windows_hidden"] {
                    Value::String(why) => Err(KeyboardError(why.clone())),
                    _ => Ok(state.data["open_windows"].to_string()),
                };
            }
            Call::Stop(job) if job == "auto" => state.data["jobs"] = json!([]),
            _ => {}
        }
        Ok(String::new())
    }

    fn stream_command(&self) -> Option<Vec<String>> {
        None
    }
}

pub struct FakeScreen(pub Shared);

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

pub fn device_step(state: &Shared, s: &Value, ordered: &Json) {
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

pub fn page(device: &Json) -> (steelmc_app::keyboard::KeyboardPage, Shared) {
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
    let keys = steelmc_app::runner::Runner::inline(Box::new(FakeKeyboard(state.clone())) as Box<dyn KeyboardDevice>);
    let screen = steelmc_app::runner::Runner::inline(Box::new(FakeScreen(state.clone())) as Box<dyn Screen>);
    let confirm = steelmc_app::ask::Confirm::Always(true);
    let mut page = steelmc_app::keyboard::KeyboardPage::new(keys, screen, confirm, None, Arc::new(|| {}));
    page.refresh();
    page.pump();
    (page, state)
}
