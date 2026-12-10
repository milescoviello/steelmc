//! The `arctis` command line.

use crate::protocol::{EQ_BANDS, EQ_PRESETS, MIC_DB, SIDETONE, SLEEP_MAX_MIN, preset_name, sidetone_name};
use crate::{Arctis, Error};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{BufRead, Write};
use steelmc_common::Json;
use steelmc_hid::Transport;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Parser)]
#[command(name = "arctis", about = "Configure an Arctis 9 Wireless with no vendor software.")]
pub struct Args {
    /// print the version
    #[arg(long)]
    version: bool,
    /// print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// the headset's link, battery, ChatMix, mic and sidetone (the default)
    Status,
    /// firmware versions
    Info,
    /// hear yourself in the headset
    Sidetone { level: Option<Level> },
    /// microphone gain
    Mic {
        /// -25 to 0
        #[arg(allow_negative_numbers = true)]
        db: Option<i64>,
    },
    /// the transmitter's own surround
    Surround { state: Option<OnOff> },
    /// EQ: a preset, or ten bands from -10 to 10 dB
    Eq {
        /// flat, bass, reference, smiley, or ten numbers for 31 62 125 250 500 1K 2K 4K 8K 16K Hz
        #[arg(allow_negative_numbers = true)]
        values: Vec<String>,
    },
    /// turn the headset off after this many minutes without sound
    Sleep {
        /// 0 for never, up to 90
        #[arg(allow_negative_numbers = true)]
        minutes: Option<i64>,
    },
    /// write the current settings to the transmitter's flash
    Save {
        /// don't ask first
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Level {
    Off,
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OnOff {
    On,
    Off,
}

impl Level {
    fn db(self) -> i8 {
        SIDETONE[self as usize].1
    }
}

/// Parses the command line and runs it on the device `open` returns, printing as the tool does. Returns the exit
/// status.
pub fn main_with<T: Transport>(
    argv: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>,
    open: impl FnOnce() -> Result<Arctis<T>, Error>,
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
        let _ = writeln!(out, "{VERSION}");
        return 0;
    }
    match open().and_then(|mut device| run(&parsed, &mut device, out, input)) {
        Ok(status) => status,
        Err(e) => {
            let _ = writeln!(err, "arctis: {e}");
            1
        }
    }
}

/// Runs one command on an open transmitter.
pub fn run<T: Transport>(
    args: &Args,
    device: &mut Arctis<T>,
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Result<i32, Error> {
    device.ready()?;
    let (json, text, changed) = match &args.command {
        None | Some(Command::Status) => {
            let status = device.status()?;
            (status.to_json(), status.describe(), false)
        }
        Some(Command::Info) => {
            let versions = device.versions()?;
            let text = versions.iter().map(|(k, v)| format!("{}: {v}", k.replace('_', " "))).collect::<Vec<_>>();
            (Json::obj(versions.into_iter().map(|(k, v)| (k, Json::Str(v)))), text.join("\n"), false)
        }
        Some(Command::Sidetone { level }) => {
            if let Some(level) = level {
                device.set_sidetone(level.db())?;
            }
            let db = device.sidetone()?;
            let name = sidetone_name(db);
            let text = format!("Sidetone: {}", name.map_or_else(|| format!("{db} dB"), str::to_owned));
            (Json::obj([("sidetone_db", Json::Int(db)), ("level", name.into())]), text, level.is_some())
        }
        Some(Command::Mic { db }) => {
            if let Some(db) = *db {
                let db = i8::try_from(db)
                    .ok()
                    .filter(|db| MIC_DB.contains(&i64::from(*db)))
                    .ok_or_else(|| Error("Microphone gain goes from -25 to 0 dB.".to_owned()))?;
                device.set_mic(db)?;
            }
            let mic = device.mic()?;
            (Json::obj([("mic_db", Json::Int(mic))]), format!("Microphone gain: {mic} dB"), db.is_some())
        }
        Some(Command::Surround { state }) => {
            if let Some(state) = state {
                device.set_surround(*state == OnOff::On)?;
            }
            let on = device.surround()?;
            let text = format!("Surround: {}", if on { "on" } else { "off" });
            (Json::obj([("surround", Json::Bool(on))]), text, state.is_some())
        }
        Some(Command::Eq { values }) => {
            set_eq(device, values)?;
            let preset = device.eq_preset()?;
            let bands = device.eq_bands()?;
            let name = preset_name(preset).map_or_else(|| preset.to_string(), str::to_owned);
            let preset_json = preset_name(preset).map_or(Json::Int(preset.into()), Json::from);
            let shown: Vec<String> = EQ_BANDS.iter().zip(bands).map(|(hz, db)| format!("{hz} {db:+.1}")).collect();
            let json = Json::obj([
                ("preset", preset_json),
                ("bands_db", Json::List(bands.iter().map(|&db| Json::Float(db)).collect())),
            ]);
            (json, format!("EQ: {name}\n{}", shown.join("  ")), !values.is_empty())
        }
        Some(Command::Sleep { minutes }) => {
            if let Some(minutes) = *minutes {
                if !(0..=SLEEP_MAX_MIN).contains(&minutes) {
                    return Err(Error(format!("Sleep is 0 (never) to {SLEEP_MAX_MIN} minutes.")));
                }
                device.set_sleep(minutes as u16 * 60)?;
            }
            let seconds = device.sleep_seconds()?;
            let text = match (seconds / 60, seconds % 60) {
                (0, 0) => "Sleep: never".to_owned(),
                (min, 0) => format!("Sleep: after {min} min without sound"),
                (min, sec) => format!("Sleep: after {min} min without sound {sec} s"),
            };
            (Json::obj([("sleep_seconds", Json::Int(seconds.into()))]), text, minutes.is_some())
        }
        Some(Command::Save { yes }) => {
            if !yes && !confirmed(out, input) {
                let _ = writeln!(out, "Nothing written.");
                return Ok(1);
            }
            device.save()?;
            let text = "Saved. They'll come back after the transmitter loses power.".to_owned();
            (Json::obj([("saved", Json::Bool(true))]), text, false)
        }
    };
    let _ = writeln!(out, "{}", if args.json { json.dumps() } else { text });
    if changed && !args.json {
        let _ = writeln!(out, "This lasts until the transmitter loses power. arctis save keeps it.");
    }
    Ok(0)
}

fn set_eq<T: Transport>(device: &mut Arctis<T>, values: &[String]) -> Result<(), Error> {
    match values {
        [] => Ok(()),
        [name] => {
            let name = name.to_lowercase();
            match EQ_PRESETS.iter().find(|(n, _)| *n == name && *n != "custom") {
                Some(&(_, preset)) => device.set_eq_preset(preset),
                None => Err(Error(format!(
                    "Presets: {}. Or give ten numbers.",
                    EQ_PRESETS.iter().map(|(n, _)| *n).filter(|n| *n != "custom").collect::<Vec<_>>().join(", ")
                ))),
            }
        }
        _ => {
            let dbs: Vec<f64> = values
                .iter()
                .map(|v| v.trim().parse::<f64>().ok().filter(|db| !db.is_nan()))
                .collect::<Option<_>>()
                .ok_or_else(|| Error("EQ bands are numbers, in dB.".to_owned()))?;
            let dbs: [f64; 10] =
                dbs.try_into().ok().filter(|dbs: &[f64; 10]| dbs.iter().all(|db| db.abs() <= 10.0)).ok_or_else(
                    || Error(format!("Give ten bands from -10 to 10 dB, for {} Hz.", EQ_BANDS.join(" "))),
                )?;
            device.set_eq_bands(&dbs)
        }
    }
}

/// Asks before writing flash; only "yes" goes ahead.
fn confirmed(out: &mut dyn Write, input: &mut dyn BufRead) -> bool {
    let _ = write!(out, "Write the current settings to the transmitter's flash? Type yes: ");
    let _ = out.flush();
    let mut answer = String::new();
    input.read_line(&mut answer).is_ok() && answer.trim() == "yes"
}
