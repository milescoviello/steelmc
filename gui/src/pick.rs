//! Picking what a button or key should do: a kind, then the details for it. Gives the text aerox and apex-analog
//! parse.

use crate::text::MEDIA_LABELS;
use crate::widgets::choice::{Choice, combo, editable};
use eframe::egui::Ui;

/// What `ActionPicker` holds: a kind of action, and the details for it.
#[derive(Clone, Debug)]
pub struct Picker {
    pub kind: Choice<String>,
    pub keys: String,
    pub mouse_number: Choice<String>,
    pub media: Choice<String>,
}

impl Picker {
    /// `keys` is what the keys field starts with: the first of its ready-made entries.
    pub fn new(kinds: &[(&str, &str)], keys: &str) -> Picker {
        Picker {
            kind: Choice::new(kinds.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))),
            keys: keys.to_owned(),
            mouse_number: Choice::new((1..=8).map(|n| (format!("Button {n}"), format!("mouse{n}")))),
            media: Choice::new(
                MEDIA_LABELS.iter().map(|(value, label)| ((*label).to_owned(), format!("media:{value}"))),
            ),
        }
    }

    pub fn set_action(&mut self, action: &str) {
        let kind = if action.starts_with("mouse") {
            self.mouse_number.index = self.mouse_number.find(&action.to_owned());
            "mouse"
        } else if action.starts_with("media:") {
            self.media.index = Some(self.media.find(&action.to_owned()).unwrap_or(0));
            "media"
        } else if self.kind.find(&action.to_owned()).is_some() {
            action
        } else {
            action.clone_into(&mut self.keys);
            "keys"
        };
        self.kind.index = self.kind.find(&kind.to_owned());
    }

    pub fn kind_value(&self) -> &str {
        self.kind.value().map_or("", String::as_str)
    }

    pub fn action_text(&self) -> String {
        match self.kind_value() {
            "keys" => self.keys.trim().to_owned(),
            "mouse" => self.mouse_number.value().cloned().unwrap_or_default(),
            "media" => self.media.value().cloned().unwrap_or_default(),
            kind => kind.to_owned(),
        }
    }
}

/// The picker: the kind, then a field for it (keys to type in, a button number, a media key, or nothing more).
pub fn picker(ui: &mut Ui, picker: &mut Picker, presets: &[&str]) {
    crate::widgets::panel::line(ui, 32.0, |ui| {
        combo(ui, &mut picker.kind, true, None);
        let width = ui.available_width();
        match picker.kind_value() {
            "keys" => {
                editable(ui, &mut picker.keys, presets, "alt+tab", width);
            }
            "mouse" => {
                combo(ui, &mut picker.mouse_number, true, Some(width));
            }
            "media" => {
                combo(ui, &mut picker.media, true, Some(width));
            }
            _ => {
                ui.allocate_space(eframe::egui::vec2(width, 30.0));
            }
        }
    });
}
