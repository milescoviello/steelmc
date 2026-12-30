use crate::keyboard::plate::{arg_key, key_arg, key_label};
use std::collections::HashSet;
use std::sync::Arc;
use steelmc_keymap::Keymap;

const ROWS: [(&str, u16); 5] =
    [("`", 41), ("1234567890-=", 2), ("QWERTYUIOP[]", 16), ("ASDFGHJKL;'", 30), ("ZXCVBNM,./", 44)];
/// Linux gives the first two one code, since no keyboard has both.
const OTHERS: [(&str, u16); 3] = [("\\", 43), ("#", 43), ("ISO\\", 86)];
const KEYPAD_DOT: (&str, u16) = ("KP_DOT", 83);
const COLON: &str = "COLON";
pub const DOTTED_CIRCLE: char = '\u{25cc}';

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    name: &'static str,
    types: char,
    shows: char,
    joins: bool,
}

impl Key {
    fn label(&self) -> String {
        if self.joins { format!("{DOTTED_CIRCLE}{}", self.shows) } else { self.shows.to_string() }
    }
}

/// The tools and the keyboard itself call a key by what it is on a US keyboard, whatever the layout, so each name is
/// turned around on its way to and from them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legend {
    keys: Arc<[Key]>,
}

fn printed(alone: char, shifted: Option<char>) -> char {
    match shifted {
        // French and Czech keyboards need Shift for these, and the keys are still called 1 to 0
        Some(s) if s.is_ascii_digit() => s,
        Some(s) if alone.is_lowercase() && s.is_uppercase() => s,
        _ => alone,
    }
}

fn lower(c: char) -> String {
    c.to_lowercase().collect()
}

fn only(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn split_keys(action: &str) -> Vec<&str> {
    match action.strip_suffix('+') {
        Some("") => vec!["+"],
        Some(rest) => rest.strip_suffix('+').map_or_else(|| vec![action], |r| r.split('+').chain(["+"]).collect()),
        None => action.split('+').collect(),
    }
}

fn spelled(sign: char) -> String {
    if sign == ':' { COLON.to_owned() } else { key_arg(&sign.to_string()) }
}

fn showing<'a>(keys: &[&'a Key], sign: char) -> Option<&'a Key> {
    let own_name = |k: &&&Key| only(k.name).is_some_and(|name| lower(name) == lower(k.types));
    let mut same = keys.iter().filter(|k| k.shows == sign);
    same.clone().find(own_name).or_else(|| same.next()).copied()
}

impl Legend {
    pub fn new(map: &Keymap) -> Legend {
        let rows = ROWS.iter().flat_map(|(keys, first)| (*first..).zip(0..keys.len()).map(|(c, i)| (&keys[i..=i], c)));
        let main = rows.chain(OTHERS).filter_map(|(name, code)| {
            let types = map.types(code, false)?;
            Some(Key { name, types, shows: printed(types, map.types(code, true)), joins: false })
        });
        let dot = map.types(KEYPAD_DOT.1, true).map(|c| Key { name: KEYPAD_DOT.0, types: c, shows: c, joins: false });
        Legend { keys: main.chain(dot).collect() }
    }

    pub fn letters(&self) -> HashSet<char> {
        self.keys.iter().map(|k| k.shows).collect()
    }

    #[must_use]
    pub fn drawn(&self, can: impl Fn(char) -> bool, joins: impl Fn(char) -> bool) -> Legend {
        let keys = self.keys.iter().filter(|k| can(k.shows));
        Legend { keys: keys.map(|k| Key { joins: joins(k.shows), ..k.clone() }).collect() }
    }

    fn key(&self, name: &str) -> Option<&Key> {
        self.keys.iter().find(|k| k.name.eq_ignore_ascii_case(name))
    }

    fn keys_there(&self, there: impl Fn(&str) -> bool) -> Vec<&Key> {
        self.keys.iter().filter(|k| k.name != KEYPAD_DOT.0 && there(k.name)).collect()
    }

    fn typing(&self, typed: &str, there: impl Fn(&str) -> bool) -> Option<&'static str> {
        let typed = only(typed)?;
        let keys = self.keys_there(there);
        let found = showing(&keys, typed)
            .or_else(|| keys.iter().find(|k| k.types == typed).copied())
            .or_else(|| keys.iter().find(|k| lower(k.types) == lower(typed)).copied());
        found.map(|k| k.name)
    }

    pub fn label(&self, name: &str) -> String {
        self.key(name).map_or_else(|| key_label(name), Key::label)
    }

    pub fn labels<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> String {
        names.into_iter().map(|n| self.label(n)).collect::<Vec<_>>().join(" ")
    }

    pub fn action_label(&self, key: &str) -> Option<String> {
        self.key(key).map(Key::label)
    }

    pub fn show_action(&self, action: &str) -> String {
        let keys = split_keys(action);
        let last = keys.len() - 1;
        let shown = keys.iter().enumerate().map(|(i, key)| match self.key(key) {
            Some(k) if k.shows.is_ascii_digit() => k.shows.to_string(),
            Some(k) if k.types != '+' || i == last => k.types.to_string(),
            _ => (*key).to_owned(),
        });
        shown.collect::<Vec<_>>().join("+")
    }

    pub fn read_action(&self, text: &str) -> String {
        let read = |key: &str| self.typing(key.trim(), |_| true).map_or_else(|| key.to_owned(), str::to_lowercase);
        split_keys(text.trim()).into_iter().map(read).collect::<Vec<_>>().join("+")
    }

    pub fn show_name(&self, name: &str, taken: &[char]) -> String {
        match self.key(name) {
            Some(k) if taken.contains(&k.shows) => spelled(k.shows),
            Some(k) => k.shows.to_string(),
            None => key_arg(name),
        }
    }

    pub fn read_name(&self, typed: &str, there: impl Fn(&str) -> bool) -> String {
        let upper = typed.to_uppercase();
        let sign = if upper == COLON { Some(":") } else { arg_key(&upper) };
        self.typing(typed, &there)
            .or_else(|| showing(&self.keys_there(&there), only(sign?)?).map(|k| k.name))
            .or_else(|| arg_key(&upper))
            .or_else(|| arg_key(typed))
            .map_or(upper, str::to_owned)
    }
}
