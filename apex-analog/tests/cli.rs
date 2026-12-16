//! Every command line recorded from the Python version (before it was removed) must send the same reports, print the
//! same output, return the same status and leave the same files here.

use apex_analog::cli::{Context, main_with};
use apex_analog::config::Paths;
use apex_analog::holder::{KeyGrab, Process, Recorded};
use apex_analog::inputs::{Audio, CarData, Inputs, Stats};
use apex_analog::mapping::{MacroEvent, play_macro};
use apex_analog::midi::MidiOut;
use apex_analog::profile::KeySource;
use apex_analog::vdev::{SharedKeys, VirtualDevice};
use apex_analog::{Direct, Error, Keyboard, Link};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use steelmc_hid::uinput::Capabilities;
use steelmc_hid::{Replay, Transport, fixtures};

/// Car data packets, one list per read.
type Script = Rc<RefCell<Vec<Vec<(u8, f32, bool)>>>>;

/// What the virtual devices, the key grab, the MIDI port and commands did, in order, as the recording keeps it.
type Log = Arc<Mutex<Vec<Value>>>;

fn note(log: &Log, entry: Value) {
    log.lock().expect("log").push(entry);
}

/// The rest of the computer, as the recording scripted it.
struct ScriptedInputs {
    audio: [f64; 14],
    stats: Vec<(String, Vec<f64>)>,
    packets: Script,
    title: String,
    presses: Vec<Vec<&'static str>>,
    log: Log,
    made: u32,
    grab_error: Option<String>,
    recorded: Option<Vec<Recorded>>,
}

/// The key codes the stand-in keyboard had when the command lines were recorded.
const GRAB_KEYS: [u16; 16] = [1, 2, 3, 4, 5, 15, 16, 17, 18, 19, 30, 31, 32, 42, 57, 119];

struct FakeDevice {
    name: String,
    path: String,
    log: Log,
}

impl VirtualDevice for FakeDevice {
    fn emit(&mut self, kind: u16, code: u16, value: i32) {
        note(&self.log, json!(["emit", self.name, kind, code, value]));
    }
    fn path(&self) -> Option<String> {
        Some(self.path.clone())
    }
}

impl Drop for FakeDevice {
    fn drop(&mut self) {
        note(&self.log, json!(["destroy", self.name]));
    }
}

struct FakeGrab(Log);

impl KeyGrab for FakeGrab {
    fn capabilities(&mut self) -> BTreeSet<u16> {
        GRAB_KEYS.into_iter().collect()
    }
    fn grab(&mut self, _output: Option<SharedKeys>, _paused: Arc<AtomicBool>) -> bool {
        note(&self.0, json!(["grab"]));
        true
    }
}

impl Drop for FakeGrab {
    fn drop(&mut self) {
        note(&self.0, json!(["let go"]));
    }
}

struct FakeMidi(Log);

impl MidiOut for FakeMidi {
    fn address(&self) -> String {
        "128:0".to_owned()
    }
    fn note_on(&mut self, channel: u8, note_number: u8, velocity: u8) {
        note(&self.0, json!(["note_on", channel, note_number, velocity]));
    }
    fn note_off(&mut self, channel: u8, note_number: u8, velocity: u8) {
        note(&self.0, json!(["note_off", channel, note_number, velocity]));
    }
    fn key_pressure(&mut self, channel: u8, note_number: u8, pressure: u8) {
        note(&self.0, json!(["key_pressure", channel, note_number, pressure]));
    }
    fn controller(&mut self, channel: u8, number: u32, value: i32) {
        note(&self.0, json!(["controller", channel, number, value]));
    }
    fn channel_pressure(&mut self, channel: u8, pressure: i32) {
        note(&self.0, json!(["channel_pressure", channel, pressure]));
    }
    fn pitch_bend(&mut self, channel: u8, value: i32) {
        note(&self.0, json!(["pitch_bend", channel, value]));
    }
    fn close(&mut self) {
        note(&self.0, json!(["midi closed"]));
    }
}

/// A command or macro that has already finished.
struct Finished;

impl Process for Finished {
    fn done(&mut self) -> bool {
        true
    }
}

struct Levels([f64; 14]);

impl Audio for Levels {
    fn levels(&self) -> [f64; 14] {
        self.0
    }
}

/// Each reading's values in turn, the last one repeating.
struct Readings(Vec<(String, Vec<f64>)>);

impl Stats for Readings {
    fn read(&mut self, name: &str) -> f64 {
        match self.0.iter_mut().find(|(n, _)| n == name) {
            Some((_, values)) if values.len() > 1 => values.remove(0),
            Some((_, values)) => values[0],
            None => 0.0,
        }
    }
}

struct Packets(Script);

impl CarData for Packets {
    fn packets(&mut self) -> Vec<(u8, f32, bool)> {
        let mut script = self.0.borrow_mut();
        if script.is_empty() { Vec::new() } else { script.remove(0) }
    }
}

impl Inputs for ScriptedInputs {
    fn audio(&mut self) -> Box<dyn Audio> {
        Box::new(Levels(self.audio))
    }
    fn stats(&mut self) -> Box<dyn Stats> {
        Box::new(Readings(self.stats.clone()))
    }
    fn car_data(&mut self, _port: u16) -> Result<Box<dyn CarData>, String> {
        Ok(Box::new(Packets(Rc::clone(&self.packets))))
    }
    fn window_title(&mut self) -> Result<String, String> {
        Ok(self.title.clone())
    }
    fn key_events(&mut self) -> Option<Box<dyn KeySource>> {
        Some(Box::new(Scripted(self.presses.clone())))
    }
    fn device(
        &mut self,
        name: &str,
        ids: (u16, u16, u16, u16),
        caps: &Capabilities,
    ) -> Result<Box<dyn VirtualDevice>, Error> {
        self.made += 1;
        let abses: Vec<Value> = caps.abses.iter().map(|&(c, low, high)| json!([c, low, high])).collect();
        note(&self.log, json!(["create", name, [ids.0, ids.1, ids.2, ids.3], caps.keys, caps.rels, abses]));
        let path = format!("/dev/input/virtual{}", self.made);
        Ok(Box::new(FakeDevice { name: name.to_owned(), path, log: Arc::clone(&self.log) }))
    }
    fn key_grab(&mut self, blocked: &BTreeSet<u16>, pause_code: Option<u16>) -> Result<Box<dyn KeyGrab>, String> {
        if let Some(e) = &self.grab_error {
            return Err(e.clone());
        }
        note(&self.log, json!(["hold", blocked, pause_code]));
        Ok(Box::new(FakeGrab(Arc::clone(&self.log))))
    }
    fn midi(&mut self, name: &str) -> Result<Box<dyn MidiOut>, Error> {
        note(&self.log, json!(["midi", name]));
        Ok(Box::new(FakeMidi(Arc::clone(&self.log))))
    }
    fn run(&mut self, command: &str) -> Option<Box<dyn Process>> {
        note(&self.log, json!(["run", command]));
        Some(Box::new(Finished))
    }
    fn play(&mut self, keys: SharedKeys, events: Vec<MacroEvent>) -> Box<dyn Process> {
        play_macro(&keys, &events, |_| {}, &mut || false);
        Box::new(Finished)
    }
    fn record_macro(&mut self, stopped: &mut dyn FnMut() -> bool) -> Result<Option<Vec<Recorded>>, Error> {
        match &self.recorded {
            Some(events) => Ok(Some(events.clone())),
            None => apex_analog::holder::record_macro(Vec::new(), stopped),
        }
    }
}

fn floats(value: &Value) -> Vec<f64> {
    value.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()
}

fn packet(p: &Value) -> (u8, f32, bool) {
    let gear = u8::try_from(p[0].as_u64().expect("gear")).expect("gear");
    (gear, p[1].as_f64().expect("rpm") as f32, p[2].as_bool().expect("light"))
}

fn scripted_inputs(case: &Value, presses: Vec<Vec<&'static str>>, log: &Log) -> ScriptedInputs {
    let audio = floats(&case["audio"]);
    let packets: Vec<Vec<(u8, f32, bool)>> = case["packets"]
        .as_array()
        .map(|calls| calls.iter().map(|call| call.as_array().expect("packets").iter().map(packet).collect()).collect())
        .unwrap_or_default();
    ScriptedInputs {
        audio: std::array::from_fn(|i| audio.get(i).copied().unwrap_or(0.0)),
        stats: case["stats"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), floats(v))).collect())
            .unwrap_or_default(),
        packets: Rc::new(RefCell::new(packets)),
        title: case["title"].as_str().unwrap_or("").to_owned(),
        presses,
        log: Arc::clone(log),
        made: 0,
        grab_error: case["grab_error"].as_str().map(str::to_owned),
        recorded: case["recorded"].as_array().map(|events| {
            events
                .iter()
                .map(|e| {
                    let n = |i: usize| e[i].as_i64().expect("number");
                    (u16::try_from(n(0)).expect("code"), i32::try_from(n(1)).expect("value"), n(2).unsigned_abs())
                })
                .collect()
        }),
    }
}

type Kept = Arc<Mutex<Vec<Value>>>;

/// apex-oledd's socket: takes each message and answers it, keeping what it got.
fn oledd_stand_in(path: &Path) -> (Kept, std::os::unix::net::UnixListener) {
    use std::io::{BufRead, Write};
    let listener = std::os::unix::net::UnixListener::bind(path).expect("bind");
    let messages: Kept = Arc::default();
    let (kept, accepting) = (Arc::clone(&messages), listener.try_clone().expect("clone"));
    std::thread::spawn(move || {
        for connection in accepting.incoming() {
            let Ok(mut connection) = connection else { return };
            let mut line = String::new();
            if std::io::BufReader::new(&connection).read_line(&mut line).is_ok() && !line.is_empty() {
                kept.lock().expect("lock").push(serde_json::from_str(&line).expect("json"));
                let _ = connection.write_all(b"{\"ok\": true}\n");
            }
        }
    });
    (messages, listener)
}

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
            } else if path.is_file() {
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
    std::fs::create_dir_all(home.join("run")).expect("home");
    for (name, content) in case["files"].as_object().expect("files") {
        let path = home.join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, content.as_str().expect("text")).expect("write");
    }
}

/// What running one recorded command line left behind.
struct Ran {
    /// Its exit status, or what it panicked with.
    status: Result<i32, String>,
    err: Vec<u8>,
    /// How many of the scripted frames it read.
    frames: u32,
    replay: Rc<RefCell<Replay>>,
    log: Log,
}

/// Runs a recorded command line against its recording, in a home already prepared, with its output going to `out`.
fn run(case: &Value, home: &Path, out: &mut dyn std::io::Write) -> Ran {
    let text = |key: &str| case[key].as_str().unwrap_or_default().to_owned();
    let replay =
        Rc::new(RefCell::new(Replay::new(case["trace"].as_array().expect("trace").iter().map(fixtures::event))));
    let mut err = Vec::new();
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
    let read = Rc::clone(&frame);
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
    let log: Log = Arc::default();
    let status = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = Context {
            out,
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
            interrupted: Box::new(|| false), // the recording only ever stops at the end of its scripted keys
            inputs: Rc::new(RefCell::new(scripted_inputs(case, presses.clone(), &log))),
        };
        main_with(argv, &mut ctx)
    }))
    .map_err(|panic| panic.downcast_ref::<String>().cloned().unwrap_or_else(|| "panicked".to_owned()));
    Ran { status, err, frames: read.get(), replay, log }
}

fn check(case: &Value, home: &Path) -> Vec<String> {
    let text = |key: &str| case[key].as_str().unwrap_or_default().to_owned();
    prepare(case, home);
    let oledd = case["oledd"].is_array().then(|| oledd_stand_in(&home.join("run/apex-oledd.sock")));
    let mut out = Vec::new();
    let Ran { status, err, replay, log, .. } = run(case, home, &mut out);
    let mut problems = Vec::new();
    let status = match status {
        Ok(status) => status,
        Err(panic) => {
            problems.push(panic);
            return problems;
        }
    };
    let home_text = home.to_string_lossy().into_owned();
    let (out, err) = (
        String::from_utf8_lossy(&out).replace(&home_text, "$HOME"),
        String::from_utf8_lossy(&err).replace(&home_text, "$HOME"),
    );
    problems.extend(oledd.and_then(|(messages, listener)| oledd_differs(case, &messages, listener)));
    let devices = Value::Array(log.lock().expect("log").clone());
    if devices != case["devices"] {
        problems.push(format!("devices\n{devices}\nrecorded\n{}", case["devices"]));
    }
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
    problems.extend(files_differ(case, home));
    problems
}

/// How what apex-oledd got differs from the recording, if it does.
fn oledd_differs(case: &Value, messages: &Kept, listener: std::os::unix::net::UnixListener) -> Option<String> {
    drop(listener);
    let got = messages.lock().expect("lock").clone();
    (Value::Array(got.clone()) != case["oledd"]).then(|| {
        format!("apex-oledd got {} messages, recorded {}", got.len(), case["oledd"].as_array().map_or(0, Vec::len))
    })
}

/// How the files left behind differ from the recording's, if they do.
fn files_differ(case: &Value, home: &Path) -> Option<String> {
    let after: BTreeMap<String, String> = case["after"]
        .as_object()
        .expect("after")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().expect("text").to_owned()))
        .collect();
    let got = tree(home);
    if got != after {
        return Some(format!("files {got:?}\nrecorded {after:?}"));
    }
    None
}

/// The keyboard model a case ran against.
fn argv_product(case: &Value) -> &str {
    case["product"].as_str().unwrap_or("1640")
}

fn cases() -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cli.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("fixtures")).expect("json")
}

#[test]
fn every_recorded_command_line_matches_the_python_tool() {
    let cases = cases();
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

/// Takes this many bytes, then fails as a pipe does once whatever read it has gone.
struct Pipe(usize);

impl std::io::Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.0 == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        }
        let n = buf.len().min(self.0);
        self.0 -= n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn stream_stops_once_its_reader_goes_away() {
    // apex-analog stream | head -1 went on reading forever, printing nowhere; the Python stops with status 0.
    let case = cases().into_iter().find(|c| c["name"] == "stream").expect("the stream case");
    let home = std::env::temp_dir().join(format!("apex-analog-pipe-{}", std::process::id()));
    prepare(&case, &home);
    let ran = run(&case, &home, &mut Pipe(1));
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(ran.status, Ok(0));
    assert_eq!(ran.frames, 1, "it stopped at the first line it couldn't write");
    assert_eq!(String::from_utf8_lossy(&ran.err), "");
}
