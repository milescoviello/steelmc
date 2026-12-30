use super::device::Call;
use super::plate::DEPTHS;
use super::words::{EFFECTS, FEATURES};
use super::{KeyboardPage, NameAsk, Then};
use crate::ask::Question;
use crate::text::plural;
use steelmc_common::{py_g, py_round};

impl KeyboardPage {
    pub(super) fn apply(&mut self, call: Call, message: String) {
        self.submit(move |keyboard| {
            let done = keyboard.call(&call);
            Box::new(move |page: &mut KeyboardPage| match done {
                Ok(_) => {
                    page.status.say(message, "");
                    page.refresh();
                }
                Err(e) => page.status.say(e.to_string(), "bad"),
            })
        });
    }

    pub fn apply_actuation(&mut self) {
        let (names, mm) = (self.selected_keys(), DEPTHS[self.depth]);
        if !names.is_empty() {
            let message = format!("Set {} key{} to {mm:.1} mm.", names.len(), plural(names.len()));
            self.apply(Call::SetActuation(names, mm), message);
        }
    }

    pub fn apply_rapid(&mut self, on: bool) {
        let names = self.selected_keys();
        if names.is_empty() {
            return;
        }
        let distance = on.then(|| py_round(self.rapid_distance, 1));
        let what = distance.map_or_else(|| "off".to_owned(), |d| format!("on at {} mm", py_g(d)));
        let message = format!("Rapid trigger {what} for {} key{}.", names.len(), plural(names.len()));
        self.apply(Call::SetRapid(names, on, distance), message);
    }

    pub fn apply_protection(&mut self, on: bool) {
        let names = self.selected_keys();
        if names.is_empty() {
            return;
        }
        let deeper = on.then(|| py_round(self.protection_deeper, 1));
        let what = deeper.map_or_else(|| "off".to_owned(), |d| format!("on, {} mm deeper,", py_g(d)));
        let message = format!("Protection {what} for {} key{}.", names.len(), plural(names.len()));
        self.apply(Call::SetProtection(names, on, deeper), message);
    }

    /// Clicking rapid tap's box has flipped it already.
    pub fn apply_rapid_tap(&mut self) {
        let (on, pairs) = (self.rapid_tap, self.rapid_pairs.replace(',', " "));
        let typed: Vec<&str> = pairs.split_whitespace().collect();
        let pairs: Vec<String> = typed.iter().map(|p| self.read_pair(p)).collect();
        if on && pairs.is_empty() {
            self.rapid_tap = false;
            self.status.say("Rapid tap needs a pair of keys, like A/D.", "bad");
            return;
        }
        let message = if on {
            format!("Rapid tap on for {}: the last one pressed wins.", typed.join(" "))
        } else {
            "Rapid tap off.".to_owned()
        };
        self.apply(Call::SetRapidTap(on, pairs), message);
    }

    pub fn apply_effect(&mut self) {
        let index = self.effect.index.unwrap_or(0);
        let (label, args, default) = EFFECTS[index];
        let color = default.filter(|d| *d != self.effect_color).map(|_| self.effect_color.clone());
        let mouse = self.effect_mouse.then(|| "--mouse".to_owned());
        let args = args.map(|a| a.iter().map(|w| (*w).to_owned()).chain(mouse).collect());
        self.apply(Call::Lights(args, color), format!("Lighting set: {}.", label.to_lowercase()));
    }

    pub fn toggle_feature(&mut self, name: &str, on: bool) {
        let label = FEATURES.iter().find(|(n, ..)| *n == name).map_or(name, |(_, label, _)| *label);
        let call = if on { Call::Start(name.to_owned()) } else { Call::Stop(name.to_owned()) };
        self.apply(call, format!("{label}: {}.", if on { "on" } else { "off" }));
    }

    pub fn stop_job(&mut self, name: &str) {
        self.apply(Call::Stop(name.to_owned()), format!("Turned off {name}."));
    }

    pub fn use_preset(&mut self) {
        let name = self.preset.text().to_owned();
        if !name.is_empty() {
            self.apply(Call::UsePreset(name.clone()), format!("Using {name}."));
        }
    }

    pub fn save_preset(&mut self) {
        match self.name_ask.clone() {
            NameAsk::Ask => self.naming = Some(String::new()),
            NameAsk::Always(name, ok) => self.named(&name, ok),
        }
    }

    pub fn named(&mut self, name: &str, ok: bool) {
        self.naming = None;
        let name = name.trim();
        if ok && !name.is_empty() {
            self.apply(Call::SavePreset(name.to_owned()), format!("Saved {name}."));
        }
    }

    pub fn delete_preset(&mut self) {
        let name = self.preset.text().to_owned();
        if name.is_empty() {
            return;
        }
        let question = Question {
            title: "Delete setup",
            text: format!("Delete {name} from this computer?"),
            yes: "Delete",
            then: Then::DeletePreset(name),
        };
        if let Some(then) = self.confirm.ask(&mut self.asking, question) {
            self.answered(then);
        }
    }

    pub fn save(&mut self) {
        let question = Question {
            title: "Save to keyboard",
            text: "Write the current settings to the keyboard's flash, replacing its active saved config?".to_owned(),
            yes: "Save to keyboard",
            then: Then::Save,
        };
        if let Some(then) = self.confirm.ask(&mut self.asking, question) {
            self.answered(then);
        }
    }

    pub fn answered(&mut self, then: Then) {
        match then {
            Then::Save => self.apply(Call::Save, "Saved to the keyboard.".to_owned()),
            Then::DeletePreset(name) => self.apply(Call::DeletePreset(name.clone()), format!("Deleted {name}.")),
        }
    }

    pub fn show_report(&mut self, name: &str) {
        "Reading the keyboard.".clone_into(&mut self.report);
        let name = name.to_owned();
        self.submit(move |keyboard| {
            let read = keyboard.call(&Call::Report(name));
            Box::new(move |page: &mut KeyboardPage| {
                page.report = match read {
                    Ok(text) => page.named_in(&text),
                    Err(e) => e.to_string(),
                };
            })
        });
    }

    pub fn sync_ss_lights(&mut self) {
        let message = "Every key bound on the SteelSeries layer lights up while it's held.".to_owned();
        self.apply(Call::SyncSsLights, message);
    }

    pub fn ss_color_picked(&mut self, color: &str) {
        color.clone_into(&mut self.ss_color);
        let message = format!("While the SteelSeries key is held, its keys glow {color}. Save to keep it.");
        self.apply(Call::SetSsLightColor(color.to_owned()), message);
    }

    pub fn save_shortcut(&mut self) {
        let Some(key) = self.shortcut_target() else { return };
        let kind = self.shortcut_kind.value().cloned().unwrap_or_default();
        let value = self.shortcut_value.trim().to_owned();
        if ["keys", "text", "command"].contains(&kind.as_str()) && value.is_empty() {
            self.status.say("Say what the shortcut should do first.", "bad");
            return;
        }
        let value = if kind == "keys" { self.board.legend.read_action(&value) } else { value };
        self.shortcut_value.clear();
        let message = format!("Saved the shortcut on {}.", self.board.legend.label(&key));
        self.apply(Call::AddShortcut(key, kind, value), message);
    }

    pub fn remove_shortcut(&mut self) {
        if let Some(key) = self.shortcut_target() {
            let message = format!("Removed the shortcut on {}.", self.board.legend.label(&key));
            self.apply(Call::RemoveShortcut(key), message);
        }
    }
}
