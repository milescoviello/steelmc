//! Picking keys: a click, a drag across keys, or a box from an empty spot; and what the panels show for the pick.

use super::load::depth_index;
use super::plate::{DEPTHS, IRect, key_label, qround};
use super::words::{SHORTCUT_KINDS, SHORTCUT_TAKEN, shortcut_label};
use super::{Drag, KeyboardPage};
use crate::text::plural;
use crate::widgets::number::Spin;

/// Pixels between checks along a drag, so a fast one can't jump over a key.
const STEP: i32 = 6;
const RAPID_DISTANCE: Spin = Spin { min: 0.1, max: 4.0, step: 0.1, decimals: 1, suffix: " mm" };

impl KeyboardPage {
    /// Pick these keys (None for every key with a sensor), and only them.
    pub fn pick(&mut self, names: Option<&[&str]>) {
        let wanted: Vec<String> = match names {
            None => self.settings.keys().cloned().collect(),
            Some(names) => names.iter().map(|n| (*n).to_owned()).collect(),
        };
        let live: Vec<String> = self.caps.iter().filter(|(_, c)| !c.inert).map(|(n, _)| n.clone()).collect();
        self.picked = live.into_iter().filter(|n| wanted.contains(n)).collect();
        self.selection_changed();
    }

    /// A click on a key flips it.
    pub fn toggle(&mut self, name: &str) {
        if self.cap(name).inert {
            return;
        }
        if !self.picked.remove(name) {
            self.picked.insert(name.to_owned());
        }
        self.selection_changed();
    }

    fn cap_at(&self, point: (i32, i32)) -> Option<String> {
        let found = self.caps.iter().zip(&self.geometry).find(|((_, cap), rect)| !cap.inert && rect.contains(point));
        found.map(|((name, _), _)| name.clone())
    }

    fn set_picked(&mut self, name: &str, on: bool) -> bool {
        if self.picked.contains(name) == on {
            return false;
        }
        if on {
            self.picked.insert(name.to_owned());
        } else {
            self.picked.remove(name);
        }
        true
    }

    /// A press on the plate: on a key, painting starts (unpicking, if the key was picked); elsewhere, a box.
    pub fn begin_drag(&mut self, point: (i32, i32)) {
        if let Some(name) = self.cap_at(point) {
            let to = !self.picked.contains(&name);
            self.drag = Some(Drag::Paint { to, last: point });
            self.set_picked(&name, to);
            self.selection_changed();
        } else {
            self.drag = Some(Drag::Box { from: point, before: self.picked.clone() });
        }
    }

    pub fn continue_drag(&mut self, point: (i32, i32)) {
        let changed = match self.drag.clone() {
            Some(Drag::Paint { to, last }) => {
                let delta = (point.0 - last.0, point.1 - last.1);
                let steps = ((delta.0.abs() + delta.1.abs()) / STEP).max(1);
                let mut changed = false;
                for i in 1..=steps {
                    let f = f64::from(i) / f64::from(steps);
                    let at = (last.0 + qround(f64::from(delta.0) * f), last.1 + qround(f64::from(delta.1) * f));
                    if let Some(name) = self.cap_at(at) {
                        changed |= self.set_picked(&name, to);
                    }
                }
                self.drag = Some(Drag::Paint { to, last: point });
                changed
            }
            Some(Drag::Box { from, before }) => self.box_to(from, &before, point),
            None => false,
        };
        if changed {
            self.selection_changed();
        }
    }

    fn box_to(&mut self, from: (i32, i32), before: &std::collections::HashSet<String>, point: (i32, i32)) -> bool {
        let band = IRect::between(from, point);
        self.band = Some(band);
        let mut changed = false;
        for i in 0..self.caps.len() {
            if self.caps[i].1.inert {
                continue;
            }
            let name = self.caps[i].0.clone();
            let on = before.contains(&name) || self.geometry[i].intersects(&band);
            changed |= self.set_picked(&name, on);
        }
        changed
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
        self.band = None;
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
