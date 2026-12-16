//! Bindings: what a key does normally, while the SteelSeries key is held, or on a deeper press, set on the keyboard
//! itself. The same keys as actuation, picked on the plate, with a different panel under them.

use super::device::Call;
use super::plate::key_label;
use super::words::{BIND_LAYERS, binding_changes, control_label};
use super::{Changed, KeyboardPage};
use crate::other::input::at;
use crate::text::pretty_action;
use steelmc_common::Json;

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

fn shown_action(action: &str) -> String {
    if action.starts_with("builtin:") {
        return "one of the keyboard's own functions".to_owned();
    }
    let label = pretty_action(action);
    label.strip_prefix("Key ").map_or(label.clone(), str::to_owned)
}

impl KeyboardPage {
    fn bind_targets(&self) -> Vec<String> {
        self.bind_control.clone().map_or_else(|| self.selected_keys(), |control| vec![control])
    }

    pub(super) fn target_label(names: &[String]) -> String {
        if names.len() > 6 {
            return format!("{} keys", names.len());
        }
        names.iter().map(|n| control_label(n).map_or_else(|| key_label(n), str::to_owned)).collect::<Vec<_>>().join(" ")
    }

    fn when(&self) -> String {
        lower_first(BIND_LAYERS[self.bind_layer.index.unwrap_or(0)].0)
    }

    /// Why these can't be bound on this layer, or None.
    fn bind_refusal(&self, names: &[String]) -> Option<String> {
        let layer = self.bind_layer_name();
        if names.is_empty() {
            return None;
        }
        let layer_key = self.bindings.as_ref().is_some_and(|b| at(b, "layer_key").as_str() == Some("SS"));
        if layer == "base" && names.iter().any(|n| n == "SS") && layer_key {
            return Some(
                "The SteelSeries key turns on its layer while held, so bind it while held instead: that fires on each \
                 press."
                    .to_owned(),
            );
        }
        let missing: Vec<String> = names.iter().filter(|n| self.binding_entry(n, None).is_none()).cloned().collect();
        if missing.is_empty() {
            return None;
        }
        let label = Self::target_label(&missing);
        Some(if layer == "deep" {
            format!("{label} can't do anything on a deeper press: no sensor.")
        } else {
            format!("{label} can't be bound.")
        })
    }

    pub(super) fn show_binding_target(&mut self) {
        let names = self.bind_targets();
        let refusal = self.bind_refusal(&names);
        self.bind_title = if names.is_empty() {
            "Pick a key to rebind".to_owned()
        } else {
            format!("{}, {}", Self::target_label(&names), self.when())
        };
        let ok = !names.is_empty() && refusal.is_none() && self.bindings.as_ref().is_some_and(Json::truthy);
        self.bind_apply_enabled = ok;
        let deep = self.bind_layer_name() == "deep";
        self.deep_row = deep;
        self.deep_set_enabled = ok && deep;
        self.bind_note =
            refusal.unwrap_or_else(|| if deep && !names.is_empty() { self.deep_note(&names) } else { String::new() });
        if deep {
            if let [one] = names.as_slice() {
                let point = self.settings.get(one).and_then(|k| k["deep"].as_f64()).filter(|p| *p != 0.0);
                self.deep_depth.index = Some(self.deep_depth.find(&point.unwrap_or(0.0)).unwrap_or(0));
            }
        }
        if ok {
            let action = self.binding_entry(&names[0], None).map(|e| at(&e, "action").py_str());
            if let Some(action) = action.filter(|a| !a.starts_with("builtin:") && !a.starts_with("raw:")) {
                self.bind_picker.set_action(&action);
            }
        }
        self.bind_undo_enabled = match (&self.bindings_original, &self.bindings) {
            (Some(before), Some(now)) => before.truthy() && now.truthy() && !binding_changes(before, now).is_empty(),
            _ => false,
        };
        self.show_changed_bindings();
    }

    /// Where the deeper press starts, when every key picked has it in the same place.
    fn deep_note(&self, names: &[String]) -> String {
        let points: Vec<Option<f64>> =
            names.iter().map(|n| self.settings.get(n).and_then(|k| k["deep"].as_f64())).collect();
        if points.iter().all(Option::is_none) {
            return "The deeper press starts at the very bottom until you set where it starts.".to_owned();
        }
        match points.first() {
            Some(Some(first)) if points.iter().all(|p| *p == Some(*first)) => {
                format!("The deeper press starts at {first:.1} mm.")
            }
            _ => String::new(),
        }
    }

    /// Each key changed on the picked layer, with a Remove that puts just that one back.
    fn show_changed_bindings(&mut self) {
        let layer = self.bind_layer_name();
        self.changed_title = format!("Your bindings, {}", self.when());
        let changed: Vec<(String, Json)> = match self.bindings.as_ref().filter(|b| b.truthy()) {
            Some(b) => changed_on(b, &layer),
            None => Vec::new(),
        };
        self.changed = if changed.is_empty() {
            vec![Changed {
                text: "None on this layer: every key does what it does out of the box.".to_owned(),
                remove: None,
            }]
        } else {
            changed
                .iter()
                .map(|(key, entry)| {
                    let name = control_label(key).map_or_else(|| key_label(key), str::to_owned);
                    let text = format!("{name}: {}", shown_action(&at(entry, "action").py_str()));
                    Changed { text, remove: Some((key.clone(), name, layer.clone())) }
                })
                .collect()
        };
    }

    pub fn remove_binding(&mut self, key: &str, name: &str, layer: &str) {
        let call = Call::Bind(vec![key.to_owned()], "default".to_owned(), layer.to_owned());
        self.apply(call, format!("{name} is back to normal."));
    }

    pub fn layer_changed(&mut self) {
        if self.mode == "bindings" {
            self.show_caps();
        }
        self.show_binding_target();
    }

    pub fn other_picked(&mut self) {
        self.bind_control = self.bind_other.value().cloned().flatten();
        if self.bind_control.is_some() {
            self.board.picked.clear();
        }
        self.selection_changed();
    }

    pub fn apply_binding(&mut self) {
        let (names, action, layer) = (self.bind_targets(), self.bind_picker.action_text(), self.bind_layer_name());
        if names.is_empty() || self.bind_refusal(&names).is_some() {
            return;
        }
        if action.is_empty() {
            self.status.say("Say what it should do first.", "bad");
            return;
        }
        let message = format!("{} now does {}.", Self::target_label(&names), pretty_action(&action));
        self.apply(Call::Bind(names, action, layer), message);
    }

    pub fn reset_binding(&mut self) {
        let (names, layer) = (self.bind_targets(), self.bind_layer_name());
        if !names.is_empty() && self.bind_refusal(&names).is_none() {
            let message = format!("{} is back to normal.", Self::target_label(&names));
            self.apply(Call::Bind(names, "default".to_owned(), layer), message);
        }
    }

    pub fn apply_deep(&mut self) {
        let (names, mm) = (self.bind_targets(), self.deep_depth.value().copied().unwrap_or(0.0));
        if names.is_empty() || self.bind_refusal(&names).is_some() {
            return;
        }
        let where_ = if mm == 0.0 { "the bottom".to_owned() } else { format!("{mm:.1} mm") };
        let message = format!("The deeper press on {} starts at {where_}.", Self::target_label(&names));
        self.apply(Call::SetDeep(names, mm), message);
    }

    pub fn undo_bindings(&mut self) {
        let (Some(before), Some(now)) = (self.bindings_original.clone(), self.bindings.clone()) else { return };
        if !before.truthy() || !now.truthy() {
            return;
        }
        let items = binding_changes(&before, &now);
        if items.is_empty() {
            self.status.say("Nothing to undo.", "");
            return;
        }
        self.apply(
            Call::RestoreBindings(items),
            "Bindings are back to how they were when this page opened.".to_owned(),
        );
    }
}

/// The keys on a layer that don't do what they do out of the box, keys before the wheel, each where it first
/// appears.
fn changed_on(bindings: &Json, layer: &str) -> Vec<(String, Json)> {
    let mut entries: Vec<(String, Json)> = Vec::new();
    for table in ["layers", "wheel"] {
        for (key, entry) in at(at(bindings, table), layer).as_obj().unwrap_or_default() {
            match entries.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = entry.clone(),
                None => entries.push((key.clone(), entry.clone())),
            }
        }
    }
    entries.retain(|(_, entry)| !at(entry, "default").truthy());
    entries
}
