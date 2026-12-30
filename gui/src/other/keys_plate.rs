use super::input::{Input, Setting, at};
use super::typed_keys::{self, KeysIn, name_for_devices};
use super::values;
use crate::keyboard::board::Board;
use crate::keyboard::plate::Shape;
use crate::legend::Legend;
use std::collections::HashMap;
use steelmc_common::Json;
use steelmc_devices::encode::key_code;

const UNLIT: &str = "000000";
const STEELSERIES_KEY: u8 = 0xF0;

pub struct PerKey {
    pub index: usize,
    pub label: String,
    pub choices: Vec<String>,
    pub value: String,
}

impl PerKey {
    pub fn is_color(&self) -> bool {
        self.choices.is_empty()
    }
}

/// These keyboards aren't asked what they're set to, so the picture shows what goes out with the next Set.
pub struct KeysPlate {
    pub board: Board,
    pub settings: Vec<PerKey>,
    pub shown: usize,
    pub iso: bool,
    codes: HashMap<String, u8>,
    covered: HashMap<usize, Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Values {
    every: String,
    apart: Vec<(u8, String)>,
}

fn short(label: &str) -> String {
    let label = label.split_once(" (until").map_or(label, |(label, _)| label);
    if label.ends_with("colour") { "Colour".to_owned() } else { label.to_owned() }
}

fn code_of(name: &str) -> Option<u8> {
    match name {
        "SS" => Some(STEELSERIES_KEY),
        _ => key_code(&name_for_devices(name)),
    }
}

fn code_typed(key: &str) -> Option<u8> {
    let key = key.trim().to_lowercase();
    key_code(&key).or_else(|| u8::from_str_radix(key.strip_prefix("0x")?, 16).ok())
}

impl Values {
    fn read(text: &str) -> Values {
        let mut values = Values::default();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some((key, value)) => {
                    if let Some(code) = code_typed(key) {
                        values.set(code, value.trim());
                    }
                }
                None => part.clone_into(&mut values.every),
            }
        }
        values
    }

    fn set(&mut self, code: u8, value: &str) {
        self.apart.retain(|(known, _)| *known != code);
        if value != self.every {
            self.apart.push((code, value.to_owned()));
        }
    }

    fn of(&self, code: u8) -> &str {
        self.apart.iter().find(|(known, _)| *known == code).map_or(&self.every, |(_, value)| value)
    }

    fn text(&self, names: &HashMap<String, u8>) -> String {
        let name = |code: u8| {
            let on_plate = names.iter().find(|(_, known)| **known == code).map(|(name, _)| name.as_str());
            on_plate.filter(|name| *name != "SS").map_or_else(|| format!("{code:#04x}"), name_for_devices)
        };
        let mut apart: Vec<String> =
            self.apart.iter().map(|(code, value)| format!("{}={value}", name(*code))).collect();
        apart.sort();
        std::iter::once(self.every.clone()).chain(apart).collect::<Vec<_>>().join(",")
    }
}

fn text_of(setting: &mut Setting) -> Option<&mut String> {
    match &mut setting.input {
        Input::Text { text, .. } | Input::Editable { text, .. } => Some(text),
        _ => None,
    }
}

impl KeysPlate {
    pub fn of(family: &Json, inputs: &[Setting], iso: bool, legend: &Legend) -> Option<KeysPlate> {
        let mut settings = Vec::new();
        let mut covered = HashMap::new();
        for (index, setting) in inputs.iter().enumerate().filter(|(_, s)| s.keys_in == Some(KeysIn::KeyIsValue)) {
            let spec = at(at(family, "settings"), &setting.name);
            let keys = at(spec, "keys").as_list().unwrap_or_default().iter();
            covered.insert(index, keys.filter_map(|k| u8::try_from(k.as_i64()?).ok()).collect());
            let choices: Vec<String> =
                at(spec, "values").as_obj().unwrap_or_default().iter().map(|(name, _)| name.clone()).collect();
            let value = if choices.is_empty() { "ffffff".to_owned() } else { at(spec, "default").py_str() };
            settings.push(PerKey { index, label: short(&setting.label), choices, value });
        }
        if settings.is_empty() || *at(family, "kind") != Json::from("keyboard") {
            return None;
        }
        let mut plate = KeysPlate { board: Board::new(), settings, shown: 0, iso, codes: HashMap::new(), covered };
        plate.board.relabel(legend);
        plate.board.has_wheel = false;
        plate.lay_out(inputs, legend);
        Some(plate)
    }

    pub fn lay_out(&mut self, inputs: &[Setting], legend: &Legend) {
        self.board.fit(if self.iso { Shape::Iso } else { Shape::Ansi });
        self.codes = self.board.names().into_iter().filter_map(|name| Some((name.clone(), code_of(&name)?))).collect();
        let on_it = |code: &u8| self.covered.values().any(|codes| codes.contains(code));
        let absent = self.board.names().into_iter().filter(|name| !self.codes.get(name).is_some_and(on_it));
        self.board.absent = absent.collect();
        self.show_values(inputs, legend);
    }

    pub fn show_values(&mut self, inputs: &[Setting], legend: &Legend) {
        let shown = &self.settings[self.shown];
        let covered = &self.covered[&shown.index];
        let (Input::Text { text, .. } | Input::Editable { text, .. }) = &inputs[shown.index].input else { return };
        let values = Values::read(&typed_keys::read(legend, text, KeysIn::KeyIsValue));
        for name in self.board.names() {
            let code = self.codes.get(&name).copied().filter(|code| covered.contains(code));
            self.board.set_live(&name, code.is_some());
            let value = code.map(|code| values.of(code).to_owned()).unwrap_or_default();
            let differs = code.is_some() && value != values.every;
            let cap = self.board.cap_mut(&name);
            cap.color = None;
            if shown.is_color() {
                cap.set_detail("", None, false);
                cap.color = values::color(&value);
            } else {
                cap.set_detail(value.clone(), None, differs);
            }
            cap.tip = if code.is_some() { format!("{}: {value}", shown.label) } else { String::new() };
        }
    }

    pub fn picked(&self) -> String {
        match self.board.selected().as_slice() {
            [] => "Every key".to_owned(),
            [one] => self.board.legend.label(one),
            several => format!("{} keys", several.len()),
        }
    }

    pub fn write(&mut self, which: usize, inputs: &mut [Setting], legend: &Legend) -> usize {
        let PerKey { index, value, .. } = &self.settings[which];
        let picked: Vec<u8> = self.board.selected().iter().filter_map(|name| self.codes.get(name).copied()).collect();
        if let Some(text) = text_of(&mut inputs[*index]) {
            let mut values = Values::read(&typed_keys::read(legend, text, KeysIn::KeyIsValue));
            if picked.is_empty() {
                values = Values { every: value.clone(), apart: Vec::new() };
            }
            if values.every.is_empty() {
                UNLIT.clone_into(&mut values.every);
            }
            for code in picked {
                values.set(code, value);
            }
            *text = typed_keys::show(legend, &values.text(&self.codes), KeysIn::KeyIsValue);
        }
        let index = *index;
        self.shown = which;
        self.show_values(inputs, legend);
        index
    }
}
