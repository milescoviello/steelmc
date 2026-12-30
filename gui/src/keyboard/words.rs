use super::plate::key_label;
use crate::other::input::at;
use crate::text::pretty_action;
use serde_json::Value;
use steelmc_common::Json;

pub const BIND_LAYERS: [(&str, &str); 3] =
    [("Normally", "base"), ("While the SteelSeries key is held", "ss"), ("On a deeper press", "deep")];
pub fn bind_action_kinds() -> Vec<(&'static str, &'static str)> {
    crate::mouse::ACTION_KINDS.iter().copied().filter(|(_, kind)| *kind != "dpi").collect()
}

pub const OTHER_CONTROLS: [(&str, &str); 4] = [
    ("Wheel up", "WHEEL_UP"),
    ("Wheel down", "WHEEL_DOWN"),
    ("Wheel press", "WHEEL_PRESS"),
    ("Button under the wheel", "MEDIA_BUTTON"),
];
const CAP_MEDIA: [(&str, &str); 7] = [
    ("play-pause", "Play"),
    ("next", "Next"),
    ("previous", "Prev"),
    ("stop", "Stop"),
    ("mute", "Mute"),
    ("volume-up", "Vol+"),
    ("volume-down", "Vol-"),
];
type Label = &'static str;
type AnalogArgs = Option<&'static [&'static str]>;
type PressedKeyColor = Option<&'static str>;
pub type Effect = (Label, AnalogArgs, PressedKeyColor);
pub const EFFECTS: [Effect; 7] = [
    ("Your normal lighting", None, None),
    ("Keys glow as you press, over normal lighting", Some(&["lights", "--keep"]), Some("ffffff")),
    ("Keys glow as you press, on a dark board", Some(&["lights"]), Some("ff5a00")),
    ("Ripples from each press", Some(&["lights", "--effect", "ripple"]), None),
    ("Follow the music", Some(&["lights", "--effect", "music"]), None),
    ("CPU and memory on the F row", Some(&["lights", "--effect", "stats"]), None),
    ("Heatmap of what you press", Some(&["lights", "--effect", "heatmap"]), None),
];
pub const AUTO_LIGHTS: [&str; EFFECTS.len()] = ["off", "glow-keep", "glow", "ripple", "music", "stats", "heatmap"];
pub const FEATURES: [(&str, &str, &str); 2] = [
    ("oled", "Key depth on the keyboard's screen", "Shows how far each key is pressed on the small display."),
    (
        "gamesense",
        "Lights from games",
        "Games that send GameSense events light the keys, in the lighting effect's place. A game that's already open \
         needs a restart to find it.",
    ),
];
/// Keys the keyboard keeps for its own settings while its SteelSeries key is held.
pub const SHORTCUT_TAKEN: [&str; 5] = ["Q", "I", "O", "T", "LGUI"];
pub const SHORTCUT_KINDS: [(&str, &str, &str); 7] = [
    ("Press keys", "keys", "ctrl+c"),
    ("Type text", "text", "hello"),
    ("Run a command", "command", "firefox"),
    ("Volume up", "volume+", ""),
    ("Volume down", "volume-", ""),
    ("Brightness up", "brightness+", ""),
    ("Brightness down", "brightness-", ""),
];
/// What the screen can be pinned to: the daemon's own names, in the order its hotkey cycles them.
pub const SCREEN_MODES: [(&str, &str); 5] = [
    ("Automatic", "auto"),
    ("System stats", "idle"),
    ("Lyrics", "lyrics"),
    ("Local model stats", "qwen"),
    ("Game stats", "game"),
];
const SCREEN_SOURCES: [(&str, &str); 6] = [
    ("notify", "a message"),
    ("idle", "system stats"),
    ("lyrics", "lyrics"),
    ("qwen", "local model stats"),
    ("game", "game stats"),
    ("video", "a video"),
];

pub fn screen_source(name: &str) -> String {
    SCREEN_SOURCES.iter().find(|(n, _)| *n == name).map_or(name, |(_, s)| *s).to_owned()
}

pub fn shortcut_label(key: &str) -> String {
    if key == "SS" { "Tap the SteelSeries key alone".to_owned() } else { format!("SteelSeries + {}", key_label(key)) }
}

pub fn control_label(name: &str) -> Option<&'static str> {
    OTHER_CONTROLS.iter().find(|(_, n)| *n == name).map(|(label, _)| *label)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub fn binding_label(entry: &Json, layer: &str) -> String {
    let action = at(entry, "action").as_str().unwrap_or("");
    if at(entry, "default").truthy() && (layer == "base" || action == "none") {
        return String::new();
    }
    if action.starts_with("builtin:") {
        return "Fn".to_owned();
    }
    if action.starts_with("raw:") {
        return "Custom".to_owned();
    }
    if let Some(media) = action.strip_prefix("media:") {
        return CAP_MEDIA.iter().find(|(m, _)| *m == media).map_or(media, |(_, label)| *label).to_owned();
    }
    let label = pretty_action(action);
    label.strip_prefix("Key ").map_or(label.clone(), str::to_owned)
}

pub fn binding_changes(before: &Json, after: &Json) -> Vec<(String, String, String)> {
    let mut items = Vec::new();
    for table in ["layers", "wheel"] {
        for (layer, entries) in at(before, table).as_obj().unwrap_or_default() {
            for (key, entry) in entries.as_obj().unwrap_or_default() {
                let now = at(at(at(at(after, table), layer), key), "raw");
                let action = at(entry, "action").as_str().unwrap_or("");
                if now != at(entry, "raw") && !action.starts_with("raw:") {
                    items.push((key.clone(), action.to_owned(), layer.clone()));
                }
            }
        }
    }
    items
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub name: String,
    pub on: bool,
    pub command: String,
    pub age: String,
}

pub fn parse_jobs(status: &str) -> Vec<Job> {
    status.lines().filter_map(|line| job(line.trim())).collect()
}

impl Job {
    pub fn program(&self) -> &str {
        self.command.split_whitespace().next().unwrap_or_default()
    }
}

/// `(\S+)\s+(on|off)\s+(.*?)\s+\((.*)\)`, matched the way Python's regex engine does: the gap before the command
/// as long as it can be, the command as short as it can be.
fn job(line: &str) -> Option<Job> {
    let name_end = line.find(char::is_whitespace)?;
    let (name, rest) = line.split_at(name_end);
    let rest = rest.trim_start();
    let (on, rest) = if let Some(r) = rest.strip_prefix("on") { (true, r) } else { (false, rest.strip_prefix("off")?) };
    let gap = rest.len() - rest.trim_start().len();
    for start in (1..=gap).rev().filter(|&i| rest.is_char_boundary(i)) {
        for end in (start..rest.len()).filter(|&i| rest.is_char_boundary(i)) {
            if let Some(age) = age_after(&rest[end..]) {
                let command = rest[start..end].to_owned();
                return Some(Job { name: name.to_owned(), on, command, age: age.to_owned() });
            }
        }
    }
    None
}

fn age_after(text: &str) -> Option<&str> {
    let bracketed = text.trim_start();
    if bracketed.len() == text.len() {
        return None;
    }
    bracketed.strip_prefix('(')?.strip_suffix(')')
}

pub fn jobs_of(data: &Value) -> Vec<Job> {
    data.as_array()
        .into_iter()
        .flatten()
        .map(|j| Job {
            name: text(&j["name"]).to_owned(),
            on: j["on"] == true,
            command: text(&j["command"]).to_owned(),
            age: text(&j["age"]).to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{AUTO_LIGHTS, EFFECTS};

    #[test]
    fn automatic_lights_are_the_same_effects_in_the_same_order() {
        for ((label, args, _), auto) in EFFECTS.iter().zip(AUTO_LIGHTS) {
            let as_auto = args.map_or("off".to_owned(), |args| {
                let effect = args.iter().skip_while(|a| **a != "--effect").nth(1).unwrap_or(&"glow");
                if args.contains(&"--keep") { format!("{effect}-keep") } else { (*effect).to_owned() }
            });
            assert_eq!(auto, as_auto, "{label}");
        }
    }
}
