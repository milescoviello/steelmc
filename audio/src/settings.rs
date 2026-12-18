//! What's chosen, kept in ~/.config/steelmc/audio.json. The running process reads it again every half second, so a
//! change made with the command line takes effect straight away.

use crate::eq::Bands;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Whether it should be running.
    pub on: bool,
    /// Separate Game and Chat outputs.
    pub mix: bool,
    /// Where Game and Chat sit when no dial sets it: -100 is all Game, 100 all Chat.
    pub balance: i8,
    /// The headset output's EQ.
    pub eq: Option<Bands>,
    /// The microphone's EQ.
    pub mic_eq: Option<Bands>,
    /// The output to play to, by PipeWire node name, instead of the SteelSeries headset found.
    pub output: Option<String>,
    /// The microphone to take, by PipeWire node name, instead of the SteelSeries headset's.
    pub mic: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { on: false, mix: true, balance: 0, eq: None, mic_eq: None, output: None, mic: None }
    }
}

/// ~/.config/steelmc/audio.json, or under $XDG_CONFIG_HOME.
pub fn path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from)
        .join("steelmc/audio.json")
}

impl Settings {
    /// The settings in `path`: the defaults when there are none yet, an error when they can't be read.
    pub fn load(path: &Path) -> Result<Settings, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Settings::from_json(&value))
    }

    fn from_json(value: &Value) -> Settings {
        let default = Settings::default();
        let flag = |key: &str, or: bool| value.get(key).and_then(Value::as_bool).unwrap_or(or);
        let name = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        Settings {
            on: flag("on", default.on),
            mix: flag("mix", default.mix),
            balance: value
                .get("balance")
                .and_then(Value::as_i64)
                .map_or(default.balance, |b| i8::try_from(b.clamp(-100, 100)).unwrap_or(0)),
            eq: bands(value.get("eq")),
            mic_eq: bands(value.get("mic_eq")),
            output: name("output"),
            mic: name("mic"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "on": self.on,
            "mix": self.mix,
            "balance": self.balance,
            "eq": self.eq.map(|b| b.to_vec()),
            "mic_eq": self.mic_eq.map(|b| b.to_vec()),
            "output": self.output,
            "mic": self.mic,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default() + "\n";
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Ten gains within the limits, or none.
fn bands(value: Option<&Value>) -> Option<Bands> {
    let gains: Vec<f64> = value?.as_array()?.iter().filter_map(Value::as_f64).collect();
    let bands: Bands = gains.try_into().ok()?;
    bands.iter().all(|g| g.abs() <= crate::eq::LIMIT).then_some(bands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_go_through_the_file_unchanged() {
        let dir = std::env::temp_dir().join(format!("steelmc-audio-settings-{}", std::process::id()));
        let path = dir.join("nested/audio.json");
        assert_eq!(Settings::load(&path), Ok(Settings::default()));
        let settings = Settings {
            on: true,
            mix: false,
            balance: -40,
            eq: Some(crate::eq::OUTPUT_PRESETS[1].1),
            mic_eq: None,
            output: Some("alsa_output.usb-x".into()),
            mic: None,
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), Ok(settings));
        std::fs::write(&path, "{").unwrap();
        assert!(Settings::load(&path).unwrap_err().contains("audio.json"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn values_out_of_range_are_not_taken() {
        let settings =
            Settings::from_json(&json!({"balance": 300, "eq": [0, 0, 0, 0, 0, 0, 0, 0, 0, 40], "mic_eq": [1]}));
        assert_eq!((settings.balance, settings.eq, settings.mic_eq), (100, None, None));
    }
}
