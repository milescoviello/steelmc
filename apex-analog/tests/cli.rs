//! Every command line recorded from apex_analog.py (record_fixtures.py) must send the same reports, print the same
//! output, return the same status and leave the same files here.

use apex_analog::cli::{Context, main_with};
use apex_analog::config::Paths;
use apex_analog::profile::KeySource;
use apex_analog::{Direct, Keyboard, Link};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use steelmc_hid::{Replay, Transport, fixtures};

/// Presses of keys with no sensor, scripted one list per call, as the recording had them.
struct Scripted(Vec<Vec<&'static str>>);

impl KeySource for Scripted {
    fn presses(&mut self, _now: f64) -> Vec<&'static str> {
        if self.0.is_empty() { Vec::new() } else { self.0.remove(0) }
    }
}

/// The name of a key with no sensor, as the key tables spell it.
fn static_name(name: &str) -> &'static str {
    apex_analog::keys::NO_SENSOR
        .iter()
        .chain(&apex_analog::keys::NUMPAD)
        .map(|(n, _)| *n)
        .find(|n| *n == name)
        .unwrap_or_else(|| panic!("no key called {name}"))
}

/// One recording shared by every time a command opens the keyboard.
struct Shared(Rc<RefCell<Replay>>);

impl Transport for Shared {
    fn write(&mut self, report: &[u8]) -> std::io::Result<()> {
        self.0.borrow_mut().write(report)
    }
    fn read(&mut self, len: usize, timeout: Duration) -> std::io::Result<Option<Vec<u8>>> {
        self.0.borrow_mut().read(len, timeout)
    }
    fn set_feature(&mut self, report: &[u8]) -> std::io::Result<()> {
        self.0.borrow_mut().set_feature(report)
    }
    fn get_feature(&mut self, id: u8, len: usize) -> std::io::Result<Vec<u8>> {
        self.0.borrow_mut().get_feature(id, len)
    }
}

fn tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path.strip_prefix(root).expect("inside").to_string_lossy().into_owned();
                out.insert(name, std::fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// An empty home with the files the case started with.
fn prepare(case: &Value, home: &Path) {
    let _ = std::fs::remove_dir_all(home);
    std::fs::create_dir_all(home).expect("home");
    for (name, content) in case["files"].as_object().expect("files") {
        let path = home.join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, content.as_str().expect("text")).expect("write");
    }
}

fn check(case: &Value, home: &Path) -> Vec<String> {
    let text = |key: &str| case[key].as_str().unwrap_or_default().to_owned();
    prepare(case, home);
    let replay =
        Rc::new(RefCell::new(Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event))));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let typed = case["input"].as_str().map_or_else(|| text("stdin"), |t| format!("{t}\n"));
    let mut input = typed.as_bytes();
    let argv: Vec<String> = std::iter::once("apex-analog".to_owned())
        .chain(case["argv"].as_array().expect("argv").iter().map(|a| a.as_str().expect("arg").to_owned()))
        .collect();
    let shared = Rc::clone(&replay);
    let now = Rc::new(Cell::new(0.0));
    let (clock_now, frame_now) = (Rc::clone(&now), Rc::clone(&now));
    let step = case["clock_step"].as_f64().unwrap_or(0.0);
    let hz = case["hz"].as_f64().unwrap_or(60.0);
    let frames = u32::try_from(case["frames"].as_u64().unwrap_or(0)).expect("frames");
    let frame = Rc::new(Cell::new(0u32));
    let presses: Vec<Vec<&'static str>> = case["key_presses"]
        .as_array()
        .map(|calls| {
            calls
                .iter()
                .map(|names| {
                    names.as_array().expect("names").iter().map(|n| static_name(n.as_str().expect("name"))).collect()
                })
                .collect()
        })
        .unwrap_or_default();
    let status = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = Context {
            out: &mut out,
            err: &mut err,
            input: &mut input,
            paths: Paths { config: home.join("config"), state: home.join("state"), runtime: home.join("run") },
            open: Box::new(move || {
                let link: Box<dyn Link> = Box::new(Direct::new(Shared(Rc::clone(&shared)), |_| {}));
                Keyboard::new(link, "/dev/fake", "0416", argv_product(case))
            }),
            daemon: Box::new(|_| None),
            uinput: true,
            key_nodes: true,
            program: "/usr/bin/apex-analog".to_owned(),
            cwd: "/tmp".to_owned(),
            terminal: false,
            sleep: |_| {},
            clock: Box::new(move || {
                let t = clock_now.get();
                clock_now.set(t + step);
                t
            }),
            stopped: Box::new(move || {
                if frame.get() >= frames {
                    return true;
                }
                frame_now.set(f64::from(frame.get()) / hz);
                frame.set(frame.get() + 1);
                false
            }),
            key_events: Box::new(move || Some(Box::new(Scripted(presses.clone())) as Box<dyn KeySource>)),
        };
        main_with(argv, &mut ctx)
    }));
    let mut problems = Vec::new();
    let status = match status {
        Ok(status) => status,
        Err(panic) => {
            problems.push(panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned()));
            return problems;
        }
    };
    let (out, err) = (String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&err).into_owned());
    let recorded = i32::try_from(case["status"].as_i64().expect("status")).expect("status");
    if status != recorded {
        problems.push(format!("status {status}, recorded {recorded}"));
    }
    let loose = case["loose"].as_bool().unwrap_or(false);
    if !loose && out != text("stdout") {
        problems.push(format!("stdout\n{out}\nrecorded\n{}", text("stdout")));
    }
    if recorded != 2 && err != text("stderr") {
        problems.push(format!("stderr\n{err}\nrecorded\n{}", text("stderr")));
    }
    let left = replay.borrow().remaining().len();
    if left != 0 {
        problems.push(format!("{left} recorded steps never happened"));
    }
    let after: BTreeMap<String, String> = case["after"]
        .as_object()
        .expect("after")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().expect("text").to_owned()))
        .collect();
    let got = tree(home);
    if got != after {
        problems.push(format!("files {got:?}\nrecorded {after:?}"));
    }
    problems
}

/// The keyboard model a case ran against.
fn argv_product(case: &Value) -> &str {
    case["product"].as_str().unwrap_or("1640")
}

#[test]
fn every_recorded_command_line_matches_the_python_tool() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cli.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json");
    let home: PathBuf = std::env::temp_dir().join(format!("apex-analog-cli-{}", std::process::id()));
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let problems = check(case, &home);
            (!problems.is_empty()).then(|| format!("{}:\n{}", case["name"], problems.join("\n")))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&home);
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), cases.len(), failures.join("\n\n"));
}
