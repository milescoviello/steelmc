use super::device::KeyboardError;
use super::plate::{DEPTHS, RAPID_TRIGGER_MODE, Shape};
use super::words::{BIND_LAYERS, EFFECTS, Job, binding_label, jobs_of, shortcut_label};
use super::{KeyboardPage, RAPID_TIP, controller};
use crate::other::ON_OTHER_DEVICES;
use crate::other::input::at;
use crate::widgets::cap::TRAVEL_MM;
use serde_json::Value;
use steelmc_common::{Json, py_g};

/// `release` is the closest reading to the level's own number.
pub fn depth_index(key: &Value) -> usize {
    let release = key["release"].as_f64().unwrap_or(0.0);
    let mut best = 0;
    for (i, d) in DEPTHS.iter().enumerate() {
        if (d - release).abs() < (DEPTHS[best] - release).abs() {
            best = i;
        }
    }
    best
}

pub fn key_depth(key: &Value) -> f64 {
    DEPTHS[depth_index(key)]
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

const MODELS_HERE: &str = "the Apex Pro Gen 3, and the first Apex Pro and Apex Pro TKL";

impl KeyboardPage {
    pub fn refresh(&mut self) {
        self.submit(|keyboard| {
            let read = keyboard.read();
            let elsewhere = if read.is_err() { keyboard.elsewhere() } else { None };
            Box::new(move |page: &mut KeyboardPage| match read {
                Ok((data, bindings)) => page.loaded(&data, bindings),
                Err(e) => page.lost(&e, elsewhere.as_deref()),
            })
        });
    }

    fn loaded(&mut self, data: &Value, bindings: Option<Json>) {
        self.retry = false;
        self.content = true;
        self.save_enabled = true;
        let info = &data["info"];
        info["model"].as_str().unwrap_or("Apex Pro Gen 3").clone_into(&mut self.connection);
        self.settings = info["keys"].as_object().cloned().unwrap_or_default();
        self.board.fit(Shape::with_sensors(self.settings.keys()));
        let firmware = info["firmware"].as_str().unwrap_or("");
        self.firmware = format!("firmware {firmware}, {} keys with sensors", self.settings.len());
        self.show_rapid_tap(&info["rapid_tap"]);
        self.show_protection(&data["protection"]);
        self.shortcuts = data["shortcuts"].as_object().cloned().unwrap_or_default();
        self.controller_config =
            if truthy(&data["controller"]) { data["controller"].clone() } else { controller::defaults() };
        self.show_pad();
        let jobs = jobs_of(&data["jobs"]);
        self.controller_on = jobs.iter().any(|j| j.on && j.name == "input" && j.command == "map");
        self.bindings = bindings.filter(|b| *b != Json::Null);
        self.show_bindings_state();
        self.show_caps();
        let current = self.preset.text().to_owned();
        let presets: Vec<String> =
            data["presets"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_owned)).collect();
        self.preset = crate::widgets::choice::Choice::new(presets.iter().map(|p| (p.clone(), p.clone())));
        self.preset.pick(&current);
        self.show_jobs(&jobs);
        self.app_rules = data["app_rules"].clone();
        self.apps_on = jobs.iter().any(|j| j.on && j.program() == "auto");
        self.show_app_rules();
        self.show_shortcuts();
        self.selection_changed();
        if info["changes"] == "experimental" {
            let model = info["model"].as_str().unwrap_or("keyboard");
            self.status.say(
                format!(
                    "Changing settings on the {model} is experimental: nobody has tried it on a real one yet. Unplugging \
                     undoes anything not saved."
                ),
                "warn",
            );
        } else if info["changes"] == "partly tested" {
            let model = info["model"].as_str().unwrap_or("keyboard");
            self.status.say(
                format!(
                    "The SteelSeries layer's glow colour is experimental on the {model}: nobody has tried it on a real one \
                     yet. Unplugging undoes anything not saved."
                ),
                "warn",
            );
        } else if self.status.text.is_empty() {
            self.status.say("Changes apply right away. Save to keep them after a replug.", "");
        }
    }

    pub(super) fn show_shortcuts(&mut self) {
        let mut listed: Vec<(&String, &Value)> = self.shortcuts.iter().collect();
        listed.sort_by(|a, b| a.0.cmp(b.0));
        let line = |(k, v): (&String, &Value)| format!("{}: {}", shortcut_label(k, &self.board.legend), py_text(v));
        self.shortcut_list = listed.into_iter().map(line).collect::<Vec<_>>().join("\n");
    }

    fn show_protection(&mut self, protection: &Value) {
        self.protection = protection["keys"].as_object().cloned().unwrap_or_default();
        self.protection_enabled = !self.protection.is_empty();
        self.protection_tip = if self.protection_enabled {
            let ms = protection["ms"].as_u64().unwrap_or(0);
            format!(
                "Protection: when a key around it fires, this key has to be pressed this much deeper for up to {ms} ms, \
                 so a slip doesn't type. It ends sooner if you let go of the key that fired."
            )
        } else {
            "This needs a newer apex-analog.".to_owned()
        };
    }

    fn show_rapid_tap(&mut self, rapid_tap: &Value) {
        let known = !rapid_tap.is_null();
        self.rapid_tap_enabled = known;
        self.rapid_tap_tip = if known {
            RAPID_TIP.to_owned()
        } else {
            "This needs apex-analog's daemon on newer code: run apex-analog stop, and it starts again on it.".to_owned()
        };
        if !known {
            return;
        }
        self.rapid_tap = rapid_tap["on"] == true;
        let pairs = rapid_tap["pairs"].as_array().cloned().unwrap_or_default();
        if !pairs.is_empty() {
            let pair =
                |p: &Value| self.show_pair(&py_text(&p["a"]), &py_text(&p["b"]), p["mode"].as_str().unwrap_or(""));
            self.rapid_pairs = pairs.iter().map(pair).collect::<Vec<_>>().join(" ");
        }
    }

    fn show_bindings_state(&mut self) {
        let bindings = self.bindings.clone();
        let color = bindings.as_ref().map(|b| at(b, "ss_light_color")).filter(|c| c.truthy());
        if let Some(color) = color {
            self.ss_color = color.py_str();
        }
        if bindings.as_ref().is_some_and(Json::truthy) && self.bindings_original.is_none() {
            self.bindings_original.clone_from(&bindings);
        }
        self.bindings_enabled = bindings.is_some();
        (if bindings.is_some() { "" } else { "This needs a newer apex-analog." }).clone_into(&mut self.bindings_tip);
        if bindings.is_none() && self.mode == "bindings" {
            self.set_mode("actuation");
        }
    }

    pub(super) fn lost(&mut self, error: &KeyboardError, elsewhere: Option<&str>) {
        self.content = false;
        self.save_enabled = false;
        elsewhere.unwrap_or("Keyboard not reachable").clone_into(&mut self.connection);
        self.firmware.clear();
        self.retry = true;
        match elsewhere {
            Some(_) => self.status.say(format!("{ON_OTHER_DEVICES} This page is for {MODELS_HERE}."), ""),
            None => self.status.say(error.to_string(), "bad"),
        }
    }

    pub(super) fn show_caps(&mut self) {
        if self.mode == "bindings" && self.bindings.as_ref().is_some_and(Json::truthy) {
            self.show_binding_caps();
        } else {
            self.show_actuation_caps();
        }
    }

    fn show_actuation_caps(&mut self) {
        for name in self.board.names() {
            let key = self.settings.get(&name).cloned().filter(truthy);
            self.board.set_live(&name, key.is_some());
            let Some(key) = key else {
                let cap = self.board.cap_mut(&name);
                cap.set_detail("", None, false);
                cap.tip.clear();
                continue;
            };
            let mm = key_depth(&key);
            let rapid = key["mode"].as_i64() == Some(RAPID_TRIGGER_MODE);
            let shortcut = self.shortcuts.get(&name).filter(|s| truthy(s)).map(py_text);
            let distance = key
                .get("rapid_distance")
                .filter(|d| truthy(d))
                .map(|d| format!(" at {} mm", py_g(d.as_f64().unwrap_or(0.0))));
            let press = key["press"].as_f64().unwrap_or(0.0);
            let protection = self.protection.get(&name).filter(|p| p["on"] == true).map(|p| p["deeper"].clone());
            let cap = self.board.cap_mut(&name);
            cap.fires_at = Some(press);
            cap.set_detail(
                format!("{mm:.1}{}", if rapid { " R" } else { "" }),
                Some(press / TRAVEL_MM),
                rapid || shortcut.is_some(),
            );
            cap.protected = protection.is_some();
            let rapid_tip =
                if rapid { format!(", rapid trigger{}", distance.unwrap_or_default()) } else { String::new() };
            let protection_tip = protection
                .map(|d| format!(", protected by {} mm", py_g(d.as_f64().unwrap_or(0.0))))
                .unwrap_or_default();
            let shortcut_tip = shortcut.map(|s| format!(". With the SteelSeries key: {s}")).unwrap_or_default();
            cap.tip = format!("Fires at {mm:.1} mm{rapid_tip}{protection_tip}{shortcut_tip}");
        }
    }

    pub(super) fn bind_layer_name(&self) -> String {
        self.bind_layer.value().cloned().unwrap_or_default()
    }

    pub(super) fn binding_entry(&self, name: &str, layer: Option<&str>) -> Option<Json> {
        let layer = layer.map_or_else(|| self.bind_layer_name(), str::to_owned);
        let bindings = self.bindings.as_ref().filter(|b| b.truthy())?;
        let table =
            if matches!(name, "WHEEL_UP" | "WHEEL_DOWN") { at(bindings, "wheel") } else { at(bindings, "layers") };
        table.get(&layer)?.get(name).cloned()
    }

    fn show_binding_caps(&mut self) {
        let layer = self.bind_layer_name();
        let when = BIND_LAYERS[self.bind_layer.index.unwrap_or(0)].0;
        for name in self.board.names() {
            let entry = self.binding_entry(&name, Some(&layer));
            self.board.set_live(&name, entry.is_some());
            let legend = self.board.legend.clone();
            let cap = self.board.cap_mut(&name);
            if let Some(entry) = entry.filter(Json::truthy) {
                let default = at(&entry, "default").truthy();
                cap.set_detail(binding_label(&entry, &layer, &legend), None, !default);
                let action = at(&entry, "action").py_str();
                let action = if action.starts_with("builtin:") {
                    "one of the keyboard's own functions".to_owned()
                } else {
                    legend.show_action(&action)
                };
                let changed = if default { "" } else { " (changed)" };
                cap.tip = format!("{when}: {action}{changed}");
            } else {
                cap.set_detail("", None, false);
                (if layer == "deep" { "No sensor, so no deeper press" } else { "" }).clone_into(&mut cap.tip);
            }
        }
    }

    pub fn set_mode(&mut self, mode: &str) {
        let mode = if mode == "bindings" && self.bindings.as_ref().is_some_and(Json::truthy) {
            "bindings"
        } else {
            "actuation"
        };
        self.mode = mode;
        self.board.picked.clear();
        self.bind_control = None;
        self.bind_other.index = Some(0);
        self.show_caps();
        self.selection_changed();
    }

    fn show_jobs(&mut self, jobs: &[Job]) {
        let running: Vec<&Job> = jobs.iter().filter(|j| j.on).collect();
        let lights = running.iter().find(|j| j.name == "lights");
        self.show_effect(lights.map(|j| j.command.as_str()));
        self.lights_taken = match lights.map(|j| j.program()) {
            Some("auto") => "Switch by app picks the lighting now. Using this one turns that off.",
            Some("gamesense") => "Games light the keys now. Using this one turns that off.",
            _ => "",
        };
        for (name, on) in &mut self.features {
            *on = running.iter().any(|j| j.program() == name);
        }
        (if running.is_empty() { "Nothing else is running." } else { "" }).clone_into(&mut self.jobs_label);
        self.turn_off = running.iter().map(|j| (j.name.clone(), j.command.clone())).collect();
    }

    fn show_effect(&mut self, command: Option<&str>) {
        let words: Vec<&str> = command.map(|c| c.split_whitespace().collect()).unwrap_or_default();
        let plain: Vec<&str> =
            words.iter().copied().filter(|w| !is_hex_color(w) && *w != "--color" && *w != "--mouse").collect();
        self.effect_mouse = words.contains(&"--mouse");
        self.effect.index = Some(0);
        for (i, (_, args, _)) in EFFECTS.iter().enumerate() {
            if args.is_some_and(|a| !words.is_empty() && a == plain.as_slice()) {
                self.effect.index = Some(i);
            }
        }
        if let Some(at) = words.iter().position(|w| *w == "--color") {
            if let Some(color) = words.get(at + 1) {
                self.effect_color = color.to_lowercase();
            }
        }
    }

    pub fn effect_picked(&mut self) {
        if let Some(default) = self.effect.value().and_then(|i| EFFECTS[*i].2) {
            default.clone_into(&mut self.effect_color);
        }
    }

    pub fn effect_has_color(&self) -> bool {
        self.effect.value().is_some_and(|i| EFFECTS[*i].2.is_some())
    }
}

fn is_hex_color(word: &str) -> bool {
    word.len() == 6 && word.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn py_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_owned(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        other => other.to_string(),
    }
}
