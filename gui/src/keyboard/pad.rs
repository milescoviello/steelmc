use super::KeyboardPage;
use super::board::Board;
use super::controller::{
    axis_of, controller_label, controller_rules, controller_short, next_axes, parse_controller_rules,
};
use super::device::Call;
use super::plate::{Shape, WASD};
use crate::legend::Legend;
use crate::text::plural;
use crate::widgets::choice::Choice;
use crate::widgets::number::Spin;
use crate::widgets::panel::Status;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub const LAYOUTS: [(&str, &[(&str, &str)]); 2] = [
    ("W A S D as the left stick", &[("W", "ly-"), ("S", "ly+"), ("A", "lx-"), ("D", "lx+")]),
    ("W A S D for driving", &[("W", "rt"), ("S", "lt"), ("A", "lx-"), ("D", "lx+")]),
];
pub const EVERY_KEY: &str = "Every key its own axis";
pub const CLEAR_ALL: &str = "Clear all";
/// Without Q, I, O and T, which the keyboard keeps for itself.
const TOGGLE_KEYS: &str = "ABCDEFGHJKLMNPRSUVWXYZ1234567890";
pub const DEADZONE: Spin = Spin { min: 0.0, max: 3.9, step: 0.1, decimals: 1, suffix: " mm" };
pub const FULL: Spin = Spin { min: 0.2, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };
pub const CURVE: Spin = Spin { min: 0.2, max: 4.0, step: 0.1, decimals: 1, suffix: "" };

#[allow(clippy::struct_excessive_bools)] // one for each switch and state in the window
pub struct Pad {
    pub board: Board,
    pub config: Value,
    pub running: bool,
    pub sensor_keys: HashSet<String>,
    pub state: String,
    pub run_text: String,
    pub run_enabled: bool,
    pub picked_label: String,
    pub roles_enabled: bool,
    pub shared_enabled: bool,
    pub type_again_enabled: bool,
    pub table: Vec<(String, String)>,
    pub toggle: Choice<Option<String>>,
    pub toggle_on: String,
    pub toggle_off: String,
    pub deadzone: f64,
    pub full: f64,
    pub curve: f64,
    pub type_too: bool,
    pub rules: String,
    pub status: Status,
    pub shown: bool,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn toggles(legend: &Legend) -> Vec<(String, Option<String>)> {
    let key = |k: char| (format!("SteelSeries + {}", legend.label(&k.to_string())), Some(k.to_string()));
    std::iter::once(("No toggle".to_owned(), None)).chain(TOGGLE_KEYS.chars().map(key)).collect()
}

pub fn quick_label(name: &str, legend: &Legend) -> String {
    name.replacen(&WASD.join(" "), &legend.labels(WASD), 1)
}

impl Pad {
    fn new(legend: &Legend) -> Pad {
        let mut board = Board::new();
        board.relabel(legend);
        Pad {
            board,
            config: super::controller::defaults(),
            running: false,
            sensor_keys: HashSet::new(),
            state: String::new(),
            run_text: "Start".to_owned(),
            run_enabled: true,
            picked_label: String::new(),
            roles_enabled: false,
            shared_enabled: false,
            type_again_enabled: false,
            table: Vec::new(),
            toggle: Choice::new(toggles(legend)),
            toggle_on: "00ff00".to_owned(),
            toggle_off: "ff0000".to_owned(),
            deadzone: 0.0,
            full: 0.2,
            curve: 0.2,
            type_too: false,
            rules: String::new(),
            status: Status::default(),
            shown: false,
        }
    }

    fn labels(&self, names: &[String]) -> String {
        self.board.legend.labels(names.iter().take(6).map(String::as_str))
    }

    pub(super) fn relabel(&mut self, legend: &Legend) {
        let sensors: Vec<String> = self.sensor_keys.iter().cloned().collect();
        if let Ok(typed) = parse_controller_rules(&self.rules, &sensors, &self.board.legend) {
            self.rules = controller_rules(&typed, legend);
        }
        self.board.relabel(legend);
        self.toggle.items = toggles(legend);
        self.show_state();
        self.selection_changed();
    }

    pub fn keys(&self) -> Map<String, Value> {
        self.config["keys"].as_object().cloned().unwrap_or_default()
    }

    fn loaded(&mut self, config: &Value, running: bool, sensor_keys: &[String]) {
        self.config = config.clone();
        self.running = running;
        self.sensor_keys = sensor_keys.iter().filter(|k| *k != "SS").cloned().collect();
        self.board.fit(Shape::with_sensors(sensor_keys.iter()));
        for name in self.board.names() {
            let live = self.sensor_keys.contains(&name);
            self.board.set_live(&name, live);
        }
        self.show_caps();
        self.show_table();
        let toggle = config["toggle"].as_str().map(str::to_owned);
        self.toggle.index = Some(self.toggle.find(&toggle).unwrap_or(0));
        self.toggle_on = text(&config["toggle_on"]);
        self.toggle_off = text(&config["toggle_off"]);
        self.deadzone = DEADZONE.fit(config["deadzone"].as_f64().unwrap_or(0.0));
        self.full = FULL.fit(config["full"].as_f64().unwrap_or(0.0));
        self.curve = CURVE.fit(config["curve"].as_f64().unwrap_or(0.0));
        self.type_too = config["type_too"].as_bool().unwrap_or(false);
        let keys = self.keys();
        self.rules = controller_rules(&keys, &self.board.legend);
        self.show_state();
        (if running { "Stop" } else { "Start" }).clone_into(&mut self.run_text);
        self.run_enabled = running || !keys.is_empty();
        self.selection_changed();
    }

    fn show_state(&mut self) {
        self.state = if self.running {
            match self.config["toggle"].as_str() {
                Some(t) => format!("Running. SteelSeries + {} turns it off and on.", self.board.legend.label(t)),
                None => "Running. Pause turns it off and on.".to_owned(),
            }
        } else if self.keys().is_empty() {
            "Nothing set up yet.".to_owned()
        } else {
            "Not running.".to_owned()
        };
    }

    fn show_caps(&mut self) {
        let keys = self.keys();
        for name in self.board.names() {
            let out = keys.get(&name).map(text);
            let cap = self.board.cap_mut(&name);
            cap.set_detail(out.as_deref().map(controller_short).unwrap_or_default(), None, out.is_some());
            cap.tip = out.as_deref().map(controller_label).unwrap_or_default();
        }
    }

    fn show_table(&mut self) {
        let mut rows: Vec<(String, String)> = self.keys().iter().map(|(k, v)| (k.clone(), text(v))).collect();
        rows.sort_by(|a, b| {
            let order = |(k, out): &(String, String)| {
                (axis_of(out).map_or((0, String::new()), |(n, h)| (n, h.to_owned())), k.clone())
            };
            order(a).cmp(&order(b))
        });
        self.table = rows.iter().map(|(k, out)| (k.clone(), controller_label(out))).collect();
    }

    pub fn selection_changed(&mut self) {
        let chosen = self.board.selected();
        self.picked_label = match chosen.len() {
            0 => "Pick keys on the keyboard".to_owned(),
            1..=6 => format!("Picked {}", self.labels(&chosen)),
            n => format!("{n} keys picked"),
        };
        self.roles_enabled = !chosen.is_empty();
        self.shared_enabled = chosen.len() == 2;
        let keys = self.keys();
        self.type_again_enabled = chosen.iter().any(|n| keys.contains_key(n));
    }

    pub fn clear_picks(&mut self) {
        self.board.picked.clear();
        self.selection_changed();
    }

    fn settings(&self) -> Map<String, Value> {
        let round = |v: f64| steelmc_common::py_round(v, 1);
        let mut out = Map::new();
        out.insert("toggle".into(), self.toggle.value().cloned().flatten().map_or(Value::Null, Value::from));
        out.insert("toggle_on".into(), Value::from(self.toggle_on.clone()));
        out.insert("toggle_off".into(), Value::from(self.toggle_off.clone()));
        out.insert("deadzone".into(), json!(round(self.deadzone)));
        out.insert("full".into(), json!(round(self.full)));
        out.insert("curve".into(), json!(round(self.curve)));
        out.insert("type_too".into(), Value::Bool(self.type_too));
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadAction {
    Role(String),
    OwnAxes,
    SharedAxis,
    TypeAgain,
    Remove(String),
    Quick(String),
    UseSettings,
    ApplyRules,
    Run,
}

impl KeyboardPage {
    pub fn open_controller(&mut self) {
        let pad = self.pad.get_or_insert_with(|| Pad::new(&self.board.legend));
        let sensors: Vec<String> = self.settings.keys().cloned().collect();
        pad.loaded(&self.controller_config, self.controller_on, &sensors);
        pad.shown = true;
    }

    pub(super) fn show_pad(&mut self) {
        let sensors: Vec<String> = self.settings.keys().cloned().collect();
        if let Some(pad) = self.pad.as_mut() {
            pad.loaded(&self.controller_config, self.controller_on, &sensors);
        }
    }

    fn pad_submit(&mut self, mapping: Map<String, Value>, message: String, run: bool) -> bool {
        let Some(pad) = self.pad.as_mut() else { return false };
        let settings = pad.settings();
        if !mapping.is_empty() && settings["full"].as_f64() <= settings["deadzone"].as_f64() {
            pad.status.say("Axes have to move to a point deeper than where they start.", "bad");
            return false;
        }
        if let Some(toggle) = settings["toggle"].as_str().filter(|t| mapping.contains_key(*t)) {
            let message = format!(
                "{} is the toggle key, so it can't be on the controller too. Pick another toggle.",
                pad.board.legend.label(toggle)
            );
            pad.status.say(message, "bad");
            return false;
        }
        let mut config = pad.config.clone();
        for (key, value) in settings {
            config[key] = value;
        }
        let run = run && !mapping.is_empty();
        config["keys"] = Value::Object(mapping);
        self.pad_call(Call::SetController(config, run), message);
        true
    }

    fn pad_call(&mut self, call: Call, message: String) {
        self.submit(move |keyboard| {
            let done = keyboard.call(&call);
            Box::new(move |page: &mut KeyboardPage| {
                let said = match &done {
                    Ok(_) => (message, ""),
                    Err(e) => (e.to_string(), "bad"),
                };
                if let Some(pad) = page.pad.as_mut() {
                    pad.status.say(said.0, said.1);
                }
                if done.is_ok() {
                    page.refresh();
                }
            })
        });
    }

    pub fn pad_action(&mut self, action: PadAction) {
        let Some(pad) = self.pad.as_ref() else { return };
        let (names, keys) = (pad.board.selected(), pad.keys());
        let change = match action {
            PadAction::Role(out) if !names.is_empty() => {
                let mut mapping = keys.clone();
                mapping.extend(names.iter().map(|n| (n.clone(), Value::from(out.as_str()))));
                Some((mapping, format!("{}: {}.", pad.labels(&names), controller_label(&out)), true))
            }
            PadAction::OwnAxes | PadAction::SharedAxis => self.pad_axes(&action, &names, &keys),
            PadAction::TypeAgain => {
                let gone: Vec<String> = names.iter().filter(|n| keys.contains_key(*n)).cloned().collect();
                let mapping =
                    keys.iter().filter(|(k, _)| !gone.contains(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
                Some((mapping, format!("{} type again.", pad.labels(&gone)), true))
            }
            PadAction::Remove(key) => {
                let mapping = keys.iter().filter(|(k, _)| **k != key).map(|(k, v)| (k.clone(), v.clone())).collect();
                self.pad_submit(mapping, format!("{} types again.", self.board.legend.label(&key)), true);
                None
            }
            PadAction::Quick(name) => {
                self.pad_quick(&name, &keys);
                None
            }
            PadAction::UseSettings => {
                self.pad_submit(keys, "Settings saved.".to_owned(), true);
                None
            }
            PadAction::ApplyRules => {
                self.pad_rules();
                None
            }
            PadAction::Run => {
                self.pad_run(keys);
                None
            }
            PadAction::Role(_) => None,
        };
        if let Some((mapping, message, clear)) = change {
            if self.pad_submit(mapping, message, true) && clear {
                if let Some(pad) = self.pad.as_mut() {
                    pad.clear_picks();
                }
            }
        }
    }

    fn pad_axes(
        &mut self,
        action: &PadAction,
        names: &[String],
        keys: &Map<String, Value>,
    ) -> Option<(Map<String, Value>, String, bool)> {
        let taken: Vec<String> = keys.iter().filter(|(k, _)| !names.contains(k)).map(|(_, v)| text(v)).collect();
        let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
        let shared = *action == PadAction::SharedAxis;
        if shared && names.len() != 2 {
            return None;
        }
        let outs = match next_axes(&taken, if shared { 1 } else { names.len() }) {
            Ok(outs) => outs,
            Err(e) => {
                if let Some(pad) = self.pad.as_mut() {
                    pad.status.say(e, "bad");
                }
                return None;
            }
        };
        let mut mapping = keys.clone();
        if shared {
            let number = axis_of(&outs[0]).map_or(0, |(n, _)| n);
            let (top, bottom) = (&names[0], &names[1]);
            mapping.insert(top.clone(), Value::from(format!("axis:{number}+")));
            mapping.insert(bottom.clone(), Value::from(format!("axis:{number}-")));
            let message = format!(
                "Axis {number}: {} moves it up, {} down, and it rests in the middle.",
                self.board.legend.label(top),
                self.board.legend.label(bottom)
            );
            return Some((mapping, message, true));
        }
        mapping.extend(names.iter().zip(outs).map(|(n, out)| (n.clone(), Value::from(out))));
        Some((mapping, format!("{} key{}, an axis each.", names.len(), plural(names.len())), true))
    }

    fn pad_quick(&mut self, name: &str, keys: &Map<String, Value>) {
        if name == CLEAR_ALL {
            self.pad_submit(Map::new(), "Cleared: every key types again.".to_owned(), true);
            return;
        }
        let Some(pad) = self.pad.as_ref() else { return };
        if name == EVERY_KEY {
            let toggle = pad.toggle.value().cloned().flatten();
            let every: Vec<String> = pad
                .board
                .names()
                .into_iter()
                .filter(|k| pad.sensor_keys.contains(k) && Some(k) != toggle.as_ref())
                .collect();
            let Ok(outs) = next_axes(&[], every.len()) else { return };
            let mapping = every.iter().zip(outs).map(|(k, out)| (k.clone(), Value::from(out))).collect();
            let how = match &toggle {
                Some(t) => format!(": SteelSeries + {} turns it off.", self.board.legend.label(t)),
                None => ". Pause turns it off, or set a toggle.".to_owned(),
            };
            let message = format!(
                "Every key is its own axis: {} of them, eight to a virtual device. Nothing types while it runs{how}",
                every.len()
            );
            self.pad_submit(mapping, message, true);
            return;
        }
        let Some((_, layout)) = LAYOUTS.iter().find(|(n, _)| *n == name) else { return };
        let mut mapping: Map<String, Value> = keys
            .iter()
            .filter(|(k, _)| !layout.iter().any(|(l, _)| l == k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        mapping.extend(layout.iter().map(|(k, out)| ((*k).to_owned(), Value::from(*out))));
        self.pad_submit(mapping, format!("{}.", quick_label(name, &self.board.legend)), true);
    }

    fn pad_rules(&mut self) {
        let Some(pad) = self.pad.as_mut() else { return };
        let sensors: Vec<String> = pad.sensor_keys.iter().cloned().collect();
        match parse_controller_rules(&pad.rules, &sensors, &pad.board.legend) {
            Ok(mapping) => {
                let message = format!("Using {} rule{}.", mapping.len(), plural(mapping.len()));
                self.pad_submit(mapping, message, true);
            }
            Err(e) => pad.status.say(e, "bad"),
        }
    }

    fn pad_run(&mut self, keys: Map<String, Value>) {
        let Some(pad) = self.pad.as_ref() else { return };
        if pad.running {
            self.pad_call(Call::Stop("map".to_owned()), "Controller off: the keys type again.".to_owned());
        } else if !keys.is_empty() {
            self.pad_submit(keys, "Controller on.".to_owned(), true);
        }
    }
}
