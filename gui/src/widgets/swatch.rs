//! A colour you click to change, as RRGGBB text.

use super::button::Button;
use super::paint::{fill, inset, outline};
use crate::theme::{ACCENT, EDGE, LIGHT, OFF};
use eframe::egui::{Color32, Id, Modal, Sense, Ui, WidgetInfo, WidgetType, color_picker, vec2};

/// RRGGBB as a colour; black for anything else.
pub fn color(hex: &str) -> Color32 {
    let byte = |i: usize| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()).unwrap_or(0);
    Color32::from_rgb(byte(0), byte(2), byte(4))
}

pub fn hex(color: Color32) -> String {
    format!("{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// The swatch. Clicking it asks for a colour; the new one comes back once it's chosen.
pub fn swatch(ui: &mut Ui, current: &str, tip: &str) -> Option<String> {
    let enabled = ui.is_enabled();
    let (rect, response) =
        ui.allocate_exact_size(vec2(46.0, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ColorButton, enabled, format!("{tip} {current}")));
    let p = ui.painter();
    fill(p, rect, EDGE);
    fill(p, inset(rect, 1.0, 1.0, 1.0, 1.0), LIGHT);
    fill(p, inset(rect, 2.0, 2.0, 2.0, 2.0), if enabled { color(current) } else { OFF });
    if response.has_focus() {
        outline(p, inset(rect, 1.0, 1.0, 1.0, 1.0), 2.0, ACCENT);
    }
    let response = if tip.is_empty() { response } else { response.on_hover_text(tip) };
    let id = response.id.with("picking");
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(id, color(current)));
    }
    picker(ui, id)
}

/// The "Pick a colour" dialog while it's open: the chosen colour when OK is pressed.
fn picker(ui: &Ui, id: Id) -> Option<String> {
    let mut picking: Color32 = ui.data(|d| d.get_temp(id))?;
    let mut chosen = None;
    let mut done = false;
    Modal::new(id).show(ui.ctx(), |ui| {
        ui.label(eframe::egui::RichText::new("Pick a colour").font(crate::theme::title_font()));
        color_picker::color_picker_color32(ui, &mut picking, color_picker::Alpha::Opaque);
        ui.horizontal(|ui| {
            if Button::new("OK").primary().show(ui).clicked() {
                chosen = Some(hex(picking));
                done = true;
            }
            done |= Button::new("Cancel").show(ui).clicked();
        });
    });
    if done || ui.input(|i| i.key_pressed(eframe::egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<Color32>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, picking));
    }
    chosen
}
