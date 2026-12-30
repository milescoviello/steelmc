use crate::legend::Legend;

/// `steelmc-devices` spells the signs out, since `,` and `=` are taken in the text these are typed in.
const SIGNS: [(&str, &str); 13] = [
    ("-", "minus"),
    ("=", "equal"),
    ("[", "leftbracket"),
    ("]", "rightbracket"),
    ("\\", "backslash"),
    ("#", "nonushash"),
    (";", "semicolon"),
    ("'", "quote"),
    ("`", "backtick"),
    (",", "comma"),
    (".", "dot"),
    ("/", "slash"),
    ("iso\\", "nonusbackslash"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysIn {
    KeyIsValue,
    ButtonIsKey,
}

fn read_key(legend: &Legend, typed: &str) -> String {
    let us = legend.read_action(typed);
    SIGNS.iter().find(|(sign, _)| *sign == us).map_or(us, |(_, word)| (*word).to_owned())
}

fn show_key(legend: &Legend, kept: &str) -> String {
    let us = SIGNS.iter().find(|(_, word)| *word == kept).map_or(kept, |(sign, _)| sign);
    let shown = if legend.action_label(us).is_some() { legend.show_action(us) } else { kept.to_owned() };
    match shown.as_str() {
        "," => "comma".to_owned(),
        "=" => "equal".to_owned(),
        _ => shown,
    }
}

fn each_key(text: &str, keys_in: KeysIn, turn: impl Fn(&str) -> String) -> String {
    let part = |part: &str| match (part.split_once('='), keys_in) {
        (None, _) => part.to_owned(),
        (Some((key, value)), KeysIn::KeyIsValue) => format!("{}={value}", turn(key.trim())),
        (Some((button, key)), KeysIn::ButtonIsKey) => format!("{button}={}", turn(key.trim())),
    };
    text.split(',').map(part).collect::<Vec<_>>().join(",")
}

pub fn read(legend: &Legend, text: &str, keys_in: KeysIn) -> String {
    each_key(text, keys_in, |key| read_key(legend, key))
}

pub fn show(legend: &Legend, text: &str, keys_in: KeysIn) -> String {
    each_key(text, keys_in, |key| show_key(legend, key))
}
