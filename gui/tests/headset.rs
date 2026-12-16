//! Every case recorded from gui.py's headset page (record_fixtures.py) must make the same calls and show the same
//! here.

mod support;

use arctis::Error;
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::ask::Confirm;
use steelmc_app::headset::{Call, HeadsetDevice, HeadsetPage};
use steelmc_app::runner::Runner;
use support::{arg_bool, arg_i64, arg_str, choice};

#[derive(Default)]
struct State {
    data: Value,
    calls: Vec<Value>,
    fail: Option<String>,
}

/// test_gui.py's FakeHeadset: hands out its data, records calls, and fails when told to.
struct FakeHeadset(Arc<Mutex<State>>);

impl FakeHeadset {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().expect("one test at a time")
    }

    fn failing(&self) -> Result<(), Error> {
        self.state().fail.clone().map_or(Ok(()), |message| Err(Error(message)))
    }
}

impl HeadsetDevice for FakeHeadset {
    fn read(&mut self) -> Result<Value, Error> {
        self.failing()?;
        Ok(self.state().data.clone())
    }

    fn status(&mut self) -> Result<Value, Error> {
        Ok(self.read()?["status"].clone())
    }

    fn call(&mut self, call: &Call) -> Result<(), Error> {
        self.failing()?;
        self.state().calls.push(call.to_json());
        Ok(())
    }
}

fn view(p: &HeadsetPage) -> Value {
    let labels: Vec<String> = (0..10).map(|i| p.band_label(i)).collect();
    json!({
        "connection": p.connection, "firmware": p.firmware, "retry": p.retry, "content": p.content,
        "save": p.save_enabled, "status": [p.status.text, p.status.kind], "link": p.link, "battery": p.battery,
        "chatmix": p.chatmix, "mic_state": p.mic_state, "sidetone": choice(&p.sidetone), "mic": [p.mic, p.mic_label],
        "surround": p.surround, "sleep": choice(&p.sleep), "preset": choice(&p.preset), "bands": p.bands,
        "band_labels": labels,
    })
}

/// What one recorded step does: what Qt does for the widget, then the handler its signal reaches.
fn step(p: &mut HeadsetPage, state: &Arc<Mutex<State>>, s: &Value) {
    match s[0].as_str().expect("a step name") {
        "refresh" | "retry" => p.refresh(),
        "poll" => p.poll(),
        "fail" => state.lock().unwrap().fail = s[1].as_str().map(str::to_owned),
        "data" => {
            let mut state = state.lock().unwrap();
            for (key, value) in s[1].as_object().unwrap() {
                state.data[key] = value.clone();
            }
        }
        "confirm" => p.confirm = Confirm::Always(arg_bool(s, 1)),
        "sidetone" => {
            p.sidetone.pick(&arg_str(s, 1));
            p.sidetone_picked();
        }
        "mic" => {
            let value = arg_i64(s, 1).clamp(-25, 0);
            if p.mic != value {
                p.mic = value;
                p.mic_changed();
            }
            p.mic_picked();
        }
        "surround" => {
            p.surround = !p.surround;
            p.surround_picked();
        }
        "sleep" => {
            p.sleep.pick(&arg_i64(s, 1));
            p.sleep_picked();
        }
        "preset" => {
            p.preset.pick(&(arg_i64(s, 1) as u8));
            p.preset_picked();
        }
        "band" => p.bands[arg_i64(s, 1) as usize] = arg_i64(s, 2).clamp(-100, 100),
        "use_bands" => p.bands_picked(),
        "save" if p.save_enabled => p.save(),
        other => panic!("no step called {other}"),
    }
}

fn run(device: &Value, start: &Map<String, Value>, case: &Value) -> Vec<String> {
    let state = Arc::new(Mutex::new(State { data: device.clone(), ..State::default() }));
    let mut page = HeadsetPage::new(Runner::inline(Box::new(FakeHeadset(state.clone()))), Confirm::Always(true));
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
fn every_recorded_headset_case() {
    let recording = support::load("headset.json");
    support::check_all(&recording.cases, |case| run(&recording.device, &recording.start, case));
}
