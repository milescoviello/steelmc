use super::KeyboardPage;
use super::load::depth_index;
use super::plate::DEPTHS;
use super::words::{SHORTCUT_KINDS, SHORTCUT_TAKEN, shortcut_label};
use crate::text::plural;
use crate::widgets::number::Spin;
use serde_json::{Map, Value};

const TENTHS: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };

fn shared_by_all(chosen: &[String], settings: &Map<String, Value>, field: &str) -> Option<f64> {
    let mut values = chosen.iter().filter_map(|n| settings.get(n)).map(|k| k[field].as_f64());
    let first = values.next()??;
    values.all(|v| v == Some(first)).then_some(first)
}

impl KeyboardPage {
    pub fn pick(&mut self, names: Option<&[&str]>) {
        let wanted: Vec<String> = match names {
            None => self.settings.keys().cloned().collect(),
            Some(names) => names.iter().map(|n| (*n).to_owned()).collect(),
        };
        self.board.pick_only(&wanted);
        self.selection_changed();
    }

    pub fn toggle(&mut self, name: &str) {
        if self.board.toggle(name) {
            self.selection_changed();
        }
    }

    pub fn begin_drag(&mut self, point: (i32, i32)) {
        if self.board.begin_drag(point) {
            self.selection_changed();
        }
    }

    pub fn continue_drag(&mut self, point: (i32, i32)) {
        if self.board.continue_drag(point) {
            self.selection_changed();
        }
    }

    pub fn end_drag(&mut self) {
        self.board.end_drag();
    }

    pub fn selection_changed(&mut self) {
        let chosen = self.selected_keys();
        self.selection_label = match chosen.len() {
            0 => "Pick keys to change".to_owned(),
            1..=6 => format!("Picked {}", self.board.legend.labels(chosen.iter().map(String::as_str))),
            n => format!("{n} keys picked"),
        };
        self.pick_enabled = !chosen.is_empty();
        if let [one] = chosen.as_slice() {
            if let Some(key) = self.settings.get(one) {
                self.depth = depth_index(key);
            }
        }
        if let Some(mm) = shared_by_all(&chosen, &self.settings, "rapid_distance") {
            self.rapid_distance = TENTHS.fit(mm);
        }
        if let Some(mm) = shared_by_all(&chosen, &self.protection, "deeper") {
            self.protection_deeper = TENTHS.fit(mm);
        }
        self.show_set_label();
        self.show_shortcut_key();
        if !chosen.is_empty() {
            self.bind_control = None;
            self.bind_other.index = Some(0);
        }
        self.show_binding_target();
    }

    pub fn depth_label(&self) -> String {
        format!("{:.1} mm", DEPTHS[self.depth])
    }

    pub fn depth_shown(&mut self) {
        self.show_set_label();
    }

    fn show_set_label(&mut self) {
        let count = self.selected_keys().len();
        self.set_depth_text = if count == 0 {
            "Set actuation".to_owned()
        } else {
            format!("Set {count} key{} to {:.1} mm", plural(count), DEPTHS[self.depth])
        };
    }

    pub fn shortcut_target(&self) -> Option<String> {
        match self.selected_keys().as_slice() {
            [one] if !SHORTCUT_TAKEN.contains(&one.as_str()) => Some(one.clone()),
            _ => None,
        }
    }

    fn show_shortcut_key(&mut self) {
        let (chosen, target) = (self.selected_keys(), self.shortcut_target());
        self.shortcut_key = match (&target, chosen.as_slice()) {
            (Some(target), _) => shortcut_label(target, &self.board.legend),
            (None, [one]) => format!("{} is the keyboard's own", self.board.legend.label(one)),
            _ => "Pick one key".to_owned(),
        };
        self.shortcut_save_enabled = target.is_some();
        self.shortcut_remove_enabled = target.is_some_and(|t| self.shortcuts.contains_key(&t));
    }

    pub fn shortcut_placeholder(&self) -> &'static str {
        let index = self.shortcut_kind.index.unwrap_or(0);
        SHORTCUT_KINDS[index].2
    }
}
