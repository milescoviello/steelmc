//! Check boxes and radio buttons: a small square (or round) well that fills blue when on.

use super::paint::{fill, outline, text_width};
use crate::theme::{ACCENT, EDGE, LIGHT, OFF_TEXT, TEXT, body_font};
use eframe::egui::{Align2, Color32, Response, Sense, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2};

const BOX: f32 = 13.0;
const GAP: f32 = 8.0;

fn indicator_colors(on: bool, enabled: bool) -> (Color32, Color32) {
    match (on, enabled) {
        (true, true) => (ACCENT, ACCENT),
        (true, false) => (LIGHT, LIGHT),
        (false, _) => (EDGE, LIGHT),
    }
}

fn row(ui: &mut Ui, text: &str, kind: WidgetType, on: bool) -> (eframe::egui::Rect, Response, bool) {
    let enabled = ui.is_enabled();
    let width = BOX + GAP + text_width(ui, text, &body_font());
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.ceil(), 21.0), if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::selected(kind, enabled, on, text));
    let color = if !enabled {
        OFF_TEXT
    } else if response.has_focus() {
        ACCENT
    } else {
        TEXT
    };
    ui.painter().text(pos2(rect.left() + BOX + GAP, rect.center().y), Align2::LEFT_CENTER, text, body_font(), color);
    (rect, response, enabled)
}

/// A check box. True when it was clicked, which flips `on`.
pub fn checkbox(ui: &mut Ui, on: &mut bool, text: &str) -> bool {
    let (rect, response, enabled) = row(ui, text, WidgetType::Checkbox, *on);
    if response.clicked() {
        *on = !*on;
    }
    let square =
        eframe::egui::Rect::from_min_size(pos2(rect.left(), (rect.center().y - BOX / 2.0).round()), vec2(BOX, BOX));
    let (face, edge) = indicator_colors(*on, enabled);
    fill(ui.painter(), square, face);
    outline(ui.painter(), square, 1.0, edge);
    response.clicked()
}

/// A radio button. True when it was clicked.
pub fn radio(ui: &mut Ui, on: bool, text: &str) -> bool {
    let (rect, response, enabled) = row(ui, text, WidgetType::RadioButton, on);
    let centre = pos2(rect.left() + BOX / 2.0, rect.center().y.round());
    let (face, edge) = indicator_colors(on, enabled);
    let p = ui.painter();
    p.circle(centre, BOX / 2.0 - 0.5, face, Stroke::new(1.0_f32, edge));
    response.clicked()
}
