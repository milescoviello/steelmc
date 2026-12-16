//! Push buttons: keycap-like, with a blue primary one for the action that writes to a device.

use super::paint::{Look, raised, snap, text_color, text_width};
use crate::theme::{MUTED, TEXT, body_font, bold_font};
use eframe::egui::{Align2, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, vec2};

#[must_use]
pub struct Button<'a> {
    text: &'a str,
    enabled: bool,
    look: Look,
    height: f32,
    pad: f32,
    min_width: f32,
}

impl<'a> Button<'a> {
    pub fn new(text: &'a str) -> Button<'a> {
        Button { text, enabled: true, look: Look::Normal, height: 30.0, pad: 12.0, min_width: 0.0 }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn primary(mut self) -> Self {
        self.look = Look::Primary;
        self
    }

    /// One of a set of segments, this one picked.
    pub fn picked(mut self, picked: bool) -> Self {
        if picked {
            self.look = Look::Picked;
        }
        self
    }

    /// The slimmer button of the update bar.
    pub fn small(mut self) -> Self {
        self.height = 22.0;
        self.pad = 10.0;
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    fn font(&self) -> eframe::egui::FontId {
        if self.look == Look::Normal { body_font() } else { bold_font() }
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        (text_width(ui, self.text, &self.font()) + 2.0 * self.pad + 2.0).ceil().max(self.min_width)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(self.width(ui), self.height);
        let (id, rect) = ui.allocate_space(size);
        self.paint(ui, id, rect)
    }

    /// The button filling `rect`, which the caller has already made room for.
    pub fn show_in(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = ui.next_auto_id();
        ui.skip_ahead_auto_ids(1);
        self.paint(ui, id, rect)
    }

    fn paint(self, ui: &Ui, id: eframe::egui::Id, rect: Rect) -> Response {
        let enabled = self.enabled && ui.is_enabled();
        let rect = snap(rect);
        let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.text));
        raised(ui, rect, &response, enabled, self.look);
        let down = if enabled && response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
        ui.painter().text(
            rect.center() + vec2(0.0, -0.5 + down),
            Align2::CENTER_CENTER,
            self.text,
            self.font(),
            text_color(enabled),
        );
        response
    }
}

/// A button with no face: just text that brightens under the pointer.
pub fn flat(ui: &mut Ui, text: &str) -> Response {
    let font = body_font();
    let size = vec2(text_width(ui, text, &font) + 20.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, text));
    let color = if response.hovered() { TEXT } else { MUTED };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    response
}
