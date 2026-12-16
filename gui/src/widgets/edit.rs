//! Text fields: sunk into the chassis, lit along the bottom edge, blue around while typing.

use super::paint::{fill, inset, outline, snap};
use crate::theme::{ACCENT, EDGE, LIGHT, OFF_TEXT, TEXT, body_font};
use eframe::egui::{Rect, Response, TextEdit, Ui, UiBuilder, pos2, vec2};

/// A one-line field `width` wide (or as wide as there's room for).
pub fn line_edit(ui: &mut Ui, text: &mut String, placeholder: &str, width: Option<f32>) -> Response {
    let width = width.unwrap_or_else(|| ui.available_width());
    let (_, rect) = ui.allocate_space(vec2(width, 29.0));
    field(ui, snap(rect), text, placeholder, ui.is_enabled())
}

/// The field filling `rect`. Enter in it reads as `lost_focus` with Enter pressed, as egui reports it.
pub fn field(ui: &mut Ui, rect: Rect, text: &mut String, placeholder: &str, enabled: bool) -> Response {
    let p = ui.painter().clone();
    fill(&p, rect, EDGE);
    let response = bare_field(ui, inset(rect, 3.0, 1.0, 3.0, 1.0), text, placeholder, enabled);
    let edge = if response.has_focus() { ACCENT } else { EDGE };
    outline(&p, rect, 1.0, edge);
    if !response.has_focus() {
        fill(&p, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max), LIGHT);
    }
    response
}

/// Just the text, on whatever is behind it: the typing part of an editable list.
pub fn bare_field(ui: &mut Ui, rect: Rect, text: &mut String, placeholder: &str, enabled: bool) -> Response {
    let edit = TextEdit::singleline(text)
        .frame(false)
        .hint_text(eframe::egui::RichText::new(placeholder).color(OFF_TEXT))
        .font(body_font())
        .text_color(if enabled { TEXT } else { OFF_TEXT })
        .desired_width(rect.width())
        .vertical_align(eframe::egui::Align::Center);
    // a child of its own, so the row's cursor stays where the whole field ends
    let salt = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect)).add_enabled(enabled, edit)
}

/// Enter was pressed in this field.
pub fn entered(ui: &Ui, response: &Response) -> bool {
    response.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter))
}
