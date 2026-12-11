//! The commands that turn keys into something else: controllers and the rest (map, gamepad), a MIDI instrument,
//! pressure typing, macros and SteelSeries-key shortcuts.

use super::live::{Driven, Outputs, make_effect, rgb, run_loop, selected};
use super::screen::Screen;
use super::{Context, LightArgs};
use crate::Error;
use crate::config::{load_json, to_json, write_private};
use crate::holder::{Holder, in_channel_order};
use crate::keys::{Keys, key_name};
use crate::lights::Lighting;
use crate::mapper::{MapOptions, Mapper, ToggleGlow};
use crate::mapping::{Mapping, SHORTCUT_HOLD, compile_macro, play_macro};
use crate::midi::{MidiInstrument, MidiOptions};
use crate::net::Sink;
use crate::remote::{JOB, OFF};
use crate::typer::PressureTyper;
use crate::vdev::VirtualKeys;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use steelmc_common::{Json, py_repr, py_round};

/// What `map` and `gamepad` take.
#[derive(Debug, clap::Args)]
pub struct MapArgs {
    /// W=rt, A=lx-, J=key:F13@2.0, or a preset
    #[arg(value_name = "RULE")]
    maps: Vec<String>,
    /// axis stays 0 above this depth (default 0.3)
    #[arg(long, default_value_t = 0.3, value_name = "MM")]
    deadzone: f64,
    /// axis reaches 1 at this depth (default 3.5)
    #[arg(long, default_value_t = 3.5, value_name = "MM")]
    full: f64,
    /// above 1 gives finer control near the top of the press (default 1, try 1.5)
    #[arg(long, default_value_t = 1.0)]
    curve: f64,
    /// on/off outputs re-trigger after moving this far either way
    #[arg(long, default_value_t = 0.0, value_name = "MM")]
    rapid: f64,
    /// cursor speed at full depth (default 1200)
    #[arg(long, default_value_t = 1200.0, value_name = "PX/S")]
    mouse_speed: f64,
    /// scroll speed at full depth (default 15)
    #[arg(long, default_value_t = 15.0, value_name = "N/S")]
    wheel_speed: f64,
    /// tap: repeats at full depth (default 20)
    #[arg(long, default_value_t = 20.0, value_name = "N/S")]
    tap_rate: f64,
    /// run: and desktop repeats at full depth (default 8)
    #[arg(long, default_value_t = 8.0, value_name = "N/S")]
    run_rate: f64,
    /// let mapped keys keep typing as well
    #[arg(long)]
    no_swallow: bool,
    /// key that pauses mapping so you can type (default PAUSE)
    #[arg(long, default_value = "PAUSE", value_name = "KEY")]
    pause_key: String,
    /// hold the SteelSeries key and press this key to turn mapping off and on
    #[arg(long, value_name = "KEY")]
    toggle: Option<String>,
    /// colour of the --toggle key while the SteelSeries key is held: mapping on, then off (default 00ff00,ff0000)
    #[arg(long, default_value = "00ff00,ff0000", value_name = "ON,OFF")]
    toggle_colors: String,
    /// also make these keys glow as you press them
    #[arg(long)]
    lights: bool,
    #[command(flatten)]
    light: LightArgs,
    /// which keys to send, like WASD or W,A,SPACE. Required for network outputs; 'all' sends every key on this machine
    /// only
    #[arg(long)]
    keys: Option<String>,
    /// send each update as a JSON datagram
    #[arg(long, value_name = "HOST:PORT")]
    udp: Option<String>,
    /// send OSC: /apex/W <mm>
    #[arg(long, value_name = "HOST:PORT")]
    osc: Option<String>,
    /// WebSocket and HTTP on 127.0.0.1:PORT
    #[arg(long, value_name = "PORT")]
    serve: Option<u16>,
    /// updates per second
    #[arg(long)]
    hz: Option<f64>,
    /// stay in this terminal, showing what it's doing, instead of running in the background
    #[arg(long)]
    pub watch: bool,
}

/// Runs a key-driven mode: reads the keyboard, feeds the mode and any network outputs, and keeps its screen up to date.
/// The mode closes whatever happens.
fn drive(
    ctx: &mut Context,
    holder: &mut dyn Holder,
    hz: f64,
    keys: &Keys,
    mut sinks: Vec<Box<dyn Sink>>,
    explicit: Option<&[&'static str]>,
    mut lights: Option<Box<dyn Lighting>>,
) -> Result<i32, Error> {
    let mut driven = match Driven::new(ctx, holder) {
        Ok(driven) => driven,
        Err(e) => {
            holder.close(ctx.err)?;
            return Err(e);
        }
    };
    let result = run_loop(
        ctx,
        hz,
        keys,
        |_, depths, _| {
            if !sinks.is_empty() {
                let message = Json::obj(
                    depths
                        .iter()
                        .filter(|(k, mm)| explicit.map_or(*mm > 0.0, |e| e.contains(k)))
                        .map(|&(k, mm)| (k, Json::Float(py_round(mm, 2)))),
                );
                for sink in &mut sinks {
                    sink.send(&message);
                }
            }
            Ok(())
        },
        lights.as_deref_mut(),
        Some(&mut driven),
    );
    let holder = driven.finish();
    let closed = holder.close(ctx.err);
    result?;
    closed?;
    Ok(0)
}

fn hz_or(hz: Option<f64>, default: f64) -> f64 {
    hz.filter(|h| *h != 0.0).unwrap_or(default)
}

pub fn map(ctx: &mut Context, command: &str, a: &MapArgs) -> Result<i32, Error> {
    let outputs = Outputs { udp: a.udp.as_deref(), osc: a.osc.as_deref(), serve: a.serve };
    let sinks = outputs.sinks(a.keys.as_deref())?;
    let explicit = selected(a.keys.as_deref())?;
    let rules = if a.maps.is_empty() && command == "gamepad" { vec!["drive".to_owned()] } else { a.maps.clone() };
    if !crate::in_job() {
        drop(ctx.keyboard()?); // say what's wrong with the keyboard before making virtual devices
    }
    let options = MapOptions {
        deadzone: a.deadzone,
        full: a.full,
        curve: a.curve,
        rapid: a.rapid,
        mouse_speed: a.mouse_speed,
        wheel_speed: a.wheel_speed,
        tap_rate: a.tap_rate,
        run_rate: a.run_rate,
        grab: !a.no_swallow,
        pause_key: Some(&a.pause_key),
        toggle: a.toggle.as_deref(),
    };
    let mut mapper = Mapper::new(&rules, &options, &ctx.paths.config("macros.json"), &ctx.inputs, ctx.sleep)?;
    let read = if a.keys.as_deref() == Some("all") {
        Keys::All
    } else {
        let names = mapper.keys().iter().copied().chain(explicit.iter().flatten().copied());
        Keys::List(in_channel_order(names).into_iter().map(str::to_owned).collect())
    };
    for (player, pad) in &mapper.pads {
        ctx.tell(&format!("Virtual controller {player} ready: {}", pad.path));
    }
    if let Some(pedals) = &mapper.pedals {
        ctx.tell(&format!(
            "Virtual pedals ready: {}. They have no default bindings, so bind them in your game once.",
            pedals.path
        ));
    }
    if let Some(axes) = &mapper.axes {
        ctx.tell(&format!(
            "Virtual axes ready: {}, eight axes each. Bind them in your game once.",
            axes.paths.join(" ")
        ));
    }
    let mut lights = if a.lights { Some(make_effect(ctx, &a.light.options())?) } else { None };
    if let Some(toggle) = mapper.toggle {
        let (on, off) = a.toggle_colors.split_once(',').unwrap_or((&a.toggle_colors, ""));
        let (on, off) = (rgb(on)?, rgb(if off.is_empty() { "ff0000" } else { off })?);
        lights = Some(Box::new(ToggleGlow::new(toggle, mapper.paused_flag(), on, off, lights)));
        ctx.tell(&format!(
            "Hold the SteelSeries key and press {toggle} to turn mapping off and on. {toggle} lights up while it's held."
        ));
    }
    drive(ctx, &mut mapper, hz_or(a.hz, 120.0), &read, sinks, explicit.as_deref(), lights)
}

/// `KEY=VALUE` pairs, for --cc and --combo. The first character may itself be `=`.
fn parse_pairs(items: &[String], label: &str) -> Result<Vec<(String, String)>, Error> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        let mut chars = item.chars();
        let first = chars.next();
        let pair = first.and_then(|f| chars.as_str().split_once('=').map(|(k, v)| (format!("{f}{k}"), v)));
        let Some((key, value)) = pair.filter(|(_, v)| !v.is_empty()) else {
            return Err(Error::Invalid(format!("{label} should look like J=something, not {}", py_repr(item))));
        };
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => value.clone_into(&mut entry.1),
            None => out.push((key, value.to_owned())),
        }
    }
    Ok(out)
}

/// What `midi` takes.
#[derive(Debug, clap::Args)]
pub struct MidiArgs {
    /// piano: Z and Q rows shaped like piano keys. grid: every key a note, rows a fourth apart
    #[arg(long, default_value = "piano", value_parser = ["piano", "grid"])]
    layout: String,
    /// shift everything by octaves (default 0, Z is C3)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    octave: i64,
    /// MIDI channel 1-16
    #[arg(long, default_value_t = 1, allow_negative_numbers = true)]
    channel: i64,
    /// depth where a note starts (default 1.5)
    #[arg(long, default_value_t = 1.5, value_name = "MM")]
    note_at: f64,
    /// send hold depth per key, per channel, or not at all
    #[arg(long, default_value = "poly", value_parser = ["poly", "channel", "off"])]
    aftertouch: String,
    /// press speed that gives the quietest note (default 8)
    #[arg(long, default_value_t = 8.0, value_name = "MM/S")]
    soft: f64,
    /// press speed that gives the loudest note (default 160)
    #[arg(long, default_value_t = 160.0, value_name = "MM/S")]
    hard: f64,
    /// send a key's depth as a MIDI controller, like --cc F=74
    #[arg(long, value_name = "KEY=NUMBER")]
    cc: Vec<String>,
    /// let these keys keep typing as well
    #[arg(long)]
    no_swallow: bool,
    /// key that pauses playing so you can type (default PAUSE)
    #[arg(long, default_value = "PAUSE", value_name = "KEY")]
    pause_key: String,
    /// also make these keys glow as you press them
    #[arg(long)]
    lights: bool,
    #[command(flatten)]
    light: LightArgs,
    /// updates per second
    #[arg(long)]
    hz: Option<f64>,
    /// stay in this terminal, showing what it's doing, instead of running in the background
    #[arg(long)]
    pub watch: bool,
}

/// A whole number the way Python's int() reads one.
fn int(text: &str) -> Result<i64, Error> {
    text.trim()
        .replace('_', "")
        .parse()
        .map_err(|_| Error::Invalid(format!("invalid literal for int() with base 10: {}", py_repr(text))))
}

pub fn midi(ctx: &mut Context, a: &MidiArgs) -> Result<i32, Error> {
    if !crate::in_job() {
        drop(ctx.keyboard()?);
    }
    let ccs = parse_pairs(&a.cc, "--cc")?
        .into_iter()
        .map(|(key, value)| Ok((key, int(&value)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let options = MidiOptions {
        layout: &a.layout,
        octave: a.octave,
        channel: a.channel,
        note_at: a.note_at,
        aftertouch: &a.aftertouch,
        soft: a.soft,
        hard: a.hard,
        ccs,
        grab: !a.no_swallow,
        pause_key: Some(&a.pause_key),
    };
    let mut instrument = MidiInstrument::new(&options, &ctx.inputs, ctx.sleep)?;
    ctx.tell(&format!(
        "MIDI port ready: {} \"Apex Analog\". Connect it from your synth or DAW, or with aconnect.",
        instrument.midi.address()
    ));
    let read = Keys::List(instrument.keys().iter().map(|&k| k.to_owned()).collect());
    let lights = if a.lights { Some(make_effect(ctx, &a.light.options())?) } else { None };
    drive(ctx, &mut instrument, hz_or(a.hz, 300.0), &read, Vec::new(), None, lights)
}

/// What `type` takes.
#[derive(Debug, clap::Args)]
pub struct TypeArgs {
    /// depth where a key counts as pressed (default 1.5)
    #[arg(long, default_value_t = 1.5, value_name = "MM")]
    at: f64,
    /// depth that counts as a deep press (default 3.2)
    #[arg(long, default_value_t = 3.2, value_name = "MM")]
    deep: f64,
    /// a press held this long without going deep stays light (default 0.15)
    #[arg(long, default_value_t = 0.15, value_name = "SEC")]
    hold: f64,
    /// deep press sends this instead of a capital, like --combo J=LCTRL+J or --combo K=F13
    #[arg(long, value_name = "KEY=COMBO")]
    combo: Vec<String>,
    /// key that pauses this so you can type normally (default PAUSE)
    #[arg(long, default_value = "PAUSE", value_name = "KEY")]
    pause_key: String,
    /// updates per second
    #[arg(long)]
    hz: Option<f64>,
    /// stay in this terminal, showing what it's doing, instead of running in the background
    #[arg(long)]
    pub watch: bool,
}

pub fn type_command(ctx: &mut Context, a: &TypeArgs) -> Result<i32, Error> {
    if !crate::in_job() {
        drop(ctx.keyboard()?);
    }
    let combos = parse_pairs(&a.combo, "--combo")?;
    let mut typer = PressureTyper::new(a.at, a.deep, a.hold, &combos, Some(&a.pause_key), &ctx.inputs, ctx.sleep)?;
    let read = Keys::List(typer.keys().iter().map(|&k| k.to_owned()).collect());
    drive(ctx, &mut typer, hz_or(a.hz, 300.0), &read, Vec::new(), None, None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum MacroAction {
    Add,
    Record,
    Run,
    List,
    Delete,
}

impl MacroAction {
    fn as_str(self) -> &'static str {
        match self {
            MacroAction::Add => "add",
            MacroAction::Record => "record",
            MacroAction::Run => "run",
            MacroAction::List => "list",
            MacroAction::Delete => "delete",
        }
    }
}

fn load_object(path: &std::path::Path) -> Result<serde_json::Map<String, Value>, Error> {
    match load_json(path).map_err(|e| Error::Apex(format!("{}: {e}", path.display())))? {
        Value::Object(map) => Ok(map),
        _ => Ok(serde_json::Map::new()),
    }
}

fn save_object(path: &std::path::Path, map: serde_json::Map<String, Value>) -> Result<(), Error> {
    write_private(path, &to_json(&Value::Object(map))).map_err(|e| Error::Apex(format!("{}: {e}", path.display())))
}

/// A step as typed: `text:hello`, a wait in ms like `100`, or a combo like `LCTRL+C`.
fn macro_step(step: &str) -> Value {
    if let Some(text) = step.strip_prefix("text:") {
        return serde_json::json!({ "text": text });
    }
    let digits = step.replacen('.', "", 1);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        if let Some(number) = step.parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
            return Value::Number(number);
        }
    }
    Value::String(step.to_owned())
}

pub fn macro_command(
    ctx: &mut Context,
    action: MacroAction,
    name: Option<&str>,
    steps: &[String],
) -> Result<i32, Error> {
    let path = ctx.paths.config("macros.json");
    let mut macros = load_object(&path)?;
    if action == MacroAction::List {
        let mut names: Vec<&String> = macros.keys().collect();
        names.sort();
        let mut lines = Vec::new();
        for name in names {
            let steps = macros[name].as_array().cloned().unwrap_or_default();
            lines.push(format!("{name}: {} key events", compile_macro(&steps)?.len()));
        }
        ctx.say(&if lines.is_empty() {
            "No macros yet. Try: apex-analog macro add hello text:hi".to_owned()
        } else {
            lines.join("\n")
        });
        return Ok(0);
    }
    let name = name
        .filter(|n| !n.is_empty())
        .ok_or_else(|| Error::Invalid(format!("Name the macro: apex-analog macro {} NAME", action.as_str())))?;
    match action {
        MacroAction::Add => {
            let steps: Vec<Value> = steps.iter().map(|s| macro_step(s)).collect();
            if steps.is_empty() {
                return Err(Error::Invalid(
                    "Give it some steps: a combo like LCTRL+C, a wait in ms like 100, or text:\"hello there\""
                        .to_owned(),
                ));
            }
            compile_macro(&steps)?;
            macros.insert(name.to_owned(), Value::Array(steps));
            save_object(&path, macros)?;
            ctx.say(&format!(
                "Saved {name}. Fire it with: apex-analog map J=macro:{name}, or macro:{name}@3.0 for a deep press only."
            ));
        }
        MacroAction::Record => {
            ctx.say(
                "Recording what you press, in order, into a private file on this computer, so don't type passwords. \
                 Press Pause to finish.",
            );
            let _ = ctx.out.flush();
            let screen = ctx.terminal.then(Screen::open).transpose()?;
            let recorded = ctx.inputs.borrow_mut().record_macro(&mut *ctx.interrupted);
            drop(screen);
            let Some(events) = recorded? else { return Ok(0) }; // stopped before Pause: nothing saved
            let list: Vec<Value> = events.iter().map(|&(c, v, ms)| serde_json::json!([c, v, ms])).collect();
            let count = list.len();
            macros.insert(name.to_owned(), serde_json::json!([{ "events": list }]));
            save_object(&path, macros)?;
            ctx.say(&format!("Saved {name}: {count} key events."));
        }
        MacroAction::Run | MacroAction::Delete => {
            if !macros.contains_key(name) {
                let mut names: Vec<&str> = macros.keys().map(String::as_str).collect();
                names.sort_unstable();
                let have = if names.is_empty() { "none".to_owned() } else { names.join(" ") };
                return Err(Error::Invalid(format!("No macro called {}. You have: {have}", py_repr(name))));
            }
            if action == MacroAction::Delete {
                macros.shift_remove(name);
                save_object(&path, macros)?;
                ctx.say(&format!("Deleted {name}."));
                return Ok(0);
            }
            let events = compile_macro(macros[name].as_array().map_or(&[][..], Vec::as_slice))?;
            let codes: BTreeSet<u16> = events.iter().map(|e| e.0).collect();
            let keys = VirtualKeys::new(&mut *ctx.inputs.borrow_mut(), Some(&codes))?;
            let keys = Arc::new(Mutex::new(keys));
            (ctx.sleep)(Duration::from_millis(300)); // let the desktop notice the new keyboard
            play_macro(&keys, &events, ctx.sleep, &mut *ctx.interrupted);
        }
        MacroAction::List => {}
    }
    Ok(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ShortcutAction {
    Add,
    Remove,
    List,
}

/// "SS tap" for the SteelSeries key itself, otherwise "SS+J".
fn shortcut_name(key: &str) -> String {
    if key == SHORTCUT_HOLD { "SS tap".to_owned() } else { format!("SS+{key}") }
}

/// A saved shortcut as a map rule. The one on SS itself fires on a tap.
fn shortcut_rule(key: &str, output: &str) -> String {
    if key == SHORTCUT_HOLD { format!("{SHORTCUT_HOLD}={output}") } else { format!("{SHORTCUT_HOLD}+{key}={output}") }
}

/// Runs the shortcuts as they now stand, or stops them if none are left.
fn apply_shortcuts(ctx: &mut Context, saved: &serde_json::Map<String, Value>) -> Result<(), Error> {
    let Some(mut client) = (ctx.daemon)(true) else { return Ok(()) };
    if saved.is_empty() {
        client.call(OFF, b"shortcuts")?;
        return Ok(());
    }
    let request = Json::obj([
        ("slot", Json::from("shortcuts")),
        ("label", Json::from("shortcuts")),
        ("argv", Json::List(vec![Json::from("shortcuts")])),
        ("cwd", Json::from(ctx.cwd.as_str())),
    ]);
    let reply: Value = serde_json::from_slice(&client.call(JOB, request.dumps().as_bytes())?)
        .map_err(|e| Error::Apex(format!("The apex-analog daemon answered oddly: {e}")))?;
    if !reply["ok"].as_bool().unwrap_or(false) {
        let said = reply["log"].as_str().unwrap_or("").trim().replacen("apex-analog: ", "", 1);
        return Err(Error::Apex(if said.is_empty() { "It stopped straight away.".to_owned() } else { said }));
    }
    Ok(())
}

pub fn shortcut(
    ctx: &mut Context,
    action: ShortcutAction,
    key: Option<&str>,
    output: Option<&str>,
    json: bool,
) -> Result<i32, Error> {
    let path = ctx.paths.config("shortcuts.json");
    let mut saved = load_object(&path)?;
    if action == ShortcutAction::List {
        if json {
            ctx.say(&to_json(&Value::Object(saved)).dumps());
        } else {
            let mut keys: Vec<&String> = saved.keys().collect();
            keys.sort();
            let lines: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}: {}",
                        shortcut_name(k),
                        saved[k].as_str().map_or_else(|| saved[k].to_string(), str::to_owned)
                    )
                })
                .collect();
            ctx.say(&if lines.is_empty() {
                "No shortcuts yet. Try: apex-analog shortcut add J volume+".to_owned()
            } else {
                lines.join("\n")
            });
        }
        return Ok(0);
    }
    let action_name = if action == ShortcutAction::Add { "add" } else { "remove" };
    let key = key
        .filter(|k| !k.is_empty())
        .ok_or_else(|| Error::Invalid(format!("Name the key: apex-analog shortcut {action_name} J")))?;
    let key = key_name(key)?;
    if action == ShortcutAction::Add {
        let output = output.filter(|o| !o.is_empty()).ok_or_else(|| {
            Error::Invalid(
                "Say what it does, like: apex-analog shortcut add J key:F13, macro:NAME, run:your-command or volume+"
                    .to_owned(),
            )
        })?;
        Mapping::parse(&shortcut_rule(key, output), 0.0)?; // refuses a bad rule before it's saved
        saved.insert(key.to_owned(), Value::String(output.to_owned()));
    } else {
        saved.shift_remove(key);
    }
    save_object(&path, saved.clone())?;
    apply_shortcuts(ctx, &saved)?;
    ctx.say(&match saved.get(key).and_then(Value::as_str) {
        Some(output) => format!("{}: {output}", shortcut_name(key)),
        None => format!("{} removed.", shortcut_name(key)),
    });
    if key == SHORTCUT_HOLD && saved.contains_key(key) {
        ctx.say(
            "It fires on a quick tap with nothing else pressed, so holding SS still works for its combos. F9-F12 and the \
             arrows have no sensor, so a quick SS+F10 can look like a tap.",
        );
    }
    Ok(0)
}

pub fn shortcuts(ctx: &mut Context, hz: Option<f64>) -> Result<i32, Error> {
    let saved = load_object(&ctx.paths.config("shortcuts.json"))?;
    if saved.is_empty() {
        return Err(Error::Apex("No shortcuts yet. Add one with: apex-analog shortcut add J volume+".to_owned()));
    }
    let rules: Vec<String> =
        saved.iter().map(|(key, output)| shortcut_rule(key, output.as_str().unwrap_or_default())).collect();
    let options = MapOptions { grab: false, pause_key: None, ..MapOptions::default() };
    let mut mapper = Mapper::new(&rules, &options, &ctx.paths.config("macros.json"), &ctx.inputs, ctx.sleep)?;
    let read = Keys::List(mapper.keys().iter().map(|&k| k.to_owned()).collect());
    drive(ctx, &mut mapper, hz_or(hz, 120.0), &read, Vec::new(), None, None)
}
