//! The fixtures the Python tools recorded: what each command line sent and received, printed and returned.

use crate::{Event, unhex};
use serde_json::Value;
use std::path::Path;

/// One recorded run of a tool.
#[derive(Clone, Debug)]
pub struct Case {
    pub name: String,
    pub argv: Vec<String>,
    /// What was typed at a prompt, if anything.
    pub input: Option<String>,
    pub trace: Vec<Event>,
    pub stdout: String,
    pub stderr: String,
    pub status: i32,
}

/// Every case in a fixtures file.
pub fn load(path: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    cases.iter().map(case).collect()
}

fn case(value: &Value) -> Case {
    let text = |key: &str| value[key].as_str().unwrap_or_else(|| panic!("{key} missing in {value}")).to_owned();
    Case {
        name: text("name"),
        argv: value["argv"].as_array().expect("argv").iter().map(|a| a.as_str().expect("argv").to_owned()).collect(),
        input: value["input"].as_str().map(str::to_owned),
        trace: value["trace"].as_array().expect("trace").iter().map(event).collect(),
        stdout: text("stdout"),
        stderr: text("stderr"),
        status: i32::try_from(value["status"].as_i64().expect("status")).expect("status"),
    }
}

/// One step of a recorded trace: `["w", hex]`, `["r", hex]`, `["sf", hex]` or `["gf", request, reply]`.
pub fn event(value: &Value) -> Event {
    let step = value.as_array().unwrap_or_else(|| panic!("trace step {value}"));
    let bytes = |i: usize| unhex(step[i].as_str().expect("hex")).unwrap_or_else(|| panic!("hex in {value}"));
    match step[0].as_str() {
        Some("w") => Event::Write(bytes(1)),
        Some("r") => Event::Read(bytes(1)),
        Some("sf") => Event::SetFeature(bytes(1)),
        Some("gf") => {
            let request = bytes(1);
            Event::GetFeature { id: request[0], len: request.len(), reply: bytes(2) }
        }
        _ => panic!("unknown trace step {value}"),
    }
}
