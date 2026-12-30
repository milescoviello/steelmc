use crate::legend::Legend;
use crate::text::MEDIA_LABELS;
use crate::widgets::choice::{Choice, combo, editable};
use eframe::egui::Ui;

#[derive(Clone, Debug)]
pub struct Picker {
    pub kind: Choice<String>,
    pub keys: String,
    pub mouse_number: Choice<String>,
    pub media: Choice<String>,
    pub legend: Legend,
}

impl Picker {
    pub fn new(kinds: &[(&str, &str)], keys: &str) -> Picker {
        Picker {
            kind: Choice::new(kinds.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))),
            keys: keys.to_owned(),
            mouse_number: Choice::new((1..=8).map(|n| (format!("Button {n}"), format!("mouse{n}")))),
            media: Choice::new(
                MEDIA_LABELS.iter().map(|(value, label)| ((*label).to_owned(), format!("media:{value}"))),
            ),
            legend: Legend::default(),
        }
    }

    pub fn relabel(&mut self, legend: &Legend) {
        self.keys = legend.show_action(&self.legend.read_action(&self.keys));
        self.legend = legend.clone();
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
            self.keys = self.legend.show_action(action);
            "keys"
        };
        self.kind.index = self.kind.find(&kind.to_owned());
    }

    pub fn kind_value(&self) -> &str {
        self.kind.value().map_or("", String::as_str)
    }

    pub fn action_text(&self) -> String {
        match self.kind_value() {
            "keys" => self.legend.read_action(&self.keys),
            "mouse" => self.mouse_number.value().cloned().unwrap_or_default(),
            "media" => self.media.value().cloned().unwrap_or_default(),
            kind => kind.to_owned(),
        }
    }
}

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
