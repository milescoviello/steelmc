//! The keyboard page on screen: the plate across the top, and under it the actuation or bindings panel, the screen,
//! the lighting, and setups with shortcuts.

use super::KeyboardPage;
use super::view_plate::plate_size;
use crate::layout::{at, bottom_row, header, page_rect, rows};
use crate::widgets::button::Button;
use crate::widgets::panel::{split, well};
use eframe::egui::{Rect, TextureHandle, Ui, pos2, vec2};

/// What the page keeps for drawing between frames: the screen's picture, as a texture.
#[derive(Default)]
pub struct Drawn {
    pub screen: Option<(String, TextureHandle)>,
}

impl KeyboardPage {
    pub fn show(&mut self, ui: &mut Ui, drawn: &mut Drawn) {
        if let Some(then) = crate::ask::dialog(ui.ctx(), &mut self.asking) {
            self.answered(then);
        }
        self.name_dialog(ui);
        let (top, body, bottom) = rows(page_rect(ui));
        at(ui, top, |ui| {
            if header(ui, &self.connection, &self.firmware, self.retry, |_| {}) {
                self.refresh();
            }
        });
        at(ui, body, |ui| ui.add_enabled_ui(self.content, |ui| self.body(ui, drawn)));
        at(ui, bottom, |ui| {
            let save = Button::new("Save to keyboard").primary().enabled(self.save_enabled);
            if bottom_row(ui, &self.status, [save])[0] {
                self.save();
            }
        });
    }

    fn body(&mut self, ui: &mut Ui, drawn: &mut Drawn) {
        let body = ui.max_rect();
        let plate = plate_size();
        let well_height = plate.y + 22.0;
        let frame = Rect::from_min_size(body.min, vec2(body.width(), well_height));
        at(ui, frame, |ui| well(ui, frame.size(), None, |_| {}));
        let origin = pos2((frame.center().x - plate.x / 2.0).round(), frame.top() + 10.0);
        self.show_plate(ui, origin, frame, &mut drawn.screen);
        let controls = Rect::from_min_max(pos2(body.left(), frame.bottom() + 10.0), body.max);
        at(ui, controls, |ui| {
            let columns = split(ui, &[5.0, 4.0, 4.0, 4.0], 10.0, controls.height());
            at(ui, columns[0], |ui| self.left_panel(ui, columns[0].size()));
            at(ui, columns[1], |ui| {
                well(ui, columns[1].size(), Some("Screen"), |ui| self.screen_panel(ui, &mut drawn.screen));
            });
            at(ui, columns[2], |ui| well(ui, columns[2].size(), Some("Lighting"), |ui| self.lighting_panel(ui)));
            at(ui, columns[3], |ui| well(ui, columns[3].size(), Some("Saved setups"), |ui| self.setups_panel(ui)));
        });
    }

    /// Save as new's "Name this setup" dialog, while it's open.
    fn name_dialog(&mut self, ui: &Ui) {
        let Some(mut name) = self.naming.clone() else { return };
        let (mut ok, mut cancel) = (false, false);
        eframe::egui::Modal::new(ui.id().with("name")).show(ui.ctx(), |ui| {
            ui.set_max_width(360.0);
            crate::widgets::panel::heading(ui, "Save as new");
            crate::widgets::panel::label(ui, "Name this setup:");
            let field = crate::widgets::edit::line_edit(ui, &mut name, "", Some(300.0));
            ok = crate::widgets::edit::entered(ui, &field);
            ui.horizontal(|ui| {
                ok |= Button::new("OK").primary().show(ui).clicked();
                cancel = Button::new("Cancel").show(ui).clicked();
            });
        });
        if ok || cancel {
            self.named(&name, ok);
        } else {
            self.naming = Some(name);
        }
    }
}
