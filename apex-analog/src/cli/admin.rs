//! The daemon and its jobs, help, and starting at login.

use super::{Context, command_help};
use crate::daemon::{Daemon, Device};
use crate::remote::{OFF, QUIT, Remote, STATUS};
use crate::{Error, Keyboard};
use clap::ValueEnum;
use serde_json::Value;
use std::time::{Duration, Instant};
use steelmc_common::py_repr;

const HELP: &str = include_str!("help.txt");

/// What each long-running command occupies. Starting another in the same slot replaces it.
pub const SLOTS: [(&str, &str); 11] = [
    ("shortcuts", "shortcuts"),
    ("lights", "lights"),
    ("auto", "lights"),
    ("gamesense", "lights"),
    ("gamepad", "input"),
    ("map", "input"),
    ("midi", "input"),
    ("type", "input"),
    ("overlay", "overlay"),
    ("oled", "oled"),
    ("stream", "stream"),
];

pub fn slot_of(command: &str) -> Option<&'static str> {
    SLOTS.iter().find(|(c, _)| *c == command).map(|(_, slot)| *slot)
}

/// A setting turned on or off, or asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Setting {
    On,
    Off,
    Status,
}

/// Whether the daemon reads the keys less often while every key is at rest. It looks at this every few seconds.
pub fn idle_rate(ctx: &mut Context, action: Setting) -> Result<i32, Error> {
    let path = ctx.paths.config("daemon.json");
    let mut state = match crate::config::load_json(&path) {
        Ok(Value::Object(state)) => state,
        _ => serde_json::Map::new(),
    };
    if action != Setting::Status {
        state.insert("idle_rate".to_owned(), Value::Bool(action == Setting::On));
        crate::config::write_private(&path, &crate::config::to_json(&Value::Object(state.clone())))
            .map_err(|e| file_error(&path, &e))?;
    }
    let on = state.get("idle_rate").and_then(Value::as_bool).unwrap_or(false);
    ctx.say(if on {
        "On: once no key has moved for 2 s, the keys are read 10 times a second, and at full speed again from the \
         first one that moves. A press after a pause can be seen up to 0.1 s late."
    } else {
        "Off: the keys are read as fast as the programs following them ask, all the time."
    });
    Ok(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Autostart {
    On,
    Off,
    Status,
}

fn call_json(client: &mut Remote, op: u8, data: &[u8]) -> Result<Value, Error> {
    let reply = client.call(op, data)?;
    serde_json::from_slice(&reply).map_err(|e| Error::Apex(format!("The apex-analog daemon answered oddly: {e}")))
}

/// The daemon itself: owns the keyboard until asked to quit.
pub fn daemon(ctx: &mut Context) -> Result<i32, Error> {
    let program = std::env::current_exe().map_err(|e| Error::Apex(format!("Can't find this program: {e}")))?;
    let open = Box::new(|| Keyboard::open_direct().map(|kb| Box::new(kb) as Box<dyn Device>));
    let spawn = Box::new(move |argv: &[String]| {
        std::iter::once(program.to_string_lossy().into_owned()).chain(argv.iter().cloned()).collect()
    });
    let daemon = Daemon::new(ctx.paths.socket(), open, spawn, ctx.paths.config("daemon.json"));
    if !daemon.listen().map_err(|e| Error::Apex(format!("Can't listen on {}: {e}", ctx.paths.socket().display())))? {
        return Ok(0); // one is already running
    }
    daemon.start_saved_jobs();
    daemon.wait();
    daemon.shutdown();
    Ok(0)
}

pub fn status(ctx: &mut Context) -> Result<i32, Error> {
    let Some(mut client) = (ctx.daemon)(false) else {
        ctx.say("The daemon isn't running. Any apex-analog command starts it.");
        return Ok(0);
    };
    let status = call_json(&mut client, STATUS, &[])?;
    let keyboard = if status["keyboard"].as_bool().unwrap_or(false) {
        format!("connected, firmware {}", status["firmware"].as_str().unwrap_or(""))
    } else {
        "not connected yet".to_owned()
    };
    ctx.say(&format!("Daemon running, process {}. Keyboard: {keyboard}.", status["pid"]));
    let jobs = status["jobs"].as_object().cloned().unwrap_or_default();
    if jobs.is_empty() {
        ctx.say("Nothing else is on.");
    }
    let mut slots: Vec<(&String, &Value)> = jobs.iter().collect();
    slots.sort_by(|a, b| a.0.cmp(b.0));
    for (slot, job) in slots {
        let state = if job["running"].as_bool().unwrap_or(false) { "on" } else { "STOPPED" };
        let minutes = job["seconds"].as_u64().unwrap_or(0) / 60;
        let log = job["log"].as_str().unwrap_or("").trim();
        let label = job["label"].as_str().unwrap_or("");
        let extra = if log.is_empty() { String::new() } else { format!("\n           {log}") };
        ctx.say(&format!("{slot:11}{state:8}{label}  ({minutes} min){extra}"));
    }
    Ok(0)
}

pub fn off(ctx: &mut Context, name: &str) -> Result<i32, Error> {
    let Some(mut client) = (ctx.daemon)(false) else {
        ctx.say("The daemon isn't running, so nothing is on.");
        return Ok(0);
    };
    let status = call_json(&mut client, STATUS, &[])?;
    let slots: Vec<String> = if name == "all" {
        status["jobs"].as_object().map(|jobs| jobs.keys().cloned().collect()).unwrap_or_default()
    } else {
        vec![slot_of(name).unwrap_or(name).to_owned()]
    };
    let mut found = Vec::new();
    for slot in slots {
        if call_json(&mut client, OFF, slot.as_bytes())?["found"].as_bool().unwrap_or(false) {
            found.push(slot);
        }
    }
    ctx.say(&match (found.is_empty(), name == "all") {
        (true, _) => format!("{name} wasn't on."),
        (false, false) => format!("Turned off {name}."),
        (false, true) => format!("Turned off: {}", found.join(" ")),
    });
    Ok(0)
}

pub fn stop(ctx: &mut Context) -> Result<i32, Error> {
    let Some(mut client) = (ctx.daemon)(false) else {
        ctx.say("Nothing to stop.");
        return Ok(0);
    };
    match client.call(QUIT, &[]) {
        Ok(_) | Err(Error::Apex(_)) => {}
        Err(e) => return Err(e),
    }
    drop(client);
    let deadline = Instant::now() + Duration::from_secs(5);
    while ctx.paths.socket().exists() && Instant::now() < deadline {
        (ctx.sleep)(Duration::from_millis(50));
    }
    ctx.say(
        "Stopped the daemon and everything it was running. Your normal lighting is back. Any apex-analog command starts \
         it again.",
    );
    Ok(0)
}

pub fn help(ctx: &mut Context, topic: Option<&str>) -> Result<i32, Error> {
    let Some(topic) = topic else {
        let _ = write!(ctx.out, "{HELP}");
        return Ok(0);
    };
    let text = command_help(topic).ok_or_else(|| {
        Error::Invalid(format!("No command called {}. See them all with: apex-analog help", py_repr(topic)))
    })?;
    let _ = write!(ctx.out, "{text}");
    Ok(0)
}

/// Starting at login, through a desktop autostart entry or a systemd user unit; turning one on takes the other away,
/// so the daemon never starts twice.
pub fn autostart(ctx: &mut Context, action: Autostart, systemd: bool, command: &[String]) -> Result<i32, Error> {
    match action {
        Autostart::Off => {
            remove(&ctx.paths.autostart())?;
            remove_unit(&ctx.paths)?;
            ctx.say(
                "It won't start at login any more. A copy that's already running keeps going until apex-analog stop.",
            );
        }
        Autostart::Status => autostart_status(ctx)?,
        Autostart::On if systemd => {
            if !command.is_empty() && command != ["daemon"] {
                return Err(Error::Invalid(
                    "With --systemd it runs the daemon, which brings back your lights and recording by itself. Other \
                     commands start at login through the desktop entry: apex-analog autostart on COMMAND"
                        .to_owned(),
                ));
            }
            write_unit(ctx)?;
            remove(&ctx.paths.autostart())?;
            ctx.say(
                "At your next login systemd will start the daemon, restart it if it fails, and log to the journal \
                 (journalctl --user -u apex-analog). To start it now: systemctl --user start apex-analog",
            );
        }
        Autostart::On => {
            let command = if command.is_empty() { vec!["daemon".to_owned()] } else { command.to_vec() };
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=apex-analog\nComment=Key depth for the Apex Pro Gen 3\nExec={} \
                 {}\nTerminal=false\n",
                ctx.program,
                command.join(" ")
            );
            write(&ctx.paths.autostart(), &entry)?;
            remove_unit(&ctx.paths)?;
            ctx.say(&format!("At your next login it will run: apex-analog {}", command.join(" ")));
        }
    }
    Ok(0)
}

fn autostart_status(ctx: &mut Context) -> Result<(), Error> {
    if ctx.paths.unit_enabled().exists() {
        ctx.say("On, through systemd: apex-analog daemon");
        return Ok(());
    }
    let path = ctx.paths.autostart();
    match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctx.say("Off."),
        Err(e) => return Err(file_error(&path, &e)),
        Ok(text) => {
            let exec = text.lines().find_map(|l| l.strip_prefix("Exec=")).map_or("unknown", str::trim);
            ctx.say(&format!("On: {exec}"));
        }
    }
    Ok(())
}

/// The unit, and the link that enables it, as `systemctl --user enable` would make it.
fn write_unit(ctx: &Context) -> Result<(), Error> {
    let unit = format!(
        "[Unit]\nDescription=apex-analog: key depth for the Apex Pro keyboards\n\n[Service]\nExecStart={} daemon\n\
         Restart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n",
        ctx.program
    );
    write(&ctx.paths.unit(), &unit)?;
    let link = ctx.paths.unit_enabled();
    remove(&link)?;
    if let Some(dir) = link.parent() {
        std::fs::create_dir_all(dir).map_err(|e| file_error(dir, &e))?;
    }
    std::os::unix::fs::symlink("../apex-analog.service", &link).map_err(|e| file_error(&link, &e))
}

fn remove_unit(paths: &crate::config::Paths) -> Result<(), Error> {
    remove(&paths.unit_enabled())?;
    remove(&paths.unit())
}

fn write(path: &std::path::Path, text: &str) -> Result<(), Error> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| file_error(dir, &e))?;
    }
    std::fs::write(path, text).map_err(|e| file_error(path, &e))
}

/// Takes a file away; one that isn't there is fine.
fn remove(path: &std::path::Path) -> Result<(), Error> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(file_error(path, &e)),
        _ => Ok(()),
    }
}

fn file_error(path: &std::path::Path, e: &std::io::Error) -> Error {
    Error::Apex(format!("{}: {e}", path.display()))
}
