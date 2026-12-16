//! Replaying what record_fixtures.py recorded from gui.py: each step's device calls, and what the page shows after it.
// Each test file uses its own part of this.
#![allow(dead_code)]

pub mod keys;

use serde_json::{Map, Value};

pub struct Recording {
    pub device: Value,
    /// What the page shows once it has loaded; each case's first view is only what differs from it.
    pub start: Map<String, Value>,
    pub cases: Vec<Value>,
}

pub fn load(name: &str) -> Recording {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut all: Value = serde_json::from_str(&text).expect("a recording is JSON");
    let start = all["start"].as_object().expect("a starting view").clone();
    Recording { device: all["device"].take(), start, cases: all["cases"].as_array().expect("cases").clone() }
}

/// Merge `changes` into `shown`, as each step records only what changed: whole values, except the keycap tables,
/// which record only the entries that changed.
pub fn update(shown: &mut Map<String, Value>, changes: &Value) {
    for (key, value) in changes.as_object().expect("a view") {
        match (shown.get_mut(key), value) {
            (Some(Value::Object(table)), Value::Object(_)) if NESTED.contains(&key.as_str()) => update(table, value),
            _ => {
                shown.insert(key.clone(), value.clone());
            }
        }
    }
}

const NESTED: [&str; 3] = ["caps", "features", "window"];

/// Every key where the page shows something other than the recording, with both; inside the keycap tables and the
/// controller window, every entry.
pub fn differences(want: &Map<String, Value>, got: &Value) -> Vec<String> {
    let got = got.as_object().expect("a view");
    let mut out = Vec::new();
    for (key, value) in want {
        match (got.get(key), value) {
            (Some(Value::Object(inner)), Value::Object(wanted)) if NESTED.contains(&key.as_str()) => {
                let inner = Value::Object(inner.clone());
                out.extend(differences(wanted, &inner).into_iter().map(|d| format!("  {key}.{}", d.trim_start())));
            }
            (shown, _) if shown != Some(value) => {
                out.push(format!("  {key}: shows {}\n  {key}: recorded {value}", shown.unwrap_or(&Value::Null)));
            }
            _ => {}
        }
    }
    for key in got.keys().filter(|k| !want.contains_key(*k)) {
        out.push(format!("  {key}: not in the recording"));
    }
    out
}

/// Runs every case, collecting each mismatch; panics with all of them at the end.
pub fn check_all(cases: &[Value], mut run: impl FnMut(&Value) -> Vec<String>) {
    let mut failed = Vec::new();
    for case in cases {
        let problems = run(case);
        if !problems.is_empty() {
            failed.push(format!("{}:\n{}", case["name"].as_str().unwrap_or("?"), problems.join("\n")));
        }
    }
    assert!(failed.is_empty(), "{} of {} cases differ:\n{}", failed.len(), cases.len(), failed.join("\n\n"));
}

/// A step's arguments, as the dispatcher wants them.
pub fn arg_str(step: &Value, i: usize) -> String {
    step[i].as_str().unwrap_or_default().to_owned()
}

pub fn arg_i64(step: &Value, i: usize) -> i64 {
    step[i].as_i64().unwrap_or_default()
}

pub fn arg_bool(step: &Value, i: usize) -> bool {
    step[i].as_bool().unwrap_or_default()
}

pub fn choice<T: PartialEq + Clone>(c: &steelmc_app::widgets::choice::Choice<T>) -> Value {
    serde_json::json!([c.qt_index(), c.texts()])
}
