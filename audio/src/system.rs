//! The real World: PipeWire's own tools, a `pipewire -c` process, the headset's dial, and the files under
//! $XDG_RUNTIME_DIR/steelmc-audio that say what's running.

use crate::mix::Mix;
use crate::runner::World;
use crate::settings::{self, Settings};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use steelmc_common::Json;
use steelmc_devices::System;
use steelmc_devices::definitions::Definitions;
use steelmc_devices::gear::Gear;
use steelmc_hid::Hidraw;

/// Where the running process keeps its PipeWire configuration, its process IDs and what it's doing.
pub fn runtime_dir() -> Result<PathBuf, String> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join("steelmc-audio"))
        .ok_or_else(|| "XDG_RUNTIME_DIR isn't set, so PipeWire can't be reached from here.".to_owned())
}

/// How PipeWire's tools are installed, for when one is missing.
const TOOLS: &str = "it comes with PipeWire (pipewire-bin on Debian and Ubuntu, pipewire-utils on Fedora)";

/// What a program printed, when it finishes in time with success.
pub fn output(program: &str, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} isn't installed: {TOOLS}."),
            _ => format!("couldn't run {program}: {e}"),
        })?;
    let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
    let out = std::thread::spawn(move || read_all(stdout.as_mut()));
    let err = std::thread::spawn(move || read_all(stderr.as_mut()));
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} didn't answer within {} s.", limit.as_secs()));
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    // pw-cli says what went wrong and still exits 0
    if status.success() && !err.contains("Error") && !out.starts_with("Error") {
        Ok(out)
    } else {
        Err(format!("{program} {}: {}", args.join(" "), err.trim()))
    }
}

fn read_all(pipe: Option<&mut impl Read>) -> String {
    let mut text = String::new();
    if let Some(pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}

/// This computer.
pub struct Real {
    pub dir: PathBuf,
    child: Option<Child>,
    devices: System,
    definitions: Definitions,
}

impl Real {
    pub fn new(dir: PathBuf) -> Real {
        Real { dir, child: None, devices: System::here(), definitions: Definitions::load() }
    }

    /// Ends a PipeWire process a runner that was killed left behind, so its outputs don't stay.
    pub fn end_leftover(&self) {
        let Some(pid) =
            std::fs::read_to_string(self.dir.join("pipewire.pid")).ok().and_then(|t| t.trim().parse::<u32>().ok())
        else {
            return;
        };
        let config = self.dir.join("pipewire.conf");
        let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        if String::from_utf8_lossy(&cmdline).contains(&*config.to_string_lossy()) {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
    }
}

impl World for Real {
    fn settings(&mut self) -> Result<Settings, String> {
        Settings::load(&settings::path())
    }

    fn dump(&mut self) -> Result<String, String> {
        output("pw-dump", &[], Duration::from_secs(5))
    }

    fn set_props(&mut self, node: u32, props: &str) -> Result<(), String> {
        output("pw-cli", &["set-param", &node.to_string(), "Props", props], Duration::from_secs(5)).map(|_| ())
    }

    fn start(&mut self, config: &str) -> Result<(), String> {
        let path = self.dir.join("pipewire.conf");
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(&path, config))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let child =
            Command::new("pipewire").arg("-c").arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).spawn().map_err(
                |e| match e.kind() {
                    std::io::ErrorKind::NotFound => format!("pipewire isn't installed: {TOOLS}."),
                    _ => format!("couldn't run pipewire: {e}"),
                },
            )?;
        let _ = std::fs::write(self.dir.join("pipewire.pid"), child.id().to_string());
        self.child = Some(child);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(self.dir.join("pipewire.pid"));
        let _ = std::fs::remove_file(self.dir.join("pipewire.conf"));
    }

    fn running(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    fn dial(&mut self, product: u16) -> Result<Option<Mix>, String> {
        let pid = format!("{product:04x}");
        let Some(covered) = self.definitions.find(&pid) else { return Ok(None) };
        let reports_dial = covered
            .family
            .get("status")
            .and_then(Json::as_list)
            .unwrap_or_default()
            .iter()
            .any(|read| read.get("fields").is_some_and(|f| f.get("game").is_some() && f.get("chat").is_some()));
        if !reports_dial {
            return Ok(None);
        }
        let status = Gear::open(&pid, covered, &self.devices, Hidraw::open, std::thread::sleep)
            .and_then(|mut gear| gear.status(covered.product))
            .map_err(|e| e.to_string())?;
        if status.get("connected") == Some(&Json::Bool(false)) {
            return Ok(None);
        }
        let percent =
            |key: &str| status.get(key).and_then(Json::as_i64).map(|v| u8::try_from(v.clamp(0, 100)).unwrap_or(0));
        match (percent("game"), percent("chat")) {
            (Some(game), Some(chat)) => Ok(Some(Mix { game, chat })),
            _ => Err(format!("the {} gave no ChatMix in its status", covered.name())),
        }
    }

    fn say(&mut self, line: &str) {
        eprintln!("steelmc-audio: {line}");
    }

    fn report(&mut self, state: &Value) {
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(self.dir.join("state.json"), state.to_string());
    }
}

/// The process ID of the runner, while one runs.
pub fn runner_pid(dir: &std::path::Path) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(dir.join("pid")).ok()?.trim().parse().ok()?;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    (name.trim() == "steelmc-audio").then_some(pid)
}
