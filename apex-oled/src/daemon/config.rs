//! apex-oledd's settings: the defaults, with ~/.config/apex-oled/config.toml merged over them one level deep.

use std::path::Path;
use steelmc_common::Json;

/// The defaults, section by section, as apex-oledd ships them.
pub fn defaults() -> Json {
    let text = |items: &[&str]| Json::List(items.iter().map(|s| Json::from(*s)).collect());
    Json::obj([
        (
            "display",
            Json::obj([
                ("blank_on_lock", Json::Bool(true)),
                ("blank_on_idle", Json::Bool(false)),
                // blank after this many minutes without keyboard, mouse or gamepad input; 0 turns it off
                ("afk_minutes", Json::Int(5)),
                // input devices whose events don't mean anyone is at the keyboard, by part of their name
                ("afk_ignore", text(&["ydotoold", "passthrough", "sunshine"])),
                ("burnin_shift", Json::Int(2)),
                ("burnin_period", Json::Float(611.0)),
            ]),
        ),
        (
            "fonts",
            Json::obj([
                ("family", "condensed".into()),
                ("ui_size", Json::Int(10)),
                ("lyric_size", Json::Int(12)),
                ("small_size", Json::Int(9)),
                ("fallback", text(&["Noto Sans CJK JP", "Noto Emoji"])),
            ]),
        ),
        ("idle", Json::obj([("bars", text(&["ram", "vram"]))])),
        (
            "lyrics",
            Json::obj([
                ("album_art", Json::Bool(true)),
                ("art_mode", "auto".into()),
                ("art_size", Json::Int(34)),
                ("pause_hold", Json::Float(15.0)),
                ("gap_seconds", Json::Float(8.0)),
            ]),
        ),
        ("game", Json::obj([("enabled", Json::Bool(true)), ("mangohud_logs", "".into())])),
        (
            "video",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("fps", Json::Float(30.0)),
                ("offset", Json::Float(0.0)),
                ("tracks", Json::obj::<&str>([])),
            ]),
        ),
        (
            "qwen",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("backend", "auto".into()),
                ("strata_url", "http://127.0.0.1:8099".into()),
                ("clients", text(&["omp"])),
                ("command", "qwen-status".into()),
                ("slots_url", "http://127.0.0.1:8090/slots".into()),
            ]),
        ),
        (
            "hotkeys",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("modifier", "rightmeta".into()),
                (
                    "bindings",
                    Json::obj([
                        ("o", "cycle".into()),
                        ("i", "mode:idle".into()),
                        ("l", "mode:lyrics".into()),
                        ("q", "mode:qwen".into()),
                        ("a", "mode:auto".into()),
                        ("b", "blank".into()),
                    ]),
                ),
            ]),
        ),
        (
            "sources",
            Json::obj([
                ("notify", Json::Int(100)),
                ("game", Json::Int(30)),
                ("video", Json::Int(28)),
                ("qwen", Json::Int(25)),
                ("lyrics", Json::Int(20)),
                ("idle", Json::Int(0)),
            ]),
        ),
    ])
}

fn from_toml(value: toml::Value) -> Json {
    match value {
        toml::Value::String(s) => Json::Str(s),
        toml::Value::Integer(n) => Json::Int(n),
        toml::Value::Float(f) => Json::Float(f),
        toml::Value::Boolean(b) => Json::Bool(b),
        toml::Value::Datetime(d) => Json::Str(d.to_string()),
        toml::Value::Array(items) => Json::List(items.into_iter().map(from_toml).collect()),
        toml::Value::Table(table) => Json::Obj(table.into_iter().map(|(k, v)| (k, from_toml(v))).collect()),
    }
}

/// The defaults with a TOML file's sections merged over them; just the defaults when the file is missing or broken.
pub fn load(path: &Path) -> Json {
    let mut config = defaults();
    let Ok(text) = std::fs::read_to_string(path) else { return config };
    let Ok(user) = text.parse::<toml::Table>() else { return config };
    for (section, values) in user {
        let toml::Value::Table(values) = values else { continue };
        if config.get(&section).is_none() {
            config.insert(&section, Json::Obj(Vec::new()));
        }
        let Json::Obj(pairs) = &mut config else { unreachable!("the config is an object") };
        let (_, merged) = pairs.iter_mut().find(|(k, _)| *k == section).expect("just made");
        for (key, value) in values {
            merged.insert(&key, from_toml(value));
        }
    }
    config
}

/// A setting: `config[section][key]`.
pub fn setting<'a>(config: &'a Json, section: &str, key: &str) -> Option<&'a Json> {
    config.get(section).and_then(|s| s.get(key))
}

/// A number setting, or `default` when it isn't one.
pub fn number(config: &Json, section: &str, key: &str, default: f64) -> f64 {
    setting(config, section, key).and_then(Json::as_f64).unwrap_or(default)
}

/// An on/off setting, `default` when it's missing.
pub fn flag(config: &Json, section: &str, key: &str, default: bool) -> bool {
    setting(config, section, key).map_or(default, Json::truthy)
}

/// A font size from `[fonts]`.
pub fn font_size(config: &Json, key: &str) -> u32 {
    setting(config, "fonts", key).and_then(Json::as_i64).map_or(10, |n| n as u32)
}
