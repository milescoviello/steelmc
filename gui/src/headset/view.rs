use super::HeadsetPage;
use crate::layout::{Devices, at, bottom_row, header, page_rect, rows};
use crate::widgets::bands::bands;
use crate::widgets::button::Button;
use crate::widgets::check::checkbox;
use crate::widgets::choice::combo;
use crate::widgets::number::slider;
use crate::widgets::panel::{label, line, muted, note, split, well, wrapped};
use arctis::protocol::{EQ_BANDS, MIC_DB};
use eframe::egui::{Align, Layout, Rect, Ui, pos2, vec2};

impl HeadsetPage {
    pub fn show(&mut self, ui: &mut Ui, devices: &mut Devices) {
        if let Some(()) = crate::ask::dialog(ui.ctx(), &mut self.asking) {
            self.save_now();
        }
        let (top, body, bottom) = rows(page_rect(ui));
        at(ui, top, |ui| {
            if header(ui, Some(devices), (&self.connection, &self.firmware), self.retry, |_| {}) {
                self.refresh();
            }
        });
        at(ui, body, |ui| ui.add_enabled_ui(self.content, |ui| self.body(ui)));
        at(ui, bottom, |ui| {
            let save = Button::new("Save to transmitter").primary().enabled(self.save_enabled);
            if bottom_row(ui, &self.status, [save])[0] {
                self.save();
            }
        });
    }

    fn body(&mut self, ui: &mut Ui) {
        let columns = split(ui, &[2.0, 3.0, 5.0], 10.0, ui.max_rect().height());
        at(ui, columns[0], |ui| {
            well(ui, columns[0].size(), Some("Headset"), |ui| {
                wrapped(ui, &self.link);
                for text in [&self.battery, &self.chatmix, &self.mic_state] {
                    muted(ui, text);
                }
            });
        });
        at(ui, columns[1], |ui| well(ui, columns[1].size(), Some("Settings"), |ui| self.settings(ui)));
        at(ui, columns[2], |ui| well(ui, columns[2].size(), Some("Equalizer"), |ui| self.equalizer(ui)));
    }

    fn settings(&mut self, ui: &mut Ui) {
        let half = ((ui.available_width() - 8.0) / 2.0).floor();
        line(ui, 31.0, |ui| {
            muted(ui, "Sidetone");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if combo(ui, &mut self.sidetone, true, Some(half)) {
                    self.sidetone_picked();
                }
            });
        });
        line(ui, 18.0, |ui| {
            muted(ui, "Mic gain");
            let length = ui.available_width() - 52.0 - 8.0;
            let mic = slider(ui, &mut self.mic, *MIC_DB.start()..=*MIC_DB.end(), false, length);
            if mic.changed() {
                self.mic_changed();
            }
            if mic.drag_stopped() || mic.clicked() {
                self.mic_picked();
            }
            label(ui, &self.mic_label);
        });
        if checkbox(ui, &mut self.surround, "Surround") {
            self.surround_picked();
        }
        line(ui, 31.0, |ui| {
            muted(ui, "Turn off when silent");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if combo(ui, &mut self.sleep, true, Some(half)) {
                    self.sleep_picked();
                }
            });
        });
        note(ui, "Changes apply right away. Save to transmitter keeps them after it loses power.");
    }

    fn equalizer(&mut self, ui: &mut Ui) {
        line(ui, 31.0, |ui| {
            muted(ui, "Preset");
            if combo(ui, &mut self.preset, true, None) {
                self.preset_picked();
            }
        });
        let area = ui.available_rect_before_wrap();
        let sliders = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - 38.0));
        bands(ui, sliders, &mut self.bands, &EQ_BANDS, &(-100..=100));
        let button = Button::new("Use these bands");
        let used = button.width(ui);
        let place = Rect::from_min_size(pos2(area.right() - used, area.bottom() - 30.0), vec2(used, 30.0));
        if button.show_in(ui, place).clicked() {
            self.bands_picked();
        }
        ui.allocate_rect(area, eframe::egui::Sense::hover());
    }
}
