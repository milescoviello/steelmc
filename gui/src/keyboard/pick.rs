//! Picking keys: a click, a drag across keys, or a box from an empty spot; and what the panels show for the pick.

use super::KeyboardPage;
use super::load::depth_index;
use super::plate::{DEPTHS, key_label};
use super::words::{SHORTCUT_KINDS, SHORTCUT_TAKEN, shortcut_label};
use crate::text::plural;
use crate::widgets::number::Spin;

const RAPID_DISTANCE: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };

impl KeyboardPage {
    /// Pick these keys (None for every key with a sensor), and only them.
    pub fn pick(&mut self, names: Option<&[&str]>) {
        let wanted: Vec<String> = match names {
            None => self.settings.keys().cloned().collect(),
            Some(names) => names.iter().map(|n| (*n).to_owned()).collect(),
        };
        self.board.pick_only(&wanted);
        self.selection_changed();
    }

    /// A click on a key flips it.
    pub fn toggle(&mut self, name: &str) {
        if self.board.toggle(name) {
            self.selection_changed();
        }
    }

    /// A press on the plate: on a key, painting starts (unpicking, if the key was picked); elsewhere, a box.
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
            1..=6 => format!("Picked {}", chosen.iter().map(|n| key_label(n)).collect::<Vec<_>>().join(" ")),
            n => format!("{n} keys picked"),
        };
        self.pick_enabled = !chosen.is_empty();
        if let [one] = chosen.as_slice() {
            if let Some(key) = self.settings.get(one) {
                self.depth = depth_index(key);
            }
        }
        let distances: Vec<Option<f64>> =
            chosen.iter().filter_map(|n| self.settings.get(n)).map(|k| k["rapid_distance"].as_f64()).collect();
        if let Some(Some(first)) = distances.first() {
            if distances.iter().all(|d| *d == Some(*first)) {
                self.rapid_distance = RAPID_DISTANCE.fit(*first);
            }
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

    /// The actuation depth slider moved.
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

    /// The one picked key a shortcut can go on, or None.
    pub fn shortcut_target(&self) -> Option<String> {
        match self.selected_keys().as_slice() {
            [one] if !SHORTCUT_TAKEN.contains(&one.as_str()) => Some(one.clone()),
            _ => None,
        }
    }

    fn show_shortcut_key(&mut self) {
        let (chosen, target) = (self.selected_keys(), self.shortcut_target());
        self.shortcut_key = match (&target, chosen.as_slice()) {
            (Some(target), _) => shortcut_label(target),
            (None, [one]) => format!("{} is the keyboard's own", key_label(one)),
            _ => "Pick one key".to_owned(),
        };
        self.shortcut_save_enabled = target.is_some();
        self.shortcut_remove_enabled = target.is_some_and(|t| self.shortcuts.contains_key(&t));
    }

    /// What the shortcut's text box asks for, for the kind picked; empty when the kind needs nothing typed.
    pub fn shortcut_placeholder(&self) -> &'static str {
        let index = self.shortcut_kind.index.unwrap_or(0);
        SHORTCUT_KINDS[index].2
    }
}
