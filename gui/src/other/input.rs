use super::sections::Section;
use super::typed_keys::{self, KeysIn};
use super::values::Control;
use crate::legend::Legend;
use crate::widgets::choice::Choice;
use steelmc_common::Json;

const HINTS: [(&str, &str); 7] = [
    ("dpi_stages", "400,800,1600"),
    ("buttons", "button4=f13,button5=disable"),
    ("gradient", "2000ms:red@0,blue@50,red@100"),
    ("gradient2", "2000ms:red@0,blue@50,red@100"),
    ("eq", "0,0,0,0,0,0,0,0,0,0"),
    ("zones", "ff8000, or one colour per zone"),
    ("per_key", "every key, then KEY=VALUE: 1.5,w=0.5"),
];
static NULL: Json = Json::Null;

pub fn at<'a>(json: &'a Json, key: &str) -> &'a Json {
    json.get(key).unwrap_or(&NULL)
}

fn hint(kind: &str) -> String {
    HINTS.iter().find(|(k, _)| *k == kind).map_or("", |(_, h)| *h).to_owned()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub name: String,
    pub label: String,
    pub input: Input,
    pub keys_in: Option<KeysIn>,
    pub control: Control,
    pub section: Section,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Choice(Choice<String>),
    Number {
        value: i64,
        min: i64,
        max: i64,
        step: i64,
    },
    Text {
        text: String,
        placeholder: String,
    },
    /// A list to pick from, or type into.
    Editable {
        text: String,
        items: Vec<String>,
        placeholder: String,
        tip: String,
    },
    /// Nothing to fill in: the button does it.
    Action,
}

impl Setting {
    pub fn shown_label(&self) -> String {
        let short = match self.section {
            Section::Lighting => {
                [" LED colors and effects", " LED color"].iter().find_map(|end| self.label.strip_suffix(end))
            }
            _ => None,
        };
        let label = short.unwrap_or(&self.label);
        let mut letters = label.chars();
        letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
    }

    pub fn relabel(&mut self, before: &Legend, now: &Legend) {
        let (Input::Text { text, .. } | Input::Editable { text, .. }) = &mut self.input else { return };
        if let Some(keys_in) = self.keys_in {
            *text = typed_keys::show(now, &typed_keys::read(before, text, keys_in), keys_in);
        }
    }

    pub fn value(&self, legend: &Legend) -> Option<String> {
        let value = self.input.value()?;
        Some(self.keys_in.map_or(value.clone(), |keys_in| typed_keys::read(legend, &value, keys_in)))
    }
}

impl Input {
    /// The text to send, as the Qt app read it from the field: lists as they read, typed text trimmed.
    pub fn value(&self) -> Option<String> {
        match self {
            Input::Choice(choice) => Some(choice.text().to_owned()),
            Input::Number { value, .. } => Some(value.to_string()),
            Input::Text { text, .. } => Some(text.trim().to_owned()),
            Input::Editable { text, .. } => Some(text.clone()),
            Input::Action => None,
        }
    }
}

pub fn settings(family: &Json, last: &Json) -> Vec<Setting> {
    let all = at(family, "settings").as_obj().unwrap_or_default();
    all.iter()
        .filter(|(_, s)| !at(s, "type").py_str().starts_with("unsupported"))
        .map(|(name, s)| {
            let label = at(s, "label");
            let label = if label.truthy() { label.py_str() } else { name.clone() };
            let keys_in = match at(s, "type").as_str() {
                Some("per_key") => Some(KeysIn::KeyIsValue),
                Some("buttons") => Some(KeysIn::ButtonIsKey),
                _ => None,
            };
            let control = Control::of(s);
            let mut input = input_for(s, at(last, name));
            if let Input::Text { text, .. } | Input::Editable { text, .. } = &mut input {
                if text.is_empty() {
                    *text = control.starts_with(s);
                }
            }
            let section = Section::of(name, &at(s, "type").py_str());
            Setting { name: name.clone(), label, input, keys_in, control, section }
        })
        .collect()
}

/// Python's `int()` of a number or the text of one.
fn int(value: &Json) -> Option<i64> {
    match value {
        Json::Int(n) => Some(*n),
        Json::Float(f) => Some(f.trunc() as i64),
        Json::Bool(b) => Some(i64::from(*b)),
        Json::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The text of `value` when it's truthy, else of the first truthy fallback, else empty: Python's `str(a or b or "")`.
fn text_or(values: &[&Json]) -> String {
    values.iter().find(|v| v.truthy()).map(|v| v.py_str()).unwrap_or_default()
}

fn keys(json: &Json) -> Vec<String> {
    match json {
        Json::Obj(pairs) => pairs.iter().map(|(k, _)| k.clone()).collect(),
        Json::List(items) => items.iter().map(Json::py_str).collect(),
        _ => Vec::new(),
    }
}

fn input_for(s: &Json, last: &Json) -> Input {
    let kind = at(s, "type").py_str();
    let default = at(s, "default");
    match kind.as_str() {
        "choice" => {
            let mut choice = Choice::new(keys(at(s, "choices")).into_iter().map(|k| (k.clone(), k)));
            if *last != Json::Null {
                choice.pick(&last.py_str());
            }
            Input::Choice(choice)
        }
        "number" | "number_choice" => number(s, last),
        "color" | "reactive_color" | "color_split" => Input::Text {
            text: text_or(&[last, default]),
            placeholder: format!("RRGGBB or a name{}", if kind == "reactive_color" { ", or off" } else { "" }),
        },
        "eq" if at(s, "presets").truthy() => {
            let items = keys(at(s, "presets"));
            let text = if last.truthy() { last.py_str() } else { items.first().cloned().unwrap_or_default() };
            Input::Editable { text, items, placeholder: hint("eq"), tip: String::new() }
        }
        "per_key" if *at(s, "value") != Json::Str("color".to_owned()) => Input::Editable {
            text: if *last == Json::Null { s.get("default").map_or_else(String::new, Json::py_str) } else { last.py_str() },
            items: keys(at(s, "values")),
            placeholder: hint("per_key"),
            tip: "Pick one value for every key, or type it followed by KEY=VALUE for keys that differ, like 1.5,w=0.5,a=0.5"
                .to_owned(),
        },
        "per_key" | "zones" => Input::Text {
            text: text_or(&[last]),
            placeholder: format!("RRGGBB or a name{}", if kind == "per_key" { ", then KEY=COLOR" } else { ", or one per zone" }),
        },
        "action" => Input::Action,
        _ => Input::Text { text: text_or(&[last]), placeholder: hint(&kind) },
    }
}

/// A spin box: the range and step the definition gives, at what was last set, its default, or the bottom.
fn number(s: &Json, last: &Json) -> Input {
    let range: Vec<i64> = at(s, "input").as_list().unwrap_or_default().iter().filter_map(int).collect();
    let (min, max) = (range.first().copied().unwrap_or(0), range.get(1).copied().unwrap_or(0));
    let step = range.get(2).copied().unwrap_or(1).max(1);
    let default = s.get("default").filter(|d| d.truthy()).map_or(min, |d| int(d).unwrap_or(min));
    let value = if *last == Json::Null { default } else { int(last).unwrap_or(default) };
    Input::Number { value: value.clamp(min, max.max(min)), min, max: max.max(min), step }
}
