//! The keyboard, through the apex-analog command, so its safety checks stay in one place and the daemon it runs
//! keeps working while the app is closed. Each change is a command; apex-analog does its own checks and read-backs.

use super::controller;
use super::plate::key_arg;
use super::words::parse_jobs;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use steelmc_common::{Json, py_g};

/// A message from apex-analog (or about running it) worth showing as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardError(pub String);

impl std::fmt::Display for KeyboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A read: info, jobs, presets, shortcuts and the controller setup, and the bindings (None from an apex-analog
/// without them) in apex-analog's own order.
pub type Reading = (Value, Option<Json>);

pub trait KeyboardDevice: Send {
    /// What the keyboard and apex-analog say.
    fn read(&mut self) -> Result<Reading, KeyboardError>;
    /// A change, or a report; what the command printed.
    fn call(&mut self, call: &Call) -> Result<String, KeyboardError>;
    /// The command that prints live key depths, one JSON line per frame, if there is one.
    fn stream_command(&self) -> Option<Vec<String>>;
}

/// What the page asks of the keyboard.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetActuation(Vec<String>, f64),
    SetRapid(Vec<String>, bool, Option<f64>),
    SetRapidTap(bool, Vec<String>),
    SetDeep(Vec<String>, f64),
    Bind(Vec<String>, String, String),
    RestoreBindings(Vec<(String, String, String)>),
    SyncSsLights,
    SetSsLightColor(String),
    AddShortcut(String, String, String),
    RemoveShortcut(String),
    Lights(Option<Vec<String>>, Option<String>),
    Start(String),
    Stop(String),
    UsePreset(String),
    SavePreset(String),
    DeletePreset(String),
    Save,
    Report(String),
    SetController(Value, bool),
}

impl Call {
    /// As `[method, args...]`, the way the recordings write calls.
    pub fn to_json(&self) -> Value {
        match self {
            Call::SetActuation(names, mm) => json!(["set_actuation", names, mm]),
            Call::SetRapid(names, on, distance) => json!(["set_rapid", names, on, distance]),
            Call::SetRapidTap(on, pairs) => json!(["set_rapid_tap", on, pairs]),
            Call::SetDeep(names, mm) => json!(["set_deep", names, mm]),
            Call::Bind(names, action, layer) => json!(["bind", names, action, layer]),
            Call::RestoreBindings(items) => {
                let items: Vec<Value> = items.iter().map(|(k, a, l)| json!([k, a, l])).collect();
                json!(["restore_bindings", items])
            }
            Call::SyncSsLights => json!(["sync_ss_lights"]),
            Call::SetSsLightColor(color) => json!(["set_ss_light_color", color]),
            Call::AddShortcut(key, kind, value) => json!(["add_shortcut", key, kind, value]),
            Call::RemoveShortcut(key) => json!(["remove_shortcut", key]),
            Call::Lights(args, color) => json!(["lights", args, color]),
            Call::Start(name) => json!(["start", name]),
            Call::Stop(name) => json!(["stop", name]),
            Call::UsePreset(name) => json!(["use_preset", name]),
            Call::SavePreset(name) => json!(["save_preset", name]),
            Call::DeletePreset(name) => json!(["delete_preset", name]),
            Call::Save => json!(["save"]),
            Call::Report(name) => json!(["report", name]),
            Call::SetController(config, run) => json!(["set_controller", config, run]),
        }
    }
}

/// The apex-analog command: on PATH, where install.sh puts it (an app started from a menu may not have ~/.local/bin
/// on PATH), or beside this program, as a build of this checkout or a package lays them out.
pub struct Analog {
    pub exe: Option<PathBuf>,
    /// Where the controller setup is kept.
    pub controller: PathBuf,
}

fn on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|p| is_program(p))
}

fn is_program(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|m| m.is_file() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0)
}

impl Analog {
    pub fn find() -> Analog {
        let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin/apex-analog"));
        let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("apex-analog")));
        let exe = on_path("apex-analog").or_else(|| [home, beside].into_iter().flatten().find(|p| is_program(p)));
        Analog { exe, controller: controller_path() }
    }

    fn run(&self, args: &[String], timeout: Duration) -> Result<String, KeyboardError> {
        let exe = self.exe.as_ref().filter(|exe| is_program(exe)).ok_or_else(|| {
            KeyboardError("apex-analog isn't installed, so the keyboard can't be reached.".to_owned())
        })?;
        let (status, out, err) = run_for(exe, args, timeout).map_err(|e| match e {
            Ran::Timeout => KeyboardError(format!("apex-analog {} didn't finish in {} s.", args[0], timeout.as_secs())),
            Ran::NoStart(e) => KeyboardError(format!("apex-analog couldn't start: {e}")),
        })?;
        if !status {
            let text = if err.is_empty() { &out } else { &err };
            let last = text.trim().lines().last().map(str::to_owned);
            return Err(KeyboardError(last.unwrap_or_else(|| format!("apex-analog {} failed.", args[0]))));
        }
        Ok(out)
    }

    fn run_args(&self, args: &[&str]) -> Result<String, KeyboardError> {
        self.run(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>(), Duration::from_secs(25))
    }
}

enum Ran {
    Timeout,
    NoStart(std::io::Error),
}

/// Runs a program with no input, waiting at most `timeout`: whether it succeeded, and what it printed.
fn run_for(exe: &std::path::Path, args: &[String], timeout: Duration) -> Result<(bool, String, String), Ran> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Ran::NoStart)?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Ran::Timeout);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    Ok((status.success(), out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}

fn key_args(names: &[String]) -> String {
    names.iter().map(|n| key_arg(n)).collect::<Vec<_>>().join(",")
}

/// The controller setup kept in this file, or the one apex-analog starts with.
fn kept_controller(path: &std::path::Path) -> Value {
    let kept = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok());
    controller::from_file(&kept.unwrap_or(Value::Null))
}

/// `~/.config/steelmc/controller.json`, or under $XDG_CONFIG_HOME.
pub fn controller_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    base.join("steelmc").join("controller.json")
}

impl Analog {
    /// Keys and text are saved as a macro named after the key, so editing one replaces it.
    fn add_shortcut(&self, key: &str, kind: &str, value: &str) -> Result<String, KeyboardError> {
        let name = key_arg(key);
        let output = match kind {
            "keys" | "text" => {
                let macro_name = format!("ss-{}", name.to_lowercase());
                let step = if kind == "keys" { value.to_uppercase() } else { format!("text:{value}") };
                self.run_args(&["macro", "add", &macro_name, &step])?;
                format!("macro:{macro_name}")
            }
            "command" => format!("run:{value}"),
            other => other.to_owned(),
        };
        self.run_args(&["shortcut", "add", &name, &output])
    }

    fn set_controller(&self, config: &Value, run: bool) -> Result<String, KeyboardError> {
        let path = &self.controller;
        let keep =
            |e: std::io::Error| KeyboardError(format!("Couldn't keep the controller setup in {}: {e}", path.display()));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(keep)?;
        }
        let text = serde_json::to_string_pretty(config).expect("a setup is JSON");
        std::fs::write(path.with_extension("json.tmp"), text).map_err(keep)?;
        std::fs::rename(path.with_extension("json.tmp"), path).map_err(keep)?;
        let keys = config["keys"].as_object().is_some_and(|k| !k.is_empty());
        if keys && run {
            let argv = controller::controller_args(config);
            return self.run(&argv, Duration::from_secs(25));
        }
        self.run_args(&["off", "map"])
    }
}

impl KeyboardDevice for Analog {
    fn read(&mut self) -> Result<Reading, KeyboardError> {
        let info: Value = serde_json::from_str(&self.run_args(&["info", "--json"])?)
            .map_err(|e| KeyboardError(format!("apex-analog info printed something this app can't read ({e}).")))?;
        let jobs: Vec<Value> = parse_jobs(&self.run_args(&["status"])?)
            .into_iter()
            .map(|j| json!({"name": j.name, "on": j.on, "command": j.command, "age": j.age}))
            .collect();
        let presets: Vec<String> = self
            .run_args(&["preset", "list"])?
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        // an apex-analog from before shortcuts or bindings: none of those, rather than no keyboard
        let parsed = |args: &[&str]| self.run_args(args).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let shortcuts = parsed(&["shortcut", "list", "--json"]).unwrap_or_else(|| json!({}));
        let bindings = self.run_args(&["bindings", "--json"]).ok().and_then(|t| Json::parse(&t).ok());
        let data = json!({"info": info, "jobs": jobs, "presets": presets, "shortcuts": shortcuts,
                          "controller": kept_controller(&self.controller)});
        Ok((data, bindings))
    }

    fn call(&mut self, call: &Call) -> Result<String, KeyboardError> {
        match call {
            Call::SetActuation(names, mm) => self.run_args(&["actuation", &key_args(names), &py_g(*mm)]),
            Call::SetRapid(names, on, distance) => self.set_rapid(names, *on, *distance),
            Call::SetRapidTap(on, pairs) => {
                let args: Vec<String> =
                    ["rapid-tap", on_off(*on)].iter().map(|s| (*s).to_owned()).chain(pairs.clone()).collect();
                self.run(&args, Duration::from_secs(25))
            }
            Call::SetDeep(names, mm) => self.run_args(&["actuation", &key_args(names), &py_g(*mm), "--deep"]),
            Call::Bind(names, action, layer) => {
                let items: Vec<_> = names.iter().map(|k| (k.clone(), action.clone(), layer.clone())).collect();
                self.bind_each(&items)
            }
            Call::RestoreBindings(items) => self.bind_each(items),
            Call::SyncSsLights => self.run_args(&["ss-lights", "sync"]),
            Call::SetSsLightColor(color) => self.run_args(&["ss-lights", "--color", color]),
            Call::AddShortcut(key, kind, value) => self.add_shortcut(key, kind, value),
            Call::RemoveShortcut(key) => self.run_args(&["shortcut", "remove", &key_arg(key)]),
            Call::Lights(args, color) => self.lights(args.as_deref(), color.as_deref()),
            Call::Start(name) => self.run_args(&[name]),
            Call::Stop(name) => self.run_args(&["off", name]),
            Call::UsePreset(name) => self.run_args(&["preset", "use", name]),
            Call::SavePreset(name) => self.run_args(&["preset", "save", name]),
            Call::DeletePreset(name) => self.run_args(&["preset", "delete", name]),
            Call::Save => self.run(&["save".to_owned(), "--yes".to_owned()], Duration::from_secs(40)),
            Call::Report(name) => {
                let text = self.run(std::slice::from_ref(name), Duration::from_secs(40))?;
                Ok(text.trim().split("\n\n").next().unwrap_or("").to_owned())
            }
            Call::SetController(config, run) => self.set_controller(config, *run),
        }
    }

    fn stream_command(&self) -> Option<Vec<String>> {
        let exe = self.exe.as_ref()?.to_string_lossy().into_owned();
        Some(vec![exe, "stream".to_owned(), "--hz".to_owned(), "60".to_owned()])
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

impl Analog {
    /// Rapid trigger: fire and let go again whenever the key moves this far, in mm, anywhere in its travel.
    fn set_rapid(&self, names: &[String], on: bool, distance: Option<f64>) -> Result<String, KeyboardError> {
        let mut args = vec!["rapid".to_owned(), key_args(names), on_off(on).to_owned()];
        if let Some(d) = distance.filter(|d| *d != 0.0) {
            args.extend(["--distance".to_owned(), py_g(d)]);
        }
        self.run(&args, Duration::from_secs(25))
    }

    fn bind_each(&self, items: &[(String, String, String)]) -> Result<String, KeyboardError> {
        for (key, action, layer) in items {
            self.run_args(&["bind", &key_arg(key), action, "--layer", layer])?;
        }
        Ok(String::new())
    }

    /// An effect's command and the pressed-key colour, or back to the normal lighting.
    fn lights(&self, args: Option<&[String]>, color: Option<&str>) -> Result<String, KeyboardError> {
        let Some(args) = args else { return self.run_args(&["lights", "--off"]) };
        let mut command = args.to_vec();
        if let Some(color) = color {
            command.extend(["--color".to_owned(), color.to_owned()]);
        }
        self.run(&command, Duration::from_secs(25))
    }
}
