use super::KeyboardPage;
use super::plate::key_arg;
use crate::legend::Legend;

const TAKEN_IN_PAIRS: [char; 3] = ['/', ',', ':'];

fn show_pair(legend: &Legend, a: &str, b: &str, mode: &str) -> String {
    let pair = format!("{}/{}", legend.show_name(a, &TAKEN_IN_PAIRS), legend.show_name(b, &TAKEN_IN_PAIRS));
    if mode.is_empty() || mode == "last" { pair } else { format!("{pair}:{mode}") }
}

impl KeyboardPage {
    pub(super) fn show_pair(&self, a: &str, b: &str, mode: &str) -> String {
        show_pair(&self.board.legend, a, b, mode)
    }

    fn split_pair<'a>(&self, typed: &'a str) -> Option<(String, String, &'a str)> {
        let (keys, mode) = typed.split_once(':').unwrap_or((typed, ""));
        let (a, b) = keys.split_once('/')?;
        let there = |name: &str| self.settings.is_empty() || self.settings.contains_key(name);
        let read = |key: &str| self.board.legend.read_name(key, there);
        Some((read(a), read(b), mode))
    }

    pub(super) fn read_pair(&self, typed: &str) -> String {
        let Some((a, b, mode)) = self.split_pair(typed) else { return typed.to_owned() };
        let colon = if mode.is_empty() { "" } else { ":" };
        format!("{}/{}{colon}{mode}", key_arg(&a), key_arg(&b))
    }

    /// `apex-analog health` starts a line about one key with two spaces and its name.
    pub(super) fn named_in(&self, report: &str) -> String {
        let line = |line: &str| {
            let (name, rest) = line.strip_prefix("  ")?.split_once(' ')?;
            Some(format!("  {} {rest}", self.board.legend.action_label(name)?))
        };
        report.lines().map(|l| line(l).unwrap_or_else(|| l.to_owned())).collect::<Vec<_>>().join("\n")
    }

    pub fn relabel(&mut self, legend: &Legend) {
        let pairs = self.rapid_pairs.replace(',', " ");
        let shown = pairs.split_whitespace().map(|typed| match self.split_pair(typed) {
            Some((a, b, mode)) => show_pair(legend, &a, &b, mode),
            None => typed.to_owned(),
        });
        self.rapid_pairs = shown.collect::<Vec<_>>().join(" ");
        if self.shortcut_kind.value().is_some_and(|k| k == "keys") {
            self.shortcut_value = legend.show_action(&self.board.legend.read_action(&self.shortcut_value));
        }
        self.bind_picker.relabel(legend);
        self.board.relabel(legend);
        if let Some(pad) = self.pad.as_mut() {
            pad.relabel(legend);
        }
        self.show_shortcuts();
        self.show_caps();
        self.selection_changed();
    }
}
