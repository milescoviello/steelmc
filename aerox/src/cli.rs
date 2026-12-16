//! The `aerox` command line.

use crate::Error;
use crate::device::{Aerox, LightingChange, VERSION, dpi_json, lighting_json, reactive_json};
use crate::protocol::{
    Battery, Dpi, Lighting, RECORD_NAMES, Reactive, defaults, describe_action, hex, parse_color, record_index,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{BufRead, Write};
use steelmc_common::{Json, py_g, py_repr};
use steelmc_hid::Transport;

const UNSAVED: &str = "Applied until the mouse powers off. Run `aerox save` to keep it.";
const UNCHECKED: &str = "not checked on this model yet";

#[derive(Debug, Parser)]
#[command(name = "aerox", about = "Configure a SteelSeries Aerox 9 Wireless.", disable_version_flag = true)]
pub struct Args {
    /// show program's version number and exit
    #[arg(long)]
    version: bool,
    /// print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OnOff {
    On,
    Off,
}

impl OnOff {
    fn on(self) -> bool {
        self == OnOff::On
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Block {
    Config,
    Lighting,
    All,
}

impl Block {
    fn name(self) -> &'static str {
        match self {
            Block::Config => "config",
            Block::Lighting => "lighting",
            Block::All => "all",
        }
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// everything at a glance
    Status,
    /// battery level
    Battery,
    /// device and firmware details
    Info,
    /// show or set DPI stages
    Dpi {
        /// stages, like 400,800,1600
        values: Option<String>,
        /// which stage to use, from 1
        #[arg(long, allow_negative_numbers = true)]
        stage: Option<i64>,
    },
    /// show or set the polling rate
    Polling {
        #[arg(value_parser = ["125", "250", "500", "1000"])]
        hz: Option<String>,
    },
    /// show or set sleep time
    Sleep {
        /// 0 (off) to 20, in half minutes
        #[arg(allow_negative_numbers = true)]
        minutes: Option<f64>,
    },
    /// show or set the sensor's low power mode
    LowPower { state: Option<OnOff> },
    /// what each button does
    Buttons,
    /// bind a button to an action
    Bind {
        /// left, right, middle, tilt left, tilt right, dpi, side 1 to side 12, wheel up, wheel down
        button: String,
        /// alt+tab, mouse4, dpi, scroll-up, tilt-left, media:mute, none
        action: String,
    },
    /// brightness, idle dimming, smart lighting
    Light {
        #[arg(long, allow_negative_numbers = true)]
        brightness: Option<i64>,
        #[arg(long, allow_negative_numbers = true)]
        idle_brightness: Option<i64>,
        #[arg(long, allow_negative_numbers = true)]
        idle_minutes: Option<f64>,
        #[arg(long)]
        smart: Option<OnOff>,
    },
    /// temporary zone colours
    Color {
        /// 1, 2, 3, all or clear
        zone: String,
        /// like ff5a00
        color: Option<String>,
    },
    /// reactive lighting
    Reactive {
        state: Option<OnOff>,
        /// like ffffff
        #[arg(long)]
        color: Option<String>,
        #[arg(long)]
        random: Option<OnOff>,
    },
    /// write settings to the mouse's flash
    Save {
        #[arg(value_enum, default_value = "all")]
        what: Block,
        /// don't ask first
        #[arg(long)]
        yes: bool,
    },
    /// save the current settings to a file
    Backup { file: String },
    /// put a backup back
    Restore { file: String },
}

/// Parses the command line and runs it on the mouse `open` returns, printing as the tool does. Returns the exit
/// status.
pub fn main_with<T: Transport>(
    argv: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>,
    open: impl FnOnce() -> Result<Aerox<T>, Error>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> i32 {
    let parsed = match Args::try_parse_from(argv) {
        Ok(parsed) => parsed,
        Err(e) => {
            let usage = e.render().to_string();
            let _ = if e.use_stderr() { write!(err, "{usage}") } else { write!(out, "{usage}") };
            return e.exit_code();
        }
    };
    if parsed.version {
        let _ = writeln!(out, "aerox {VERSION}");
        return 0;
    }
    match open().and_then(|mut mouse| run(&parsed, &mut mouse, out, err, input)) {
        Ok(status) => status,
        Err(e) => {
            let _ = writeln!(err, "aerox: {e}");
            1
        }
    }
}

/// Prints a value as JSON, or as text.
fn show(out: &mut dyn Write, json: bool, value: &Json, text: &str) -> i32 {
    let _ = writeln!(out, "{}", if json { value.dumps() } else { text.to_owned() });
    0
}

/// Runs one command on an open mouse.
fn run<T: Transport>(
    args: &Args,
    mouse: &mut Aerox<T>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32, Error> {
    let json = args.json;
    let command = args.command.as_ref().unwrap_or(&Command::Status);
    if !matches!(command, Command::Status | Command::Info) {
        mouse.ready()?;
    }
    let unsaved = |err: &mut dyn Write| {
        let _ = writeln!(err, "{UNSAVED}");
    };
    match command {
        Command::Status => status(mouse, out, json),
        Command::Info => info(mouse, out, json),
        Command::Battery => {
            let battery = mouse.battery()?;
            Ok(show(out, json, &battery_json(battery), &format_battery(battery)))
        }
        Command::Dpi { values, stage } => {
            let stage = stage.filter(|s| *s != 0);
            if let Some(values) = values {
                let dpis = values.split(',').map(|v| v.trim().parse::<i64>()).collect::<Result<Vec<_>, _>>().map_err(
                    |_| Error::Message(format!("DPI stages look like 400,800,1600, not {}.", py_repr(values))),
                )?;
                mouse.set_dpi(&dpis, stage.unwrap_or(1) - 1)?;
                unsaved(err);
            } else if let Some(stage) = stage {
                mouse.set_stage(stage - 1)?;
                unsaved(err);
            }
            let dpi = mouse.dpi()?;
            Ok(show(out, json, &dpi_json(&dpi), &format_dpi(&dpi)))
        }
        Command::Polling { hz } => {
            if let Some(hz) = hz {
                mouse.set_polling(hz.parse().expect("one of the listed rates"))?;
                unsaved(err);
            }
            let (index, hz) = mouse.polling()?;
            Ok(show(out, json, &polling_json(index, hz), &format_polling(index, hz)))
        }
        Command::Sleep { minutes } => {
            if let Some(minutes) = minutes {
                mouse.set_sleep_ms((minutes * 60000.0).round_ties_even() as i64)?;
                unsaved(err);
            }
            let ms = mouse.sleep_ms()?;
            Ok(show(out, json, &Json::Int(ms.into()), &format_timer(ms)))
        }
        Command::LowPower { state } => {
            if let Some(state) = state {
                mouse.set_low_power(state.on())?;
                unsaved(err);
            }
            let on = mouse.low_power()?;
            Ok(show(out, json, &Json::Bool(on), on_off(on)))
        }
        Command::Buttons => {
            let buttons = buttons(&mouse.button_records()?);
            let text = buttons.iter().map(button_line).collect::<Vec<_>>().join("\n");
            Ok(show(out, json, &Json::List(buttons.iter().map(Button::to_json).collect()), &text))
        }
        Command::Bind { button, action } => {
            mouse.bind(button, action)?;
            unsaved(err);
            let bound = buttons(&mouse.button_records()?).swap_remove(record_index(button)?);
            Ok(show(out, json, &bound.to_json(), &format!("  {:<11} {}", bound.name, bound.action)))
        }
        Command::Light { brightness, idle_brightness, idle_minutes, smart } => {
            let change = LightingChange {
                brightness: *brightness,
                idle_brightness: *idle_brightness,
                smart: smart.map(OnOff::on),
                idle_timeout_ms: idle_minutes.map(|m| (m * 60000.0).round_ties_even() as i64),
            };
            if brightness.is_some() || idle_brightness.is_some() || smart.is_some() || idle_minutes.is_some() {
                mouse.set_lighting(change)?;
                unsaved(err);
            }
            let light = mouse.lighting()?;
            Ok(show(out, json, &lighting_json(&light), &format_lighting(light)))
        }
        Command::Color { zone, color } => set_color(mouse, zone, color.as_deref(), out, err),
        Command::Reactive { state, color, random } => {
            if state.is_some() || random.is_some() || color.is_some() {
                mouse.set_reactive(state.map(OnOff::on), random.map(OnOff::on), color.as_deref())?;
                unsaved(err);
            }
            let reactive = mouse.reactive()?;
            Ok(show(out, json, &reactive_json(&reactive), &format_reactive(&reactive)))
        }
        Command::Save { what, yes } => save(mouse, what.name(), *yes, out, input),
        Command::Backup { file } => backup(mouse, file, out),
        Command::Restore { file } => {
            restore(mouse, file)?;
            unsaved(err);
            Ok(0)
        }
    }
}

fn set_color<T: Transport>(
    mouse: &mut Aerox<T>,
    zone: &str,
    color: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, Error> {
    if zone == "clear" {
        mouse.clear_zone_colors()?;
        let _ = writeln!(out, "Back to the normal lighting.");
        return Ok(0);
    }
    let color = color.ok_or_else(|| Error::Message("Give a colour: aerox color 1 ff5a00".to_owned()))?;
    let zones: Vec<u8> = match zone {
        "all" => vec![0, 1, 2],
        "1" | "2" | "3" => vec![zone.parse::<u8>().expect("a digit") - 1],
        _ => return Err(Error::Message(format!("Zones are 1, 2, 3, all or clear, not {}.", py_repr(zone)))),
    };
    let rgb = parse_color(color)?;
    mouse.set_zone_colors(&zones.into_iter().map(|z| (z, rgb)).collect::<Vec<_>>())?;
    let _ = writeln!(err, "Temporary: `aerox color clear` undoes it, and it can't be saved.");
    Ok(0)
}

/// Writes flash, asking first unless told not to.
fn save<T: Transport>(
    mouse: &mut Aerox<T>,
    what: &str,
    yes: bool,
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32, Error> {
    if !yes {
        let _ = write!(out, "Write {what} settings to the mouse's flash? [y/N] ");
        let _ = out.flush();
        let mut answer = String::new();
        let _ = input.read_line(&mut answer);
        if !["y", "yes"].contains(&answer.trim().to_lowercase().as_str()) {
            let _ = writeln!(out, "Nothing saved.");
            return Ok(1);
        }
    }
    mouse.save(what)?;
    let _ = writeln!(out, "Saved to the mouse.");
    Ok(0)
}

fn backup<T: Transport>(mouse: &mut Aerox<T>, file: &str, out: &mut dyn Write) -> Result<i32, Error> {
    let saved = mouse.backup()?.dumps_indented(1);
    std::fs::write(file, saved).map_err(|e| Error::Message(format!("Can't write {file}: {e}")))?;
    let _ = writeln!(out, "Saved to {file}");
    Ok(0)
}

fn restore<T: Transport>(mouse: &mut Aerox<T>, file: &str) -> Result<(), Error> {
    let text = std::fs::read_to_string(file).map_err(|e| Error::Message(format!("Can't read {file}: {e}")))?;
    let saved: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| Error::Message(format!("{file} isn't a backup aerox made: {e}")))?;
    mouse.restore(&saved)
}

/// What everything is set to; a reading this model's firmware hasn't been checked for is none.
fn checked<V>(read: Result<V, Error>) -> Result<Option<V>, Error> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(Error::NotChecked(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

fn status<T: Transport>(mouse: &mut Aerox<T>, out: &mut dyn Write, json: bool) -> Result<i32, Error> {
    let dongle = mouse.kind == "dongle";
    let mut fields = vec![
        ("node", Json::from(mouse.node.as_str())),
        ("connection", Json::from(mouse.kind)),
        ("model", Json::from(mouse.model.name)),
    ];
    let mut lines = vec![format!(
        "{}, {} ({})",
        mouse.model.name,
        if dongle { "through the dongle" } else { "plugged in" },
        mouse.node
    )];
    if dongle {
        let firmware = mouse.string(0x90, 0)?;
        lines.push(format!("  dongle    {firmware}"));
        fields.push(("dongle_firmware", Json::from(firmware)));
    }
    if !mouse.link_up()? {
        fields.push(("link", Json::Bool(false)));
        lines.push("  mouse     not connected: it's off, asleep or out of range. Move it and retry.".to_owned());
        return Ok(show(out, json, &Json::obj(fields), &lines.join("\n")));
    }
    let firmware = mouse.check_mouse_firmware()?;
    lines.push(format!("  mouse     {firmware}"));
    fields.extend([("link", Json::Bool(true)), ("mouse_firmware", Json::from(firmware))]);
    let battery = checked(mouse.battery())?;
    let polling = checked(mouse.polling())?;
    let dpi = checked(mouse.dpi())?;
    let sleep = checked(mouse.sleep_ms())?;
    let low_power = checked(mouse.low_power())?;
    let lighting = checked(mouse.lighting())?;
    let reactive = checked(mouse.reactive())?;
    let rows: [(&str, Option<(Json, String)>); 7] = [
        ("battery", battery.map(|b| (battery_json(b), format_battery(b)))),
        ("polling", polling.map(|(i, hz)| (polling_json(i, hz), format_polling(i, hz)))),
        ("dpi", dpi.map(|d| (dpi_json(&d), format_dpi(&d)))),
        ("sleep_ms", sleep.map(|ms| (Json::Int(ms.into()), format_timer(ms)))),
        ("low_power", low_power.map(|on| (Json::Bool(on), on_off(on).to_owned()))),
        ("lighting", lighting.map(|l| (lighting_json(&l), format_lighting(l)))),
        ("reactive", reactive.map(|r| (reactive_json(&r), format_reactive(&r)))),
    ];
    for (key, row) in rows {
        let label = match key {
            "sleep_ms" => "sleep",
            "low_power" => "low power",
            other => other,
        };
        let text = row.as_ref().map_or(UNCHECKED, |(_, text)| text.as_str());
        lines.push(format!("  {label:9} {text}"));
        fields.push((key, row.map_or(Json::Null, |(json, _)| json)));
    }
    Ok(show(out, json, &Json::obj(fields), &lines.join("\n")))
}

fn info<T: Transport>(mouse: &mut Aerox<T>, out: &mut dyn Write, json: bool) -> Result<i32, Error> {
    let mut fields =
        vec![("node", mouse.node.clone()), ("connection", mouse.kind.to_owned()), ("bcd", mouse.bcd.clone())];
    if mouse.kind == "dongle" {
        fields.push(("dongle_firmware", mouse.string(0x90, 0)?));
        fields.push(("dongle_git", mouse.string(0x90, 1)?));
    }
    if mouse.link_up()? {
        fields.push(("mouse_firmware", mouse.string(0xD0, 0)?));
        fields.push(("mouse_git", mouse.string(0xD0, 1)?));
    }
    let text = fields.iter().map(|(k, v)| format!("  {k:<16} {v}")).collect::<Vec<_>>().join("\n");
    Ok(show(out, json, &Json::obj(fields.into_iter().map(|(k, v)| (k, Json::from(v)))), &text))
}

/// One button as `aerox buttons` shows it.
struct Button {
    record: usize,
    name: &'static str,
    raw: String,
    action: String,
    default: bool,
}

impl Button {
    fn to_json(&self) -> Json {
        Json::obj([
            ("record", Json::Int(self.record as i64)),
            ("name", Json::from(self.name)),
            ("raw", Json::from(self.raw.as_str())),
            ("action", Json::from(self.action.as_str())),
            ("default", Json::Bool(self.default)),
        ])
    }
}

fn buttons(records: &[u8]) -> Vec<Button> {
    let defaults = defaults();
    RECORD_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let record = &records[i * 5..i * 5 + 5];
            Button {
                record: i,
                name,
                raw: hex(record),
                action: describe_action(record),
                default: record == defaults[i],
            }
        })
        .collect()
}

/// Every button's record, name, raw bytes, action and whether it's the default, as `buttons --json` prints them.
pub fn buttons_json(records: &[u8]) -> Json {
    Json::List(buttons(records).iter().map(Button::to_json).collect())
}

fn button_line(b: &Button) -> String {
    format!("  {:<11} {}{}", b.name, b.action, if b.default { "" } else { "  (changed from default)" })
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

pub fn battery_json(b: Battery) -> Json {
    Json::obj([
        ("level", Json::Int(b.level.into())),
        ("percent", Json::Int(b.percent.into())),
        ("charging", Json::Bool(b.charging)),
    ])
}

pub fn polling_json(index: u8, hz: Option<u32>) -> Json {
    Json::obj([("index", Json::Int(index.into())), ("hz", hz.map_or(Json::Null, |hz| Json::Int(hz.into())))])
}

pub fn format_timer(ms: u32) -> String {
    match ms {
        0 => "off".to_owned(),
        ms if ms >= 60000 => format!("{} min", py_g(f64::from(ms) / 60000.0)),
        _ => format!("{} s", py_g(f64::from(ms) / 1000.0)),
    }
}

fn format_battery(b: Battery) -> String {
    let state = if b.charging { "charging" } else { "not charging" };
    format!("{}% (level {} of 21), {state}", b.percent, b.level)
}

fn format_polling(index: u8, hz: Option<u32>) -> String {
    hz.filter(|hz| *hz != 0).map_or_else(|| format!("unknown index {index}"), |hz| format!("{hz} Hz"))
}

fn format_dpi(d: &Dpi) -> String {
    let stages: Vec<String> = d
        .dpi()
        .iter()
        .zip(&d.levels)
        .enumerate()
        .map(|(i, (dpi, level))| {
            let shown = dpi.filter(|dpi| *dpi != 0).map_or_else(|| format!("{level:#04x}"), |dpi| dpi.to_string());
            if i == usize::from(d.current) { format!("[{shown}]") } else { shown }
        })
        .collect();
    format!("stage {} of {}: {}", u32::from(d.current) + 1, d.count, stages.join(" "))
}

fn format_lighting(l: Lighting) -> String {
    let smart = if l.smart { "smart lighting on" } else { "smart lighting off" };
    format!(
        "brightness {} of 15, dims to {} after {}, {smart}",
        l.brightness,
        l.idle_brightness,
        format_timer(l.idle_timeout_ms)
    )
}

fn format_reactive(r: &Reactive) -> String {
    match (r.enabled, r.random) {
        (false, _) => "off".to_owned(),
        (true, true) => "on, random colours".to_owned(),
        (true, false) => format!("on, #{}", hex(&r.color)),
    }
}
