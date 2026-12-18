//! What the commands say: the changes they make to the settings, `status` and `list`.

use crate::eq::{self, Bands, MIC_PRESETS, OUTPUT_PRESETS};
use crate::pw::{Graph, SINK, SOURCE, VENDOR};
use crate::settings::Settings;
use serde_json::Value;
use std::fmt::Write;

/// A change to the settings, as typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Mix(bool),
    Balance(i8),
    Eq(Option<Bands>),
    MicEq(Option<Bands>),
    Output(Option<String>),
    Mic(Option<String>),
}

/// The settings with `change` made, and what to say about it.
pub fn change(settings: &Settings, change: Change) -> (Settings, String) {
    let mut new = settings.clone();
    let said = match change {
        Change::Mix(true) => {
            new.mix = true;
            "Game and Chat: on.".to_owned()
        }
        Change::Mix(false) => {
            new.mix = false;
            "Game and Chat: off.".to_owned()
        }
        Change::Balance(balance) => {
            new.balance = balance;
            let mix = crate::mix::Mix::from_balance(balance);
            format!("Balance: Game {}%, Chat {}%, when the headset has no dial to set it.", mix.game, mix.chat)
        }
        Change::Eq(bands) => {
            new.eq = bands;
            format!("EQ: {}.", bands_text(bands.as_ref(), &OUTPUT_PRESETS))
        }
        Change::MicEq(bands) => {
            new.mic_eq = bands;
            format!("Mic EQ: {}.", bands_text(bands.as_ref(), &MIC_PRESETS))
        }
        Change::Output(name) => {
            new.output.clone_from(&name);
            format!("Output: {}.", name.as_deref().unwrap_or("the SteelSeries headset found"))
        }
        Change::Mic(name) => {
            new.mic.clone_from(&name);
            format!("Mic: {}.", name.as_deref().unwrap_or("the headset's own"))
        }
    };
    (new, said)
}

/// `bass (6 5 4 2 0 0 0 0 0 0 dB)`, or `off`.
pub fn bands_text(bands: Option<&Bands>, presets: &[(&'static str, Bands)]) -> String {
    match bands {
        None => "off".to_owned(),
        Some(bands) => match eq::preset_name(bands, presets) {
            Some(name) => format!("{name} ({} dB)", eq::describe(bands)),
            None => format!("{} dB", eq::describe(bands)),
        },
    }
}

/// What `status` shows: the settings, and what the running process reported.
pub fn status(settings: &Settings, pid: Option<u32>, state: Option<&Value>) -> String {
    let mut out = String::new();
    let field = |key: &str| state.and_then(|s| s.get(key));
    let text = |key: &str| field(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    match pid {
        Some(pid) if field("running") == Some(&Value::Bool(true)) => {
            let _ = writeln!(out, "Running (process {pid}), playing to {}.", text("output"));
        }
        Some(pid) => {
            let _ = writeln!(out, "Running (process {pid}), waiting: {}", text("note"));
        }
        None if settings.on => out.push_str("On, but not running: `steelmc-audio on` starts it again.\n"),
        None => out.push_str("Off. `steelmc-audio on` starts it.\n"),
    }
    let percent = |key: &str| field(key).and_then(Value::as_u64).map_or_else(|| "?".to_owned(), |v| v.to_string());
    let mix = match (settings.mix, pid.and(field("mix")).and_then(Value::as_str)) {
        (false, _) => "off".to_owned(),
        (true, Some("the headset")) => "on; the headset mixes them itself, so its dial isn't followed here".to_owned(),
        (true, Some("dial")) => {
            format!("on, set by the headset's dial: Game {}%, Chat {}%", percent("game"), percent("chat"))
        }
        (true, _) => {
            let mix = crate::mix::Mix::from_balance(settings.balance);
            format!("on, Game {}% and Chat {}% (`steelmc-audio balance`)", mix.game, mix.chat)
        }
    };
    let _ = writeln!(out, "Game and Chat: {mix}");
    if let Some(e) = pid.and(field("dial_error")).and_then(Value::as_str) {
        let _ = writeln!(out, "The headset's dial can't be read: {e}");
    }
    let _ = writeln!(out, "EQ: {}", bands_text(settings.eq.as_ref(), &OUTPUT_PRESETS));
    let mic = field("mic").and_then(Value::as_str).map(|m| format!(", on {m}")).unwrap_or_default();
    let _ = writeln!(
        out,
        "Mic EQ: {}{}",
        bands_text(settings.mic_eq.as_ref(), &MIC_PRESETS),
        if settings.mic_eq.is_some() { mic } else { String::new() }
    );
    if let Some(name) = &settings.output {
        let _ = writeln!(out, "Output chosen: {name}");
    }
    if let Some(name) = &settings.mic {
        let _ = writeln!(out, "Mic chosen: {name}");
    }
    out
}

/// What `list` shows: every output and microphone, SteelSeries ones marked.
pub fn list(graph: &Graph) -> String {
    let mut out = String::new();
    for (title, class) in [("Outputs", SINK), ("Microphones", SOURCE)] {
        let _ = writeln!(out, "{title}:");
        for node in graph.of_class(class) {
            let steelseries = graph.devices.iter().any(|d| Some(d.id) == node.device && d.vendor == Some(VENDOR));
            let _ = writeln!(
                out,
                "  {}{}\n      {}",
                node.description,
                if steelseries { "  (SteelSeries)" } else { "" },
                node.name
            );
        }
    }
    out
}
