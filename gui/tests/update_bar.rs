//! Every case recorded from gui.py's update bar (record_fixtures.py) must ask for the same and show the same here.

mod support;

use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use steelmc_app::runner::Runner;
use steelmc_app::update::{Running, UpdateBar, Updates};
use support::{arg_i64, arg_str};

#[derive(Default)]
struct State {
    found: Option<String>,
    calls: Vec<Value>,
}

/// What the check finds, as the recording's steps set it.
struct Found(Arc<Mutex<State>>);

impl Updates for Found {
    fn check(&mut self) -> Option<String> {
        self.0.lock().unwrap().found.clone()
    }
}

/// steelmc-update started, and never finished on its own: the steps say when.
struct Started;

impl Running for Started {
    fn exit_status(&mut self) -> Option<Option<i32>> {
        None
    }
}

fn bar(state: &Arc<Mutex<State>>) -> UpdateBar {
    let (dismissed, started) = (state.clone(), state.clone());
    UpdateBar::new(
        Runner::inline(Box::new(Found(state.clone()))),
        Box::new(move |version| dismissed.lock().unwrap().calls.push(json!(["dismiss", version]))),
        Box::new(move |args| {
            started.lock().unwrap().calls.push(json!(["start", args]));
            Ok(Box::new(Started))
        }),
    )
}

fn view(b: &UpdateBar) -> Value {
    json!({"shown": b.shown, "text": b.text, "update": [b.update_shown, b.update_enabled], "later": b.later})
}

fn step(b: &mut UpdateBar, state: &Arc<Mutex<State>>, s: &Value) {
    match s[0].as_str().expect("a step name") {
        "found" => state.lock().unwrap().found = Some(arg_str(s, 1)),
        "look" => b.look(),
        "not_now" => b.not_now(),
        "update" if b.update_enabled => b.start_update(),
        "finished" => b.finished(arg_i64(s, 1) as i32),
        other => panic!("no step called {other}"),
    }
}

fn run(start: &Map<String, Value>, case: &Value) -> Vec<String> {
    let state = Arc::new(Mutex::new(State::default()));
    let mut b = bar(&state);
    let mut shown = start.clone();
    let mut problems = Vec::new();
    for (i, recorded) in case["steps"].as_array().unwrap().iter().enumerate() {
        if i > 0 {
            step(&mut b, &state, &recorded["step"]);
            b.tick();
        }
        support::update(&mut shown, &recorded["view"]);
        let calls = std::mem::take(&mut state.lock().unwrap().calls);
        if Value::from(calls.clone()) != recorded["calls"] {
            problems.push(format!("step {i} {}: calls {calls:?}\n  recorded {}", recorded["step"], recorded["calls"]));
        }
        let differences = support::differences(&shown, &view(&b));
        if !differences.is_empty() {
            problems.push(format!("step {i} {}:\n{}", recorded["step"], differences.join("\n")));
        }
    }
    problems
}

#[test]
fn every_recorded_update_bar_case() {
    let recording = support::load("update_bar.json");
    support::check_all(&recording.cases, |case| run(&recording.start, case));
}
